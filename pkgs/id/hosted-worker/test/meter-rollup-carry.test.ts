// #31790: a meter pass that one day's ticks cannot finish carries its
// cursor to the next day, so every binding is rolled up in turn instead
// of the pass restarting at the first binding each day and never
// reaching the rest. Oracle: which bindings the UserDO stubs were asked
// for, day by day, against the binding order.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { METER_DRIVER_NAME, meterTick } from "../src/meter-rollup.ts";
import { WFP_READINESS_NAME } from "../src/wfp-readiness.ts";

function buildTenancy(ids: string[]) {
  const db = new DatabaseSync(":memory:");
  for (const name of [
    "0001_tenancy_baseline.sql",
    "0002_identity_link.sql",
    "0003_d1_database_id.sql",
    "0004_event_log_residency.sql",
    "0005_tenant_worker_activation.sql",
  ]) {
    db.exec(readFileSync(new URL(`../tenancy/migrations/${name}`, import.meta.url), "utf8"));
  }
  ids.forEach((id, i) => {
    db.prepare(
      "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, '2026-12-01T00:00:00Z', 'active', 'standard')",
    ).run(`acct-${i}`, `sub-${i}`);
    db.prepare(
      "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, ?, 'iroh', 'active', '2026-12-01T00:00:00Z', NULL)",
    ).run(id, `acct-${i}`);
    db.prepare(
      "INSERT INTO tenant_db (tenant_id, participant_kind, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', 'us', 'turso', 'active', 1, '2026-12-01T00:00:00Z')",
    ).run(id);
  });
  return {
    db,
    adapter: {
      prepare(sql: string) {
        const stmt = db.prepare(sql);
        const make = (params: unknown[]) => ({
          bind: (...next: unknown[]) => make(next),
          first: async <T>() => (stmt.get(...(params as never[])) as T | undefined) ?? null,
          all: async <T>() => ({ results: stmt.all(...(params as never[])) as T[] }),
          run: async () => stmt.run(...(params as never[])),
        });
        return make([]);
      },
    },
  };
}

const rollupJson = () =>
  Response.json({
    requests: 1,
    storage_bytes: 0,
    kv_count: 0,
    kv_bytes: 0,
    blob_count: 0,
    blob_bytes: 0,
    bridge_bytes: 0,
    log_head: 0,
    budget_step: "normal",
  });

const ids = Array.from({ length: 5 }, (_, i) => String(i + 1).repeat(32));
const dayAt = (n: number) => new Date(Date.UTC(2026, 11, 20 + n, 3));

test("a pass that cannot finish in a day carries on the next day and reaches every binding", async () => {
  const { adapter } = buildTenancy(ids);
  const env = { TENANCY_DB: adapter as never };
  const asked: string[][] = [];
  const opts = { bindings: 2, maxBindings: 2 };
  for (let day = 0; day < 3; day++) {
    const today: string[] = [];
    await meterTick(
      env,
      (bindingId) => ({
        async fetch() {
          today.push(bindingId);
          return rollupJson();
        },
      }),
      { ...opts, now: dayAt(day) },
    );
    asked.push(today.sort());
  }
  // Day one covers the first two; day two carries on to the next two;
  // day three reaches the last, wraps, and starts on the first again.
  assert.deepEqual(asked, [
    [ids[0], ids[1]],
    [ids[2], ids[3]],
    [ids[0], ids[4]],
  ]);
  // Over the three days every binding was rolled up at least once.
  assert.deepEqual([...new Set(asked.flat())].sort(), ids);
});

test("a carried pass stops where it began, then writes the readiness record", async () => {
  const { db, adapter } = buildTenancy(ids);
  const env = { TENANCY_DB: adapter as never };
  // Yesterday's pass stopped after the third binding.
  db.prepare("INSERT INTO meta (name, value) VALUES (?, ?)").run(
    METER_DRIVER_NAME,
    JSON.stringify({ v: 1, day: "2026-12-20", after: ids[2], done: false, written: 3, failures: 0 }),
  );
  const asked: string[] = [];
  const state = await meterTick(
    env,
    (bindingId) => ({
      async fetch() {
        asked.push(bindingId);
        return rollupJson();
      },
    }),
    { now: dayAt(1), bindings: 50, maxBindings: 50 },
  );
  // From the fourth binding to the end, then round to the first three,
  // each once.
  assert.deepEqual([...asked].sort(), ids);
  assert.equal(asked.length, ids.length);
  assert.ok(state);
  assert.equal(state.done, true);
  assert.equal(state.written, 5);
  const row = db.prepare("SELECT value FROM meta WHERE name = ?").get(WFP_READINESS_NAME) as { value: string };
  assert.equal(JSON.parse(row.value).tenants, 5);
});

test("a pass that finished yesterday starts today at the first binding", async () => {
  const { db, adapter } = buildTenancy(ids);
  const env = { TENANCY_DB: adapter as never };
  db.prepare("INSERT INTO meta (name, value) VALUES (?, ?)").run(
    METER_DRIVER_NAME,
    JSON.stringify({ v: 1, day: "2026-12-20", after: ids[4], done: true, written: 5, failures: 0 }),
  );
  const asked: string[] = [];
  await meterTick(
    env,
    (bindingId) => ({
      async fetch() {
        asked.push(bindingId);
        return rollupJson();
      },
    }),
    { now: dayAt(1), bindings: 2, maxBindings: 2 },
  );
  assert.deepEqual(asked.sort(), [ids[0], ids[1]]);
});
