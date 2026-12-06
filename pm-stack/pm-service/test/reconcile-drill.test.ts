/**
 * Two-writer drill for the reconcile lease wiring (#19428).
 *
 * Oracle: component A design §5. A run proceeds only while it is the
 * recorded writer at the epoch it acquired. It re-checks before every
 * mutation batch, so a mid-run flip stops it at its next check. A write
 * from a writer that ignored the lease is visible in Metadata
 * provenance.
 *
 * The lease store is the shipped one (src/tenant-store/d1.ts) over the
 * real migrations on bun:sqlite. The board is an in-memory stand-in for
 * GitHub that logs every mutation with the writer that applied it.
 * Each scenario prints a DRILL record line.
 */
import { describe, expect, test } from "bun:test";
import type { ProjectPoolItem } from "../src/collector/pool.ts";
import { applyReconcilePlan } from "../src/reconcile/apply.ts";
import { type ReconcileMutation, reconcileBoard } from "../src/reconcile/engine.ts";
import { acquireWriterLease, currentWriterLease } from "../src/tenant-store/d1.ts";
import type { AsyncSqlDb } from "../src/tenant-store/libsql-http.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations } from "../src/tenant-store/migrate.ts";
import type { WriterKind } from "../src/tenant-store/schema.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";

const BOARD = "drill-board";
const REPO = "developing-today/code";
const T0 = "2026-12-04T00:00:00.000Z";

async function leaseDb(): Promise<AsyncSqlDb> {
  const { sql } = openTenantDb();
  applyMigrations(sql, await tenantStoreMigrations(), () => T0);
  sql.run(
    `INSERT INTO pm_boards (board_id, org, number, node_id, url, role, parent_board_id, sibling_order, title, recorded_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    [BOARD, "developing-today", 99, "PVT_drill", "https://example.invalid/board", "project", null, 0, "Drill", T0],
  );
  return {
    all: async <T>(statement: string, params: readonly (string | number | null)[] = []) =>
      sql.all<T>(statement, params),
  };
}

function item(number: number, extra: Partial<ProjectPoolItem> = {}): ProjectPoolItem {
  return {
    id: `item-${number}`,
    url: `https://github.com/${REPO}/issues/${number}`,
    projectUrl: "https://github.com/orgs/developing-today/projects/99",
    ref: `${REPO}#${number}`,
    repo: REPO,
    number,
    issueUrl: `https://github.com/${REPO}/issues/${number}`,
    title: `item ${number}`,
    state: "open",
    contentKind: "issue",
    status: null,
    area: null,
    horizon: null,
    kind: null,
    ...extra,
  };
}

/** An in-memory board: the epic #1 and children #2..#5 with no Metadata. */
function board() {
  const items = [
    item(1, { kind: "Epic", labels: ["kind/epic", "epic/drill"] }),
    ...[2, 3, 4, 5].map((n) => item(n, { parentRef: `${REPO}#1` })),
  ];
  const metadata = new Map<string, unknown>(items.map((entry) => [entry.ref, null]));
  metadata.set(`${REPO}#1`, {
    pm_meta: 1,
    direct_parent: null,
    links: [],
    lineage: { design: null, roadmap_item: null, priority: null },
    provenance: {},
  });
  const log: { writer: WriterKind; epoch: number; op: string; ref: string }[] = [];
  const snapshot = () => items.map((entry) => ({ item: entry, metadata: metadata.get(entry.ref) }));
  const applier = (writer: WriterKind, epoch: number) => async (batch: readonly ReconcileMutation[]) => {
    for (const mutation of batch) {
      log.push({ writer, epoch, op: mutation.op, ref: mutation.ref });
      if (mutation.op === "write-metadata") metadata.set(mutation.ref, mutation.block);
    }
  };
  return { metadata, log, snapshot, applier };
}

let tick = 0;
const now = () => new Date(Date.parse(T0) + ++tick * 1000).toISOString();

describe("two-writer drill (#19428)", () => {
  test("the writer of record applies every batch and renews its heartbeat", async () => {
    const db = await leaseDb();
    const lease = await acquireWriterLease(db, BOARD, "hosted", now());
    const b = board();
    const report = reconcileBoard({
      boardId: BOARD,
      writer: "hosted",
      epoch: lease.epoch,
      now: T0,
      items: b.snapshot(),
    });
    expect(report.plan).toHaveLength(4);
    const result = await applyReconcilePlan(report, { db, apply: b.applier("hosted", lease.epoch), now, batchSize: 2 });
    expect(result).toMatchObject({ applied: 4, batches: 2, aborted: null });
    expect((await currentWriterLease(db, BOARD))?.heartbeatAt).not.toEqual(lease.heartbeatAt);
    console.log(
      `DRILL record-writer ${JSON.stringify({ applied: result.applied, batches: result.batches, log: b.log })}`,
    );
  });

  test("a non-record writer aborts at its first lease check and writes nothing", async () => {
    const db = await leaseDb();
    const stale = await acquireWriterLease(db, BOARD, "laptop", now());
    const current = await acquireWriterLease(db, BOARD, "hosted", now());
    const b = board();
    const report = reconcileBoard({
      boardId: BOARD,
      writer: "laptop",
      epoch: stale.epoch,
      now: T0,
      items: b.snapshot(),
    });
    const result = await applyReconcilePlan(report, { db, apply: b.applier("laptop", stale.epoch), now, batchSize: 2 });
    expect(result.applied).toBe(0);
    expect(result.aborted).toEqual({
      atBatch: 0,
      reason: "not-writer-of-record",
      expected: { writer: "laptop", epoch: stale.epoch },
      observed: current,
      appliedBeforeAbort: 0,
    });
    expect(result.findings.map((finding) => finding.kind)).toContain("lease-abort");
    expect(b.log).toEqual([]);
    console.log(`DRILL non-record-writer ${JSON.stringify({ aborted: result.aborted, log: b.log })}`);
  });

  test("a mid-run flip stops the running writer at its next epoch re-check", async () => {
    const db = await leaseDb();
    const hosted = await acquireWriterLease(db, BOARD, "hosted", now());
    const b = board();
    const report = reconcileBoard({
      boardId: BOARD,
      writer: "hosted",
      epoch: hosted.epoch,
      now: T0,
      items: b.snapshot(),
    });
    const write = b.applier("hosted", hosted.epoch);
    let flipped: Awaited<ReturnType<typeof acquireWriterLease>> | null = null;
    const result = await applyReconcilePlan(report, {
      db,
      now,
      batchSize: 1,
      apply: async (batch) => {
        await write(batch);
        // The laptop takes the lease after the hosted writer's first batch.
        if (!flipped) flipped = await acquireWriterLease(db, BOARD, "laptop", now());
      },
    });
    expect(result.applied).toBe(1);
    expect(result.aborted).toMatchObject({ atBatch: 1, reason: "not-writer-of-record", appliedBeforeAbort: 1 });
    expect(result.aborted?.observed).toEqual(flipped);
    expect(b.log).toHaveLength(1);
    expect(b.log.every((entry) => entry.writer === "hosted" && entry.epoch === hosted.epoch)).toBe(true);
    console.log(`DRILL mid-run-flip ${JSON.stringify({ aborted: result.aborted, log: b.log })}`);

    // The new writer of record picks up the remainder; the hosted block
    // written at its own epoch is not a non-record write.
    const laptop = flipped as unknown as { epoch: number };
    const lease = await currentWriterLease(db, BOARD);
    const followUp = reconcileBoard({
      boardId: BOARD,
      writer: "laptop",
      epoch: laptop.epoch,
      now: T0,
      items: b.snapshot(),
      lease,
    });
    expect(followUp.findings.filter((finding) => finding.kind === "non-record-writer")).toEqual([]);
    expect(followUp.plan).toHaveLength(3);
    const rest = await applyReconcilePlan(followUp, {
      db,
      apply: b.applier("laptop", laptop.epoch),
      now,
      batchSize: 2,
    });
    expect(rest).toMatchObject({ applied: 3, aborted: null });
  });

  test("a write from a writer that ignored the lease shows in Metadata provenance", async () => {
    const db = await leaseDb();
    await acquireWriterLease(db, BOARD, "hosted", now());
    const laptop = await acquireWriterLease(db, BOARD, "laptop", now());
    const b = board();
    // A hosted run that never checks the lease writes #2 under the
    // current epoch, which the laptop holds.
    const rogue = reconcileBoard({
      boardId: BOARD,
      writer: "hosted",
      epoch: laptop.epoch,
      now: T0,
      items: b.snapshot(),
    });
    await b.applier("hosted", laptop.epoch)(rogue.plan.filter((mutation) => mutation.ref === `${REPO}#2`));
    const lease = await currentWriterLease(db, BOARD);
    const check = reconcileBoard({
      boardId: BOARD,
      writer: "laptop",
      epoch: laptop.epoch,
      now: T0,
      items: b.snapshot(),
      lease,
    });
    const flagged = check.findings.filter((finding) => finding.kind === "non-record-writer");
    expect(flagged.map((finding) => finding.subjectRef)).toEqual([`${REPO}#2`]);
    expect(flagged[0]?.detail).toEqual({
      stamped: { writer: "hosted", epoch: laptop.epoch },
      lease: { writer: "laptop", epoch: laptop.epoch },
    });
    console.log(`DRILL non-record-write-detected ${JSON.stringify({ finding: flagged[0] })}`);
  });

  test("a run that finds no lease row aborts before any write", async () => {
    const db = await leaseDb();
    const b = board();
    const report = reconcileBoard({ boardId: BOARD, writer: "hosted", epoch: 1, now: T0, items: b.snapshot() });
    const result = await applyReconcilePlan(report, { db, apply: b.applier("hosted", 1), now });
    expect(result.aborted).toMatchObject({ atBatch: 0, reason: "no-lease", observed: null });
    expect(b.log).toEqual([]);
  });

  test("a flip between the lease read and the batch is caught by the fenced heartbeat", async () => {
    const db = await leaseDb();
    const hosted = await acquireWriterLease(db, BOARD, "hosted", now());
    const b = board();
    const report = reconcileBoard({
      boardId: BOARD,
      writer: "hosted",
      epoch: hosted.epoch,
      now: T0,
      items: b.snapshot(),
    });
    let reads = 0;
    // The flip lands right after the applier's lease read for batch 0.
    const racing: AsyncSqlDb = {
      all: async <T>(statement: string, params: readonly (string | number | null)[] = []) => {
        const rows = await db.all<T>(statement, params);
        if (statement.trimStart().startsWith("SELECT") && ++reads === 1)
          await acquireWriterLease(db, BOARD, "laptop", now());
        return rows;
      },
    };
    const result = await applyReconcilePlan(report, { db: racing, apply: b.applier("hosted", hosted.epoch), now });
    expect(result.aborted).toMatchObject({ atBatch: 0, reason: "heartbeat-fenced", appliedBeforeAbort: 0 });
    expect(result.aborted?.observed).toMatchObject({ writer: "laptop", epoch: hosted.epoch + 1 });
    expect(b.log).toEqual([]);
  });
});
