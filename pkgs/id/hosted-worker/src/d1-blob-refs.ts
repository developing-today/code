// The D1-backed blob-reference record (#15538, blob references slice).
//
// Design #15482 §3.3 places blob _references_ in the tenant database's
// content layer: a user may read an object iff their database holds a
// reference to it (or it is public-published). Under the 2026-11-26
// ruling that tenant database is a per-tenant D1 database, so this
// record lives there, beside the event log in `d1-bridge-store.ts`.
//
// As with D1BridgeStore, the caller passes the tenant's own D1 binding
// in and the store never names another tenant's database. Bytes never
// move: they stay in R2, and this record does not place them.
//
// The UserDO's `blobs` table stays as a rebuildable serving index so
// the hot-path reference check remains local to the object serving the
// request. `reconcileServingIndex` compares that index with this
// record and returns the rows to add, drop or correct; the record is
// authoritative wherever the two disagree.
//
// Oracle: a reference recorded through one tenant's binding is read,
// listed and removed through that binding only; a second tenant's
// binding sees nothing; reconcile rebuilds the serving index from the
// record exactly.

import type { D1Binding } from "./d1-bridge-store.ts";

/** One blob reference, as the UserDO `blobs` table and the D1 record
 * both hold it. `owner` is the binding id that uploaded it. */
export interface BlobRef {
  hash: string;
  size: number;
  owner: string;
  created_at: string;
}

/** What the serving index must change to match the record. */
export interface ServingIndexPlan {
  /** In the record, missing from the index. */
  add: BlobRef[];
  /** In the index, not in the record: the user no longer holds them. */
  drop: string[];
  /** In both with a different size or owner: replace with the record's row. */
  fix: BlobRef[];
}

export const D1_BLOB_REF_SCHEMA: readonly string[] = [
  `CREATE TABLE IF NOT EXISTS blob_refs (
     hash TEXT PRIMARY KEY, size INTEGER NOT NULL,
     owner TEXT NOT NULL, created_at TEXT NOT NULL)`,
];

const HASH = /^[0-9a-f]{64}$/;

function checkRef(ref: BlobRef): void {
  if (typeof ref.hash !== "string" || !HASH.test(ref.hash)) {
    throw new Error("malformed blob reference: hash must be 64 lowercase hex characters");
  }
  if (!Number.isSafeInteger(ref.size) || ref.size < 0) {
    throw new Error("malformed blob reference: size must be a non-negative integer");
  }
  if (typeof ref.owner !== "string" || ref.owner.length === 0) {
    throw new Error("malformed blob reference: owner is required");
  }
  if (typeof ref.created_at !== "string" || ref.created_at.length === 0) {
    throw new Error("malformed blob reference: created_at is required");
  }
}

function rowToRef(row: Record<string, unknown>): BlobRef {
  return {
    hash: String(row.hash),
    size: Number(row.size),
    owner: String(row.owner),
    created_at: String(row.created_at),
  };
}

const DEFAULT_BATCH_CHUNK_SIZE = 100;
export const DEFAULT_LIST_PAGE_LIMIT = 500;

/** Result summary of a batched insert into `blob_refs`. `created` and `present`
 * are `null` only when the D1 binding omitted per-statement result rows. */
export interface BlobRefBatchResult {
  created: number | null;
  present: number | null;
  submitted: number;
}

/** Result summary of a batched delete from `blob_refs`. `removed` and `missing`
 * are `null` only when the D1 binding omitted per-statement result rows. */
export interface BlobRefRemoveBatchResult {
  removed: number | null;
  missing: number | null;
  submitted: number;
}

/** Keyset pagination parameters for `D1BlobRefStore.listPage`. */
export interface BlobRefPageOptions {
  /** Exclusive lower bound hash (64 lowercase hex). Omit for the first page. */
  afterHash?: string;
  /** Maximum rows to return (default `DEFAULT_LIST_PAGE_LIMIT`). */
  limit?: number;
}

/** One keyset-paginated slice of `blob_refs`, ordered by hash. */
export interface BlobRefPage {
  items: BlobRef[];
  hasMore: boolean;
  nextAfterHash: string | null;
}

/** Aggregate storage telemetry for a tenant's `blob_refs` table. */
export interface BlobRefStats {
  count: number;
  totalBytes: number;
}

function isD1StatementResult(entry: unknown): entry is { results?: unknown[]; meta?: { changes?: number } } {
  if (typeof entry !== "object" || entry === null) return false;
  const row = entry as { results?: unknown; meta?: { changes?: unknown } };
  return Array.isArray(row.results) || typeof row.meta?.changes === "number";
}

function d1ResultInserted(entry: { results?: unknown[]; meta?: { changes?: number } }): boolean {
  if (Array.isArray(entry.results)) return entry.results.length > 0;
  return typeof entry.meta?.changes === "number" && entry.meta.changes > 0;
}

export class D1BlobRefStore {
  constructor(private readonly db: D1Binding) {
    if (!db || typeof db.prepare !== "function") {
      throw new Error("D1BlobRefStore requires a per-tenant D1 binding");
    }
  }

  async ensureSchema(): Promise<void> {
    for (const statement of D1_BLOB_REF_SCHEMA) {
      await this.db.prepare(statement).run();
    }
  }

  /** Record a reference. Content-addressed: a second record of the same
   * hash keeps the first row, as the UserDO insert does, and reports
   * whether this call created it atomically in a single D1 round-trip. */
  async record(ref: BlobRef): Promise<{ created: boolean }> {
    checkRef(ref);
    const inserted = await this.db
      .prepare(
        "INSERT INTO blob_refs (hash, size, owner, created_at) VALUES (?, ?, ?, ?) ON CONFLICT(hash) DO NOTHING RETURNING hash",
      )
      .bind(ref.hash, ref.size, ref.owner, ref.created_at)
      .first<{ hash: string }>();
    return { created: inserted !== null };
  }

  /** Record multiple references using chunked `D1.batch()` calls.
   * Content-addressed: existing hashes keep their first row. Every ref
   * is validated before any batch executes. */
  async recordBatch(refs: readonly BlobRef[], chunkSize = DEFAULT_BATCH_CHUNK_SIZE): Promise<BlobRefBatchResult> {
    if (!Number.isSafeInteger(chunkSize) || chunkSize < 1) {
      throw new Error("batch chunk size must be a positive safe integer");
    }
    for (const ref of refs) checkRef(ref);
    if (refs.length === 0) return { created: 0, present: 0, submitted: 0 };

    let created = 0;
    let exactResults = true;
    for (let i = 0; i < refs.length; i += chunkSize) {
      const chunk = refs.slice(i, i + chunkSize);
      const statements = chunk.map((ref) =>
        this.db
          .prepare(
            "INSERT INTO blob_refs (hash, size, owner, created_at) VALUES (?, ?, ?, ?) ON CONFLICT(hash) DO NOTHING RETURNING hash",
          )
          .bind(ref.hash, ref.size, ref.owner, ref.created_at),
      );
      const results = await this.db.batch<unknown>(statements);
      if (results.length !== chunk.length || !results.every(isD1StatementResult)) {
        exactResults = false;
        continue;
      }
      if (exactResults) {
        for (const entry of results) {
          if (d1ResultInserted(entry)) created++;
        }
      }
    }
    if (!exactResults) {
      return { created: null, present: null, submitted: refs.length };
    }
    return { created, present: refs.length - created, submitted: refs.length };
  }

  async get(hash: string): Promise<BlobRef | null> {
    const row = await this.db
      .prepare("SELECT hash, size, owner, created_at FROM blob_refs WHERE hash = ?")
      .bind(hash)
      .first<Record<string, unknown>>();
    return row === null ? null : rowToRef(row);
  }

  /** Fetch multiple blob references in chunked `IN (...)` queries to avoid
   *  N sequential D1 round-trips. Validates and deduplicates all hashes
   *  upfront and caps each chunk at D1's 100-parameter query ceiling. */
  async getBatch(hashes: readonly string[], chunkSize = DEFAULT_BATCH_CHUNK_SIZE): Promise<Map<string, BlobRef>> {
    if (!Number.isSafeInteger(chunkSize) || chunkSize < 1 || chunkSize > DEFAULT_BATCH_CHUNK_SIZE) {
      throw new Error(`batch chunk size must be a safe integer between 1 and ${DEFAULT_BATCH_CHUNK_SIZE}`);
    }
    const unique: string[] = [];
    const seen = new Set<string>();
    for (const hash of hashes) {
      if (typeof hash !== "string" || !HASH.test(hash)) {
        throw new Error("malformed blob reference: hash must be 64 lowercase hex characters");
      }
      if (!seen.has(hash)) {
        seen.add(hash);
        unique.push(hash);
      }
    }
    const out = new Map<string, BlobRef>();
    if (unique.length === 0) return out;

    for (let i = 0; i < unique.length; i += chunkSize) {
      const chunk = unique.slice(i, i + chunkSize);
      const placeholders = chunk.map(() => "?").join(", ");
      const { results } = await this.db
        .prepare(`SELECT hash, size, owner, created_at FROM blob_refs WHERE hash IN (${placeholders})`)
        .bind(...chunk)
        .all<Record<string, unknown>>();
      for (const row of results) {
        const ref = rowToRef(row);
        out.set(ref.hash, ref);
      }
    }
    return out;
  }

  /** Check existence of multiple blob hashes in chunked `IN (...)` queries
   *  without transferring size/owner/timestamp columns. */
  async hasBatch(hashes: readonly string[], chunkSize = DEFAULT_BATCH_CHUNK_SIZE): Promise<Set<string>> {
    if (!Number.isSafeInteger(chunkSize) || chunkSize < 1 || chunkSize > DEFAULT_BATCH_CHUNK_SIZE) {
      throw new Error(`batch chunk size must be a safe integer between 1 and ${DEFAULT_BATCH_CHUNK_SIZE}`);
    }
    const unique: string[] = [];
    const seen = new Set<string>();
    for (const hash of hashes) {
      if (typeof hash !== "string" || !HASH.test(hash)) {
        throw new Error("malformed blob reference: hash must be 64 lowercase hex characters");
      }
      if (!seen.has(hash)) {
        seen.add(hash);
        unique.push(hash);
      }
    }
    const present = new Set<string>();
    if (unique.length === 0) return present;

    for (let i = 0; i < unique.length; i += chunkSize) {
      const chunk = unique.slice(i, i + chunkSize);
      const placeholders = chunk.map(() => "?").join(", ");
      const { results } = await this.db
        .prepare(`SELECT hash FROM blob_refs WHERE hash IN (${placeholders})`)
        .bind(...chunk)
        .all<Record<string, unknown>>();
      for (const row of results) {
        present.add(String(row.hash));
      }
    }
    return present;
  }

  /** Remove a reference atomically in a single D1 round-trip. The R2
   * bytes are untouched: other tenants may reference the same content,
   * and reclamation is the GC's job. */
  async remove(hash: string): Promise<{ removed: boolean }> {
    const deleted = await this.db
      .prepare("DELETE FROM blob_refs WHERE hash = ? RETURNING hash")
      .bind(hash)
      .first<{ hash: string }>();
    return { removed: deleted !== null };
  }

  /** Remove multiple references using chunked `D1.batch()` calls.
   * Every hash is validated before any batch executes, and duplicate
   * hashes in the input are deduplicated so `submitted` reflects unique
   * hashes targeted. */
  async removeBatch(
    hashes: readonly string[],
    chunkSize = DEFAULT_BATCH_CHUNK_SIZE,
  ): Promise<BlobRefRemoveBatchResult> {
    if (!Number.isSafeInteger(chunkSize) || chunkSize < 1) {
      throw new Error("batch chunk size must be a positive safe integer");
    }
    const unique: string[] = [];
    const seen = new Set<string>();
    for (const hash of hashes) {
      if (typeof hash !== "string" || !HASH.test(hash)) {
        throw new Error("malformed blob reference: hash must be 64 lowercase hex characters");
      }
      if (!seen.has(hash)) {
        seen.add(hash);
        unique.push(hash);
      }
    }
    if (unique.length === 0) return { removed: 0, missing: 0, submitted: 0 };

    let removed = 0;
    let exactResults = true;
    for (let i = 0; i < unique.length; i += chunkSize) {
      const chunk = unique.slice(i, i + chunkSize);
      const statements = chunk.map((hash) =>
        this.db.prepare("DELETE FROM blob_refs WHERE hash = ? RETURNING hash").bind(hash),
      );
      const results = await this.db.batch<unknown>(statements);
      if (results.length !== chunk.length || !results.every(isD1StatementResult)) {
        exactResults = false;
        continue;
      }
      if (exactResults) {
        for (const entry of results) {
          if (d1ResultInserted(entry)) removed++;
        }
      }
    }
    if (!exactResults) {
      return { removed: null, missing: null, submitted: unique.length };
    }
    return { removed, missing: unique.length - removed, submitted: unique.length };
  }

  /** Every reference, ordered by hash. */
  async list(): Promise<BlobRef[]> {
    const { results } = await this.db
      .prepare("SELECT hash, size, owner, created_at FROM blob_refs ORDER BY hash")
      .all<Record<string, unknown>>();
    return results.map(rowToRef);
  }

  /** Keyset-paginated listing ordered by hash without `OFFSET` scans. */
  async listPage(opts: BlobRefPageOptions = {}): Promise<BlobRefPage> {
    const limit = opts.limit ?? DEFAULT_LIST_PAGE_LIMIT;
    if (!Number.isSafeInteger(limit) || limit < 1) {
      throw new Error("page limit must be a positive safe integer");
    }
    const afterHash = opts.afterHash;
    if (afterHash !== undefined && (typeof afterHash !== "string" || !HASH.test(afterHash))) {
      throw new Error("malformed pagination cursor: afterHash must be 64 lowercase hex characters");
    }
    const { results } =
      afterHash === undefined
        ? await this.db
            .prepare("SELECT hash, size, owner, created_at FROM blob_refs ORDER BY hash LIMIT ?")
            .bind(limit + 1)
            .all<Record<string, unknown>>()
        : await this.db
            .prepare("SELECT hash, size, owner, created_at FROM blob_refs WHERE hash > ? ORDER BY hash LIMIT ?")
            .bind(afterHash, limit + 1)
            .all<Record<string, unknown>>();
    const hasMore = results.length > limit;
    const items = (hasMore ? results.slice(0, limit) : results).map(rowToRef);
    const nextAfterHash = hasMore && items.length > 0 ? items[items.length - 1].hash : null;
    return { items, hasMore, nextAfterHash };
  }

  /** Aggregate row count and total referenced bytes in a single query. */
  async stats(): Promise<BlobRefStats> {
    const row = await this.db
      .prepare("SELECT COUNT(*) AS count, COALESCE(SUM(size), 0) AS total_bytes FROM blob_refs")
      .first<Record<string, unknown>>();
    return {
      count: Number(row?.count ?? 0),
      totalBytes: Number(row?.total_bytes ?? 0),
    };
  }
}

/** Compare the UserDO serving index with the D1 record. The record wins:
 * rows only in the record are added, rows only in the index are
 * dropped, and rows whose size or owner differ are replaced. Each list
 * is ordered by hash. */
export function reconcileServingIndex(record: readonly BlobRef[], index: readonly BlobRef[]): ServingIndexPlan {
  const inIndex = new Map<string, BlobRef>();
  for (const r of index) inIndex.set(r.hash, r);
  const inRecord = new Map<string, BlobRef>();
  for (const r of record) inRecord.set(r.hash, r);
  const add: BlobRef[] = [];
  const fix: BlobRef[] = [];
  for (const ref of inRecord.values()) {
    const served = inIndex.get(ref.hash);
    if (served === undefined) add.push(ref);
    else if (served.size !== ref.size || served.owner !== ref.owner) fix.push(ref);
  }
  const drop: string[] = [];
  for (const r of inIndex.values()) {
    if (!inRecord.has(r.hash)) drop.push(r.hash);
  }
  const byHash = (a: BlobRef, b: BlobRef) => (a.hash < b.hash ? -1 : a.hash > b.hash ? 1 : 0);
  return { add: add.sort(byHash), drop: drop.sort(), fix: fix.sort(byHash) };
}

/** A blob-reference rehome that refused: a conflicting record row,
 * or a copy that did not verify. Nothing about the bytes is wrong. */
export class BlobRefRehomeError extends Error {
  constructor(
    readonly code: "rehome_blob_ref_conflict" | "rehome_blob_ref_mismatch",
    message: string,
  ) {
    super(message);
    this.name = "BlobRefRehomeError";
  }
}

/** What a blob-reference rehome did. */
export interface BlobRefRehomeReport {
  /** References this rehome wrote into the D1 record. */
  recorded: number;
  /** References the record already held, identically (written by a
   * bound UserDO's dual-write, or by an earlier run of this rehome). */
  present: number;
}

/** Copy a DO-resident tenant's blob references (its UserDO `blobs`
 * rows) into its D1 record, then verify (#15538 rehome). The record
 * becomes authoritative afterwards, so the copy must be exact: every
 * serving-index row must end up in the record with the same size and
 * owner. A record row for the same hash with a different size or
 * owner is a conflict the rehome refuses rather than resolves, before
 * writing anything. Rows the record holds that the index lacks are
 * left alone: they are references the index has not caught up with,
 * and `reconcileServingIndex` adds them. Bytes never move. Running it
 * again is harmless: rows already present are counted, not rewritten. */
export async function rehomeBlobRefs(index: readonly BlobRef[], record: D1BlobRefStore): Promise<BlobRefRehomeReport> {
  if (index.length === 0) {
    return { recorded: 0, present: 0 };
  }
  const byHash = new Map<string, BlobRef>();
  for (const ref of index) {
    checkRef(ref);
    const existing = byHash.get(ref.hash);
    if (existing !== undefined && (existing.size !== ref.size || existing.owner !== ref.owner)) {
      throw new BlobRefRehomeError(
        "rehome_blob_ref_conflict",
        `blob-reference rehome refused: the serving index contains conflicting duplicate entries for ${ref.hash}`,
      );
    }
    byHash.set(ref.hash, ref);
  }
  const uniqueHashes = [...byHash.keys()];
  const before = await record.getBatch(uniqueHashes);
  const conflicts = index.filter((r) => {
    const held = before.get(r.hash);
    return held !== undefined && (held.size !== r.size || held.owner !== r.owner);
  });
  if (conflicts.length > 0) {
    throw new BlobRefRehomeError(
      "rehome_blob_ref_conflict",
      `blob-reference rehome refused: the D1 record holds ${conflicts.length} reference(s) with a different size or owner (first ${conflicts[0].hash})`,
    );
  }
  let present = 0;
  const seenMissing = new Set<string>();
  const missing: BlobRef[] = [];
  for (const ref of index) {
    if (before.has(ref.hash) || seenMissing.has(ref.hash)) {
      present++;
      continue;
    }
    seenMissing.add(ref.hash);
    missing.push(ref);
  }
  // When every serving-index ref is already present in `before` with matching
  // size and owner, no write is needed and a second batch read is redundant.
  if (missing.length === 0) {
    return { recorded: 0, present };
  }
  const batch = await record.recordBatch(missing);
  const after = [...(await record.getBatch(uniqueHashes)).values()];
  const plan = reconcileServingIndex(after, index);
  if (plan.drop.length > 0 || plan.fix.length > 0) {
    throw new BlobRefRehomeError(
      "rehome_blob_ref_mismatch",
      `blob-reference rehome did not verify: ${plan.drop.length} reference(s) missing from the D1 record, ${plan.fix.length} differing`,
    );
  }
  if (batch.created !== null) {
    return {
      recorded: batch.created,
      present: present + (missing.length - batch.created),
    };
  }
  return { recorded: missing.length, present };
}
