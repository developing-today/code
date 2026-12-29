// Comprehensive tests for pkgs/id-explorer/src/queues.mjs (S4.13).
// Covers schema validation, batch chunking, PBT idempotency across all 5 kinds,
// hard pool exclusion + trust === "verified", MBT retry/backoff/DLQ state machine,
// optional binding degradation, strict DO SqlStorageCursor safety, and node:sqlite D1/DO parity.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import {
  QUEUE_DLQ_VERSION,
  QUEUE_ENVELOPE_VERSION,
  QUEUE_KINDS,
  QUEUE_LIMITS,
  QueueJobError,
  chunkQueueMessages,
  computeBackoffSeconds,
  consumeQueueBatch,
  createD1IdempotencyStore,
  createDefaultQueueHandlers,
  createMemoryIdempotencyStore,
  createSqliteIdempotencyStore,
  enqueueAsyncBatch,
  enqueueAsyncJob,
  isPoolAppId,
  utf8ByteLength,
  validateQueueMessage,
} from "../src/queues.mjs";
import { notifyPrivateActors } from "../src/private-stream.mjs";
import { verifyServerRun } from "../src/runs.mjs";

const OWNER = "u-" + "a".repeat(64);
const OWNER_2 = "u-" + "b".repeat(64);

function makeRng(seed) {
  let s = seed >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 0x100000000;
  };
}

function makeMsg(body, attempts = 1) {
  const actions = [];
  return {
    body,
    attempts,
    actions,
    ack() {
      actions.push({ type: "ack" });
    },
    retry(opts) {
      actions.push({ type: "retry", opts });
    },
  };
}

// Strict single-consumption DO SqlStorageCursor simulation: throws if any cursor
// returned by sql.exec() is left unconsumed before the next exec() call or test end.
function wrapStrictDoSql(db) {
  let openCursor = false;
  const checkClosed = () => {
    if (openCursor) {
      throw new Error("DO SqlStorageCursor leak: previous cursor was not consumed.");
    }
  };
  return {
    exec(query, ...params) {
      checkClosed();
      const stmt = db.prepare(query);
      const isReader = /^\s*(SELECT|PRAGMA|WITH)\b/i.test(query) || /\bRETURNING\b/i.test(query);
      const rows = isReader ? stmt.all(...params) : (stmt.run(...params), []);
      openCursor = true;
      let consumed = false;
      const consume = () => {
        if (consumed) throw new Error("DO SqlStorageCursor consumed twice.");
        consumed = true;
        openCursor = false;
        return rows;
      };
      return {
        toArray() {
          return consume();
        },
        [Symbol.iterator]() {
          return consume()[Symbol.iterator]();
        },
      };
    },
    assertClean() {
      checkClosed();
    },
  };
}

function wrapD1FromSqlite(db) {
  return {
    prepare(query) {
      let args = [];
      const statement = {
        bind(...params) {
          args = params;
          return statement;
        },
        async first() {
          return db.prepare(query).get(...args) ?? null;
        },
        async all() {
          return { results: db.prepare(query).all(...args) };
        },
        async run() {
          const info = db.prepare(query).run(...args);
          return { success: true, meta: { changes: Number(info.changes ?? 0) } };
        },
      };
      return statement;
    },
  };
}

function validEnvelope(kind = "index_projection", overrides = {}) {
  return {
    version: QUEUE_ENVELOPE_VERSION,
    kind,
    dedupKey: `dedup-${kind}-1`,
    payload: { entityId: "ent-1", projectionKind: "card" },
    enqueuedAt: 1_766_100_000_000,
    ...overrides,
  };
}

test("ORA-QUEUE-SCHEMA: validates id.queue/v1 envelopes, rejects poison keys/non-finite/oversized, chunks 100 msgs & 256 KiB", async () => {
  for (const kind of QUEUE_KINDS) {
    const validated = validateQueueMessage(validEnvelope(kind));
    assert.equal(validated.envelope.kind, kind);
    assert.ok(validated.bytes > 0 && validated.bytes <= QUEUE_LIMITS.maxMessageBytes);
  }

  // Prototype pollution own keys (envelope and nested payload)
  const protoEnv = Object.defineProperty(validEnvelope(), "__proto__", {
    value: { polluted: true },
    enumerable: true,
  });
  assert.throws(() => validateQueueMessage(protoEnv), /Forbidden envelope key "__proto__"/);

  const ctorPayload = Object.defineProperty({}, "constructor", {
    value: "evil",
    enumerable: true,
  });
  assert.throws(
    () => validateQueueMessage(validEnvelope("index_projection", { payload: { nested: ctorPayload } })),
    /Forbidden key "constructor"/,
  );

  const prototypePayload = Object.defineProperty({}, "prototype", {
    value: {},
    enumerable: true,
  });
  assert.throws(
    () => validateQueueMessage(validEnvelope("index_projection", { payload: prototypePayload })),
    /Forbidden key "prototype"/,
  );

  // Version / kind / dedupKey / timestamp / extra top-level keys / non-finite numbers
  assert.throws(() => validateQueueMessage(validEnvelope("index_projection", { version: "id.queue/v9" })), /version/);
  assert.throws(() => validateQueueMessage(validEnvelope("bogus_kind")), /Unknown queue job kind/);
  assert.throws(() => validateQueueMessage(validEnvelope("gc", { dedupKey: "  " })), /dedupKey/);
  assert.throws(() => validateQueueMessage(validEnvelope("gc", { dedupKey: "a\nb" })), /dedupKey/);
  assert.throws(() => validateQueueMessage(validEnvelope("gc", { dedupKey: "x".repeat(257) })), /dedupKey/);
  assert.throws(() => validateQueueMessage(validEnvelope("gc", { enqueuedAt: Number.NaN })), /enqueuedAt/);
  assert.throws(() => validateQueueMessage(validEnvelope("gc", { extra: true })), /Unexpected envelope key/);
  assert.throws(() => validateQueueMessage(validEnvelope("gc", { payload: { n: Number.POSITIVE_INFINITY } })), /Non-finite/);
  assert.throws(() => validateQueueMessage(validEnvelope("gc", { payload: { n: Number.NaN } })), /Non-finite/);

  // Circular payload rejected cleanly
  const circular = {};
  circular.self = circular;
  assert.throws(() => validateQueueMessage(validEnvelope("gc", { payload: circular })), /Circular/);

  // >128 KiB message rejected
  assert.throws(
    () => validateQueueMessage(validEnvelope("gc", { payload: { blob: "z".repeat(QUEUE_LIMITS.maxMessageBytes) } })),
    /128 KiB/,
  );

  // Batch chunking by count (100 messages max)
  const sentBatches = [];
  const queueEnv = {
    SUPER_JOBS: {
      async send() {},
      async sendBatch(msgs) {
        const list = [...msgs];
        assert.ok(list.length <= QUEUE_LIMITS.maxBatchMessages);
        const totalBytes = list.reduce((sum, m) => sum + utf8ByteLength(JSON.stringify(m.body)), 0);
        assert.ok(totalBytes <= QUEUE_LIMITS.maxBatchBytes);
        sentBatches.push({ count: list.length, totalBytes });
      },
    },
  };
  const manySmall = Array.from({ length: 245 }, (_, i) => ({
    kind: "index_projection",
    dedupKey: `small-${i}`,
    payload: { entityId: `e-${i}`, projectionKind: "card" },
  }));
  const smallRes = await enqueueAsyncBatch(queueEnv, manySmall, { enqueuedAt: 1_766_100_000_000 });
  assert.equal(smallRes.queued, true);
  assert.equal(smallRes.total, 245);
  assert.equal(smallRes.batches, 3);
  assert.deepEqual(sentBatches.map((b) => b.count), [100, 100, 45]);

  // Batch chunking by byte cap (256 KiB max)
  sentBatches.length = 0;
  const largeJobs = Array.from({ length: 5 }, (_, i) => ({
    kind: "index_projection",
    dedupKey: `big-${i}`,
    payload: { entityId: `b-${i}`, projectionKind: "card", pad: "x".repeat(90 * 1024) },
  }));
  const bigRes = await enqueueAsyncBatch(queueEnv, largeJobs, { enqueuedAt: 1_766_100_000_000 });
  assert.equal(bigRes.batches, 3);
  assert.deepEqual(sentBatches.map((b) => b.count), [2, 2, 1]);
  assert.equal(chunkQueueMessages([]).length, 0);
});

test("ORA-QUEUE-IDEMPOTENCY: PBT 300 randomized jobs across all 5 kinds with intra/cross-batch dupes, out-of-order, restart", async () => {
  const rng = makeRng(0x54e13);
  const storeA = createMemoryIdempotencyStore();
  const db = new DatabaseSync(":memory:");
  const d1 = wrapD1FromSqlite(db);
  const sqliteStore = createD1IdempotencyStore(d1);

  const uniqueJobs = [];
  for (let i = 0; i < 300; i++) {
    const kind = QUEUE_KINDS[Math.floor(rng() * QUEUE_KINDS.length)];
    uniqueJobs.push({
      version: QUEUE_ENVELOPE_VERSION,
      kind,
      dedupKey: `pbt-${kind}-${i}`,
      payload: { seq: i, tag: `t${Math.floor(rng() * 10)}` },
      enqueuedAt: 1_766_100_000_000 + Math.floor(rng() * 50_000),
    });
  }

  // Build deliveries containing intra-batch and cross-batch duplicates shuffled out of order.
  const deliveries = [...uniqueJobs];
  for (let i = 0; i < 180; i++) {
    deliveries.push(uniqueJobs[Math.floor(rng() * uniqueJobs.length)]);
  }
  for (let i = deliveries.length - 1; i > 0; i--) {
    const j = Math.floor(rng() * (i + 1));
    [deliveries[i], deliveries[j]] = [deliveries[j], deliveries[i]];
  }

  const execCountsMem = new Map();
  const execCountsD1 = new Map();
  const makeCountingHandlers = (counts) =>
    Object.fromEntries(
      QUEUE_KINDS.map((kind) => [
        kind,
        async (payload, ctx) => {
          counts.set(ctx.envelope.dedupKey, (counts.get(ctx.envelope.dedupKey) ?? 0) + 1);
          return { ok: payload.seq };
        },
      ]),
    );

  // Split across 6 batches simulating worker restarts (fresh D1 store instance sharing same DB).
  for (let offset = 0; offset < deliveries.length; offset += 80) {
    const slice = deliveries.slice(offset, offset + 80);
    const memMsgs = slice.map((env) => makeMsg(env, 1));
    const d1Msgs = slice.map((env) => makeMsg(env, 1));
    await consumeQueueBatch({ messages: memMsgs }, {}, makeCountingHandlers(execCountsMem), { store: storeA });
    const restartedD1Store = createD1IdempotencyStore(d1);
    await consumeQueueBatch({ messages: d1Msgs }, { GRAPH: d1 }, makeCountingHandlers(execCountsD1), {
      store: restartedD1Store,
    });
    for (const m of [...memMsgs, ...d1Msgs]) {
      assert.deepEqual(m.actions, [{ type: "ack" }]);
    }
  }

  assert.equal(execCountsMem.size, 300);
  assert.equal(execCountsD1.size, 300);
  for (const job of uniqueJobs) {
    assert.equal(execCountsMem.get(job.dedupKey), 1, `memory handler ran once for ${job.dedupKey}`);
    assert.equal(execCountsD1.get(job.dedupKey), 1, `D1 handler ran once for ${job.dedupKey}`);
  }

  // Re-deliver everything after restart: 0 additional handler executions.
  const redelivery = uniqueJobs.slice(0, 50).map((env) => makeMsg(env, 2));
  const stats = await consumeQueueBatch(
    { messages: redelivery },
    { GRAPH: d1 },
    makeCountingHandlers(execCountsD1),
    { store: sqliteStore },
  );
  assert.equal(stats.deduped, 50);
  assert.equal(stats.acked, 0);

  // Hard pool exclusion & trust === "verified" on default leaderboard_materialization handler
  assert.equal(isPoolAppId("pool"), true);
  assert.equal(isPoolAppId("super-backroom-pool"), true);
  assert.equal(isPoolAppId("POOL"), true);
  assert.equal(isPoolAppId("pool-tournament-not-backroom"), false);

  const lbDb = new DatabaseSync(":memory:");
  const lbD1 = wrapD1FromSqlite(lbDb);
  const lbHandlers = createDefaultQueueHandlers({ GRAPH: lbD1 });
  const lbStore = createD1IdempotencyStore(lbD1);
  const lbBatch = [
    makeMsg(
      validEnvelope("leaderboard_materialization", {
        dedupKey: "lb-pool-1",
        payload: { runId: "run_pool_0001", appId: "pool", board: "default", owner: OWNER, score: 100, trust: "verified" },
      }),
    ),
    makeMsg(
      validEnvelope("leaderboard_materialization", {
        dedupKey: "lb-pool-2",
        payload: {
          runId: "run_pool_0002",
          appId: "super-backroom-pool",
          board: "default",
          owner: OWNER,
          score: 200,
          trust: "verified",
        },
      }),
    ),
    makeMsg(
      validEnvelope("leaderboard_materialization", {
        dedupKey: "lb-unverified",
        payload: {
          runId: "run_rally_001",
          appId: "rally",
          board: "classic",
          owner: OWNER,
          score: 999,
          trust: "self_reported",
        },
      }),
    ),
    makeMsg(
      validEnvelope("leaderboard_materialization", {
        dedupKey: "lb-verified-ok",
        payload: {
          runId: "run_rally_002",
          appId: "rally",
          board: "classic",
          owner: OWNER_2,
          score: 420,
          metric: "points",
          trust: "verified",
        },
      }),
    ),
  ];
  await consumeQueueBatch({ messages: lbBatch }, { GRAPH: lbD1 }, lbHandlers, { store: lbStore });
  const rows = lbDb.prepare("SELECT run_id, app_id, owner, score, trust FROM leaderboard_snapshots").all();
  assert.equal(rows.length, 1);
  assert.equal(rows[0].run_id, "run_rally_002");
  assert.equal(rows[0].app_id, "rally");
  assert.equal(rows[0].trust, "verified");
  // Also verify SQL CHECK constraint refuses direct pool/unverified insert even outside JS
  assert.throws(() =>
    lbDb
      .prepare(
        "INSERT INTO leaderboard_snapshots VALUES('bad1','pool','default',?,1,NULL,'verified',1,1)",
      )
      .run(OWNER),
  );
  assert.throws(() =>
    lbDb
      .prepare(
        "INSERT INTO leaderboard_snapshots VALUES('bad2','rally','default',?,1,NULL,'self_reported',1,1)",
      )
      .run(OWNER),
  );

  // Verify index_projection genuinely persists into D1 queue_projections
  const projMsg = makeMsg(
    validEnvelope("index_projection", {
      dedupKey: "proj-1",
      payload: { entityId: "cab:rally", projectionKind: "cabinet", room: "arcade", data: { active: true } },
    }),
  );
  await consumeQueueBatch({ messages: [projMsg] }, { GRAPH: lbD1 }, lbHandlers, { store: lbStore });
  const projRows = lbDb
    .prepare("SELECT entity_id, projection_kind, room FROM queue_projections")
    .all()
    .map((r) => ({ ...r }));
  assert.deepEqual(projRows, [{ entity_id: "cab:rally", projection_kind: "cabinet", room: "arcade" }]);
  db.close();
  lbDb.close();
});

test("ORA-QUEUE-RETRY-DLQ: MBT transient retry backoff cap, poison DLQ+ack, retries exhausted, DLQ failure retry, mixed-batch isolation", async () => {
  // Exponential backoff bounded strictly by CF max 43200s
  assert.equal(computeBackoffSeconds(1, { baseBackoffSeconds: 5 }), 5);
  assert.equal(computeBackoffSeconds(2, { baseBackoffSeconds: 5 }), 10);
  assert.equal(computeBackoffSeconds(3, { baseBackoffSeconds: 5 }), 20);
  assert.equal(computeBackoffSeconds(50, { baseBackoffSeconds: 5 }), 43200);
  assert.equal(computeBackoffSeconds(10_000, { baseBackoffSeconds: 5, maxBackoffSeconds: 999_999 }), 43200);

  const dlqRecords = [];
  const store = createMemoryIdempotencyStore();
  const dlqBinding = {
    async send(record) {
      dlqRecords.push(record);
    },
  };

  let transientCount = 0;
  const handlers = {
    index_projection: async () => {
      transientCount++;
      if (transientCount === 1) throw new Error("transient D1 timeout");
      return { recovered: true };
    },
    gc: async () => {
      throw new QueueJobError("bad gc payload", { retryable: false, code: "bad_gc" });
    },
    notification: async () => {
      throw new Error("still down");
    },
    replay_audit: async () => ({ audited: true }),
    leaderboard_materialization: async () => ({ ok: true }),
  };

  // Mixed batch:
  // 1) poison schema
  // 2) unknown kind
  // 3) oversized message (>128 KiB)
  // 4) transient error attempt 1 -> retry({ delaySeconds: 5 })
  // 5) permanent error -> immediate DLQ + ack
  // 6) retryable error at maxRetries (5) -> DLQ + ack
  // 7) healthy sibling -> MUST still ack!
  const poison = makeMsg({ version: "wrong", kind: "gc", dedupKey: "p1", payload: {}, enqueuedAt: 1 });
  const unknown = makeMsg(validEnvelope("does_not_exist", { dedupKey: "u1" }));
  const oversized = makeMsg(
    validEnvelope("replay_audit", { dedupKey: "big1", payload: { blob: "a".repeat(132 * 1024) } }),
  );
  const transient = makeMsg(validEnvelope("index_projection", { dedupKey: "tr1" }), 1);
  const permanent = makeMsg(validEnvelope("gc", { dedupKey: "perm1" }), 1);
  const exhausted = makeMsg(validEnvelope("notification", { dedupKey: "ex1" }), 5);
  const healthy = makeMsg(validEnvelope("replay_audit", { dedupKey: "ok1" }), 1);

  const stats = await consumeQueueBatch(
    { messages: [poison, unknown, oversized, transient, permanent, exhausted, healthy] },
    { SUPER_JOBS_DLQ: dlqBinding },
    handlers,
    { store, maxRetries: 5, now: () => 1_766_100_005_000 },
  );

  assert.equal(stats.total, 7);
  assert.equal(stats.acked, 1);
  assert.equal(stats.retried, 1);
  assert.equal(stats.deadLettered, 5);
  assert.equal(stats.dlqFailures, 0);

  assert.deepEqual(poison.actions, [{ type: "ack" }]);
  assert.deepEqual(unknown.actions, [{ type: "ack" }]);
  assert.deepEqual(oversized.actions, [{ type: "ack" }]);
  assert.deepEqual(transient.actions, [{ type: "retry", opts: { delaySeconds: 5 } }]);
  assert.deepEqual(permanent.actions, [{ type: "ack" }]);
  assert.deepEqual(exhausted.actions, [{ type: "ack" }]);
  assert.deepEqual(healthy.actions, [{ type: "ack" }]);

  // Receipt recorded ONLY after success (transient must NOT have a receipt yet).
  assert.equal(await store.hasReceipt("tr1"), false);
  assert.equal(await store.hasReceipt("ok1"), true);

  // Verify DLQ envelope metadata (sanitized, bodySha256 present, version id.queue-dlq/v1)
  assert.equal(dlqRecords.length, 5);
  for (const rec of dlqRecords) {
    assert.equal(rec.version, QUEUE_DLQ_VERSION);
    assert.match(rec.bodySha256, /^[a-f0-9]{64}$/);
    assert.equal(rec.deadLetteredAt, 1_766_100_005_000);
  }
  assert.deepEqual(
    dlqRecords.map((r) => r.reason),
    ["invalid_version", "unknown_kind", "message_too_large", "permanent_error", "retries_exhausted"],
  );

  // Retry transient message -> now succeeds, records receipt, acks!
  const transientRetry = makeMsg(validEnvelope("index_projection", { dedupKey: "tr1" }), 2);
  const retryStats = await consumeQueueBatch(
    { messages: [transientRetry] },
    { SUPER_JOBS_DLQ: dlqBinding },
    handlers,
    { store, maxRetries: 5 },
  );
  assert.equal(retryStats.acked, 1);
  assert.equal(await store.hasReceipt("tr1"), true);

  // DLQ send failure MUST call msg.retry() (zero silent drops!)
  const failingDlqEnv = {
    SUPER_JOBS_DLQ: {
      async send() {
        throw new Error("DLQ unavailable");
      },
    },
  };
  const dropTest = makeMsg({ version: "bad" }, 2);
  const dropStats = await consumeQueueBatch({ messages: [dropTest] }, failingDlqEnv, handlers, {
    store: createMemoryIdempotencyStore(),
  });
  assert.equal(dropStats.deadLettered, 0);
  assert.equal(dropStats.dlqFailures, 1);
  assert.equal(dropStats.retried, 1);
  assert.deepEqual(dropTest.actions, [{ type: "retry", opts: { delaySeconds: 10 } }]);
});

test("ORA-QUEUE-OPTIONAL-BINDING: missing SUPER_JOBS degrades cleanly and public.ts exports queue handler", async () => {
  const single = await enqueueAsyncJob({}, "index_projection", { entityId: "e1", projectionKind: "card" });
  assert.deepEqual(single, { queued: false, reason: "queue_binding_absent" });

  const batch = await enqueueAsyncBatch(null, [{ kind: "gc", payload: { target: "receipts" } }]);
  assert.deepEqual(batch, { queued: false, reason: "queue_binding_absent", total: 1, batches: 0 });

  const publicTs = readFileSync(new URL("../src/public.ts", import.meta.url), "utf8");
  assert.match(publicTs, /async queue\(/);
  assert.match(publicTs, /consumeQueueBatch\(/);
  const { runEnvironment } = await import("../src/run-evidence.mjs");
  const env = { SUPER_JOBS: {}, RUN_SERVICES: { RUN_ISSUER: "https://game.example" } };
  for (const origin of ["https://game.example", "https://alias.example"]) {
    assert.equal(runEnvironment(env, origin).SUPER_JOBS, env.SUPER_JOBS);
  }
  assert.match(publicTs, /return leagueResponse\([^;]*runEnvironment\(this\.env,\s*origin\),?\s*\)/);

  const realmsRelease = readFileSync(new URL("../src/realms-release.ts", import.meta.url), "utf8");
  assert.match(realmsRelease, /export default launchpad;/);
});

test("ORA-QUEUE-SQLITE-DO: strict single-consumption SqlStorageCursor, pruneReceipts, and queue_dlq persistence", async () => {
  const db = new DatabaseSync(":memory:");
  const strictSql = wrapStrictDoSql(db);
  const store = createSqliteIdempotencyStore(strictSql);

  assert.equal(await store.hasReceipt("r-old"), false);
  await store.recordReceipt("r-old", "gc", 1_000, { pruned: 2 });
  await store.recordReceipt("r-new", "index_projection", 50_000, { projected: true });
  // Duplicate insert is a safe no-op
  await store.recordReceipt("r-new", "index_projection", 99_999, { ignored: true });
  assert.equal(await store.hasReceipt("r-old"), true);
  assert.equal(await store.hasReceipt("r-new"), true);

  // Prune receipts older than 20_000 ms relative to 60_000
  const pruned = await store.pruneReceipts(60_000, 20_000);
  assert.equal(pruned, 1);
  assert.equal(await store.hasReceipt("r-old"), false);
  assert.equal(await store.hasReceipt("r-new"), true);

  // Dead-letter table persistence + list ordering
  await store.recordDeadLetter({
    version: QUEUE_DLQ_VERSION,
    reason: "permanent_error",
    error: "boom",
    kind: "gc",
    dedupKey: "k1",
    attempts: 1,
    bodySha256: "a".repeat(64),
    deadLetteredAt: 60_000,
  });
  await store.recordDeadLetter({
    version: QUEUE_DLQ_VERSION,
    reason: "retries_exhausted",
    error: "timeout",
    kind: "notification",
    dedupKey: "k2",
    attempts: 5,
    bodySha256: "b".repeat(64),
    deadLetteredAt: 61_000,
  });
  const dlq = await store.listDeadLetters(10);
  assert.equal(dlq.length, 2);
  assert.equal(dlq[0].dedupKey, "k2");
  assert.equal(dlq[1].dedupKey, "k1");

  strictSql.assertClean();
  db.close();
});

test("ORA-QUEUE-NOTIFY-REAL: wired notifyPrivateActors retries on throw/500/503 and partial failures without double-notifying", async () => {
  // 1) 100% throwing STORE DO must retry (never ack or record receipt)
  const storeThrow = createMemoryIdempotencyStore();
  const throwEnv = {
    STORE: {
      idFromName: (n) => ({ toString: () => n }),
      get: () => ({
        async fetch() {
          throw new Error("STORE DO unavailable 503");
        },
      }),
    },
  };
  const handlersThrow = createDefaultQueueHandlers(throwEnv, { notifyActors: notifyPrivateActors });
  const msgThrow = makeMsg(
    validEnvelope("notification", {
      dedupKey: "notify-throw-1",
      payload: { actorIds: [OWNER, OWNER_2], event: { type: "ping" } },
    }),
    1,
  );
  const statsThrow = await consumeQueueBatch({ messages: [msgThrow] }, throwEnv, handlersThrow, { store: storeThrow });
  assert.equal(statsThrow.acked, 0);
  assert.equal(statsThrow.retried, 1);
  assert.deepEqual(msgThrow.actions, [{ type: "retry", opts: { delaySeconds: 5 } }]);
  assert.equal(await storeThrow.hasReceipt("notify-throw-1"), false);

  // 2) 100% HTTP 500/503 must retry
  for (const status of [500, 503]) {
    const storeHttp = createMemoryIdempotencyStore();
    const httpEnv = {
      STORE: {
        idFromName: (n) => ({ toString: () => n }),
        get: () => ({
          async fetch() {
            return new Response("down", { status });
          },
        }),
      },
    };
    const handlersHttp = createDefaultQueueHandlers(httpEnv, { notifyActors: notifyPrivateActors });
    const msgHttp = makeMsg(
      validEnvelope("notification", {
        dedupKey: `notify-${status}`,
        payload: { actorIds: [OWNER], event: { type: "ping" } },
      }),
      1,
    );
    const statsHttp = await consumeQueueBatch({ messages: [msgHttp] }, httpEnv, handlersHttp, { store: storeHttp });
    assert.equal(statsHttp.acked, 0);
    assert.equal(statsHttp.retried, 1);
    assert.equal(await storeHttp.hasReceipt(`notify-${status}`), false);
  }

  // 3) 1-of-2 partial failure: retry delivers ONLY to the failed actor (per-actor receipt)
  const storePartial = createMemoryIdempotencyStore();
  const calls = new Map();
  let attempt = 0;
  const partialEnv = {
    STORE: {
      idFromName: (n) => ({ toString: () => n }),
      get: (id) => ({
        async fetch() {
          const name = id.toString();
          calls.set(name, (calls.get(name) ?? 0) + 1);
          if (attempt === 1 && name.endsWith(OWNER_2)) {
            return new Response("temp fail", { status: 503 });
          }
          return new Response(null, { status: 204 });
        },
      }),
    },
  };
  const handlersPartial = createDefaultQueueHandlers(partialEnv, { notifyActors: notifyPrivateActors });
  const envJob = validEnvelope("notification", {
    dedupKey: "notify-partial-1",
    payload: { actorIds: [OWNER, OWNER_2], event: { type: "invite" } },
  });

  attempt = 1;
  const msg1 = makeMsg(envJob, 1);
  const s1 = await consumeQueueBatch({ messages: [msg1] }, partialEnv, handlersPartial, { store: storePartial });
  assert.equal(s1.retried, 1);
  assert.equal(s1.acked, 0);
  assert.equal(await storePartial.hasReceipt("notify-partial-1"), false);
  assert.equal(await storePartial.hasNotifyReceipt("notify-partial-1", OWNER), true);
  assert.equal(await storePartial.hasNotifyReceipt("notify-partial-1", OWNER_2), false);

  attempt = 2;
  const msg2 = makeMsg(envJob, 2);
  const s2 = await consumeQueueBatch({ messages: [msg2] }, partialEnv, handlersPartial, { store: storePartial });
  assert.equal(s2.acked, 1);
  assert.equal(s2.retried, 0);
  assert.equal(await storePartial.hasReceipt("notify-partial-1"), true);
  assert.equal(calls.get("private-stream:v1:" + OWNER), 1, "already-delivered actor must not be double-notified");
  assert.equal(calls.get("private-stream:v1:" + OWNER_2), 2, "failed actor must be retried");
});

test("ORA-QUEUE-REPLAY-AUDIT-ENVELOPE: cold D1, non-ended run, real verifyServerRun 422/200, and 503 retry", async () => {
  const coldDb = new DatabaseSync(":memory:");
  const coldD1 = wrapD1FromSqlite(coldDb);
  const dlq = [];
  const makeBundleStore = (storedObj) => ({
    idFromName: (n) => ({ toString: () => n }),
    get: () => ({
      async fetch() {
        return Response.json(storedObj, { status: 200 });
      },
    }),
  });

  // 1) Cold D1 without runs_public table returns clean permanent run_not_found (no retry storm)
  const hCold = createDefaultQueueHandlers(
    { GRAPH: coldD1, STORE: makeBundleStore({}) },
    { verifyRun: verifyServerRun },
  );
  const mCold = makeMsg(validEnvelope("replay_audit", { dedupKey: "ra-cold", payload: { runId: "run_missing_01" } }));
  const sCold = await consumeQueueBatch({ messages: [mCold] }, { GRAPH: coldD1 }, hCold, {
    onDeadLetter: async (r) => dlq.push(r),
  });
  assert.equal(sCold.deadLettered, 1);
  assert.match(dlq[0].error, /not found/i);

  // 2) Non-ended run refused cleanly with run_not_ended
  const hActive = createDefaultQueueHandlers(
    { GRAPH: coldD1, STORE: makeBundleStore({ row: { status: "active" }, header: { appId: "rally" } }) },
    { verifyRun: verifyServerRun },
  );
  const mActive = makeMsg(
    validEnvelope("replay_audit", { dedupKey: "ra-active", payload: { runId: "run_active_001", owner: OWNER } }),
  );
  await consumeQueueBatch({ messages: [mActive] }, { GRAPH: coldD1 }, hActive, {
    onDeadLetter: async (r) => dlq.push(r),
  });
  assert.match(dlq[1].error, /Only ended runs/i);

  // 3) Real verifyServerRun returning 422 build_mismatch dead-letters visibly instead of silent ack
  const tamperedBundle = {
    row: { status: "ended" },
    header: {
      format: "id.run/v1",
      runId: "run_tampered_01",
      appId: "rally",
      buildSha256: "wrong-build",
      seed: "42",
    },
    frames: [],
    summary: { ticks: 0, status: "ended" },
  };
  const h422 = createDefaultQueueHandlers(
    { GRAPH: coldD1, STORE: makeBundleStore(tamperedBundle) },
    { verifyRun: verifyServerRun },
  );
  const m422 = makeMsg(
    validEnvelope("replay_audit", { dedupKey: "ra-422", payload: { runId: "run_tampered_01", owner: OWNER } }),
  );
  const s422 = await consumeQueueBatch({ messages: [m422] }, { GRAPH: coldD1 }, h422, {
    onDeadLetter: async (r) => dlq.push(r),
  });
  assert.equal(s422.acked, 0);
  assert.equal(s422.deadLettered, 1);
  assert.match(dlq[2].error, /HTTP 422.*Build SHA-256 mismatch/);

  // 4) 200 envelope unwraps trust/verified/replayed/reason cleanly
  const store200 = createMemoryIdempotencyStore();
  const h200 = createDefaultQueueHandlers(
    { GRAPH: coldD1, STORE: makeBundleStore(tamperedBundle) },
    {
      verifyRun: async () => ({
        statusCode: 200,
        result: { ok: true, verified: true, replayed: true, trust: "verified", reason: "exact_match" },
      }),
    },
  );
  const m200 = makeMsg(
    validEnvelope("replay_audit", { dedupKey: "ra-200", payload: { runId: "run_verified_01", owner: OWNER } }),
  );
  const s200 = await consumeQueueBatch({ messages: [m200] }, { GRAPH: coldD1 }, h200, { store: store200 });
  assert.equal(s200.acked, 1);
  assert.deepEqual(store200.receipts.get("ra-200").result, {
    audited: true,
    runId: "run_verified_01",
    statusCode: 200,
    ok: true,
    verified: true,
    trust: "verified",
    replayed: true,
    status: null,
    reason: "exact_match",
  });

  // 5) 503 envelope retries
  const h503 = createDefaultQueueHandlers(
    { GRAPH: coldD1, STORE: makeBundleStore(tamperedBundle) },
    { verifyRun: async () => ({ statusCode: 503, result: { ok: false, error: "busy" } }) },
  );
  const m503 = makeMsg(
    validEnvelope("replay_audit", { dedupKey: "ra-503", payload: { runId: "run_busy_0001", owner: OWNER } }),
  );
  const s503 = await consumeQueueBatch({ messages: [m503] }, { GRAPH: coldD1 }, h503, { store: store200 });
  assert.equal(s503.retried, 1);
  assert.equal(s503.acked, 0);
  coldDb.close();
});

test("ORA-QUEUE-ADVERSARIAL: gc skipped/nowMs, empty-env DLQ retry, hostile getters, global sanitizeError, NaN limits, TOCTOU, attempts, array forbidden keys", async () => {
  // 1) gc target: "all" without doState reports skipped sweepers; with doState passes nowMs to sweepPackages
  const gcStore = createMemoryIdempotencyStore();
  let seenNowMs = null;
  const hNoDo = createDefaultQueueHandlers({}, {});
  const rNoDo = await hNoDo.gc({ target: "all" }, { store: gcStore, nowMs: 123_456 });
  assert.deepEqual(rNoDo, {
    target: "all",
    prunedReceipts: 0,
    skipped: ["saves", "runs", "packages"],
    skippedReason: "gc_sweeper_requires_do_state",
  });
  const hWithDo = createDefaultQueueHandlers(
    {},
    {
      doState: { storage: {} },
      sweepSaves: async () => 1,
      sweepRuns: async () => 2,
      sweepPackages: async (_s, _b, now) => {
        seenNowMs = now;
      },
    },
  );
  const rWithDo = await hWithDo.gc({ target: "all" }, { store: gcStore, nowMs: 999_888 });
  assert.equal(seenNowMs, 999_888);
  assert.equal("skipped" in rWithDo, false);
  assert.equal(rWithDo.packagesSwept, true);

  // 2) Ephemeral memory store fallback with NO GRAPH/DLQ/opts.store must NEVER silently ack dead letters
  const poisonNoSink = makeMsg({ version: "bad" }, 1);
  const statsNoSink = await consumeQueueBatch({ messages: [poisonNoSink] }, {}, {});
  assert.equal(statsNoSink.deadLettered, 0);
  assert.equal(statsNoSink.dlqFailures, 1);
  assert.equal(statsNoSink.retried, 1);
  assert.deepEqual(poisonNoSink.actions, [{ type: "retry", opts: { delaySeconds: 5 } }]);

  // 3) Hostile throwing getters on body / kind / dedupKey / attempts must not abort batch
  const evilBody = {};
  Object.defineProperty(evilBody, "kind", {
    enumerable: true,
    get() {
      throw new Error("KIND_GETTER_BOOM");
    },
  });
  Object.defineProperty(evilBody, "dedupKey", {
    enumerable: true,
    get() {
      throw new Error("DEDUP_GETTER_BOOM");
    },
  });
  const evilMsg = {
    body: evilBody,
    get attempts() {
      throw new Error("ATTEMPTS_GETTER_BOOM");
    },
    actions: [],
    ack() {
      this.actions.push("ack");
    },
    retry(o) {
      this.actions.push(["retry", o]);
    },
  };
  const evilMsg2 = {
    get body() {
      throw new Error("BODY_GETTER_BOOM");
    },
    attempts: 1,
    actions: [],
    ack() {
      this.actions.push("ack");
    },
    retry(o) {
      this.actions.push(["retry", o]);
    },
  };
  const healthySibling = makeMsg(validEnvelope("gc", { dedupKey: "sib-ok" }), 1);
  const dlqRecords = [];
  const isoStats = await consumeQueueBatch(
    { messages: [evilMsg, evilMsg2, healthySibling] },
    {},
    { gc: async () => ({ ok: true }) },
    { onDeadLetter: async (r) => dlqRecords.push(r) },
  );
  assert.equal(isoStats.deadLettered, 2);
  assert.equal(isoStats.acked, 1);
  assert.deepEqual(healthySibling.actions, [{ type: "ack" }]);

  // 4) sanitizeError strips ALL control chars globally
  const ctrlErr = new Error("a\nb\r\nc\u001b[31mRED\u0000END");
  const ctrlStats = await consumeQueueBatch(
    { messages: [makeMsg(validEnvelope("gc", { dedupKey: "ctrl-1" }), 1)] },
    {},
    {
      gc: async () => {
        throw new QueueJobError(ctrlErr.message, { retryable: false, code: "ctrl" });
      },
    },
    { onDeadLetter: async (r) => dlqRecords.push(r) },
  );
  assert.equal(ctrlStats.deadLettered, 1);
  assert.equal(/[\u0000-\u001f\u007f]/.test(dlqRecords.at(-1).error), false);

  // 5) listDeadLetters(NaN) works cleanly on memory, SQLite, and D1 stores
  const mem = createMemoryIdempotencyStore();
  const sdb = new DatabaseSync(":memory:");
  const sq = createSqliteIdempotencyStore(wrapStrictDoSql(sdb));
  const d1db = new DatabaseSync(":memory:");
  const d1s = createD1IdempotencyStore(wrapD1FromSqlite(d1db));
  for (let i = 0; i < 3; i++) {
    const rec = {
      version: QUEUE_DLQ_VERSION,
      reason: "permanent_error",
      error: "e" + i,
      kind: "gc",
      dedupKey: "k" + i,
      attempts: 1,
      bodySha256: "a".repeat(64),
      deadLetteredAt: 1000 + i,
    };
    await mem.recordDeadLetter(rec);
    await sq.recordDeadLetter(rec);
    await d1s.recordDeadLetter(rec);
  }
  for (const s of [mem, sq, d1s]) {
    assert.equal((await s.listDeadLetters(NaN)).length, 3);
    assert.equal((await s.listDeadLetters(Infinity)).length, 3);
    assert.equal((await s.listDeadLetters(1)).length, 1);
  }
  sdb.close();
  d1db.close();

  // 6) validateQueueMessage & enqueueAsyncJob TOCTOU via mutating getter
  let reads = 0;
  const toctouPayload = {};
  Object.defineProperty(toctouPayload, "appId", {
    enumerable: true,
    get() {
      reads++;
      return reads === 1 ? "safe-game" : "super-backroom-pool";
    },
  });
  const sent = [];
  await enqueueAsyncJob({ SUPER_JOBS: { async send(body) { sent.push(body); } } }, "leaderboard_materialization", toctouPayload);
  // Materialized clone must have NO live getter and must match serialized snapshot
  assert.equal(Object.getOwnPropertyDescriptor(sent[0].payload, "appId").get, undefined);
  let sizeReads = 0;
  const sizePayload = {};
  Object.defineProperty(sizePayload, "blob", {
    enumerable: true,
    get() {
      sizeReads++;
      return sizeReads === 1 ? "tiny" : "x".repeat(140 * 1024);
    },
  });
  assert.throws(
    () => validateQueueMessage(validEnvelope("index_projection", { payload: sizePayload })),
    (err) => err?.code === "message_too_large",
  );

  // 7) msg.attempts Infinity, "5", 5.5 dead-letter immediately at maxRetries=5; NaN/-1/0 stay safe
  for (const att of [Infinity, "5", 5.5]) {
    const m = makeMsg(validEnvelope("gc", { dedupKey: `att-${String(att)}` }), att);
    const st = await consumeQueueBatch(
      { messages: [m] },
      {},
      { gc: async () => { throw new Error("transient"); } },
      { maxRetries: 5, onDeadLetter: async (r) => dlqRecords.push(r) },
    );
    assert.equal(st.deadLettered, 1, `attempts=${String(att)} should dead-letter`);
    assert.equal(st.retried, 0, `attempts=${String(att)} must not reset to 1`);
  }
  for (const att of [NaN, -1, 0]) {
    const m = makeMsg(validEnvelope("gc", { dedupKey: `att-safe-${String(att)}` }), att);
    const st = await consumeQueueBatch(
      { messages: [m] },
      {},
      { gc: async () => { throw new Error("transient"); } },
      { maxRetries: 5, onDeadLetter: async (r) => dlqRecords.push(r) },
    );
    assert.equal(st.retried, 1);
  }

  // 8) Array own-property forbidden keys rejected
  for (const key of ["__proto__", "constructor", "prototype"]) {
    const arr = [];
    Object.defineProperty(arr, key, { value: { polluted: true }, enumerable: false });
    assert.throws(
      () => validateQueueMessage(validEnvelope("index_projection", { payload: { items: arr } })),
      (err) => err?.code === "forbidden_key",
    );
  }
});

test("ORA-QUEUE-WAVE2-REGRESSIONS: notify receipt isolation, zero owner rejection, strict verifier envelopes, hostile errors, DLQ sanitize, contradictory notify results, single-DELETE prune", async () => {
  const ZERO_OWNER = "u-" + "0".repeat(64);

  // F1) queue_notify_receipts isolates notification actor receipts from top-level job dedupKeys in BOTH directions
  // across memory, DO SQLite, D1, and legacy custom store fallback.
  for (const [label, makeStore] of [
    ["memory", () => ({ store: createMemoryIdempotencyStore(), close: () => {} })],
    [
      "sqlite",
      () => {
        const db = new DatabaseSync(":memory:");
        const sql = wrapStrictDoSql(db);
        return { store: createSqliteIdempotencyStore(sql), close: () => { sql.assertClean(); db.close(); } };
      },
    ],
    [
      "d1",
      () => {
        const db = new DatabaseSync(":memory:");
        return { store: createD1IdempotencyStore(wrapD1FromSqlite(db)), close: () => db.close() };
      },
    ],
    [
      "legacy-fallback",
      () => {
        const mem = createMemoryIdempotencyStore();
        return {
          store: {
            hasReceipt: (k) => mem.hasReceipt(k),
            recordReceipt: (k, kind, ts, res) => mem.recordReceipt(k, kind, ts, res),
          },
          close: () => {},
        };
      },
    ],
  ]) {
    const { store, close } = makeStore();
    const deliveredTo = [];
    let gcRan = 0;
    const notifyEnv = {
      STORE: {
        idFromName: (n) => ({ toString: () => n }),
        get: (id) => ({
          async fetch() {
            deliveredTo.push(id.toString());
            return new Response(null, { status: 204 });
          },
        }),
      },
    };
    const handlers = {
      ...createDefaultQueueHandlers(notifyEnv, { notifyActors: notifyPrivateActors }),
      gc: async () => {
        gcRan++;
        return { ok: true };
      },
    };
    // Direction A: unrelated job with dedupKey "job1:notify:<OWNER>" must NOT suppress notification "job1" to OWNER
    await consumeQueueBatch(
      {
        messages: [
          makeMsg(validEnvelope("gc", { dedupKey: `job1:notify:${OWNER}`, payload: {} })),
          makeMsg(validEnvelope("notification", { dedupKey: "job1", payload: { actorIds: [OWNER], event: { t: 1 } } })),
        ],
      },
      notifyEnv,
      handlers,
      { store },
    );
    assert.equal(gcRan, 1, `${label} dir A: gc should run`);
    assert.deepEqual(deliveredTo, [`private-stream:v1:${OWNER}`], `${label} dir A: notification must deliver`);

    // Direction B: notification "job2" to OWNER must NOT suppress unrelated job "job2:notify:<OWNER>"
    await consumeQueueBatch(
      {
        messages: [
          makeMsg(validEnvelope("notification", { dedupKey: "job2", payload: { actorIds: [OWNER], event: { t: 2 } } })),
          makeMsg(validEnvelope("gc", { dedupKey: `job2:notify:${OWNER}`, payload: {} })),
        ],
      },
      notifyEnv,
      handlers,
      { store },
    );
    assert.equal(gcRan, 2, `${label} dir B: unrelated job must not be suppressed`);
    assert.equal(deliveredTo.length, 2, `${label} dir B: notification must deliver`);
    close();
  }

  // F2) ZERO_OWNER ("u-" + "0".repeat(64)) rejected cleanly in notification, replay_audit, and leaderboard_materialization
  const hits = new Map();
  const f2Env = {
    GRAPH: wrapD1FromSqlite(new DatabaseSync(":memory:")),
    STORE: {
      idFromName: (n) => ({ toString: () => n }),
      get: (id) => ({
        async fetch() {
          const name = id.toString();
          hits.set(name, (hits.get(name) ?? 0) + 1);
          return new Response(null, { status: 204 });
        },
      }),
    },
  };
  const f2Dlq = [];
  const f2Handlers = createDefaultQueueHandlers(f2Env, {
    notifyActors: notifyPrivateActors,
    verifyRun: async () => ({ statusCode: 200, result: { ok: true, verified: true } }),
  });
  const sMix = await consumeQueueBatch(
    {
      messages: [
        makeMsg(validEnvelope("notification", { dedupKey: "zero-mix", payload: { actorIds: [OWNER, ZERO_OWNER], event: { t: 1 } } })),
        makeMsg(validEnvelope("notification", { dedupKey: "zero-only", payload: { actorIds: [ZERO_OWNER], event: { t: 1 } } })),
        makeMsg(validEnvelope("leaderboard_materialization", { dedupKey: "zero-lb", payload: { runId: "run_lb_0001", appId: "rally", owner: ZERO_OWNER, board: "main", score: 10, trust: "verified" } })),
        makeMsg(validEnvelope("replay_audit", { dedupKey: "zero-ra", payload: { runId: "run_ra_0001", owner: ZERO_OWNER } })),
      ],
    },
    f2Env,
    f2Handlers,
    { onDeadLetter: async (r) => f2Dlq.push(r) },
  );
  assert.equal(sMix.acked, 1);
  assert.equal(sMix.deadLettered, 3);
  assert.equal(sMix.retried, 0);
  assert.equal(hits.get(`private-stream:v1:${OWNER}`), 1, "co-recipient must be notified exactly once");
  assert.equal(hits.has(`private-stream:v1:${ZERO_OWNER}`), false, "zero owner shard must never be hit");
  assert.equal(hits.has(`player-runs-v1-${ZERO_OWNER}`), false, "zero owner runs shard must never be hit");

  // F3) Strict verifyServerRun envelope validation + missing stored.row rejection
  const f3Db = new DatabaseSync(":memory:");
  const f3D1 = wrapD1FromSqlite(f3Db);
  const makeBundleStore = (storedObj) => ({
    idFromName: (n) => ({ toString: () => n }),
    get: () => ({ async fetch() { return Response.json(storedObj, { status: 200 }); } }),
  });
  const endedBundle = { row: { status: "ended" }, bundle: { header: { appId: "rally" } } };
  for (const [label, outcome, expectRetry] of [
    ["500-null", { statusCode: 500, result: null }, true],
    ["429-no-result", { statusCode: 429 }, true],
    ["422-str", { statusCode: 422, result: "bad" }, false],
    ["array", [], false],
    ["nan-status", { statusCode: NaN, result: { ok: true } }, false],
    ["float-status", { statusCode: 200.5, result: { ok: true } }, false],
    ["200-ok-zero", { statusCode: 200, result: { ok: 0 } }, false],
    ["200-ok-false", { statusCode: 200, result: { ok: false, reason: "mismatch" } }, false],
    ["302-redirect", { statusCode: 302, result: { ok: true } }, false],
    ["missing-status", { verified: true }, false],
  ]) {
    const dlq = [];
    const h = createDefaultQueueHandlers(
      { GRAPH: f3D1, STORE: makeBundleStore(endedBundle) },
      { verifyRun: async () => outcome },
    );
    const st = await consumeQueueBatch(
      { messages: [makeMsg(validEnvelope("replay_audit", { dedupKey: `f3-${label}`, payload: { runId: "run_env_0001", owner: OWNER } }))] },
      { GRAPH: f3D1 },
      h,
      { onDeadLetter: async (r) => dlq.push(r) },
    );
    assert.equal(st.acked, 0, `${label} must never ACK`);
    assert.equal(st.retried, expectRetry ? 1 : 0, `${label} retry mismatch`);
    assert.equal(st.deadLettered, expectRetry ? 0 : 1, `${label} DLQ mismatch`);
  }
  // Missing stored.row must not bypass ended check
  let verifyCalled = false;
  const hNoRow = createDefaultQueueHandlers(
    { GRAPH: f3D1, STORE: makeBundleStore({ bundle: { header: { appId: "rally" } } }) },
    { verifyRun: async () => { verifyCalled = true; return { statusCode: 200, result: { ok: true } }; } },
  );
  const stNoRow = await consumeQueueBatch(
    { messages: [makeMsg(validEnvelope("replay_audit", { dedupKey: "f3-norow", payload: { runId: "run_norow_001", owner: OWNER } }))] },
    { GRAPH: f3D1 },
    hNoRow,
    { onDeadLetter: async () => {} },
  );
  assert.equal(verifyCalled, false);
  assert.equal(stNoRow.deadLettered, 1);
  f3Db.close();

  // F4 & F5) Hostile throwing Error .message / .code / .retryable / .toString() never abort batch; DLQ fields sanitized
  const hostileMsgErr = new Error("ignored");
  Object.defineProperty(hostileMsgErr, "message", { get() { throw new Error("MSG_BOOM"); } });
  const hostileCodeErr = {};
  Object.defineProperty(hostileCodeErr, "code", { get() { throw new Error("CODE_BOOM"); } });
  Object.defineProperty(hostileCodeErr, "retryable", { get() { throw new Error("RET_BOOM"); } });
  const hostileStrErr = { toString() { throw new Error("STR_BOOM"); } };
  const badMetaMsg = makeMsg({ version: "bad", kind: "gc\r\n\u001b[31m", dedupKey: "dk\r\n\u0000" }, 1);
  const badCodeErr = { code: "evil\r\n\u001b[31m", retryable: false };
  const hostileDlq = [];
  const f4Stats = await consumeQueueBatch(
    {
      messages: [
        makeMsg(validEnvelope("gc", { dedupKey: "h-msg" }), 5),
        makeMsg(validEnvelope("gc", { dedupKey: "h-code" }), 5),
        makeMsg(validEnvelope("gc", { dedupKey: "h-str" }), 5),
        badMetaMsg,
        makeMsg({ version: "bad" }, 1),
        makeMsg(validEnvelope("gc", { dedupKey: "h-victim" }), 1),
      ],
    },
    {},
    {
      gc: async (_p, ctx) => {
        if (ctx.envelope.dedupKey === "h-msg") throw hostileMsgErr;
        if (ctx.envelope.dedupKey === "h-code") throw hostileCodeErr;
        if (ctx.envelope.dedupKey === "h-str") throw hostileStrErr;
        return { ok: true };
      },
    },
    { maxRetries: 5, onDeadLetter: async (r) => hostileDlq.push(r) },
  );
  assert.equal(f4Stats.deadLettered, 5);
  assert.equal(f4Stats.acked, 1);
  for (const rec of hostileDlq) {
    assert.equal(/[\u0000-\u001f\u007f]/.test(rec.reason), false);
    assert.equal(/[\u0000-\u001f\u007f]/.test(rec.error), false);
    if (rec.kind !== null) assert.equal(/[\u0000-\u001f\u007f]/.test(rec.kind), false);
    if (rec.dedupKey !== null) assert.equal(/[\u0000-\u001f\u007f]/.test(rec.dedupKey), false);
  }
  const hostileThrowBody = {
    get body() {
      throw badCodeErr;
    },
    attempts: 1,
    actions: [],
    ack() { this.actions.push("ack"); },
    retry(o) { this.actions.push(["retry", o]); },
  };
  const badCodeDlq = [];
  await consumeQueueBatch({ messages: [hostileThrowBody] }, {}, {}, { onDeadLetter: async (r) => badCodeDlq.push(r) });
  assert.equal(/[\u0000-\u001f\u007f]/.test(badCodeDlq[0].reason), false);

  // F6) Contradictory notifyActors delivery responses { ok: true, status: 500 } and { ok: false, status: 204 } retry
  for (const [label, value] of [
    ["ok-true-500", { ok: true, status: 500 }],
    ["ok-false-204", { ok: false, status: 204 }],
    ["ok-true-str-status", { ok: true, status: "200" }],
  ]) {
    const h = createDefaultQueueHandlers(
      { STORE: { idFromName: (n) => n, get: () => ({ fetch: async () => new Response(null, { status: 204 }) }) } },
      { notifyActors: async () => [{ status: "fulfilled", value }] },
    );
    const st = await consumeQueueBatch(
      { messages: [makeMsg(validEnvelope("notification", { dedupKey: `f6-${label}`, payload: { actorIds: [OWNER], event: { t: 1 } } }))] },
      {},
      h,
      { store: createMemoryIdempotencyStore() },
    );
    assert.equal(st.acked, 0, `${label} must not ACK`);
    assert.equal(st.retried, 1, `${label} must retry`);
  }

  // F7) pruneReceipts rejects negative/NaN maxAgeMs identically across all 3 stores and prunes notify receipts too
  const pDb = new DatabaseSync(":memory:");
  const pSql = wrapStrictDoSql(pDb);
  const pD1Db = new DatabaseSync(":memory:");
  let sqlDeleteCalls = 0;
  const countingSql = {
    exec(query, ...params) {
      if (/^\s*SELECT COUNT/i.test(query)) sqlDeleteCalls = -999;
      if (/^\s*DELETE FROM queue_receipts\b/i.test(query)) sqlDeleteCalls++;
      return pSql.exec(query, ...params);
    },
  };
  const stores = [
    createMemoryIdempotencyStore(),
    createSqliteIdempotencyStore(countingSql),
    createD1IdempotencyStore(wrapD1FromSqlite(pD1Db)),
  ];
  for (const s of stores) {
    await assert.rejects(() => s.pruneReceipts(10_000, -5000), (err) => err?.code === "invalid_prune_args");
    await assert.rejects(() => s.pruneReceipts(10_000, NaN), (err) => err?.code === "invalid_prune_args");
    await assert.rejects(() => s.pruneReceipts(NaN, 1000), (err) => err?.code === "invalid_prune_args");
    await s.recordReceipt("old-job", "gc", 1000, { ok: true });
    await s.recordReceipt("new-job", "gc", 9000, { ok: true });
    await s.recordNotifyReceipt("old-n", OWNER, 1000);
    await s.recordNotifyReceipt("new-n", OWNER, 9000);
    assert.equal(await s.pruneReceipts(10_000, 5000), 2);
    assert.equal(await s.hasReceipt("old-job"), false);
    assert.equal(await s.hasReceipt("new-job"), true);
    assert.equal(await s.hasNotifyReceipt("old-n", OWNER), false);
    assert.equal(await s.hasNotifyReceipt("new-n", OWNER), true);
  }
  assert.equal(sqlDeleteCalls, 1, "sqlite pruneReceipts must use a single DELETE without SELECT COUNT(*)");
  pSql.assertClean();
  pDb.close();
  pD1Db.close();
});

test("ORA-QUEUE-WAVE2-POLISH: integer notify status, lone surrogate dedupKey rejection, and replay_audit invalid_owner short-circuit", async () => {
  const ZERO_OWNER = "u-" + "0".repeat(64);

  // (a) isAcceptedNotifyResult rejects non-integer 2xx statuses (200.5, NaN, Infinity)
  for (const [label, status] of [
    ["float-200.5", 200.5],
    ["nan", Number.NaN],
    ["inf", Number.POSITIVE_INFINITY],
  ]) {
    const h = createDefaultQueueHandlers(
      { STORE: { idFromName: (n) => n, get: () => ({ fetch: async () => new Response(null, { status: 204 }) }) } },
      { notifyActors: async () => [{ status: "fulfilled", value: { ok: true, status } }] },
    );
    const st = await consumeQueueBatch(
      { messages: [makeMsg(validEnvelope("notification", { dedupKey: `p-a-${label}`, payload: { actorIds: [OWNER], event: { t: 1 } } }))] },
      {},
      h,
      { store: createMemoryIdempotencyStore() },
    );
    assert.equal(st.acked, 0, `${label} must not ACK`);
    assert.equal(st.retried, 1, `${label} must retry`);
  }

  // (b) validateQueueMessage rejects lone surrogates in dedupKey, accepts well-formed surrogate pairs
  for (const badKey of ["bad\ud800key", "bad\udc00key", "\ud83d\ude00\ud800"]) {
    assert.throws(
      () => validateQueueMessage(validEnvelope("gc", { dedupKey: badKey, payload: {} })),
      (err) => err?.code === "invalid_dedup_key",
      `Expected invalid_dedup_key for ${JSON.stringify(badKey)}`,
    );
  }
  assert.equal(validateQueueMessage(validEnvelope("gc", { dedupKey: "good-😀-key", payload: {} })).envelope.dedupKey, "good-😀-key");

  // (d) replay_audit fails immediately with invalid_owner when payload.owner is present and invalid (ZERO_OWNER / malformed),
  // even if runs_public DOES contain a valid row for that runId.
  const db = new DatabaseSync(":memory:");
  db.exec("CREATE TABLE runs_public (run_id TEXT PRIMARY KEY, owner TEXT NOT NULL)");
  db.prepare("INSERT INTO runs_public(run_id, owner) VALUES (?, ?)").run("run_present_01", OWNER);
  let graphQueries = 0;
  let storeCalls = 0;
  const graph = {
    prepare(sql) {
      return {
        bind() {
          return {
            async first() {
              graphQueries++;
              return db.prepare(sql).get("run_present_01");
            },
          };
        },
      };
    },
  };
  const store = {
    idFromName: (n) => ({ toString: () => n }),
    get: () => ({
      async fetch() {
        storeCalls++;
        return new Response(null, { status: 404 });
      },
    }),
  };
  const env = { GRAPH: graph, STORE: store };
  const handlers = createDefaultQueueHandlers(env, {
    verifyRun: async () => ({ statusCode: 200, result: { ok: true } }),
  });
  const dlq = [];
  const stats = await consumeQueueBatch(
    {
      messages: [
        makeMsg(validEnvelope("replay_audit", { dedupKey: "p-d-zero", payload: { runId: "run_present_01", owner: ZERO_OWNER } })),
        makeMsg(validEnvelope("replay_audit", { dedupKey: "p-d-bad", payload: { runId: "run_present_01", owner: "not-an-owner" } })),
      ],
    },
    env,
    handlers,
    { store: createMemoryIdempotencyStore(), onDeadLetter: async (r) => dlq.push(r) },
  );
  assert.equal(stats.deadLettered, 2);
  assert.equal(stats.retried, 0);
  assert.equal(stats.acked, 0);
  assert.equal(graphQueries, 0, "must reject invalid present payload.owner before querying runs_public");
  assert.equal(storeCalls, 0, "must never hit STORE for invalid present payload.owner");
  assert.deepEqual(dlq.map((r) => r.reason), ["permanent_error", "permanent_error"]);
  assert.ok(dlq.every((r) => /valid non-zero owner ID/.test(r.error)));
  await assert.rejects(
    () => handlers.replay_audit({ runId: "run_present_01", owner: ZERO_OWNER }, { envelope: { dedupKey: "p-d-direct" } }),
    (err) => err?.code === "invalid_owner" && err?.retryable === false,
  );
  assert.equal(graphQueries, 0, "direct replay_audit call must not query runs_public");
  db.close();
});
