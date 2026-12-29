// Runtime-faithful fake Cloudflare Worker bindings using Node 22 stdlib only:
// - FakeR2Bucket (in-memory objects, ReadableStream body, json/text/arrayBuffer, list/head/delete)
// - FakeKVNamespace (TTL expiration with controllable clock, list with prefix)
// - SqliteD1Database (real node:sqlite DatabaseSync implementing D1DatabaseLike)
// - SqliteD1Gateway (real node:sqlite DatabaseSync implementing github-ci D1Gateway /v2/pipeline)
// - RSA keypair / PKCS#8 / JWKS / Access JWT & GitHub HMAC signing helpers
// - FetchRouter (composable globalThis.fetch interceptor routing to real Workers & simulators)

import { createHash, createHmac, generateKeyPairSync, sign } from "node:crypto";
import { DatabaseSync } from "node:sqlite";

export function sha256Hex(input) {
  return createHash("sha256").update(input).digest("hex");
}

export function hmacSha256Header(secret, rawBody) {
  return "sha256=" + createHmac("sha256", secret).update(rawBody).digest("hex");
}

export function b64url(input) {
  return Buffer.from(input)
    .toString("base64")
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/g, "");
}

export function createTestClock(initialMs = Date.now()) {
  let nowMs = initialMs;
  return {
    nowMs: () => nowMs,
    nowSec: () => Math.floor(nowMs / 1000),
    iso: () => new Date(nowMs).toISOString().replace(/\.\d{3}Z$/, "Z"),
    advanceMs: (delta) => {
      nowMs += delta;
    },
    advanceSec: (delta) => {
      nowMs += delta * 1000;
    },
    setMs: (ms) => {
      nowMs = ms;
    },
  };
}

// ---------------------------------------------------------------------------
// FakeR2Bucket
// ---------------------------------------------------------------------------

function makeR2Object(key, bytes, customMetadata = {}) {
  const copy = new Uint8Array(bytes);
  const etag = sha256Hex(copy).slice(0, 32);
  return {
    key,
    size: copy.byteLength,
    etag,
    httpEtag: `"${etag}"`,
    customMetadata,
    uploaded: new Date(),
    get body() {
      return new ReadableStream({
        start(controller) {
          if (copy.byteLength > 0) controller.enqueue(copy);
          controller.close();
        },
      });
    },
    async arrayBuffer() {
      return copy.buffer.slice(copy.byteOffset, copy.byteOffset + copy.byteLength);
    },
    async text() {
      return new TextDecoder().decode(copy);
    },
    async json() {
      return JSON.parse(new TextDecoder().decode(copy));
    },
  };
}

export class FakeR2Bucket {
  constructor() {
    this.objects = new Map();
    this.metadata = new Map();
  }

  async put(key, value, options = {}) {
    let bytes;
    if (typeof value === "string") {
      bytes = new TextEncoder().encode(value);
    } else if (value instanceof Uint8Array) {
      bytes = new Uint8Array(value);
    } else if (value instanceof ArrayBuffer) {
      bytes = new Uint8Array(value.slice(0));
    } else if (Buffer.isBuffer(value)) {
      bytes = new Uint8Array(value);
    } else if (value && typeof value.getReader === "function") {
      const ab = await new Response(value).arrayBuffer();
      bytes = new Uint8Array(ab);
    } else {
      throw new TypeError(`FakeR2Bucket.put unsupported value type for ${key}`);
    }
    this.objects.set(key, bytes);
    this.metadata.set(key, options.customMetadata ?? {});
    return makeR2Object(key, bytes, this.metadata.get(key));
  }

  async get(key) {
    const bytes = this.objects.get(key);
    if (bytes === undefined) return null;
    return makeR2Object(key, bytes, this.metadata.get(key));
  }

  async head(key) {
    const bytes = this.objects.get(key);
    if (bytes === undefined) return null;
    return {
      key,
      size: bytes.byteLength,
      etag: sha256Hex(bytes).slice(0, 32),
      customMetadata: this.metadata.get(key) ?? {},
    };
  }

  async delete(keys) {
    const list = Array.isArray(keys) ? keys : [keys];
    for (const k of list) {
      this.objects.delete(k);
      this.metadata.delete(k);
    }
  }

  async list(options = {}) {
    const prefix = options.prefix ?? "";
    const limit = options.limit ?? 1000;
    const matched = [...this.objects.keys()]
      .filter((k) => k.startsWith(prefix))
      .sort()
      .slice(0, limit);
    return {
      objects: matched.map((k) => ({
        key: k,
        size: this.objects.get(k).byteLength,
        etag: sha256Hex(this.objects.get(k)).slice(0, 32),
      })),
      truncated: false,
      delimitedPrefixes: [],
    };
  }
}

// ---------------------------------------------------------------------------
// FakeKVNamespace
// ---------------------------------------------------------------------------

export class FakeKVNamespace {
  constructor(clock = createTestClock()) {
    this.clock = clock;
    this.store = new Map();
  }

  #getEntry(key) {
    const entry = this.store.get(key);
    if (!entry) return null;
    if (entry.expiresAtMs !== null && this.clock.nowMs() >= entry.expiresAtMs) {
      this.store.delete(key);
      return null;
    }
    return entry;
  }

  async get(key, typeOrOptions) {
    const entry = this.#getEntry(key);
    if (!entry) return null;
    const type = typeof typeOrOptions === "string" ? typeOrOptions : typeOrOptions?.type;
    if (type === "json") return JSON.parse(entry.value);
    if (type === "arrayBuffer") return new TextEncoder().encode(entry.value).buffer;
    return entry.value;
  }

  async put(key, value, options = {}) {
    const str = typeof value === "string" ? value : JSON.stringify(value);
    let expiresAtMs = null;
    if (typeof options.expirationTtl === "number" && Number.isFinite(options.expirationTtl)) {
      expiresAtMs = this.clock.nowMs() + options.expirationTtl * 1000;
    } else if (typeof options.expiration === "number" && Number.isFinite(options.expiration)) {
      expiresAtMs = options.expiration * 1000;
    }
    this.store.set(key, { value: str, expiresAtMs, metadata: options.metadata ?? null });
  }

  async delete(key) {
    this.store.delete(key);
  }

  async list(options = {}) {
    const prefix = options.prefix ?? "";
    const keys = [];
    for (const k of this.store.keys()) {
      if (!k.startsWith(prefix)) continue;
      if (this.#getEntry(k)) keys.push({ name: k });
    }
    keys.sort((a, b) => a.name.localeCompare(b.name));
    return { keys, list_complete: true, cursor: "" };
  }

  hasRawKeyContaining(substring) {
    for (const [k, v] of this.store.entries()) {
      if (k.includes(substring) || v.value.includes(substring)) return true;
    }
    return false;
  }
}

// ---------------------------------------------------------------------------
// SqliteD1Database (real node:sqlite backing D1DatabaseLike for fleet-hosted)
// ---------------------------------------------------------------------------

function normalizeSqlValue(v) {
  if (v === undefined) return null;
  if (typeof v === "boolean") return v ? 1 : 0;
  return v;
}

class SqliteD1PreparedStatement {
  constructor(db, sql, params = []) {
    this.db = db;
    this.sql = sql;
    this.params = params;
  }

  bind(...values) {
    return new SqliteD1PreparedStatement(this.db, this.sql, values.map(normalizeSqlValue));
  }

  async first(colName) {
    const stmt = this.db.prepare(this.sql);
    const row = stmt.get(...this.params);
    if (row === undefined) return null;
    if (colName !== undefined) return row[colName] ?? null;
    return { ...row };
  }

  async all() {
    const stmt = this.db.prepare(this.sql);
    const rows = stmt.all(...this.params).map((r) => ({ ...r }));
    return { results: rows, success: true, meta: { changes: 0 } };
  }

  async run() {
    const stmt = this.db.prepare(this.sql);
    const info = stmt.run(...this.params);
    return {
      results: [],
      success: true,
      meta: {
        changes: Number(info.changes ?? 0),
        last_row_id: Number(info.lastInsertRowid ?? 0),
      },
    };
  }
}

export class SqliteD1Database {
  constructor(filename = ":memory:") {
    this.db = new DatabaseSync(filename);
    this.db.exec("PRAGMA foreign_keys = OFF;");
  }

  prepare(sql) {
    return new SqliteD1PreparedStatement(this.db, sql);
  }

  async exec(sql) {
    this.db.exec(sql);
    return { count: 1, duration: 0 };
  }

  async batch(stmts) {
    const out = [];
    this.db.exec("BEGIN");
    try {
      for (const s of stmts) {
        const trimmed = s.sql.trim().toUpperCase();
        if (trimmed.startsWith("SELECT") || trimmed.startsWith("PRAGMA") || trimmed.includes("RETURNING ")) {
          out.push(await s.all());
        } else {
          out.push(await s.run());
        }
      }
      this.db.exec("COMMIT");
      return out;
    } catch (err) {
      this.db.exec("ROLLBACK");
      throw err;
    }
  }

  close() {
    this.db.close();
  }
}

// ---------------------------------------------------------------------------
// SqliteD1Gateway (real node:sqlite backing github-ci D1Gateway /v2/pipeline)
// ---------------------------------------------------------------------------

function tursoArgToJs(arg) {
  if (!arg || arg.type === "null") return null;
  if (arg.type === "integer") return Number(arg.value);
  if (arg.type === "float") return Number(arg.value);
  return String(arg.value ?? "");
}

function jsToTursoArg(v) {
  if (v === null || v === undefined) return { type: "null" };
  if (typeof v === "number" || typeof v === "bigint") {
    return Number.isInteger(Number(v))
      ? { type: "integer", value: String(v) }
      : { type: "float", value: Number(v) };
  }
  return { type: "text", value: String(v) };
}

export class SqliteD1Gateway {
  constructor() {
    this.dbs = new Map();
    this.failNext = null;
  }

  getDb(name) {
    let db = this.dbs.get(name);
    if (!db) {
      db = new DatabaseSync(":memory:");
      if (name === "fleet-queue") {
        db.exec(`
          CREATE TABLE IF NOT EXISTS events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            worker_id TEXT NOT NULL,
            task_id TEXT,
            kind TEXT NOT NULL,
            detail TEXT NOT NULL,
            created_at TEXT NOT NULL
          );
          CREATE TABLE IF NOT EXISTS agent_repo_snapshots (
            repo TEXT PRIMARY KEY,
            default_branch TEXT,
            head_sha TEXT,
            fetched_at TEXT,
            fetch_source TEXT,
            updated_at TEXT
          );
          CREATE TABLE IF NOT EXISTS agent_watermarks (
            key TEXT PRIMARY KEY,
            value TEXT,
            updated_at TEXT
          );
          CREATE TABLE IF NOT EXISTS queue_tasks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            kind TEXT,
            key TEXT,
            payload TEXT,
            created_at TEXT
          );
        `);
      } else if (name === "fleet-platform") {
        db.exec(`
          CREATE TABLE IF NOT EXISTS ci_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            dedupe_key TEXT UNIQUE,
            repo TEXT,
            workflow_name TEXT,
            head_branch TEXT,
            head_sha TEXT,
            event TEXT,
            conclusion TEXT,
            status TEXT,
            run_id INTEGER,
            run_attempt INTEGER,
            started_at TEXT,
            completed_at TEXT,
            raw_payload TEXT,
            received_at TEXT DEFAULT (datetime('now'))
          );
        `);
      }
      this.dbs.set(name, db);
    }
    return db;
  }

  async pipeline(dbName, body) {
    if (this.failNext) {
      const msg = this.failNext;
      this.failNext = null;
      return { results: [{ type: "error", error: { message: msg } }] };
    }
    const db = this.getDb(dbName);
    const results = [];
    for (const req of body?.requests ?? []) {
      if (req.type === "close") {
        results.push({ type: "ok", response: { type: "close" } });
        continue;
      }
      if (req.type !== "execute") {
        results.push({ type: "error", error: { message: `unsupported request type: ${req.type}` } });
        continue;
      }
      const sql = req.stmt?.sql ?? "";
      const args = (req.stmt?.args ?? []).map(tursoArgToJs);
      try {
        const stmt = db.prepare(sql);
        const upper = sql.trimStart().toUpperCase();
        const isQuery =
          upper.startsWith("SELECT") ||
          upper.startsWith("PRAGMA") ||
          upper.startsWith("WITH") ||
          upper.includes("RETURNING ");
        if (isQuery) {
          const rows = stmt.all(...args);
          const cols = rows.length > 0 ? Object.keys(rows[0]) : [];
          const encoded = rows.map((r) => Object.values(r).map(jsToTursoArg));
          results.push({
            type: "ok",
            response: {
              type: "execute",
              result: { cols: cols.map((name) => ({ name })), rows: encoded },
            },
          });
        } else {
          const info = stmt.run(...args);
          results.push({
            type: "ok",
            response: {
              type: "execute",
              result: {
                cols: [],
                rows: [],
                affected_row_count: Number(info.changes ?? 0),
                last_insert_rowid: Number(info.lastInsertRowid ?? 0),
              },
            },
          });
        }
      } catch (err) {
        results.push({
          type: "error",
          error: { message: err instanceof Error ? err.message : String(err) },
        });
      }
    }
    return { results };
  }

  queryAll(dbName, sql, ...params) {
    return this.getDb(dbName).prepare(sql).all(...params).map((r) => ({ ...r }));
  }

  close() {
    for (const db of this.dbs.values()) db.close();
    this.dbs.clear();
  }
}

// ---------------------------------------------------------------------------
// Real RSA keypairs for Cloudflare Access JWT (mcpx) and GitHub App JWT (fleet-hosted)
// ---------------------------------------------------------------------------

export function generateRsaFixture(kid = "test-kid-1") {
  const { publicKey, privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  const pkcs8Der = privateKey.export({ type: "pkcs8", format: "der" });
  const jwk = publicKey.export({ format: "jwk" });
  const publicJwk = { ...jwk, kid, alg: "RS256", use: "sig" };

  function signJwt(payload, overrides = {}) {
    const header = { alg: "RS256", typ: "JWT", kid, ...overrides };
    const signingInput = `${b64url(JSON.stringify(header))}.${b64url(JSON.stringify(payload))}`;
    const sig = sign("RSA-SHA256", Buffer.from(signingInput), privateKey);
    return `${signingInput}.${b64url(sig)}`;
  }

  return {
    kid,
    privateKey,
    publicKey,
    pkcs8B64url: b64url(pkcs8Der),
    jwksJson: { keys: [publicJwk] },
    signJwt,
  };
}

export function makeAccessJwt(rsa, { aud, email = "drewrypope@gmail.com", teamDomain = "test-team.cloudflareaccess.com", expOffsetSec = 3600 } = {}) {
  const now = Math.floor(Date.now() / 1000);
  return rsa.signJwt({
    aud: Array.isArray(aud) ? aud : [aud],
    email,
    iss: `https://${teamDomain}`,
    sub: "owner-sub-001",
    iat: now - 5,
    exp: now + expOffsetSec,
  });
}

// ---------------------------------------------------------------------------
// Composable globalThis.fetch router
// ---------------------------------------------------------------------------

export function installFetchRouter(handlers) {
  const realFetch = globalThis.fetch;
  const calls = [];
  globalThis.fetch = async (input, init) => {
    const req = input instanceof Request ? input : new Request(String(input), init);
    const url = req.url;
    calls.push({ method: req.method, url });
    for (const h of handlers) {
      const res = await h(req, new URL(url));
      if (res !== undefined && res !== null) return res;
    }
    throw new Error(`Unhandled outbound fetch in E2E harness: ${req.method} ${url}`);
  };
  return {
    calls,
    restore() {
      globalThis.fetch = realFetch;
    },
  };
}

export function makeFleetHostedTenancy(tokens) {
  const service_tokens = tokens.map((t) => ({
    sha256: sha256Hex(t.token),
    binding_id: t.bindingId,
    routes: t.routes ?? ["mcp-tools"],
    active: t.active ?? true,
    ...(t.label ? { label: t.label } : {}),
  }));
  return JSON.stringify({
    subjects: [],
    service_tokens,
    group_memberships: [],
  });
}
