// Scale, concurrency, failure-isolation, and wrap-around tests for meterTick (#23109, #31790).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { HDR_METER_ROLLUP, METER_DRIVER_NAME, METER_ROLLUP_PATH, meterTick } from "../src/meter-rollup.ts";
import { WFP_READINESS_NAME } from "../src/wfp-readiness.ts";

function createTenancyDb(bindingIds: readonly string[]) {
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
  bindingIds.forEach((id, idx) => {
    db.prepare(
      "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, '2026-12-01T00:00:00Z', 'active', 'standard')",
    ).run(`acct-${idx}`, `sub-${idx}`);
    db.prepare(
      "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, ?, 'iroh', 'active', '2026-12-01T00:00:00Z', NULL)",
    ).run(id, `acct-${idx}`);
    db.prepare(
      "INSERT INTO tenant_db (tenant_id, participant_kind, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', 'us', 'turso', 'active', 1, '2026-12-01T00:00:00Z')",
    ).run(id);
  });
  const handle = {
    prepare(query: string) {
      let params: Array<string | number | null> = [];
      const stmt = {
        bind(...values: Array<string | number | null>) {
          params = values;
          return stmt;
        },
        async first<T extends Record<string, unknown>>(): Promise<T | null> {
          return (db.prepare(query).get(...(params as never[])) as T | undefined) ?? null;
        },
        async all<T extends Record<string, unknown>>(): Promise<{ results: T[] }> {
          return { results: db.prepare(query).all(...(params as never[])) as T[] };
        },
        async run() {
          db.prepare(query).run(...(params as never[]));
          return {};
        },
      };
      return stmt;
    },
  };
  return { db, handle };
}

test("meterTick returns null without TENANCY_DB and rejects non-positive options", async () => {
  const stubFor = () => ({ fetch: async () => new Response("{}") });
  assert.equal(await meterTick({}, stubFor), null);

  const { handle } = createTenancyDb([]);
  await assert.rejects(() => meterTick({ TENANCY_DB: handle }, stubFor, { bindings: 0 }), RangeError);
  await assert.rejects(() => meterTick({ TENANCY_DB: handle }, stubFor, { maxBindings: -1 }), RangeError);
  await assert.rejects(() => meterTick({ TENANCY_DB: handle }, stubFor, { concurrency: 0 }), RangeError);
});

test("meterTick isolates per-binding failures and carries unfinished cursor across UTC days", async () => {
  const ids = Array.from({ length: 5 }, (_, i) => String(i + 1).padStart(32, "0"));
  const { db, handle } = createTenancyDb(ids);
  const visited: string[] = [];

  const stubFor = (bindingId: string) => ({
    async fetch(req: Request): Promise<Response> {
      assert.equal(new URL(req.url).pathname, METER_ROLLUP_PATH);
      assert.equal(req.headers.get(HDR_METER_ROLLUP), "1");
      visited.push(bindingId);
      if (bindingId === ids[1]) return new Response("unavailable", { status: 503 });
      return Response.json({
        requests: 42,
        storage_bytes: 1024,
        kv_count: 3,
        kv_bytes: 256,
        blob_count: 1,
        blob_bytes: 512,
        bridge_bytes: 128,
        log_head: 10,
        budget_step: "normal",
      });
    },
  });

  // The first two bindings consume the budget even though the second one fails.
  const day1 = await meterTick({ TENANCY_DB: handle }, stubFor, {
    now: new Date("2026-12-24T23:00:00Z"),
    bindings: 2,
    maxBindings: 2,
    concurrency: 2,
  });
  assert.ok(day1);
  assert.equal(day1.day, "2026-12-24");
  assert.equal(day1.done, false);
  assert.equal(day1.written, 1);
  assert.equal(day1.failures, 1);
  assert.equal(day1.after, ids[1]);

  // Resume at the third binding and wrap back to the first two.
  assert.deepEqual(visited, ids.slice(0, 2));
  visited.length = 0;
  const day2 = await meterTick({ TENANCY_DB: handle }, stubFor, {
    now: new Date("2026-12-25T01:00:00Z"),
    bindings: 2,
    maxBindings: 10,
    concurrency: 2,
  });
  assert.ok(day2);
  assert.equal(day2.day, "2026-12-25");
  assert.equal(day2.start, ids[1]);
  assert.equal(day2.wrapped, true);
  assert.equal(day2.done, true);
  assert.equal(day2.written, 4);
  assert.equal(day2.failures, 1);
  assert.deepEqual(visited, [...ids.slice(2), ...ids.slice(0, 2)]);

  const driverRow = db.prepare("SELECT value FROM meta WHERE name = ?").get(METER_DRIVER_NAME) as { value: string };
  assert.ok(driverRow);
  const wfpRow = db.prepare("SELECT value FROM meta WHERE name = ?").get(WFP_READINESS_NAME) as { value: string };
  assert.ok(wfpRow);
});
