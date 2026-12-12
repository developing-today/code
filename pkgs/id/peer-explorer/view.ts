import { decodeEvent, DOMAIN_TAG } from "../hosted-worker/src/event.ts";
import { produceExportSets } from "../hosted-worker/src/export.ts";
import { decodeCanonical, encodeCanonical, type CborValue } from "../../hosted-primitives/src/canonical-cbor.ts";

export const MAX_BYTES = 8 * 1024 * 1024;
export type Change = { id: string; author: string; kind: string; seq: number; file?: Uint8Array };
export type Snapshot = Map<string, Change>;

function bytes(input: unknown): Uint8Array {
  if (!Array.isArray(input) || !input.every(n => Number.isInteger(n) && n >= 0 && n <= 255)) {
    throw Error("Invalid byte array");
  }
  return Uint8Array.from(input);
}

// Rebuild the exact sets from verified headers and local bytes. Never use an
// exporter's unverified blob_refs to decide what file belongs to a document.
export async function inspect(input: unknown): Promise<Snapshot> {
  if (!input || typeof input !== "object" || !("objects" in input) || !("blobs" in input)
      || !Array.isArray(input.objects) || !Array.isArray(input.blobs)
      || input.objects.length > 2000 || input.blobs.length > input.objects.length) {
    throw Error("Expected a small bridge export");
  }
  const changes: Snapshot = new Map();
  const held = [];
  const byHash = new Map<string, Change>();
  const files = new Map<string, Uint8Array>();
  for (const row of input.blobs) {
    if (typeof row.hash !== "string" || files.has(row.hash)) throw Error("Invalid blob reference");
    files.set(row.hash, bytes(row.bytes));
  }
  for (const row of input.objects) {
    const event = await decodeEvent(bytes(row.bytes));
    if (changes.has(event.id) || byHash.has(row.hash) || row.signer !== event.authorHex
        || row.signature !== event.signatureHex) throw Error("Invalid event record");
    const { id, authorHex: author, kind, seq } = event;
    const change = { id, author, kind, seq };
    changes.set(id, change);
    byHash.set(row.hash, change);
    held.push({ id, author, seq, bytes: event.bytes });
  }
  const rebuilt = await produceExportSets(held, input.blobs, async hash => files.get(hash) ?? null);
  if (!("objects_digest" in input) || input.objects_digest !== rebuilt.objects_digest
      || !("object_count" in input) || input.object_count !== changes.size
      || !("blob_count" in input) || input.blob_count !== files.size || rebuilt.blobs.length !== files.size) {
    throw Error("Inconsistent bridge export");
  }
  const originals = new Map<string, { blob_refs: unknown; signature: string }>();
  for (const row of input.objects) originals.set(row.hash, row);
  for (const row of rebuilt.objects) {
    const original = originals.get(row.hash);
    const change = byHash.get(row.hash);
    const refs = original?.blob_refs;
    if (!change || !original || !Array.isArray(refs)
        || refs.length !== row.blob_refs.length || !row.blob_refs.every((v, i) => refs[i] === v)
        || change.author !== row.signer || original.signature !== row.signature) throw Error("Invalid citation");
    if (row.blob_refs.length) change.file = files.get(row.blob_refs[0]);
  }
  return changes;
}

// id-core cap_area.rs, Area::to_canonical_bytes. p2panda headers have
// sequence numbers but no signed timestamp, so bounded areas cannot match.
const text = (value: string): CborValue => ({ kind: "text", value });
export function saveView(prefix: string[]): Uint8Array {
  return encodeCanonical({ kind: "array", value: [
    text("id-willow/v1"), text("area"), text(DOMAIN_TAG),
    { kind: "array", value: prefix.map(text) }, { kind: "null" }, { kind: "null" },
  ] });
}

export function readView(data: Uint8Array): string[] {
  const root = decodeCanonical(data);
  if (root.kind !== "array" || root.value.length !== 6) throw Error("Expected an Area");
  const [profile, kind, namespace, path, start, end] = root.value;
  if (profile.kind !== "text" || profile.value !== "id-willow/v1"
      || kind.kind !== "text" || kind.value !== "area"
      || namespace.kind !== "text" || namespace.value !== DOMAIN_TAG
      || start.kind !== "null" || end.kind !== "null"
      || path.kind !== "array" || path.value.length > 3) throw Error("Unsupported Area");
  return path.value.map((item, index) => {
    if (item.kind !== "text" || (index > 0 && !/^[0-9a-f]{64}$/.test(item.value))) throw Error("Invalid path");
    return item.value;
  });
}

export function compare(a: Snapshot, b: Snapshot | null, prefix: string[]) {
  return Array.from(new Map([...a, ...(b ?? [])]).values())
    .filter(change => {
      const path = [change.kind, change.author, change.id];
      return prefix.every((part, i) => path[i] === part);
    })
    .map(change => ({ ...change, location: !b ? "A" : a.has(change.id)
      ? b.has(change.id) ? "Both" : "A only" : "B only" }));
}
