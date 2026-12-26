// #30203: the daily meter pass records what Workers for Platforms would
// cost at today's traffic, so the turn-on call is made from numbers.
// Oracle: the pricing arithmetic done by hand for chosen tallies, and a
// two-day meter pass over the real tenancy migrations whose request
// deltas are known.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { METER_DRIVER_NAME, meterTick } from "../src/meter-rollup.ts";
import {
  WFP_ACTIVE_TENANT_SIGNAL,
  WFP_READINESS_NAME,
  dailyRequestDelta,
  parsePreviousRollup,
  wfpReadiness,
} from "../src/wfp-readiness.ts";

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

const stubFor = (requests: Map<string, number>) => (bindingId: string) => ({
  async fetch() {
    return Response.json({
      requests: requests.get(bindingId) ?? 0,
      storage_bytes: 0,
      kv_count: 0,
      kv_bytes: 0,
      blob_count: 0,
      blob_bytes: 0,
      bridge_bytes: 0,
      log_head: 0,
      budget_step: "normal",
    });
  },
});

const readiness = (db: DatabaseSync) => {
  const row = db.prepare("SELECT value FROM meta WHERE name = ?").get(WFP_READINESS_NAME) as
    | { value: string }
    | undefined;
  return row === undefined ? null : JSON.parse(row.value);
};

test("the projection is the base price until traffic or tenants pass what is included", () => {
  const quiet = wfpReadiness("2026-12-25", { tenants: 3, active: 2, firstSeen: 1, dailyRequests: 1000 });
  assert.equal(quiet.projected_monthly_requests, 30_000);
  assert.equal(quiet.projected_monthly_usd, 25);
  assert.equal(quiet.signal_met, false);

  // 1M a day is 30M a month: 10M past the included 20M at $0.30 a million.
  const busy = wfpReadiness("2026-12-25", { tenants: 1200, active: 1100, firstSeen: 0, dailyRequests: 1_000_000 });
  assert.equal(busy.projected_monthly_requests, 30_000_000);
  // $25 + $3 of requests + 100 scripts past 1,000 at $0.02.
  assert.equal(busy.projected_monthly_usd, 30);
  assert.equal(busy.signal_met, true);

  assert.equal(
    wfpReadiness("d", { tenants: 0, active: WFP_ACTIVE_TENANT_SIGNAL, firstSeen: 0, dailyRequests: 0 }).signal_met,
    true,
  );
  assert.equal(
    wfpReadiness("d", { tenants: 0, active: WFP_ACTIVE_TENANT_SIGNAL - 1, firstSeen: 0, dailyRequests: 0 }).signal_met,
    false,
  );
});

test("a day's requests come from the change since the binding's last rollup", () => {
  assert.equal(dailyRequestDelta(null, "2026-12-25", 10), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-25", requests: 4 }, "2026-12-25", 10), null);
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 4 }, "2026-12-25", 10), 6);
  // Two days since the last rollup: the change is spread over both.
  assert.equal(dailyRequestDelta({ day: "2026-12-23", requests: 4 }, "2026-12-25", 10), 3);
  // A counter that started again (a migrated binding) is not a negative day.
  assert.equal(dailyRequestDelta({ day: "2026-12-24", requests: 40 }, "2026-12-25", 10), null);
  assert.equal(dailyRequestDelta({ day: 5, requests: 4 }, "2026-12-25", 10), null);
  assert.equal(parsePreviousRollup(null), null);
  assert.equal(parsePreviousRollup("not json"), null);
  assert.deepEqual(parsePreviousRollup('{"day":"2026-12-24","requests":3}'), { day: "2026-12-24", requests: 3 });
});

test("the meter pass writes the readiness record once its day's pass completes", async () => {
  const ids = ["1".repeat(32), "2".repeat(32), "3".repeat(32)];
  const { db, adapter } = buildTenancy(ids);
  const env = { TENANCY_DB: adapter as never };
  const counts = new Map([
    [ids[0], 100],
    [ids[1], 50],
    [ids[2], 7],
  ]);

  // Day one: nobody has an earlier rollup, so every binding is first seen.
  await meterTick(env, stubFor(counts), { now: new Date("2026-12-24T03:00:00Z") });
  const first = readiness(db);
  assert.equal(first.day, "2026-12-24");
  assert.equal(first.tenants, 3);
  assert.equal(first.first_seen, 3);
  assert.equal(first.active_tenants, 0);
  assert.equal(first.daily_requests, 0);

  // Day two: two bindings made requests, the third made none.
  counts.set(ids[0], 400);
  counts.set(ids[1], 60);
  await meterTick(env, stubFor(counts), { now: new Date("2026-12-25T03:00:00Z") });
  const second = readiness(db);
  assert.equal(second.day, "2026-12-25");
  assert.equal(second.tenants, 3);
  assert.equal(second.first_seen, 0);
  assert.equal(second.active_tenants, 2);
  assert.equal(second.daily_requests, 310);
  assert.equal(second.projected_monthly_requests, 9300);
  assert.equal(second.projected_monthly_usd, 25);
  assert.equal(second.signal_met, false);

  // A later tick the same day leaves the record as it was.
  db.prepare("UPDATE meta SET value = ? WHERE name = ?").run('{"marker":true}', WFP_READINESS_NAME);
  await meterTick(env, stubFor(counts), { now: new Date("2026-12-25T09:00:00Z") });
  assert.deepEqual(readiness(db), { marker: true });
});

test("a pass split across ticks tallies every page, and a state saved before the tally still resumes", async () => {
  const ids = ["4".repeat(32), "5".repeat(32), "6".repeat(32)];
  const { db, adapter } = buildTenancy(ids);
  const env = { TENANCY_DB: adapter as never };
  for (let i = 0; i < ids.length; i++) {
    db.prepare("UPDATE account SET meter_rollup = ? WHERE account_id = ?").run(
      JSON.stringify({ day: "2026-12-24", requests: 10 }),
      `acct-${i}`,
    );
  }

  // A state from before this change: no tally fields, one binding done.
  db.prepare("INSERT INTO meta (name, value) VALUES (?, ?)").run(
    METER_DRIVER_NAME,
    JSON.stringify({ v: 1, day: "2026-12-25", after: ids[0], done: false, written: 1, failures: 0 }),
  );
  const counts = new Map(ids.map((id) => [id, 30]));
  const tick = { now: new Date("2026-12-25T03:00:00Z"), bindings: 1, maxBindings: 1 };
  await meterTick(env, stubFor(counts), tick);
  assert.equal(readiness(db), null);
  await meterTick(env, stubFor(counts), tick);
  await meterTick(env, stubFor(counts), tick);
  const record = readiness(db);
  assert.equal(record.tenants, 3);
  // The binding rolled up before the tally existed is not counted twice
  // or at all: only the two this pass read are active.
  assert.equal(record.active_tenants, 2);
  assert.equal(record.daily_requests, 40);
});
