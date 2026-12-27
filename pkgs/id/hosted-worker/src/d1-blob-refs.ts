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
   * whether this call created it. */
  async record(ref: BlobRef): Promise<{ created: boolean }> {
    checkRef(ref);
    const prior = await this.get(ref.hash);
    if (prior !== null) return { created: false };
    await this.db
      .prepare("INSERT INTO blob_refs (hash, size, owner, created_at) VALUES (?, ?, ?, ?) ON CONFLICT(hash) DO NOTHING")
      .bind(ref.hash, ref.size, ref.owner, ref.created_at)
      .run();
    return { created: true };
  }

  async get(hash: string): Promise<BlobRef | null> {
    const row = await this.db
      .prepare("SELECT hash, size, owner, created_at FROM blob_refs WHERE hash = ?")
      .bind(hash)
      .first<Record<string, unknown>>();
    return row === null ? null : rowToRef(row);
  }

  /** Remove a reference. The R2 bytes are untouched: other tenants may
   * reference the same content, and reclamation is the GC's job. */
  async remove(hash: string): Promise<{ removed: boolean }> {
    if ((await this.get(hash)) === null) return { removed: false };
    await this.db.prepare("DELETE FROM blob_refs WHERE hash = ?").bind(hash).run();
    return { removed: true };
  }

  /** Every reference, ordered by hash. */
  async list(): Promise<BlobRef[]> {
    const { results } = await this.db
      .prepare("SELECT hash, size, owner, created_at FROM blob_refs ORDER BY hash")
      .all<Record<string, unknown>>();
    return results.map(rowToRef);
  }
}

/** Compare the UserDO serving index with the D1 record. The record wins:
 * rows only in the record are added, rows only in the index are
 * dropped, and rows whose size or owner differ are replaced. Each list
 * is ordered by hash. */
export function reconcileServingIndex(record: readonly BlobRef[], index: readonly BlobRef[]): ServingIndexPlan {
  const inIndex = new Map(index.map((r) => [r.hash, r]));
  const inRecord = new Map(record.map((r) => [r.hash, r]));
  const add: BlobRef[] = [];
  const fix: BlobRef[] = [];
  for (const ref of record) {
    const served = inIndex.get(ref.hash);
    if (served === undefined) add.push(ref);
    else if (served.size !== ref.size || served.owner !== ref.owner) fix.push(ref);
  }
  const drop = index.filter((r) => !inRecord.has(r.hash)).map((r) => r.hash);
  const byHash = (a: BlobRef, b: BlobRef) => (a.hash < b.hash ? -1 : a.hash > b.hash ? 1 : 0);
  return { add: add.sort(byHash), drop: drop.sort(), fix: fix.sort(byHash) };
}
