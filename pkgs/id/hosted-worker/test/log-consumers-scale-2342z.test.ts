import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { LogConsumers, durableConsumerSql, type CommitOrderReader, type LogEntryRef } from "../src/log-consumers.ts";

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

function fakeLog(total: number): CommitOrderReader {
  const entries: LogEntryRef[] = Array.from({ length: total }, (_, i) => ({
    offset: i + 1,
    author: "bb".repeat(32),
    seq: i,
    kind: "event",
  }));
  return {
    logOffsetsReady: () => true,
    logHead: () => total,
    logOffsetsAfter: (after: number, limit = 500) => entries.filter((e) => e.offset > after).slice(0, limit),
  };
}

test("commit advances cursor for active lease holder and rejects mismatched holder or leaseId", async () => {
  let clock = 10_000;
  let seq = 0;
  const consumers = new LogConsumers(
    durableConsumerSql(fakeSqlite()),
    fakeLog(50),
    () => clock,
    () => `lease-${++seq}`,
  );
  await consumers.ensureSchema();
  assert.equal(await consumers.create("audit-fanout", 0), true);
  assert.equal(await consumers.create("audit-fanout", 0), false);

  const leased = await consumers.poll("audit-fanout", "worker-a", 10, 30_000);
  assert.equal(leased.status, "leased");
  if (leased.status !== "leased") return;

  assert.deepEqual(await consumers.commit("audit-fanout", "worker-b", leased.leaseId, 10), { status: "lease_lost" });
  assert.deepEqual(await consumers.commit("audit-fanout", "worker-a", "bad-lease", 10), { status: "lease_lost" });

  const committed = await consumers.commit("audit-fanout", "worker-a", leased.leaseId, 10);
  assert.equal(committed.status, "committed");
  const st = await consumers.state("audit-fanout");
  assert.ok(st !== null);
  assert.equal(st.committed, 10);
  assert.equal(st.head, 50);
  assert.equal(st.lag, 40);
});

test("seek resets cursor and clears active lease, and deleteGroup is idempotent", async () => {
  let clock = 20_000;
  let seq = 0;
  const consumers = new LogConsumers(
    durableConsumerSql(fakeSqlite()),
    fakeLog(40),
    () => clock,
    () => `lease-${++seq}`,
  );
  await consumers.ensureSchema();
  await consumers.create("search-replay", 0);

  const leased = await consumers.poll("search-replay", "w1", 5, 60_000);
  assert.equal(leased.status, "leased");
  const beforeSeek = await consumers.state("search-replay");
  assert.equal(beforeSeek?.leaseHolder, "w1");
  assert.equal(beforeSeek?.leaseUntil, clock + 60_000);
  assert.equal(await consumers.seek("search-replay", 25), true);
  assert.equal(await consumers.seek("missing-group", 5), false);

  const afterSeek = await consumers.state("search-replay");
  assert.ok(afterSeek !== null);
  assert.equal(afterSeek.committed, 25);
  assert.equal(afterSeek.head, 40);
  assert.equal(afterSeek.lag, 15);
  assert.equal(afterSeek.leaseHolder, null);
  assert.equal(afterSeek.leaseUntil, null);

  assert.equal(await consumers.deleteGroup("search-replay"), true);
  assert.equal(await consumers.deleteGroup("search-replay"), false);
  assert.equal(await consumers.state("search-replay"), null);
});

test("laggingGroups filters by minLag threshold and enforces limit across 30 groups", async () => {
  let clock = 30_000;
  const consumers = new LogConsumers(
    durableConsumerSql(fakeSqlite()),
    fakeLog(100),
    () => clock,
    () => "l-1",
  );
  await consumers.ensureSchema();

  for (let i = 0; i < 30; i++) {
    await consumers.create(`grp-${String(i).padStart(2, "0")}`, i * 3);
  }

  // Head is 100; cursor = 3*i => lag = 100 - 3*i.
  // lag >= 50 holds for i = 0..16 (17 groups).
  const allLagging = await consumers.laggingGroups(50, 50);
  assert.equal(allLagging.length, 17);
  assert.ok(allLagging.every((g) => g.lag >= 50));

  const capped = await consumers.laggingGroups(50, 5);
  assert.equal(capped.length, 5);
  assert.equal(capped[0]!.lag, 100);
});
