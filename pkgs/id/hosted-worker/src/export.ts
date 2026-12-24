// §6 export production (spec §6.1 items 1–2; #2852 slice 4b,
// #13157): enumerate a per-user DO's applied signed objects and the
// R2 blobs they cite, as the object/blob sets `build_export`
// (pkgs/id/src/hosted_export.rs) assembles into a `HostedExport`.
// The binding record, its rebind records, and the manifest live on
// the binding-service side; this module is the data-plane half —
// everything the DO itself can produce, as a read. Export therefore
// stays available from a read-only, at-cap store (§5.4). The one
// thing it may leave behind is the BLAKE3 of a blob it read for the
// first time (#29830), through the caller's content index, so later
// exports skip blobs no object cites; a frozen migration source
// records nothing.
//
// The object-model mapping this wiring settles (spec §6.3):
//
// - `bytes` is the stored envelope bytes verbatim. The bridge never
//   re-encodes or re-signs a stored event; the export doesn't
//   either.
// - `hash` is SHA-256 of the envelope bytes: the export-layer
//   digest that canonical (hash) order and the manifest's
//   concatenated-hash digest are computed over. The envelope's own
//   BLAKE3 id remains its identity at the object layer.
// - `signer` is the envelope's author key and `signature` is the
//   envelope's own signature, over the canonical header encoding —
//   the object's own signature scheme, verified at import by
//   decoding the envelope exactly as chain.rs `decode` does. The
//   producer never re-signs: it holds no key it could sign with.
// - Payload bodies are not held by this store (the bridge keeps
//   headers; a header's payload_hash commits to off-store data)
//   and are not §6 blobs of this store — document content is the
//   blob path, mapped as follows.
// - Blob citations: a `document.put` envelope cites its content by
//   BLAKE3 (`DocumentRef.content`, the native blob identity), while
//   this store's R2 blobs are SHA-256-addressed (the slice-A
//   reference table). Citations are resolved by content: a fetched
//   blob whose BLAKE3 equals the citation is the cited blob, and
//   the export names it by its SHA-256 hash (§6 form). A citation
//   no referenced blob satisfies — or a referenced blob R2 cannot
//   produce — fails the export loudly, naming the hash; an export
//   is never silently incomplete. Blobs no applied object cites
//   are not exported (§6.1 item 2, §6.2's unreferenced-blob rule).

import { decodeCanonical, type CborValue } from "../../../hosted-primitives/src/canonical-cbor.ts";
import { blake3 } from "../../../hosted-primitives/src/blake3.ts";
import { bytesToHex } from "./ed25519.ts";
import { parseEvent } from "./event.ts";
import type { HeldEvent } from "./bridge-store.ts";

/** One §6 object (§6.1 item 1) in the `ExportObject` wire shape,
 * with bytes still binary; `exportSetsToWire` renders the JSON
 * form serde expects on the Rust side. */
export interface ExportObjectSet {
  hash: string;
  signer: string;
  signature: string;
  blob_refs: string[];
  bytes: Uint8Array;
}

/** One §6 blob (§6.1 item 2) in the `ExportBlob` wire shape. */
export interface ExportBlobSet {
  hash: string;
  bytes: Uint8Array;
}

/** The object/blob sets of a §6 export, in canonical (hash)
 * order, with the manifest's counts and concatenated-hash digest
 * (§6.1 item 4) computed over exactly these sets. */
export interface ExportSets {
  objects: ExportObjectSet[];
  blobs: ExportBlobSet[];
  object_count: number;
  blob_count: number;
  objects_digest: string;
}

/** A named export-production failure. `hash` is the hash the
 * failure names: the cited content hash (BLAKE3) an object needs
 * and no referenced blob produces, or the reference hash (SHA-256)
 * whose stored bytes R2 cannot produce or cannot verify. */
export class ExportProductionError extends Error {
  readonly hash: string;
  constructor(hash: string, message: string) {
    super(message);
    this.hash = hash;
  }
}

export const DEFAULT_BLOB_FETCH_CONCURRENCY = 8;
export const DEFAULT_EVENT_HASH_CONCURRENCY = 32;

export interface ExportOptions {
  concurrency?: number;
  eventConcurrency?: number;
  /** What the store already knows of its blobs' BLAKE3 (#29830): a
   * blob whose BLAKE3 is known and that no object cites is not read
   * at all, and one read for the first time is recorded. */
  contentIndex?: BlobContentIndex;
  /** False for a page of a paged export (#29830 slice 2): cited blobs
   * are listed by hash on their objects and fetched apart, so no blob
   * bytes are read here but to learn an unknown BLAKE3. */
  withBlobBytes?: boolean;
}

/** A blob's SHA-256 (the store's address) to its BLAKE3 (what an
 * object cites), as far as the store has learned it. */
export interface BlobContentIndex {
  known(hashes: readonly string[]): Map<string, string> | Promise<Map<string, string>>;
  record(hash: string, blake3Hex: string): void | Promise<void>;
}

export interface ExportSetsStats {
  objectCount: number;
  blobCount: number;
  totalObjectBytes: number;
  totalBlobBytes: number;
  totalBytes: number;
}

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return bytesToHex(new Uint8Array(digest));
}

function hexNibble(code: number): number {
  if (code >= 48 && code <= 57) return code - 48;
  if (code >= 97 && code <= 102) return code - 87;
  if (code >= 65 && code <= 70) return code - 55;
  return 0;
}

function writeHexInto(hex: string, target: Uint8Array, offset: number): void {
  if (hex.length !== 64) {
    throw new ExportProductionError(hex, `expected 64-char hex digest, got length ${hex.length}`);
  }
  for (let j = 0; j < 32; j++) {
    target[offset + j] = (hexNibble(hex.charCodeAt(j * 2)) << 4) | hexNibble(hex.charCodeAt(j * 2 + 1));
  }
}

function bytesToNumberArray(bytes: Uint8Array): number[] {
  const out = new Array<number>(bytes.length);
  for (let i = 0; i < bytes.length; i++) {
    out[i] = bytes[i]!;
  }
  return out;
}

/** Single-pass byte-size and count summary for export observability and budgeting. */
export function exportSetsStats(sets: ExportSets): ExportSetsStats {
  let totalObjectBytes = 0;
  for (const o of sets.objects) totalObjectBytes += o.bytes.byteLength;
  let totalBlobBytes = 0;
  for (const b of sets.blobs) totalBlobBytes += b.bytes.byteLength;
  return {
    objectCount: sets.objects.length,
    blobCount: sets.blobs.length,
    totalObjectBytes,
    totalBlobBytes,
    totalBytes: totalObjectBytes + totalBlobBytes,
  };
}

function mapGet(map: CborValue, key: string): CborValue | undefined {
  if (map.kind !== "map") return undefined;
  for (const [k, v] of map.value) {
    if (k.kind === "text" && k.value === key) return v;
  }
  return undefined;
}

/** The BLAKE3 content hashes an envelope cites: the `content` of
 * its `document` payload (`document.put`), and nothing else — in
 * the current `ChainExt` form one envelope cites at most one
 * content. The envelope was verified at ingest; a document payload
 * that does not carry a 32-byte content hash is corruption, and is
 * refused as such rather than silently uncited. */
export function citedContentHashes(bytes: Uint8Array, eventId: string): string[] {
  const root = decodeCanonical(bytes);
  if (root.kind !== "array" || root.value.length === 0) {
    throw new ExportProductionError(eventId, `stored event ${eventId} is not a header array`);
  }
  const ext = root.value[root.value.length - 1];
  const document = mapGet(ext, "document");
  if (document === undefined) return [];
  const content = mapGet(document, "content");
  if (!content || content.kind !== "bytes" || content.value.length !== 32) {
    throw new ExportProductionError(
      eventId,
      `stored event ${eventId} carries a document payload with no 32-byte content hash`,
    );
  }
  return [bytesToHex(content.value)];
}

/** Produce the §6 object/blob sets from a store enumeration.
 *
 * `events` is the store's applied events (`BridgeStore
 * .appliedEvents()`); `blobRefs` is the user's blob reference
 * table (SHA-256 hashes, the slice-A access path); `fetchBlob`
 * reads one blob's bytes from R2 by its reference hash, returning
 * null when R2 cannot produce it. */
export async function produceExportSets(
  events: HeldEvent[],
  blobRefs: { hash: string }[],
  fetchBlob: (hash: string) => Promise<Uint8Array | null>,
  options?: ExportOptions,
): Promise<ExportSets> {
  // Deduplicate blob references while preserving order, then fetch and
  // verify with bounded concurrency so large tenant exports do not stall
  // on serial R2 round-trips.
  const uniqueHashes: string[] = [];
  const seenHashes = new Set<string>();
  for (const ref of blobRefs) {
    if (!seenHashes.has(ref.hash)) {
      seenHashes.add(ref.hash);
      uniqueHashes.push(ref.hash);
    }
  }

  const rawConcurrency = options?.concurrency;
  const concurrency =
    typeof rawConcurrency === "number" && Number.isFinite(rawConcurrency) && rawConcurrency >= 1
      ? Math.floor(rawConcurrency)
      : DEFAULT_BLOB_FETCH_CONCURRENCY;

  const blobsBySha = new Map<string, ExportBlobSet>();
  const shaByContent = new Map<string, string>();
  // The content the objects cite, so a blob whose BLAKE3 is already
  // known need only be read when something cites it (#29830).
  const citedContent = new Set<string>();
  for (const held of events) for (const cited of citedContentHashes(held.bytes, held.id)) citedContent.add(cited);
  const index = options?.contentIndex;
  const known = index ? await index.known(uniqueHashes) : new Map<string, string>();
  for (const [sha, content] of known) shaByContent.set(content, sha);
  const withBlobBytes = options?.withBlobBytes !== false;
  const toRead = uniqueHashes.filter((hash) => {
    const content = known.get(hash);
    return content === undefined || (withBlobBytes && citedContent.has(content));
  });
  let nextIndex = 0;
  let aborted = false;
  const workerCount = Math.min(concurrency, toRead.length);
  await Promise.all(
    Array.from({ length: workerCount }, async () => {
      try {
        while (!aborted && nextIndex < toRead.length) {
          const hash = toRead[nextIndex++]!;
          const bytes = await fetchBlob(hash);
          if (bytes === null) {
            throw new ExportProductionError(
              hash,
              `blob ${hash} is referenced by this store but R2 cannot produce it`,
            );
          }
          const actual = await sha256Hex(bytes);
          if (actual !== hash) {
            throw new ExportProductionError(
              hash,
              `blob bytes fetched for ${hash} hash to ${actual}; the stored blob is corrupt`,
            );
          }
          const content = bytesToHex(blake3(bytes));
          const recorded = known.get(hash);
          if (recorded !== undefined && recorded !== content) {
            throw new ExportProductionError(hash, `blob ${hash} no longer has the BLAKE3 this store recorded for it`);
          }
          if (recorded === undefined && index) await index.record(hash, content);
          shaByContent.set(content, hash);
          // Only a cited blob travels, so only its bytes are kept.
          if (withBlobBytes && citedContent.has(content)) blobsBySha.set(hash, { hash, bytes });
        }
      } catch (error) {
        aborted = true;
        throw error;
      }
    }),
  );

  // Compute event SHA-256 digests with bounded concurrency so large
  // tenant exports do not flood the Worker isolate's microtask queue.
  const rawEventConcurrency = options?.eventConcurrency;
  const eventConcurrency =
    typeof rawEventConcurrency === "number" && Number.isFinite(rawEventConcurrency) && rawEventConcurrency >= 1
      ? Math.floor(rawEventConcurrency)
      : DEFAULT_EVENT_HASH_CONCURRENCY;
  const eventDigests = new Array<string>(events.length);
  let nextEventIndex = 0;
  const eventWorkerCount = Math.min(eventConcurrency, events.length);
  await Promise.all(
    Array.from({ length: eventWorkerCount }, async () => {
      while (nextEventIndex < events.length) {
        const idx = nextEventIndex++;
        eventDigests[idx] = await sha256Hex(events[idx]!.bytes);
      }
    }),
  );

  const objects: ExportObjectSet[] = [];
  const citedShas = new Set<string>();
  for (let i = 0; i < events.length; i++) {
    const held = events[i]!;
    const event = parseEvent(held.bytes);
    const refs: string[] = [];
    for (const cited of citedContentHashes(held.bytes, held.id)) {
      const sha = shaByContent.get(cited);
      if (sha === undefined) {
        throw new ExportProductionError(
          cited,
          `object ${held.id} cites content ${cited} but no referenced blob produces it`,
        );
      }
      refs.push(sha);
      citedShas.add(sha);
    }
    refs.sort();
    objects.push({
      hash: eventDigests[i]!,
      signer: event.authorHex,
      signature: event.signatureHex,
      blob_refs: [...new Set(refs)],
      bytes: held.bytes,
    });
  }
  objects.sort((a, b) => (a.hash < b.hash ? -1 : a.hash > b.hash ? 1 : 0));

  const blobs = withBlobBytes ? [...citedShas].map((sha) => blobsBySha.get(sha) as ExportBlobSet) : [];
  blobs.sort((a, b) => (a.hash < b.hash ? -1 : a.hash > b.hash ? 1 : 0));

  // §6.1 item 4: SHA-256 of the concatenated object hash bytes,
  // objects in canonical (hash) order — the same computation
  // hosted_export.rs performs over the received set.
  const concatenated = new Uint8Array(objects.length * 32);
  objects.forEach((object, i) => {
    writeHexInto(object.hash, concatenated, i * 32);
  });
  const objects_digest = await sha256Hex(concatenated);

  return {
    objects,
    blobs,
    object_count: objects.length,
    blob_count: blobs.length,
    objects_digest,
  };
}

/** Where an export reads its signed events from (#15538): the
 * Durable Object while the tenant's log is DO-resident, the
 * tenant's D1 database once the registry records it D1-resident.
 * Either store answers `appliedEvents` the same way. */
export interface ExportEventSource {
  residency: "do" | "d1";
  appliedEvents(): HeldEvent[] | Promise<HeldEvent[]>;
}

/** The two watermarks a two-source export stamps (#15482 §3.5,
 * #15538): the event store's, and the Durable Object's state
 * watermark (its committed mutation seq, the #5863 head). The event
 * watermark is the number of applied chain events the export read;
 * stored chain events are append-only, so it only grows, and an
 * import has replayed the event half completely when it has applied
 * that many. An import is complete only when both halves replay. */
export interface ExportWatermarks {
  events: { residency: "do" | "d1"; watermark: number };
  state: number;
}

/** Format tag of the v1 state payload (#15538 state-payload design
 * §6): the same tag the Rust verifier's `HOSTED_STATE_FORMAT_V1`
 * reads, its digest domain and its manifest extension. */
export const HOSTED_STATE_FORMAT_V1 = "hosted-state/v1";

/** The state half of a two-source full snapshot, in the serde shape
 * of `ExportState` in hosted_export.rs: every UserDO `kv` row, sorted
 * by key bytes, read at `watermark` (the same DO head as
 * `watermarks.state`). No `meta` row travels. */
export interface ExportStatePayload {
  format: typeof HOSTED_STATE_FORMAT_V1;
  watermark: number;
  kv: { key: string; value: string }[];
}

/** Produce a two-source export: the §6 sets from the event source,
 * the blobs from the DO's reference table and R2, and both
 * watermarks. `stateWatermark` is the DO head the KV/meta half was
 * read at. */
export async function produceTwoSourceExport(
  source: ExportEventSource,
  stateWatermark: number,
  blobRefs: { hash: string }[],
  fetchBlob: (hash: string) => Promise<Uint8Array | null>,
  options?: ExportOptions,
): Promise<ExportSets & { watermarks: ExportWatermarks }> {
  if (source.residency !== "do" && source.residency !== "d1") {
    throw new ExportProductionError("", `unknown event-log residency ${JSON.stringify(source.residency)}`);
  }
  if (!Number.isSafeInteger(stateWatermark) || stateWatermark < 0) {
    throw new ExportProductionError("", "the DO state watermark must be a non-negative integer");
  }
  const events = await source.appliedEvents();
  const sets = await produceExportSets(events, blobRefs, fetchBlob, options);
  return {
    ...sets,
    watermarks: {
      events: { residency: source.residency, watermark: events.length },
      state: stateWatermark,
    },
  };
}

/** Most objects one export page carries (#29830 slice 2). */
export const EXPORT_PAGE_MAX = 1024;
/** Default objects a page carries when the caller names no limit. */
export const EXPORT_PAGE_DEFAULT = 256;
/** A page stops early once its objects' bytes pass this. */
export const EXPORT_PAGE_BYTES = 4 * 1024 * 1024;

/** An export page's cursor: the last `(author, seq)` it carried. */
export function parseExportCursor(raw: string | null): { author: string; seq: number } | null {
  if (raw === null || raw === "") return null;
  const m = /^([0-9a-f]{64}):(\d{1,16})$/.exec(raw);
  if (!m || !Number.isSafeInteger(Number(m[2]))) {
    throw new ExportProductionError("", "the export cursor must be author:seq as the previous page gave it");
  }
  return { author: m[1], seq: Number(m[2]) };
}

/** The JSON wire form of the sets: byte fields as number arrays,
 * exactly the serde shape of `ExportObject` / `ExportBlob` in
 * hosted_export.rs, so the binding-service side can feed the sets
 * to `build_export` without a translation layer. */
export function exportSetsToWire(sets: ExportSets): {
  objects: { hash: string; signer: string; signature: string; blob_refs: string[]; bytes: number[] }[];
  blobs: { hash: string; bytes: number[] }[];
  object_count: number;
  blob_count: number;
  objects_digest: string;
} {
  return {
    objects: sets.objects.map((o) => ({
      hash: o.hash,
      signer: o.signer,
      signature: o.signature,
      blob_refs: o.blob_refs,
      bytes: bytesToNumberArray(o.bytes),
    })),
    blobs: sets.blobs.map((b) => ({ hash: b.hash, bytes: bytesToNumberArray(b.bytes) })),
    object_count: sets.object_count,
    blob_count: sets.blob_count,
    objects_digest: sets.objects_digest,
  };
}
