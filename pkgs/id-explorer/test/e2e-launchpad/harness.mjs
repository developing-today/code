import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync } from "node:fs";
import http from "node:http";
import { dirname, extname, join, normalize, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath, pathToFileURL } from "node:url";
import vm from "node:vm";

import { hasOverride } from "../../community/target.mjs";
import { Catalog } from "../../src/catalog.mjs";
import { runsPublicSchemaSql } from "../../src/runs.mjs";
import {
  atlasSearchResponse,
  semanticSearchResponse,
  storeResponse,
} from "../../src/store.mjs";
import { catalogDb } from "../catalog-db.mjs";
import { buildSyntheticRocWasmBytes } from "../roc-wasm-fixture.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
export const ID_EXPLORER_DIR = resolve(__dirname, "../..");
export const REPO_ROOT = resolve(ID_EXPLORER_DIR, "../..");
export const ID_ROOT = resolve(REPO_ROOT, "pkgs/id");
export const STORE_DIR = resolve(ID_EXPLORER_DIR, "store");
export const ROC_WEB_WASM_WEB_DIR = resolve(ID_ROOT, "examples/roc-web-wasm/web");
export const ORIGIN = "https://id.test";

export const SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
export const PROTO_KEYS = new Set([
  "__proto__",
  "constructor",
  "prototype",
  "toString",
  "valueOf",
  "hasOwnProperty",
]);

const MIME_TYPES = {
  ".html": "text/html; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".wasm": "application/wasm",
  ".webmanifest": "application/manifest+json; charset=utf-8",
  ".ftl": "text/plain; charset=utf-8",
  ".md": "text/markdown; charset=utf-8",
  ".txt": "text/plain; charset=utf-8",
};

const cleanupStacks = new WeakMap();

export function registerCleanup(t, fn) {
  if (!t || typeof t.after !== "function") {
    throw new TypeError("registerCleanup requires a node:test context with t.after");
  }
  let stack = cleanupStacks.get(t);
  if (!stack) {
    stack = [];
    cleanupStacks.set(t, stack);
    t.after(async () => {
      while (stack.length > 0) {
        const next = stack.pop();
        try {
          await next();
        } catch {
          // Best-effort cleanup so later cleanups still run.
        }
      }
    });
  }
  stack.push(fn);
}

export function createActors() {
  const mkId = (ch) => "u-" + ch.repeat(64);
  return {
    guest: { id: mkId("0"), guest: true, admin: false },
    alice: { id: mkId("a"), guest: false, admin: false },
    bob: { id: mkId("b"), guest: false, admin: false },
    carol: { id: mkId("c"), guest: false, admin: false },
    admin: { id: mkId("f"), guest: false, admin: true },
  };
}

export function normalizeSessionId(session) {
  const raw = String(session ?? "session-default").replace(/[^A-Za-z0-9_-]/g, "-");
  return raw.length >= 8 ? raw.slice(0, 64) : `sess-e2e-${raw}`;
}

export function makePing(id, actor, session, started, revision, shard = 1) {
  return {
    op: "ping",
    id,
    shard,
    owner: actor.id,
    lease: { session: normalizeSessionId(session), started, revision },
  };
}

export function makeLeave(id, actor, session, started, revision, shard = 1) {
  return {
    op: "leave",
    id,
    shard,
    owner: actor.id,
    lease: { session: normalizeSessionId(session), started, revision },
  };
}

export function createCatalogStorage(t) {
  const storage = catalogDb();
  if (t) registerCleanup(t, () => storage.close());
  return storage;
}

export function createD1Database(t, { initRunsPublic = true } = {}) {
  const sqlite = new DatabaseSync(":memory:");
  if (t) registerCleanup(t, () => sqlite.close());

  const makeStmt = (sql, boundArgs = []) => ({
    sql,
    boundArgs,
    bind(...args) {
      return makeStmt(sql, args);
    },
    async all() {
      const rows = sqlite.prepare(sql).all(...boundArgs);
      return { results: rows, success: true, meta: {} };
    },
    async first(colName) {
      const row = sqlite.prepare(sql).get(...boundArgs);
      if (row === undefined) return null;
      if (typeof colName === "string") return row[colName] ?? null;
      return row;
    },
    async run() {
      const info = sqlite.prepare(sql).run(...boundArgs);
      return {
        results: [],
        success: true,
        meta: { changes: info.changes ?? 0, last_row_id: info.lastInsertRowid ?? 0 },
      };
    },
    async raw() {
      const rows = sqlite.prepare(sql).all(...boundArgs);
      return rows.map((r) => Object.values(r));
    },
  });

  const d1 = {
    sqlite,
    prepare(sql) {
      return makeStmt(sql, []);
    },
    async batch(stmts) {
      const out = [];
      sqlite.exec("BEGIN");
      try {
        for (const s of stmts) {
          const trimmed = s.sql.trim().toUpperCase();
          if (trimmed.startsWith("SELECT") || trimmed.startsWith("WITH") || trimmed.startsWith("PRAGMA")) {
            out.push(await s.all());
          } else {
            out.push(await s.run());
          }
        }
        sqlite.exec("COMMIT");
      } catch (err) {
        sqlite.exec("ROLLBACK");
        throw err;
      }
      return out;
    },
    async exec(sql) {
      sqlite.exec(sql);
      return { count: 1, duration: 0 };
    },
    close() {
      sqlite.close();
    },
  };

  if (initRunsPublic) {
    for (const ddl of runsPublicSchemaSql) {
      sqlite.exec(ddl);
    }
  }
  return d1;
}

let runCounter = 0;
export function seedPublicRuns(d1, rows) {
  const insertSql = `
    INSERT INTO runs_public (
      run_id, owner, app_id, app_version, build_sha256, mode_root,
      world_id, cabinet_id, instance_id, seed, settings_hash,
      started_at, ended_at, status, frame_count, total_bytes,
      ticks, rounds, offline, next_tick_assisted, settings_changed,
      restarted, trust, replayed, score, metric, final_state_hash,
      graph_action_id, header_json, updated_at
    ) VALUES (
      ?, ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?,
      ?, ?, ?, ?, ?, ?,
      ?, ?, ?
    )
  `;
  const stmt = d1.sqlite.prepare(insertSql);
  const now = 1_700_000_000_000;
  for (const r of rows) {
    runCounter += 1;
    const status = r.status ?? "ended";
    const startedAt = r.started_at ?? now + runCounter * 1000;
    const endedAt = r.ended_at !== undefined ? r.ended_at : status === "ended" ? startedAt + 60_000 : null;
    stmt.run(
      r.run_id ?? `run-${runCounter}-${r.app_id ?? "app"}`,
      r.owner ?? "u-" + "a".repeat(64),
      r.app_id,
      r.app_version ?? "1.0.0",
      r.build_sha256 ?? "0".repeat(64),
      r.mode_root ?? "solo",
      r.world_id ?? null,
      r.cabinet_id ?? null,
      r.instance_id ?? null,
      r.seed ?? "42",
      r.settings_hash ?? "default",
      startedAt,
      endedAt,
      status,
      r.frame_count ?? 10,
      r.total_bytes ?? 512,
      r.ticks ?? 100,
      r.rounds ?? 1,
      r.offline ?? 0,
      r.next_tick_assisted ?? 0,
      r.settings_changed ?? 0,
      r.restarted ?? 0,
      r.trust ?? "verified",
      r.replayed ?? 1,
      r.score ?? 100,
      r.metric ?? "score",
      r.final_state_hash ?? "f".repeat(64),
      r.graph_action_id ?? null,
      r.header_json ?? "{}",
      r.updated_at ?? (endedAt ?? startedAt),
    );
  }
}

export function createR2Mock() {
  const objects = new Map();
  return {
    objects,
    async put(key, value, opts = {}) {
      let bytes;
      if (value instanceof Uint8Array) bytes = value;
      else if (value instanceof ArrayBuffer) bytes = new Uint8Array(value);
      else if (typeof value === "string") bytes = new TextEncoder().encode(value);
      else if (value && typeof value.getReader === "function") {
        const chunks = [];
        const reader = value.getReader();
        while (true) {
          const { done, value: chunk } = await reader.read();
          if (done) break;
          chunks.push(chunk);
        }
        const total = chunks.reduce((n, c) => n + c.byteLength, 0);
        bytes = new Uint8Array(total);
        let offset = 0;
        for (const c of chunks) {
          bytes.set(c, offset);
          offset += c.byteLength;
        }
      } else {
        bytes = new Uint8Array(0);
      }
      const sha256 = createHash("sha256").update(bytes).digest("hex");
      const record = {
        key,
        bytes,
        size: bytes.byteLength,
        etag: sha256,
        httpMetadata: opts.httpMetadata ?? {},
        customMetadata: opts.customMetadata ?? {},
      };
      objects.set(key, record);
      return record;
    },
    async get(key) {
      const rec = objects.get(key);
      if (!rec) return null;
      return {
        key: rec.key,
        size: rec.size,
        etag: rec.etag,
        body: rec.bytes.slice(),
        async arrayBuffer() {
          return rec.bytes.slice().buffer;
        },
        async text() {
          return new TextDecoder().decode(rec.bytes);
        },
        async json() {
          return JSON.parse(new TextDecoder().decode(rec.bytes));
        },
      };
    },
    async head(key) {
      const rec = objects.get(key);
      if (!rec) return null;
      return { key: rec.key, size: rec.size, etag: rec.etag };
    },
    async delete(keys) {
      const list = Array.isArray(keys) ? keys : [keys];
      for (const k of list) objects.delete(k);
    },
  };
}

function deterministicUnitVector(text, dims = 32) {
  const vec = new Array(dims).fill(0);
  const tokens = String(text ?? "")
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter(Boolean);
  if (tokens.length === 0) {
    vec[0] = 1;
    return vec;
  }
  for (const tok of tokens) {
    const digest = createHash("sha256").update(tok).digest();
    for (let i = 0; i < dims; i++) {
      vec[i] += (digest[i % digest.length] / 255) * 2 - 1;
    }
  }
  const norm = Math.hypot(...vec) || 1;
  return vec.map((v) => v / norm);
}

function inferEmbeddingDims(model, explicitDims) {
  if (explicitDims !== undefined) return explicitDims;
  const m = String(model ?? "").toLowerCase();
  if (/bge-small|minilm/.test(m)) return 384;
  if (/bge-base|arctic-embed-m/.test(m)) return 768;
  if (/bge-large|bge-m3/.test(m)) return 1024;
  return 32;
}

export function createFakeAi({ vectorsByText = {}, fail = false, dims } = {}) {
  const calls = [];
  return {
    calls,
    async run(model, input) {
      calls.push({ model, input });
      if (fail) {
        throw typeof fail === "string" ? new Error(fail) : new Error("Workers AI unavailable");
      }
      const effectiveDims = inferEmbeddingDims(model, dims);
      const raw = input?.text ?? input?.prompt ?? input ?? "";
      const texts = Array.isArray(raw) ? raw : [String(raw)];
      const data = texts.map((t) => {
        if (Object.hasOwn(vectorsByText, t)) return vectorsByText[t];
        const lower = String(t).toLowerCase();
        for (const [k, v] of Object.entries(vectorsByText)) {
          if (lower.includes(k.toLowerCase())) return v;
        }
        return deterministicUnitVector(t, effectiveDims);
      });
      return { shape: [data.length, data[0]?.length ?? effectiveDims], data };
    },
  };
}

export function createMockAssets(overrides = {}) {
  return {
    async fetch(req) {
      const url = typeof req === "string" ? new URL(req, ORIGIN) : new URL(req.url);
      if (Object.hasOwn(overrides, url.pathname)) {
        const entry = overrides[url.pathname];
        if (entry instanceof Response) return entry.clone();
        if (typeof entry === "function") return entry(url);
        return new Response(entry, { status: 200 });
      }
      return new Response(null, { status: 404 });
    },
  };
}

export function discoverAtlasRoutesFromSource() {
  const srcStore = readFileSync(join(ID_EXPLORER_DIR, "src/store.mjs"), "utf8");
  const srcPublic = readFileSync(join(ID_EXPLORER_DIR, "src/public.ts"), "utf8");
  const clientStore = readFileSync(join(STORE_DIR, "store.mjs"), "utf8");
  const searchPath = join(STORE_DIR, "search.mjs");
  const clientSearch = existsSync(searchPath) ? readFileSync(searchPath, "utf8") : "";
  const routeRe = /["'`](\/try\/store\/(?:api\/)?atlas[a-z0-9/_-]*)/gi;
  const found = new Set();
  for (const text of [srcStore, srcPublic, clientStore, clientSearch]) {
    for (const m of text.matchAll(routeRe)) {
      found.add(m[1]);
    }
  }
  const clientRoutes = new Set();
  for (const text of [clientStore, clientSearch]) {
    for (const m of text.matchAll(routeRe)) clientRoutes.add(m[1]);
  }
  const serverRoutes = new Set();
  for (const text of [srcStore, srcPublic]) {
    for (const m of text.matchAll(routeRe)) serverRoutes.add(m[1]);
  }
  return {
    all: [...found],
    client: [...clientRoutes],
    server: [...serverRoutes],
  };
}

function storeOptionsFromEnv(env, waitUntil) {
  return {
    ...env,
    graph: env?.graph !== undefined ? env.graph : (env?.GRAPH ?? null),
    waitUntil: typeof env?.waitUntil === "function" ? env.waitUntil : waitUntil,
  };
}

function dispatchStoreApi(req, storage, actor, assets, r2, effectiveEnv, ctx, vectorCache) {
  const pathname = new URL(req.url).pathname;
  if (pathname === "/try/store/api/semantic") {
    return semanticSearchResponse(req, effectiveEnv, { ctx, vectorCache });
  }
  if (pathname === "/try/store/api/atlas") {
    const atlasOpts =
      typeof effectiveEnv?.fetch === "function" ? { fetch: effectiveEnv.fetch } : {};
    return atlasSearchResponse(req, effectiveEnv, actor, atlasOpts);
  }
  return storeResponse(
    req,
    storage,
    actor,
    assets,
    r2,
    storeOptionsFromEnv(effectiveEnv, ctx?.waitUntil ?? effectiveEnv?.waitUntil),
  );
}

export function createStoreHarness(t, opts = {}) {
  const storage = opts.storage ?? createCatalogStorage(t);
  const d1 = opts.d1 !== undefined ? opts.d1 : opts.initD1 === false ? null : createD1Database(t);
  const r2 = opts.r2 !== undefined ? opts.r2 : createR2Mock();
  const assets = opts.assets ?? createMockAssets(opts.assetOverrides);
  const actors = createActors();
  const vectorCache = new Map();
  const waitUntilPromises = [];
  const waitUntil = (p) => {
    waitUntilPromises.push(Promise.resolve(p));
  };
  const defaultEnv = {
    GRAPH: d1,
    AI: opts.ai ?? undefined,
    ATLAS_DOOR_URL: opts.atlasDoorUrl ?? undefined,
    ATLAS_DOOR_TOKEN: opts.atlasDoorToken ?? undefined,
    fetch: opts.atlasFetch ?? undefined,
    waitUntil,
    ...(opts.env ?? {}),
  };

  async function request(pathAndQuery, { method = "GET", headers = {}, body, actor = actors.alice, origin = ORIGIN, env } = {}) {
    const reqUrl = pathAndQuery.startsWith("http") ? pathAndQuery : ORIGIN + pathAndQuery;
    const reqHeaders = new Headers(headers);
    if (method !== "GET" && method !== "HEAD") {
      if (!reqHeaders.has("origin") && origin !== null) reqHeaders.set("origin", origin);
      if (body !== undefined && !reqHeaders.has("content-type")) {
        reqHeaders.set("content-type", "application/json");
      }
    }
    const reqInit = { method, headers: reqHeaders };
    if (body !== undefined) {
      reqInit.body = typeof body === "string" ? body : JSON.stringify(body);
    }
    const req = new Request(reqUrl, reqInit);
    const effectiveEnv = env ? { ...defaultEnv, ...env } : defaultEnv;
    const ctx = { waitUntil };
    const atlasFetchFn = effectiveEnv.fetch;
    const atlasOrigin = effectiveEnv.ATLAS_DOOR_URL
      ? new URL(effectiveEnv.ATLAS_DOOR_URL).origin
      : null;
    const origFetch = globalThis.fetch;
    if (typeof atlasFetchFn === "function") {
      globalThis.fetch = async (input, init) => {
        const targetUrl =
          typeof input === "string"
            ? input
            : input instanceof URL
              ? input.href
              : input?.url;
        if (atlasOrigin && targetUrl) {
          try {
            if (new URL(targetUrl).origin === atlasOrigin) {
              return atlasFetchFn(input, init);
            }
          } catch {
            // fall through to offline block
          }
        }
        throw new TypeError(`Offline test harness blocked outbound fetch to ${targetUrl}`);
      };
    }
    try {
      return await dispatchStoreApi(req, storage, actor, assets, r2, effectiveEnv, ctx, vectorCache);
    } finally {
      if (typeof atlasFetchFn === "function") {
        globalThis.fetch = origFetch;
      }
    }
  }

  async function parseJson(res) {
    const text = await res.text();
    try {
      return JSON.parse(text);
    } catch {
      return { _raw: text };
    }
  }

  async function getCatalog(actor = actors.alice, query = "") {
    const suffix = query ? (query.startsWith("?") ? query : "?" + query) : "";
    const res = await request(`/try/store/api${suffix}`, { method: "GET", actor });
    return { status: res.status, headers: res.headers, body: await parseJson(res) };
  }

  async function postOp(opBody, actor = actors.alice, { origin = ORIGIN, headers = {}, env } = {}) {
    const res = await request("/try/store/api", {
      method: "POST",
      actor,
      origin,
      headers,
      body: opBody,
      env,
    });
    const contentType = res.headers.get("content-type") || "";
    if (contentType.includes("application/json")) {
      return { status: res.status, headers: res.headers, body: await parseJson(res) };
    }
    return { status: res.status, headers: res.headers, body: await res.arrayBuffer() };
  }

  async function getSemantic(q, { limit, actor = actors.alice, env, rawQuery } = {}) {
    let qs;
    if (rawQuery !== undefined) {
      qs = rawQuery;
    } else {
      const sp = new URLSearchParams();
      if (q !== undefined && q !== null) sp.set("q", String(q));
      if (limit !== undefined) sp.set("limit", String(limit));
      qs = sp.toString();
    }
    const path = qs ? `/try/store/api/semantic?${qs}` : "/try/store/api/semantic";
    const res = await request(path, { method: "GET", actor, env });
    return { status: res.status, headers: res.headers, body: await parseJson(res) };
  }

  async function probeAtlas(q, { actor = actors.alice, env, bodyExtra = {}, route } = {}) {
    const discovered = discoverAtlasRoutesFromSource();
    const targetRoute = route ?? discovered.server[0] ?? discovered.client[0] ?? "/try/store/api/atlas";
    // Try POST first (standard proxy), fall back to GET if 405
    let res = await request(targetRoute, {
      method: "POST",
      actor,
      env,
      body: { q, query: q, ...bodyExtra },
    });
    if (res.status === 405) {
      const sp = new URLSearchParams();
      if (q !== undefined && q !== null) sp.set("q", String(q));
      for (const [k, v] of Object.entries(bodyExtra)) {
        sp.set(k, String(v));
      }
      res = await request(`${targetRoute}?${sp.toString()}`, { method: "GET", actor, env });
    }
    return { route: targetRoute, status: res.status, headers: res.headers, body: await parseJson(res) };
  }

  async function publishApp(listingOverrides = {}, actor = actors.alice) {
    const listing = {
      kind: "app",
      namespace: actor.id,
      name: `Test App ${Math.random().toString(36).slice(2, 8)}`,
      description: "Test community listing for Launchpad E2E verification",
      platforms: ["Web"],
      version: "1.0.0",
      topology: "local",
      primaryGenre: "puzzle",
      ...listingOverrides,
    };
    return postOp(
      {
        op: "publish",
        listing,
        filename: "app.html",
        base64: Buffer.from("<!doctype html><title>test</title>").toString("base64"),
      },
      actor,
    );
  }

  async function flushWaitUntil() {
    while (waitUntilPromises.length > 0) {
      const batch = waitUntilPromises.splice(0);
      await Promise.allSettled(batch);
    }
  }

  return {
    storage,
    d1,
    r2,
    assets,
    actors,
    env: defaultEnv,
    request,
    getCatalog,
    postOp,
    getSemantic,
    probeAtlas,
    publishApp,
    flushWaitUntil,
  };
}

let cachedSeeds;
export function loadPackagedSeedListings() {
  if (cachedSeeds) return cachedSeeds;
  cachedSeeds = JSON.parse(readFileSync(join(ID_EXPLORER_DIR, "src/packaged.json"), "utf8"));
  return cachedSeeds;
}

export function loadAppMetadataJson() {
  return JSON.parse(readFileSync(join(ID_EXPLORER_DIR, "src/app-metadata.json"), "utf8"));
}

export function createDirectCatalog(t, seedListings) {
  const storage = createCatalogStorage(t);
  const seeds = seedListings ?? [
    {
      id: "chess",
      namespace: "id",
      name: "Chess",
      title: "Chess",
      description: "Classic board game",
      version: "1.0.0",
      platforms: ["Web"],
      topology: "local",
      shards: 1,
      primaryGenre: "board",
      genres: ["board", "strategy"],
    },
    {
      id: "trip-cost",
      namespace: "id",
      name: "Trip Cost",
      title: "Trip Cost",
      description: "Estimate road trip fuel cost",
      version: "1.0.0",
      platforms: ["Web"],
      topology: "local",
      shards: 1,
      primaryGenre: "calculator",
      genres: ["calculator"],
    },
    {
      id: "sokoban",
      namespace: "id",
      name: "Sokoban",
      title: "Sokoban",
      description: "Crate pushing puzzle game",
      version: "1.0.0",
      platforms: ["Web"],
      topology: "local",
      shards: 1,
      primaryGenre: "puzzle",
      genres: ["puzzle"],
    },
  ];
  const catalog = new Catalog(storage.sql, seeds);
  return {
    storage,
    catalog,
    write(actor, command, now) {
      return storage.transactionSync(() => catalog.write(actor, command, now));
    },
    read(actor, now) {
      return catalog.read(actor, now);
    },
    responseBody(actor, maxPackageBytes = 1048576, now) {
      return JSON.parse(catalog.responseBody(actor, maxPackageBytes, now));
    },
  };
}

const SEARCH_MODULE_PATH = resolve(STORE_DIR, "search.mjs");
let cachedSearchModule;

export async function loadSearchModule() {
  if (cachedSearchModule) return cachedSearchModule;
  assert.ok(
    existsSync(SEARCH_MODULE_PATH),
    `M3 search module missing at ${SEARCH_MODULE_PATH} (expected store/search.mjs exporting buildIndex, search, suggest, fuse)`,
  );
  const mod = await import(pathToFileURL(SEARCH_MODULE_PATH).href);
  for (const name of ["buildIndex", "search", "suggest", "fuse"]) {
    assert.equal(
      typeof mod[name],
      "function",
      `store/search.mjs must export function ${name}()`,
    );
  }
  cachedSearchModule = mod;
  return mod;
}

// ~25-line host runtime implementing the documented 6-command App.roc selection contract
// verified against pkgs/id/apps/launchpad/core/App.roc & store/store.mjs.
const LAUNCHPAD_RUNTIME_STUB = `
export class WebWasmApp {
  static async load(_url) {
    return new WebWasmApp();
  }
  constructor() {
    this._ids = [];
    this._selected = "";
    this._launching = "";
  }
  update(_seat, cmd) {
    this._launching = "";
    if (cmd === "clear") {
      this._ids = [];
      this._selected = "";
    } else if (cmd.startsWith("add\\t")) {
      const id = cmd.split("\\t")[1] || "";
      if (id && !this._ids.includes(id)) this._ids.push(id);
      if (!this._selected && id) this._selected = id;
    } else if (cmd.startsWith("select\\t")) {
      const id = cmd.split("\\t")[1] || "";
      if (this._ids.includes(id)) this._selected = id;
    } else if (cmd === "next" && this._ids.length) {
      const i = this._ids.indexOf(this._selected);
      this._selected = this._ids[(i + 1) % this._ids.length];
    } else if (cmd === "prev" && this._ids.length) {
      const i = this._ids.indexOf(this._selected);
      this._selected = this._ids[(i - 1 + this._ids.length) % this._ids.length];
    } else if (cmd === "launch") {
      this._launching = this._selected;
    }
  }
  snapshot() { return this._selected; }
  records() { return { launch: this._launching }; }
}
`;

const MINIMAL_WASM_HEADER = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
const SYNTHETIC_APP_WASM = Buffer.from(buildSyntheticRocWasmBytes());
const SYNTHETIC_APP_WASM_SHA256 = createHash("sha256").update(SYNTHETIC_APP_WASM).digest("hex");

let cachedPlayerCatalogJson;
function getPlayerCatalogJson() {
  if (cachedPlayerCatalogJson) return cachedPlayerCatalogJson;
  const entries = JSON.parse(readFileSync(join(ID_EXPLORER_DIR, "src/packaged.json"), "utf8"))
    .filter((x) => !x.service)
    .map((x) => ({ ...x, wasmSha256: SYNTHETIC_APP_WASM_SHA256 }));
  cachedPlayerCatalogJson = JSON.stringify(entries);
  return cachedPlayerCatalogJson;
}

const ROC_PLAYER_VIRTUAL_FILES = new Set([
  "renderer.mjs",
  "runtime.mjs",
  "live-session.mjs",
  "run-replay.mjs",
  "midway.mjs",
  "styles.css",
]);

function safeDiskPath(baseDir, relPath) {
  const cleaned = normalize(relPath).replace(/^(\.\.(\/|\\|$))+/, "");
  const full = resolve(baseDir, cleaned);
  if (!full.startsWith(baseDir)) return null;
  if (!existsSync(full)) return null;
  const st = statSync(full);
  if (st.isDirectory()) {
    const idx = join(full, "index.html");
    return existsSync(idx) ? idx : null;
  }
  return full;
}

const STATIC_ASSET_EXT_RE = /\.(?:m?js|css|html|svg|png|wasm|json|webmanifest|ftl|md|txt)$/i;
const AUX_API_PREFIXES = [
  "/try/graph/api",
  "/try/player/progress",
  "/try/community/profiles",
  "/try/community/circles",
  "/try/runs",
  "/try/league/api",
  "/try/store/saves",
];
const ATLAS_PATH_RE = /^\/try\/store\/(?:api\/)?atlas(?:\/|-|$)/;
const HAVEN_PORT_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="480" viewBox="0 0 1000 480"></svg>';
const RIVER_MJS_PATH = join(ID_ROOT, "examples/roc-kit-live/web/river.mjs");

export async function startLaunchpadServer(t, opts = {}) {
  const storage = opts.storage ?? createCatalogStorage(t);
  const d1 = opts.d1 !== undefined ? opts.d1 : createD1Database(t);
  const r2 = opts.r2 ?? createR2Mock();
  const assets = opts.assets ?? createMockAssets(opts.assetOverrides);
  const actors = createActors();
  const vectorCache = new Map();
  const waitUntilPromises = [];
  const waitUntil = (p) => {
    waitUntilPromises.push(Promise.resolve(p));
  };

  let currentActor = opts.actor ?? actors.alice;
  let currentEnv = {
    GRAPH: d1,
    AI: opts.ai ?? undefined,
    ATLAS_DOOR_URL: opts.atlasDoorUrl ?? undefined,
    ATLAS_DOOR_TOKEN: opts.atlasDoorToken ?? undefined,
    fetch: opts.atlasFetch ?? undefined,
    waitUntil,
    ...(opts.env ?? {}),
  };
  let apiOverride = opts.apiOverride ?? null;
  let atlasOverride = opts.atlasOverride ?? null;
  let semanticOverride = opts.semanticOverride ?? null;

  const requests = [];

  async function readBody(req) {
    const chunks = [];
    for await (const c of req) chunks.push(c);
    return Buffer.concat(chunks);
  }

  const server = http.createServer(async (req, res) => {
    try {
      const host = req.headers.host || "127.0.0.1";
      const url = new URL(req.url || "/", `http://${host}`);
      const pathname = url.pathname;

      // Record API and Atlas calls for opaque-box verification.
      const isAtlasPath = ATLAS_PATH_RE.test(pathname);
      const isApiCall =
        pathname === "/try/store/api" ||
        pathname.startsWith("/try/store/api/") ||
        isAtlasPath;

      if (isApiCall) {
        const rawBuf = req.method === "GET" || req.method === "HEAD" ? null : await readBody(req);
        let parsedBody = null;
        if (rawBuf && rawBuf.length > 0) {
          try {
            parsedBody = JSON.parse(rawBuf.toString("utf8"));
          } catch {
            parsedBody = rawBuf.toString("utf8");
          }
        }
        const entry = {
          method: req.method,
          pathname,
          search: url.search,
          headers: { ...req.headers },
          body: parsedBody,
          actor: currentActor,
        };
        requests.push(entry);

        if (pathname === "/try/store/api/semantic" && semanticOverride) {
          const overrideRes = await semanticOverride(url, entry);
          if (overrideRes) {
            const payload = await overrideRes.arrayBuffer();
            res.writeHead(overrideRes.status, Object.fromEntries(overrideRes.headers.entries()));
            res.end(Buffer.from(payload));
            return;
          }
        }
        if (isAtlasPath && atlasOverride) {
          const overrideRes = await atlasOverride(url, entry);
          if (overrideRes) {
            const payload = await overrideRes.arrayBuffer();
            res.writeHead(overrideRes.status, Object.fromEntries(overrideRes.headers.entries()));
            res.end(Buffer.from(payload));
            return;
          }
        }
        if (apiOverride) {
          const overrideRes = await apiOverride(url, entry);
          if (overrideRes) {
            const payload = await overrideRes.arrayBuffer();
            res.writeHead(overrideRes.status, Object.fromEntries(overrideRes.headers.entries()));
            res.end(Buffer.from(payload));
            return;
          }
        }

        const reqHeaders = new Headers();
        for (const [k, v] of Object.entries(req.headers)) {
          if (Array.isArray(v)) reqHeaders.set(k, v.join(", "));
          else if (v !== undefined) reqHeaders.set(k, v);
        }
        if (req.method !== "GET" && req.method !== "HEAD" && !reqHeaders.has("origin")) {
          reqHeaders.set("origin", url.origin);
        }
        const webReq = new Request(url.href, {
          method: req.method,
          headers: reqHeaders,
          body: rawBuf && rawBuf.length > 0 ? rawBuf : undefined,
        });
        const webRes = await dispatchStoreApi(
          webReq,
          storage,
          currentActor,
          assets,
          r2,
          currentEnv,
          { waitUntil },
          vectorCache,
        );
        const buf = Buffer.from(await webRes.arrayBuffer());
        res.writeHead(webRes.status, Object.fromEntries(webRes.headers.entries()));
        res.end(buf);
        return;
      }

      // Clean offline stubs for auxiliary platform API endpoints (never hijacking static assets).
      if (!STATIC_ASSET_EXT_RE.test(pathname)) {
        if (pathname === "/try/store/auth" || pathname.startsWith("/try/store/auth/")) {
          res.writeHead(200, { "content-type": "application/json" });
          res.end(JSON.stringify({ ok: true, guest: Boolean(currentActor.guest), actor: currentActor }));
          return;
        }
        if (pathname === "/try/player/profile") {
          if (req.method !== "GET") {
            res.writeHead(405, { "cache-control": "no-store" });
            res.end();
            return;
          }
          res.writeHead(200, {
            "content-type": "application/json",
            "cache-control": "private, no-store",
          });
          res.end(JSON.stringify({ id: currentActor?.guest ? null : (currentActor?.id ?? null) }));
          return;
        }
        const isAuxApi = AUX_API_PREFIXES.some(
          (p) => pathname === p || pathname.startsWith(p + "/"),
        );
        if (isAuxApi) {
          res.writeHead(200, { "content-type": "application/json" });
          res.end(JSON.stringify({ ok: true, items: [], runs: [], profiles: {}, circles: [] }));
          return;
        }
      }

      // Virtualized build-time store/player/showcase assets (zero baseline 404 console noise).
      if (pathname === "/private/mail-panel.js") {
        res.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
        res.end("/* virtualized mail-panel.js */\n");
        return;
      }
      if (pathname === "/try/store/runtime.mjs") {
        res.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
        res.end(LAUNCHPAD_RUNTIME_STUB);
        return;
      }
      if (pathname === "/try/store/launchpad.wasm") {
        res.writeHead(200, { "content-type": "application/wasm" });
        res.end(MINIMAL_WASM_HEADER);
        return;
      }
      if (pathname === "/try/player/catalog.json") {
        res.writeHead(200, { "content-type": "application/json; charset=utf-8" });
        res.end(getPlayerCatalogJson());
        return;
      }
      if (pathname === "/try/player/club/openings.mjs") {
        res.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
        res.end("export const scenes = {}; export default {};");
        return;
      }
      if (pathname === "/try/live/river.mjs") {
        res.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
        res.end(
          existsSync(RIVER_MJS_PATH)
            ? readFileSync(RIVER_MJS_PATH)
            : "export function draw() {}",
        );
        return;
      }
      if (/^\/try\/haven\/port-\d+\.svg$/.test(pathname)) {
        res.writeHead(200, { "content-type": "image/svg+xml" });
        res.end(HAVEN_PORT_SVG);
        return;
      }
      if (pathname.startsWith("/try/player/apps/") && pathname.endsWith(".wasm")) {
        res.writeHead(200, { "content-type": "application/wasm" });
        res.end(SYNTHETIC_APP_WASM);
        return;
      }
      if (pathname === "/try/super/cabinet-host.html") {
        const appParam = url.searchParams.get("app") || "sokoban";
        const safeApp = /^[a-z0-9-]+$/.test(appParam) ? appParam : "sokoban";
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(
          `<!doctype html><html><head><meta charset="utf-8"><title>Super Cabinet Host</title></head><body>` +
            `<iframe id="cabinet-frame" src="/try/player/?app=${safeApp}&cabinet=1&return=super" width="640" height="480"></iframe>` +
            `</body></html>`,
        );
        return;
      }

      // Virtualized roc-web-wasm player support files
      if (pathname.startsWith("/try/player/")) {
        const sub = pathname.slice("/try/player/".length);
        if (ROC_PLAYER_VIRTUAL_FILES.has(sub)) {
          const filePath = join(ROC_WEB_WASM_WEB_DIR, sub);
          if (existsSync(filePath)) {
            res.writeHead(200, { "content-type": MIME_TYPES[extname(filePath)] || "application/octet-stream" });
            res.end(readFileSync(filePath));
            return;
          }
        }
        if (sub === "replay-graph.mjs" || sub === "replay-inspect.mjs") {
          res.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
          res.end("export function inspect(){ return null; } export default {};");
          return;
        }
      }

      // Static repo files under /try/<area>/...
      if (pathname.startsWith("/try/")) {
        const rel = pathname.slice("/try/".length);
        const mapped = rel === "" ? "starter/index.html" : rel;
        const disk = safeDiskPath(ID_EXPLORER_DIR, mapped);
        if (disk) {
          const mime = MIME_TYPES[extname(disk).toLowerCase()] || "application/octet-stream";
          let payload = readFileSync(disk);
          if (
            (pathname === "/try/player/" || pathname === "/try/player/index.html") &&
            !hasOverride(url.searchParams)
          ) {
            payload = Buffer.from(
              payload.toString("utf8").replace("<body>", '<body data-launchpad data-league="1">'),
              "utf8",
            );
          }
          res.writeHead(200, { "content-type": mime });
          res.end(payload);
          return;
        }
      }

      // Fallback 200 empty icon for missing optional screenshots/favicons in tests
      if (pathname === "/favicon.ico") {
        res.writeHead(204);
        res.end();
        return;
      }

      res.writeHead(404, { "content-type": "text/plain; charset=utf-8" });
      res.end("Not found: " + pathname);
    } catch (err) {
      res.writeHead(500, { "content-type": "application/json" });
      res.end(JSON.stringify({ error: err.message }));
    }
  });

  await new Promise((resolveListen, rejectListen) => {
    server.once("error", rejectListen);
    server.listen(0, "127.0.0.1", resolveListen);
  });

  const addr = server.address();
  const baseUrl = `http://127.0.0.1:${addr.port}`;

  const close = () =>
    new Promise((resolveClose) => {
      server.close(() => resolveClose());
      if (typeof server.closeAllConnections === "function") {
        server.closeAllConnections();
      }
    });

  if (t) registerCleanup(t, close);

  async function flushWaitUntil() {
    while (waitUntilPromises.length > 0) {
      const batch = waitUntilPromises.splice(0);
      await Promise.allSettled(batch);
    }
  }

  return {
    baseUrl,
    port: addr.port,
    storage,
    d1,
    r2,
    actors,
    requests,
    clearRequests() {
      requests.length = 0;
    },
    setActor(actor) {
      currentActor = actor;
    },
    setEnv(partial) {
      currentEnv = { ...currentEnv, ...partial };
    },
    setApiOverride(fn) {
      apiOverride = fn;
    },
    setAtlasOverride(fn) {
      atlasOverride = fn;
    },
    setSemanticOverride(fn) {
      semanticOverride = fn;
    },
    async getCatalog(actor = currentActor) {
      const req = new Request(`${baseUrl}/try/store/api`, { method: "GET" });
      const webRes = await storeResponse(
        req,
        storage,
        actor,
        assets,
        r2,
        storeOptionsFromEnv(currentEnv, waitUntil),
      );
      return { status: webRes.status, body: await webRes.json() };
    },
    async postOp(opBody, actor = currentActor) {
      const req = new Request(`${baseUrl}/try/store/api`, {
        method: "POST",
        headers: { origin: baseUrl, "content-type": "application/json" },
        body: JSON.stringify(opBody),
      });
      const webRes = await storeResponse(
        req,
        storage,
        actor,
        assets,
        r2,
        storeOptionsFromEnv(currentEnv, waitUntil),
      );
      return { status: webRes.status, body: await webRes.json() };
    },
    flushWaitUntil,
    close,
  };
}

let cachedPlaywright;
const PY_PLAYWRIGHT_DRIVER =
  "/opt/pyenv/versions/3.12.16/lib/python3.12/site-packages/playwright/driver/package/index.mjs";

export async function loadPlaywright() {
  if (cachedPlaywright) return cachedPlaywright;
  const candidates = [];
  if (process.env.PLAYWRIGHT_CORE) {
    candidates.push(pathToFileURL(resolve(process.env.PLAYWRIGHT_CORE)).href);
  }
  candidates.push("playwright-core", "playwright");
  if (existsSync(PY_PLAYWRIGHT_DRIVER)) {
    candidates.push(pathToFileURL(PY_PLAYWRIGHT_DRIVER).href);
  }
  let lastErr;
  for (const spec of candidates) {
    try {
      const mod = await import(spec);
      const pw = mod.chromium ? mod : mod.default?.chromium ? mod.default : null;
      if (pw?.chromium) {
        cachedPlaywright = pw;
        return pw;
      }
    } catch (err) {
      lastErr = err;
    }
  }
  throw new Error(
    `Playwright unavailable in all 4 resolution tiers (last error: ${lastErr?.message ?? "none"})`,
  );
}

export async function launchSharedBrowser() {
  const pw = await loadPlaywright();
  const executablePath = existsSync("/usr/bin/google-chrome") ? "/usr/bin/google-chrome" : undefined;
  return pw.chromium.launch({
    headless: true,
    executablePath,
    args: ["--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage"],
  });
}

export async function closeSharedBrowser(browser) {
  if (!browser) return;
  try {
    await Promise.race([
      browser.close(),
      new Promise((resolveTimeout) => setTimeout(resolveTimeout, 4000)),
    ]);
  } catch {
    // Best-effort shutdown.
  }
}

export async function openPage(t, browser, server, opts = {}) {
  const context = await browser.newContext({
    viewport: opts.viewport ?? { width: 1280, height: 900 },
    serviceWorkers: "block",
  });
  const page = await context.newPage();
  const pageErrors = [];
  const consoleErrors = [];
  const externalRequests = [];

  page.on("pageerror", (err) => pageErrors.push(err.message || String(err)));
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });

  const allowedOrigin = new URL(server.baseUrl).origin;
  await page.route("**/*", (route) => {
    const reqUrl = route.request().url();
    if (reqUrl.startsWith("data:") || reqUrl.startsWith("blob:") || reqUrl.startsWith("about:")) {
      return route.continue();
    }
    try {
      const parsed = new URL(reqUrl);
      if (parsed.origin === allowedOrigin) {
        return route.continue();
      }
    } catch {
      // fall through to abort
    }
    externalRequests.push(reqUrl);
    return route.abort("blockedbyclient");
  });

  if (t) {
    registerCleanup(t, async () => {
      await context.close();
    });
  }

  if (opts.path) {
    const targetUrl = opts.path.startsWith("http") ? opts.path : server.baseUrl + opts.path;
    await page.goto(targetUrl, { waitUntil: opts.waitUntil ?? "domcontentloaded" });
    if (opts.path.startsWith("/try/super/cabinet-host.html")) {
      await page
        .waitForFunction(
          () => document.querySelector("#cabinet-frame")?.contentDocument?.body?.dataset?.state === "ready",
          undefined,
          { timeout: 10_000 },
        )
        .catch(() => {});
    }
  }

  return {
    context,
    page,
    pageErrors,
    consoleErrors,
    externalRequests,
    assertNoExternalRequests() {
      assert.deepEqual(
        externalRequests,
        [],
        `Zero-external-network violated: ${externalRequests.join(", ")}`,
      );
    },
    assertNoPageErrors() {
      assert.deepEqual(pageErrors, [], `Unexpected pageerror(s): ${pageErrors.join(" | ")}`);
      const moduleErrors = consoleErrors.filter((msg) => /Failed to load module script/i.test(msg));
      assert.deepEqual(
        moduleErrors,
        [],
        `Unexpected module load console error(s): ${moduleErrors.join(" | ")}`,
      );
    },
  };
}

export async function waitForStoreReady(page, timeoutOrOpts = 15_000) {
  const opts =
    typeof timeoutOrOpts === "number"
      ? { timeout: timeoutOrOpts, allowEmpty: false }
      : { timeout: 15_000, allowEmpty: false, ...timeoutOrOpts };
  await page.waitForFunction(
    (allowEmpty) => {
      const notice = document.querySelector("#notice");
      const allApps = document.querySelector("#all-apps");
      const cards = document.querySelector("#cards");
      return Boolean(
        allApps &&
          !allApps.disabled &&
          cards &&
          (allowEmpty || cards.children.length > 0) &&
          (!notice || !/opening the store/i.test(notice.textContent || "")),
      );
    },
    opts.allowEmpty,
    { timeout: opts.timeout },
  );
}

export async function inspectVisibleStatsStrip(page) {
  return page.evaluate(() => {
    const detail = document.querySelector("#detail");
    if (!detail) {
      return { found: false, text: "", rect: null, height: 0, insideCollapsedDetails: null };
    }
    const isHidden = (el, stopAt) => {
      for (let cur = el; cur && cur !== stopAt; cur = cur.parentElement) {
        if (cur.hidden) return true;
        const style = getComputedStyle(cur);
        if (style.display === "none" || style.visibility === "hidden") return true;
      }
      return false;
    };
    const visibleTokenText = (root) => {
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      const parts = [];
      let node;
      while ((node = walker.nextNode())) {
        const p = node.parentElement;
        if (!p || p.closest("details:not([open])") || isHidden(p, root.parentElement)) continue;
        const chunk = (node.textContent || "").replace(/\s+/g, " ").trim();
        if (chunk) parts.push(chunk);
      }
      return parts.join(" ");
    };
    const candidates = [];
    for (const el of detail.querySelectorAll(
      "dl, ul, ol, div, section, aside, p, table, header, figure",
    )) {
      if (el.closest("details:not([open])")) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      const txt = visibleTokenText(el);
      // Compact stats container (not the entire article prose) containing numeric stats & labels.
      if (txt.length === 0 || txt.length > 600) continue;
      const hasOpens = /\bopens?\b/i.test(txt);
      const hasUsers = /\b(users?|players?)\b/i.test(txt);
      const hasHours = /\b(hours?|hrs?|play\s*time|played)\b|\d+(?:\.\d+)?\s*h\b/i.test(txt);
      const hasReplays = /\breplays?\b/i.test(txt);
      const hasDigit = /\d/.test(txt);
      if (hasDigit && [hasOpens, hasUsers, hasHours, hasReplays].filter(Boolean).length >= 3) {
        candidates.push({ el, txt });
      }
    }
    const best = candidates.sort((a, b) => a.txt.length - b.txt.length)[0];
    const rect = best ? best.el.getBoundingClientRect().toJSON() : null;
    return {
      found: Boolean(best),
      text: best ? best.txt : "",
      rect,
      height: rect ? rect.height : 0,
      insideCollapsedDetails: best ? Boolean(best.el.closest("details:not([open])")) : null,
    };
  });
}

export async function readVisiblePopupText(page) {
  return page.evaluate(() => {
    const input = document.querySelector("#search");
    const controlsId = input?.getAttribute("aria-controls");
    const popup =
      (controlsId ? document.getElementById(controlsId) : null) ||
      document.querySelector('[role="listbox"]');
    if (!popup) return "";
    const isHidden = (el, stopAt) => {
      for (let cur = el; cur && cur !== stopAt; cur = cur.parentElement) {
        if (cur.hidden) return true;
        if (cur.matches && cur.matches("details:not([open])")) return true;
        const style = getComputedStyle(cur);
        if (style.display === "none" || style.visibility === "hidden") return true;
      }
      return false;
    };
    if (isHidden(popup, null)) return "";
    const walker = document.createTreeWalker(popup, NodeFilter.SHOW_TEXT);
    const parts = [];
    let node;
    while ((node = walker.nextNode())) {
      const p = node.parentElement;
      if (!p || isHidden(p, popup)) continue;
      const chunk = (node.textContent || "").replace(/\s+/g, " ").trim();
      if (chunk) parts.push(chunk);
    }
    return parts.join(" ");
  });
}

function makeBasicResponse(body, init = { status: 200 }) {
  const res = new Response(body, init);
  Object.defineProperty(res, "type", { value: "basic", configurable: true });
  const origClone = res.clone.bind(res);
  res.clone = () => {
    const cloned = origClone();
    Object.defineProperty(cloned, "type", { value: "basic", configurable: true });
    return cloned;
  };
  return res;
}

export function runServiceWorkerInVm({ online: initialOnline = true, swCode: customSwCode } = {}) {
  let isOnline = initialOnline;
  const swCode = customSwCode ?? readFileSync(join(STORE_DIR, "sw.js"), "utf8");
  const verMatch = swCode.match(/SHELL_CACHE\s*=\s*["'](id-launchpad-shell-v(\d+))["']/);
  const shellCacheName = verMatch?.[1] ?? "id-launchpad-shell-v10";
  const shellVersion = Number(verMatch?.[2] ?? 0);

  const listeners = new Map();
  const stores = new Map();
  const ensure = (name) => {
    if (!stores.has(name)) stores.set(name, new Map());
    return stores.get(name);
  };
  const caches = {
    async open(name) {
      const m = ensure(name);
      return {
        async add(req) {
          const url = typeof req === "string" ? req : req.url;
          m.set(new URL(url, "https://launchpad.test").href, makeBasicResponse("cached:" + url, { status: 200 }));
        },
        async addAll(list) {
          for (const item of list) await this.add(item);
        },
        async match(req) {
          const raw = typeof req === "string" ? req : req.url;
          return m.get(new URL(raw, "https://launchpad.test").href) ?? m.get(raw) ?? undefined;
        },
        async put(req, res) {
          const raw = typeof req === "string" ? req : req.url;
          m.set(new URL(raw, "https://launchpad.test").href, res);
        },
      };
    },
    async match(req, opts) {
      const raw = typeof req === "string" ? req : req.url;
      const href = new URL(raw, "https://launchpad.test").href;
      if (opts?.cacheName) return stores.get(opts.cacheName)?.get(href);
      for (const m of stores.values()) {
        if (m.has(href)) return m.get(href);
      }
      return undefined;
    },
    async keys() {
      return [...stores.keys()];
    },
    async delete(k) {
      return stores.delete(k);
    },
  };

  const mockFetch = async (req) => {
    const url = typeof req === "string" ? req : req.url;
    if (!isOnline) throw new TypeError("Offline");
    return makeBasicResponse("live:" + url, { status: 200 });
  };

  const self = {
    location: { origin: "https://launchpad.test" },
    addEventListener: (type, fn) => listeners.set(type, fn),
    skipWaiting: () => Promise.resolve(),
    clients: { claim: () => Promise.resolve() },
  };

  vm.runInNewContext(swCode, {
    self,
    caches,
    fetch: mockFetch,
    URL,
    Request,
    Response,
    Headers,
    Promise,
    Set,
    Number,
  });

  return {
    swCode,
    shellCacheName,
    shellVersion,
    listeners,
    stores,
    setOnline(val) {
      isOnline = Boolean(val);
    },
  };
}
