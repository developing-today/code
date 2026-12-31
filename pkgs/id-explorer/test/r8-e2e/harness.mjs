// Shared opaque-box E2E test harness for Round 8 (all 19 findings + 17 Pass-1 items).
// Zero external network calls, zero side effects on import, clean-room binary builders
// derived strictly from public hardware and WebAssembly 1.0 MVP specifications.

import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign as cryptoSign, verify as cryptoVerify } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath, pathToFileURL } from "node:url";

export * from "../r6-e2e/harness.mjs";
export { catalogDb } from "../catalog-db.mjs";

// ---------------------------------------------------------------------------
// 1. Path Constants (Resolved relative to this worktree via import.meta.url)
// ---------------------------------------------------------------------------

const HERE = dirname(fileURLToPath(import.meta.url));
export const ID_EXPLORER_DIR = resolve(HERE, "../..");
export const WT_ROOT = resolve(ID_EXPLORER_DIR, "../..");
export const ID_DIR = resolve(WT_ROOT, "pkgs/id");
export const DOC_ROC_DIR = resolve(WT_ROOT, "doc/roc-arcade-program");
export const WORKFLOWS_DIR = resolve(WT_ROOT, ".github/workflows");

// ---------------------------------------------------------------------------
// 2. Dynamic Contract Module & Artifact Readers (Clean RED Failures)
// ---------------------------------------------------------------------------

/**
 * Dynamically imports a module relative to `pkgs/id-explorer/`.
 * Fails cleanly with an informative AssertionError if the file does not yet
 * exist (e.g. on base 19fb77cc32) or if any required export is missing.
 */
export async function requireModule(relFromIdExplorer, requiredExports = []) {
  const abs = resolve(ID_EXPLORER_DIR, relFromIdExplorer);
  if (!existsSync(abs)) {
    assert.fail(
      `Missing R8 contract module: pkgs/id-explorer/${relFromIdExplorer} (expected at ${abs})`,
    );
  }
  let mod;
  try {
    mod = await import(pathToFileURL(abs).href);
  } catch (err) {
    assert.fail(
      `Failed to import R8 contract module pkgs/id-explorer/${relFromIdExplorer}: ${err?.message || err}`,
    );
  }
  for (const exportName of requiredExports) {
    if (!(exportName in mod) || mod[exportName] === undefined) {
      assert.fail(
        `Missing required export "${exportName}" in pkgs/id-explorer/${relFromIdExplorer}. ` +
          `Available exports: [${Object.keys(mod).sort().join(", ")}]`,
      );
    }
  }
  return mod;
}

/**
 * Verifies a required repository file exists relative to `WT_ROOT` and returns
 * its absolute path, or fails cleanly with an informative AssertionError.
 */
export function requireFile(relFromRepoRoot) {
  const abs = resolve(WT_ROOT, relFromRepoRoot);
  if (!existsSync(abs)) {
    assert.fail(`Missing required R8 artifact: ${relFromRepoRoot} (expected at ${abs})`);
  }
  return abs;
}

/**
 * Reads a UTF-8 text file relative to `WT_ROOT`, failing cleanly if missing.
 */
export function readRepoText(relFromRepoRoot) {
  const abs = requireFile(relFromRepoRoot);
  return readFileSync(abs, "utf8");
}

/**
 * Reads and parses a JSON file relative to `WT_ROOT`, failing cleanly if
 * missing or malformed.
 */
export function readRepoJson(relFromRepoRoot) {
  const raw = readRepoText(relFromRepoRoot);
  try {
    return JSON.parse(raw);
  } catch (err) {
    assert.fail(`Invalid JSON in ${relFromRepoRoot}: ${err?.message || err}`);
  }
}

// ---------------------------------------------------------------------------
// 3. Commit-SHA GitHub & Vendor URL Validators
// ---------------------------------------------------------------------------

const LOWER_SHA40_RE = /^[0-9a-f]{40}$/;
const GITHUB_SEGMENT_RE = /^[A-Za-z0-9._-]+$/;

function parsePinnedGitHubUrl(url, expectedKind) {
  if (typeof url !== "string" || !url.startsWith("https://github.com/")) return null;
  let parsed;
  try {
    parsed = new URL(url);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:" || parsed.hostname !== "github.com") return null;
  if (parsed.username || parsed.password || parsed.search || parsed.hash) return null;

  const parts = parsed.pathname.split("/").filter((s) => s.length > 0);
  // Minimum: /<owner>/<repo>/(tree|blob)/<40-hex-sha>
  if (parts.length < 4) return null;
  const [owner, repo, kind, sha, ...rest] = parts;
  if (!GITHUB_SEGMENT_RE.test(owner) || !GITHUB_SEGMENT_RE.test(repo)) return null;
  if (owner === "." || owner === ".." || repo === "." || repo === "..") return null;
  if (expectedKind === "tree" && kind !== "tree") return null;
  if (expectedKind === "blob" && kind !== "blob") return null;
  if (expectedKind === "tree|blob" && kind !== "tree" && kind !== "blob") return null;
  if (!LOWER_SHA40_RE.test(sha)) return null;
  if (kind === "blob" && rest.length === 0) return null;
  for (const seg of rest) {
    let decoded;
    try {
      decoded = decodeURIComponent(seg);
    } catch {
      return null;
    }
    if (decoded === "." || decoded === ".." || decoded.includes("/") || decoded.includes("\\")) {
      return null;
    }
  }
  return { owner, repo, kind, sha, subpath: rest.join("/") };
}

/**
 * Validates `https://github.com/<owner>/<repo>/tree/<40-hex-sha>(/<subpath>)?`.
 * Rejects branch/tag names (e.g. `/tree/main`), uppercase/short SHAs, and query strings.
 */
export function isCommitPinnedGitHubTreeUrl(url, expectedSha) {
  const info = parsePinnedGitHubUrl(url, "tree");
  if (!info) return false;
  if (expectedSha !== undefined && expectedSha !== null) {
    if (typeof expectedSha !== "string" || !LOWER_SHA40_RE.test(expectedSha)) return false;
    return info.sha === expectedSha;
  }
  return true;
}

/**
 * Validates `https://github.com/<owner>/<repo>/blob/<40-hex-sha>/<non-empty-path>`.
 * Rejects branch/tag refs and empty paths.
 */
export function isCommitPinnedGitHubBlobUrl(url, expectedSha) {
  const info = parsePinnedGitHubUrl(url, "blob");
  if (!info) return false;
  if (expectedSha !== undefined && expectedSha !== null) {
    if (typeof expectedSha !== "string" || !LOWER_SHA40_RE.test(expectedSha)) return false;
    return info.sha === expectedSha;
  }
  return true;
}

/**
 * Validates `https://github.com/developing-today-vendored/<repo>/(tree|blob)/<40-hex-sha>(/<subpath>)?`.
 */
export function isCommitPinnedVendorUrl(url, expectedSha) {
  const info = parsePinnedGitHubUrl(url, "tree|blob");
  if (!info || info.owner !== "developing-today-vendored") return false;
  if (expectedSha !== undefined && expectedSha !== null) {
    if (typeof expectedSha !== "string" || !LOWER_SHA40_RE.test(expectedSha)) return false;
    return info.sha === expectedSha;
  }
  return true;
}

// ---------------------------------------------------------------------------
// 4. Mock Cloudflare Bindings (R2, D1, DO Storage, Ed25519 Keypair)
// ---------------------------------------------------------------------------

async function toUint8Array(data) {
  if (data === null || data === undefined) return new Uint8Array(0);
  if (data instanceof Uint8Array) return new Uint8Array(data.buffer, data.byteOffset, data.byteLength).slice();
  if (data instanceof ArrayBuffer) return new Uint8Array(data).slice();
  if (ArrayBuffer.isView(data)) {
    return new Uint8Array(data.buffer, data.byteOffset, data.byteLength).slice();
  }
  if (typeof data === "string") return new TextEncoder().encode(data);
  if (typeof data.getReader === "function") {
    const reader = data.getReader();
    const chunks = [];
    let total = 0;
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      const chunk = value instanceof Uint8Array ? value : new Uint8Array(value);
      chunks.push(chunk);
      total += chunk.byteLength;
    }
    const merged = new Uint8Array(total);
    let offset = 0;
    for (const c of chunks) {
      merged.set(c, offset);
      offset += c.byteLength;
    }
    return merged;
  }
  if (typeof data.arrayBuffer === "function") {
    return new Uint8Array(await data.arrayBuffer());
  }
  return new Uint8Array(await new Response(data).arrayBuffer());
}

function normalizeExpectedSha256Hex(shaOpt) {
  if (typeof shaOpt === "string") return shaOpt.toLowerCase();
  if (shaOpt instanceof ArrayBuffer) return Buffer.from(new Uint8Array(shaOpt)).toString("hex");
  if (ArrayBuffer.isView(shaOpt)) {
    return Buffer.from(shaOpt.buffer, shaOpt.byteOffset, shaOpt.byteLength).toString("hex");
  }
  return null;
}

/**
 * In-memory Cloudflare R2 bucket mock supporting `put`, `get`, `head`,
 * `delete`, and `list`. Handles `Uint8Array`, `ArrayBuffer`, `ReadableStream`,
 * `string`, `onlyIf.etagDoesNotMatch`, and `opts.sha256` verification.
 */
export function createMockR2Bucket() {
  const store = new Map();
  let putCount = 0;
  let deleteCount = 0;

  return {
    store,
    get putCount() {
      return putCount;
    },
    get deleteCount() {
      return deleteCount;
    },
    async put(key, data, opts = {}) {
      const k = String(key);
      if (opts?.onlyIf?.etagDoesNotMatch === "*" && store.has(k)) {
        return null;
      }
      const bytes = await toUint8Array(data);
      const shaBuf = createHash("sha256").update(bytes).digest();
      const shaHex = shaBuf.toString("hex");
      if (opts?.sha256 !== undefined && opts?.sha256 !== null) {
        const expectedHex = normalizeExpectedSha256Hex(opts.sha256);
        if (!expectedHex || expectedHex !== shaHex) {
          throw new Error(`R2 checksum mismatch for ${k}: expected ${expectedHex}, got ${shaHex}`);
        }
      }
      const checksumCopy = new Uint8Array(shaBuf).buffer;
      const entry = {
        key: k,
        bytes,
        size: bytes.byteLength,
        etag: shaHex,
        checksums: { sha256: checksumCopy },
        httpMetadata: opts?.httpMetadata ? { ...opts.httpMetadata } : {},
        customMetadata: opts?.customMetadata ? { ...opts.customMetadata } : {},
        uploaded: new Date(),
      };
      store.set(k, entry);
      putCount += 1;
      return {
        key: entry.key,
        size: entry.size,
        etag: entry.etag,
        checksums: { sha256: new Uint8Array(shaBuf).buffer },
        httpMetadata: { ...entry.httpMetadata },
        customMetadata: { ...entry.customMetadata },
        uploaded: entry.uploaded,
      };
    },
    async head(key) {
      const entry = store.get(String(key));
      if (!entry) return null;
      return {
        key: entry.key,
        size: entry.size,
        etag: entry.etag,
        checksums: { sha256: entry.checksums.sha256.slice(0) },
        httpMetadata: { ...entry.httpMetadata },
        customMetadata: { ...entry.customMetadata },
        uploaded: entry.uploaded,
      };
    },
    async get(key) {
      const entry = store.get(String(key));
      if (!entry) return null;
      const snapshot = entry.bytes.slice();
      return {
        key: entry.key,
        size: entry.size,
        etag: entry.etag,
        checksums: { sha256: entry.checksums.sha256.slice(0) },
        httpMetadata: { ...entry.httpMetadata },
        customMetadata: { ...entry.customMetadata },
        uploaded: entry.uploaded,
        get body() {
          return new ReadableStream({
            start(controller) {
              if (snapshot.byteLength > 0) controller.enqueue(snapshot.slice());
              controller.close();
            },
          });
        },
        async arrayBuffer() {
          return snapshot.slice().buffer;
        },
        async bytes() {
          return snapshot.slice();
        },
        async text() {
          return new TextDecoder("utf-8").decode(snapshot);
        },
        async json() {
          return JSON.parse(new TextDecoder("utf-8").decode(snapshot));
        },
      };
    },
    async delete(keyOrKeys) {
      const keys = Array.isArray(keyOrKeys) ? keyOrKeys : [keyOrKeys];
      for (const k of keys) {
        if (store.delete(String(k))) deleteCount += 1;
      }
    },
    async list(options = {}) {
      const prefix = typeof options.prefix === "string" ? options.prefix : "";
      const limit = Number.isInteger(options.limit) && options.limit > 0 ? options.limit : 1000;
      const cursor = typeof options.cursor === "string" ? options.cursor : null;
      const matching = [...store.values()]
        .filter((e) => e.key.startsWith(prefix))
        .sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
      let startIdx = 0;
      if (cursor !== null) {
        const idx = matching.findIndex((e) => e.key > cursor);
        startIdx = idx === -1 ? matching.length : idx;
      }
      const slice = matching.slice(startIdx, startIdx + limit);
      const truncated = startIdx + limit < matching.length;
      const objects = slice.map((entry) => ({
        key: entry.key,
        size: entry.size,
        etag: entry.etag,
        checksums: { sha256: entry.checksums.sha256.slice(0) },
        httpMetadata: { ...entry.httpMetadata },
        customMetadata: { ...entry.customMetadata },
        uploaded: entry.uploaded,
      }));
      return {
        objects,
        truncated,
        ...(truncated && slice.length > 0 ? { cursor: slice[slice.length - 1].key } : {}),
        delimitedPrefixes: [],
      };
    },
  };
}

/**
 * In-memory `node:sqlite`-backed Cloudflare D1 database mock compatible with
 * `ingestProvenanceGraph`, `putChunkedPack`, and `public.ts`.
 */
export function createMockD1Database(filename = ":memory:") {
  const sqlite = new DatabaseSync(filename);

  function bindValue(v) {
    if (v instanceof ArrayBuffer) return new Uint8Array(v);
    if (ArrayBuffer.isView(v) && !(v instanceof Uint8Array)) {
      return new Uint8Array(v.buffer, v.byteOffset, v.byteLength);
    }
    return v;
  }

  return {
    sqlite,
    prepare(sql) {
      function makeStmt(args) {
        const snapshot = args.slice();
        const stmt = {
          sql,
          bind(...values) {
            return makeStmt(values.map(bindValue));
          },
          _runSync() {
            const info = sqlite.prepare(sql).run(...snapshot);
            return {
              results: [],
              success: true,
              meta: {
                changes: Number(info.changes ?? 0),
                last_row_id: Number(info.lastInsertRowid ?? 0),
              },
            };
          },
          _allSync() {
            const rows = sqlite.prepare(sql).all(...snapshot);
            return {
              results: rows,
              success: true,
              meta: { changes: 0, last_row_id: 0 },
            };
          },
          async first(colName) {
            const row = sqlite.prepare(sql).get(...snapshot);
            if (!row) return null;
            if (typeof colName === "string") {
              return colName in row ? row[colName] : null;
            }
            return row;
          },
          async all() {
            return stmt._allSync();
          },
          async run() {
            return stmt._runSync();
          },
          async raw() {
            const rows = sqlite.prepare(sql).all(...snapshot);
            return rows.map((row) => Object.values(row));
          },
        };
        return stmt;
      }
      return makeStmt([]);
    },
    async batch(stmts) {
      sqlite.exec("BEGIN");
      try {
        const results = stmts.map((s) => {
          if (typeof s._runSync === "function") {
            const trimmed = String(s.sql ?? "").trim().toUpperCase();
            if (trimmed.startsWith("SELECT") || trimmed.startsWith("WITH") || trimmed.startsWith("PRAGMA")) {
              return s._allSync();
            }
            return s._runSync();
          }
          return { results: sqlite.prepare(s.sql).all(), success: true, meta: { changes: 0 } };
        });
        sqlite.exec("COMMIT");
        return results;
      } catch (err) {
        sqlite.exec("ROLLBACK");
        throw err;
      }
    },
    async exec(sql) {
      const start = performance.now();
      sqlite.exec(sql);
      const count = String(sql)
        .split(";")
        .map((s) => s.trim())
        .filter(Boolean).length;
      return { count, duration: performance.now() - start };
    },
    close() {
      sqlite.close();
    },
  };
}

/**
 * In-memory Durable Object storage mock matching both `Catalog` DO and
 * `SuperWorld` DO (`storage.sql`, KV `get/put/delete/list`, `transactionSync`,
 * and alarm APIs).
 */
export function createMockStorage(filename = ":memory:") {
  const db = new DatabaseSync(filename);
  const kv = new Map();
  let alarmAt = null;
  let savepointDepth = 0;

  function normalizeRow(row) {
    return Object.fromEntries(
      Object.entries(row).map(([k, v]) => [k, v instanceof Uint8Array ? v.slice().buffer : v]),
    );
  }

  return {
    db,
    kv,
    sql: {
      exec(query, ...args) {
        const bound = args.map((v) =>
          v instanceof ArrayBuffer
            ? new Uint8Array(v)
            : ArrayBuffer.isView(v) && !(v instanceof Uint8Array)
              ? new Uint8Array(v.buffer, v.byteOffset, v.byteLength)
              : v,
        );
        const rows = db.prepare(query).all(...bound).map(normalizeRow);
        return {
          [Symbol.iterator]() {
            return rows[Symbol.iterator]();
          },
          toArray() {
            return rows.slice();
          },
          one() {
            if (rows.length !== 1) {
              throw new Error(`Expected exactly 1 row from sql.exec().one(), got ${rows.length}`);
            }
            return rows[0];
          },
          raw() {
            return rows.map((r) => Object.values(r))[Symbol.iterator]();
          },
          get rowsRead() {
            return rows.length;
          },
        };
      },
    },
    transactionSync(fn) {
      const sp = `sp_${++savepointDepth}`;
      db.exec(`SAVEPOINT ${sp}`);
      try {
        const result = fn();
        db.exec(`RELEASE SAVEPOINT ${sp}`);
        return result;
      } catch (err) {
        db.exec(`ROLLBACK TO SAVEPOINT ${sp}`);
        db.exec(`RELEASE SAVEPOINT ${sp}`);
        throw err;
      } finally {
        savepointDepth -= 1;
      }
    },
    async get(keyOrKeys) {
      if (Array.isArray(keyOrKeys)) {
        const out = new Map();
        for (const k of keyOrKeys) {
          if (kv.has(String(k))) out.set(String(k), structuredClone(kv.get(String(k))));
        }
        return out;
      }
      const k = String(keyOrKeys);
      return kv.has(k) ? structuredClone(kv.get(k)) : undefined;
    },
    async put(keyOrEntries, value) {
      if (keyOrEntries && typeof keyOrEntries === "object" && !(keyOrEntries instanceof String)) {
        for (const [k, v] of Object.entries(keyOrEntries)) {
          kv.set(String(k), structuredClone(v));
        }
        return;
      }
      kv.set(String(keyOrEntries), structuredClone(value));
    },
    async delete(keyOrKeys) {
      if (Array.isArray(keyOrKeys)) {
        let count = 0;
        for (const k of keyOrKeys) {
          if (kv.delete(String(k))) count += 1;
        }
        return count;
      }
      return kv.delete(String(keyOrKeys));
    },
    async deleteAll() {
      kv.clear();
    },
    async list(options = {}) {
      const prefix = typeof options.prefix === "string" ? options.prefix : "";
      const start = typeof options.start === "string" ? options.start : null;
      const startAfter = typeof options.startAfter === "string" ? options.startAfter : null;
      const end = typeof options.end === "string" ? options.end : null;
      const reverse = Boolean(options.reverse);
      const limit = Number.isInteger(options.limit) && options.limit >= 0 ? options.limit : Infinity;

      let keys = [...kv.keys()].filter((k) => {
        if (prefix && !k.startsWith(prefix)) return false;
        if (start !== null && k < start) return false;
        if (startAfter !== null && k <= startAfter) return false;
        if (end !== null && k >= end) return false;
        return true;
      });
      keys.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
      if (reverse) keys.reverse();
      if (Number.isFinite(limit)) keys = keys.slice(0, limit);
      const out = new Map();
      for (const k of keys) out.set(k, structuredClone(kv.get(k)));
      return out;
    },
    async getAlarm() {
      return alarmAt;
    },
    async setAlarm(scheduledTime) {
      alarmAt = scheduledTime instanceof Date ? scheduledTime.getTime() : Number(scheduledTime);
    },
    async deleteAlarm() {
      alarmAt = null;
    },
    close() {
      db.close();
    },
  };
}

/**
 * Generates a fresh Ed25519 keypair via `node:crypto`.
 * `publicKeyHex` is the raw 32-byte Ed25519 public key (64 lowercase hex chars),
 * directly compatible with `crypto.subtle.importKey("raw", ...)` / `compileService.builder`.
 */
export function createEd25519Keypair() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const spkiDer = publicKey.export({ format: "der", type: "spki" });
  // Ed25519 SPKI DER is always 12-byte ASN.1 header + 32-byte raw public key
  const rawPubBytes = new Uint8Array(spkiDer.subarray(spkiDer.length - 32));
  const publicKeyHex = Buffer.from(rawPubBytes).toString("hex");

  function sign(messageBytesOrString) {
    const payload =
      typeof messageBytesOrString === "string"
        ? Buffer.from(messageBytesOrString, "utf8")
        : Buffer.from(messageBytesOrString);
    return cryptoSign(null, payload, privateKey).toString("hex");
  }

  function verify(messageBytesOrString, sigHex) {
    const payload =
      typeof messageBytesOrString === "string"
        ? Buffer.from(messageBytesOrString, "utf8")
        : Buffer.from(messageBytesOrString);
    const sigBuf = Buffer.from(String(sigHex), "hex");
    return cryptoVerify(null, payload, publicKey, sigBuf);
  }

  return {
    publicKeyHex,
    publicKey,
    privateKey,
    sign,
    verify,
  };
}

/**
 * Builds a minimal Ed25519 run-receipt signing environment compatible with
 * `verifyVmRun` (`RUN_ISSUER`, `runKey()`, `signRunReceipt()`, `verifyRunReceipt()`).
 */
export async function createEd25519RunEnv(issuer = "https://launchpad.test") {
  const kp = createEd25519Keypair();
  const keyId = createHash("sha256").update(Buffer.from(kp.publicKeyHex, "hex")).digest("hex");
  const prefix = (text) => `id.run.receipt/v1\n${text}`;
  return {
    RUN_ISSUER: issuer,
    async runKey() {
      return { algorithm: "Ed25519", keyId, publicKey: kp.publicKeyHex };
    },
    async signRunReceipt(text) {
      return { algorithm: "Ed25519", keyId, signature: kp.sign(prefix(text)) };
    },
    async verifyRunReceipt(text, proof) {
      if (
        proof?.algorithm !== "Ed25519" ||
        proof.keyId !== keyId ||
        !/^[a-f0-9]{128}$/.test(proof.signature ?? "")
      ) {
        return false;
      }
      return kp.verify(prefix(text), proof.signature);
    },
  };
}

// ---------------------------------------------------------------------------
// 5. Clean-Room Synthetic Binary Builders (Public Hardware / WASM 1.0 Specs)
// ---------------------------------------------------------------------------

function encUleb(value) {
  const out = [];
  let v = value >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return out;
}

function encSleb32(value) {
  const out = [];
  let v = value | 0;
  let more = true;
  while (more) {
    let b = v & 0x7f;
    v >>= 7;
    const signBit = (b & 0x40) !== 0;
    if ((v === 0 && !signBit) || (v === -1 && signBit)) {
      more = false;
    } else {
      b |= 0x80;
    }
    out.push(b);
  }
  return out;
}

function encWasmName(str) {
  const bytes = new TextEncoder().encode(str);
  return [...encUleb(bytes.length), ...bytes];
}

function encWasmSection(id, payload) {
  return [id, ...encUleb(payload.length), ...payload];
}

const WASM_HEADER = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

/**
 * Clean-room minimal valid WASM-4 `.wasm` cartridge.
 * - Imports `env.memory` (1 page = 64 KiB, per WASM-4 memory spec) and re-exports `"memory"`.
 * - Optionally imports `env.diskw` (default true) to persist `scoreValue` (u32 LE) at disk offset 0.
 * - Exports `"update"` which draws visible pixels at framebuffer `0x00A0` and writes `scoreValue`
 *   to guest RAM `0x2000` (and calls `diskw(0x2000, 4)` when `writeDisk` is enabled).
 */
export function buildMinimalWasm4Cart({ scoreValue = 42, writeDisk = true } = {}) {
  const score = scoreValue | 0;

  // Type section:
  // type 0: () -> ()
  // type 1 (if writeDisk): (i32, i32) -> (i32)
  const types = writeDisk
    ? [2, 0x60, 0, 0, 0x60, 2, 0x7f, 0x7f, 1, 0x7f]
    : [1, 0x60, 0, 0];

  // Import section:
  // import 0: env.memory (limits: flags=1, min=1, max=1)
  // import 1 (if writeDisk): env.diskw (func type 1) -> func index 0
  const imports = [
    [...encWasmName("env"), ...encWasmName("memory"), 0x02, 0x01, 1, 1],
  ];
  if (writeDisk) {
    imports.push([...encWasmName("env"), ...encWasmName("diskw"), 0x00, 1]);
  }
  const importPayload = [imports.length, ...imports.flat()];

  // Function section: 1 defined func (update) of type 0
  const updateFuncIdx = writeDisk ? 1 : 0;
  const funcPayload = [1, 0];

  // Export section: "memory" (mem 0), "update" (func updateFuncIdx)
  const exports = [
    [...encWasmName("memory"), 0x02, 0],
    [...encWasmName("update"), 0x00, updateFuncIdx],
  ];
  const exportPayload = [exports.length, ...exports.flat()];

  // Code section for update():
  // 1) Draw 4 pixels at WASM-4 framebuffer start 0x00A0:
  //    i32.const 0x00A0; i32.const 0x55; i32.store8 align=0 offset=0
  // 2) Write scoreValue (i32 LE) at RAM 0x2000:
  //    i32.const 0x2000; i32.const score; i32.store align=2 offset=0
  // 3) If writeDisk: call diskw(0x2000, 4); drop
  const body = [
    0, // 0 local decls
    0x41, ...encSleb32(0x00a0),
    0x41, ...encSleb32(0x55),
    0x3a, 0x00, 0x00, // i32.store8
    0x41, ...encSleb32(0x2000),
    0x41, ...encSleb32(score),
    0x36, 0x02, 0x00, // i32.store
  ];
  if (writeDisk) {
    body.push(
      0x41, ...encSleb32(0x2000),
      0x41, ...encSleb32(4),
      0x10, 0x00, // call 0 (env.diskw)
      0x1a, // drop
    );
  }
  body.push(0x0b); // end

  const codePayload = [1, ...encUleb(body.length), ...body];

  return new Uint8Array([
    ...WASM_HEADER,
    ...encWasmSection(1, types),
    ...encWasmSection(2, importPayload),
    ...encWasmSection(3, funcPayload),
    ...encWasmSection(7, exportPayload),
    ...encWasmSection(10, codePayload),
  ]);
}

/**
 * Clean-room minimal standalone WASM 1.0 MVP module containing an infinite
 * `loop ... br 0 end` for testing fuel-exhaustion trapping in `wasm-interpreter.mjs`.
 * Exports `"memory"` (1 page), `"run"`, and `"update"`.
 */
export function buildMinimalWasmLoopCart() {
  const typePayload = [1, 0x60, 0, 0];
  const funcPayload = [1, 0];
  const memPayload = [1, 0x01, 1, 1];
  const exports = [
    [...encWasmName("memory"), 0x02, 0],
    [...encWasmName("run"), 0x00, 0],
    [...encWasmName("update"), 0x00, 0],
  ];
  const exportPayload = [exports.length, ...exports.flat()];
  const body = [
    0, // 0 local decls
    0x03, 0x40, // loop (void)
    0x0c, 0x00, // br 0
    0x0b, // end loop
    0x0b, // end func
  ];
  const codePayload = [1, ...encUleb(body.length), ...body];

  return new Uint8Array([
    ...WASM_HEADER,
    ...encWasmSection(1, typePayload),
    ...encWasmSection(3, funcPayload),
    ...encWasmSection(5, memPayload),
    ...encWasmSection(7, exportPayload),
    ...encWasmSection(10, codePayload),
  ]);
}

/**
 * Clean-room minimal standalone WASM 1.0 MVP module performing an out-of-bounds
 * linear memory load (`i32.load` at byte offset 65536 on a 1-page memory) for
 * testing bounds-trapping in `wasm-interpreter.mjs`.
 * Exports `"memory"` (1 page), `"run"`, and `"update"`.
 */
export function buildMinimalWasmOobCart() {
  const typePayload = [1, 0x60, 0, 1, 0x7f]; // () -> (i32)
  const funcPayload = [1, 0];
  const memPayload = [1, 0x01, 1, 1];
  const exports = [
    [...encWasmName("memory"), 0x02, 0],
    [...encWasmName("run"), 0x00, 0],
    [...encWasmName("update"), 0x00, 0],
  ];
  const exportPayload = [exports.length, ...exports.flat()];
  const body = [
    0, // 0 local decls
    0x41, ...encSleb32(65536), // byte 65536 is strictly out of bounds for 1 page (65536 bytes)
    0x28, 0x02, 0x00, // i32.load align=2 offset=0
    0x0b, // end
  ];
  const codePayload = [1, ...encUleb(body.length), ...body];

  return new Uint8Array([
    ...WASM_HEADER,
    ...encWasmSection(1, typePayload),
    ...encWasmSection(3, funcPayload),
    ...encWasmSection(5, memPayload),
    ...encWasmSection(7, exportPayload),
    ...encWasmSection(10, codePayload),
  ]);
}

/**
 * Clean-room valid WebAssembly Text Format (`.wat`) source for testing
 * live in-runtime WAT compilation via `compile_source`.
 */
export function buildMinimalWatSource({ system = "wasm4", pixelByte = 0x55 } = {}) {
  const byteVal = pixelByte & 0xff;
  if (system === "microw8") {
    return [
      "(module",
      '  (memory (export "memory") 4 4)',
      '  (func (export "upd")',
      `    (i32.store8 (i32.const 120) (i32.const ${byteVal}))`,
      "  )",
      ")",
      "",
    ].join("\n");
  }
  return [
    "(module",
    '  (import "env" "memory" (memory 1 1))',
    '  (func (export "update")',
    `    (i32.store8 (i32.const 160) (i32.const ${byteVal}))`,
    "  )",
    ")",
    "",
  ].join("\n");
}

/**
 * Deterministic low-RAM probe addresses & expected sentinels written by
 * `buildValidMzExe` (in unused DOS BIOS scratchpad `0x0000:0x0500..0x0511`)
 * so tests can assert MZ relocation AND genuine sandboxed `INT 21h` FS round-trip
 * without false positives from no-op FS stubs.
 */
export const DOS_PROBE_CONSTANTS = Object.freeze({
  FS_OK_ADDR: 0x0500,
  FS_OK_VALUE: 0x5a,
  FS_LEN_ADDR: 0x0501,
  FS_READBACK_ADDR: 0x0502,
  FS_READBACK_MAX_LEN: 14,
  CPU_SENTINEL_ADDR: 0x0510,
  CPU_SENTINEL_VALUE: 0xa5,
  RELOC_OK_ADDR: 0x0511,
  RELOC_OK_VALUE: 0x52,
  VGA_TEXT_ADDR: 0xb8000,
});

/**
 * Clean-room valid DOS MZ `.EXE` (28-byte header + 1 segment relocation entry):
 * 1. Relocates its data segment (`MOV AX, <reloc 0x0000>; MOV DS, AX`) via the MZ
 *    relocation table (`e_crlc = 1` at `e_lfarlc = 0x001C`), writes CPU sentinel
 *    `0xA5` at linear `0x0510`, and verifies `AX !== 0 && AX === CS` by writing
 *    relocation sentinel `0x52` at linear `0x0511`.
 * 2. Switches to text mode `03h` and prints `message` via BIOS `INT 10h AH=0Eh`.
 * 3. Creates, writes, and closes `TEST.TXT` (`INT 21h 3Ch/40h/3Eh`), explicitly
 *    zeroes `readBuf`, re-opens `TEST.TXT` (`3Dh`), reads it back into `readBuf`
 *    (`3Fh`), closes the handle (`3Eh`), copies the read count (`AL`) to `0x0501`
 *    and readback bytes to `0x0502..`, and writes `0x5A` to `0x0500` ONLY when
 *    every syscall succeeded with `CF === 0`, `AX === message.length`, and every
 *    byte of `readBuf` matched `message`.
 * 4. Terminates cleanly via `INT 21h AH=4Ch AL=00h` + `HLT`.
 */
export function buildValidMzExe({ message = "R8OK" } = {}) {
  const msgBytes = new TextEncoder().encode(String(message || "R8OK"));
  const fnameBytes = new TextEncoder().encode("TEST.TXT\0");
  const readBufLen = Math.max(16, msgBytes.length);
  const copyLen = Math.min(msgBytes.length, DOS_PROBE_CONSTANTS.FS_READBACK_MAX_LEN);

  // Emit 16-bit x86 code image with 2-pass fixups for data offsets and branch labels
  const code = [];
  const dataFixups = [];
  const rel16Fixups = [];
  const rel8Fixups = [];
  const labels = Object.create(null);

  const markLabel = (name) => {
    labels[name] = code.length;
  };
  const pushU16Label = (label) => {
    dataFixups.push({ pos: code.length, label });
    code.push(0x00, 0x00);
  };
  const emitJmpRel16 = (label) => {
    code.push(0xe9);
    rel16Fixups.push({ pos: code.length, label });
    code.push(0x00, 0x00);
  };
  // Emits `<invertedShortJcc> +3; JMP rel16 <label>` so forward jumps never overflow rel8
  const emitJccNear = (invertedJccOpcode, label) => {
    code.push(invertedJccOpcode, 0x03);
    emitJmpRel16(label);
  };
  const emitJccShort = (opcode, label) => {
    code.push(opcode);
    rel8Fixups.push({ pos: code.length, label });
    code.push(0x00);
  };
  const emitEsStoreAl = (off16) => {
    // ES: MOV [off16], AL
    code.push(0x26, 0xa2, off16 & 0xff, (off16 >>> 8) & 0xff);
  };

  // --- 1. Entry, MZ relocation verification & low-RAM probe initialization ---
  // Offset 0: MOV AX, 0x0000 (relocation entry #0 points to offset 1 -> adds load_seg)
  code.push(0xb8, 0x00, 0x00);
  const relocImmOffset = 1;
  // MOV DS, AX
  code.push(0x8e, 0xd8);
  // CLD (ensure string ops increment SI/DI)
  code.push(0xfc);
  // Set ES = 0x0000 for fixed low-RAM probe window (0x0000:0x0500..0x0511)
  code.push(0x31, 0xdb); // XOR BX, BX
  code.push(0x8e, 0xc3); // MOV ES, BX
  // Preserve relocated AX while initializing sentinels
  code.push(0x50); // PUSH AX
  code.push(0xb0, DOS_PROBE_CONSTANTS.CPU_SENTINEL_VALUE); // MOV AL, 0xA5
  emitEsStoreAl(DOS_PROBE_CONSTANTS.CPU_SENTINEL_ADDR);
  code.push(0xb0, 0x00); // MOV AL, 0x00
  emitEsStoreAl(DOS_PROBE_CONSTANTS.FS_OK_ADDR);
  emitEsStoreAl(DOS_PROBE_CONSTANTS.FS_LEN_ADDR);
  emitEsStoreAl(DOS_PROBE_CONSTANTS.RELOC_OK_ADDR);
  code.push(0x58); // POP AX (restores relocated segment)

  // Verify MZ relocation entry #0 was applied: AX !== 0 && AX === CS
  code.push(0x85, 0xc0); // TEST AX, AX
  emitJccShort(0x74, "skip_reloc_ok"); // JZ skip_reloc_ok
  code.push(0x8c, 0xcb); // MOV BX, CS
  code.push(0x39, 0xd8); // CMP AX, BX
  emitJccShort(0x75, "skip_reloc_ok"); // JNE skip_reloc_ok
  code.push(0xb0, DOS_PROBE_CONSTANTS.RELOC_OK_VALUE); // MOV AL, 0x52
  emitEsStoreAl(DOS_PROBE_CONSTANTS.RELOC_OK_ADDR);
  markLabel("skip_reloc_ok");

  // --- 2. BIOS INT 10h Mode 03h + teletype output of `message` ---
  code.push(0xb8, 0x03, 0x00, 0xcd, 0x10); // MOV AX, 0003h; INT 10h
  code.push(0xbe); // MOV SI, msg
  pushU16Label("msg");
  markLabel("print_loop");
  code.push(0xac); // LODSB
  code.push(0x08, 0xc0); // OR AL, AL
  emitJccShort(0x74, "done_print"); // JZ done_print
  code.push(0xb4, 0x0e); // MOV AH, 0x0E
  code.push(0xbb, 0x0f, 0x00); // MOV BX, 0x000F (page 0, white)
  code.push(0xcd, 0x10); // INT 10h
  emitJccShort(0xeb, "print_loop"); // JMP print_loop
  markLabel("done_print");

  // --- 3. Sandboxed DOS INT 21h Virtual FS Round-Trip (`TEST.TXT`) ---
  // 3a. Create "TEST.TXT" (AH=3Ch, CX=0, DS:DX=fname); STC before call so a no-op fails CF check
  code.push(0xb4, 0x3c); // MOV AH, 3Ch
  code.push(0x31, 0xc9); // XOR CX, CX
  code.push(0xba); // MOV DX, fname
  pushU16Label("fname");
  code.push(0xf9); // STC
  code.push(0xcd, 0x21); // INT 21h
  emitJccNear(0x73, "fs_done"); // if CF=1 (JNC skip -> JMP fs_done)
  code.push(0x89, 0xc3); // MOV BX, AX (handle)

  // 3b. Write `msgBytes` (AH=40h, BX=handle, CX=msgLen, DS:DX=msg)
  code.push(0xb4, 0x40); // MOV AH, 40h
  code.push(0xb9, msgBytes.length & 0xff, (msgBytes.length >>> 8) & 0xff); // MOV CX, msgLen
  code.push(0xba); // MOV DX, msg
  pushU16Label("msg");
  code.push(0xf9); // STC
  code.push(0xcd, 0x21); // INT 21h
  emitJccNear(0x73, "fs_close_and_fail"); // if CF=1
  code.push(0x3d, msgBytes.length & 0xff, (msgBytes.length >>> 8) & 0xff); // CMP AX, msgLen
  emitJccNear(0x74, "fs_close_and_fail"); // if AX !== msgLen (JE skip -> JMP)

  // 3c. Close write handle (AH=3Eh)
  code.push(0xb4, 0x3e, 0xcd, 0x21);

  // 3d. Explicitly zero `readBuf` in DS so stale memory can never pass readback check
  code.push(0x06); // PUSH ES (save 0x0000)
  code.push(0x1e); // PUSH DS
  code.push(0x07); // POP ES (ES = DS)
  code.push(0xbf); // MOV DI, readBuf
  pushU16Label("readBuf");
  code.push(0xb9, readBufLen & 0xff, (readBufLen >>> 8) & 0xff); // MOV CX, readBufLen
  code.push(0x30, 0xc0); // XOR AL, AL
  code.push(0xf3, 0xaa); // REP STOSB
  code.push(0x07); // POP ES (restore 0x0000)

  // 3e. Re-open "TEST.TXT" read-only (AH=3Dh, AL=00h, DS:DX=fname)
  code.push(0xb8, 0x00, 0x3d); // MOV AX, 3D00h
  code.push(0xba); // MOV DX, fname
  pushU16Label("fname");
  code.push(0xf9); // STC
  code.push(0xcd, 0x21); // INT 21h
  emitJccNear(0x73, "fs_done"); // if CF=1
  code.push(0x89, 0xc3); // MOV BX, AX (handle)

  // 3f. Read back into `readBuf` (AH=3Fh, BX=handle, CX=msgLen, DS:DX=readBuf)
  code.push(0xb4, 0x3f); // MOV AH, 3Fh
  code.push(0xb9, msgBytes.length & 0xff, (msgBytes.length >>> 8) & 0xff); // MOV CX, msgLen
  code.push(0xba); // MOV DX, readBuf
  pushU16Label("readBuf");
  code.push(0xf9); // STC
  code.push(0xcd, 0x21); // INT 21h
  emitJccNear(0x73, "fs_close_and_fail"); // if CF=1

  // Save AX (bytes read), close handle, restore AX
  code.push(0x50); // PUSH AX
  code.push(0xb4, 0x3e, 0xcd, 0x21); // MOV AH, 3Eh; INT 21h
  code.push(0x58); // POP AX

  // Store read byte count (AL) at 0x0000:0x0501
  emitEsStoreAl(DOS_PROBE_CONSTANTS.FS_LEN_ADDR);

  // Copy readback bytes from DS:readBuf -> ES:0x0502 (clamped to FS_READBACK_MAX_LEN)
  code.push(0x50); // PUSH AX
  code.push(0xbe); // MOV SI, readBuf
  pushU16Label("readBuf");
  code.push(
    0xbf,
    DOS_PROBE_CONSTANTS.FS_READBACK_ADDR & 0xff,
    (DOS_PROBE_CONSTANTS.FS_READBACK_ADDR >>> 8) & 0xff,
  ); // MOV DI, 0x0502
  code.push(0xb9, copyLen & 0xff, (copyLen >>> 8) & 0xff); // MOV CX, copyLen
  code.push(0xf3, 0xa4); // REP MOVSB
  code.push(0x58); // POP AX

  // Verify AX === msgBytes.length
  code.push(0x3d, msgBytes.length & 0xff, (msgBytes.length >>> 8) & 0xff); // CMP AX, msgLen
  emitJccNear(0x74, "fs_done"); // if AX !== msgLen

  // Byte-by-byte compare DS:msg[0..msgLen-1] against DS:readBuf[0..msgLen-1]
  code.push(0xbe); // MOV SI, msg
  pushU16Label("msg");
  code.push(0xbf); // MOV DI, readBuf
  pushU16Label("readBuf");
  code.push(0xb9, msgBytes.length & 0xff, (msgBytes.length >>> 8) & 0xff); // MOV CX, msgLen
  markLabel("cmp_loop");
  code.push(0x8a, 0x04); // MOV AL, [SI]
  code.push(0x3a, 0x05); // CMP AL, [DI]
  emitJccShort(0x75, "fs_done"); // JNE fs_done
  code.push(0x46); // INC SI
  code.push(0x47); // INC DI
  emitJccShort(0xe2, "cmp_loop"); // LOOP cmp_loop

  // All checks passed (CF=0, AX===msgLen, exact readback match): write 0x5A at 0x0000:0x0500
  code.push(0xb0, DOS_PROBE_CONSTANTS.FS_OK_VALUE); // MOV AL, 0x5A
  emitEsStoreAl(DOS_PROBE_CONSTANTS.FS_OK_ADDR);
  emitJccShort(0xeb, "fs_done"); // JMP fs_done

  markLabel("fs_close_and_fail");
  code.push(0xb4, 0x3e, 0xcd, 0x21); // MOV AH, 3Eh; INT 21h

  markLabel("fs_done");
  // --- 4. Clean exit via INT 21h AH=4Ch AL=00h + HLT loop ---
  code.push(0xb8, 0x00, 0x4c, 0xcd, 0x21);
  code.push(0xf4, 0xeb, 0xfd);

  // Data section right after code
  markLabel("msg");
  for (const b of msgBytes) code.push(b);
  code.push(0x00); // NUL terminator for LODSB loop

  markLabel("fname");
  for (const b of fnameBytes) code.push(b);

  markLabel("readBuf");
  // Pre-fill with 0xCC so zeroing + real INT 21h AH=3Fh readback is strictly exercised
  for (let i = 0; i < readBufLen; i += 1) code.push(0xcc);

  // Resolve 2-pass label fixups
  for (const { pos, label } of dataFixups) {
    const addr = labels[label];
    if (addr === undefined) throw new Error(`Unknown MZ data label: ${label}`);
    code[pos] = addr & 0xff;
    code[pos + 1] = (addr >>> 8) & 0xff;
  }
  for (const { pos, label } of rel16Fixups) {
    const target = labels[label];
    if (target === undefined) throw new Error(`Unknown MZ rel16 label: ${label}`);
    const rel = (target - (pos + 2)) & 0xffff;
    code[pos] = rel & 0xff;
    code[pos + 1] = (rel >>> 8) & 0xff;
  }
  for (const { pos, label } of rel8Fixups) {
    const target = labels[label];
    if (target === undefined) throw new Error(`Unknown MZ rel8 label: ${label}`);
    const rel = target - (pos + 1);
    if (rel < -128 || rel > 127) {
      throw new Error(`MZ rel8 branch out of range for ${label}: ${rel}`);
    }
    code[pos] = rel & 0xff;
  }

  // 32-byte MZ header (2 paragraphs: 28-byte standard header + 4-byte relocation entry)
  const headerSize = 32;
  const totalSize = headerSize + code.length;
  const pages = Math.ceil(totalSize / 512);
  const bytesOnLastPage = totalSize % 512;

  const exe = new Uint8Array(totalSize);
  const dv = new DataView(exe.buffer);
  exe[0] = 0x4d; // 'M'
  exe[1] = 0x5a; // 'Z'
  dv.setUint16(0x02, bytesOnLastPage, true); // e_cblp
  dv.setUint16(0x04, pages, true); // e_cp
  dv.setUint16(0x06, 1, true); // e_crlc (1 relocation)
  dv.setUint16(0x08, headerSize / 16, true); // e_cparhdr (2 paragraphs = 32 bytes)
  dv.setUint16(0x0a, 0x0040, true); // e_minalloc (1024 bytes stack headroom)
  dv.setUint16(0x0c, 0xffff, true); // e_maxalloc
  dv.setUint16(0x0e, 0x0000, true); // e_ss
  dv.setUint16(0x10, 0x0400, true); // e_sp
  dv.setUint16(0x12, 0x0000, true); // e_csum
  dv.setUint16(0x14, 0x0000, true); // e_ip
  dv.setUint16(0x16, 0x0000, true); // e_cs
  dv.setUint16(0x18, 0x001c, true); // e_lfarlc (offset 28)
  dv.setUint16(0x1a, 0x0000, true); // e_ovno
  // Relocation entry #0 at 0x1C: offset = relocImmOffset, segment = 0x0000
  dv.setUint16(0x1c, relocImmOffset, true);
  dv.setUint16(0x1e, 0x0000, true);

  exe.set(code, headerSize);
  return exe;
}

/**
 * Clean-room corrupt/truncated DOS MZ `.EXE` with an out-of-bounds header size
 * and out-of-bounds relocation table for fail-closed boundary testing.
 */
export function buildCorruptMzExe() {
  const bad = new Uint8Array(32);
  const dv = new DataView(bad.buffer);
  bad[0] = 0x4d; // 'M'
  bad[1] = 0x5a; // 'Z'
  dv.setUint16(0x02, 32, true); // e_cblp
  dv.setUint16(0x04, 1, true); // e_cp
  dv.setUint16(0x06, 256, true); // e_crlc (256 relocations = 1024 bytes, out of bounds)
  dv.setUint16(0x08, 0x0040, true); // e_cparhdr (64 paragraphs = 1024 bytes > 32-byte file!)
  dv.setUint16(0x18, 0x0200, true); // e_lfarlc (offset 512 > 32-byte file!)
  return bad;
}

/**
 * Deterministic NES WRAM probe addresses & expected bank/IRQ signatures written
 * by `buildMinimalNesRom(mapperNumber)` so tests can prove real PRG bank switching
 * (Mappers 1/4/7) and MMC3 scanline IRQ firing (eliminating NROM allowlist stubs).
 */
export const NES_PROBE_CONSTANTS = Object.freeze({
  CPU_SENTINEL_ADDR: 0x0010,
  CPU_SENTINEL_VALUE: 0xa5,
  BANK_MARKER_ADDR: 0x0011,
  MMC3_IRQ_MARKER_ADDR: 0x0012,
  MMC3_IRQ_EXPECTED: 0x7e,
  MMC3_IRQ_COUNT_ADDR: 0x0013,
  BANK0_CHECK_ADDR: 0x0014,
  BANK0_MARKER: 0xb1,
  MAPPER_EXPECTED_MARKERS: Object.freeze({
    0: 0xb1, // NROM: $8000 stays mapped to PRG bank 0 (offset 0x0000 = 0xB1)
    1: 0xc2, // MMC1: PRG mode 3, 16 KiB PRG bank 1 at $8000 (offset 0x4000 = 0xC2)
    4: 0xc2, // MMC3: R6 = 2 -> 8 KiB PRG bank 2 at $8000 (offset 0x4000 = 0xC2)
    7: 0xd5, // AxROM: 32 KiB PRG bank 1 at $8000 (offset 0x8000 = 0xD5)
  }),
});

/**
 * Clean-room valid iNES 1.0 ROM for arbitrary `mapperNumber` (e.g., Mapper 0 NROM,
 * Mapper 1 MMC1, Mapper 4 MMC3, Mapper 7 AxROM, or unsupported Mapper 99).
 * Uses 4×16 KiB (64 KiB) PRG-ROM + CHR-ROM (or CHR-RAM for Mapper 7) with distinct
 * bank markers at each PRG bank's `$8000` byte, valid 6502 reset/NMI/IRQ vectors
 * (with NMI isolated from IRQ so VBlank NMI cannot masquerade as an MMC3 IRQ),
 * and mapper-safe code mirrored identically at PRG `0x6000` and `0xE000`.
 */
export function buildMinimalNesRom(mapperNumber = 1) {
  const mapper = mapperNumber & 0xff;
  const prgBanks16k = 4; // 64 KiB PRG-ROM (8×8 KiB / 4×16 KiB / 2×32 KiB banks)
  const chrBanks8k = mapper === 7 ? 0 : 2; // AxROM uses 8 KiB CHR-RAM; others use 2×8 KiB CHR-ROM

  const header = new Uint8Array(16);
  header[0] = 0x4e; // 'N'
  header[1] = 0x45; // 'E'
  header[2] = 0x53; // 'S'
  header[3] = 0x1a;
  header[4] = prgBanks16k;
  header[5] = chrBanks8k;
  header[6] = ((mapper & 0x0f) << 4) | 0x01; // vertical mirroring + mapper lo nibble
  header[7] = mapper & 0xf0; // mapper hi nibble (iNES 1.0)

  const prg = new Uint8Array(prgBanks16k * 16384);
  // Distinct bank signatures at the start of each 8 KiB bank:
  // - 8K bank 0 (0x0000): 0xB1 (bit 0 = 1 so AxROM bus-conflict AND with 0x01 preserves bank 1)
  // - 8K bank 1 (0x2000): 0xB2
  // - 8K bank 2 (0x4000, MMC1 16K bank 1 & MMC3 R6=2): 0xC2
  // - 8K bank 4 (0x8000, AxROM 32K bank 1): 0xD5 (bit 0 = 1, distinct from 0xB1 & 0xC2)
  // - 8K bank 5 (0xA000): 0xD6
  // - 8K bank 6 (0xC000): 0xE6
  const bankMarkers = [0xb1, 0xb2, 0xc2, 0xc3, 0xd5, 0xd6, 0xe6, 0xe7];
  for (let b = 0; b < bankMarkers.length; b += 1) {
    prg[b * 8192] = bankMarkers[b];
  }

  // Build valid 6502 init + mapper bank-switch probe + infinite loop at $E000
  const code = [
    0x78, // SEI
    0xd8, // CLD
    0xa2, 0xff, // LDX #$FF
    0x9a, // TXS
    // Clear probe RAM ($0010..$0014) so stale values can never satisfy assertions
    0xa9, 0x00, // LDA #$00
    0x85, NES_PROBE_CONSTANTS.CPU_SENTINEL_ADDR, // STA $10
    0x85, NES_PROBE_CONSTANTS.BANK_MARKER_ADDR, // STA $11
    0x85, NES_PROBE_CONSTANTS.MMC3_IRQ_MARKER_ADDR, // STA $12
    0x85, NES_PROBE_CONSTANTS.MMC3_IRQ_COUNT_ADDR, // STA $13
    0x85, NES_PROBE_CONSTANTS.BANK0_CHECK_ADDR, // STA $14
    // Write CPU-ran sentinel 0xA5 to $0010
    0xa9, NES_PROBE_CONSTANTS.CPU_SENTINEL_VALUE, // LDA #$A5
    0x85, NES_PROBE_CONSTANTS.CPU_SENTINEL_ADDR, // STA $10
    // Write backdrop palette $3F00 = $16 (red) and enable rendering ($2001 = $1E)
    0xad, 0x02, 0x20, // LDA $2002 (reset PPU address latch)
    0xa9, 0x3f, 0x8d, 0x06, 0x20, // LDA #$3F; STA $2006
    0xa9, 0x00, 0x8d, 0x06, 0x20, // LDA #$00; STA $2006
    0xa9, 0x16, 0x8d, 0x07, 0x20, // LDA #$16; STA $2007
    0xa9, 0x1e, 0x8d, 0x01, 0x20, // LDA #$1E; STA $2001 (BG + sprites enabled)
  ];

  const emitMmc1SerialWrite = (addr, val5) => {
    const lo = addr & 0xff;
    const hi = (addr >>> 8) & 0xff;
    for (let bit = 0; bit < 5; bit += 1) {
      code.push(0xa9, (val5 >>> bit) & 1, 0x8d, lo, hi);
    }
  };

  if (mapper === 1) {
    // MMC1: reset shift register ($80 -> $8000), explicitly set Control = $0C
    // (PRG mode 3: fix last 16 KiB bank at $C000-$FFFF, switch $8000-$BFFF),
    // verify bank 0 at $8000 -> $0014, then switch to PRG bank 1 and read $8000 -> $0011.
    code.push(0xa9, 0x80, 0x8d, 0x00, 0x80); // reset shift reg
    emitMmc1SerialWrite(0x8000, 0x0c); // Control = PRG mode 3 (fix last bank, switch $8000)
    emitMmc1SerialWrite(0xe000, 0x00); // PRG bank 0
    code.push(0xad, 0x00, 0x80, 0x85, NES_PROBE_CONSTANTS.BANK0_CHECK_ADDR); // LDA $8000; STA $14
    emitMmc1SerialWrite(0xe000, 0x01); // PRG bank 1 -> offset 0x4000 (0xC2)
    code.push(0xad, 0x00, 0x80, 0x85, NES_PROBE_CONSTANTS.BANK_MARKER_ADDR); // LDA $8000; STA $11
  } else if (mapper === 4) {
    // MMC3: select R6 = 8 KiB bank 0 -> read $8000 to $0014, then R6 = 8 KiB bank 2 -> read $8000 to $0011.
    code.push(
      0xa9, 0x06, 0x8d, 0x00, 0x80, // bank select R6 (PRG mode 0: $8000 switchable)
      0xa9, 0x00, 0x8d, 0x01, 0x80, // bank data = 0
      0xad, 0x00, 0x80, 0x85, NES_PROBE_CONSTANTS.BANK0_CHECK_ADDR, // LDA $8000; STA $14
      0xa9, 0x06, 0x8d, 0x00, 0x80, // bank select R6
      0xa9, 0x02, 0x8d, 0x01, 0x80, // bank data = 2 -> PRG offset 0x4000 (0xC2)
      0xad, 0x00, 0x80, 0x85, NES_PROBE_CONSTANTS.BANK_MARKER_ADDR, // LDA $8000; STA $11
      // Seed OAM sprite 0 (Y=16, tile=1, attr=0, X=16) and PPUCTRL=$88 (sprites=$1000, BG=$0000, NMI on)
      // so both cycle-accurate A12-edge MMC3 and scanline-based MMC3 clock the IRQ counter reliably.
      0xa9, 0x00, 0x8d, 0x03, 0x20, // OAMADDR = 0
      0xa9, 0x10, 0x8d, 0x04, 0x20, // Y = 16
      0xa9, 0x01, 0x8d, 0x04, 0x20, // tile = 1
      0xa9, 0x00, 0x8d, 0x04, 0x20, // attr = 0
      0xa9, 0x10, 0x8d, 0x04, 0x20, // X = 16
      0xa9, 0x88, 0x8d, 0x00, 0x20, // PPUCTRL = $88 (NMI on -> $E120 pure RTI; sprites $1000)
      0xa9, 0x1e, 0x8d, 0x01, 0x20, // PPUMASK = $1E (BG + sprites enabled)
      // Configure MMC3 scanline IRQ: latch=1, reload, enable, CLI
      0xa9, 0x01, 0x8d, 0x00, 0xc0, // $C000 = 1 (IRQ latch)
      0xa9, 0x00, 0x8d, 0x01, 0xc0, // $C001 = 0 (IRQ reload)
      0x8d, 0x01, 0xe0, // $E001 = 0 (IRQ enable)
      0x58, // CLI
    );
  } else if (mapper === 7) {
    // AxROM: switch 32 KiB PRG bank 0 -> read $8000 to $0014, then switch 32 KiB PRG bank 1 -> read $8000 to $0011.
    // Code is mirrored identically at PRG 0x6000 (bank 0 $E000) and PRG 0xE000 (bank 1 $E000),
    // so execution continues seamlessly across the full 32 KiB bank switch.
    code.push(
      0xa9, 0x00, 0x8d, 0x00, 0x80, // select 32 KiB PRG bank 0
      0xad, 0x00, 0x80, 0x85, NES_PROBE_CONSTANTS.BANK0_CHECK_ADDR, // LDA $8000; STA $14 (0xB1)
      0xa9, 0x01, 0x8d, 0x00, 0x80, // select 32 KiB PRG bank 1
      0xad, 0x00, 0x80, 0x85, NES_PROBE_CONSTANTS.BANK_MARKER_ADDR, // LDA $8000; STA $11 (0xD5)
    );
  } else {
    // NROM (Mapper 0) and other mappers: record $8000 marker directly
    code.push(
      0xad, 0x00, 0x80, // LDA $8000
      0x85, NES_PROBE_CONSTANTS.BANK0_CHECK_ADDR, // STA $14
      0x85, NES_PROBE_CONSTANTS.BANK_MARKER_ADDR, // STA $11
    );
  }

  const loopAddr = 0xe000 + code.length;
  code.push(0x4c, loopAddr & 0xff, (loopAddr >>> 8) & 0xff); // JMP loopAddr
  if (code.length > 0x100) {
    throw new Error(`NES probe reset code overflowed $E100 handler area (${code.length} bytes)`);
  }

  // IRQ handler at $E100 (for MMC3: acknowledge & disable IRQ via STA $E000, mark $0012 = 0x7E, INC $0013, RTI)
  const irqAddr = 0xe100;
  const irqHandler =
    mapper === 4
      ? [
          0x48, // PHA
          0x8d, 0x00, 0xe0, // STA $E000 (acknowledge & disable MMC3 IRQ)
          0xa9, NES_PROBE_CONSTANTS.MMC3_IRQ_EXPECTED, // LDA #$7E
          0x85, NES_PROBE_CONSTANTS.MMC3_IRQ_MARKER_ADDR, // STA $12
          0xe6, NES_PROBE_CONSTANTS.MMC3_IRQ_COUNT_ADDR, // INC $13
          0x68, // PLA
          0x40, // RTI
        ]
      : [0x40]; // RTI

  // Dedicated NMI handler at $E120 (pure RTI so VBlank NMI can never trigger IRQ sentinel)
  const nmiAddr = 0xe120;

  // Mirror code + handlers + vectors in BOTH 32 KiB bank 0 ($6000 -> $E000) and last 8 KiB bank ($E000)
  // so every mapper's power-on & post-switch PRG mapping executes identically at $E000.
  for (const bankOffset of [0x6000, 0xe000]) {
    prg.set(code, bankOffset);
    prg.set(irqHandler, bankOffset + 0x100);
    prg[bankOffset + 0x120] = 0x40; // NMI handler: pure RTI
    // NMI ($FFFA) -> $E120
    prg[bankOffset + 0x1ffa] = nmiAddr & 0xff;
    prg[bankOffset + 0x1ffb] = (nmiAddr >>> 8) & 0xff;
    // RESET ($FFFC) -> $E000
    prg[bankOffset + 0x1ffc] = 0x00;
    prg[bankOffset + 0x1ffd] = 0xe0;
    // IRQ ($FFFE) -> $E100
    prg[bankOffset + 0x1ffe] = irqAddr & 0xff;
    prg[bankOffset + 0x1fff] = (irqAddr >>> 8) & 0xff;
  }

  const chr = new Uint8Array(chrBanks8k * 8192);
  for (let i = 0; i < chr.length; i += 16) {
    // Distinct non-zero 2bpp tile data across CHR banks
    chr[i] = 0xff;
    chr[i + 8] = i < 8192 ? 0xaa : 0x55;
  }

  const out = new Uint8Array(header.length + prg.length + chr.length);
  out.set(header, 0);
  out.set(prg, header.length);
  out.set(chr, header.length + prg.length);
  return out;
}

/**
 * Clean-room minimal valid GBA ARM7TDMI ROM setting `DISPCNT` (`0x04000000`) to
 * Mode 5 (`0x0405`, BG2 enabled + 160×128 BGR555 bitmap) and writing `colorBgr555`
 * (default `0x001F` = pure red) to VRAM `0x06000000`.
 */
export function buildMinimalGbaMode5Rom({ colorBgr555 = 0x001f } = {}) {
  const rom = new Uint8Array(1024);
  const w32 = (off, v) => {
    rom[off] = v & 0xff;
    rom[off + 1] = (v >>> 8) & 0xff;
    rom[off + 2] = (v >>> 16) & 0xff;
    rom[off + 3] = (v >>> 24) & 0xff;
  };

  // Entry branch at 0x000: B 0x0C0 -> offset = (0xC0 - 0x08) >> 2 = 0x2E
  w32(0x000, 0xea00002e);
  // Fixed GBA header value 0x96 at 0xB2
  rom[0xb2] = 0x96;
  // Complement checksum at 0xBD
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i += 1) {
    chk = (chk - rom[i]) & 0xff;
  }
  rom[0xbd] = (chk - 0x19) & 0xff;

  const col = colorBgr555 & 0x7fff;
  const colLo = col & 0xff;
  const colHi = (col >>> 8) & 0x7f;

  // ARM7TDMI instructions at 0x0C0 (0x080000C0):
  // MOV  R0, #0x04000000       (E3A00301) ; I/O base
  // MOV  R1, #0x0400           (E3A01B01) ; BG2 enable
  // ORR  R1, R1, #0x05         (E3811005) ; Mode 5 -> DISPCNT = 0x0405
  // STRH R1, [R0, #0]          (E1C010B0) ; write DISPCNT
  // MOV  R2, #0x06000000       (E3A02406) ; VRAM base
  // MOV  R3, #colLo            (E3A03000 | colLo)
  // ORR  R3, R3, #(colHi << 8) (E3833C00 | colHi)
  // STRH R3, [R2, #0]          (E1C230B0) ; pixel (0, 0)
  // STRH R3, [R2, #2]          (E1C230B2) ; pixel (1, 0)
  // STRH R3, [R2, #4]          (E1C230B4) ; pixel (2, 0)
  // STRH R3, [R2, #6]          (E1C230B6) ; pixel (3, 0)
  // B .                        (EAFFFFFE)
  const insns = [
    0xe3a00301,
    0xe3a01b01,
    0xe3811005,
    0xe1c010b0,
    0xe3a02406,
    0xe3a03000 | colLo,
    0xe3833c00 | colHi,
    0xe1c230b0,
    0xe1c230b2,
    0xe1c230b4,
    0xe1c230b6,
    0xeafffffe,
  ];
  insns.forEach((word, idx) => w32(0x0c0 + idx * 4, word));
  return rom;
}
