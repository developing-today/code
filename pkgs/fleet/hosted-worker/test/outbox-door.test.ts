// Outbox read-only pair tests (#18257): the door's outbox-list /
// outbox-metrics verbs over the creation_outbox rows the QueueStore
// now models. Oracle: the native broker's shapes — verb_outbox_list
// (repo/state filters, created_at ASC, limit 200, {rows}) and
// verb_outbox_metrics ({row:{per-state counts, oldest pending age,
// total attempts, last error class with circuit fallback,
// circuit_open_until}}) from turso_queue/stacks_outbox.rs +
// creation_outbox::metrics_of. The same expectations run against
// the fixture store and the libSQL store (real node:sqlite file),
// so the store implementations cannot drift apart. No outbox write
// verb is door-served: enqueue/claim/resolve stay unknown at the
// door.

import assert from "node:assert/strict";
import { test } from "node:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { executeQueueVerb, nativeQueueEnv } from "../src/queue.ts";
import { FixtureQueueStore, type OutboxRow, type QueueStore } from "../src/queue-store.ts";
import { LibSQLQueueStore, type SyncSqlDb } from "../src/libsql-queue-store.ts";
import { iso, type JsonObject } from "../src/queue-validate.ts";

const T0 = 1767225600; // 2026-01-01T00:00:00Z

function row(partial: Partial<OutboxRow> & { id: string }): OutboxRow {
  return {
    repo: "developing-today/code",
    kind: "issue",
    payload: { title: "t" },
    dedup_key: `k-${partial.id}`,
    payload_hash: "h",
    producer: "test",
    state: "pending",
    created_at: iso(T0),
    available_at: iso(T0),
    attempt_count: 0,
    max_attempts: 8,
    last_error_class: null,
    lease_owner: null,
    lease_until: null,
    github_number: null,
    github_url: null,
    completed_at: null,
    ...partial,
  };
}

async function seed(store: QueueStore): Promise<void> {
  await store.insertOutbox(
    row({ id: "a", created_at: iso(T0 - 600), attempt_count: 2, last_error_class: "rate_limit" }),
  );
  await store.insertOutbox(row({ id: "b", created_at: iso(T0 - 300), state: "uncertain", attempt_count: 1 }));
  await store.insertOutbox(
    row({
      id: "c",
      created_at: iso(T0 - 100),
      state: "done",
      attempt_count: 3,
      github_number: 42,
      github_url: "https://example.invalid/42",
      completed_at: iso(T0 - 50),
    }),
  );
  await store.insertOutbox(row({ id: "d", created_at: iso(T0 - 200), state: "pending", repo: "other/repo" }));
  await store.upsertOutboxCircuit({
    consecutive_rate_limits: 2,
    open_until: iso(T0 + 3600),
    last_error_class: "circuit_class",
    updated_at: iso(T0),
  });
}

async function checkPair(store: QueueStore, label: string): Promise<void> {
  const env = nativeQueueEnv(() => T0);
  await seed(store);

  const all = await executeQueueVerb(store, "outbox-list", {}, env);
  assert.equal(all["ok"], true, `${label}: list ok`);
  const rows = all["rows"] as JsonObject[];
  assert.deepEqual(
    rows.map((r) => r["id"]),
    ["a", "b", "d", "c"],
    `${label}: created_at ASC, native order`,
  );
  assert.deepEqual(rows[0]["payload"], { title: "t" }, `${label}: payload travels parsed`);

  const byRepo = await executeQueueVerb(store, "outbox-list", { repo: "other/repo" }, env);
  assert.deepEqual(
    ((byRepo["rows"] as JsonObject[]) ?? []).map((r) => r["id"]),
    ["d"],
    `${label}: repo filter`,
  );

  const byState = await executeQueueVerb(store, "outbox-list", { state: "pending" }, env);
  assert.deepEqual(
    ((byState["rows"] as JsonObject[]) ?? []).map((r) => r["id"]),
    ["a", "d"],
    `${label}: state filter`,
  );

  const metrics = await executeQueueVerb(store, "outbox-metrics", {}, env);
  assert.equal(metrics["ok"], true, `${label}: metrics ok`);
  assert.deepEqual(
    metrics["row"],
    {
      pending: 2,
      leased: 0,
      uncertain: 1,
      done: 1,
      blocked: 0,
      oldest_pending_age_seconds: 600,
      total_attempts: 6,
      last_error_class: "rate_limit",
      circuit_open_until: iso(T0 + 3600),
    },
    `${label}: metrics shape matches the native row`,
  );

  // No outbox write verb is door-served.
  for (const verb of ["outbox-enqueue", "outbox-claim", "outbox-resolve"]) {
    const refused = await executeQueueVerb(store, verb, {}, env);
    assert.equal(refused["ok"], false, `${label}: ${verb} refused at the door`);
  }
}

test("outbox read pair over the fixture store (#18257)", async () => {
  await checkPair(new FixtureQueueStore(), "fixture");
});

test("outbox read pair over the libSQL store (#18257)", async () => {
  const dir = mkdtempSync(join(tmpdir(), "fleet-outbox-door-"));
  const db = new DatabaseSync(join(dir, "fleet-queue.db"));
  try {
    const sql: SyncSqlDb = {
      exec(query: string, ...params: (string | number | bigint | boolean | null | ArrayBuffer | Uint8Array)[]) {
        const stmt = db.prepare(query);
        if (/^\s*(select|pragma|values|with)\b/i.test(query)) {
          const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
          return { toArray: () => rows };
        }
        stmt.run(...(params as never[]));
        return { toArray: () => [] as Record<string, unknown>[] };
      },
    };
    await checkPair(new LibSQLQueueStore(sql), "libsql");
  } finally {
    db.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("outbox metrics on an empty store answer zeroes, not an error (#18257)", async () => {
  const env = nativeQueueEnv(() => T0);
  const metrics = await executeQueueVerb(new FixtureQueueStore(), "outbox-metrics", {}, env);
  assert.deepEqual(metrics["row"], {
    pending: 0,
    leased: 0,
    uncertain: 0,
    done: 0,
    blocked: 0,
    oldest_pending_age_seconds: null,
    total_attempts: 0,
    last_error_class: null,
    circuit_open_until: null,
  });
});
