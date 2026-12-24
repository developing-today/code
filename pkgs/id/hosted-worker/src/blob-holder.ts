// Holder ledger for shared plaintext blobs (#29536, slice 1 of the
// design record doc/2026-12-23T19-55-00Z_design_hosted_plaintext_blob_gc).
//
// Plaintext blobs are deduplicated across users: the bytes live once
// under the bare content hash in the jurisdiction's BLOBS bucket, and
// each UserDO holds only its own reference row. No single UserDO can
// tell when the last reference is gone, so nothing reclaimed the bytes.
//
// One ledger serves one (jurisdiction, shard), the shard being the
// first two hex characters of the content hash. It records which
// bindings hold a reference to each hash, as ReferenceStore rows in
// the (jurisdiction, tenant-private) partition, and runs the landed
// GcSweeper (#12806) over them: mark, grace, authoritative re-verify
// against these rows, fenced delete, audit.
//
// Ordering contract with the UserDO (slice 2):
//   - upload: `admit` BEFORE the bytes are written or reused. A
//     `restage` answer means the hash was fenced for delete; the
//     writer puts the bytes again, which it holds by definition.
//   - delete: `release` AFTER the user's own reference rows are gone.
// A crash between the two steps leaves an extra holder row, which only
// delays collection; a holder row is never missing for a live
// reference.
//
// The dry-run gate: references created before the ledger existed have
// no holder rows, so a ledger starts in `dry` mode, where a sweep marks
// and reports but never deletes. It goes `live` only after a backfill
// has registered every existing reference (`recordBackfill`) and two
// dry sweeps have run since.
//
// Oracle: the design record's "Verified when" list, proven in
// test/blob-holder.test.ts against in-memory SQLite and a fake bucket.

import { DEFAULT_GRACE_MS, GcSweeper, type GcObjectPlane, type GcPolicy } from "./gc-sweep.ts";
import type { DeleteFence } from "./object-plane.ts";
import { ReferenceIndex } from "./reference-index.ts";
import { type Partition, ReferenceStore, parseContentId } from "./references.ts";
import {
  FailClosed,
  type Jurisdiction,
  type R2BucketLike,
  SUPPORTED_JURISDICTIONS,
  parseBindingId,
} from "./routing.ts";

interface SqlStorage {
  exec(query: string, ...params: unknown[]): { toArray(): Record<string, unknown>[] };
}

/** Hex characters of the content hash that pick a shard: 256 shards
 *  per jurisdiction. */
export const HOLDER_SHARD_HEX = 2;

const SHARD_RE = new RegExp(`^[0-9a-f]{${HOLDER_SHARD_HEX}}$`);

/** Fast non-throwing predicate for a valid lowercase hex holder shard. */
export function isValidHolderShard(raw: unknown): raw is string {
  return typeof raw === "string" && SHARD_RE.test(raw);
}

/** The shard that owns a content hash. */
export function holderShard(contentId: string): string {
  return parseContentId(contentId).slice(0, HOLDER_SHARD_HEX);
}

/** Dry sweeps required after a backfill before deletes are allowed. */
export const DRY_SWEEPS_BEFORE_LIVE = 2;

export type LedgerMode = "dry" | "live";

/** The GC adapter for plaintext user blobs: their R2 key is the bare
 *  content hash (blobObjectKey with client-side encryption off). It
 *  only deletes; uploads stay on the UserDO path. */
export class BareHashBlobAdapter implements GcObjectPlane {
  readonly partition: Partition;
  private bucket: R2BucketLike;

  constructor(bucket: R2BucketLike, partition: Partition) {
    this.bucket = bucket;
    this.partition = partition;
  }

  async deleteReplica(contentId: string, _fence: DeleteFence): Promise<{ deleted: boolean }> {
    const key = parseContentId(contentId);
    const existed = (await this.bucket.head(key)) !== null;
    if (existed) await this.bucket.delete(key);
    return { deleted: existed };
  }
}

export interface AdmitHolderResult {
  /** `proceed`: reuse or write the bytes as usual. `restage`: the hash
   *  was fenced for delete; write the bytes again. */
  action: "proceed" | "restage";
  /** False when this binding already held the hash. */
  created: boolean;
}

export interface HolderSweepResult {
  mode: LedgerMode;
  epoch: string;
  marked: number;
  cleared: number;
  /** Candidates past grace at the end of the sweep (dry) or left
   *  waiting for the limit (live). */
  due: number;
  rescued: string[];
  deleted: string[];
}

export interface HolderLedgerStatus {
  jurisdiction: Jurisdiction;
  shard: string;
  mode: LedgerMode;
  backfillEpoch: string | null;
  drySweeps: number;
  drySweepsRemaining: number;
  readyToPromote: boolean;
}

const META_SCHEMA = `CREATE TABLE IF NOT EXISTS blob_holder_meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
)`;

export class BlobHolderLedger {
  readonly jurisdiction: Jurisdiction;
  readonly shard: string;
  readonly partition: Partition;
  private sql: SqlStorage;
  private store: ReferenceStore;
  private index: ReferenceIndex;
  private gc: GcSweeper;
  private locator: string;

  constructor(
    sql: SqlStorage,
    opts: {
      jurisdiction: Jurisdiction;
      shard: string;
      bucket: R2BucketLike;
      policy?: Partial<GcPolicy>;
      newId?: () => string;
    },
  ) {
    if (!SUPPORTED_JURISDICTIONS.includes(opts.jurisdiction)) {
      throw new FailClosed(
        400,
        "holder_unknown_jurisdiction",
        `unsupported jurisdiction: ${String(opts.jurisdiction)}`,
      );
    }
    if (typeof opts.shard !== "string" || !SHARD_RE.test(opts.shard)) {
      throw new FailClosed(400, "holder_invalid_shard", `shard must be ${HOLDER_SHARD_HEX} lowercase hex characters`);
    }
    this.sql = sql;
    this.jurisdiction = opts.jurisdiction;
    this.shard = opts.shard;
    this.partition = { jurisdiction: opts.jurisdiction, tier: "tenant-private" };
    this.locator = `r2/${opts.jurisdiction}/plaintext`;
    this.store = new ReferenceStore(sql, {
      dbId: `holders-${opts.jurisdiction}-${opts.shard}`,
      partition: this.partition,
      ...(opts.newId === undefined ? {} : { newId: opts.newId }),
    });
    this.index = new ReferenceIndex(sql, { partition: this.partition });
    this.gc = new GcSweeper(sql, {
      partition: this.partition,
      index: this.index,
      adapter: new BareHashBlobAdapter(opts.bucket, this.partition),
      locator: this.locator,
      policy: { graceMs: DEFAULT_GRACE_MS["tenant-private"], ...opts.policy },
    });
  }

  ensureSchema(): void {
    this.store.ensureSchema();
    this.index.ensureSchema();
    this.gc.ensureSchema();
    this.sql.exec(META_SCHEMA);
  }

  /** Refuse a hash that belongs to another shard. */
  private own(contentId: string): string {
    const id = parseContentId(contentId);
    if (id.slice(0, HOLDER_SHARD_HEX) !== this.shard) {
      throw new FailClosed(
        409,
        "holder_wrong_shard",
        `content ${id} belongs to shard ${holderShard(id)}, not ${this.shard}`,
      );
    }
    return id;
  }

  /** Register `binding` as a holder of `contentId`. Idempotent. */
  admit(contentId: string, binding: string, opts: { now?: string } = {}): AdmitHolderResult {
    const id = this.own(contentId);
    const holder = parseBindingId(binding);
    const now = opts.now ?? new Date().toISOString();
    const { action } = this.gc.admitReference(id, { now });
    const { created } = this.store.createReference({ contentId: id, refClass: "standard", createdBy: holder, now });
    // A fresh location lets a hash that was collected and then
    // re-staged be collected again later (GcSweeper.mark skips
    // `deleted` content without one).
    this.index.notePublished(id, this.locator, { now, provenance: "holder-admit" });
    this.index.consume(this.store, { now });
    return { action, created };
  }

  /** Drop `binding`'s holder row for `contentId`. Idempotent: false
   *  when the binding held no live row. */
  release(contentId: string, binding: string, opts: { now?: string } = {}): boolean {
    const id = this.own(contentId);
    const holder = parseBindingId(binding);
    const now = opts.now ?? new Date().toISOString();
    let released = false;
    for (const row of this.store.referencesFor(id)) {
      if (row.tombstoned_at !== null || row.created_by !== holder) continue;
      released = this.store.removeReference(row.reference_id, { actor: holder, now }) || released;
    }
    if (released) this.index.consume(this.store, { now });
    return released;
  }

  /** Bindings holding a live reference to `contentId`. */
  holderCount(contentId: string): number {
    const id = this.own(contentId);
    return this.store.referencesFor(id).filter((r) => r.tombstoned_at === null).length;
  }

  private meta(key: string): string | null {
    const row = this.sql.exec("SELECT value FROM blob_holder_meta WHERE key = ?", key).toArray()[0];
    return row ? String(row.value) : null;
  }

  private setMeta(key: string, value: string): void {
    this.sql.exec(
      "INSERT INTO blob_holder_meta (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
      key,
      value,
    );
  }

  mode(): LedgerMode {
    return this.meta("mode") === "live" ? "live" : "dry";
  }

  /** Operator telemetry snapshot of backfill and promotion readiness. */
  status(): HolderLedgerStatus {
    const mode = this.mode();
    const backfillEpoch = this.meta("backfill_epoch");
    const rawDry = Number(this.meta("dry_sweeps") ?? "0");
    const drySweeps = Number.isFinite(rawDry) && rawDry >= 0 ? Math.floor(rawDry) : 0;
    const drySweepsRemaining =
      backfillEpoch === null ? DRY_SWEEPS_BEFORE_LIVE : Math.max(0, DRY_SWEEPS_BEFORE_LIVE - drySweeps);
    return {
      jurisdiction: this.jurisdiction,
      shard: this.shard,
      mode,
      backfillEpoch,
      drySweeps,
      drySweepsRemaining,
      readyToPromote: mode === "dry" && backfillEpoch !== null && drySweepsRemaining === 0,
    };
  }

  /** Admit a batch of `(contentId, binding)` holders with a single index consume pass. */
  admitBatch(
    entries: readonly { contentId: string; binding: string }[],
    opts: { now?: string } = {},
  ): AdmitHolderResult[] {
    if (entries.length === 0) return [];
    const now = opts.now ?? new Date().toISOString();
    const validated = entries.map((e) => ({
      id: this.own(e.contentId),
      holder: parseBindingId(e.binding),
    }));
    const results: AdmitHolderResult[] = [];
    for (const { id, holder } of validated) {
      const { action } = this.gc.admitReference(id, { now });
      const { created } = this.store.createReference({ contentId: id, refClass: "standard", createdBy: holder, now });
      this.index.notePublished(id, this.locator, { now, provenance: "holder-admit" });
      results.push({ action, created });
    }
    this.index.consume(this.store, { now });
    return results;
  }

  /** Release a batch of `(contentId, binding)` holders with a single index consume pass. */
  releaseBatch(
    entries: readonly { contentId: string; binding: string }[],
    opts: { now?: string } = {},
  ): { released: number; results: boolean[] } {
    if (entries.length === 0) return { released: 0, results: [] };
    const now = opts.now ?? new Date().toISOString();
    const validated = entries.map((e) => ({
      id: this.own(e.contentId),
      holder: parseBindingId(e.binding),
    }));
    const results: boolean[] = [];
    let releasedCount = 0;
    for (const { id, holder } of validated) {
      let released = false;
      for (const row of this.store.referencesFor(id)) {
        if (row.tombstoned_at !== null || row.created_by !== holder) continue;
        released = this.store.removeReference(row.reference_id, { actor: holder, now }) || released;
      }
      if (released) releasedCount += 1;
      results.push(released);
    }
    if (releasedCount > 0) this.index.consume(this.store, { now });
    return { released: releasedCount, results };
  }

  /** Record that a backfill registered every reference that existed
   *  before the ledger. Resets `mode` to `dry` and the dry-sweep count
   *  to zero, so the two dry sweeps that allow `live` both come after
   *  the backfill even when re-backfilling a previously live shard. */
  recordBackfill(epoch: string): void {
    if (typeof epoch !== "string" || epoch.trim().length === 0) {
      throw new FailClosed(400, "holder_invalid_backfill_epoch", "backfill epoch must be a non-empty string");
    }
    this.setMeta("backfill_epoch", epoch);
    this.setMeta("dry_sweeps", "0");
    this.setMeta("mode", "dry");
  }

  /** Switch to `live`. Refused until a backfill is recorded and
   *  DRY_SWEEPS_BEFORE_LIVE dry sweeps have run since. */
  promote(): void {
    if (this.meta("backfill_epoch") === null) {
      throw new FailClosed(409, "holder_backfill_missing", "a backfill must complete before deletes are allowed");
    }
    const dry = Number(this.meta("dry_sweeps") ?? "0");
    if (dry < DRY_SWEEPS_BEFORE_LIVE) {
      throw new FailClosed(
        409,
        "holder_dry_sweeps_missing",
        `${DRY_SWEEPS_BEFORE_LIVE} dry sweeps must run after the backfill; ${dry} have`,
      );
    }
    this.setMeta("mode", "live");
  }

  /** Mark, and in `live` mode sweep. A dry sweep never deletes. */
  async sweep(opts: { now?: string; limit?: number } = {}): Promise<HolderSweepResult> {
    const now = opts.now ?? new Date().toISOString();
    this.index.consume(this.store, { now });
    const mark = this.gc.mark({ now });
    const mode = this.mode();
    let rescued: string[] = [];
    let deleted: string[] = [];
    if (mode === "live") {
      const swept = await this.gc.sweep([this.store], {
        now,
        ...(opts.limit === undefined ? {} : { limit: opts.limit }),
      });
      rescued = swept.rescued;
      deleted = swept.deleted;
    } else if (this.meta("backfill_epoch") !== null) {
      this.setMeta("dry_sweeps", String(Number(this.meta("dry_sweeps") ?? "0") + 1));
    }
    return {
      mode,
      epoch: mark.epoch,
      marked: mark.marked.length,
      cleared: mark.cleared.length,
      due: this.gc.dueCandidateCount({ now }),
      rescued,
      deleted,
    };
  }
}
