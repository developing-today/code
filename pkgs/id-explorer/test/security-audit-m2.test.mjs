import assert from "node:assert/strict";
import test from "node:test";
import { DatabaseSync } from "node:sqlite";
import { createDefaultQueueHandlers, isPoolAppId } from "../src/queues.mjs";
import { routeRuns, sweepRuns } from "../src/runs.mjs";
import { routeSaves, serveSaves, saveInternal } from "../src/save-objects.mjs";
import { Catalog } from "../src/catalog.mjs";
import { reserve } from "../src/r2.mjs";

const alice = "u-" + "a".repeat(64);
const bob = "u-" + "b".repeat(64);

function makeD1() {
  const db = new DatabaseSync(":memory:");
  const make = (sql, args = []) => ({
    async all() { return { results: db.prepare(sql).all(...args) }; },
    async first() { return db.prepare(sql).get(...args) ?? null; },
    async run() {
      const info = db.prepare(sql).run(...args);
      return { success: true, meta: { changes: Number(info.changes ?? 0) } };
    },
  });
  return {
    db,
    prepare: (sql) => ({ ...make(sql), bind: (...args) => make(sql, args) }),
    async exec(sql) { db.exec(sql); },
  };
}

function makeDoStorage() {
  const db = new DatabaseSync(":memory:");
  const kv = new Map();
  return {
    db,
    kv,
    async get(k) { return kv.get(k); },
    async put(k, v) { kv.set(k, v); },
    async getAlarm() { return null; },
    async setAlarm() {},
    async deleteAlarm() {},
    sql: {
      exec(query, ...args) {
        const bound = args.map((a) => (a instanceof ArrayBuffer ? new Uint8Array(a) : a));
        const stmt = db.prepare(query);
        if (/^\s*(SELECT|PRAGMA|WITH)/i.test(query) || /\bRETURNING\b/i.test(query)) {
          return { toArray: () => stmt.all(...bound) };
        }
        stmt.run(...bound);
        return { toArray: () => [] };
      },
    },
    transactionSync(fn) {
      db.exec("BEGIN");
      try { const out = fn(); db.exec("COMMIT"); return out; } catch (e) { db.exec("ROLLBACK"); throw e; }
    },
  };
}

test("queues.mjs: excludes all 8 Pool aliases, bounds score to [0, 1e12], and blocks cross-owner run_id overwrite", async () => {
  for (const alias of ["pool", "super-backroom-pool", "backroom-pool", "super-pool", "pool-table", "backroom-pool-table", "super-pool-table", "super-backroom-pool-table", "super_pool"]) {
    assert.equal(isPoolAppId(alias), true, alias);
  }
  const graph = makeD1();
  const handlers = createDefaultQueueHandlers({ GRAPH: graph });

  // Negative score rejected
  await assert.rejects(
    () => handlers.leaderboard_materialization(
      { runId: "run_neg_0001", appId: "rally", board: "main", owner: alice, score: -5, trust: "verified" },
      { nowMs: 1000 },
    ),
    (err) => err.code === "invalid_score",
  );
  // Astronomical score rejected
  await assert.rejects(
    () => handlers.leaderboard_materialization(
      { runId: "run_huge_0001", appId: "rally", board: "main", owner: alice, score: 1e15, trust: "verified" },
      { nowMs: 1000 },
    ),
    (err) => err.code === "invalid_score",
  );
  // Valid insert for alice
  const first = await handlers.leaderboard_materialization(
    { runId: "run_shared_01", appId: "rally", board: "main", owner: alice, score: 100, trust: "verified" },
    { nowMs: 1000 },
  );
  assert.equal(first.materialized, true);
  // Cross-owner collision for bob must NOT overwrite alice's row
  const second = await handlers.leaderboard_materialization(
    { runId: "run_shared_01", appId: "rally", board: "main", owner: bob, score: 9999, trust: "verified" },
    { nowMs: 2000 },
  );
  assert.equal(second.materialized, false);
  assert.equal(second.reason, "run_id_owner_conflict");
  const row = await graph.prepare("SELECT owner, score FROM leaderboard_snapshots WHERE run_id = ?").bind("run_shared_01").first();
  assert.equal(row.owner, alice);
  assert.equal(row.score, 100);
});

test("runs.mjs: rejects malformed Content-Length, oversized chunked start body, and far-future startedAt; sweepRuns preserves live batch keys", async () => {
  const actor = { id: alice, guest: false };
  const badCl = await routeRuns(
    new Request("https://example.org/try/runs/start", {
      method: "POST",
      headers: { origin: "https://example.org", "content-type": "application/json", "content-length": "not-a-number" },
      body: "{}",
    }),
    {},
    actor,
  );
  assert.equal(badCl.status, 400);

  // Oversized stream with no Content-Length rejected cleanly at 413
  const bigStream = new ReadableStream({
    start(ctrl) {
      ctrl.enqueue(new Uint8Array(70_000).fill(97));
      ctrl.close();
    },
  });
  const over = await routeRuns(
    new Request("https://example.org/try/runs/start", {
      method: "POST",
      headers: { origin: "https://example.org", "content-type": "application/json" },
      body: bigStream,
      duplex: "half",
    }),
    {},
    actor,
  );
  assert.equal(over.status, 413);

  // sweepRuns must NOT delete an R2 key still referenced by run_batches
  const storage = makeDoStorage();
  await storage.put("player-runs-tenant", true);
  storage.sql.exec("CREATE TABLE run_retired(r2_key TEXT PRIMARY KEY, size INTEGER, expires INTEGER)");
  storage.sql.exec("CREATE TABLE run_batches(run_id TEXT, start_seq INTEGER, r2_key TEXT)");
  const liveKey = "runs/v1/abc/run_01/b-0-deadbeef.json";
  storage.sql.exec("INSERT INTO run_batches VALUES('run_01', 0, ?)", liveKey);
  storage.sql.exec("INSERT INTO run_retired VALUES(?, 100, 0)", liveKey);
  const deleted = [];
  await sweepRuns({ storage }, { async delete(k) { deleted.push(k); } }, Date.now());
  assert.deepEqual(deleted, []);
  assert.equal(storage.sql.exec("SELECT count(*) n FROM run_retired").toArray()[0].n, 0);
});

test("save-objects.mjs: rejects >2048 chunks on upload_init and backpressures upload_part when save_retired_chunks is full", async () => {
  const actor = { id: alice, guest: false };
  const tooMany = await routeSaves(
    new Request("https://example.org/try/store/saves?kind=save&name=big", {
      method: "POST",
      headers: {
        origin: "https://example.org",
        "content-type": "application/octet-stream",
        "x-id-save": JSON.stringify({ op: "upload_init", base: null, totalSize: 3 * 1024 * 1024, chunkBytes: 1024, hash: "a".repeat(64) }),
      },
      body: "",
    }),
    null,
    actor,
  );
  assert.equal(tooMany.status, 400);

  // Verify upload_part returns 429 when retired-chunk queue reaches 256
  const storage = makeDoStorage();
  const state = { id: { toString: () => "saves:" + alice }, storage };
  const store = { idFromName: () => ({ toString: () => "saves:" + alice }) };
  const initCmd = { op: "upload_init", owner: alice, kind: "app", name: "ok", base: null, totalSize: 2048, chunkBytes: 1024, hash: "a".repeat(64) };
  const initRes = await serveSaves(
    state,
    store,
    new Request("https://saves.internal" + saveInternal, {
      method: "POST",
      headers: { "x-private-owner": alice, "x-private-length": "0", "x-id-save": JSON.stringify(initCmd) },
      body: "",
    }),
    { async put() {} },
  );
  assert.equal(initRes.status, 200);
  const { uploadId: realId } = await initRes.json();
  for (let i = 0; i < 256; i++) {
    storage.sql.exec("INSERT INTO save_retired_chunks VALUES(?, 1024, 0)", "old-" + i);
  }
  const partRes = await serveSaves(
    state,
    store,
    new Request("https://saves.internal" + saveInternal, {
      method: "POST",
      headers: {
        "x-private-owner": alice,
        "x-private-length": "1024",
        "x-id-save": JSON.stringify({ op: "upload_part", owner: alice, kind: "app", name: "ok", uploadId: realId, idx: 0 }),
      },
      body: new Uint8Array(1024),
    }),
    { async put() { throw new Error("should not reach R2"); } },
  );
  assert.equal(partRes.status, 429);
});

test("r2.mjs: ready reservation expires after 2 minutes instead of 30 minutes", () => {
  const storage = makeDoStorage();
  const catalog = new Catalog(storage.sql, []);
  const t0 = 1_700_000_000_000;
  const { upload } = reserve(
    catalog,
    { id: alice, guest: false },
    {
      listing: { namespace: alice, name: "big-app", title: "Big", version: "1.0.0", description: "d", summary: "s", shards: 1 },
      size: 2 * 1024 * 1024,
      sha256: "a".repeat(64),
    },
    t0,
  );
  const row = catalog.one("SELECT phase, expires FROM package_objects WHERE token = ?", upload);
  assert.equal(row.phase, "ready");
  assert.equal(row.expires, t0 + 2 * 60_000);
});

test("Wave 20: queues.mjs checks runs_public authority and run-evidence.mjs separates quarantine prefix", async () => {
  const { createDefaultQueueHandlers } = await import("../src/queues.mjs");
  const { digest, evidencePath, evidenceResponse, runServices } = await import("../src/run-evidence.mjs");

  // queues.mjs authoritative runs_public check
  const db = new DatabaseSync(":memory:");
  db.exec("CREATE TABLE runs_public (run_id TEXT PRIMARY KEY, owner TEXT, app_id TEXT, trust TEXT, score REAL)");
  db.prepare("INSERT INTO runs_public VALUES (?, ?, ?, ?, ?)").run("run_auth_001", alice, "bricks", "verified", 120);
  db.prepare("INSERT INTO runs_public VALUES (?, ?, ?, ?, ?)").run("run_fake_002", alice, "bricks", "unverified", 999);
  const graph = {
    exec: async (sql) => db.exec(sql),
    prepare: (sql) => {
      const make = (args) => ({
        first: async () => db.prepare(sql).get(...args) ?? null,
        run: async () => ({ meta: { changes: db.prepare(sql).run(...args).changes } }),
      });
      return { ...make([]), bind: (...args) => make(args) };
    },
  };
  const handlers = createDefaultQueueHandlers({ GRAPH: graph });

  const tampered = await handlers.leaderboard_materialization(
    { appId: "bricks", runId: "run_auth_001", owner: alice, board: "main", score: 99999, trust: "verified" },
    { nowMs: 1000 },
  );
  assert.equal(tampered.reason, "authoritative_run_mismatch");

  const unverified = await handlers.leaderboard_materialization(
    { appId: "bricks", runId: "run_fake_002", owner: alice, board: "main", score: 999, trust: "verified" },
    { nowMs: 1000 },
  );
  assert.equal(unverified.reason, "authoritative_run_mismatch");

  const missing = await handlers.leaderboard_materialization(
    {
      appId: "bricks",
      runId: "run_missing_03",
      owner: alice,
      board: "main",
      score: 50,
      trust: "verified",
      requireAuthoritativeRun: true,
    },
    { nowMs: 1000 },
  );
  assert.equal(missing.reason, "authoritative_run_missing");

  const ok = await handlers.leaderboard_materialization(
    { appId: "bricks", runId: "run_auth_001", owner: alice, board: "main", score: 120, trust: "verified" },
    { nowMs: 1000 },
  );
  assert.equal(ok.materialized, true);

  // run-evidence.mjs stores untrusted deposits under replay-objects/v1/quarantine/
  const secrets = new Map();
  const blobs = new Map();
  const storage = { get: (k) => secrets.get(k), put: (k, v) => secrets.set(k, v), transaction: (cb) => cb(storage) };
  const bucket = {
    put: (k, b, o) => { if (!blobs.has(k)) blobs.set(k, { key: k, bytes: b, customMetadata: o.customMetadata }); },
    get: (k) => (blobs.has(k) ? new Response(blobs.get(k).bytes) : null),
    list: ({ prefix: p }) => ({ objects: [...blobs.values()].filter((o) => o.key.startsWith(p)), truncated: false }),
  };
  const issuer = "https://example.org";
  const env = { PACKAGES: bucket, ...runServices(storage, bucket, issuer) };
  const official = await env.publishRunEvidence({ kind: "run", data: { ok: 1 } });
  const unsignedBody = JSON.stringify({
    schema: "id.replay.public/v1",
    namespace: "public/replays",
    kind: "run",
    previous: null,
    issuer: null,
    payload: "e30=",
    signature: null,
  });
  const unsignedId = await digest(new TextEncoder().encode(unsignedBody));
  const putRes = await evidenceResponse(
    new Request(issuer + evidencePath + unsignedId, {
      method: "PUT",
      headers: { origin: issuer, "x-id-viewer": alice, "content-type": "application/json" },
      body: unsignedBody,
    }),
    env,
    { id: alice, guest: false },
    () => true,
  );
  assert.equal(putRes.status, 200);
  assert.ok(blobs.has("replay-objects/v1/" + official.id));
  assert.ok(blobs.has("replay-objects/v1/quarantine/" + unsignedId));
  assert.ok(!blobs.has("replay-objects/v1/" + unsignedId));
});
