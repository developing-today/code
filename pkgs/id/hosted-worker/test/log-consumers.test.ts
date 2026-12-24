// #22870 slice 2: consumer groups with leased poll and commit over the
// bridge log's commit order, on both the Durable Object and the D1
// store (design doc/2026-12-23T21-08-00Z_design_hosted_journal_fanout_cursors).

import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA, BridgeStore } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { importIdKey, type IdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import {
  ConsumerError,
  LogConsumers,
  d1ConsumerSql,
  durableConsumerSql,
  type CommitOrderReader,
  type ConsumerSql,
} from "../src/log-consumers.ts";

const NOW = 1_000_000;

async function chainOf(key: IdKey, count: number): Promise<SignedEvent[]> {
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1].idBytes,
        kind: "message",
        body: new TextEncoder().encode(`e ${seq}`),
      }),
    );
  }
  return events;
}

interface Rig {
  ingest(events: SignedEvent[]): Promise<void>;
  reader: CommitOrderReader;
  sql: ConsumerSql;
}

function durableRig(): Rig {
  const db = new DatabaseSync(":memory:");
  const sql = {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
  for (const statement of BRIDGE_SCHEMA) sql.exec(statement);
  const store = new BridgeStore(sql as never);
  return {
    async ingest(events) {
      store.ingestBatch(events, NOW);
    },
    reader: store,
    sql: durableConsumerSql(sql as never),
  };
}

async function d1Rig(): Promise<Rig> {
  const db = new DatabaseSync(":memory:");
  const prepare = (query: string): D1BoundStatement => {
    let values: unknown[] = [];
    const statement: D1BoundStatement = {
      bind(...bound: Array<string | number | null | Uint8Array | ArrayBuffer>) {
        values = bound;
        return statement;
      },
      async run() {
        db.prepare(query).run(...(values as never[]));
      },
      async all<T extends Record<string, unknown>>() {
        return { results: db.prepare(query).all(...(values as never[])) as T[] };
      },
      async first<T extends Record<string, unknown>>() {
        return (db.prepare(query).get(...(values as never[])) as T | undefined) ?? null;
      },
    };
    return statement;
  };
  const binding: D1Binding = {
    prepare,
    async batch<T>(statements: D1BoundStatement[]) {
      db.exec("BEGIN");
      try {
        for (const statement of statements) await statement.run();
        db.exec("COMMIT");
      } catch (error) {
        db.exec("ROLLBACK");
        throw error;
      }
      return [] as T[];
    },
  };
  const store = new D1BridgeStore(binding);
  await store.ensureSchema();
  return {
    async ingest(events) {
      await store.ingestBatch(events, NOW);
    },
    reader: store,
    sql: d1ConsumerSql(binding as never),
  };
}

for (const [name, makeRig] of [
  ["Durable Object", async () => durableRig()],
  ["D1", d1Rig],
] as const) {
  async function setup(count = 5) {
    const rig = await makeRig();
    const key = await importIdKey(new Uint8Array(32).fill(91));
    await rig.ingest(await chainOf(key, count));
    let clock = NOW;
    let ids = 0;
    const consumers = new LogConsumers(
      rig.sql,
      rig.reader,
      () => clock,
      () => `lease-${++ids}`,
    );
    await consumers.ensureSchema();
    return { rig, consumers, tick: (ms: number) => (clock += ms) };
  }

  test(`${name}: a member leases a range, commits it, and the next poll goes on`, async () => {
    const { consumers } = await setup();
    assert.equal(await consumers.create("search"), true);
    assert.equal(await consumers.create("search"), false);
    const first = await consumers.poll("search", "w1", 3);
    assert.equal(first.status, "leased");
    if (first.status !== "leased") return;
    assert.deepEqual([first.from, first.to], [1, 3]);
    assert.deepEqual(
      first.entries.map((e) => e.offset),
      [1, 2, 3],
    );
    assert.deepEqual(await consumers.commit("search", "w1", first.leaseId, 3), { status: "committed", committed: 3 });
    const second = await consumers.poll("search", "w1", 10);
    assert.equal(second.status, "leased");
    if (second.status === "leased") assert.deepEqual([second.from, second.to], [4, 5]);
  });

  test(`${name}: one live lease per group; the holder gets its own lease back`, async () => {
    const { consumers } = await setup();
    await consumers.create("notify");
    const held = await consumers.poll("notify", "w1", 2);
    assert.equal(held.status, "leased");
    const other = await consumers.poll("notify", "w2", 2);
    assert.equal(other.status, "busy");
    if (other.status === "busy") assert.equal(other.holder, "w1");
    const again = await consumers.poll("notify", "w1", 2);
    assert.equal(again.status, "leased");
    if (held.status === "leased" && again.status === "leased") {
      assert.equal(again.leaseId, held.leaseId);
      assert.deepEqual(
        again.entries.map((e) => e.offset),
        [1, 2],
      );
    }
  });

  test(`${name}: an expired lease is offered again, and the old holder's commit is refused`, async () => {
    const { consumers, tick } = await setup();
    await consumers.create("meter");
    const lost = await consumers.poll("meter", "w1", 2, 1_000);
    tick(1_001);
    const taken = await consumers.poll("meter", "w2", 2, 1_000);
    assert.equal(taken.status, "leased");
    if (lost.status !== "leased" || taken.status !== "leased") return;
    assert.deepEqual([taken.from, taken.to], [lost.from, lost.to]);
    assert.deepEqual(await consumers.commit("meter", "w1", lost.leaseId, 2), { status: "lease_lost" });
    assert.deepEqual(await consumers.commit("meter", "w2", taken.leaseId, 2), { status: "committed", committed: 2 });
  });

  test(`${name}: a partial commit frees the rest; a commit outside the lease is refused`, async () => {
    const { consumers } = await setup();
    await consumers.create("mirror");
    const lease = await consumers.poll("mirror", "w1", 4);
    if (lease.status !== "leased") throw new Error("expected a lease");
    assert.deepEqual(await consumers.commit("mirror", "w1", lease.leaseId, 5), {
      status: "out_of_range",
      from: 1,
      to: 4,
    });
    assert.deepEqual(await consumers.commit("mirror", "w1", lease.leaseId, 2), { status: "committed", committed: 2 });
    const next = await consumers.poll("mirror", "w2", 10);
    assert.equal(next.status, "leased");
    if (next.status === "leased") assert.deepEqual([next.from, next.to], [3, 5]);
  });

  test(`${name}: lag, caught up, seek and list`, async () => {
    const { consumers } = await setup();
    await consumers.create("index", 5);
    assert.deepEqual(await consumers.poll("index", "w1"), { status: "caught_up", committed: 5, head: 5 });
    assert.equal(await consumers.seek("index", 1), true);
    const state = await consumers.state("index");
    assert.equal(state?.lag, 4);
    await consumers.create("audit");
    assert.deepEqual(
      (await consumers.list()).map((g) => [g.group, g.committed, g.lag]),
      [
        ["audit", 0, 5],
        ["index", 1, 4],
      ],
    );
    await assert.rejects(() => consumers.seek("index", 6), ConsumerError);
    assert.equal(await consumers.seek("nobody", 0), false);
    assert.deepEqual(await consumers.poll("nobody", "w1"), { status: "unknown_group" });
  });

  test(`${name}: names are checked`, async () => {
    const { consumers } = await setup(1);
    await assert.rejects(() => consumers.create("Bad Name"), ConsumerError);
    await consumers.create("ok");
    await assert.rejects(() => consumers.poll("ok", "has space"), ConsumerError);
    await assert.rejects(() => consumers.poll("ok", "w1", 0), ConsumerError);
  });
}

test("a poll waits until the commit order is complete", async () => {
  const reader: CommitOrderReader = {
    logOffsetsReady: () => false,
    logHead: () => 3,
    logOffsetsAfter: () => [],
  };
  const db = new DatabaseSync(":memory:");
  const sql: ConsumerSql = {
    async all(query, ...params) {
      return db.prepare(query).all(...(params as never[])) as Record<string, unknown>[];
    },
    async run(query, ...params) {
      db.prepare(query).run(...(params as never[]));
    },
  };
  const consumers = new LogConsumers(sql, reader, () => NOW);
  await consumers.ensureSchema();
  await consumers.create("search");
  assert.deepEqual(await consumers.poll("search", "w1"), { status: "not_ready" });
});
