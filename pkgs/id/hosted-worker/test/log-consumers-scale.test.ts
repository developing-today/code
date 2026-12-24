// Scale, concurrency, lease lifecycle, and observability tests for LogConsumers
// (Refs #22870, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  ConsumerError,
  LogConsumers,
  MAX_LEASE_MS,
  durableConsumerSql,
  type CommitOrderReader,
  type LogEntryRef,
} from "../src/log-consumers.ts";

function fakeSqlite() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(query: string, ...params: (string | number | null)[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...params) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...params);
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function fakeLog(total: number, ready = true): CommitOrderReader {
  const entries: LogEntryRef[] = Array.from({ length: total }, (_, i) => ({
    offset: i + 1,
    author: "aa".repeat(32),
    seq: i,
    kind: "event",
  }));
  return {
    logOffsetsReady: () => ready,
    logHead: () => total,
    logOffsetsAfter: (after: number, limit = 500) => entries.filter((e) => e.offset > after).slice(0, limit),
  };
}

test("renew extends an active lease and rejects expired or mismatched leases", async () => {
  let clock = 1_000_000;
  let seq = 0;
  const consumers = new LogConsumers(
    durableConsumerSql(fakeSqlite()),
    fakeLog(20),
    () => clock,
    () => `lease-${++seq}`,
  );
  await consumers.ensureSchema();
  await consumers.create("search-index", 0);

  const polled = await consumers.poll("search-index", "worker-a", 10, 5_000);
  assert.equal(polled.status, "leased");
  if (polled.status !== "leased") return;

  clock += 3_000;
  const renewed = await consumers.renew("search-index", "worker-a", polled.leaseId, 10_000);
  assert.deepEqual(renewed, { status: "renewed", until: clock + 10_000 });

  // Wrong member or wrong leaseId fails closed with lease_lost.
  assert.deepEqual(await consumers.renew("search-index", "worker-b", polled.leaseId, 5_000), { status: "lease_lost" });
  assert.deepEqual(await consumers.renew("search-index", "worker-a", "wrong-id", 5_000), { status: "lease_lost" });
  assert.deepEqual(await consumers.renew("missing-group", "worker-a", polled.leaseId, 5_000), {
    status: "unknown_group",
  });

  // Invalid leaseMs throws ConsumerError("invalid_lease").
  await assert.rejects(
    () => consumers.renew("search-index", "worker-a", polled.leaseId, MAX_LEASE_MS + 1),
    (err: unknown) => err instanceof ConsumerError && err.code === "invalid_lease",
  );

  // After expiry, renew returns lease_lost.
  clock += 10_000;
  assert.deepEqual(await consumers.renew("search-index", "worker-a", polled.leaseId, 5_000), { status: "lease_lost" });
});

test("release frees a live lease immediately for another worker", async () => {
  let clock = 2_000_000;
  let seq = 0;
  const consumers = new LogConsumers(
    durableConsumerSql(fakeSqlite()),
    fakeLog(15),
    () => clock,
    () => `lease-${++seq}`,
  );
  await consumers.ensureSchema();
  await consumers.create("webhook-fanout", 0);

  const first = await consumers.poll("webhook-fanout", "worker-1", 5, 60_000);
  assert.equal(first.status, "leased");
  if (first.status !== "leased") return;

  // Another worker sees busy while leased.
  const busy = await consumers.poll("webhook-fanout", "worker-2", 5, 60_000);
  assert.equal(busy.status, "busy");

  // Wrong holder cannot release.
  assert.deepEqual(await consumers.release("webhook-fanout", "worker-2", first.leaseId), { status: "lease_lost" });

  // Holder releases; worker-2 can immediately lease the same uncommitted range.
  assert.deepEqual(await consumers.release("webhook-fanout", "worker-1", first.leaseId), { status: "released" });
  const second = await consumers.poll("webhook-fanout", "worker-2", 5, 60_000);
  assert.equal(second.status, "leased");
  if (second.status !== "leased") return;
  assert.equal(second.from, 1);
  assert.equal(second.to, 5);
});

test("list uses a single timestamp snapshot across many groups and summary aggregates lag", async () => {
  let nowCalls = 0;
  let clock = 5_000_000;
  const now = () => {
    nowCalls += 1;
    return clock;
  };
  let seq = 0;
  const consumers = new LogConsumers(durableConsumerSql(fakeSqlite()), fakeLog(100), now, () => `lease-${++seq}`);
  await consumers.ensureSchema();

  const emptySummary = await consumers.summary();
  assert.deepEqual(emptySummary, { groupCount: 0, activeLeaseCount: 0, totalLag: 0, maxLag: 0, head: 100 });

  for (let i = 0; i < 50; i++) {
    await consumers.create(`group-${String(i).padStart(2, "0")}`, i * 2);
  }
  for (let i = 0; i < 10; i++) {
    await consumers.poll(`group-${String(i).padStart(2, "0")}`, `w-${i}`, 5, 30_000);
  }

  nowCalls = 0;
  const listed = await consumers.list();
  assert.equal(listed.length, 50);
  assert.equal(nowCalls, 1);

  nowCalls = 0;
  const stats = await consumers.summary();
  assert.equal(nowCalls, 1);
  assert.equal(stats.groupCount, 50);
  assert.equal(stats.activeLeaseCount, 10);
  assert.equal(stats.head, 100);
  assert.equal(stats.maxLag, 100);
  // Sum of (100 - 2*i) for i=0..49 = 50*100 - 2*(49*50/2) = 5000 - 2450 = 2550
  assert.equal(stats.totalLag, 2550);

  // Advance past lease expiry and re-check activeLeaseCount drops to 0.
  clock += 31_000;
  const expiredStats = await consumers.summary();
  assert.equal(expiredStats.activeLeaseCount, 0);
  assert.equal(expiredStats.totalLag, 2550);
});
