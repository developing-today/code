// Private data is scoped by the authenticated ID, never by a URL, an
// untrusted filename or the public graph. Small writes stay in one SQLite
// transaction. Large flights and chunked >32 MiB saves stream to R2 keys
// before the head moves, supporting HTTP 206 Range reads and safe tombstone GC.
export const savePath = "/try/store/saves";
export const saveInternal = "/internal/private-saves";
// One owner's saves live in one Durable Object ("legacy") or, for owners
// whose first save came after #27758, across SAVE_SHARDS objects chosen by
// hashing kind and name ("sharded"). Shard 0 is the original object, which
// also records the placement. Nothing is moved: an owner with any data in the
// original object stays legacy, so existing saves are never relocated.
export const SAVE_SHARDS = 16;
const shardHeader = "x-private-shard";
const placementHeader = "x-private-placement";
const tenant = (store, owner, shard = 0) =>
  store.idFromName("private-saves-v1-" + owner + (shard ? ":" + shard : ""));
// FNV-1a over the UTF-8 bytes of kind, a newline and name.
export function saveShard(kind, name) {
  let h = 0x811c9dc5;
  for (const b of utf8.encode(kind + "\n" + name)) h = Math.imul(h ^ b, 0x01000193) >>> 0;
  return h % SAVE_SHARDS;
}
// A sharded object mints upload IDs that start with its shard number, so later
// upload calls, which carry no name, reach the object holding the staging rows.
const uploadShard = id => Number.parseInt(id.slice(0, 2), 16) % SAVE_SHARDS;
const mintUpload = shard => shard.toString(16).padStart(2, "0") + crypto.randomUUID().slice(2);
const placements = new Map();
const maxCachedPlacements = 4096;
const objectKey = (state, rev) => "launchpad-private/v1/" + state.id.toString() + "/" + rev;
const chunkObjectKey = (state, chunkId) => "launchpad-private/v1/" + state.id.toString() + "/chunks/" + chunkId;
const MiB = 1024 * 1024;
const GiB = 1024 * MiB;
const maxObject = 32 * MiB, maxTotal = 512 * MiB, maxNames = 65536, page = 200;
export const maxChunkBytes = 8 * MiB;
export const defaultChunkBytes = 4 * MiB;
export const VERIFY_LEAF_BYTES = 64 * 1024;
export const maxChunkedObject = 2 * GiB;
export const maxChunkedTotal = 5 * GiB;
const maxStagingBytes = 2 * GiB;
const maxPendingUploads = 32;
const maxChunkRateBytes = 4 * GiB;
const uploadTtlMs = 30 * 60_000;
export const MIN_REPLAY_GRACE_MS = 300_000;
export const DEFAULT_TOMBSTONE_GRACE_MS = 7 * 86400_000;
const TOMBSTONE_ALARM_THRESHOLD = 16;
// One alarm reclaims at most this many tombstones. A single sweep of 65,536
// took 19.5 to 25.6 s, close to the 30 s alarm budget; 4,096 is about 1.2 s.
// The alarm re-arms a minute later while more remain (#27758).
export const TOMBSTONE_SWEEP_STEP = 4096;

const noDataHash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
const json = (data, status = 200, extraHeaders = null) =>
  Response.json(data, { status, headers: extraHeaders ? { ...headers, ...extraHeaders } : headers });
const fail = (status, error, extraHeaders = null) => json({ error }, status, extraHeaders);
const invalid = () => fail(400, "Invalid save request.");
const unavailable = () => fail(503, "Cannot verify or store this save. Keep your local copy.");
const quota = () => fail(413, "Save space for this ID is full.");
const utf8 = new TextEncoder();
const hex = bytes => Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("");
const sha = async bytes => hex(await crypto.subtle.digest("SHA-256", bytes));
const toUint8 = v => (v instanceof Uint8Array ? v : v instanceof ArrayBuffer ? new Uint8Array(v) : ArrayBuffer.isView(v) ? new Uint8Array(v.buffer, v.byteOffset, v.byteLength) : null);
function bytesEqualAt(haystack, offset, needle) {
  if (offset + needle.length > haystack.length) return false;
  let diff = 0;
  for (let i = 0; i < needle.length; i++) diff |= haystack[offset + i] ^ needle[i];
  return diff === 0;
}
async function computeSha256Leaves(bytes, leafBytes = VERIFY_LEAF_BYTES) {
  if (bytes.byteLength <= leafBytes) return null;
  const count = Math.ceil(bytes.byteLength / leafBytes);
  const out = new Uint8Array(count * 32);
  const batchSize = 8;
  for (let i = 0; i < count; i += batchSize) {
    const endIdx = Math.min(count, i + batchSize);
    const jobs = [];
    for (let j = i; j < endIdx; j++) {
      const off = j * leafBytes;
      const slice = bytes.subarray(off, Math.min(bytes.byteLength, off + leafBytes));
      jobs.push(crypto.subtle.digest("SHA-256", slice));
    }
    const digests = await Promise.all(jobs);
    for (let j = 0; j < digests.length; j++) {
      out.set(new Uint8Array(digests[j]), (i + j) * 32);
    }
  }
  return out;
}
const validOwner = id => typeof id === "string" && /^u-[a-f0-9]{64}$/.test(id) && id !== "u-" + "0".repeat(64);
const validName = name => typeof name === "string" && name.length > 0 && name.length <= 512 &&
  !/[\u0000-\u001f\u007f\ud800-\udfff]/u.test(name);
const revision = s => typeof s === "string" && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(s);
const validSha256 = s => typeof s === "string" && /^[a-f0-9]{64}$/.test(s);
const validBlake3 = s => typeof s === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(s);

function parseRangeHeader(header, totalSize) {
  if (header == null) return { range: null };
  if (typeof header !== "string") return { error: 400 };
  const m = /^bytes=(.+)$/i.exec(header.trim());
  if (!m) return { error: 400 };
  const spec = m[1].trim();
  if (spec.includes(",")) return { error: 416 };
  const parts = /^(\d*)-(\d*)$/.exec(spec);
  if (!parts || (parts[1] === "" && parts[2] === "")) return { error: 400 };
  if (parts[1] === "") {
    const suffix = Number(parts[2]);
    if (!Number.isSafeInteger(suffix) || suffix < 0) return { error: 400 };
    if (suffix === 0 || totalSize === 0) return { error: 416 };
    return { range: { start: Math.max(0, totalSize - suffix), end: totalSize - 1 } };
  }
  const start = Number(parts[1]);
  if (!Number.isSafeInteger(start) || start < 0) return { error: 400 };
  if (parts[2] === "") {
    if (start >= totalSize || totalSize === 0) return { error: 416 };
    return { range: { start, end: totalSize - 1 } };
  }
  const end = Number(parts[2]);
  if (!Number.isSafeInteger(end) || end < 0) return { error: 400 };
  if (start > end || start >= totalSize || totalSize === 0) return { error: 416 };
  return { range: { start, end: Math.min(end, totalSize - 1) } };
}

function command(header) {
  if (!header || header.length > 8192) return;
  let c;
  try { c = JSON.parse(decodeURIComponent(header)); } catch { return; }
  if (!validOwner(c?.owner) || !["app", "sprite", "notebook", "flight"].includes(c.kind)) return;
  if (c.op === "list") return c.cursor == null || validName(c.cursor) ? c : undefined;
  if (c.op === "quota") return c;
  if (c.op === "compact") {
    if (c.graceMs !== undefined && (!Number.isSafeInteger(c.graceMs) || c.graceMs < 0)) return;
    if (c.limit !== undefined && (!Number.isSafeInteger(c.limit) || c.limit < 1 || c.limit > 1000)) return;
    return c;
  }
  if (c.op === "upload_part") {
    if (!revision(c.uploadId) || !Number.isSafeInteger(c.idx) || c.idx < 0) return;
    if (c.hash !== undefined && !validSha256(c.hash)) return;
    if (c.blake3 !== undefined && !validBlake3(c.blake3)) return;
    return c;
  }
  if (c.op === "upload_status" || c.op === "upload_abort") {
    return revision(c.uploadId) ? c : undefined;
  }
  if (!validName(c.name)) return;
  if (c.op === "read") {
    if (!revision(c.rev)) return;
    if (c.range !== undefined && typeof c.range !== "string") return;
    if (c.offset !== undefined && (!Number.isSafeInteger(c.offset) || c.offset < 0)) return;
    if (c.length !== undefined && (!Number.isSafeInteger(c.length) || c.length < 0)) return;
    return c;
  }
  if (c.op === "upload_init") {
    if (c.base !== null && !revision(c.base)) return;
    if (!Number.isSafeInteger(c.totalSize) || c.totalSize < 0 || c.totalSize > maxChunkedObject) return;
    const cb = c.chunkBytes ?? defaultChunkBytes;
    if (!Number.isSafeInteger(cb) || cb < 1024 || cb > maxChunkBytes) return;
    if (Math.ceil(c.totalSize / cb) > 2048) return;
    if (!validSha256(c.hash) && !validBlake3(c.hash)) return;
    if (c.format !== undefined && !["raw", "id.blob/v1", "id.file-tree/v1"].includes(c.format)) return;
    return { ...c, chunkBytes: cb };
  }
  if (c.op === "upload_commit") {
    return revision(c.uploadId) && (c.base === null || revision(c.base)) ? c : undefined;
  }
  if (!["write", "remove"].includes(c.op) || (c.base !== null && !revision(c.base))) return;
  if (c.op === "write" && c.hash !== undefined && !validSha256(c.hash)) return;
  return c;
}

export async function routeSaves(request, store, actor) {
  const url = new URL(request.url);
  const header = request.headers.get("x-id-save");
  const isReadMethod = request.method === "GET" || request.method === "HEAD";
  const sameSite = request.headers.get("sec-fetch-site") === "same-origin" || request.headers.get("origin") === url.origin;
  if (request.method !== "POST" && !(isReadMethod && header && sameSite)) {
    return fail(405, "Use POST.");
  }
  if (!actor || actor.guest || !validOwner(actor.id)) return fail(401, "A save ID is required.");
  if (request.method === "POST") {
    if (request.headers.get("origin") !== url.origin ||
        request.headers.get("content-type")?.split(";")[0] !== "application/octet-stream")
      return fail(403, "Save from this site.");
  } else if (!sameSite) {
    return fail(403, "Save from this site.");
  }
  const c = command(header);
  if (!c) return invalid();
  if (isReadMethod && !["read", "list", "quota", "upload_status"].includes(c.op)) {
    return fail(405, "Use POST.");
  }
  if (request.method === "HEAD" && c.op !== "read") {
    return fail(405, "Use GET or POST.");
  }
  if (actor.id !== c.owner) return fail(403, "Save ID changed. Reload to continue.");
  let size = 0;
  if (!isReadMethod) {
    const rawCl = request.headers.get("content-length");
    if (rawCl == null) size = request.body ? NaN : 0;
    else size = /^(?:0|[1-9]\d*)$/.test(rawCl.trim()) ? Number(rawCl.trim()) : NaN;
  }
  const maxBody = c.op === "upload_part" ? maxChunkBytes : maxObject;
  const expectsBody = c.op === "write" || c.op === "upload_part";
  if (!Number.isSafeInteger(size) || size < 0 || size > maxBody || (size && !request.body) ||
      (!expectsBody && size > 0)) return fail(413, "Unexpected save size.");
  if (c.op === "write" && size > MiB && !c.hash) return invalid();

  const fwdHeaders = {
    "x-id-save": header,
    "x-private-owner": actor.id,
    "x-private-length": String(size),
  };
  const range = request.headers.get("range");
  if (range) fwdHeaders.range = range;
  const ifRange = request.headers.get("if-range");
  if (ifRange) fwdHeaders["if-range"] = ifRange;
  const mode = await ownerPlacement(store, actor.id);
  if (!mode) return unavailable();
  const send = (shard, withBody = false) =>
    store.get(tenant(store, actor.id, shard)).fetch("https://saves.internal" + saveInternal, {
      method: request.method,
      body: withBody && size ? request.body : null,
      headers: { ...fwdHeaders, [shardHeader]: String(shard) },
    });
  if (mode === "legacy") return send(0, true);
  if (c.op === "list" || c.op === "quota" || c.op === "compact") {
    const all = Array.from({ length: SAVE_SHARDS }, (_, i) => i);
    const responses = await Promise.all(all.map(i => send(i)));
    const bad = responses.find(r => !r.ok);
    if (bad) return bad;
    const bodies = await Promise.all(responses.map(r => r.json()));
    if (c.op === "list") return mergeLists(bodies);
    const quota = sumQuotas(bodies.map(b => b.quota));
    if (c.op === "quota") return json({ quota });
    return json({
      reclaimedNames: bodies.reduce((n, b) => n + b.reclaimedNames, 0),
      reclaimedBytes: bodies.reduce((n, b) => n + b.reclaimedBytes, 0),
      quota,
    });
  }
  const byUpload = c.op.startsWith("upload_") && c.op !== "upload_init";
  return send(byUpload ? uploadShard(c.uploadId) : saveShard(c.kind, c.name), true);
}

// The placement never changes once recorded, so each isolate asks once.
async function ownerPlacement(store, owner) {
  const known = placements.get(owner);
  if (known) return known;
  let mode;
  try {
    const response = await store.get(tenant(store, owner)).fetch("https://saves.internal" + saveInternal, {
      method: "GET",
      headers: { "x-private-owner": owner, [placementHeader]: "probe" },
    });
    if (response.ok) mode = (await response.json()).placement;
  } catch {
    return null;
  }
  if (mode !== "legacy" && mode !== "sharded") return null;
  if (placements.size >= maxCachedPlacements) placements.delete(placements.keys().next().value);
  placements.set(owner, mode);
  return mode;
}

// SQLite orders names by UTF-8 bytes, which matches code point order.
function compareNames(a, b) {
  for (let i = 0, j = 0; i < a.length && j < b.length; ) {
    const x = a.codePointAt(i), y = b.codePointAt(j);
    if (x !== y) return x - y;
    i += x > 0xffff ? 2 : 1;
    j += y > 0xffff ? 2 : 1;
  }
  return a.length - b.length;
}

// Every shard returns its first page after the cursor, so the first `page`
// names of the union are the first `page` names overall.
function mergeLists(bodies) {
  const items = bodies.flatMap(b => b.items).sort((a, b) => compareNames(a.name, b.name));
  const more = items.length > page || bodies.some(b => b.cursor != null);
  const result = { items: items.slice(0, page), cursor: more ? items[page - 1].name : null };
  const times = bodies.map(b => b.serverTime).filter(t => t !== undefined);
  if (times.length) result.serverTime = Math.min(...times);
  return json(result);
}

function sumQuotas(quotas) {
  const sum = key => quotas.reduce((n, q) => n + q[key], 0);
  return {
    names: sum("names"),
    maxNames: maxNames * SAVE_SHARDS,
    bytes: sum("bytes"),
    maxTotal: maxTotal * SAVE_SHARDS,
    chunkedBytes: sum("chunkedBytes"),
    maxChunkedTotal: maxChunkedTotal * SAVE_SHARDS,
    maxObject,
    maxChunkedObject,
    tombstones: sum("tombstones"),
    shards: SAVE_SHARDS,
  };
}

// The original object records the owner's placement on first use. A probe
// from a current worker places a fresh owner across shards. A request without
// a shard number comes from a worker that predates sharding, so it keeps the
// owner in one object.
function placement(sql, freshMayShard) {
  sql.exec("CREATE TABLE IF NOT EXISTS save_placement (slot INTEGER PRIMARY KEY, mode TEXT NOT NULL)");
  const known = sql.exec("SELECT mode FROM save_placement WHERE slot=1").toArray()[0];
  if (known) return known.mode;
  const used = sql.exec(
    "SELECT EXISTS(SELECT 1 FROM save_heads) OR EXISTS(SELECT 1 FROM save_uploads) OR " +
    "(SELECT names + bytes FROM save_usage WHERE slot=1) > 0 AS used",
  ).toArray()[0].used;
  const mode = freshMayShard && !used ? "sharded" : "legacy";
  sql.exec("INSERT INTO save_placement VALUES(1,?)", mode);
  return mode;
}

function belongs(c, shard) {
  if (c.op === "list" || c.op === "quota" || c.op === "compact") return true;
  if (c.op.startsWith("upload_") && c.op !== "upload_init") return uploadShard(c.uploadId) === shard;
  return saveShard(c.kind, c.name) === shard;
}

function createTables(sql) {
  sql.exec("CREATE TABLE IF NOT EXISTS save_heads (" +
    "kind TEXT, name TEXT, rev TEXT UNIQUE, prior TEXT, hash TEXT, size INTEGER, updated INTEGER, deleted INTEGER, " +
    "PRIMARY KEY(kind,name))");
  sql.exec("CREATE INDEX IF NOT EXISTS save_heads_gc ON save_heads(deleted, updated) WHERE deleted = 1");
  sql.exec("CREATE TABLE IF NOT EXISTS save_bodies (rev TEXT PRIMARY KEY, data BLOB NOT NULL)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_usage (slot INTEGER PRIMARY KEY, names INTEGER, bytes INTEGER)");
  sql.exec("INSERT OR IGNORE INTO save_usage VALUES(1,0,0)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_rates (minute INTEGER PRIMARY KEY, n INTEGER, bytes INTEGER)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_retired (rev TEXT PRIMARY KEY, size INTEGER, expires INTEGER)");
  // Additive chunked R2 manifest tables (keep original 5 tables' column counts 100% intact).
  sql.exec("CREATE TABLE IF NOT EXISTS save_chunk_usage (slot INTEGER PRIMARY KEY, bytes INTEGER)");
  sql.exec("INSERT OR IGNORE INTO save_chunk_usage VALUES(1,0)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_chunk_rates (minute INTEGER PRIMARY KEY, n INTEGER, bytes INTEGER)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_chunk_heads (rev TEXT PRIMARY KEY, chunk_count INTEGER, chunk_bytes INTEGER, format TEXT)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_chunks (" +
    "chunk_key TEXT PRIMARY KEY, sha256 TEXT NOT NULL, blake3 TEXT, size INTEGER NOT NULL, " +
    "refcount INTEGER NOT NULL DEFAULT 0, expires INTEGER)");
  sql.exec("CREATE INDEX IF NOT EXISTS save_chunks_exp ON save_chunks(refcount, expires)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_parts (" +
    "rev TEXT NOT NULL, idx INTEGER NOT NULL, offset INTEGER NOT NULL, size INTEGER NOT NULL, " +
    "sha256 TEXT NOT NULL, blake3 TEXT, chunk_key TEXT NOT NULL, PRIMARY KEY(rev, idx))");
  sql.exec("CREATE INDEX IF NOT EXISTS save_parts_range ON save_parts(rev, offset, size)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_uploads (" +
    "upload_id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, base TEXT, " +
    "total_size INTEGER NOT NULL, chunk_bytes INTEGER NOT NULL, hash TEXT NOT NULL, format TEXT, " +
    "created INTEGER NOT NULL, expires INTEGER NOT NULL)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_retired_chunks (chunk_key TEXT PRIMARY KEY, size INTEGER, expires INTEGER)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_chunk_leaves (chunk_key TEXT PRIMARY KEY, leaf_bytes INTEGER NOT NULL, hashes BLOB NOT NULL)");
}

function admit(sql, size, isChunkedR2 = false) {
  const minute = Math.floor(Date.now() / 60000);
  sql.exec("DELETE FROM save_rates WHERE minute<>?", minute);
  if (isChunkedR2) {
    sql.exec("DELETE FROM save_chunk_rates WHERE minute<>?", minute);
    const okOps = sql.exec("INSERT INTO save_rates VALUES(?,1,0) ON CONFLICT(minute) DO UPDATE SET " +
      "n=n+1 WHERE n<2400 RETURNING n", minute).toArray().length === 1;
    if (!okOps) return false;
    return sql.exec("INSERT INTO save_chunk_rates VALUES(?,1,?) ON CONFLICT(minute) DO UPDATE SET " +
      "n=n+1, bytes=bytes+excluded.bytes WHERE n<2400 AND bytes+excluded.bytes<=? RETURNING n",
      minute, size, maxChunkRateBytes).toArray().length === 1;
  }
  return sql.exec("INSERT INTO save_rates VALUES(?,1,?) ON CONFLICT(minute) DO UPDATE SET " +
    "n=n+1, bytes=bytes+excluded.bytes WHERE n<2400 AND bytes+excluded.bytes<=? RETURNING n",
    minute, size, 256 * MiB).toArray().length === 1;
}

const head = (sql, c) => sql.exec("SELECT * FROM save_heads WHERE kind=? AND name=?", c.kind, c.name).toArray()[0];
const item = row => row ? {
  name: row.name, rev: row.rev, hash: row.hash, size: row.size, updated: row.updated, deleted: !!row.deleted,
} : null;
const conflict = row => json({ item: item(row) }, 409);

function quotaInfo(sql) {
  const usage = sql.exec("SELECT names,bytes FROM save_usage WHERE slot=1").toArray()[0] ?? { names: 0, bytes: 0 };
  const chunked = sql.exec("SELECT bytes FROM save_chunk_usage WHERE slot=1").toArray()[0] ?? { bytes: 0 };
  const tombstones = sql.exec("SELECT count(*) n FROM save_heads WHERE deleted=1").toArray()[0]?.n ?? 0;
  return {
    names: usage.names,
    maxNames,
    bytes: usage.bytes,
    maxTotal,
    chunkedBytes: chunked.bytes,
    maxChunkedTotal,
    maxObject,
    maxChunkedObject,
    tombstones,
  };
}

function list(sql, c) {
  const rows = sql.exec("SELECT * FROM save_heads WHERE kind=? AND name>? ORDER BY name LIMIT ?",
    c.kind, c.cursor ?? "", page + 1).toArray();
  const cursor = rows.length > page ? rows[page - 1].name : null;
  // Lease age must use the same clock that stamped save_heads.updated.
  // Ordinary list responses keep their original shape.
  const result = { items: rows.slice(0, page).map(item), cursor };
  if (c.includeServerTime === true) result.serverTime = Date.now();
  return json(result);
}

function compactTombstones(sql, now, { graceMs = DEFAULT_TOMBSTONE_GRACE_MS, limit = 256, minGraceMs = MIN_REPLAY_GRACE_MS } = {}) {
  const effectiveGrace = Math.max(minGraceMs, graceMs);
  const cutoff = now - effectiveGrace;
  const rows = sql.exec(
    `SELECT h.kind, h.name, h.rev, h.prior FROM save_heads h INDEXED BY save_heads_gc
     WHERE h.deleted = 1 AND h.updated <= ?
       AND NOT EXISTS (SELECT 1 FROM save_parts p WHERE p.rev = h.rev)
       AND NOT EXISTS (SELECT 1 FROM save_parts p WHERE p.rev = h.prior)
       AND NOT EXISTS (SELECT 1 FROM save_retired r WHERE r.rev = h.rev)
       AND NOT EXISTS (SELECT 1 FROM save_retired r WHERE r.rev = h.prior)
     ORDER BY h.updated ASC LIMIT ?`,
    cutoff, limit,
  ).toArray();
  if (!rows.length) return { reclaimedNames: 0, reclaimedBytes: 0 };
  let reclaimedBytes = 0;
  const byKind = new Map();
  for (const r of rows) {
    reclaimedBytes += 256 + utf8.encode(r.name).byteLength;
    let list = byKind.get(r.kind);
    if (!list) byKind.set(r.kind, (list = []));
    list.push(r.name);
  }
  for (const [kind, names] of byKind) {
    for (let i = 0; i < names.length; i += 80) {
      const slice = names.slice(i, i + 80);
      sql.exec(
        `DELETE FROM save_heads WHERE kind=? AND deleted=1 AND name IN (${slice.map(() => "?").join(",")})`,
        kind, ...slice,
      );
    }
  }
  sql.exec("UPDATE save_usage SET names = max(0, names - ?), bytes = max(0, bytes - ?) WHERE slot=1",
    rows.length, reclaimedBytes);
  return { reclaimedNames: rows.length, reclaimedBytes };
}

async function read(state, bucket, row, c, request) {
  if (!row || row.rev !== c.rev) return conflict(row);
  if (row.deleted) return fail(404, "This save was removed.");
  const { sql } = state.storage;
  const chunkHead = sql.exec("SELECT * FROM save_chunk_heads WHERE rev=?", row.rev).toArray()[0];

  let rangeSpec = request?.headers?.get("range") ?? c.range ?? null;
  let hasOffsetRange = c.offset !== undefined || c.length !== undefined;
  const ifRange = request?.headers?.get("if-range");
  if (ifRange != null && (rangeSpec != null || hasOffsetRange)) {
    const expectedTag = `"${row.rev}"`;
    if (ifRange.trim() !== expectedTag) {
      rangeSpec = null;
      hasOffsetRange = false;
    }
  }

  let parsedRange = null;
  if (rangeSpec != null) {
    const res = parseRangeHeader(rangeSpec, row.size);
    if (res.error === 416) {
      return fail(416, "Requested range not satisfiable.", { "content-range": `bytes */${row.size}`, "accept-ranges": "bytes" });
    }
    if (res.error) return fail(400, "Invalid Range header.");
    parsedRange = res.range;
  } else if (hasOffsetRange) {
    const off = c.offset ?? 0;
    const len = c.length ?? (row.size - off);
    if (row.size === 0 || off >= row.size || len === 0) {
      return fail(416, "Requested range not satisfiable.", { "content-range": `bytes */${row.size}`, "accept-ranges": "bytes" });
    }
    parsedRange = { start: off, end: Math.min(off + len - 1, row.size - 1) };
  }

  const isPartial = parsedRange !== null;
  const start = parsedRange ? parsedRange.start : 0;
  const end = parsedRange ? parsedRange.end : row.size - 1;
  const contentLen = row.size === 0 ? 0 : end - start + 1;
  const respHeaders = {
    ...headers,
    "content-type": "application/octet-stream",
    "content-security-policy": "default-src 'none'; sandbox",
    "accept-ranges": "bytes",
    "etag": `"${row.rev}"`,
    "content-length": String(contentLen),
    ...(isPartial ? { "content-range": `bytes ${start}-${end}/${row.size}` } : {}),
  };

  if (request?.method === "HEAD") {
    return new Response(null, { status: isPartial ? 206 : 200, headers: respHeaders });
  }

  if (chunkHead) {
    if (row.size === 0) {
      return new Response(new Uint8Array(), { status: 200, headers: respHeaders });
    }
    const parts = sql.exec(
      "SELECT idx, offset, size, sha256, chunk_key FROM save_parts WHERE rev=? AND offset <= ? AND (offset + size) > ? ORDER BY idx ASC",
      row.rev, end, start,
    ).toArray();
    if (!parts.length || parts[0].offset > start) return unavailable();
    for (let i = 1; i < parts.length; i++) {
      if (parts[i].offset !== parts[i - 1].offset + parts[i - 1].size) return unavailable();
    }
    if (parts.at(-1).offset + parts.at(-1).size <= end) return unavailable();

    const readPartSlice = async (p) => {
      const localStart = Math.max(0, start - p.offset);
      const localEnd = Math.min(p.size, end + 1 - p.offset);
      const sliceLen = localEnd - localStart;
      if (sliceLen < p.size) {
        const leafRow = sql.exec("SELECT leaf_bytes, hashes FROM save_chunk_leaves WHERE chunk_key=?", p.chunk_key).toArray()[0];
        const hashes = leafRow ? toUint8(leafRow.hashes) : null;
        const leafBytes = leafRow?.leaf_bytes ?? 0;
        const expectedLeaves = leafBytes > 0 ? Math.ceil(p.size / leafBytes) : 0;
        if (hashes && expectedLeaves > 0 && hashes.byteLength === expectedLeaves * 32) {
          const firstLeaf = Math.floor(localStart / leafBytes);
          const lastLeaf = Math.floor((localEnd - 1) / leafBytes);
          const alignedStart = firstLeaf * leafBytes;
          const alignedEnd = Math.min(p.size, (lastLeaf + 1) * leafBytes);
          const alignedLen = alignedEnd - alignedStart;
          if (alignedLen < p.size) {
            const obj = await bucket.get(p.chunk_key, { range: { offset: alignedStart, length: alignedLen } });
            if (!obj) return null;
            const rawBuf = obj.body ? await new Response(obj.body).arrayBuffer() : await obj.arrayBuffer?.();
            if (!rawBuf) return null;
            let aligned = new Uint8Array(rawBuf);
            if (aligned.length === p.size && alignedLen < p.size) {
              aligned = aligned.subarray(alignedStart, alignedEnd);
            }
            if (aligned.length !== alignedLen) return null;
            for (let li = firstLeaf; li <= lastLeaf; li++) {
              const leafOff = (li - firstLeaf) * leafBytes;
              const leafLen = Math.min(leafBytes, alignedLen - leafOff);
              const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", aligned.subarray(leafOff, leafOff + leafLen)));
              if (!bytesEqualAt(hashes, li * 32, digest)) return null;
            }
            return aligned.subarray(localStart - alignedStart, localEnd - alignedStart);
          }
        }
      }
      const obj = await bucket.get(p.chunk_key);
      if (!obj) return null;
      const buf = obj.body ? await new Response(obj.body).arrayBuffer() : await obj.arrayBuffer?.();
      if (!buf || buf.byteLength !== p.size) return null;
      const actualSha = await sha(buf);
      if (actualSha !== p.sha256) return null;
      const bytes = new Uint8Array(buf);
      return bytes.subarray(localStart, localEnd);
    };

    const firstSlice = await readPartSlice(parts[0]);
    if (!firstSlice) return unavailable();
    let idx = 0;
    const stream = new ReadableStream({
      async pull(controller) {
        if (idx === 0) {
          idx = 1;
          controller.enqueue(firstSlice);
          if (parts.length === 1) controller.close();
          return;
        }
        if (idx >= parts.length) { controller.close(); return; }
        const slice = await readPartSlice(parts[idx++]);
        if (!slice) { controller.error(new Error("Corrupt chunk")); return; }
        controller.enqueue(slice);
        if (idx >= parts.length) controller.close();
      },
    });
    return new Response(stream, { status: isPartial ? 206 : 200, headers: respHeaders });
  }

  let body;
  if (row.size <= MiB) {
    body = sql.exec("SELECT data FROM save_bodies WHERE rev=?", row.rev).toArray()[0]?.data;
    if (body?.byteLength !== row.size || await sha(body) !== row.hash) return unavailable();
    if (isPartial) {
      const u = new Uint8Array(body).subarray(start, end + 1);
      body = u.slice().buffer;
    }
  } else {
    if (!isPartial) {
      const obj = await bucket.get(objectKey(state, row.rev));
      if (!obj?.body || obj.size !== row.size || hex(obj.checksums?.sha256) !== row.hash) return unavailable();
      body = obj.body;
    } else {
      const obj = await bucket.get(objectKey(state, row.rev), { range: { offset: start, length: contentLen } });
      if (!obj) return unavailable();
      const rawBuf = obj.body ? await new Response(obj.body).arrayBuffer() : await obj.arrayBuffer?.();
      if (!rawBuf) return unavailable();
      let bytes = new Uint8Array(rawBuf);
      if (bytes.length === row.size && contentLen < row.size) {
        bytes = bytes.subarray(start, end + 1);
      }
      if (bytes.length !== contentLen) return unavailable();
      body = bytes;
    }
  }
  return new Response(body, { status: isPartial ? 206 : 200, headers: respHeaders });
}

// The same commit that publishes a new head removes its staging lease and
// retires any old object. Cancellation leaves a bounded, expiring lease.
async function schedule(storage, at = Date.now() + 60000) {
  if (storage.setAlarm && !await storage.getAlarm()) {
    await storage.put("private-save-tenant", true);
    await storage.setAlarm(at);
  }
}

export async function sweepSaves(state, bucket, now = Date.now(), options = {}) {
  const storage = state.storage;
  if (!await storage.get("private-save-tenant")) return false;
  const sql = storage.sql;
  createTables(sql);
  // Arm the retry first. A failed R2 delete never loses its SQLite receipt.
  await storage.setAlarm(now + 60000);
  for (const { rev } of sql.exec("SELECT rev FROM save_retired WHERE expires<=? LIMIT 64", now).toArray()) {
    try {
      await bucket.delete(objectKey(state, rev));
      sql.exec("DELETE FROM save_retired WHERE rev=?", rev);
    } catch {
      break;
    }
  }
  // Sweep expired staged chunked uploads and move orphan unreferenced chunks into retired queue.
  for (const { upload_id } of sql.exec("SELECT upload_id FROM save_uploads WHERE expires<=? LIMIT 32", now).toArray()) {
    storage.transactionSync(() => {
      const parts = sql.exec("SELECT chunk_key FROM save_parts WHERE rev=?", upload_id).toArray();
      sql.exec("DELETE FROM save_parts WHERE rev=?", upload_id);
      sql.exec("DELETE FROM save_uploads WHERE upload_id=?", upload_id);
      for (const { chunk_key } of parts) {
        const chunk = sql.exec("SELECT size, refcount FROM save_chunks WHERE chunk_key=?", chunk_key).toArray()[0];
        if (chunk && chunk.refcount <= 0) {
          sql.exec("DELETE FROM save_chunks WHERE chunk_key=?", chunk_key);
          sql.exec("DELETE FROM save_chunk_leaves WHERE chunk_key=?", chunk_key);
          sql.exec("INSERT OR IGNORE INTO save_retired_chunks VALUES(?,?,0)", chunk_key, chunk.size);
        }
      }
    });
  }
  for (const { chunk_key, size } of sql.exec(
    "SELECT chunk_key, size FROM save_chunks WHERE refcount<=0 AND expires IS NOT NULL AND expires<=? LIMIT 64", now,
  ).toArray()) {
    sql.exec("DELETE FROM save_chunks WHERE chunk_key=? AND refcount<=0", chunk_key);
    sql.exec("DELETE FROM save_chunk_leaves WHERE chunk_key=?", chunk_key);
    sql.exec("INSERT OR IGNORE INTO save_retired_chunks VALUES(?,?,0)", chunk_key, size);
  }
  for (const { chunk_key } of sql.exec("SELECT chunk_key FROM save_retired_chunks WHERE expires<=? LIMIT 64", now).toArray()) {
    try {
      await bucket.delete(chunk_key);
      sql.exec("DELETE FROM save_retired_chunks WHERE chunk_key=?", chunk_key);
    } catch {
      break;
    }
  }

  const graceMs = Math.max(MIN_REPLAY_GRACE_MS, options.graceMs ?? DEFAULT_TOMBSTONE_GRACE_MS);
  const maxCompact = options.maxCompact ?? TOMBSTONE_SWEEP_STEP;
  let compactedTotal = 0;
  while (compactedTotal < maxCompact) {
    const step = storage.transactionSync(() =>
      compactTombstones(sql, now, { graceMs, limit: Math.min(1024, maxCompact - compactedTotal) }),
    );
    compactedTotal += step.reclaimedNames;
    if (step.reclaimedNames === 0) break;
  }

  const nextRetired = sql.exec("SELECT min(expires) AS t FROM save_retired").toArray()[0]?.t;
  const nextRetiredChunk = sql.exec("SELECT min(expires) AS t FROM save_retired_chunks").toArray()[0]?.t;
  const nextUploadExp = sql.exec("SELECT min(expires) AS t FROM save_uploads").toArray()[0]?.t;
  const tombInfo = sql.exec("SELECT count(*) AS n, min(updated) AS oldest FROM save_heads WHERE deleted=1").toArray()[0];
  const alarmThreshold = options.alarmThreshold ?? TOMBSTONE_ALARM_THRESHOLD;
  const nextGc = (tombInfo?.n ?? 0) >= alarmThreshold && tombInfo?.oldest != null ? tombInfo.oldest + graceMs : null;

  // A sweep that used its whole budget may have left eligible tombstones,
  // even below the alarm threshold, so come back for them.
  const budgetSpent = compactedTotal >= maxCompact ? now + 60000 : null;
  const candidates = [nextRetired, nextRetiredChunk, nextUploadExp, nextGc, budgetSpent].filter(v => v != null);
  if (candidates.length) {
    await storage.setAlarm(Math.max(now + 60000, Math.min(...candidates)));
  } else {
    await storage.deleteAlarm();
  }
  return true;
}

function fits(sql, c, old, size, isChunked = false, now = Date.now()) {
  let usage = sql.exec("SELECT names,bytes FROM save_usage WHERE slot=1").toArray()[0];
  const chunked = sql.exec("SELECT bytes FROM save_chunk_usage WHERE slot=1").toArray()[0] ?? { bytes: 0 };
  const extra = old ? 0 : 256 + utf8.encode(c.name).byteLength;
  const oldInlineOrSingle = old ? (sql.exec("SELECT 1 FROM save_chunk_heads WHERE rev=?", old.rev).toArray().length ? 0 : old.size) : 0;
  const oldChunked = old ? (sql.exec("SELECT 1 FROM save_chunk_heads WHERE rev=?", old.rev).toArray().length ? old.size : 0) : 0;
  const deltaBytes = (isChunked ? 0 : size) - oldInlineOrSingle + extra;
  const deltaChunked = (isChunked ? size : 0) - oldChunked;

  if ((!old && usage.names >= maxNames) || usage.bytes + deltaBytes > maxTotal) {
    // Emergency compaction of aged tombstones before denying quota.
    compactTombstones(sql, now, { graceMs: DEFAULT_TOMBSTONE_GRACE_MS, limit: 256 });
    usage = sql.exec("SELECT names,bytes FROM save_usage WHERE slot=1").toArray()[0];
    if ((!old && usage.names >= maxNames) || usage.bytes + deltaBytes > maxTotal) {
      compactTombstones(sql, now, { graceMs: MIN_REPLAY_GRACE_MS, limit: 256 });
      usage = sql.exec("SELECT names,bytes FROM save_usage WHERE slot=1").toArray()[0];
    }
  }
  if ((!old && usage.names >= maxNames) || usage.bytes + deltaBytes > maxTotal) return;
  if (chunked.bytes + deltaChunked > maxChunkedTotal) return;
  return { deltaBytes, deltaChunked };
}

function retirePreviousRevision(sql, old) {
  if (!old) return;
  const oldChunkHead = sql.exec("SELECT 1 FROM save_chunk_heads WHERE rev=?", old.rev).toArray().length > 0;
  if (oldChunkHead) {
    const parts = sql.exec("SELECT chunk_key FROM save_parts WHERE rev=?", old.rev).toArray();
    for (const { chunk_key } of parts) {
      sql.exec("UPDATE save_chunks SET refcount = max(0, refcount - 1) WHERE chunk_key=?", chunk_key);
      const ch = sql.exec("SELECT size, refcount FROM save_chunks WHERE chunk_key=?", chunk_key).toArray()[0];
      if (ch && ch.refcount <= 0) {
        sql.exec("DELETE FROM save_chunks WHERE chunk_key=?", chunk_key);
        sql.exec("DELETE FROM save_chunk_leaves WHERE chunk_key=?", chunk_key);
        sql.exec("INSERT OR IGNORE INTO save_retired_chunks VALUES(?,?,0)", chunk_key, ch.size);
      }
    }
    sql.exec("DELETE FROM save_parts WHERE rev=?", old.rev);
    sql.exec("DELETE FROM save_chunk_heads WHERE rev=?", old.rev);
  } else if (old.size > MiB) {
    sql.exec("INSERT INTO save_retired VALUES(?,?,0)", old.rev, old.size);
  } else if (!old.deleted) {
    sql.exec("DELETE FROM save_bodies WHERE rev=?", old.rev);
  }
}

function activate(sql, c, rev, size, hash, data) {
  const old = head(sql, c);
  const deleted = c.op === "remove";
  // Re-read after hashing or R2 I/O. A replay of the current operation
  // returns its original receipt, even after a lost acknowledgement.
  if (old && (c.base === old.prior || c.base === old.rev) &&
      !!old.deleted === deleted && old.size === size && old.hash === hash)
    return json({ item: item(old) });
  if (!old && deleted && c.base === null) return fail(404, "Save not found.");
  if ((old?.rev ?? null) !== c.base) return conflict(old);
  const delta = fits(sql, c, old, size, false);
  if (delta === undefined) return quota();
  if (size > MiB) {
    if (!sql.exec("DELETE FROM save_retired WHERE rev=? AND expires>? RETURNING rev",
      rev, Date.now()).toArray().length) return unavailable();
  } else if (!deleted) {
    if (size) sql.exec("INSERT INTO save_bodies VALUES(?,?)", rev, data);
    else sql.exec("INSERT INTO save_bodies VALUES(?,zeroblob(0))", rev);
  }
  retirePreviousRevision(sql, old);
  sql.exec("INSERT OR REPLACE INTO save_heads VALUES(?,?,?,?,?,?,?,?)",
    c.kind, c.name, rev, c.base, hash, size, Date.now(), Number(deleted));
  sql.exec("UPDATE save_usage SET names=names+?, bytes=bytes+? WHERE slot=1", old ? 0 : 1, delta.deltaBytes);
  sql.exec("UPDATE save_chunk_usage SET bytes=max(0, bytes+?) WHERE slot=1", delta.deltaChunked);
  return json({ item: item(head(sql, c)) });
}

async function handleChunkedOp(state, bucket, request, c, size, shard = null) {
  const { storage } = state;
  const { sql } = storage;
  const now = Date.now();
  if (c.op === "quota") return json({ quota: quotaInfo(sql) });
  if (c.op === "compact") {
    const res = storage.transactionSync(() =>
      compactTombstones(sql, now, { graceMs: Math.max(MIN_REPLAY_GRACE_MS, c.graceMs ?? DEFAULT_TOMBSTONE_GRACE_MS), limit: c.limit ?? 256 }),
    );
    return json({ ...res, quota: quotaInfo(sql) });
  }
  if (c.op === "upload_status") {
    const up = sql.exec("SELECT * FROM save_uploads WHERE upload_id=?", c.uploadId).toArray()[0];
    if (!up) return fail(404, "Upload session not found.");
    const parts = sql.exec("SELECT idx, offset, size, sha256 FROM save_parts WHERE rev=? ORDER BY idx ASC", c.uploadId).toArray();
    return json({
      uploadId: up.upload_id,
      name: up.name,
      totalSize: up.total_size,
      chunkBytes: up.chunk_bytes,
      expires: up.expires,
      uploadedParts: parts,
      uploadedBytes: parts.reduce((s, p) => s + p.size, 0),
      quota: quotaInfo(sql),
    });
  }
  if (c.op === "upload_abort") {
    const up = sql.exec("SELECT * FROM save_uploads WHERE upload_id=?", c.uploadId).toArray()[0];
    if (!up) return fail(404, "Upload session not found.");
    storage.transactionSync(() => {
      const parts = sql.exec("SELECT chunk_key FROM save_parts WHERE rev=?", c.uploadId).toArray();
      sql.exec("DELETE FROM save_parts WHERE rev=?", c.uploadId);
      sql.exec("DELETE FROM save_uploads WHERE upload_id=?", c.uploadId);
      for (const { chunk_key } of parts) {
        const ch = sql.exec("SELECT size, refcount FROM save_chunks WHERE chunk_key=?", chunk_key).toArray()[0];
        if (ch && ch.refcount <= 0) {
          sql.exec("DELETE FROM save_chunks WHERE chunk_key=?", chunk_key);
          sql.exec("DELETE FROM save_chunk_leaves WHERE chunk_key=?", chunk_key);
          sql.exec("INSERT OR IGNORE INTO save_retired_chunks VALUES(?,?,0)", chunk_key, ch.size);
        }
      }
    });
    await schedule(storage);
    return json({ uploadId: c.uploadId, aborted: true });
  }
  if (c.op === "upload_init") {
    const old = head(sql, c);
    if ((old?.rev ?? null) !== c.base) return conflict(old);
    if (fits(sql, c, old, c.totalSize, true, now) === undefined) return quota();
    const pending = sql.exec(
      "SELECT count(*) n, coalesce(sum(total_size),0) bytes FROM save_uploads WHERE expires>?", now,
    ).toArray()[0];
    if (pending.n >= maxPendingUploads || pending.bytes + c.totalSize > maxStagingBytes) {
      return fail(429, "Too many staged uploads. Retry shortly.");
    }
    const uploadId = shard === null ? crypto.randomUUID() : mintUpload(shard);
    const expires = now + uploadTtlMs;
    sql.exec("INSERT INTO save_uploads VALUES(?,?,?,?,?,?,?,?,?,?)",
      uploadId, c.kind, c.name, c.base, c.totalSize, c.chunkBytes, c.hash, c.format ?? "raw", now, expires);
    await schedule(storage, Math.min(now + 60000, expires));
    return json({
      uploadId, name: c.name, totalSize: c.totalSize, chunkBytes: c.chunkBytes, expires, quota: quotaInfo(sql),
    });
  }
  if (c.op === "upload_part") {
    const up = sql.exec("SELECT * FROM save_uploads WHERE upload_id=?", c.uploadId).toArray()[0];
    if (!up) return fail(404, "Upload session not found.");
    if (up.expires <= now) return fail(410, "Upload session expired.");
    const offset = c.idx * up.chunk_bytes;
    if (offset >= up.total_size && !(up.total_size === 0 && c.idx === 0)) return invalid();
    if (offset + size > up.total_size) return invalid();
    if (size !== up.chunk_bytes && offset + size !== up.total_size) return invalid();

    let partBytes = null;
    let partSha = c.hash;
    if (!partSha) {
      const buf = await request.arrayBuffer();
      if (buf.byteLength !== size) return invalid();
      partBytes = new Uint8Array(buf);
      partSha = await sha(partBytes);
    }
    const existingPart = sql.exec("SELECT * FROM save_parts WHERE rev=? AND idx=?", c.uploadId, c.idx).toArray()[0];
    if (existingPart && existingPart.size === size && existingPart.sha256 === partSha) {
      return json({ uploadId: c.uploadId, idx: c.idx, offset, size, sha256: partSha });
    }

    const retired = sql.exec("SELECT count(*) n, coalesce(sum(size),0) bytes FROM save_retired_chunks").toArray()[0];
    if (retired.n >= 256 || retired.bytes + size > 256 * MiB) {
      return fail(429, "Finishing previous chunk deletions. Retry shortly.");
    }
    if (!partBytes && size > VERIFY_LEAF_BYTES) {
      const buf = await request.arrayBuffer();
      if (buf.byteLength !== size) return invalid();
      partBytes = new Uint8Array(buf);
    }
    const chunkKey = chunkObjectKey(state, crypto.randomUUID());
    const sha256Buf = Uint8Array.from(partSha.match(/../g), b => parseInt(b, 16)).buffer;
    const putBody = partBytes ?? (size ? request.body : new Uint8Array(0));
    // Pre-insert an expiring GC lease BEFORE awaiting bucket.put() so failures, mismatches, or aborts never leak R2 chunks.
    sql.exec("INSERT INTO save_retired_chunks VALUES(?,?,?)", chunkKey, size, Date.now() + uploadTtlMs);
    await schedule(storage);
    let committedPart = false;
    try {
      const [obj, leafHashes] = await Promise.all([
        bucket.put(chunkKey, putBody, { sha256: sha256Buf }),
        partBytes && size > VERIFY_LEAF_BYTES ? computeSha256Leaves(partBytes) : Promise.resolve(null),
      ]);
      if (!obj || obj.size !== size || hex(obj.checksums?.sha256) !== partSha) return unavailable();

      return storage.transactionSync(() => {
        const liveUp = sql.exec("SELECT * FROM save_uploads WHERE upload_id=? AND expires>?", c.uploadId, Date.now()).toArray()[0];
        if (!liveUp) return fail(409, "Upload session is no longer active.");
        const curPart = sql.exec("SELECT * FROM save_parts WHERE rev=? AND idx=?", c.uploadId, c.idx).toArray()[0];
        if (curPart) {
          if (curPart.size === size && curPart.sha256 === partSha) {
            return json({ uploadId: c.uploadId, idx: c.idx, offset, size, sha256: partSha });
          }
          const oldChunk = sql.exec("SELECT size, refcount FROM save_chunks WHERE chunk_key=?", curPart.chunk_key).toArray()[0];
          if (oldChunk && oldChunk.refcount <= 0) {
            sql.exec("DELETE FROM save_chunks WHERE chunk_key=?", curPart.chunk_key);
            sql.exec("DELETE FROM save_chunk_leaves WHERE chunk_key=?", curPart.chunk_key);
            sql.exec("INSERT OR IGNORE INTO save_retired_chunks VALUES(?,?,0)", curPart.chunk_key, oldChunk.size);
          }
        }
        sql.exec("DELETE FROM save_retired_chunks WHERE chunk_key=?", chunkKey);
        sql.exec("INSERT INTO save_chunks VALUES(?,?,?,?,0,?)", chunkKey, partSha, c.blake3 ?? null, size, liveUp.expires);
        if (leafHashes) {
          sql.exec("INSERT OR REPLACE INTO save_chunk_leaves VALUES(?,?,?)", chunkKey, VERIFY_LEAF_BYTES, leafHashes);
        }
        sql.exec("INSERT OR REPLACE INTO save_parts VALUES(?,?,?,?,?,?,?)",
          c.uploadId, c.idx, offset, size, partSha, c.blake3 ?? null, chunkKey);
        committedPart = true;
        return json({ uploadId: c.uploadId, idx: c.idx, offset, size, sha256: partSha });
      });
    } finally {
      if (!committedPart) {
        sql.exec("UPDATE save_retired_chunks SET expires=0 WHERE chunk_key=?", chunkKey);
      }
    }
  }
  // op === "upload_commit"
  // Note: for multi-part chunked saves, up.hash is client-declared metadata because computing full-file
  // SHA-256 across up to 2 GiB exceeds Worker CPU limits (C2); per-chunk SHA-256 is verified on every
  // upload_part and read(). Sessions are deleted atomically on commit (replays return 404; reconcile via list).
  const up = sql.exec("SELECT * FROM save_uploads WHERE upload_id=?", c.uploadId).toArray()[0];
  if (!up) return fail(404, "Upload session not found.");
  if (up.name !== c.name || up.kind !== c.kind || up.expires <= now) return invalid();
  if (up.base !== c.base) return conflict(head(sql, c));
  const parts = sql.exec("SELECT * FROM save_parts WHERE rev=? ORDER BY idx ASC", c.uploadId).toArray();
  let expectedOffset = 0;
  for (let i = 0; i < parts.length; i++) {
    if (parts[i].idx !== i || parts[i].offset !== expectedOffset) return fail(409, "Incomplete upload parts.");
    expectedOffset += parts[i].size;
  }
  if (expectedOffset !== up.total_size) return fail(409, "Incomplete upload parts.");

  const rev = crypto.randomUUID();
  return storage.transactionSync(() => {
    const old = head(sql, c);
    if ((old?.rev ?? null) !== c.base) return conflict(old);
    const delta = fits(sql, c, old, up.total_size, true, now);
    if (delta === undefined) return quota();
    for (const p of parts) {
      sql.exec("UPDATE save_chunks SET refcount = refcount + 1, expires = NULL WHERE chunk_key=?", p.chunk_key);
    }
    sql.exec("UPDATE save_parts SET rev=? WHERE rev=?", rev, c.uploadId);
    sql.exec("INSERT INTO save_chunk_heads VALUES(?,?,?,?)", rev, parts.length, up.chunk_bytes, up.format ?? "raw");
    sql.exec("DELETE FROM save_uploads WHERE upload_id=?", c.uploadId);
    retirePreviousRevision(sql, old);
    sql.exec("INSERT OR REPLACE INTO save_heads VALUES(?,?,?,?,?,?,?,0)",
      c.kind, c.name, rev, c.base, up.hash, up.total_size, now);
    sql.exec("UPDATE save_usage SET names=names+?, bytes=bytes+? WHERE slot=1", old ? 0 : 1, delta.deltaBytes);
    sql.exec("UPDATE save_chunk_usage SET bytes=max(0, bytes+?) WHERE slot=1", delta.deltaChunked);
    return json({ item: item(head(sql, c)) });
  });
}

async function mutate(state, bucket, request, c, size, old) {
  if (!old && c.op === "remove" && c.base === null) return fail(404, "Save not found.");
  if ((old?.rev ?? null) !== c.base && old?.prior !== c.base) return conflict(old);
  const { storage } = state, { sql } = storage;
  if (fits(sql, c, old, size, false) === undefined) return quota();
  const rev = crypto.randomUUID();
  let data, hash = noDataHash;
  if (size > MiB) {
    await schedule(storage);
    const { n, bytes } = sql.exec("SELECT count(*) n,coalesce(sum(size),0) bytes FROM save_retired").toArray()[0];
    if (n >= 256 || bytes + size > 256 * MiB) return fail(429, "Finishing uploads. Retry shortly.");
    sql.exec("INSERT INTO save_retired VALUES(?,?,?)", rev, size, Date.now() + 1800000);
    const sha256 = Uint8Array.from(c.hash.match(/../g), b => parseInt(b, 16)).buffer;
    try {
      const obj = await bucket.put(objectKey(state, rev), request.body, { sha256 });
      if (!obj || obj.size !== size || hex(obj.checksums?.sha256) !== c.hash) return unavailable();
      return storage.transactionSync(() => activate(sql, c, rev, size, c.hash));
    } finally {
      // A winning revision no longer has a receipt here. Failed uploads,
      // lost races and duplicate writes can be reclaimed right away.
      sql.exec("UPDATE save_retired SET expires=0 WHERE rev=?", rev);
    }
  }
  if (c.op === "write") {
    data = await request.arrayBuffer();
    hash = await sha(data);
    if (data.byteLength !== size || (c.hash && c.hash !== hash)) return invalid();
  }
  if (old?.size > MiB || c.op === "remove") await schedule(storage);
  return storage.transactionSync(() => activate(sql, c, rev, size, hash, data));
}

export async function serveSaves(state, store, request, bucket) {
  const owner = request.headers.get("x-private-owner");
  const shardText = request.headers.get(shardHeader);
  const shard = shardText === null ? null : /^(?:0|[1-9]\d?)$/.test(shardText) ? Number(shardText) : -1;
  if (!validOwner(owner) || shard === -1 || shard >= SAVE_SHARDS ||
      state.id.toString() !== tenant(store, owner, shard ?? 0).toString())
    return fail(404, "Unknown save ID.");
  if (request.headers.has(placementHeader)) {
    if (request.headers.get(placementHeader) !== "probe" || shard !== null) return invalid();
    try {
      const { sql } = state.storage;
      createTables(sql);
      return json({ placement: placement(sql, true) });
    } catch {
      return unavailable();
    }
  }
  const c = command(request.headers.get("x-id-save"));
  const size = Number(request.headers.get("x-private-length"));
  const maxBody = c?.op === "upload_part" ? maxChunkBytes : maxObject;
  if (!c || c.owner !== owner || !Number.isSafeInteger(size) || size < 0 || size > maxBody) return invalid();
  try {
    const { sql } = state.storage;
    createTables(sql);
    let sharded = shard !== null && shard > 0;
    if (!sharded) {
      sharded = placement(sql, shard !== null) === "sharded";
      // A sharded owner's original object holds only shard 0. Turn away a
      // worker that predates sharding until it is replaced.
      if (sharded && shard === null) return unavailable();
    }
    if (sharded && !belongs(c, shard)) return invalid();
    if (!admit(sql, size, c.op === "upload_part")) return fail(429, "Retry saves in a minute.");
    if (c.op === "list") return list(sql, c);
    if (["quota", "compact", "upload_init", "upload_part", "upload_commit", "upload_abort", "upload_status"].includes(c.op)) {
      return await handleChunkedOp(state, bucket, request, c, size, sharded ? shard : null);
    }
    const old = head(sql, c);
    if (c.op === "read") return await read(state, bucket, old, c, request);
    return await mutate(state, bucket, request, c, size, old);
  } catch {
    return unavailable();
  }
}
