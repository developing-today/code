// Scale and concurrency regressions for meterTick worker pool and state recovery (#23109).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { METER_DRIVER_NAME, meterTick } from "../src/meter-rollup.ts";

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
    const accountId = `acct-${i}`;
    db.prepare(
      "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, '2026-12-01T00:00:00Z', 'active', 'standard')",
    ).run(accountId, `sub-${i}`);
    db.prepare(
      "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, ?, 'iroh', 'active', '2026-12-01T00:00:00Z', NULL)",
    ).run(id, accountId);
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
          first: async <T,>() => (stmt.get(...(params as never[])) as T | undefined) ?? null,
          all: async <T,>() => ({ results: stmt.all(...(params as never[])) as T[] }),
          run: async () => stmt.run(...(params as never[])),
        });
        return make([]);
      },
    },
  };
}

const B1 = "1".repeat(32);
const B2 = "2".repeat(32);
const B3 = "3".repeat(32);
const B4 = "4".repeat(32);

test("meterTick worker pool avoids head-of-line blocking behind a slow binding", async () => {
  const ids = [B1, B2, B3, B4];
  const { adapter } = buildTenancy(ids);
  let releaseSlow!: () => void;
  const slowGate = new Promise<void>((resolve) => {
    releaseSlow = resolve;
  });
  const completed: string[] = [];

  const tickPromise = meterTick(
    { TENANCY_DB: adapter as never },
    (bindingId) => ({
      async fetch() {
        if (bindingId === B1) {
          await slowGate;
        }
        completed.push(bindingId);
        return Response.json({
          requests: 1,
          storage_bytes: 10,
          kv_count: 1,
          kv_bytes: 10,
          blob_count: 0,
          blob_bytes: 0,
          bridge_bytes: 0,
          log_head: 1,
          budget_step: "normal",
        });
      },
    }),
    { now: new Date("2026-12-24T00:00:00Z"), bindings: 5, maxBindings: 5, concurrency: 2 },
  );

  // Wait briefly for the fast slot to drain B2, B3, and B4 while B1 is still blocked.
  await new Promise((r) => setTimeout(r, 20));
  assert.deepEqual(completed, [B2, B3, B4]);

  releaseSlow();
  const state = await tickPromise;
  assert.ok(state);
  assert.equal(state.written, 4);
  assert.equal(state.failures, 0);
  assert.equal(state.after, B4);
  assert.equal(state.done, true);
});

test("meterTick resets corrupted DriverState numeric fields cleanly", async () => {
  const { db, adapter } = buildTenancy([B1]);
  db.prepare("INSERT INTO meta (name, value) VALUES (?, ?)").run(
    METER_DRIVER_NAME,
    JSON.stringify({ v: 1, day: "2026-12-24", after: "", done: "bad", written: -5, failures: null }),
  );
  const state = await meterTick(
    { TENANCY_DB: adapter as never },
    () => ({
      async fetch() {
        return Response.json({
          requests: 2,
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
    }),
    { now: new Date("2026-12-24T00:00:00Z") },
  );
  assert.ok(state);
  assert.equal(state.written, 1);
  assert.equal(state.failures, 0);
  assert.equal(state.done, true);
});
