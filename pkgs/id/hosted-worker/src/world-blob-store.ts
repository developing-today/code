import { FailClosed, parseBindingId } from "./routing.ts";
import { parseContentId } from "./references.ts";
import {
  worldBlobObjectKey,
  worldBlobsBindingFor,
  type WorldBlobBucket,
  type WorldBlobOwner,
  type WorldBlobsEnv,
} from "./world-blob-plane.ts";

export type WorldBlobOperation = "write" | "read" | "remove" | "gc";
export interface WorldBlobActor {
  bindingId: string;
}

/** Options for bounded, cancellable world blob garbage collection. */
export interface WorldBlobCollectOptions {
  now?: string;
  graceMs?: number;
  /** Maximum R2 object deletes to execute in one sweep (undefined = unbounded). */
  maxDeletes?: number;
  /** Maximum R2 list pages to scan in one sweep (undefined = unbounded). */
  maxPages?: number;
  /** Optional abort signal checked between pages and before each R2 delete. */
  signal?: AbortSignal;
  /** Max concurrent R2 deletes per wave (positive safe integer, default 1). */
  deleteConcurrency?: number;
}

/** Structured telemetry returned by `collectWithReport`. */
export interface WorldBlobCollectReport {
  marked: number;
  deleted: number;
  scanned: number;
  live: number;
  pendingGrace: number;
  staleCandidatesCleared: number;
  truncated: boolean;
  aborted: boolean;
  pagesListed: number;
}

/** Cumulative in-memory operational counters for one `WorldBlobStore` instance. */
export interface WorldBlobStoreStats {
  puts: number;
  sameWriterDedupHits: number;
  crossWriterDedupHits: number;
  selfHeals: number;
  reads: number;
  removals: number;
  gcRuns: number;
  gcMarked: number;
  gcDeleted: number;
  gcTruncated: number;
  gcAborted: number;
}
export type WorldBlobAuthorize = (
  actor: WorldBlobActor | null,
  world: WorldBlobOwner,
  operation: WorldBlobOperation,
  contentId: string | null,
) => boolean | Promise<boolean>;

interface SqlStorage {
  exec(query: string, ...params: unknown[]): { toArray(): Record<string, unknown>[] };
}

const SQL_GATES = new WeakMap<object, Promise<void>>();

export const WORLD_BLOB_STORE_SCHEMA: readonly string[] = [
  `CREATE TABLE IF NOT EXISTS world_blob_reference (
    reference_id TEXT PRIMARY KEY,
    jurisdiction TEXT NOT NULL,
    world_name TEXT NOT NULL,
    content_id TEXT NOT NULL,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    tombstoned_at TEXT
  )`,
  `CREATE UNIQUE INDEX IF NOT EXISTS world_blob_reference_one_live
    ON world_blob_reference (jurisdiction, world_name, content_id, created_by)
    WHERE tombstoned_at IS NULL`,
  `CREATE INDEX IF NOT EXISTS world_blob_reference_live_by_object
    ON world_blob_reference (jurisdiction, world_name, content_id, tombstoned_at)`,
  `CREATE TABLE IF NOT EXISTS world_blob_gc_candidate (
    jurisdiction TEXT NOT NULL,
    world_name TEXT NOT NULL,
    content_id TEXT NOT NULL,
    candidate_at TEXT NOT NULL,
    PRIMARY KEY (jurisdiction, world_name, content_id)
  )`,
];

function randomId(): string {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * World-owned blob operations over one immutable world and its jurisdiction's
 * bucket. Construct this only after resolving the world from the local catalog
 * and selecting its bucket with worldBlobsBindingFor. The caller supplies the
 * world membership check; every operation calls it before touching R2.
 *
 * Methods serialize by the owning Durable Object's SQL storage identity. That
 * fence keeps a new reference from racing the orphan grace/delete step; use one
 * DO per world and pass its SQL storage to every instance of this service.
 */
export class WorldBlobStore {
  private readonly sql: SqlStorage;
  private readonly world: WorldBlobOwner;
  private readonly bucket: WorldBlobBucket;
  private readonly authorize: WorldBlobAuthorize;
  private readonly metrics: WorldBlobStoreStats = {
    puts: 0,
    sameWriterDedupHits: 0,
    crossWriterDedupHits: 0,
    selfHeals: 0,
    reads: 0,
    removals: 0,
    gcRuns: 0,
    gcMarked: 0,
    gcDeleted: 0,
    gcTruncated: 0,
    gcAborted: 0,
  };

  constructor(opts: {
    sql: SqlStorage;
    world: WorldBlobOwner;
    env: WorldBlobsEnv;
    authorize: WorldBlobAuthorize;
  }) {
    if (!opts.authorize || typeof opts.authorize !== "function") {
      throw new FailClosed(503, "world_blob_authorizer_unavailable", "world blob authorization is not configured");
    }
    // Validate immutable identity at construction, before the first operation.
    worldBlobObjectKey(opts.world, "0".repeat(64));
    this.sql = opts.sql;
    this.world = { ...opts.world };
    this.bucket = worldBlobsBindingFor(opts.env, opts.world);
    this.authorize = opts.authorize;
    for (const statement of WORLD_BLOB_STORE_SCHEMA) this.sql.exec(statement);
  }

  private async exclusive<T>(work: () => Promise<T>): Promise<T> {
    let release!: () => void;
    const previous = SQL_GATES.get(this.sql as object) ?? Promise.resolve();
    const current = new Promise<void>((resolve) => {
      release = resolve;
    });
    SQL_GATES.set(this.sql as object, current);
    await previous;
    try {
      return await work();
    } finally {
      release();
      if (SQL_GATES.get(this.sql as object) === current) SQL_GATES.delete(this.sql as object);
    }
  }

  private async requireAuthorized(
    actor: WorldBlobActor | null,
    operation: WorldBlobOperation,
    contentId: string | null,
  ): Promise<string | null> {
    const bindingId = actor === null ? null : parseBindingId(actor.bindingId);
    if (!(await this.authorize(bindingId === null ? null : { bindingId }, this.world, operation, contentId))) {
      throw new FailClosed(403, "world_blob_forbidden", "world blob operation is not authorized");
    }
    return bindingId;
  }

  /** Put bytes, deduplicating within this world, then create an idempotent reference. */
  async put(
    bytes: Uint8Array,
    actor: WorldBlobActor,
    opts: { now?: string } = {},
  ): Promise<{ contentId: string; referenceId: string; created: boolean }> {
    return this.exclusive(async () => {
      if (!(bytes instanceof Uint8Array))
        throw new FailClosed(400, "invalid_blob", "world blob bytes must be a Uint8Array");
      const contentId = await sha256Hex(bytes);
      const createdBy = await this.requireAuthorized(actor, "write", contentId);
      if (createdBy === null)
        throw new FailClosed(403, "world_blob_forbidden", "world blob write requires an authenticated actor");
      this.metrics.puts++;
      const now = opts.now ?? new Date().toISOString();
      const existing = this.sql
        .exec(
          `SELECT reference_id FROM world_blob_reference
         WHERE jurisdiction = ? AND world_name = ? AND content_id = ? AND created_by = ? AND tombstoned_at IS NULL`,
          this.world.jurisdiction,
          this.world.name,
          contentId,
          createdBy,
        )
        .toArray()[0];
      const key = worldBlobObjectKey(this.world, contentId);
      if (existing) {
        // Avoid re-uploading identical bytes when the object already exists in R2;
        // still self-heal by writing if the replica is missing.
        if (await this.bucket.head(key)) {
          this.metrics.sameWriterDedupHits++;
          return { contentId, referenceId: String(existing.reference_id), created: false };
        }
        await this.bucket.put(key, bytes);
        this.metrics.selfHeals++;
        return { contentId, referenceId: String(existing.reference_id), created: false };
      }
      // Cross-writer deduplication within the same world: if another live
      // reference already exists and R2 holds the object, skip the redundant PUT
      // while still self-healing when the replica is missing.
      const otherLive = this.sql
        .exec(
          `SELECT 1 AS live FROM world_blob_reference
         WHERE jurisdiction = ? AND world_name = ? AND content_id = ? AND tombstoned_at IS NULL LIMIT 1`,
          this.world.jurisdiction,
          this.world.name,
          contentId,
        )
        .toArray()[0];
      if (otherLive) {
        if (await this.bucket.head(key)) {
          this.metrics.crossWriterDedupHits++;
        } else {
          await this.bucket.put(key, bytes);
          this.metrics.selfHeals++;
        }
      } else {
        // Same-world content addressing makes repeated puts converge on one key.
        await this.bucket.put(key, bytes);
      }
      const referenceId = randomId();
      this.sql.exec(
        `INSERT INTO world_blob_reference
         (reference_id, jurisdiction, world_name, content_id, created_by, created_at, tombstoned_at)
         VALUES (?, ?, ?, ?, ?, ?, NULL)`,
        referenceId,
        this.world.jurisdiction,
        this.world.name,
        contentId,
        createdBy,
        now,
      );
      this.sql.exec(
        `DELETE FROM world_blob_gc_candidate WHERE jurisdiction = ? AND world_name = ? AND content_id = ?`,
        this.world.jurisdiction,
        this.world.name,
        contentId,
      );
      return { contentId, referenceId, created: true };
    });
  }

  /** Read only after both membership authorization and a live world reference. */
  async read(contentId: string, actor: WorldBlobActor): Promise<Uint8Array> {
    return this.exclusive(async () => {
      const id = parseContentId(contentId);
      await this.requireAuthorized(actor, "read", id);
      const live = this.sql
        .exec(
          `SELECT 1 AS live FROM world_blob_reference
         WHERE jurisdiction = ? AND world_name = ? AND content_id = ? AND tombstoned_at IS NULL LIMIT 1`,
          this.world.jurisdiction,
          this.world.name,
          id,
        )
        .toArray()[0];
      if (!live) throw new FailClosed(404, "world_blob_not_found", "world blob not found");
      const object = await this.bucket.get(worldBlobObjectKey(this.world, id));
      if (!object)
        throw new FailClosed(503, "world_blob_integrity", "referenced world blob is missing from its partition");
      const bytes = new Uint8Array(await new Response(object.body).arrayBuffer());
      if ((await sha256Hex(bytes)) !== id)
        throw new FailClosed(503, "world_blob_integrity", "world blob bytes do not match their content id");
      this.metrics.reads++;
      return bytes;
    });
  }

  /** Revoke one writer's reference; bytes remain until fenced orphan collection. */
  async remove(referenceId: string, actor: WorldBlobActor, opts: { now?: string } = {}): Promise<boolean> {
    return this.exclusive(async () => {
      const bindingId = await this.requireAuthorized(actor, "remove", null);
      if (bindingId === null)
        throw new FailClosed(403, "world_blob_forbidden", "reference removal requires an authenticated actor");
      const row = this.sql
        .exec(
          `SELECT content_id, tombstoned_at FROM world_blob_reference
         WHERE reference_id = ? AND jurisdiction = ? AND world_name = ? AND created_by = ?`,
          referenceId,
          this.world.jurisdiction,
          this.world.name,
          bindingId,
        )
        .toArray()[0];
      if (!row) throw new FailClosed(404, "world_blob_reference_not_found", "world blob reference not found");
      if (row.tombstoned_at !== null) return false;
      const contentId = parseContentId(String(row.content_id));
      const now = opts.now ?? new Date().toISOString();
      this.sql.exec("UPDATE world_blob_reference SET tombstoned_at = ? WHERE reference_id = ?", now, referenceId);
      const live = this.sql
        .exec(
          `SELECT 1 AS live FROM world_blob_reference
         WHERE jurisdiction = ? AND world_name = ? AND content_id = ? AND tombstoned_at IS NULL LIMIT 1`,
          this.world.jurisdiction,
          this.world.name,
          contentId,
        )
        .toArray()[0];
      if (!live) {
        this.sql.exec(
          `INSERT OR IGNORE INTO world_blob_gc_candidate (jurisdiction, world_name, content_id, candidate_at) VALUES (?, ?, ?, ?)`,
          this.world.jurisdiction,
          this.world.name,
          contentId,
          now,
        );
      }
      this.metrics.removals++;
      return true;
    });
  }

  /** Snapshot of cumulative in-memory operational counters for this store instance. */
  stats(): WorldBlobStoreStats {
    return { ...this.metrics };
  }
  /** Count distinct live blobs referenced in this world via SQL index (no R2 list). */
  liveBlobCount(): number {
    const row = this.sql
      .exec(
        `SELECT COUNT(DISTINCT content_id) AS n FROM world_blob_reference
         WHERE jurisdiction = ? AND world_name = ? AND tombstoned_at IS NULL`,
        this.world.jurisdiction,
        this.world.name,
      )
      .toArray()[0];
    return Number(row?.n ?? 0);
  }

  /** Count blobs currently tracked in the GC candidate table for this world. */
  pendingCandidateCount(): number {
    const row = this.sql
      .exec(
        `SELECT COUNT(*) AS n FROM world_blob_gc_candidate
         WHERE jurisdiction = ? AND world_name = ?`,
        this.world.jurisdiction,
        this.world.name,
      )
      .toArray()[0];
    return Number(row?.n ?? 0);
  }

  /** Two-pass, grace-fenced collection with optional delete/page bounds and abort support. */
  async collectWithReport(opts: WorldBlobCollectOptions = {}): Promise<WorldBlobCollectReport> {
    return this.exclusive(async () => {
      await this.requireAuthorized(null, "gc", null);
      const now = opts.now ?? new Date().toISOString();
      const nowMs = Date.parse(now);
      const graceMs = opts.graceMs ?? 24 * 60 * 60 * 1000;
      if (!Number.isFinite(nowMs) || !Number.isSafeInteger(graceMs) || graceMs < 0) {
        throw new FailClosed(400, "invalid_gc_time", "world blob GC time or grace is invalid");
      }
      if (opts.maxDeletes !== undefined && (!Number.isSafeInteger(opts.maxDeletes) || opts.maxDeletes < 0)) {
        throw new FailClosed(400, "invalid_gc_budget", "world blob GC maxDeletes must be a non-negative safe integer");
      }
      if (opts.maxPages !== undefined && (!Number.isSafeInteger(opts.maxPages) || opts.maxPages < 1)) {
        throw new FailClosed(400, "invalid_gc_budget", "world blob GC maxPages must be a positive safe integer");
      }
      const deleteConcurrency = opts.deleteConcurrency ?? 1;
      if (!Number.isSafeInteger(deleteConcurrency) || deleteConcurrency < 1) {
        throw new FailClosed(
          400,
          "invalid_gc_budget",
          "world blob GC deleteConcurrency must be a positive safe integer",
        );
      }
      let marked = 0;
      let deleted = 0;
      let live = 0;
      let pendingGrace = 0;
      let staleCandidatesCleared = 0;
      let truncated = false;
      let aborted = false;
      let pagesListed = 0;
      const prefix = `worlds/${this.world.jurisdiction}/${this.world.name}/`;
      const keys: string[] = [];
      let cursor: string | undefined;
      do {
        if (opts.signal?.aborted) {
          aborted = true;
          truncated = true;
          break;
        }
        const page = await this.bucket.list({ prefix, ...(cursor ? { cursor } : {}) });
        pagesListed++;
        for (const object of page.objects) keys.push(object.key);
        cursor = page.truncated ? page.cursor : undefined;
        if (page.truncated && !cursor)
          throw new FailClosed(
            503,
            "world_blob_gc_listing_incomplete",
            "world blob listing did not return a continuation cursor",
          );
        if (cursor && opts.maxPages !== undefined && pagesListed >= opts.maxPages) {
          truncated = true;
          break;
        }
      } while (cursor);
      const contentIds = [
        ...new Set(
          keys.flatMap((key) => {
            if (!key.startsWith(prefix)) return [];
            const suffix = key.slice(prefix.length);
            try {
              return [parseContentId(suffix)];
            } catch {
              return [];
            }
          }),
        ),
      ].sort();
      // Batch-load live references and existing GC candidates once under the
      // exclusive lock instead of issuing per-object SQL queries and redundant
      // candidate deletes for healthy live blobs.
      const liveIds = new Set(
        this.sql
          .exec(
            `SELECT DISTINCT content_id FROM world_blob_reference
           WHERE jurisdiction = ? AND world_name = ? AND tombstoned_at IS NULL`,
            this.world.jurisdiction,
            this.world.name,
          )
          .toArray()
          .map((row) => String(row.content_id)),
      );
      const candidates = new Map(
        this.sql
          .exec(
            `SELECT content_id, candidate_at FROM world_blob_gc_candidate
           WHERE jurisdiction = ? AND world_name = ?`,
            this.world.jurisdiction,
            this.world.name,
          )
          .toArray()
          .map((row) => [String(row.content_id), String(row.candidate_at)] as const),
      );
      const readyToDelete: string[] = [];
      for (const contentId of contentIds) {
        if (liveIds.has(contentId)) {
          live++;
          if (candidates.has(contentId)) {
            this.sql.exec(
              "DELETE FROM world_blob_gc_candidate WHERE jurisdiction = ? AND world_name = ? AND content_id = ?",
              this.world.jurisdiction,
              this.world.name,
              contentId,
            );
            candidates.delete(contentId);
            staleCandidatesCleared++;
          }
          continue;
        }
        const candidateAt = candidates.get(contentId);
        if (candidateAt === undefined) {
          this.sql.exec(
            `INSERT INTO world_blob_gc_candidate (jurisdiction, world_name, content_id, candidate_at) VALUES (?, ?, ?, ?)`,
            this.world.jurisdiction,
            this.world.name,
            contentId,
            now,
          );
          candidates.set(contentId, now);
          marked++;
          continue;
        }
        const candidateMs = Date.parse(candidateAt);
        if (!Number.isFinite(candidateMs))
          throw new FailClosed(503, "world_blob_gc_state_invalid", "world blob GC candidate time is invalid");
        if (nowMs - candidateMs < graceMs) {
          pendingGrace++;
          continue;
        }
        if (opts.maxDeletes !== undefined && readyToDelete.length >= opts.maxDeletes) {
          truncated = true;
          continue;
        }
        readyToDelete.push(contentId);
      }
      // Exclusive lock + fresh live-reference snapshot above fence adds/removes
      // within this world's DO. Execute R2 deletes in bounded concurrent waves
      // and never delete by content id without its world prefix.
      for (let i = 0; i < readyToDelete.length; i += deleteConcurrency) {
        if (opts.signal?.aborted) {
          aborted = true;
          truncated = true;
          break;
        }
        const wave = readyToDelete.slice(i, i + deleteConcurrency);
        await Promise.all(wave.map((cid) => this.bucket.delete(worldBlobObjectKey(this.world, cid))));
        for (const cid of wave) {
          this.sql.exec(
            "DELETE FROM world_blob_gc_candidate WHERE jurisdiction = ? AND world_name = ? AND content_id = ?",
            this.world.jurisdiction,
            this.world.name,
            cid,
          );
          candidates.delete(cid);
          deleted++;
        }
      }
      this.metrics.gcRuns++;
      this.metrics.gcMarked += marked;
      this.metrics.gcDeleted += deleted;
      if (truncated) this.metrics.gcTruncated++;
      if (aborted) this.metrics.gcAborted++;
      return {
        marked,
        deleted,
        scanned: contentIds.length,
        live,
        pendingGrace,
        staleCandidatesCleared,
        truncated,
        aborted,
        pagesListed,
      };
    });
  }

  /** Two-pass, grace-fenced collection. Re-checks references immediately before delete. */
  async collect(opts: WorldBlobCollectOptions = {}): Promise<{ marked: number; deleted: number }> {
    const report = await this.collectWithReport(opts);
    return { marked: report.marked, deleted: report.deleted };
  }
}
