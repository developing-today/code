// Idempotent Cloudflare Queues producer/consumer pipeline (S4.13).
// Zero external dependencies (pure ESM + Web Crypto) so it runs identically
// in Cloudflare Workers, Miniflare (workerd), and plain Node 22+.
//
// Supported async job kinds:
//   - index_projection
//   - leaderboard_materialization (hard pool exclusion + trust === "verified")
//   - replay_audit
//   - notification
//   - gc
//
// Envelope schema: id.queue/v1
// Cloudflare Queues limits (research-workers-paid.md):
//   - max message size: 128 KiB (131,072 bytes)
//   - max sendBatch: 100 messages AND 256 KiB (262,144 bytes)
//   - max retry delay: 43,200 s (12 hours)

export const QUEUE_ENVELOPE_VERSION = "id.queue/v1";
export const QUEUE_DLQ_VERSION = "id.queue-dlq/v1";

export const QUEUE_LIMITS = Object.freeze({
  maxMessageBytes: 128 * 1024,
  maxBatchMessages: 100,
  maxBatchBytes: 256 * 1024,
  defaultMaxRetries: 5,
  baseBackoffSeconds: 5,
  maxBackoffSeconds: 43200,
  maxDedupKeyLength: 256,
  maxPayloadDepth: 16,
  maxErrorLength: 512,
  maxNotifyRecipients: 100,
  maxNotifyBytes: 4096,
  defaultReceiptMaxAgeMs: 14 * 24 * 60 * 60 * 1000,
});

export const QUEUE_KINDS = Object.freeze([
  "index_projection",
  "leaderboard_materialization",
  "replay_audit",
  "notification",
  "gc",
]);

const KIND_SET = new Set(QUEUE_KINDS);
const ALLOWED_ENVELOPE_KEYS = new Set(["version", "kind", "dedupKey", "payload", "enqueuedAt", "traceId"]);
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const POOL_APP_IDS = new Set([
  "pool",
  "super-backroom-pool",
  "backroom-pool",
  "super-pool",
  "pool-table",
  "backroom-pool-table",
  "super-pool-table",
  "super-backroom-pool-table",
]);
const POOL_APP_IDS_FLAT = new Set([...POOL_APP_IDS].map((id) => id.replace(/-/g, "")));
const VALID_RUN_ID = /^[a-zA-Z0-9_-]{8,128}$/;
const VALID_APP_ID = /^[a-z0-9][a-z0-9_-]{0,79}$/;
const VALID_OWNER_ID = /^u-[a-f0-9]{64}$/;
const ZERO_OWNER_ID = "u-" + "0".repeat(64);
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/;
const LONE_SURROGATE_RE = /(?:[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff])/;
const isWellFormedString = (value) =>
  typeof value.isWellFormed === "function" ? value.isWellFormed() : !LONE_SURROGATE_RE.test(value);
const CONTROL_CHAR_GLOBAL_RE = /[\u0000-\u001f\u007f]/g;
const utf8 = new TextEncoder();

function isValidOwnerId(id) {
  return typeof id === "string" && VALID_OWNER_ID.test(id) && id !== ZERO_OWNER_ID;
}

export class QueueJobError extends Error {
  constructor(message, { retryable = true, code = "queue_job_error" } = {}) {
    super(message);
    this.name = "QueueJobError";
    this.retryable = retryable !== false;
    this.code = code;
  }
}

export function isPoolAppId(appId) {
  if (typeof appId !== "string") return false;
  const norm = appId.trim().toLowerCase().replace(/[\s_]+/g, "-");
  return POOL_APP_IDS.has(norm) || POOL_APP_IDS_FLAT.has(norm.replace(/-/g, ""));
}

function isPlainObject(value) {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return false;
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

function validateJsonValue(value, path, depth, seen) {
  if (depth > QUEUE_LIMITS.maxPayloadDepth) {
    throw new QueueJobError(`Payload exceeds max depth (${QUEUE_LIMITS.maxPayloadDepth}) at ${path}.`, {
      retryable: false,
      code: "payload_too_deep",
    });
  }
  if (value === null || typeof value === "string" || typeof value === "boolean") return;
  if (typeof value === "number") {
    if (!Number.isFinite(value)) {
      throw new QueueJobError(`Non-finite number at ${path}.`, {
        retryable: false,
        code: "invalid_number",
      });
    }
    return;
  }
  if (typeof value !== "object") {
    throw new QueueJobError(`Unsupported value type "${typeof value}" at ${path}.`, {
      retryable: false,
      code: "invalid_type",
    });
  }
  if (seen.has(value)) {
    throw new QueueJobError(`Circular reference at ${path}.`, {
      retryable: false,
      code: "circular_payload",
    });
  }
  seen.add(value);
  try {
    if (Array.isArray(value)) {
      for (const key of Object.getOwnPropertyNames(value)) {
        if (FORBIDDEN_KEYS.has(key)) {
          throw new QueueJobError(`Forbidden key "${key}" at ${path}.`, {
            retryable: false,
            code: "forbidden_key",
          });
        }
      }
      for (let i = 0; i < value.length; i++) {
        validateJsonValue(value[i], `${path}[${i}]`, depth + 1, seen);
      }
      return;
    }
    if (!isPlainObject(value)) {
      throw new QueueJobError(`Non-plain object at ${path}.`, {
        retryable: false,
        code: "invalid_object",
      });
    }
    for (const key of Object.getOwnPropertyNames(value)) {
      if (FORBIDDEN_KEYS.has(key)) {
        throw new QueueJobError(`Forbidden key "${key}" at ${path}.`, {
          retryable: false,
          code: "forbidden_key",
        });
      }
      validateJsonValue(value[key], `${path}.${key}`, depth + 1, seen);
    }
  } finally {
    seen.delete(value);
  }
}

export function utf8ByteLength(str) {
  return utf8.encode(str).byteLength;
}

function validateEnvelopeFields(envelope) {
  if (!isPlainObject(envelope)) {
    throw new QueueJobError("Queue message envelope must be a plain object.", {
      retryable: false,
      code: "invalid_envelope",
    });
  }
  for (const key of Object.getOwnPropertyNames(envelope)) {
    if (FORBIDDEN_KEYS.has(key)) {
      throw new QueueJobError(`Forbidden envelope key "${key}".`, {
        retryable: false,
        code: "forbidden_key",
      });
    }
    if (!ALLOWED_ENVELOPE_KEYS.has(key)) {
      throw new QueueJobError(`Unexpected envelope key "${key}".`, {
        retryable: false,
        code: "unexpected_envelope_key",
      });
    }
  }
  if (envelope.version !== QUEUE_ENVELOPE_VERSION) {
    throw new QueueJobError(`Unsupported queue envelope version: ${String(envelope.version)}.`, {
      retryable: false,
      code: "invalid_version",
    });
  }
  if (typeof envelope.kind !== "string" || !KIND_SET.has(envelope.kind)) {
    throw new QueueJobError(`Unknown queue job kind: ${String(envelope.kind)}.`, {
      retryable: false,
      code: "unknown_kind",
    });
  }
  if (
    typeof envelope.dedupKey !== "string" ||
    envelope.dedupKey.length === 0 ||
    envelope.dedupKey.trim() !== envelope.dedupKey ||
    envelope.dedupKey.length > QUEUE_LIMITS.maxDedupKeyLength ||
    CONTROL_CHAR_RE.test(envelope.dedupKey) ||
    !isWellFormedString(envelope.dedupKey)
  ) {
    throw new QueueJobError("dedupKey must be a non-empty bounded well-formed string without control characters or edge whitespace.", {
      retryable: false,
      code: "invalid_dedup_key",
    });
  }
  if (typeof envelope.enqueuedAt !== "number" || !Number.isFinite(envelope.enqueuedAt) || envelope.enqueuedAt <= 0) {
    throw new QueueJobError("enqueuedAt must be a positive finite epoch millisecond timestamp.", {
      retryable: false,
      code: "invalid_timestamp",
    });
  }
  if (envelope.traceId !== undefined) {
    if (
      typeof envelope.traceId !== "string" ||
      envelope.traceId.length === 0 ||
      envelope.traceId.length > 128 ||
      CONTROL_CHAR_RE.test(envelope.traceId)
    ) {
      throw new QueueJobError("traceId must be a non-empty string up to 128 characters.", {
        retryable: false,
        code: "invalid_trace_id",
      });
    }
  }
  if (!isPlainObject(envelope.payload)) {
    throw new QueueJobError("payload must be a plain object.", {
      retryable: false,
      code: "invalid_payload",
    });
  }
  validateJsonValue(envelope.payload, "payload", 0, new Set());
}

export function validateQueueMessage(envelope) {
  validateEnvelopeFields(envelope);
  const serialized = JSON.stringify(envelope);
  if (typeof serialized !== "string") {
    throw new QueueJobError("Queue message envelope is not JSON-serializable.", {
      retryable: false,
      code: "invalid_envelope",
    });
  }
  const bytes = utf8ByteLength(serialized);
  if (bytes > QUEUE_LIMITS.maxMessageBytes) {
    throw new QueueJobError(`Queue message exceeds 128 KiB limit (${bytes} bytes).`, {
      retryable: false,
      code: "message_too_large",
    });
  }
  // Re-parse and re-validate the materialized JSON snapshot so mutating getters
  // or toJSON() hooks cannot cause TOCTOU divergence after validation.
  const materialized = JSON.parse(serialized);
  validateEnvelopeFields(materialized);
  return { envelope: materialized, serialized, bytes };
}

function buildEnvelope(kind, payload, opts = {}) {
  const enqueuedAt = opts.enqueuedAt ?? Date.now();
  const dedupKey = opts.dedupKey ?? defaultDedupKey(kind, payload, enqueuedAt);
  const envelope = {
    version: QUEUE_ENVELOPE_VERSION,
    kind,
    dedupKey,
    payload,
    enqueuedAt,
    ...(opts.traceId !== undefined ? { traceId: opts.traceId } : {}),
  };
  return validateQueueMessage(envelope);
}

function defaultDedupKey(kind, payload, enqueuedAt) {
  if (isPlainObject(payload)) {
    const explicitKey = payload.dedupKey;
    if (typeof explicitKey === "string") {
      const trimmed = explicitKey.trim();
      if (trimmed) return trimmed;
    }
    const runId = payload.runId;
    if (typeof runId === "string") {
      const trimmed = runId.trim();
      if (trimmed) return `${kind}:run:${trimmed}`;
    }
    const entityId = payload.entityId;
    if (typeof entityId === "string") {
      const trimmed = entityId.trim();
      if (trimmed) return `${kind}:entity:${trimmed}`;
    }
  }
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return `${kind}:${enqueuedAt}:${crypto.randomUUID()}`;
  }
  return `${kind}:${enqueuedAt}:${Math.random().toString(36).slice(2, 12)}`;
}

export async function sha256Hex(text) {
  const bytes = typeof text === "string" ? utf8.encode(text) : text;
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

function safeSerializeBody(msg) {
  try {
    const body = msg?.body;
    if (typeof body === "string") return body;
    return JSON.stringify(body) ?? "undefined";
  } catch {
    return "[unserializable]";
  }
}

function normalizeDeadLetterLimit(limit) {
  if (typeof limit !== "number" || !Number.isFinite(limit)) return 50;
  return Math.max(1, Math.min(200, Math.floor(limit)));
}

function sanitizeText(value, fallback = "", maxLen = QUEUE_LIMITS.maxErrorLength) {
  let raw;
  try {
    if (value === null || value === undefined) return fallback;
    raw = typeof value === "string" ? value : String(value);
  } catch {
    return fallback;
  }
  const clean = raw.replace(CONTROL_CHAR_GLOBAL_RE, " ").trim();
  if (!clean) return fallback;
  return clean.length > maxLen ? clean.slice(0, maxLen) : clean;
}

function readSafeErrorText(err) {
  try {
    if (err instanceof Error) {
      const msg = err.message;
      return typeof msg === "string" ? msg : String(msg ?? "unknown error");
    }
    return String(err ?? "unknown error");
  } catch {
    return "unknown error";
  }
}

function readSafeErrorCode(err, fallback = "invalid_envelope") {
  try {
    const code = err?.code;
    return typeof code === "string" && code.length > 0 ? sanitizeText(code, fallback, 128) : fallback;
  } catch {
    return fallback;
  }
}

function readSafeErrorRetryable(err) {
  try {
    return err?.retryable !== false;
  } catch {
    return true;
  }
}

function sanitizeError(err) {
  return sanitizeText(readSafeErrorText(err), "unknown error", QUEUE_LIMITS.maxErrorLength);
}

function isAcceptedNotifyResult(value) {
  if (!value || typeof value !== "object") return false;
  if (value.ok === true) {
    return (
      value.status === undefined ||
      (typeof value.status === "number" && Number.isInteger(value.status) && value.status >= 200 && value.status < 300)
    );
  }
  return value.ok === undefined && value.status === 204;
}

function resolvePruneCutoff(nowMs, maxAgeMs) {
  if (typeof nowMs !== "number" || !Number.isFinite(nowMs)) {
    throw new QueueJobError("pruneReceipts requires a finite numeric nowMs.", {
      retryable: false,
      code: "invalid_prune_args",
    });
  }
  if (typeof maxAgeMs !== "number" || !Number.isFinite(maxAgeMs) || maxAgeMs < 0) {
    throw new QueueJobError("pruneReceipts requires a finite non-negative maxAgeMs.", {
      retryable: false,
      code: "invalid_prune_args",
    });
  }
  return nowMs - maxAgeMs;
}

export function computeBackoffSeconds(attempts, opts = {}) {
  const base =
    typeof opts.baseBackoffSeconds === "number" && Number.isFinite(opts.baseBackoffSeconds) && opts.baseBackoffSeconds > 0
      ? opts.baseBackoffSeconds
      : QUEUE_LIMITS.baseBackoffSeconds;
  const capRaw =
    typeof opts.maxBackoffSeconds === "number" && Number.isFinite(opts.maxBackoffSeconds) && opts.maxBackoffSeconds > 0
      ? opts.maxBackoffSeconds
      : QUEUE_LIMITS.maxBackoffSeconds;
  const cap = Math.min(capRaw, QUEUE_LIMITS.maxBackoffSeconds);
  const attempt = typeof attempts === "number" && Number.isFinite(attempts) && attempts > 0 ? Math.floor(attempts) : 1;
  const exponent = Math.min(attempt - 1, 30);
  const delay = Math.round(base * 2 ** exponent);
  if (!Number.isFinite(delay) || delay > cap) return Math.max(1, Math.floor(cap));
  return Math.max(1, delay);
}

export async function enqueueAsyncJob(env, kind, payload, opts = {}) {
  if (!env?.SUPER_JOBS || typeof env.SUPER_JOBS.send !== "function") {
    return { queued: false, reason: "queue_binding_absent" };
  }
  const { envelope, bytes } = buildEnvelope(kind, payload, opts);
  const sendOpts = { contentType: "json" };
  if (typeof opts.delaySeconds === "number" && Number.isFinite(opts.delaySeconds) && opts.delaySeconds > 0) {
    sendOpts.delaySeconds = Math.min(QUEUE_LIMITS.maxBackoffSeconds, Math.floor(opts.delaySeconds));
  }
  await env.SUPER_JOBS.send(envelope, sendOpts);
  return { queued: true, dedupKey: envelope.dedupKey, kind: envelope.kind, bytes };
}

export function chunkQueueMessages(items, opts = {}) {
  const maxMessages = Math.min(
    QUEUE_LIMITS.maxBatchMessages,
    Number.isInteger(opts.maxBatchMessages) && opts.maxBatchMessages > 0 ? opts.maxBatchMessages : QUEUE_LIMITS.maxBatchMessages,
  );
  const maxBytes = Math.min(
    QUEUE_LIMITS.maxBatchBytes,
    Number.isInteger(opts.maxBatchBytes) && opts.maxBatchBytes > 0 ? opts.maxBatchBytes : QUEUE_LIMITS.maxBatchBytes,
  );
  const chunks = [];
  let current = [];
  let currentBytes = 0;
  for (const item of items) {
    if (current.length > 0 && (current.length >= maxMessages || currentBytes + item.bytes > maxBytes)) {
      chunks.push(current);
      current = [];
      currentBytes = 0;
    }
    current.push(item);
    currentBytes += item.bytes;
  }
  if (current.length > 0) chunks.push(current);
  return chunks;
}

export async function enqueueAsyncBatch(env, jobs, opts = {}) {
  if (!Array.isArray(jobs)) {
    throw new QueueJobError("jobs must be an array.", { retryable: false, code: "invalid_batch" });
  }
  if (!env?.SUPER_JOBS || typeof env.SUPER_JOBS.sendBatch !== "function") {
    return { queued: false, reason: "queue_binding_absent", total: jobs.length, batches: 0 };
  }
  if (jobs.length === 0) {
    return { queued: true, total: 0, batches: 0, dedupKeys: [] };
  }
  const validated = jobs.map((job) => {
    if (!isPlainObject(job)) {
      throw new QueueJobError("Each batch job must be a plain object.", {
        retryable: false,
        code: "invalid_batch_item",
      });
    }
    return buildEnvelope(job.kind, job.payload, {
      dedupKey: job.dedupKey,
      enqueuedAt: job.enqueuedAt ?? opts.enqueuedAt,
      traceId: job.traceId ?? opts.traceId,
    });
  });
  const chunks = chunkQueueMessages(validated, opts);
  for (const chunk of chunks) {
    await env.SUPER_JOBS.sendBatch(
      chunk.map((item) => ({
        body: item.envelope,
        contentType: "json",
      })),
    );
  }
  return {
    queued: true,
    total: validated.length,
    batches: chunks.length,
    dedupKeys: validated.map((v) => v.envelope.dedupKey),
  };
}

// Consumes every DO SqlStorageCursor immediately via iteration so no cursor is
// ever left open in Cloudflare Durable Objects SQLite storage.
function drainCursor(cursor) {
  if (!cursor) return [];
  if (typeof cursor[Symbol.iterator] === "function") return [...cursor];
  if (typeof cursor.toArray === "function") return cursor.toArray();
  return [];
}

function safeResultJson(result) {
  if (result === undefined) return null;
  try {
    const encoded = JSON.stringify(result);
    return encoded.length <= 4096 ? encoded : JSON.stringify({ truncated: true, bytes: encoded.length });
  } catch {
    return null;
  }
}

export function createSqliteIdempotencyStore(sql) {
  if (!sql || typeof sql.exec !== "function") {
    throw new QueueJobError("createSqliteIdempotencyStore requires a SQL object with exec().", {
      retryable: false,
      code: "invalid_sql_store",
    });
  }
  let initialized = false;
  function execRows(query, ...params) {
    return drainCursor(sql.exec(query, ...params));
  }
  function execDeleteCount(query, ...params) {
    const cursor = sql.exec(query, ...params);
    const rows = drainCursor(cursor);
    if (typeof cursor?.changes === "number" && Number.isFinite(cursor.changes)) {
      return Math.max(0, Math.floor(cursor.changes));
    }
    return rows.length;
  }
  function init() {
    if (initialized) return;
    execRows(
      `CREATE TABLE IF NOT EXISTS queue_receipts (
        dedup_key TEXT PRIMARY KEY,
        kind TEXT NOT NULL,
        processed_at INTEGER NOT NULL,
        result_json TEXT
      )`,
    );
    execRows("CREATE INDEX IF NOT EXISTS queue_receipts_processed_at ON queue_receipts(processed_at)");
    execRows(
      `CREATE TABLE IF NOT EXISTS queue_notify_receipts (
        dedup_key TEXT NOT NULL,
        actor_id TEXT NOT NULL,
        recorded_at INTEGER NOT NULL,
        PRIMARY KEY (dedup_key, actor_id)
      )`,
    );
    execRows("CREATE INDEX IF NOT EXISTS queue_notify_receipts_recorded_at ON queue_notify_receipts(recorded_at)");
    execRows(
      `CREATE TABLE IF NOT EXISTS queue_dlq (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        dedup_key TEXT,
        kind TEXT,
        reason TEXT NOT NULL,
        error TEXT NOT NULL,
        attempts INTEGER NOT NULL,
        body_sha256 TEXT NOT NULL,
        dead_lettered_at INTEGER NOT NULL,
        record_json TEXT NOT NULL
      )`,
    );
    execRows("CREATE INDEX IF NOT EXISTS queue_dlq_dead_lettered_at ON queue_dlq(dead_lettered_at DESC)");
    initialized = true;
  }

  return {
    async hasReceipt(dedupKey) {
      init();
      return execRows("SELECT 1 AS hit FROM queue_receipts WHERE dedup_key = ?", dedupKey).length > 0;
    },
    async recordReceipt(dedupKey, kind, processedAt = Date.now(), result = undefined) {
      init();
      execRows(
        `INSERT INTO queue_receipts(dedup_key, kind, processed_at, result_json)
         VALUES(?, ?, ?, ?)
         ON CONFLICT(dedup_key) DO NOTHING`,
        dedupKey,
        kind,
        processedAt,
        safeResultJson(result),
      );
    },
    async hasNotifyReceipt(dedupKey, actorId) {
      init();
      return (
        execRows(
          "SELECT 1 AS hit FROM queue_notify_receipts WHERE dedup_key = ? AND actor_id = ?",
          dedupKey,
          actorId,
        ).length > 0
      );
    },
    async recordNotifyReceipt(dedupKey, actorId, recordedAt = Date.now()) {
      init();
      execRows(
        `INSERT INTO queue_notify_receipts(dedup_key, actor_id, recorded_at)
         VALUES(?, ?, ?)
         ON CONFLICT(dedup_key, actor_id) DO NOTHING`,
        dedupKey,
        actorId,
        recordedAt,
      );
    },
    async pruneReceipts(nowMs = Date.now(), maxAgeMs = QUEUE_LIMITS.defaultReceiptMaxAgeMs) {
      init();
      const cutoff = resolvePruneCutoff(nowMs, maxAgeMs);
      const mainPruned = execDeleteCount("DELETE FROM queue_receipts WHERE processed_at < ? RETURNING 1", cutoff);
      const notifyPruned = execDeleteCount(
        "DELETE FROM queue_notify_receipts WHERE recorded_at < ? RETURNING 1",
        cutoff,
      );
      return mainPruned + notifyPruned;
    },
    async recordDeadLetter(record) {
      init();
      execRows(
        `INSERT INTO queue_dlq(dedup_key, kind, reason, error, attempts, body_sha256, dead_lettered_at, record_json)
         VALUES(?, ?, ?, ?, ?, ?, ?, ?)`,
        record.dedupKey ?? null,
        record.kind ?? null,
        record.reason,
        record.error,
        record.attempts,
        record.bodySha256,
        record.deadLetteredAt,
        JSON.stringify(record),
      );
    },
    async listDeadLetters(limit = 50) {
      init();
      const bounded = normalizeDeadLetterLimit(limit);
      return execRows("SELECT record_json FROM queue_dlq ORDER BY id DESC LIMIT ?", bounded).map((r) =>
        JSON.parse(r.record_json),
      );
    },
  };
}

const d1Initialized = new WeakSet();

export function createD1IdempotencyStore(db) {
  if (!db || typeof db.prepare !== "function") {
    throw new QueueJobError("createD1IdempotencyStore requires a D1 database with prepare().", {
      retryable: false,
      code: "invalid_d1_store",
    });
  }
  async function init() {
    if (d1Initialized.has(db)) return;
    await db.prepare(
      `CREATE TABLE IF NOT EXISTS queue_receipts (
        dedup_key TEXT PRIMARY KEY,
        kind TEXT NOT NULL,
        processed_at INTEGER NOT NULL,
        result_json TEXT
      )`,
    ).run();
    await db.prepare("CREATE INDEX IF NOT EXISTS queue_receipts_processed_at ON queue_receipts(processed_at)").run();
    await db.prepare(
      `CREATE TABLE IF NOT EXISTS queue_notify_receipts (
        dedup_key TEXT NOT NULL,
        actor_id TEXT NOT NULL,
        recorded_at INTEGER NOT NULL,
        PRIMARY KEY (dedup_key, actor_id)
      )`,
    ).run();
    await db
      .prepare("CREATE INDEX IF NOT EXISTS queue_notify_receipts_recorded_at ON queue_notify_receipts(recorded_at)")
      .run();
    await db.prepare(
      `CREATE TABLE IF NOT EXISTS queue_dlq (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        dedup_key TEXT,
        kind TEXT,
        reason TEXT NOT NULL,
        error TEXT NOT NULL,
        attempts INTEGER NOT NULL,
        body_sha256 TEXT NOT NULL,
        dead_lettered_at INTEGER NOT NULL,
        record_json TEXT NOT NULL
      )`,
    ).run();
    await db
      .prepare("CREATE INDEX IF NOT EXISTS queue_dlq_dead_lettered_at ON queue_dlq(dead_lettered_at DESC)")
      .run();
    d1Initialized.add(db);
  }

  return {
    async hasReceipt(dedupKey) {
      await init();
      const row = await db.prepare("SELECT 1 AS hit FROM queue_receipts WHERE dedup_key = ?").bind(dedupKey).first();
      return Boolean(row);
    },
    async recordReceipt(dedupKey, kind, processedAt = Date.now(), result = undefined) {
      await init();
      await db
        .prepare(
          `INSERT INTO queue_receipts(dedup_key, kind, processed_at, result_json)
           VALUES(?, ?, ?, ?)
           ON CONFLICT(dedup_key) DO NOTHING`,
        )
        .bind(dedupKey, kind, processedAt, safeResultJson(result))
        .run();
    },
    async hasNotifyReceipt(dedupKey, actorId) {
      await init();
      const row = await db
        .prepare("SELECT 1 AS hit FROM queue_notify_receipts WHERE dedup_key = ? AND actor_id = ?")
        .bind(dedupKey, actorId)
        .first();
      return Boolean(row);
    },
    async recordNotifyReceipt(dedupKey, actorId, recordedAt = Date.now()) {
      await init();
      await db
        .prepare(
          `INSERT INTO queue_notify_receipts(dedup_key, actor_id, recorded_at)
           VALUES(?, ?, ?)
           ON CONFLICT(dedup_key, actor_id) DO NOTHING`,
        )
        .bind(dedupKey, actorId, recordedAt)
        .run();
    },
    async pruneReceipts(nowMs = Date.now(), maxAgeMs = QUEUE_LIMITS.defaultReceiptMaxAgeMs) {
      await init();
      const cutoff = resolvePruneCutoff(nowMs, maxAgeMs);
      const del = await db.prepare("DELETE FROM queue_receipts WHERE processed_at < ?").bind(cutoff).run();
      const delNotify = await db
        .prepare("DELETE FROM queue_notify_receipts WHERE recorded_at < ?")
        .bind(cutoff)
        .run();
      const mainChanges =
        typeof del?.meta?.changes === "number" && Number.isFinite(del.meta.changes)
          ? Math.max(0, Math.floor(del.meta.changes))
          : 0;
      const notifyChanges =
        typeof delNotify?.meta?.changes === "number" && Number.isFinite(delNotify.meta.changes)
          ? Math.max(0, Math.floor(delNotify.meta.changes))
          : 0;
      return mainChanges + notifyChanges;
    },
    async recordDeadLetter(record) {
      await init();
      await db
        .prepare(
          `INSERT INTO queue_dlq(dedup_key, kind, reason, error, attempts, body_sha256, dead_lettered_at, record_json)
           VALUES(?, ?, ?, ?, ?, ?, ?, ?)`,
        )
        .bind(
          record.dedupKey ?? null,
          record.kind ?? null,
          record.reason,
          record.error,
          record.attempts,
          record.bodySha256,
          record.deadLetteredAt,
          JSON.stringify(record),
        )
        .run();
    },
    async listDeadLetters(limit = 50) {
      await init();
      const bounded = normalizeDeadLetterLimit(limit);
      const res = await db
        .prepare("SELECT record_json FROM queue_dlq ORDER BY id DESC LIMIT ?")
        .bind(bounded)
        .all();
      const rows = Array.isArray(res) ? res : res?.results ?? [];
      return rows.map((r) => JSON.parse(r.record_json));
    },
  };
}

export function createMemoryIdempotencyStore() {
  const receipts = new Map();
  const notifyReceipts = new Map();
  const deadLetters = [];
  return {
    receipts,
    notifyReceipts,
    deadLetters,
    async hasReceipt(dedupKey) {
      return receipts.has(dedupKey);
    },
    async recordReceipt(dedupKey, kind, processedAt = Date.now(), result = undefined) {
      if (!receipts.has(dedupKey)) {
        receipts.set(dedupKey, { dedupKey, kind, processedAt, result });
      }
    },
    async hasNotifyReceipt(dedupKey, actorId) {
      return notifyReceipts.has(JSON.stringify([dedupKey, actorId]));
    },
    async recordNotifyReceipt(dedupKey, actorId, recordedAt = Date.now()) {
      const key = JSON.stringify([dedupKey, actorId]);
      if (!notifyReceipts.has(key)) {
        notifyReceipts.set(key, { dedupKey, actorId, recordedAt });
      }
    },
    async pruneReceipts(nowMs = Date.now(), maxAgeMs = QUEUE_LIMITS.defaultReceiptMaxAgeMs) {
      const cutoff = resolvePruneCutoff(nowMs, maxAgeMs);
      let pruned = 0;
      for (const [key, entry] of receipts) {
        if (entry.processedAt < cutoff) {
          receipts.delete(key);
          pruned++;
        }
      }
      for (const [key, entry] of notifyReceipts) {
        if (entry.recordedAt < cutoff) {
          notifyReceipts.delete(key);
          pruned++;
        }
      }
      return pruned;
    },
    async recordDeadLetter(record) {
      deadLetters.push(structuredClone(record));
    },
    async listDeadLetters(limit = 50) {
      const bounded = normalizeDeadLetterLimit(limit);
      return deadLetters.slice(-bounded).reverse();
    },
  };
}

const d1TablesReady = new WeakSet();

async function ensureProjectionSchema(db) {
  if (d1TablesReady.has(db)) return;
  await db
    .prepare(
      `CREATE TABLE IF NOT EXISTS queue_projections (
        entity_id TEXT PRIMARY KEY,
        projection_kind TEXT NOT NULL,
        room TEXT,
        body_json TEXT NOT NULL,
        updated_at INTEGER NOT NULL
      )`,
    )
    .run();
  await db
    .prepare(
      `CREATE TABLE IF NOT EXISTS leaderboard_snapshots (
        run_id TEXT PRIMARY KEY,
        app_id TEXT NOT NULL CHECK(app_id NOT IN ('pool', 'super-backroom-pool')),
        board TEXT NOT NULL,
        owner TEXT NOT NULL,
        score REAL NOT NULL,
        metric TEXT,
        trust TEXT NOT NULL CHECK(trust = 'verified'),
        achieved_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
      )`,
    )
    .run();
  await db
    .prepare(
      `CREATE INDEX IF NOT EXISTS leaderboard_snapshots_board
       ON leaderboard_snapshots(app_id, board, score DESC, achieved_at ASC)`,
    )
    .run();
  d1TablesReady.add(db);
}

export function createDefaultQueueHandlers(env, deps = {}) {
  return {
    async index_projection(payload, ctx) {
      const entityId = typeof payload.entityId === "string" ? payload.entityId.trim() : "";
      const projectionKind = typeof payload.projectionKind === "string" ? payload.projectionKind.trim() : "";
      if (!entityId || entityId.length > 256 || !projectionKind || projectionKind.length > 64) {
        throw new QueueJobError("index_projection requires non-empty entityId (<=256) and projectionKind (<=64).", {
          retryable: false,
          code: "invalid_projection",
        });
      }
      const room = payload.room == null ? null : String(payload.room).slice(0, 64);
      const body = payload.data === undefined ? {} : payload.data;
      if (!env?.GRAPH || typeof env.GRAPH.prepare !== "function") {
        throw new QueueJobError("index_projection requires D1 binding GRAPH.", {
          retryable: false,
          code: "d1_binding_absent",
        });
      }
      await ensureProjectionSchema(env.GRAPH);
      await env.GRAPH.prepare(
        `INSERT INTO queue_projections(entity_id, projection_kind, room, body_json, updated_at)
         VALUES(?, ?, ?, ?, ?)
         ON CONFLICT(entity_id) DO UPDATE SET
           projection_kind = excluded.projection_kind,
           room = excluded.room,
           body_json = excluded.body_json,
           updated_at = excluded.updated_at`,
      )
        .bind(entityId, projectionKind, room, JSON.stringify(body), ctx.nowMs)
        .run();
      return { projected: true, entityId, projectionKind };
    },

    async leaderboard_materialization(payload, ctx) {
      const appId = typeof payload.appId === "string" ? payload.appId.trim() : "";
      if (!appId || !VALID_APP_ID.test(appId)) {
        throw new QueueJobError("leaderboard_materialization requires a valid appId.", {
          retryable: false,
          code: "invalid_app_id",
        });
      }
      if (isPoolAppId(appId)) {
        return { materialized: false, skipped: true, reason: "pool_has_no_score", appId };
      }
      if (payload.trust !== "verified") {
        return {
          materialized: false,
          skipped: true,
          reason: "unverified_run_excluded",
          trust: String(payload.trust ?? ""),
        };
      }
      const runId = typeof payload.runId === "string" ? payload.runId : "";
      const owner = typeof payload.owner === "string" ? payload.owner : "";
      const board = typeof payload.board === "string" ? payload.board.trim() : "";
      const score = payload.score;
      if (!VALID_RUN_ID.test(runId)) {
        throw new QueueJobError("leaderboard_materialization requires a valid runId.", {
          retryable: false,
          code: "invalid_run_id",
        });
      }
      if (!isValidOwnerId(owner)) {
        throw new QueueJobError("leaderboard_materialization requires a valid owner id.", {
          retryable: false,
          code: "invalid_owner",
        });
      }
      if (!board || board.length > 128) {
        throw new QueueJobError("leaderboard_materialization requires a non-empty board (<=128).", {
          retryable: false,
          code: "invalid_board",
        });
      }
      if (typeof score !== "number" || !Number.isFinite(score) || score < 0 || score > 1e12) {
        throw new QueueJobError("leaderboard_materialization requires a finite score between 0 and 1e12.", {
          retryable: false,
          code: "invalid_score",
        });
      }
      if (!env?.GRAPH || typeof env.GRAPH.prepare !== "function") {
        throw new QueueJobError("leaderboard_materialization requires D1 binding GRAPH.", {
          retryable: false,
          code: "d1_binding_absent",
        });
      }
      await ensureProjectionSchema(env.GRAPH);
      let authoritativeTrust = "verified";
      let pubRow = null;
      let runsTableExists = true;
      try {
        pubRow = await env.GRAPH.prepare(
          "SELECT owner, app_id, trust, score FROM runs_public WHERE run_id = ?",
        )
          .bind(runId)
          .first();
      } catch (err) {
        if (/no such table:\s*runs_public/i.test(readSafeErrorText(err))) {
          runsTableExists = false;
        } else {
          throw err;
        }
      }
      if (pubRow) {
        if (
          pubRow.owner !== owner ||
          pubRow.app_id !== appId ||
          (pubRow.trust !== "verified" && pubRow.trust !== "audited") ||
          !Number.isFinite(Number(pubRow.score)) ||
          Number(pubRow.score) !== score
        ) {
          return { materialized: false, skipped: true, reason: "authoritative_run_mismatch", runId };
        }
        authoritativeTrust = pubRow.trust;
      } else if (payload.requireAuthoritativeRun === true && runsTableExists) {
        return { materialized: false, skipped: true, reason: "authoritative_run_missing", runId };
      } else if (payload.requireAuthoritativeRun === true) {
        return { materialized: false, skipped: true, reason: "runs_public_unavailable", runId };
      }
      const metric = typeof payload.metric === "string" ? payload.metric.slice(0, 64) : null;
      const achievedAt =
        typeof payload.achievedAt === "number" && Number.isFinite(payload.achievedAt) && payload.achievedAt > 0
          ? Math.floor(payload.achievedAt)
          : ctx.nowMs;
      const res = await env.GRAPH.prepare(
        `INSERT INTO leaderboard_snapshots(run_id, app_id, board, owner, score, metric, trust, achieved_at, updated_at)
         VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(run_id) DO UPDATE SET
           board = excluded.board,
           score = excluded.score,
           metric = excluded.metric,
           trust = excluded.trust,
           achieved_at = excluded.achieved_at,
           updated_at = excluded.updated_at
         WHERE leaderboard_snapshots.owner = excluded.owner
           AND leaderboard_snapshots.app_id = excluded.app_id`,
      )
        .bind(runId, appId, board, owner, score, metric, authoritativeTrust, achievedAt, ctx.nowMs)
        .run();
      if ((res?.meta?.changes ?? 1) === 0) {
        return { materialized: false, skipped: true, reason: "run_id_owner_conflict", runId };
      }
      return { materialized: true, runId, appId, board, score, trust: authoritativeTrust };
    },

    async replay_audit(payload, ctx) {
      const runId = typeof payload.runId === "string" ? payload.runId : "";
      if (!VALID_RUN_ID.test(runId)) {
        throw new QueueJobError("replay_audit requires a valid runId.", {
          retryable: false,
          code: "invalid_run_id",
        });
      }
      const verifyRun = deps.verifyRun;
      if (typeof verifyRun !== "function") {
        throw new QueueJobError("replay_audit verifier is not wired in this runtime.", {
          retryable: false,
          code: "replay_audit_verifier_unwired",
        });
      }
      if (!env?.STORE || !env?.GRAPH) {
        throw new QueueJobError("replay_audit requires STORE and GRAPH bindings.", {
          retryable: false,
          code: "replay_audit_binding_absent",
        });
      }
      let owner = null;
      if (payload.owner !== undefined && payload.owner !== null) {
        if (!isValidOwnerId(payload.owner)) {
          throw new QueueJobError("replay_audit payload.owner must be a valid non-zero owner ID.", {
            retryable: false,
            code: "invalid_owner",
          });
        }
        owner = payload.owner;
      }
      if (!owner) {
        if (typeof deps.ensureRunsPublic === "function") {
          await deps.ensureRunsPublic(env.GRAPH);
        }
        let pubRow;
        try {
          pubRow = await env.GRAPH.prepare("SELECT owner FROM runs_public WHERE run_id = ?").bind(runId).first();
        } catch (err) {
          if (/no such table:\s*runs_public/i.test(readSafeErrorText(err))) {
            throw new QueueJobError(`Public run ${runId} not found for audit.`, {
              retryable: false,
              code: "run_not_found",
            });
          }
          throw err;
        }
        if (!pubRow || !isValidOwnerId(pubRow.owner)) {
          throw new QueueJobError(`Public run ${runId} not found for audit.`, {
            retryable: false,
            code: "run_not_found",
          });
        }
        owner = pubRow.owner;
      }
      const res = await env.STORE.get(env.STORE.idFromName("player-runs-v1-" + owner)).fetch(
        "https://runs.internal/internal/player-runs",
        {
          method: "POST",
          headers: { "x-runs-owner": owner },
          body: JSON.stringify({ op: "read_bundle", runId, publicOnly: payload.allowPrivate !== true }),
        },
      );
      if (res.status === 404) {
        throw new QueueJobError(`Run ${runId} not found in owner shard.`, {
          retryable: false,
          code: "run_not_found",
        });
      }
      if (!res.ok) {
        throw new QueueJobError(`Failed reading run ${runId} (HTTP ${res.status}).`, {
          retryable: res.status >= 500 || res.status === 429,
          code: "run_read_failed",
        });
      }
      const stored = await res.json();
      if (!isPlainObject(stored) || !isPlainObject(stored.row)) {
        throw new QueueJobError(`Run ${runId} is missing metadata row for audit.`, {
          retryable: false,
          code: !isPlainObject(stored) || stored.row == null ? "run_not_found" : "run_not_ended",
        });
      }
      if (stored.row.status !== "ended") {
        throw new QueueJobError(`Only ended runs can be audited (status=${sanitizeError(stored.row.status)}).`, {
          retryable: false,
          code: "run_not_ended",
        });
      }
      // Note: verifyServerRun returns { statusCode, result } (runs.mjs:773-930).
      // Top-level queue() passes no DO-compiled WASM modules unless deps.verifyContext
      // supplies them, so WASM apps honestly report unverified_wasm_worker_limit.
      // Audit verdicts are persisted in queue_receipts.result_json in v1.
      const outcome = await verifyRun(stored.bundle ?? stored, env, deps.verifyContext ?? {});
      if (!isPlainObject(outcome)) {
        throw new QueueJobError(`Verifier returned invalid outcome for run ${runId}.`, {
          retryable: false,
          code: "replay_verification_failed",
        });
      }
      if (!Number.isInteger(outcome.statusCode) || !isPlainObject(outcome.result)) {
        const rawStatus = outcome.statusCode;
        if (Number.isInteger(rawStatus) && (rawStatus >= 500 || rawStatus === 429)) {
          throw new QueueJobError(`Replay verification transiently failed for run ${runId} (HTTP ${rawStatus}).`, {
            retryable: true,
            code: "replay_verification_unavailable",
          });
        }
        throw new QueueJobError(`Verifier returned malformed envelope for run ${runId}.`, {
          retryable: false,
          code: "replay_verification_failed",
        });
      }
      const { statusCode, result } = outcome;
      if (statusCode >= 500 || statusCode === 429) {
        throw new QueueJobError(`Replay verification transiently failed for run ${runId} (HTTP ${statusCode}).`, {
          retryable: true,
          code: "replay_verification_unavailable",
        });
      }
      if (Object.hasOwn(result, "ok") && typeof result.ok !== "boolean") {
        throw new QueueJobError(`Verifier returned non-boolean ok field for run ${runId}.`, {
          retryable: false,
          code: "replay_verification_failed",
        });
      }
      if (statusCode < 200 || statusCode >= 300 || result.ok === false) {
        const detail = result.reason ?? result.error ?? result.status ?? `HTTP ${statusCode}`;
        throw new QueueJobError(
          `Replay verification failed for run ${runId} (HTTP ${statusCode}): ${sanitizeError(detail)}`,
          { retryable: false, code: "replay_verification_failed" },
        );
      }
      return {
        audited: true,
        runId,
        statusCode,
        ok: true,
        verified: Boolean(result.verified),
        trust: typeof result.trust === "string" ? result.trust : "unverified",
        replayed: Boolean(result.replayed),
        status: typeof result.status === "string" ? result.status : null,
        reason: result.reason ?? null,
      };
    },

    async notification(payload, ctx) {
      if (!Array.isArray(payload.actorIds) || payload.actorIds.length === 0) {
        throw new QueueJobError("notification requires a non-empty actorIds array.", {
          retryable: false,
          code: "invalid_recipients",
        });
      }
      if (!isPlainObject(payload.event)) {
        throw new QueueJobError("notification requires a plain-object event.", {
          retryable: false,
          code: "invalid_event",
        });
      }
      const uniqueActors = [...new Set(payload.actorIds.filter((a) => isValidOwnerId(a)))];
      if (uniqueActors.length === 0) {
        throw new QueueJobError("notification contains no valid actorIds.", {
          retryable: false,
          code: "invalid_recipients",
        });
      }
      if (uniqueActors.length > QUEUE_LIMITS.maxNotifyRecipients) {
        throw new QueueJobError(`notification exceeds max recipients (${QUEUE_LIMITS.maxNotifyRecipients}).`, {
          retryable: false,
          code: "too_many_recipients",
        });
      }
      const frame = JSON.stringify(payload.event);
      if (utf8ByteLength(frame) > QUEUE_LIMITS.maxNotifyBytes) {
        throw new QueueJobError(`notification event exceeds ${QUEUE_LIMITS.maxNotifyBytes} bytes.`, {
          retryable: false,
          code: "event_too_large",
        });
      }
      if (!env?.STORE || typeof env.STORE.idFromName !== "function" || typeof env.STORE.get !== "function") {
        throw new QueueJobError("notification requires STORE Durable Object namespace binding.", {
          retryable: false,
          code: "store_binding_absent",
        });
      }
      const dedupKey = ctx?.envelope?.dedupKey ?? null;
      const store = ctx?.store ?? null;
      const nowMs = ctx?.nowMs ?? Date.now();
      const useDedicatedNotifyTable =
        typeof store?.hasNotifyReceipt === "function" && typeof store?.recordNotifyReceipt === "function";
      const hasActorReceipt = async (actorId) => {
        if (!dedupKey || !store) return false;
        if (useDedicatedNotifyTable) {
          return Boolean(await store.hasNotifyReceipt(dedupKey, actorId));
        }
        if (typeof store.hasReceipt === "function") {
          return Boolean(await store.hasReceipt(`\u0000notify\u0000${dedupKey}\u0000${actorId}`));
        }
        return false;
      };
      const recordActorReceipt = async (actorId) => {
        if (!dedupKey || !store) return;
        if (useDedicatedNotifyTable) {
          await store.recordNotifyReceipt(dedupKey, actorId, nowMs);
        } else if (typeof store.recordReceipt === "function") {
          await store.recordReceipt(`\u0000notify\u0000${dedupKey}\u0000${actorId}`, "notification:actor", nowMs, {
            delivered: true,
          });
        }
      };
      const pendingActors = [];
      let alreadyDelivered = 0;
      for (const actorId of uniqueActors) {
        if (await hasActorReceipt(actorId)) {
          alreadyDelivered++;
        } else {
          pendingActors.push(actorId);
        }
      }
      const succeededActors = [];
      const failedActors = [];
      let lastFailure = null;
      if (pendingActors.length > 0 && typeof deps.notifyActors === "function") {
        // notifyPrivateActors (private-stream.mjs) swallows fetch rejections to null and
        // resolves to PromiseSettledResult[]. Inspect every element explicitly.
        const settled = await deps.notifyActors(env.STORE, pendingActors, payload.event);
        if (!Array.isArray(settled) || (settled.length > 0 && settled.length !== pendingActors.length)) {
          throw new QueueJobError("Notifier returned an unexpected delivery result list.", {
            retryable: true,
            code: "notification_delivery_failed",
          });
        }
        for (let i = 0; i < pendingActors.length; i++) {
          const actorId = pendingActors[i];
          const entry = settled[i];
          if (entry?.status === "fulfilled" && isAcceptedNotifyResult(entry.value)) {
            succeededActors.push(actorId);
          } else {
            failedActors.push(actorId);
            if (entry?.status === "rejected") lastFailure = sanitizeError(entry.reason);
            else if (entry?.value && typeof entry.value.status === "number") lastFailure = `HTTP ${entry.value.status}`;
            else lastFailure = "delivery_failed";
          }
        }
      } else {
        for (const actorId of pendingActors) {
          try {
            const res = await env.STORE.get(env.STORE.idFromName("private-stream:v1:" + actorId)).fetch(
              "https://private.internal/internal/private-stream/notify",
              {
                method: "POST",
                headers: {
                  "Content-Type": "application/json",
                  "X-Private-Actor": actorId,
                },
                body: frame,
              },
            );
            if (isAcceptedNotifyResult(res)) succeededActors.push(actorId);
            else {
              failedActors.push(actorId);
              lastFailure = `HTTP ${res?.status ?? "unknown"}`;
            }
          } catch (err) {
            failedActors.push(actorId);
            lastFailure = sanitizeError(err);
          }
        }
      }
      for (const actorId of succeededActors) {
        await recordActorReceipt(actorId);
      }
      const delivered = alreadyDelivered + succeededActors.length;
      if (failedActors.length > 0) {
        throw new QueueJobError(
          `Notification delivery failed for ${failedActors.length}/${uniqueActors.length} recipients (delivered=${delivered}${lastFailure ? `, ${lastFailure}` : ""}).`,
          { retryable: true, code: "notification_delivery_failed" },
        );
      }
      return {
        notified: true,
        recipients: uniqueActors.length,
        delivered,
        ...(alreadyDelivered > 0 ? { retriedSkipped: alreadyDelivered } : {}),
      };
    },

    async gc(payload, ctx) {
      const target = payload.target ?? "receipts";
      if (!["receipts", "saves", "runs", "packages", "all"].includes(target)) {
        throw new QueueJobError(`Unknown gc target "${String(target)}".`, {
          retryable: false,
          code: "invalid_gc_target",
        });
      }
      const report = { target };
      if (target === "receipts" || target === "all") {
        const maxAgeMs =
          typeof payload.maxAgeMs === "number" && Number.isFinite(payload.maxAgeMs) && payload.maxAgeMs >= 0
            ? payload.maxAgeMs
            : QUEUE_LIMITS.defaultReceiptMaxAgeMs;
        report.prunedReceipts = await ctx.store.pruneReceipts(ctx.nowMs, maxAgeMs);
      }
      if (target === "saves" || target === "runs" || target === "packages" || target === "all") {
        const doState = deps.doState;
        const ran = [];
        const skipped = [];
        if (target === "saves" || target === "all") {
          if (doState && typeof deps.sweepSaves === "function") {
            report.savesSwept = await deps.sweepSaves(doState, env.GRAPH_BLOBS, ctx.nowMs);
            ran.push("saves");
          } else {
            skipped.push("saves");
          }
        }
        if (target === "runs" || target === "all") {
          if (doState && typeof deps.sweepRuns === "function") {
            report.runsSwept = await deps.sweepRuns(doState, env.GRAPH_BLOBS, ctx.nowMs);
            ran.push("runs");
          } else {
            skipped.push("runs");
          }
        }
        if (target === "packages" || target === "all") {
          if (doState && typeof deps.sweepPackages === "function") {
            await deps.sweepPackages(doState.storage, env.PACKAGES, ctx.nowMs);
            report.packagesSwept = true;
            ran.push("packages");
          } else {
            skipped.push("packages");
          }
        }
        if (target !== "all" && ran.length === 0) {
          throw new QueueJobError(`gc target "${target}" requires DO state and sweeper wiring.`, {
            retryable: false,
            code: "gc_sweeper_requires_do_state",
          });
        }
        if (target === "all" && skipped.length > 0) {
          report.skipped = skipped;
          report.skippedReason = doState ? "gc_sweeper_unwired" : "gc_sweeper_requires_do_state";
        }
      }
      return report;
    },
  };
}

function readSafeMsgAttempts(msg) {
  try {
    return msg?.attempts;
  } catch {
    return 1;
  }
}

function normalizeAttempts(raw, maxRetries) {
  if (raw === undefined || raw === null) return { attempts: 1, exhausted: false };
  if (raw === Infinity) return { attempts: maxRetries, exhausted: true };
  if (typeof raw === "number" && Number.isFinite(raw)) {
    if (raw >= maxRetries) return { attempts: Math.floor(raw), exhausted: true };
    if (Number.isInteger(raw) && raw >= 1) return { attempts: raw, exhausted: false };
    if (raw > 1) {
      const ceiled = Math.ceil(raw);
      return { attempts: ceiled, exhausted: ceiled >= maxRetries };
    }
    return { attempts: 1, exhausted: false };
  }
  if (typeof raw === "string" && /^\d+$/.test(raw.trim())) {
    const parsed = Number(raw.trim());
    if (Number.isFinite(parsed) && parsed >= 1) {
      return { attempts: Math.min(parsed, Number.MAX_SAFE_INTEGER), exhausted: parsed >= maxRetries };
    }
  }
  return { attempts: 1, exhausted: false };
}

function readSafeBodyMeta(msg) {
  let kind = null;
  let dedupKey = null;
  try {
    const body = msg?.body;
    if (body && typeof body === "object") {
      try {
        if (typeof body.kind === "string") kind = body.kind;
      } catch {
        // Hostile getter on body.kind must not abort the batch.
      }
      try {
        if (typeof body.dedupKey === "string") dedupKey = body.dedupKey.slice(0, QUEUE_LIMITS.maxDedupKeyLength);
      } catch {
        // Hostile getter on body.dedupKey must not abort the batch.
      }
    }
  } catch {
    // Hostile getter on msg.body must not abort the batch.
  }
  return { kind, dedupKey };
}

async function sendDeadLetter(record, env, opts, durableStore) {
  let delivered = false;
  if (typeof opts.onDeadLetter === "function") {
    await opts.onDeadLetter(record);
    delivered = true;
  }
  if (env?.SUPER_JOBS_DLQ && typeof env.SUPER_JOBS_DLQ.send === "function") {
    await env.SUPER_JOBS_DLQ.send(record, { contentType: "json" });
    delivered = true;
  }
  if (opts.dlqStore && typeof opts.dlqStore.recordDeadLetter === "function") {
    await opts.dlqStore.recordDeadLetter(record);
    delivered = true;
  } else if (!delivered && durableStore && typeof durableStore.recordDeadLetter === "function") {
    await durableStore.recordDeadLetter(record);
    delivered = true;
  }
  if (!delivered) {
    throw new Error("No durable DLQ sink configured.");
  }
}

export async function consumeQueueBatch(batch, env, handlers = null, opts = {}) {
  const messages = Array.isArray(batch?.messages) ? batch.messages : [];
  const maxRetries =
    Number.isInteger(opts.maxRetries) && opts.maxRetries >= 1 ? opts.maxRetries : QUEUE_LIMITS.defaultMaxRetries;
  const nowFn = typeof opts.now === "function" ? opts.now : () => Date.now();
  const hasDurableStore = Boolean(opts.store || (env?.GRAPH && typeof env.GRAPH.prepare === "function"));
  const store =
    opts.store ??
    (env?.GRAPH && typeof env.GRAPH.prepare === "function"
      ? createD1IdempotencyStore(env.GRAPH)
      : createMemoryIdempotencyStore());
  const durableStore = hasDurableStore ? store : null;
  const resolvedHandlers = handlers ?? createDefaultQueueHandlers(env, opts.handlerDeps);
  const seenInBatch = new Set();
  const stats = {
    total: messages.length,
    acked: 0,
    deduped: 0,
    retried: 0,
    deadLettered: 0,
    dlqFailures: 0,
  };

  for (const msg of messages) {
    const nowMs = nowFn();
    const { attempts, exhausted: attemptsExhausted } = normalizeAttempts(readSafeMsgAttempts(msg), maxRetries);
    let bodySha256 = "0".repeat(64);
    const computeBodyDigest = async (serialized) => {
      try {
        bodySha256 = await sha256Hex(serialized);
      } catch {
        // Leave fallback digest if hashing unexpectedly fails.
      }
    };

    const deadLetterOrRetry = async (reason, err, meta = {}) => {
      const cleanReason = sanitizeText(reason, "unknown_error", 128);
      const cleanKind = meta.kind == null ? null : sanitizeText(meta.kind, "", 64) || null;
      const cleanDedupKey =
        meta.dedupKey == null ? null : sanitizeText(meta.dedupKey, "", QUEUE_LIMITS.maxDedupKeyLength) || null;
      const record = {
        version: QUEUE_DLQ_VERSION,
        reason: cleanReason,
        error: sanitizeError(err),
        kind: cleanKind,
        dedupKey: cleanDedupKey,
        attempts,
        bodySha256,
        deadLetteredAt: nowMs,
      };
      try {
        await sendDeadLetter(record, env, opts, durableStore);
        msg.ack();
        stats.deadLettered++;
      } catch {
        // Never silently drop a message when DLQ persistence itself fails or is absent.
        msg.retry({ delaySeconds: computeBackoffSeconds(attempts, opts) });
        stats.retried++;
        stats.dlqFailures++;
      }
    };

    let validated;
    try {
      validated = validateQueueMessage(msg?.body);
      await computeBodyDigest(validated.serialized);
    } catch (err) {
      await computeBodyDigest(safeSerializeBody(msg));
      await deadLetterOrRetry(readSafeErrorCode(err, "invalid_envelope"), err, readSafeBodyMeta(msg));
      continue;
    }

    const { envelope } = validated;
    const { kind, dedupKey } = envelope;

    try {
      if (seenInBatch.has(dedupKey) || (await store.hasReceipt(dedupKey))) {
        msg.ack();
        stats.deduped++;
        continue;
      }
    } catch {
      msg.retry({ delaySeconds: computeBackoffSeconds(attempts, opts) });
      stats.retried++;
      continue;
    }

    const handler = resolvedHandlers?.[kind];
    if (typeof handler !== "function") {
      await deadLetterOrRetry("unknown_kind", new QueueJobError(`No handler registered for "${kind}".`, { retryable: false }), {
        kind,
        dedupKey,
      });
      continue;
    }

    try {
      const result = await handler(envelope.payload, { envelope, env, msg, store, nowMs });
      // Persist the idempotency receipt strictly after the handler succeeds.
      await store.recordReceipt(dedupKey, kind, nowMs, result);
      seenInBatch.add(dedupKey);
      msg.ack();
      stats.acked++;
    } catch (err) {
      const retryable = readSafeErrorRetryable(err);
      if (!retryable || attemptsExhausted || attempts >= maxRetries) {
        await deadLetterOrRetry(retryable ? "retries_exhausted" : "permanent_error", err, { kind, dedupKey });
      } else {
        msg.retry({ delaySeconds: computeBackoffSeconds(attempts, opts) });
        stats.retried++;
      }
    }
  }

  return stats;
}
