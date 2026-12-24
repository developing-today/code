// Public plane wiring for the content-addressed media/data plane
// (component F of #9078, issue #12807, slice 5 of #9084 — the wiring
// remainder after PR #15688).
//
// PR #15688 landed PublicationService (src/publication.ts) as a
// library: publish / capability minting / epoch-bound CDN path /
// unpublish, with the GC sweeper (src/gc-sweep.ts) beside it. Two
// wirings were left open, and this module closes both:
//
// 1. A Worker route. PublicPlaneDO hosts one jurisdiction's public
//    partition — the public DB's ReferenceStore, the derived
//    ReferenceIndex, the GcSweeper and the PublicationService, all
//    over the object's own SQLite storage — and serves the
//    publication operations through its fetch handler. The front
//    door (src/worker.ts) routes /v1/publications/* to it behind the
//    same authenticated registry edge as the tenancy routes
//    (#15481), minting the publisher from the authenticated binding;
//    client-supplied publisher headers are stripped there and never
//    trusted here either — a call without the minted header fails
//    closed.
//
// 2. The GC sweep schedule. The Worker's scheduled handler calls
//    the internal sweep route once per cron tick for every supported
//    jurisdiction; the sweep consumes the public DB's reference
//    events into the index, marks, sweeps past-grace candidates
//    against the authoritative store, and then advances the CDN
//    epoch (PublicationService.advanceCdnEpoch) — the epoch advance
//    the design paces CDN invalidation by (publication.ts, design
//    section 6). The sweep route is reachable only through a stub
//    call the Worker itself constructs: the front door never routes
//    client paths under /v1/internal/publications/, and the route
//    additionally requires the sweep header the scheduled handler
//    sets.
//
// The publisher's authorized databases (the component E access
// check PublicationService.publish resolves through its caller) are
// resolved here as the public DB itself: in this scaffold the public
// DB is the authoritative store for public-partition references.
// Widening the resolution to per-tenant databases is component E's
// caller contract, and this method is the seam it lands on.

import {
  FailClosed,
  blobsBindingFor,
  parseBindingId,
  parseJurisdiction,
  type BlobsEnv,
  type Jurisdiction,
} from "./routing.ts";
import { parseContentId, ReferenceStore, type Partition } from "./references.ts";
import { ReferenceIndex } from "./reference-index.ts";
import { GcSweeper } from "./gc-sweep.ts";
import { PublicationService } from "./publication.ts";
import { R2ObjectPlaneAdapter, type R2ListableBucket } from "./object-plane-r2.ts";
import type { ObjectPlaneAdapter } from "./object-plane.ts";

/** The authenticated publisher (a binding id), minted by the front
 *  door from the registry-checked binding context — the same trust
 *  posture as the tenancy actor headers (#15481). */
export const HDR_PUBLICATION_PUBLISHER = "x-publication-publisher";
/** Marks a GC sweep call constructed by the Worker's scheduled
 *  handler. Never set from a client path: the front door strips it
 *  and does not route the internal prefix at all. */
export const HDR_PUBLICATION_SWEEP = "x-publication-sweep";

const MAX_BODY_BYTES = 4096;
const PATH_PREFIX = "/v1/publications/";
const SWEEP_PATH = "/v1/internal/publications/gc-sweep";
const TEXT_ENCODER = new TextEncoder();
const UTF8_DECODER = new TextDecoder("utf-8", { fatal: true });

export interface PublicPlaneEnv extends BlobsEnv {
  /** HMAC key for read capabilities and (unless PUBLICATION_CDN_KEY
   *  is also set) CDN paths, provisioned as a secret. Unset or empty
   *  leaves the whole plane unavailable: the R2 adapter refuses to
   *  construct without a key because capability verification would
   *  be vacuous. */
  PUBLICATION_CAPABILITY_KEY?: string;
  PUBLICATION_CDN_KEY?: string;
}

/** Caller-constructed ports for the plane (the
 * migration-coordinator ports shape). Production passes nothing:
 * the R2 adapter is built from the jurisdiction's bucket binding.
 * Tests pass a fake adapter — in particular a CDN-eligible one,
 * a replica class the R2 adapter does not declare (its CDN paths
 * fail closed 409 until a CDN-eligible replica class exists). */
export interface PublicPlaneOverrides {
  adapter?: ObjectPlaneAdapter;
}

interface SqlStorage {
  exec(query: string, ...params: unknown[]): { toArray(): Record<string, unknown>[] };
}
interface DOState {
  id: { name?: string; jurisdiction?: string };
  storage: { sql: SqlStorage };
  blockConcurrencyWhile<T>(fn: () => Promise<T>): Promise<T>;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function keyBytes(raw: string | undefined): Uint8Array | null {
  if (typeof raw !== "string" || raw.length === 0) return null;
  return TEXT_ENCODER.encode(raw);
}

/** Bounded JSON-object body reader, the migration-operator shape:
 *  a declared or streamed body over the cap fails closed before any
 *  route logic reads it. */
async function bodyObject(req: Request): Promise<Record<string, unknown>> {
  const declared = req.headers.get("content-length");
  if (declared !== null) {
    const trimmed = declared.trim();
    if (!/^\d+$/.test(trimmed)) {
      throw new FailClosed(400, "invalid_body", "content-length must be a non-negative integer");
    }
    if (Number(trimmed) > MAX_BODY_BYTES) {
      throw new FailClosed(413, "body_too_large", "publication request body exceeds 4096 bytes");
    }
  }
  const reader = req.body?.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  if (reader) {
    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        size += value.byteLength;
        if (size > MAX_BODY_BYTES) {
          await reader.cancel().catch(() => {});
          throw new FailClosed(413, "body_too_large", "publication request body exceeds 4096 bytes");
        }
        chunks.push(value);
      }
    } finally {
      reader.releaseLock();
    }
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  let value: unknown;
  try {
    value = JSON.parse(UTF8_DECODER.decode(bytes));
  } catch {
    throw new FailClosed(400, "invalid_body", "publication request body must be JSON");
  }
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new FailClosed(400, "invalid_body", "publication request body must be a JSON object");
  }
  return value as Record<string, unknown>;
}

function exactKeys(value: Record<string, unknown>, keys: string[]): void {
  if (
    Object.keys(value).some((key) => !keys.includes(key)) ||
    keys.some((key) => !Object.prototype.hasOwnProperty.call(value, key))
  ) {
    throw new FailClosed(400, "invalid_body", `request body must contain exactly: ${keys.join(", ")}`);
  }
}

function stringField(value: Record<string, unknown>, key: string): string {
  const raw = value[key];
  if (typeof raw !== "string" || raw.length === 0) {
    throw new FailClosed(400, "invalid_body", `request body field ${key} must be a non-empty string`);
  }
  return raw;
}

export class PublicPlaneDO {
  private state: DOState;
  private env: PublicPlaneEnv;
  private ready: Promise<void>;
  private gate: Promise<void> = Promise.resolve();
  /** The jurisdiction this object serves: its name is the
   *  jurisdiction, set by the routing module's stub helper. Null
   *  when the name is not a supported jurisdiction — every route
   *  then fails closed. */
  private jurisdiction: Jurisdiction | null;
  private partition: Partition | null = null;
  private publicDb: ReferenceStore | null = null;
  private index: ReferenceIndex | null = null;
  private gc: GcSweeper | null = null;
  private publication: PublicationService | null = null;
  /** Why the plane cannot serve, when construction failed closed
   *  (missing capability key, missing bucket). Recorded once and
   *  re-thrown per request so the object stays constructible. */
  private unavailable: FailClosed | null = null;

  constructor(state: DOState, env: PublicPlaneEnv, overrides: PublicPlaneOverrides = {}) {
    this.state = state;
    this.env = env;
    try {
      this.jurisdiction = parseJurisdiction(state.id.name ?? null);
    } catch {
      this.jurisdiction = null;
    }
    this.ready = state.blockConcurrencyWhile(async () => {
      if (this.jurisdiction === null) return;
      const partition: Partition = { jurisdiction: this.jurisdiction, tier: "public" };
      this.partition = partition;
      const sql = this.state.storage.sql;
      try {
        const capabilityKey = keyBytes(env.PUBLICATION_CAPABILITY_KEY);
        if (capabilityKey === null) {
          throw new FailClosed(
            503,
            "publication_unavailable",
            "PUBLICATION_CAPABILITY_KEY is not provisioned; the public plane fails closed",
          );
        }
        let adapter: ObjectPlaneAdapter;
        if (overrides.adapter !== undefined) {
          const supplied = overrides.adapter.partition;
          if (supplied.jurisdiction !== partition.jurisdiction || supplied.tier !== partition.tier) {
            throw new FailClosed(
              503,
              "publication_unavailable",
              "the supplied object-plane adapter serves a different partition; failing closed",
            );
          }
          adapter = overrides.adapter;
        } else {
          const bucket = blobsBindingFor(env, this.jurisdiction) as R2ListableBucket;
          adapter = new R2ObjectPlaneAdapter({ bucket, partition, capabilityKey });
        }
        const publicDb = new ReferenceStore(sql, { dbId: `public-${this.jurisdiction}`, partition, isPublicDb: true });
        publicDb.ensureSchema();
        const index = new ReferenceIndex(sql, { partition });
        index.ensureSchema();
        const gc = new GcSweeper(sql, { partition, index, adapter, locator: `r2/${this.jurisdiction}` });
        gc.ensureSchema();
        const cdnKey = keyBytes(env.PUBLICATION_CDN_KEY);
        const publication = new PublicationService(sql, {
          publicDb,
          adapter,
          capabilityKey,
          ...(cdnKey === null ? {} : { cdnKey }),
        });
        publication.ensureSchema();
        this.publicDb = publicDb;
        this.index = index;
        this.gc = gc;
        this.publication = publication;
      } catch (e) {
        this.unavailable =
          e instanceof FailClosed
            ? e
            : new FailClosed(503, "publication_unavailable", "the public plane failed to initialise; failing closed");
      }
    });
  }

  // -- plumbing ----------------------------------------------------

  /** The serialisation gate, the TenantOpsDO shape ("the object is
   *  the lock"): publish/unpublish/sweep transitions for one public
   *  partition never interleave. */
  private async serialized<T>(fn: () => Promise<T>): Promise<T> {
    let release!: () => void;
    const next = new Promise<void>((resolve) => {
      release = resolve;
    });
    const prev = this.gate;
    this.gate = next;
    await prev;
    try {
      return await fn();
    } finally {
      release();
    }
  }

  private plane(): { publicDb: ReferenceStore; index: ReferenceIndex; gc: GcSweeper; publication: PublicationService } {
    if (this.jurisdiction === null || this.partition === null) {
      throw new FailClosed(
        503,
        "public_plane_misnamed",
        "this object's name is not a supported jurisdiction; failing closed",
      );
    }
    if (this.unavailable !== null) throw this.unavailable;
    if (this.publicDb === null || this.index === null || this.gc === null || this.publication === null) {
      throw new FailClosed(503, "publication_unavailable", "the public plane is not initialised; failing closed");
    }
    return { publicDb: this.publicDb, index: this.index, gc: this.gc, publication: this.publication };
  }

  /** The publisher's authorized databases for the component E
   *  access check: the public DB, this scaffold's authoritative
   *  store for public-partition references (see the module
   *  header). */
  private authorizedDbs(publicDb: ReferenceStore): ReferenceStore[] {
    return [publicDb];
  }

  private publisher(req: Request): string {
    const raw = req.headers.get(HDR_PUBLICATION_PUBLISHER);
    if (raw === null) {
      throw new FailClosed(
        401,
        "publisher_required",
        "no minted publisher context; the publication routes answer only the front door's authenticated edge",
      );
    }
    return parseBindingId(raw);
  }

  // -- routes --------------------------------------------------------

  private async publish(req: Request): Promise<Response> {
    const { publicDb, publication } = this.plane();
    const publisher = this.publisher(req);
    const body = await bodyObject(req);
    exactKeys(body, ["content_id"]);
    const result = await publication.publish({
      contentId: stringField(body, "content_id"),
      publisher,
      authorizedDbs: this.authorizedDbs(publicDb),
    });
    return json(
      { publication_id: result.publicationId, content_id: result.contentId, created: result.created },
      result.created ? 201 : 200,
    );
  }

  private async unpublish(req: Request): Promise<Response> {
    const { publication } = this.plane();
    const publisher = this.publisher(req);
    const body = await bodyObject(req);
    exactKeys(body, ["publication_id"]);
    const result = publication.unpublish(stringField(body, "publication_id"), { actor: publisher });
    return json({ removed: result.removed, cdn_invalid_after_epoch: result.cdnInvalidAfterEpoch });
  }

  private async mint(req: Request): Promise<Response> {
    this.publisher(req);
    const { publication } = this.plane();
    const body = await bodyObject(req);
    exactKeys(body, ["content_id"]);
    const capability = await publication.mintPublicCapability({ contentId: stringField(body, "content_id") });
    return json({
      content_id: capability.contentId,
      jurisdiction: capability.jurisdiction,
      sensitivity_tier: capability.sensitivityTier,
      operation: capability.operation,
      expires_at: capability.expiresAt,
      ...(capability.rangeStart === undefined
        ? {}
        : { range_start: capability.rangeStart, range_end: capability.rangeEnd }),
      mac: capability.mac,
    });
  }

  private async read(req: Request, rawContentId: string): Promise<Response> {
    this.publisher(req);
    const { publication } = this.plane();
    const contentId = parseContentId(rawContentId);
    const etag = `"${contentId}"`;
    // Publications are revocable/unpublishable by contentId, so avoid immutable
    // 1-year caching here; epoch-gated immutable delivery awaits a CDN-eligible adapter.
    const headers: Record<string, string> = {
      "cache-control": "public, max-age=60, must-revalidate",
      "x-content-type-options": "nosniff",
      etag,
      "x-content-id": contentId,
    };
    const ifNoneMatch = req.headers.get("if-none-match");
    if (ifNoneMatch) {
      const matched = ifNoneMatch
        .split(",")
        .map((tag) => tag.trim())
        .some((tag) => tag === "*" || tag === etag || tag === `W/${etag}`);
      if (matched) {
        // Confirm publication is still live without reading object bytes from R2.
        await publication.mintPublicCapability({ contentId });
        return new Response(null, { status: 304, headers });
      }
    }
    const result = await publication.readPublishedStream(contentId);
    headers["x-size-bytes"] = String(result.head.sizeBytes);
    return new Response(result.body as BodyInit, {
      status: 200,
      headers: {
        "content-type": "application/octet-stream",
        ...headers,
      },
    });
  }

  private async cdnPath(req: Request): Promise<Response> {
    this.publisher(req);
    const { publication } = this.plane();
    const body = await bodyObject(req);
    exactKeys(body, ["content_id"]);
    const path = await publication.cdnPath(stringField(body, "content_id"));
    return json({
      url: path.url,
      publication_id: path.publicationId,
      epoch: path.epoch,
      expires_at: path.expiresAt,
    });
  }

  private async verifyCdn(req: Request): Promise<Response> {
    this.publisher(req);
    const { publication } = this.plane();
    const body = await bodyObject(req);
    exactKeys(body, ["url"]);
    const verified = await publication.verifyCdnPath(stringField(body, "url"));
    return json({ content_id: verified.contentId, publication_id: verified.publicationId });
  }

  /** One GC sweep epoch for this partition, ending in the CDN
   *  epoch advance that paces CDN invalidation for everything
   *  unpublished so far (design section 6). */
  private async gcSweep(req: Request): Promise<Response> {
    if (req.headers.get(HDR_PUBLICATION_SWEEP) !== "1") {
      throw new FailClosed(404, "not_found", "no such publication route");
    }
    const { publicDb, index, gc, publication } = this.plane();
    index.consume(publicDb);
    const mark = gc.mark();
    const sweep = await gc.sweep([publicDb]);
    const cdnEpoch = publication.advanceCdnEpoch();
    return json({
      gc_epoch: mark.epoch,
      marked: mark.marked,
      cleared: mark.cleared,
      rescued: sweep.rescued,
      deleted: sweep.deleted,
      waiting: sweep.waiting,
      cdn_epoch: cdnEpoch,
    });
  }

  async fetch(req: Request): Promise<Response> {
    await this.ready;
    const path = new URL(req.url).pathname;
    if (req.method === "GET" && path.startsWith(`${PATH_PREFIX}read/`)) {
      try {
        return await this.read(req, path.slice(`${PATH_PREFIX}read/`.length));
      } catch (e) {
        if (e instanceof FailClosed) return json({ error: e.code, message: e.message }, e.status);
        throw e;
      }
    }
    return this.serialized(async () => {
      try {
        if (req.method === "POST" && path === SWEEP_PATH) return await this.gcSweep(req);
        if (req.method === "POST" && path === `${PATH_PREFIX}publish`) return await this.publish(req);
        if (req.method === "POST" && path === `${PATH_PREFIX}unpublish`) return await this.unpublish(req);
        if (req.method === "POST" && path === `${PATH_PREFIX}mint`) return await this.mint(req);
        if (req.method === "POST" && path === `${PATH_PREFIX}cdn-path`) return await this.cdnPath(req);
        if (req.method === "POST" && path === `${PATH_PREFIX}verify-cdn`) return await this.verifyCdn(req);
        // Unknown routes fail explicitly, never fall through.
        throw new FailClosed(404, "not_found", "no such publication route");
      } catch (e) {
        if (e instanceof FailClosed) return json({ error: e.code, message: e.message }, e.status);
        throw e;
      }
    });
  }
}
