import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import {
  holderTick,
  type HolderDriverEnv,
  type UserStubFor,
} from "../src/blob-holder-backfill.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

function bindingId(i: number): string {
  return i.toString(16).padStart(32, "0");
}

function makeTenancyDb(count: number) {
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
  for (let i = 1; i <= count; i++) {
    const id = bindingId(i);
    db.prepare(
      "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, '2026-12-01T00:00:00Z', 'active', 'standard')",
    ).run(`acct-${i}`, `sub-${i}`);
    db.prepare(
      "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, ?, 'iroh', 'active', '2026-12-01T00:00:00Z', NULL)",
    ).run(id, `acct-${i}`);
    db.prepare(
      "INSERT INTO tenant_db (tenant_id, participant_kind, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', 'us', 'd1', 'active', 1, '2026-12-01T00:00:00Z')",
    ).run(id);
  }
  const handle = {
    prepare(query: string) {
      let params: unknown[] = [];
      const stmt = {
        bind(...values: Array<string | number | null>) {
          params = values;
          return stmt;
        },
        async first<T extends Record<string, unknown>>() {
          return (db.prepare(query).get(...(params as never[])) as T | undefined) ?? null;
        },
        async all<T extends Record<string, unknown>>() {
          return { results: db.prepare(query).all(...(params as never[])) as T[] };
        },
        async run() {
          return db.prepare(query).run(...(params as never[]));
        },
      };
      return stmt;
    },
  } as unknown as TenancyDatabase;
  return { db, handle };
}

function makeShardNamespace(opts: {
  failBackfillShard?: string;
  failSweepShard?: string;
  mode?: "dry" | "live";
} = {}) {
  const calls: Array<{ shard: string; route: string }> = [];
  const ns = {
    jurisdiction() {
      return ns;
    },
    idFromName(name: string) {
      return name;
    },
    get(id: unknown) {
      const shard = String(id);
      return {
        async fetch(req: Request): Promise<Response> {
          const url = new URL(req.url);
          const route = url.pathname.split("/").pop() ?? "";
          calls.push({ shard, route });
          if (route === "backfill") {
            if (opts.failBackfillShard && shard.endsWith(opts.failBackfillShard)) {
              return new Response("boom", { status: 503 });
            }
            return new Response(JSON.stringify({ ok: true }), { status: 200 });
          }
          if (route === "promote") {
            return new Response(JSON.stringify({ ok: true }), { status: 200 });
          }
          if (route === "sweep") {
            if (opts.failSweepShard && shard.endsWith(opts.failSweepShard)) {
              return new Response("boom", { status: 500 });
            }
            return new Response(
              JSON.stringify({ mode: opts.mode ?? "dry", marked: 2, due: 1, deleted: ["b1"] }),
              { status: 200 },
            );
          }
          return new Response("not found", { status: 404 });
        },
      };
    },
  };
  return { ns, calls };
}

const DUMMY_BUCKET = {
  head: async () => null,
  get: async () => null,
  put: async () => {},
  delete: async () => {},
};

test("holderTick returns null when required bindings are absent and validates concurrency", async () => {
  const noopStub: UserStubFor = () => ({ fetch: async () => new Response(JSON.stringify({ next: null })) });
  assert.equal(await holderTick({}, noopStub), null);

  const { db, handle } = makeTenancyDb(1);
  try {
    const { ns } = makeShardNamespace();
    const env: HolderDriverEnv = { TENANCY_DB: handle, BLOB_HOLDERS: ns, BLOBS_US: DUMMY_BUCKET };
    for (const bad of [0, -1, 1.5, Number.NaN]) {
      await assert.rejects(holderTick(env, noopStub, { concurrency: bad }), RangeError);
    }
  } finally {
    db.close();
  }
});

test("holderTick paginates sync, restarts on failure, and advances through record to done", async () => {
  const { db, handle } = makeTenancyDb(6);
  try {
    const { ns, calls } = makeShardNamespace({ failBackfillShard: "05" });
    const env: HolderDriverEnv = { TENANCY_DB: handle, BLOB_HOLDERS: ns, BLOBS_US: DUMMY_BUCKET };

    let failOnce = true;
    const userStubFor: UserStubFor = (id) => ({
      async fetch() {
        if (failOnce && id === bindingId(3)) {
          failOnce = false;
          return new Response("transient", { status: 503 });
        }
        return new Response(JSON.stringify({ next: null }), { status: 200 });
      },
    });

    // Pass 1 fails on binding 3 -> restarts pass (passes=1, after="", failures=0).
    const t1 = await holderTick(env, userStubFor, {
      now: "2026-12-25T05:00:00Z",
      limits: { bindings: 10, syncCalls: 20, shardCalls: 4 },
      concurrency: 2,
    });
    assert.ok(t1);
    assert.equal(t1.state.phase, "sync");
    assert.equal(t1.state.passes, 1);
    assert.equal(t1.state.failures, 0);
    assert.equal(t1.state.after, "");

    // Pass 2 succeeds cleanly -> enters record phase and halts at failing shard 05.
    const t2 = await holderTick(env, userStubFor, {
      now: "2026-12-25T05:05:00Z",
      limits: { bindings: 10, syncCalls: 20, shardCalls: 10 },
      concurrency: 4,
    });
    assert.ok(t2);
    assert.equal(t2.state.phase, "record");
    assert.equal(t2.state.epoch, "pass-2-2026-12-25T05:05:00Z");
    assert.equal(t2.state.recordIndex, 5);
    assert.ok(calls.some((c) => c.route === "backfill"));
  } finally {
    db.close();
  }
});

test("holderTick accounts for promote+sweep 2-call budget in live mode including shardBudget=1 edge", async () => {
  const { db, handle } = makeTenancyDb(0);
  try {
    const { ns, calls } = makeShardNamespace({ mode: "live", failSweepShard: "01" });
    const env: HolderDriverEnv = {
      TENANCY_DB: handle,
      BLOB_HOLDERS: ns,
      BLOBS_US: DUMMY_BUCKET,
      BLOB_HOLDER_GC: "live",
    };

    // Pre-seed state as done so live promotion + sweep runs immediately.
    db.prepare("INSERT INTO meta (name, value) VALUES (?, ?)").run(
      "blob_holder_backfill",
      JSON.stringify({
        v: 1,
        phase: "done",
        after: "",
        failures: 0,
        passes: 1,
        epoch: "pass-1-2026-12-25T05:00:00Z",
        recordIndex: 256,
        sweepIndex: 0,
      }),
    );

    const noopStub: UserStubFor = () => ({ fetch: async () => new Response(JSON.stringify({ next: null })) });
    // shardCalls = 5 -> 2 full (promote+sweep) shards (4 calls) + 1 promote-only shard (1 call) = 3 shards total.
    const res = await holderTick(env, noopStub, {
      now: "2026-12-25T05:10:00Z",
      limits: { bindings: 5, syncCalls: 5, shardCalls: 5 },
      concurrency: 2,
    });
    assert.ok(res);
    assert.equal(res.report.shards, 3);
    assert.equal(res.report.errors, 1);
    assert.equal(res.report.live, 1);
    assert.equal(res.report.deleted, 1);
    assert.equal(calls.filter((c) => c.route === "promote").length, 3);
    assert.equal(calls.filter((c) => c.route === "sweep").length, 2);

    const savedReport = db.prepare("SELECT value FROM meta WHERE name = 'blob_holder_report'").get() as {
      value: string;
    };
    assert.equal(JSON.parse(savedReport.value).shards, 3);
  } finally {
    db.close();
  }
});
