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
  assert.match(publicTs, /leagueResponse\([\s\S]*this\.env,?\s*\)/);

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
