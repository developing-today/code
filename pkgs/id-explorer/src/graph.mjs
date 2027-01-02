// Public-only graph. A descriptor ID never encodes where its bytes live.
// Catalog references resolve only through the host's trusted inventory.
import { MANIFEST, readChunkedObject, storeChunkedObject } from "../graph/chunks.mjs";
import { createPullSource } from "../graph/read-pull.mjs";
import { createBlake3 } from "../graph/blake3.mjs";
import { descriptor, digest, pack, unpack } from "../graph/pack.mjs";
import { activity, appVerb, targets, relations, subjectOf } from "../community/action-record.mjs";
import { normalizeTarget, normalizeCategory } from "../community/discussion.mjs";
import { decodeRaster, rasterType, MAX_IMAGE } from "./graph-media.mjs";
import { encode, hex, validName } from "../../id/packages/id-sprites/web/codec.mjs";
import { catalogSprite, catalogVersion } from "./sprite-catalog.mjs";
import { bindName, NAME_TABLES, nameHistory, namesOf, resolveName } from "./graph-names.mjs";
import { atlasSearchResponse } from "./store.mjs";

const utf8 = new TextEncoder();
const INLINE = 4096, MAX_PACK = 8 << 20, MAX_OBJECTS = 250;
const MAX_SPRITE = 1 << 20;
const DEFAULT_CHUNK_BYTES = 256 * 1024;
const MAX_CHUNK_BYTES = 8 << 20;
const FLAT_LIMIT = MAX_CHUNK_BYTES / 2;
const MAX_TREE_LEAF_BYTES = 1 << 20;
const MAX_TREE_FANOUT = 32;
const MAX_R2_CONCURRENCY = 4;
const MAX_D1_BATCH_STMTS = 80;
// id() validates fixed-width ASCII hashes. Keep one JSON list below 450 KiB.
const MAX_DEDUPE_HASHES = 5_000;
const UPLOAD_TTL_MS = 30 * 60_000;
const CHUNK_LEASE_TTL_MS = 60_000;
const DEFAULT_GRAPH_GC_GRACE_MS = 5 * 60_000;
const CATALOG = "id:catalog";
const common = {"cache-control":"no-store","x-content-type-options":"nosniff"};
// Allow cross-origin reads of public data without session credentials.
// Signed-in requests never get a CORS grant.
function anonymous(response) {
  response.headers.set("Access-Control-Allow-Origin","*");
  return response;
}
const json = (body, status=200) => Response.json(body,{status,headers:common});
const binary = (bytes, extraHeaders = {}) => new Response(bytes,{headers:{...common,
  "content-type":"application/octet-stream","content-disposition":"attachment",
  "content-security-policy":"default-src 'none'; sandbox", ...extraHeaders}});
class Problem extends Error {
  constructor(message,status,headers=null) { super(message); this.status = status; this.headers = headers; }
}
function check(ok,message,status=400,headers=null) { if (!ok) throw new Problem(message,status,headers); }
function toHex(bytes) {
  return Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
}
function id(value) {
  check(typeof value==="string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value),"Invalid graph ID");
  return value;
}
function room(value) {
  check(typeof value==="string" && /^[a-z0-9][a-z0-9_-]{0,47}$/.test(value),"Invalid public room");
  return value;
}
function number(value,max) {
  const n=Number(value);
  check(/^[1-9]\d*$/.test(value) && Number.isSafeInteger(n) && n<=max,"Invalid page parameter");
  return n;
}
function nonNegInt(value,max=Number.MAX_SAFE_INTEGER) {
  const n=Number(value);
  check(/^(?:0|[1-9]\d*)$/.test(String(value)) && Number.isSafeInteger(n) && n>=0 && n<=max,"Invalid numeric parameter");
  return n;
}

function normalized(parse,value) {
  try { return parse(value); }
  catch { throw new Problem("Invalid discussion link or category",400); }
}

// Bijective encoding of [a-z0-9_-] room names into a single pure-alphanumeric FTS5 token.
function encodeRoomToken(value) {
  return "r" + value.replaceAll("z", "zz").replaceAll("_", "z0").replaceAll("-", "z1");
}
const ROOM_TOK_EXPR = (alias) => `'r' || replace(replace(replace(${alias}.room, 'z', 'zz'), '_', 'z0'), '-', 'z1')`;
const ROOM_TOKS_FOR_OID = (oidExpr) => `COALESCE((SELECT group_concat(rt, ' ') FROM (
        SELECT DISTINCT ${ROOM_TOK_EXPR("e_rt")} AS rt FROM events e_rt WHERE e_rt.id = ${oidExpr}
      )), '')`;
const BLOB_TEXT_FOR_OBJ = (objAlias) => `(SELECT CAST(b.data AS TEXT) FROM blobs b
        WHERE b.hash = ${objAlias}.hash AND b.data IS NOT NULL
          AND json_extract(${objAlias}.body, '$.format') IN ('text', 'json') LIMIT 1)`;
const PREVIEW_FOR_OBJ = (objAlias) => `(SELECT c.preview FROM events e_pv JOIN post_context c ON c.seq = e_pv.seq
        WHERE e_pv.id = ${objAlias}.id AND c.preview IS NOT NULL LIMIT 1)`;

// DDL is idempotent. Memoize successful initialization only within this isolate.
const ready = new WeakSet();
const ftsRoomIndexed = new WeakMap();
async function init(db) {
  if (ready.has(db)) return;
  await db.batch([
    `CREATE TABLE IF NOT EXISTS objects(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, body TEXT NOT NULL, hash TEXT,
      src TEXT, dst TEXT, symmetric INTEGER, subject TEXT, actor TEXT NOT NULL, created INTEGER NOT NULL)`,
    "CREATE INDEX IF NOT EXISTS outgoing ON objects(src,seq) WHERE src IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS incoming ON objects(dst,seq) WHERE dst IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS symmetric_outgoing ON objects(src,seq) WHERE src IS NOT NULL AND symmetric=1",
    "CREATE INDEX IF NOT EXISTS symmetric_incoming ON objects(dst,seq) WHERE dst IS NOT NULL AND symmetric=1",
    "CREATE INDEX IF NOT EXISTS properties ON objects(subject,seq) WHERE subject IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS by_hash ON objects(hash,seq) WHERE hash IS NOT NULL",
    "CREATE TABLE IF NOT EXISTS blobs(hash TEXT PRIMARY KEY, size INTEGER NOT NULL, data BLOB)",
    `CREATE TABLE IF NOT EXISTS events(
      seq INTEGER PRIMARY KEY, room TEXT NOT NULL, id TEXT NOT NULL, actor TEXT NOT NULL,
      created INTEGER NOT NULL, reply TEXT, UNIQUE(room,id,actor))`,
    "CREATE INDEX IF NOT EXISTS timeline ON events(room,seq)",
    "CREATE INDEX IF NOT EXISTS event_actor ON events(actor,seq)",
    "CREATE INDEX IF NOT EXISTS room_replies ON events(room,reply,seq)",
    "CREATE INDEX IF NOT EXISTS event_object ON events(id,seq)",
    // Only canonical, authenticated publications and verified catalog material
    // populate this index. Imported packs and chat messages are untrusted.
    `CREATE TABLE IF NOT EXISTS sprite_index(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, name TEXT NOT NULL, slot TEXT NOT NULL,
      sha256 TEXT NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL, frames INTEGER NOT NULL,
      parent TEXT)`,
    "CREATE INDEX IF NOT EXISTS sprite_name ON sprite_index(name,seq)",
    "CREATE INDEX IF NOT EXISTS sprite_slot ON sprite_index(slot,seq)",
    "CREATE INDEX IF NOT EXISTS sprite_sha256 ON sprite_index(sha256,seq)",
    "CREATE INDEX IF NOT EXISTS sprite_compat ON sprite_index(slot,width,height,frames,seq)",
    // Only the trusted resolver writes aliases. A new inventory revision
    // refreshes the alias without invalidating references to older bytes.
    `CREATE TABLE IF NOT EXISTS sprite_refs(
      version TEXT NOT NULL, name TEXT NOT NULL, id TEXT NOT NULL,
      PRIMARY KEY(version,name)) WITHOUT ROWID`,
    // Optional extension keyed by the authoritative event. Old rows need
    // no rewrite, and importing pack links can never manufacture a post.
    `CREATE TABLE IF NOT EXISTS post_context(
      seq INTEGER PRIMARY KEY, target TEXT, category TEXT, quote_id TEXT, image TEXT, preview TEXT)`,
    "CREATE INDEX IF NOT EXISTS by_target ON post_context(target,seq) WHERE target IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS by_category ON post_context(category,seq) WHERE category IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS by_quote ON post_context(quote_id,seq) WHERE quote_id IS NOT NULL",
    "CREATE INDEX IF NOT EXISTS with_image ON post_context(seq) WHERE image IS NOT NULL",
    "CREATE TABLE IF NOT EXISTS members(root TEXT, member TEXT, PRIMARY KEY(root,member)) WITHOUT ROWID",
    "CREATE INDEX IF NOT EXISTS containing ON members(member,root)",
    // Publication authority stays separate from general user-importable links.
    "CREATE TABLE IF NOT EXISTS publication_actions(seq INTEGER PRIMARY KEY,id TEXT UNIQUE NOT NULL,verb TEXT NOT NULL,body TEXT NOT NULL,edge TEXT UNIQUE NOT NULL)",
    "CREATE TABLE IF NOT EXISTS publication_refs(ref TEXT NOT NULL,seq INTEGER NOT NULL,PRIMARY KEY(ref,seq)) WITHOUT ROWID",
    "CREATE INDEX IF NOT EXISTS events_room_id ON events(room,id,seq)",
    // Large chunked R2 media manifests (id.blob/v1 + optional id.file-tree/v1) and resumable upload sessions.
    `CREATE TABLE IF NOT EXISTS blob_manifests(
      id TEXT PRIMARY KEY, root_hash TEXT NOT NULL, byte_len INTEGER NOT NULL,
      chunk_bytes INTEGER NOT NULL, chunk_count INTEGER NOT NULL, media_type TEXT NOT NULL,
      tree_root TEXT, mode TEXT NOT NULL, actor TEXT NOT NULL, created INTEGER NOT NULL)`,
    "CREATE INDEX IF NOT EXISTS blob_manifests_hash ON blob_manifests(root_hash)",
    `CREATE TABLE IF NOT EXISTS blob_chunks(
      manifest_id TEXT NOT NULL, idx INTEGER NOT NULL, offset INTEGER NOT NULL, size INTEGER NOT NULL,
      chunk_hash TEXT NOT NULL, r2_key TEXT NOT NULL, PRIMARY KEY(manifest_id,idx)) WITHOUT ROWID`,
    "CREATE INDEX IF NOT EXISTS blob_chunks_range ON blob_chunks(manifest_id,offset,size)",
    "CREATE INDEX IF NOT EXISTS blob_chunks_hash ON blob_chunks(chunk_hash,manifest_id)",
    `CREATE TABLE IF NOT EXISTS blob_chunk_verify(
      chunk_hash TEXT PRIMARY KEY, size INTEGER NOT NULL, sha256 TEXT NOT NULL,
      leaf_bytes INTEGER NOT NULL, leaf_hashes TEXT) WITHOUT ROWID`,
    `CREATE TABLE IF NOT EXISTS graph_uploads(
      upload_id TEXT PRIMARY KEY, actor TEXT NOT NULL, room TEXT NOT NULL,
      total_size INTEGER NOT NULL, chunk_bytes INTEGER NOT NULL, expected_hash TEXT,
      media_type TEXT NOT NULL, label TEXT NOT NULL, status TEXT NOT NULL,
      created INTEGER NOT NULL, expires INTEGER NOT NULL, result_id TEXT)`,
    "CREATE INDEX IF NOT EXISTS graph_uploads_exp ON graph_uploads(status,expires)",
    `CREATE TABLE IF NOT EXISTS graph_upload_parts(
      upload_id TEXT NOT NULL, part_idx INTEGER NOT NULL, offset INTEGER NOT NULL, size INTEGER NOT NULL,
      chunk_hash TEXT NOT NULL, r2_key TEXT NOT NULL, claim_id TEXT, PRIMARY KEY(upload_id,part_idx)) WITHOUT ROWID`,
    `CREATE TABLE IF NOT EXISTS graph_chunk_leases(
      r2_key TEXT NOT NULL, lease_id TEXT NOT NULL, chunk_hash TEXT NOT NULL,
      expires INTEGER NOT NULL, PRIMARY KEY(r2_key,lease_id)) WITHOUT ROWID`,
    "CREATE INDEX IF NOT EXISTS graph_chunk_leases_exp ON graph_chunk_leases(expires)",
    "CREATE INDEX IF NOT EXISTS graph_chunk_leases_hash ON graph_chunk_leases(chunk_hash,expires)",
    `CREATE TABLE IF NOT EXISTS graph_retired_chunks(
      r2_key TEXT PRIMARY KEY, chunk_hash TEXT NOT NULL, retire_after INTEGER NOT NULL,
      state TEXT NOT NULL, delete_token TEXT, lease_expires INTEGER NOT NULL) WITHOUT ROWID`,
    "CREATE INDEX IF NOT EXISTS graph_retired_chunks_after ON graph_retired_chunks(state,retire_after)",
    `CREATE TABLE IF NOT EXISTS archived_windows(
      first_seq INTEGER NOT NULL, last_seq INTEGER NOT NULL,
      first_json TEXT NOT NULL, last_json TEXT NOT NULL, PRIMARY KEY(first_seq,last_seq)) WITHOUT ROWID`,
    `CREATE TABLE IF NOT EXISTS graph_shard_epochs(
      shard_id TEXT PRIMARY KEY, epoch INTEGER NOT NULL, state TEXT NOT NULL, updated INTEGER NOT NULL)`,
    ...NAME_TABLES,
  ].map(sql=>db.prepare(sql)));
  try {
    await db.batch([
      "CREATE VIRTUAL TABLE IF NOT EXISTS objects_fts USING fts5(oid UNINDEXED, room_tok, body, preview)",
    ].map(sql=>db.prepare(sql)));
    const ftsInfoSt = db.prepare("PRAGMA table_info(objects_fts)");
    const ftsCols = (await (typeof ftsInfoSt.bind === "function" ? ftsInfoSt.bind() : ftsInfoSt).all()).results ?? [];
    let hasRoomTok = ftsCols.some(c => c.name === "room_tok");
    if (!hasRoomTok && ftsCols.length > 0) {
      const cntSt = db.prepare("SELECT count(*) AS n FROM (SELECT 1 FROM objects LIMIT 5001)");
      const cntRow = (await (typeof cntSt.bind === "function" ? cntSt.bind() : cntSt).all()).results?.[0];
      if ((cntRow?.n ?? 0) <= 5000) {
        await db.batch([
          "DROP TRIGGER IF EXISTS objects_fts_ai",
          "DROP TRIGGER IF EXISTS blobs_fts_ai",
          "DROP TRIGGER IF EXISTS post_context_fts_ai",
          "DROP TRIGGER IF EXISTS events_fts_room_sync",
          "DROP TABLE IF EXISTS objects_fts",
          "CREATE VIRTUAL TABLE objects_fts USING fts5(oid UNINDEXED, room_tok, body, preview)",
        ].map(sql=>db.prepare(sql)));
        hasRoomTok = true;
      }
    }
    ftsRoomIndexed.set(db, hasRoomTok);
    if (hasRoomTok) {
      await db.batch([
        `CREATE TRIGGER IF NOT EXISTS objects_fts_ai AFTER INSERT ON objects BEGIN
          DELETE FROM objects_fts WHERE rowid = new.seq;
          INSERT INTO objects_fts(rowid, oid, room_tok, body, preview) VALUES (
            new.seq,
            new.id,
            ${ROOM_TOKS_FOR_OID("new.id")},
            new.body,
            COALESCE(${BLOB_TEXT_FOR_OBJ("new")}, '')
          );
        END`,
        `CREATE TRIGGER IF NOT EXISTS blobs_fts_ai AFTER INSERT ON blobs WHEN new.data IS NOT NULL BEGIN
          DELETE FROM objects_fts WHERE rowid IN (
            SELECT o.seq FROM objects o WHERE o.hash = new.hash AND json_extract(o.body, '$.format') IN ('text', 'json')
          );
          INSERT INTO objects_fts(rowid, oid, room_tok, body, preview)
            SELECT o.seq, o.id,
              ${ROOM_TOKS_FOR_OID("o.id")},
              o.body,
              CASE
                WHEN ${PREVIEW_FOR_OBJ("o")} IS NOT NULL AND ${PREVIEW_FOR_OBJ("o")} != CAST(new.data AS TEXT)
                  THEN ${PREVIEW_FOR_OBJ("o")} || char(10) || CAST(new.data AS TEXT)
                ELSE CAST(new.data AS TEXT)
              END
            FROM objects o
            WHERE o.hash = new.hash AND json_extract(o.body, '$.format') IN ('text', 'json');
        END`,
        `CREATE TRIGGER IF NOT EXISTS post_context_fts_ai AFTER INSERT ON post_context WHEN new.preview IS NOT NULL BEGIN
          DELETE FROM objects_fts WHERE rowid IN (
            SELECT o.seq FROM events e JOIN objects o ON o.id = e.id WHERE e.seq = new.seq
          );
          INSERT INTO objects_fts(rowid, oid, room_tok, body, preview)
            SELECT o.seq, o.id,
              ${ROOM_TOKS_FOR_OID("o.id")},
              o.body,
              CASE
                WHEN ${BLOB_TEXT_FOR_OBJ("o")} IS NOT NULL AND ${BLOB_TEXT_FOR_OBJ("o")} != new.preview
                  THEN new.preview || char(10) || ${BLOB_TEXT_FOR_OBJ("o")}
                ELSE new.preview
              END
            FROM events e JOIN objects o ON o.id = e.id WHERE e.seq = new.seq;
        END`,
        `CREATE TRIGGER IF NOT EXISTS events_fts_room_sync AFTER INSERT ON events
        WHEN NOT EXISTS (SELECT 1 FROM events e2 WHERE e2.room = new.room AND e2.id = new.id AND e2.seq != new.seq) BEGIN
          DELETE FROM objects_fts WHERE rowid = (SELECT o.seq FROM objects o WHERE o.id = new.id);
          INSERT INTO objects_fts(rowid, oid, room_tok, body, preview)
            SELECT o.seq, o.id,
              ${ROOM_TOKS_FOR_OID("o.id")},
              o.body,
              CASE
                WHEN ${PREVIEW_FOR_OBJ("o")} IS NOT NULL AND ${BLOB_TEXT_FOR_OBJ("o")} IS NOT NULL AND ${PREVIEW_FOR_OBJ("o")} != ${BLOB_TEXT_FOR_OBJ("o")}
                  THEN ${PREVIEW_FOR_OBJ("o")} || char(10) || ${BLOB_TEXT_FOR_OBJ("o")}
                ELSE COALESCE(${PREVIEW_FOR_OBJ("o")}, ${BLOB_TEXT_FOR_OBJ("o")}, '')
              END
            FROM objects o WHERE o.id = new.id;
        END`,
        `INSERT INTO objects_fts(rowid, oid, room_tok, body, preview)
          SELECT o.seq, o.id,
            ${ROOM_TOKS_FOR_OID("o.id")},
            o.body,
            COALESCE(
              ${PREVIEW_FOR_OBJ("o")},
              CASE WHEN b.data IS NOT NULL AND json_extract(o.body, '$.format') IN ('text', 'json') THEN CAST(b.data AS TEXT) ELSE '' END
            )
          FROM objects o LEFT JOIN blobs b ON b.hash = o.hash
          WHERE NOT EXISTS (SELECT 1 FROM objects_fts LIMIT 1)
            AND (SELECT count(*) FROM (SELECT 1 FROM objects LIMIT 5001)) <= 5000`,
      ].map(sql=>db.prepare(sql)));
    }
  } catch { /* Environments without FTS5 fall back to LIKE scans in searchGraph(). */ }
  try {
    const st = db.prepare("PRAGMA table_info(graph_upload_parts)");
    const cols = (await (typeof st.bind === "function" ? st.bind() : st).all()).results ?? [];
    if (cols.length && !cols.some(c => c.name === "claim_id")) {
      await db.prepare("ALTER TABLE graph_upload_parts ADD COLUMN claim_id TEXT").run();
    }
  } catch (err) {
    if (!/duplicate column name/i.test(String(err?.message ?? err ?? ""))) throw err;
  }
  ready.add(db);
}

const key = hash => "public/v1/"+hash;
function addObject(db,batch,oid,obj,actor,created) {
  batch.push(db.prepare(`INSERT INTO objects(id,body,hash,src,dst,symmetric,subject,actor,created)
    VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING`).bind(oid,JSON.stringify(obj),
    obj.hash??null,obj.from??null,obj.to??null,obj.undirected?1:0,obj.subject??null,actor,created));
}

async function runBatched(db, statements, chunkSize = MAX_D1_BATCH_STMTS) {
  const results = [];
  for (let i = 0; i < statements.length; i += chunkSize) {
    const res = await db.batch(statements.slice(i, i + chunkSize));
    if (Array.isArray(res)) results.push(...res);
  }
  return results;
}

async function putPool(items, concurrency, fn) {
  const limit = Math.max(1, Math.min(MAX_R2_CONCURRENCY, concurrency || MAX_R2_CONCURRENCY));
  const inflight = new Set();
  let hasErr = false;
  let firstErr = null;
  for (const item of items) {
    if (hasErr) break;
    const p = Promise.resolve()
      .then(() => fn(item))
      .catch((err) => {
        if (!hasErr) {
          hasErr = true;
          firstErr = err;
        }
      })
      .finally(() => inflight.delete(p));
    inflight.add(p);
    if (inflight.size >= limit) await Promise.race(inflight);
  }
  await Promise.all(inflight);
  if (hasErr) throw firstErr;
}

// SQLite adapters can bind a zero-byte ArrayBuffer as SQL NULL, the
// marker for external storage. Emit an explicit empty BLOB instead.
function blobTuple(args, hash, bytes) {
  args.push(hash, bytes.length);
  if (bytes.length === 0) return "(?,?,zeroblob(0))";
  args.push(bytes.length > INLINE ? null : bytes.slice().buffer);
  return "(?,?,?)";
}

async function saveBlobs(db,bucket,batch,blobs,concurrency=MAX_R2_CONCURRENCY) {
  // pack() and unpack() both verify the digest and exact length. Blobs
  // missing from a metadata-only pack never reserve or poison a hash.
  const entries = [...blobs];
  const external = entries.filter(([, bytes]) => bytes.length > INLINE);
  if (external.length) {
    await putPool(external, concurrency, ([hash, bytes]) =>
      bucket.put(key(hash), bytes, { onlyIf: { etagDoesNotMatch: "*" } }));
  }
  for (const [hash, bytes] of entries) {
    const args = [];
    const tuple = blobTuple(args, hash, bytes);
    batch.push(db.prepare(`INSERT INTO blobs(hash,size,data) VALUES${tuple} ON CONFLICT(hash) DO NOTHING`)
      .bind(...args));
  }
}

async function loadBlob(bucket,obj,row) {
  check(row.size===obj.size,"Content unavailable for this descriptor",404);
  // A legacy zero-size blob row can contain SQL NULL. Its presence is
  // required above, and the ordinary size and content checks still apply.
  const value = row.data !== null ? row.data : row.size === 0 ? new Uint8Array() :
    await (await bucket.get(key(obj.hash)))?.arrayBuffer();
  check(value!=null,"Content temporarily unavailable",503);
  const bytes=new Uint8Array(value);
  check(bytes.length===obj.size && digest(bytes)===obj.hash,"Stored content failed verification",503);
  return bytes;
}

const rangeNotSatisfiableHeaders = (totalSize) => ({
  "accept-ranges": "bytes",
  "content-range": `bytes */${totalSize}`,
});

export function parseHttpRange(header, totalSize) {
  if (header == null) return null;
  check(Number.isSafeInteger(totalSize) && totalSize >= 0, "Invalid blob size", 400);
  check(typeof header === "string", "Invalid Range header", 400);
  const m = /^bytes=(.+)$/i.exec(header.trim());
  check(m, "Invalid Range header", 400);
  const spec = m[1].trim();
  check(!spec.includes(","), "Multiple byte ranges are not supported", 416, rangeNotSatisfiableHeaders(totalSize));
  const parts = /^(\d*)-(\d*)$/.exec(spec);
  check(parts && (parts[1] !== "" || parts[2] !== ""), "Invalid Range header", 400);
  if (parts[1] === "") {
    const suffix = Number(parts[2]);
    check(Number.isSafeInteger(suffix) && suffix >= 0, "Invalid Range header", 400);
    if (suffix === 0 || totalSize === 0) {
      throw new Problem("Requested range not satisfiable", 416, rangeNotSatisfiableHeaders(totalSize));
    }
    return { start: Math.max(0, totalSize - suffix), end: totalSize - 1 };
  }
  const start = Number(parts[1]);
  check(Number.isSafeInteger(start) && start >= 0, "Invalid Range header", 400);
  if (parts[2] === "") {
    if (start >= totalSize || totalSize === 0) {
      throw new Problem("Requested range not satisfiable", 416, rangeNotSatisfiableHeaders(totalSize));
    }
    return { start, end: totalSize - 1 };
  }
  const end = Number(parts[2]);
  check(Number.isSafeInteger(end) && end >= 0, "Invalid Range header", 400);
  if (start > end || start >= totalSize || totalSize === 0) {
    throw new Problem("Requested range not satisfiable", 416, rangeNotSatisfiableHeaders(totalSize));
  }
  return { start, end: Math.min(end, totalSize - 1) };
}

async function* iterateByteSource(source, signal) {
  if (source == null) return;
  if (source instanceof Uint8Array) { if (source.byteLength) yield source; return; }
  if (source instanceof ArrayBuffer) { const u = new Uint8Array(source); if (u.byteLength) yield u; return; }
  if (typeof Blob !== "undefined" && source instanceof Blob) {
    const reader = source.stream().getReader();
    try {
      for (;;) {
        signal?.throwIfAborted?.();
        const { done, value } = await reader.read();
        if (done) break;
        if (value?.byteLength) yield value instanceof Uint8Array ? value : new Uint8Array(value);
      }
    } finally { reader.releaseLock(); }
    return;
  }
  if (typeof source.getReader === "function") {
    const reader = source.getReader();
    try {
      for (;;) {
        signal?.throwIfAborted?.();
        const { done, value } = await reader.read();
        if (done) break;
        check(value instanceof Uint8Array || ArrayBuffer.isView(value) || value instanceof ArrayBuffer, "Expected binary stream chunks");
        const u = value instanceof Uint8Array ? value : value instanceof ArrayBuffer ? new Uint8Array(value) : new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
        if (u.byteLength) yield u;
      }
    } finally { reader.releaseLock(); }
    return;
  }
  if (typeof source[Symbol.asyncIterator] === "function" || typeof source[Symbol.iterator] === "function") {
    for await (const part of source) {
      signal?.throwIfAborted?.();
      check(part instanceof Uint8Array || ArrayBuffer.isView(part) || part instanceof ArrayBuffer, "Expected binary chunks");
      const u = part instanceof Uint8Array ? part : part instanceof ArrayBuffer ? new Uint8Array(part) : new Uint8Array(part.buffer, part.byteOffset, part.byteLength);
      if (u.byteLength) yield u;
    }
    return;
  }
  throw new Problem("Expected Uint8Array, ReadableStream, or AsyncIterable source", 400);
}

async function* streamFixedChunks(source, chunkBytes, signal) {
  let buf = new Uint8Array(chunkBytes);
  let used = 0;
  for await (const part of iterateByteSource(source, signal)) {
    for (let off = 0; off < part.byteLength;) {
      signal?.throwIfAborted?.();
      const take = Math.min(chunkBytes - used, part.byteLength - off);
      buf.set(part.subarray(off, off + take), used);
      off += take;
      used += take;
      if (used === chunkBytes) {
        yield buf;
        buf = new Uint8Array(chunkBytes);
        used = 0;
      }
    }
  }
  if (used > 0) yield buf.subarray(0, used);
}

function buildChunkRowStmts(db, manifestId, chunks, uploadId = null) {
  const stmts = [];
  // Use json_each() instead of UNION ALL / multi-row VALUES to stay well under
  // Cloudflare D1's strict SQLITE_MAX_COMPOUND_SELECT and 100-param limits
  // while keeping multi-thousand-part uploads inside one atomic commit batch.
  const rowsPerStmt = 250;
  for (let i = 0; i < chunks.length; i += rowsPerStmt) {
    const slice = chunks.slice(i, i + rowsPerStmt);
    const payload = JSON.stringify(slice.map(c => [c.idx, c.offset, c.size, c.chunkHash, c.r2Key]));
    if (uploadId != null) {
      stmts.push(db.prepare(
        `INSERT OR IGNORE INTO blob_chunks(manifest_id,idx,offset,size,chunk_hash,r2_key)
         SELECT ?, json_extract(value, '$[0]'), json_extract(value, '$[1]'),
                json_extract(value, '$[2]'), json_extract(value, '$[3]'), json_extract(value, '$[4]')
         FROM json_each(?)
         WHERE EXISTS (SELECT 1 FROM graph_uploads WHERE upload_id = ? AND status = 'uploading')`,
      ).bind(manifestId, payload, uploadId));
    } else {
      stmts.push(db.prepare(
        `INSERT OR IGNORE INTO blob_chunks(manifest_id,idx,offset,size,chunk_hash,r2_key)
         SELECT ?, json_extract(value, '$[0]'), json_extract(value, '$[1]'),
                json_extract(value, '$[2]'), json_extract(value, '$[3]'), json_extract(value, '$[4]')
         FROM json_each(?)`,
      ).bind(manifestId, payload));
    }
  }
  return stmts;
}

async function insertChunkRows(db, manifestId, chunks, uploadId = null) {
  await runBatched(db, buildChunkRowStmts(db, manifestId, chunks, uploadId), 50);
}

export const VERIFY_LEAF_BYTES = 32 * 1024;
export const VERIFY_LARGE_LEAF_BYTES = 64 * 1024;

async function sha256Hex(bytes) {
  return toHex(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)));
}

async function computeChunkVerify(bytes) {
  const size = bytes.byteLength;
  const leafBytes = size > (1 << 20) ? VERIFY_LARGE_LEAF_BYTES : VERIFY_LEAF_BYTES;
  if (size <= leafBytes) {
    return { size, sha256: await sha256Hex(bytes), leafBytes: 0, leafHashes: null };
  }
  const leafCount = Math.ceil(size / leafBytes);
  const fullPromise = sha256Hex(bytes);
  const leafDigests = new Array(leafCount);
  const batchSize = 8;
  for (let i = 0; i < leafCount; i += batchSize) {
    const endIdx = Math.min(leafCount, i + batchSize);
    const jobs = [];
    for (let j = i; j < endIdx; j++) {
      const off = j * leafBytes;
      jobs.push(sha256Hex(bytes.subarray(off, Math.min(size, off + leafBytes))));
    }
    const batch = await Promise.all(jobs);
    for (let j = 0; j < batch.length; j++) leafDigests[i + j] = batch[j];
  }
  return { size, sha256: await fullPromise, leafBytes, leafHashes: leafDigests.join("") };
}

function buildChunkVerifyStmts(db, entries) {
  const stmts = [];
  const rowsPerStmt = 100;
  for (let i = 0; i < entries.length; i += rowsPerStmt) {
    const slice = entries.slice(i, i + rowsPerStmt);
    const payload = JSON.stringify(slice.map(e => [e.chunkHash, e.size, e.sha256, e.leafBytes, e.leafHashes]));
    stmts.push(db.prepare(
      `INSERT OR IGNORE INTO blob_chunk_verify(chunk_hash,size,sha256,leaf_bytes,leaf_hashes)
       SELECT json_extract(value, '$[0]'), json_extract(value, '$[1]'),
              json_extract(value, '$[2]'), json_extract(value, '$[3]'), json_extract(value, '$[4]')
       FROM json_each(?)`,
    ).bind(payload));
  }
  return stmts;
}

export async function putLargeGraphBlob(db, bucket, source, options = {}) {
  check(db && bucket, "Public graph unavailable", 503);
  await init(db);
  const {
    actor = "id:system",
    created = Date.now(),
    chunkBytes = DEFAULT_CHUNK_BYTES,
    mediaType = "application/octet-stream",
    label = "id.blob/v1",
    metadata = null,
    room: targetRoom = null,
    multipart = true,
    buildFileTree = false,
    merkle = false,
    maxConcurrency = MAX_R2_CONCURRENCY,
    signal,
  } = options;
  check(Number.isSafeInteger(chunkBytes) && chunkBytes >= 1024 && chunkBytes <= MAX_CHUNK_BYTES,
    "chunkBytes must be between 1 KiB and 8 MiB");
  check(!buildFileTree || chunkBytes <= MAX_TREE_LEAF_BYTES,
    "id.file-tree/v1 leaves must be <= 1 MiB");
  check(typeof mediaType === "string" && mediaType.length > 0 && mediaType.length <= 128, "Invalid mediaType");
  check(typeof label === "string" && label.length > 0 && label.length <= 256, "Invalid label");
  if (targetRoom != null) room(targetRoom);

  const concurrency = Math.max(1, Math.min(MAX_R2_CONCURRENCY, Number(maxConcurrency) || MAX_R2_CONCURRENCY));
  const hasher = merkle ? null : createBlake3();
  const chunksMeta = [];
  const seenHashes = new Set();
  const verifyByHash = new Map();
  const inflight = new Set();
  let dedupedChunks = 0;
  let totalBytes = 0;
  let idx = 0;

  // Optional bounded-memory 32-way id.file-tree/v1 builder (compatible with super/segments.mjs).
  const treeLevels = [];
  const treeNodesToPut = new Set();
  let treePackCount = 0;
  async function flushTreeLevel(node) {
    const row = treeLevels[node.level] ??= [];
    row.push(node);
    if (row.length === MAX_TREE_FANOUT) {
      const children = row.splice(0);
      const bodyBytes = utf8.encode(JSON.stringify(children));
      const hash = digest(bodyBytes);
      const file = { kind: "file", format: "json", label: "id.file-tree/v1", hash, size: bodyBytes.length, sources: [] };
      const treePack = pack({ objects: new Map([[descriptor(file), file]]), blobs: new Map([[hash, bodyBytes]]) }, true);
      const treeId = digest(treePack);
      treePackCount++;
      await bucket.put(key(treeId), treePack, { onlyIf: { etagDoesNotMatch: "*" } });
      await flushTreeLevel({ id: treeId, size: children.reduce((s, c) => s + c.size, 0), level: node.level + 1 });
    }
  }

  let useMultipart = false;
  let mpu = null;
  let mpuKey = null;
  const mpuParts = [];
  const canMultipart = multipart && typeof bucket.createMultipartUpload === "function" && chunkBytes >= (5 << 20);

  let hasStreamErr = false;
  let streamErr = null;
  const trackTask = (set, promise) => {
    const p = Promise.resolve(promise)
      .catch((err) => {
        if (!hasStreamErr) {
          hasStreamErr = true;
          streamErr = err;
        }
      })
      .finally(() => set.delete(p));
    set.add(p);
    return p;
  };

  try {
    for await (const rawChunk of streamFixedChunks(source, chunkBytes, signal)) {
      if (hasStreamErr) throw streamErr;
      signal?.throwIfAborted?.();
      const chunk = rawChunk.byteLength === rawChunk.buffer.byteLength && rawChunk.byteOffset === 0
        ? rawChunk : new Uint8Array(rawChunk);
      if (hasher) hasher.update(chunk);
      const chunkHash = digest(chunk);
      const offset = totalBytes;
      const size = chunk.byteLength;
      totalBytes += size;

      const scheduleVerify = () => {
        if (verifyByHash.has(chunkHash)) return null;
        verifyByHash.set(chunkHash, null);
        return computeChunkVerify(chunk).then((v) => {
          verifyByHash.set(chunkHash, { chunkHash, ...v });
        });
      };

      if (idx === 0 && canMultipart && size === chunkBytes) {
        // Initialize multipart lazily when first full chunk arrives; single-chunk tiny streams fall back if completed on chunk 0.
        mpuKey = `public/v1/mp-${crypto.randomUUID()}`;
        mpu = await bucket.createMultipartUpload(mpuKey);
        useMultipart = true;
      }

      if (useMultipart) {
        const partNumber = idx + 1;
        const r2Key = mpuKey;
        chunksMeta.push({ idx, offset, size, chunkHash, r2Key });
        const verifyPromise = scheduleVerify();
        trackTask(inflight, Promise.all([
          mpu.uploadPart(partNumber, chunk).then(uploaded => {
            mpuParts.push({ partNumber, etag: uploaded.etag });
          }),
          verifyPromise,
        ]));
        if (inflight.size >= concurrency) await Promise.race(inflight);
      } else {
        const r2Key = key(chunkHash);
        chunksMeta.push({ idx, offset, size, chunkHash, r2Key });
        if (seenHashes.has(chunkHash)) {
          dedupedChunks++;
        } else {
          seenHashes.add(chunkHash);
          const verifyPromise = scheduleVerify();
          trackTask(inflight, Promise.all([
            bucket.put(r2Key, chunk, { onlyIf: { etagDoesNotMatch: "*" } }),
            verifyPromise,
          ]));
          if (inflight.size >= concurrency) await Promise.race(inflight);
        }
      }

      if (buildFileTree) {
        const leafFile = { kind: "file", format: "bytes", label: "id.file-slice/v1", hash: chunkHash, size, sources: [] };
        const leafPack = pack({ objects: new Map([[descriptor(leafFile), leafFile]]), blobs: new Map([[chunkHash, chunk]]) }, true);
        const leafId = digest(leafPack);
        treePackCount++;
        trackTask(treeNodesToPut, bucket.put(key(leafId), leafPack, { onlyIf: { etagDoesNotMatch: "*" } }));
        if (treeNodesToPut.size >= concurrency) await Promise.race(treeNodesToPut);
        await flushTreeLevel({ id: leafId, size, level: 0 });
      }
      if (hasStreamErr) throw streamErr;
      idx++;
    }
    await Promise.all(inflight);
    await Promise.all(treeNodesToPut);
    if (hasStreamErr) throw streamErr;
    if (useMultipart && mpu) {
      mpuParts.sort((a, b) => a.partNumber - b.partNumber);
      await mpu.complete(mpuParts);
    }
  } catch (err) {
    await Promise.allSettled(inflight);
    await Promise.allSettled(treeNodesToPut);
    if (mpu && typeof mpu.abort === "function") await mpu.abort().catch(() => {});
    throw hasStreamErr ? streamErr : err;
  }

  let treeRoot = null;
  if (buildFileTree) {
    if (chunksMeta.length === 0) {
      const empty = new Uint8Array();
      const emptyHash = digest(empty);
      const leafFile = { kind: "file", format: "bytes", label: "id.file-slice/v1", hash: emptyHash, size: 0, sources: [] };
      const leafPack = pack({ objects: new Map([[descriptor(leafFile), leafFile]]), blobs: new Map([[emptyHash, empty]]) }, true);
      const leafId = digest(leafPack);
      await bucket.put(key(leafId), leafPack, { onlyIf: { etagDoesNotMatch: "*" } });
      await flushTreeLevel({ id: leafId, size: 0, level: 0 });
    }
    for (let i = 0; i < treeLevels.length; i++) {
      const row = treeLevels[i];
      if (!row?.length) continue;
      if (row.length === 1 && i === treeLevels.length - 1) {
        treeRoot = row[0];
        break;
      }
      const children = row.splice(0);
      const bodyBytes = utf8.encode(JSON.stringify(children));
      const hash = digest(bodyBytes);
      const file = { kind: "file", format: "json", label: "id.file-tree/v1", hash, size: bodyBytes.length, sources: [] };
      const treePack = pack({ objects: new Map([[descriptor(file), file]]), blobs: new Map([[hash, bodyBytes]]) }, true);
      const treeId = digest(treePack);
      await bucket.put(key(treeId), treePack, { onlyIf: { etagDoesNotMatch: "*" } });
      const next = { id: treeId, size: children.reduce((s, c) => s + c.size, 0), level: children[0].level + 1 };
      if (!treeLevels[i + 1]?.length && i === treeLevels.length - 1) {
        treeRoot = next;
        break;
      }
      await flushTreeLevel(next);
    }
  }

  const contentId = hasher
    ? "content/raw-blake3-256." + hasher.digestHex()
    : digest(utf8.encode(JSON.stringify(chunksMeta.map(c => [c.chunkHash, c.size]))));
  const mode = useMultipart ? "multipart" : "chunked";
  const manifestJson = {
    schema: "id.blob/v1",
    content_id: contentId,
    byte_len: totalBytes,
    chunk_bytes: chunkBytes,
    chunk_count: chunksMeta.length,
    mode,
    media_type: mediaType,
    ...(chunksMeta.length <= 16384
      ? { chunks: chunksMeta.map(c => ({ hash: c.chunkHash, size: c.size, key: c.r2Key })) }
      : { chunks_external: true }),
    ...(treeRoot ? { tree_root: treeRoot } : {}),
    ...(metadata ? { metadata } : {}),
  };
  const manifestBytes = utf8.encode(JSON.stringify(manifestJson));
  const manifestHash = digest(manifestBytes);
  const manifestObj = {
    kind: "file",
    format: "json",
    hash: manifestHash,
    size: manifestBytes.length,
    label,
    sources: ["id:blob/v1/" + contentId],
  };
  const manifestId = descriptor(manifestObj);
  const headerBatch = [];
  addObject(db, headerBatch, manifestId, manifestObj, actor, created);
  await saveBlobs(db, bucket, headerBatch, [[manifestHash, manifestBytes]], concurrency);
  headerBatch.push(db.prepare(
    `INSERT OR IGNORE INTO blob_manifests(id,root_hash,byte_len,chunk_bytes,chunk_count,media_type,tree_root,mode,actor,created)
     VALUES(?,?,?,?,?,?,?,?,?,?)`,
  ).bind(
    manifestId, contentId, totalBytes, chunkBytes, chunksMeta.length, mediaType,
    treeRoot ? JSON.stringify(treeRoot) : null, mode, actor, created,
  ));
  if (targetRoom) {
    headerBatch.push(db.prepare("INSERT INTO events(room,id,actor,created) VALUES(?,?,?,?) ON CONFLICT(room,id,actor) DO NOTHING")
      .bind(targetRoom, manifestId, actor, created));
  }
  // Insert chunk rows and SHA-256 verification metadata before publishing blob_manifests so partial failures never expose a dangling manifest.
  const verifyRows = [...verifyByHash.values()].filter(Boolean);
  if (verifyRows.length) await runBatched(db, buildChunkVerifyStmts(db, verifyRows), 50);
  if (chunksMeta.length) await insertChunkRows(db, manifestId, chunksMeta);
  await runBatched(db, headerBatch);

  return {
    id: manifestId,
    object: manifestObj,
    contentId,
    byteLength: totalBytes,
    chunkBytes,
    chunkCount: chunksMeta.length,
    dedupedChunks,
    mode,
    treeRoot,
    treePackCount,
  };
}

// Public graph adapter for the CDC object model. Legacy multipart cleanup
// must never retire a live graph chunk while this writer stages its tree.
const chunkKey = hash => "public/chunks/v1/" + hash;
function chunkReader(db, bucket) {
  return {
    async getNode(id, limit) {
      const row = await db.prepare(
        "SELECT o.hash,b.size,b.data FROM objects o JOIN blobs b ON b.hash=o.hash WHERE o.id=?",
      ).bind(id).first();
      check(row && row.size <= limit, "Chunk manifest unavailable", 503);
      return loadBlob(bucket, row, row);
    },
    async getChunk(hash, size) {
      const value = await bucket.get(chunkKey(hash));
      check(value && value.size === size, "Chunk unavailable", 503);
      return new Uint8Array(await value.arrayBuffer());
    },
    async getFragment(hash, offset, length, size) {
      const value = await bucket.get(chunkKey(hash), { range: { offset, length } });
      check(value && value.size === size, "Chunk unavailable", 503);
      const bytes = new Uint8Array(await value.arrayBuffer());
      check(bytes.length === length, "Chunk fragment unavailable", 503);
      return bytes;
    },
  };
}

export async function putGraphChunkObject(db, bucket, source, {
  actor = "id:system", created = Date.now(), expectedHash, maxBytes, signal,
} = {}) {
  check(db && bucket, "Public graph unavailable", 503);
  await init(db);
  const rows = [];
  const store = {
    ...chunkReader(db, bucket),
    async putNode(id, file, bytes) {
      const batch = [];
      addObject(db, batch, id, file, actor, created);
      await saveBlobs(db, bucket, batch, [[file.hash, bytes]]);
      await db.batch(batch);
    },
    async putChunk(chunkHash, bytes, idx, offset) {
      const r2Key = chunkKey(chunkHash);
      await bucket.put(r2Key, bytes, { onlyIf: { etagDoesNotMatch: "*" } });
      rows.push({ idx, offset, size: bytes.length, chunkHash, r2Key });
    },
  };
  const result = await storeChunkedObject(iterateByteSource(source, signal), store, { expectedHash, maxBytes, signal });
  const { id, file, manifest, count } = result;
  // A staged index alone is never a completion marker or a read authority.
  await insertChunkRows(db, id, rows);
  const commit = [];
  addObject(db, commit, id, file, actor, created);
  commit.push(db.prepare(
    `INSERT OR IGNORE INTO blob_manifests(id,root_hash,byte_len,chunk_bytes,chunk_count,media_type,tree_root,mode,actor,created)
     VALUES(?,?,?,0,?,'application/octet-stream',?,'cdc-v1',?,?)`,
  ).bind(id, file.hash, file.size, count, manifest, actor, created));
  signal?.throwIfAborted();
  await db.batch(commit);
  return result;
}

// Keep the existing pack promotion threshold. The legacy media multipart
// writer is never a fallback for a failed graph object.
async function promoteGraphObjects(db, bucket, blobs, actor, created, signal) {
  for (const [expectedHash, bytes] of blobs) {
    if (bytes.length <= FLAT_LIMIT) continue;
    await putGraphChunkObject(db, bucket, bytes, { actor, created, expectedHash, maxBytes: bytes.length, signal });
    blobs.delete(expectedHash);
  }
}

async function storedChunkFile(db, manifest) {
  const row = await db.prepare("SELECT body FROM objects WHERE id=?").bind(manifest.id).first();
  const file = row && JSON.parse(row.body);
  check(file && file.hash === manifest.root_hash && file.size === manifest.byte_len &&
    file.sources?.[0] === "id:chunks/v1/" + manifest.tree_root,
    "Stored descriptor failed verification", 503);
  return file;
}

// Private adapter only. A host must grant access to the exact descriptor
// before resolving any metadata. No HTTP route is registered here.
export function graphChunkSource(db, bucket, { authorize, maxObjectBytes }) {
  return createPullSource({
    authorize, maxObjectBytes,
    async lookup(object) {
      await init(db);
      const row = await db.prepare(
        "SELECT id,root_hash,byte_len,tree_root FROM blob_manifests WHERE id=? AND mode='cdc-v1'",
      ).bind(object).first();
      check(row, "Unknown chunked object", 404);
      return { file: await storedChunkFile(db, row), store: chunkReader(db, bucket) };
    },
  });
}

async function verifiedChunkStream(db, bucket, manifest, start, end, signal) {
  const file = await storedChunkFile(db, manifest);
  const chunks = readChunkedObject(chunkReader(db, bucket), manifest.id, file,
    { start, end: end + 1, maxBytes: file.size, signal });
  // Fail closed before committing a 200/206 if the first chunk is corrupt.
  let first;
  try { first = await chunks.next(); }
  catch { throw new Problem("Stored content failed verification", 503); }
  return new ReadableStream({
    async pull(controller) {
      const item = first ?? await chunks.next();
      first = null;
      if (item.done) controller.close();
      else controller.enqueue(item.value);
    },
    async cancel() { await chunks.return(); },
  });
}

export async function getGraphBlobRange(db, bucket, targetIdOrHash, options = {}) {
  check(db && bucket, "Public graph unavailable", 503);
  await init(db);
  id(targetIdOrHash);
  // An explicit manifest ID selects its own representation. Raw IDs and
  // ordinary descriptors prefer CDC, even if older media uploads coexist.
  const manifest = await db.prepare(
    `SELECT * FROM blob_manifests WHERE id = ? OR root_hash = ?
     ORDER BY (id = ?) DESC, (mode = 'cdc-v1') DESC LIMIT 1`,
  ).bind(targetIdOrHash, targetIdOrHash, targetIdOrHash).first();

  if (manifest) {
    const totalSize = manifest.byte_len;
    const etag = manifest.root_hash;
    let start = 0, end = totalSize - 1, isPartial = false;
    if (options.rangeHeader != null) {
      const parsed = parseHttpRange(options.rangeHeader, totalSize);
      start = parsed.start;
      end = parsed.end;
      isPartial = true;
    } else if (options.offset !== undefined || options.length !== undefined) {
      const off = nonNegInt(options.offset ?? 0);
      const len = nonNegInt(options.length ?? (totalSize - off));
      if (len === 0) {
        throw new Problem("Requested range not satisfiable", 416, rangeNotSatisfiableHeaders(totalSize));
      }
      if (off >= totalSize || totalSize === 0) {
        throw new Problem("Requested range not satisfiable", 416, rangeNotSatisfiableHeaders(totalSize));
      }
      start = off;
      end = Math.min(off + len - 1, totalSize - 1);
      isPartial = true;
    } else if (options.start !== undefined || options.end !== undefined) {
      const inclusive = options.inclusive !== false;
      start = nonNegInt(options.start ?? 0);
      end = options.end !== undefined ? (inclusive ? nonNegInt(options.end) : nonNegInt(options.end) - 1) : totalSize - 1;
      if (totalSize === 0 || start > end || start >= totalSize) {
        throw new Problem("Requested range not satisfiable", 416, rangeNotSatisfiableHeaders(totalSize));
      }
      end = Math.min(end, totalSize - 1);
      isPartial = start > 0 || end < totalSize - 1 || options.start !== undefined || options.end !== undefined;
    }

    if (manifest.mode === "cdc-v1") {
      const stream = await verifiedChunkStream(db, bucket, manifest, start, end, options.signal);
      return {
        stream, totalSize, start, end, length: end - start + 1, etag, contentType: manifest.media_type,
        chunked: true, chunkBytes: 0, isPartial, manifest,
      };
    }
    if (totalSize === 0) {
      return {
        stream: new ReadableStream({ start(c) { c.close(); } }),
        totalSize: 0, start: 0, end: -1, length: 0, etag, contentType: manifest.media_type,
        chunked: true, chunkBytes: manifest.chunk_bytes, isPartial: false, manifest,
      };
    }

    let chunks;
    if (manifest.chunk_bytes > 0 && manifest.mode !== "variable") {
      const firstIdx = Math.floor(start / manifest.chunk_bytes);
      const lastIdx = Math.floor(end / manifest.chunk_bytes);
      chunks = (await db.prepare(
        `SELECT c.idx, c.offset, c.size, c.chunk_hash, c.r2_key,
                v.sha256 AS verify_sha256, v.leaf_bytes AS verify_leaf_bytes, v.leaf_hashes AS verify_leaf_hashes
         FROM blob_chunks c
         LEFT JOIN blob_chunk_verify v ON v.chunk_hash = c.chunk_hash AND v.size = c.size
         WHERE c.manifest_id = ? AND c.idx BETWEEN ? AND ? ORDER BY c.idx ASC`,
      ).bind(manifest.id, firstIdx, lastIdx).all()).results;
    } else {
      chunks = (await db.prepare(
        `SELECT c.idx, c.offset, c.size, c.chunk_hash, c.r2_key,
                v.sha256 AS verify_sha256, v.leaf_bytes AS verify_leaf_bytes, v.leaf_hashes AS verify_leaf_hashes
         FROM blob_chunks c
         LEFT JOIN blob_chunk_verify v ON v.chunk_hash = c.chunk_hash AND v.size = c.size
         WHERE c.manifest_id = ? AND c.offset <= ? AND (c.offset + c.size) > ? ORDER BY c.idx ASC`,
      ).bind(manifest.id, end, start).all()).results;
    }
    check(chunks.length > 0, "Content temporarily unavailable", 503);
    check(chunks[0].offset <= start, "Content temporarily unavailable", 503);
    for (let i = 1; i < chunks.length; i++) {
      check(chunks[i].offset === chunks[i - 1].offset + chunks[i - 1].size, "Content temporarily unavailable", 503);
    }
    const lastChunk = chunks.at(-1);
    check(lastChunk.offset + lastChunk.size > end, "Content temporarily unavailable", 503);

    const readChunkSlice = async (c) => {
      options.signal?.throwIfAborted?.();
      const localStart = Math.max(0, start - c.offset);
      const localEnd = Math.min(c.size, end + 1 - c.offset);
      const sliceLen = localEnd - localStart;
      // Fast path 1: verified sub-chunk 206 Range read via native WebCrypto SHA-256 leaves.
      if (
        sliceLen < c.size &&
        c.verify_leaf_bytes > 0 &&
        typeof c.verify_leaf_hashes === "string" &&
        c.verify_leaf_hashes.length === Math.ceil(c.size / c.verify_leaf_bytes) * 64
      ) {
        const leafBytes = c.verify_leaf_bytes;
        const firstLeaf = Math.floor(localStart / leafBytes);
        const lastLeaf = Math.floor((localEnd - 1) / leafBytes);
        const alignedStart = firstLeaf * leafBytes;
        const alignedEnd = Math.min(c.size, (lastLeaf + 1) * leafBytes);
        const alignedLen = alignedEnd - alignedStart;
        if (alignedLen < c.size) {
          const baseOffset = manifest.mode === "multipart" ? c.offset : 0;
          const obj = await bucket.get(c.r2_key, { range: { offset: baseOffset + alignedStart, length: alignedLen } });
          const buf = obj ? await obj.arrayBuffer() : null;
          check(buf != null, "Content temporarily unavailable", 503);
          let aligned = new Uint8Array(buf);
          if (manifest.mode === "multipart" && aligned.length === totalSize && aligned.length > alignedLen) {
            aligned = aligned.subarray(baseOffset + alignedStart, baseOffset + alignedEnd);
          } else if (aligned.length === c.size && aligned.length > alignedLen) {
            aligned = aligned.subarray(alignedStart, alignedEnd);
          }
          check(aligned.length === alignedLen, "Stored content failed verification", 503);
          for (let li = firstLeaf; li <= lastLeaf; li++) {
            const leafOff = (li - firstLeaf) * leafBytes;
            const leafLen = Math.min(leafBytes, alignedLen - leafOff);
            const expectedHex = c.verify_leaf_hashes.slice(li * 64, (li + 1) * 64);
            const actualHex = await sha256Hex(aligned.subarray(leafOff, leafOff + leafLen));
            check(actualHex === expectedHex, "Stored content failed verification", 503);
          }
          return aligned.subarray(localStart - alignedStart, localEnd - alignedStart);
        }
      }

      const getOpts = manifest.mode === "multipart" ? { range: { offset: c.offset, length: c.size } } : undefined;
      const obj = await bucket.get(c.r2_key, getOpts);
      const buf = obj ? await obj.arrayBuffer() : null;
      check(buf != null, "Content temporarily unavailable", 503);
      let bytes = new Uint8Array(buf);
      if (manifest.mode === "multipart" && bytes.length === totalSize && bytes.length > c.size) {
        bytes = bytes.subarray(c.offset, c.offset + c.size);
      }
      check(bytes.length === c.size, "Stored content failed verification", 503);
      // Fast path 2: native WebCrypto SHA-256 full-chunk verification (10x+ faster than pure-JS BLAKE3).
      if (typeof c.verify_sha256 === "string" && c.verify_sha256.length === 64) {
        check((await sha256Hex(bytes)) === c.verify_sha256, "Stored content failed verification", 503);
      } else {
        check(digest(bytes) === c.chunk_hash, "Stored content failed verification", 503);
      }
      return bytes.subarray(localStart, localEnd);
    };

    // Eagerly verify the first chunk before emitting HTTP headers so bit corruption fails closed with 503.
    const firstSlice = await readChunkSlice(chunks[0]);
    let cursor = 0;
    let prefetched = null;
    const startPrefetch = (idx) => {
      if (idx >= chunks.length) return null;
      const p = readChunkSlice(chunks[idx]);
      p.catch(() => {});
      return p;
    };
    const stream = new ReadableStream({
      async pull(controller) {
        try {
          if (cursor === 0) {
            cursor = 1;
            if (chunks.length > 1) prefetched = startPrefetch(1);
            controller.enqueue(firstSlice);
            if (chunks.length === 1) controller.close();
            return;
          }
          if (cursor >= chunks.length) { controller.close(); return; }
          const nextIdx = cursor++;
          const current = prefetched ?? readChunkSlice(chunks[nextIdx]);
          prefetched = cursor < chunks.length ? startPrefetch(cursor) : null;
          const slice = await current;
          controller.enqueue(slice);
          if (cursor >= chunks.length) controller.close();
        } catch (err) {
          prefetched = null;
          controller.error(err);
        }
      },
      cancel() {
        prefetched = null;
      },
    });
    return {
      stream, totalSize, start, end, length: end - start + 1, etag,
      contentType: manifest.media_type, chunked: true, chunkBytes: manifest.chunk_bytes, isPartial, manifest,
    };
  }

  // Fallback to legacy single-object / inline blobs table (or promoted >4 MiB blob_manifests keyed by root_hash).
  const row = await db.prepare(
    `SELECT * FROM (SELECT o.id, o.body, b.size, b.data FROM objects o LEFT JOIN blobs b ON b.hash = o.hash WHERE o.id = ?1)
     UNION ALL
     SELECT * FROM (SELECT o.id, o.body, b.size, b.data FROM objects o LEFT JOIN blobs b ON b.hash = o.hash
       WHERE o.hash = ?1 ORDER BY o.seq LIMIT 1)
     LIMIT 1`,
  ).bind(targetIdOrHash).first();
  check(row, "Unknown graph object", 404);
  const obj = JSON.parse(row.body);
  check(obj.kind === "file", "Expected a file", 404);
  if ((row.size == null || obj.size > FLAT_LIMIT) && obj.hash) {
    const byRoot = await db.prepare(
      `SELECT id,mode FROM blob_manifests WHERE root_hash = ? AND byte_len = ?
       ORDER BY (mode = 'cdc-v1') DESC LIMIT 1`,
    ).bind(obj.hash, obj.size).first();
    if (byRoot && (byRoot.mode === "cdc-v1" || row.size == null))
      return getGraphBlobRange(db, bucket, byRoot.id, options);
  }
  if (Array.isArray(obj.sources) && obj.sources.some((s) => typeof s === "string" && s.startsWith("id:blob/v1/"))) {
    throw new Problem("Blob manifest unavailable", 404);
  }
  check(row.size === obj.size, "Content unavailable for this descriptor", 404);
  const totalSize = obj.size;
  let start = 0, end = totalSize - 1, isPartial = false;
  if (options.rangeHeader != null) {
    const parsed = parseHttpRange(options.rangeHeader, totalSize);
    start = parsed.start;
    end = parsed.end;
    isPartial = true;
  } else if (options.offset !== undefined || options.length !== undefined) {
    const off = nonNegInt(options.offset ?? 0);
    const len = nonNegInt(options.length ?? (totalSize - off));
    if (len === 0) {
      throw new Problem("Requested range not satisfiable", 416, rangeNotSatisfiableHeaders(totalSize));
    }
    if (off >= totalSize || totalSize === 0) {
      throw new Problem("Requested range not satisfiable", 416, rangeNotSatisfiableHeaders(totalSize));
    }
    start = off;
    end = Math.min(off + len - 1, totalSize - 1);
    isPartial = true;
  } else if (options.start !== undefined || options.end !== undefined) {
    const inclusive = options.inclusive !== false;
    start = nonNegInt(options.start ?? 0);
    end = options.end !== undefined ? (inclusive ? nonNegInt(options.end) : nonNegInt(options.end) - 1) : totalSize - 1;
    if (totalSize === 0 || start > end || start >= totalSize) {
      throw new Problem("Requested range not satisfiable", 416, rangeNotSatisfiableHeaders(totalSize));
    }
    end = Math.min(end, totalSize - 1);
    isPartial = start > 0 || end < totalSize - 1 || options.start !== undefined || options.end !== undefined;
  }

  let slice;
  if (row.data !== null || !isPartial) {
    const full = await loadBlob(bucket, obj, row);
    slice = totalSize === 0 ? full : full.subarray(start, end + 1);
  } else {
    const len = end - start + 1;
    const r2Obj = await bucket.get(key(obj.hash), { range: { offset: start, length: len } });
    const buf = r2Obj ? await r2Obj.arrayBuffer() : null;
    check(buf != null, "Content temporarily unavailable", 503);
    let bytes = new Uint8Array(buf);
    if (bytes.length === totalSize && len < totalSize) {
      bytes = bytes.subarray(start, end + 1);
    }
    check(bytes.length === len, "Stored content failed verification", 503);
    slice = bytes;
  }
  const stream = new ReadableStream({
    start(controller) {
      if (slice.byteLength) controller.enqueue(slice);
      controller.close();
    },
  });
  return {
    stream, totalSize, start, end, length: totalSize === 0 ? 0 : end - start + 1,
    etag: obj.hash, contentType: "application/octet-stream", chunked: false, chunkBytes: totalSize, isPartial,
  };
}

export async function putChunkedPack(db, bucket, itemsOrPack, options = {}) {
  check(db && bucket, "Public graph unavailable", 503);
  await init(db);
  const {
    actor = "id:system",
    created = Date.now(),
    room: targetRoom = null,
    batchChunkSize = MAX_D1_BATCH_STMTS,
    concurrency = MAX_R2_CONCURRENCY,
    dedupeExisting = true,
    createPackRoot = false,
  } = options;
  if (targetRoom != null) room(targetRoom);
  const limitBatch = Math.max(1, Math.min(100, Number(batchChunkSize) || MAX_D1_BATCH_STMTS));

  let objectsMap = new Map();
  let blobsMap = new Map();
  if (itemsOrPack?.objects instanceof Map) {
    objectsMap = itemsOrPack.objects;
    blobsMap = itemsOrPack.blobs instanceof Map ? itemsOrPack.blobs : new Map();
  } else if (Array.isArray(itemsOrPack) || (itemsOrPack && typeof itemsOrPack[Symbol.iterator] === "function")) {
    if (options.blobs instanceof Map) blobsMap = options.blobs;
    for (const obj of itemsOrPack) {
      const oid = descriptor(obj);
      objectsMap.set(oid, obj);
    }
  } else {
    throw new Problem("Expected pack object or descriptor iterable", 400);
  }
  check(objectsMap.size > 0, "Expected at least 1 graph object", 400);

  // Pre-validate EVERY object descriptor and EVERY supplied blob BEFORE mutating D1 or R2 (atomic rollback guarantee).
  const validatedObjects = new Map();
  const validatedBlobs = new Map();
  const blobMeta = new Map();
  let bytesTotal = 0;
  for (const [oid, obj] of objectsMap) {
    id(oid);
    check(descriptor(obj) === oid, "Descriptor digest mismatch", 400);
    validatedObjects.set(oid, obj);
    if (obj.kind === "file") {
      check(!blobMeta.has(obj.hash) || blobMeta.get(obj.hash) === obj.size, "Conflicting content sizes", 400);
      blobMeta.set(obj.hash, obj.size);
    }
  }
  for (const [hash, raw] of blobsMap) {
    id(hash);
    const bytes = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
    check(digest(bytes) === hash, "Blob digest mismatch", 400);
    if (blobMeta.has(hash)) check(bytes.length === blobMeta.get(hash), "Blob length mismatch", 400);
    if (!validatedBlobs.has(hash)) {
      validatedBlobs.set(hash, bytes);
      bytesTotal += bytes.length;
    }
  }

  // Use one bounded JSON parameter per read. Both probes use existing hash
  // indexes. Never dedupe a new large graph object against a legacy copy.
  const existingHashes = new Set();
  if (dedupeExisting && validatedBlobs.size > 0) {
    const lookup = db.prepare(
      `SELECT j.key AS slot FROM json_each(?) AS j
       WHERE EXISTS (SELECT 1 FROM blobs b WHERE b.hash = j.value AND b.size <= ${FLAT_LIMIT})
          OR EXISTS (SELECT 1 FROM blob_manifests m WHERE m.root_hash = j.value
                     AND (m.mode = 'cdc-v1' OR m.byte_len <= ${FLAT_LIMIT}))`,
    );
    let page = [];
    async function flush() {
      const { results } = await lookup.bind(JSON.stringify(page)).all();
      for (const row of results) existingHashes.add(page[row.slot]);
      page = [];
    }
    for (const hash of validatedBlobs.keys()) {
      page.push(hash);
      if (page.length === MAX_DEDUPE_HASHES) await flush();
    }
    if (page.length) await flush();
  }

  const newBlobs = new Map(validatedBlobs);
  for (const hash of existingHashes) newBlobs.delete(hash);
  await promoteGraphObjects(db, bucket, newBlobs, actor, created, options.signal);

  const stmts = [];
  let root = null;
  if (createPackRoot) {
    const summaryObj = { kind: "pack", label: validatedObjects.size + " objects", size: validatedObjects.size };
    root = digest(utf8.encode(JSON.stringify(summaryObj)));
    addObject(db, stmts, root, summaryObj, actor, created);
  }
  const objEntries = [...validatedObjects];
  const objsPerStmt = 10; // 10 * 9 = 90 <= D1 C17 100 bound params
  for (let i = 0; i < objEntries.length; i += objsPerStmt) {
    const slice = objEntries.slice(i, i + objsPerStmt);
    const args = [];
    for (const [oid, obj] of slice) {
      args.push(oid, JSON.stringify(obj), obj.hash ?? null, obj.from ?? null, obj.to ?? null,
        obj.undirected ? 1 : 0, obj.subject ?? null, actor, created);
    }
    stmts.push(db.prepare(
      `INSERT INTO objects(id,body,hash,src,dst,symmetric,subject,actor,created) VALUES ${slice.map(() => "(?,?,?,?,?,?,?,?,?)").join(",")} ON CONFLICT(id) DO NOTHING`,
    ).bind(...args));
  }
  if (root) {
    for (let i = 0; i < objEntries.length; i += 45) {
      const slice = objEntries.slice(i, i + 45);
      const args = [];
      for (const [oid] of slice) args.push(root, oid);
      stmts.push(db.prepare(
        `INSERT OR IGNORE INTO members(root,member) VALUES ${slice.map(() => "(?,?)").join(",")}`,
      ).bind(...args));
    }
  }
  if (targetRoom) {
    for (let i = 0; i < objEntries.length; i += 20) {
      const slice = objEntries.slice(i, i + 20);
      const args = [];
      for (const [oid] of slice) args.push(targetRoom, oid, actor, created);
      stmts.push(db.prepare(
        `INSERT INTO events(room,id,actor,created) VALUES ${slice.map(() => "(?,?,?,?)").join(",")} ON CONFLICT(room,id,actor) DO NOTHING`,
      ).bind(...args));
    }
  }
  const blobEntries = [...newBlobs];
  const extBlobs = blobEntries.filter(([, bytes]) => bytes.length > INLINE);
  if (extBlobs.length) {
    await putPool(extBlobs, concurrency, ([hash, bytes]) =>
      bucket.put(key(hash), bytes, { onlyIf: { etagDoesNotMatch: "*" } }));
  }
  for (let i = 0; i < blobEntries.length; i += 30) {
    const slice = blobEntries.slice(i, i + 30);
    const args = [];
    const tuples = slice.map(([hash, bytes]) => blobTuple(args, hash, bytes));
    stmts.push(db.prepare(
      `INSERT INTO blobs(hash,size,data) VALUES ${tuples.join(",")} ON CONFLICT(hash) DO NOTHING`,
    ).bind(...args));
  }
  const batches = Math.ceil(stmts.length / limitBatch);
  await runBatched(db, stmts, limitBatch);

  return {
    root,
    objectCount: validatedObjects.size,
    uniqueBlobs: validatedBlobs.size,
    dedupedBlobs: existingHashes.size,
    batchCount: batches,
    bytesTotal,
  };
}

async function drainRetiredChunks(db, bucket, now = Date.now(), options = {}) {
  const limit = options?.limit == null ? 8 : Math.max(1, Math.min(64, nonNegInt(options.limit)));
  const clockNow = Math.max(now, Date.now());
  const candidates = (await db.prepare(
    `SELECT r2_key, chunk_hash FROM graph_retired_chunks
     WHERE retire_after <= ?
       AND (state = 'pending' OR lease_expires <= ?)
       AND NOT EXISTS (SELECT 1 FROM graph_chunk_leases l WHERE l.r2_key = graph_retired_chunks.r2_key AND l.expires > ?)
     ORDER BY retire_after ASC
     LIMIT ?`,
  ).bind(now, clockNow, clockNow, limit).all()).results ?? [];
  let deletedChunks = 0;
  for (const { r2_key, chunk_hash } of candidates) {
    const deleteToken = crypto.randomUUID();
    const fenceNow = Math.max(now, Date.now());
    const fence = await db.prepare(
      `UPDATE graph_retired_chunks
       SET state = 'deleting', delete_token = ?, lease_expires = ?
       WHERE r2_key = ?
         AND retire_after <= ?
         AND (state = 'pending' OR lease_expires <= ?)
         AND NOT EXISTS (SELECT 1 FROM blob_chunks WHERE chunk_hash = ?)
         AND NOT EXISTS (SELECT 1 FROM graph_upload_parts WHERE chunk_hash = ?)
         AND NOT EXISTS (SELECT 1 FROM blobs WHERE hash = ?)
         AND NOT EXISTS (SELECT 1 FROM graph_chunk_leases WHERE r2_key = ? AND expires > ?)`,
    ).bind(
      deleteToken, fenceNow + CHUNK_LEASE_TTL_MS,
      r2_key, now, fenceNow,
      chunk_hash, chunk_hash, chunk_hash,
      r2_key, fenceNow,
    ).run();
    if ((fence?.meta?.changes ?? 0) === 0) {
      await db.prepare(
        `DELETE FROM graph_retired_chunks
         WHERE r2_key = ? AND (state = 'pending' OR lease_expires <= ?)
           AND (EXISTS (SELECT 1 FROM blob_chunks WHERE chunk_hash = ?)
             OR EXISTS (SELECT 1 FROM graph_upload_parts WHERE chunk_hash = ?)
             OR EXISTS (SELECT 1 FROM blobs WHERE hash = ?))`,
      ).bind(r2_key, fenceNow, chunk_hash, chunk_hash, chunk_hash).run();
      continue;
    }
    let deleted = false;
    try {
      await bucket.delete?.(r2_key);
      deleted = true;
      deletedChunks++;
    } finally {
      if (deleted) {
        await db.batch([
          db.prepare("DELETE FROM graph_retired_chunks WHERE r2_key = ? AND delete_token = ?")
            .bind(r2_key, deleteToken),
          db.prepare(
            `DELETE FROM blob_chunk_verify
             WHERE chunk_hash = ?
               AND NOT EXISTS (SELECT 1 FROM blob_chunks WHERE chunk_hash = ?)
               AND NOT EXISTS (SELECT 1 FROM graph_upload_parts WHERE chunk_hash = ?)
               AND NOT EXISTS (SELECT 1 FROM graph_chunk_leases WHERE chunk_hash = ?)`,
          ).bind(chunk_hash, chunk_hash, chunk_hash, chunk_hash),
        ]);
      } else {
        await db.prepare(
          "UPDATE graph_retired_chunks SET state = 'pending', delete_token = NULL, lease_expires = 0 WHERE r2_key = ? AND delete_token = ?",
        ).bind(r2_key, deleteToken).run();
      }
    }
  }
  return deletedChunks;
}

export async function cleanupExpiredUploads(db, bucket, now = Date.now(), options = {}) {
  check(db && bucket, "Public graph unavailable", 503);
  const graceMs = options?.graceMs == null ? DEFAULT_GRAPH_GC_GRACE_MS : nonNegInt(options.graceMs);
  const maxUploads = options?.limit == null ? 64 : Math.max(1, Math.min(64, nonNegInt(options.limit)));
  const maxDeletes = options?.limit == null ? 8 : Math.max(1, Math.min(64, nonNegInt(options.limit)));
  await init(db);
  await db.prepare("DELETE FROM graph_chunk_leases WHERE expires <= ?").bind(now).run();
  const expired = (await db.prepare(
    `SELECT upload_id FROM graph_uploads WHERE status IN ('uploading','aborted') AND expires <= ? ORDER BY expires ASC LIMIT ?`,
  ).bind(now, maxUploads).all()).results ?? [];
  let cleanedUploads = 0;
  if (expired.length > 0) {
    const ids = expired.map((r) => r.upload_id);
    const ph = ids.map(() => "?").join(",");
    const retireAfter = now + graceMs;
    const batchRes = await db.batch([
      db.prepare(
        `INSERT INTO graph_retired_chunks(r2_key, chunk_hash, retire_after, state, delete_token, lease_expires)
         SELECT DISTINCT p.r2_key, p.chunk_hash, ?, 'pending', NULL, 0
         FROM graph_upload_parts p
         JOIN graph_uploads u ON u.upload_id = p.upload_id
         WHERE u.upload_id IN (${ph}) AND u.status IN ('uploading','aborted') AND u.expires <= ?
         ON CONFLICT(r2_key) DO UPDATE SET retire_after = min(graph_retired_chunks.retire_after, excluded.retire_after)
         WHERE graph_retired_chunks.state = 'pending'`,
      ).bind(retireAfter, ...ids, now),
      db.prepare(
        `DELETE FROM graph_upload_parts
         WHERE upload_id IN (
           SELECT upload_id FROM graph_uploads
           WHERE upload_id IN (${ph}) AND status IN ('uploading','aborted') AND expires <= ?
         )`,
      ).bind(...ids, now),
      db.prepare(
        `DELETE FROM graph_uploads WHERE upload_id IN (${ph}) AND status IN ('uploading','aborted') AND expires <= ?`,
      ).bind(...ids, now),
    ]);
    cleanedUploads = batchRes?.[2]?.meta?.changes ?? 0;
  }
  const deletedChunks = await drainRetiredChunks(db, bucket, now, { limit: maxDeletes });
  return { cleanedUploads, deletedChunks };
}

async function publicRaster(db,bucket,file) {
  const row=await db.prepare(`SELECT o.body,b.size,b.data FROM objects o
    JOIN blobs b ON b.hash=o.hash WHERE o.id=?`).bind(file).first();
  check(row,"Image not found",404);
  const obj=JSON.parse(row.body);
  check(obj.format==="bytes" && obj.size<=MAX_IMAGE,"Use a PNG or JPEG file up to 512 KiB",415);
  const bytes=await loadBlob(bucket,obj,row), type=rasterType(bytes);
  check(type,"Invalid or oversized raster",415);
  return {bytes,type};
}

async function contextFor(db,bucket,msg,channel,reply,add,blobs) {
  let target=msg.target==null?null:normalized(normalizeTarget,msg.target);
  let category=msg.category==null?null:normalized(normalizeCategory,msg.category);
  if (reply) {
    const parent=await db.prepare(`SELECT c.target,c.category FROM events e
      LEFT JOIN post_context c ON c.seq=e.seq WHERE e.room=? AND e.id=?`).bind(channel,reply).first();
    check(parent,"Reply target not found in this room",404);
    check((target===null || target===parent.target) && (category===null || category===parent.category),
      "A reply must stay on the same link and in the same category",409);
    target=parent.target;
    category=parent.category;
  }
  const quote=msg.quote==null?null:id(msg.quote);
  if (quote) check(await db.prepare("SELECT 1 FROM events WHERE id=?").bind(quote).first(),
    "Quoted public post not found",404);

  function file(bytes,label,format) {
    const hash=digest(bytes);
    blobs.set(hash,bytes);
    return add({kind:"file",format,hash,size:bytes.length,label,sources:[]});
  }
  let subject=target;
  if (target?.startsWith("content/")) {
    check(await db.prepare("SELECT 1 FROM objects WHERE id=?").bind(id(target)).first(),
      "Public graph object not found",404);
  } else if (target) {
    // Every spelling of the same normalized URL shares one graph node.
    // Persist the reference as plain text. The Worker never resolves it.
    subject=file(utf8.encode(target),"Discussion target","text");
  }

  let image=msg.image==null?null:id(msg.image);
  if (msg.imageData!=null) {
    check(!image,"Choose an image ID or an upload");
    const bytes=decodeRaster(msg.imageData);
    check(bytes,"Use a static PNG or JPEG up to 512 KiB, 4096 per side and 12 MP",415);
    image=file(bytes,"Discussion image","bytes");
  } else if (image) await publicRaster(db,bucket,image);

  return {target,category,quote,image,subject};
}

async function publishSprite(db,bucket,msg,actor,created) {
  check(msg && typeof msg==="object" && !Array.isArray(msg) &&
    Object.keys(msg).every(key=>key==="sprite" || key==="parent"),"Expected a sprite and optional parent");
  const {sprite,parent=null}=msg;
  let content;
  // Rebuild the canonical data. Editor state, import paths and caller-supplied
  // metadata never enter the graph or determine authorship.
  try { content=encode(sprite); } catch { throw new Problem("Invalid sprite data",400); }
  check(content.byteLength<=MAX_SPRITE,"Sprite exceeds 1 MiB",413);
  // Distinct, server-selected provenance prevents a signed copy from
  // preempting a catalog ID, even when its name and bytes are identical.
  const catalog=actor===CATALOG;
  const sources=catalog?["id:sprite/v1","id:sprite/v1/catalog"]:["id:sprite/v1"];
  const file={kind:"file",format:"json",hash:digest(content),label:sprite.name,
    size:content.byteLength,sources};
  const root=descriptor(file);
  const lookup=oid=>db.prepare("SELECT parent FROM sprite_index WHERE id=?").bind(oid);
  if (parent!=null) {
    check(id(parent)!==root,"A sprite cannot remix itself");
    check(await lookup(parent).first(),"Original sprite not found",404);
  }
  function published(row) {
    check(parent===null || row.parent===parent,"This sprite already has different provenance",409);
    return root;
  }
  const existing=await lookup(root).first();
  const alias=()=>db.prepare("INSERT OR IGNORE INTO sprite_refs(version,name,id) VALUES(?,?,?)")
    .bind(catalogVersion,sprite.name,root);
  if (existing) {
    if (catalog) await alias().run();
    return published(existing);
  }

  const batch=[];
  addObject(db,batch,root,file,actor,created);
  const sha=await crypto.subtle.digest("SHA-256",content);
  const metadata={
    sha256:Array.from(new Uint8Array(sha),b=>b.toString(16).padStart(2,"0")).join(""),
    slot:sprite.slot,width:sprite.width,height:sprite.height,frames:sprite.frames.length,
  };
  for (const [key,value] of Object.entries(metadata)) {
    const prop={kind:"property",subject:root,key,value};
    addObject(db,batch,descriptor(prop),prop,actor,created);
  }
  await saveBlobs(db,bucket,batch,[[file.hash,content]]);
  // D1 batches are atomic. Concurrent retries, even from another user, can
  // never replace the first publisher or attach a second parent to this ID.
  batch.push(db.prepare(`INSERT INTO events(room,id,actor,created)
    SELECT 'sprites',?,?,? WHERE NOT EXISTS (SELECT 1 FROM sprite_index WHERE id=?)`)
    .bind(root,actor,created,root));
  batch.push(db.prepare(`INSERT INTO sprite_index(seq,id,name,slot,sha256,width,height,frames,parent)
    SELECT seq,id,?,?,?,?,?,?,? FROM events WHERE room='sprites' AND id=? AND actor=?
    ON CONFLICT(id) DO NOTHING`).bind(sprite.name,metadata.slot,metadata.sha256,metadata.width,
      metadata.height,metadata.frames,parent,root,actor));
  if (parent) {
    const link={kind:"link",from:root,to:parent,relation:"remix-of",note:""};
    batch.push(db.prepare(`INSERT INTO objects(id,body,src,dst,symmetric,actor,created)
      SELECT ?,?,?,?,0,?,? WHERE EXISTS(SELECT 1 FROM sprite_index WHERE id=? AND parent=?)
      ON CONFLICT(id) DO NOTHING`).bind(descriptor(link),JSON.stringify(link),root,parent,actor,created,root,parent));
  }
  if (catalog) batch.push(alias());
  batch.push(lookup(root));
  const results=await db.batch(batch);
  return published(results.at(-1).results[0]);
}

// Global aliases are durable. Limit in-flight work within a single graph
// isolate as well, sharing only the scalar ID across concurrent requests.
const pendingRefs=new WeakMap();
async function resolveCatalog(env,db,name) {
  const cached=await db.prepare("SELECT id FROM sprite_refs WHERE version=? AND name=?")
    .bind(catalogVersion,name).first();
  if (cached) return cached.id;
  let art;
  try { art=await catalogSprite(name,env); }
  catch (error) {
    if (error?.status===413) throw new Problem("Catalog image is too large. Choose a smaller sprite or tile.",413);
    if (error?.status===404) throw new Problem("Unknown catalog sprite. Check its exact name.",404);
    if (error?.status===415 || error?.status===422)
      throw new Problem("This item cannot be converted to a sprite. Choose a supported raster image.",422);
    throw new Problem("Catalog source unavailable. Retry in a moment or choose another asset.",503);
  }
  check(art,"Unknown catalog sprite. Check its exact name.",404);
  check(art.name===name,"Catalog name mismatch. Refresh the catalog and try again.",409);
  return publishSprite(db,env.GRAPH_BLOBS,{sprite:art},CATALOG,Date.now());
}

async function referenceSprite(request,env,db=env.GRAPH) {
  check(request.headers.get("content-type")?.split(";")[0]==="application/json","Expected a catalog reference as JSON",415);
  const length=Number(request.headers.get("content-length"));
  check(length>0 && length<=1024,"Expected a catalog name up to 240 characters",413);
  const bytes=await request.arrayBuffer();
  check(bytes.byteLength===length,"Length mismatch");
  let data;
  try { data=JSON.parse(new TextDecoder("utf-8",{fatal:true}).decode(bytes)); }
  catch { throw new Problem("Invalid JSON",400); }
  check(data && Object.keys(data).length===1 && Object.hasOwn(data,"reference") && validName(data.reference),
    "Supply only the exact catalog name in reference");
  const name=data.reference;
  if (!pendingRefs.has(db)) pendingRefs.set(db,new Map());
  const inflight=pendingRefs.get(db);
  if (!inflight.has(name)) {
    check(inflight.size<24,"Catalog busy. Retry in a moment.",429);
    inflight.set(name,resolveCatalog(env,db,name).finally(()=>inflight.delete(name)));
  }
  return json({id:await inflight.get(name)});
}

async function publish(request,db,bucket,actor,url,committed) {
  const type = request.headers.get("content-type")?.split(";")[0];
  const isPack=type==="application/octet-stream";
  check(isPack || type==="application/json","Expected a graph pack or JSON",415);
  const isSprite=url.searchParams.get("room")==="sprites";
  check(url.searchParams.getAll("room").length<=1,"Duplicate room");
  check(!isSprite || !isPack,"Expected a JSON sprite",415);
  const length=Number(request.headers.get("content-length"));
  const maxLength=isPack?MAX_PACK:isSprite?MAX_SPRITE+4096:900000;
  check(length>0 && length<=maxLength,"Missing or excessive request size",413);
  const bytes=new Uint8Array(await request.arrayBuffer());
  check(bytes.length===length,"Length mismatch");
  const created=Date.now(), batch=[];
  let root, channel, reply=null, blobs, context, actionFields={verb:"collection"};
  function add(obj) {
    const oid=descriptor(obj);
    addObject(db,batch,oid,obj,actor,created);
    return oid;
  }
  if (isPack) {
    channel=room(url.searchParams.get("room"));
    check(channel==="connections","Use the connections room for graph packs");
    let graph;
    try { graph=unpack(bytes); } catch { throw new Problem("Invalid graph pack or damaged content",400); }
    check(graph.objects.size>0 && graph.objects.size<=MAX_OBJECTS,"Expected 1–250 graph objects",413);
    const metadata=pack(graph,false);
    root=digest(metadata);
    const label=graph.objects.size===1?"1 object":graph.objects.size+" objects";
    addObject(db,batch,root,{kind:"pack",label,size:metadata.length},actor,created);
    for (const [oid,obj] of graph.objects) {
      addObject(db,batch,oid,obj,actor,created);
      batch.push(db.prepare("INSERT OR IGNORE INTO members(root,member) VALUES(?,?)").bind(root,oid));
    }
    blobs=graph.blobs;
    await promoteGraphObjects(db, bucket, blobs, actor, created, request.signal);
  } else {
    let msg;
    try { msg=JSON.parse(new TextDecoder("utf-8",{fatal:true}).decode(bytes)); }
    catch { throw new Problem("Invalid JSON",400); }
    if (isSprite) return json({id:await publishSprite(db,bucket,msg,actor,created)});
    const fields=["room","text","replyTo","nonce","target","category","quote","image","imageData","viewer","verb","refs"];
    check(msg && typeof msg==="object" && !Array.isArray(msg) && Object.keys(msg).every(k=>fields.includes(k)),
      "Expected a public message");
    check(!Object.hasOwn(msg,"viewer") || msg.viewer===actor,"Account changed. Refresh before posting.",409);
    channel=room(msg.room);
    check(channel!=="connections","Use a graph pack for Connections");
    check(channel!=="sprites","Use Sprite Studio to publish artwork");
    check(typeof msg.nonce==="string" && /^[a-zA-Z0-9_-]{12,80}$/.test(msg.nonce),"Supply a unique message nonce");
    check(typeof msg.text==="string" && msg.text.trim() && !/[\ud800-\udfff]/u.test(msg.text),"Expected non-empty UTF-8 text");
    const content=utf8.encode(msg.text);
    check(content.length<=32768,"Message exceeds 32 KiB",413);
    reply=msg.replyTo==null?null:id(msg.replyTo);
    blobs=new Map();
    const {target,category,quote,image,subject}=await contextFor(db,bucket,msg,channel,reply,add,blobs);
    const custom=Object.hasOwn(msg,"verb") || Object.hasOwn(msg,"refs");
    const refs=Object.hasOwn(msg,"refs")?msg.refs:[];
    check(Array.isArray(refs) && refs.length<=8 && new Set(refs).size===refs.length,
      "Use up to eight distinct public references");
    if (refs.length) {
      const found=await db.prepare("SELECT count(*) AS n FROM objects WHERE id IN ("+refs.map(()=>"?").join(",")+")")
        .bind(...refs.map(id)).first();
      check(found.n===refs.length,"Unknown public reference",404);
    }
    const verb=custom?msg.verb:reply?"reply":quote?"quote":target?"comment":"post";
    check(!custom || (typeof verb==="string" && appVerb.test(verb) && target),
      "Use an app.* verb and explicit target for an app action");
    actionFields={verb,target,subject,category,quote,image,replyTo:reply,refs};
    const rich=!!(target || category || quote || image);
    // Preserve every legacy ID, but commit rich messages to the entire
    // normalized context, including the image descriptor (not upload form).
    const suffix=rich?"/context/"+digest(utf8.encode(JSON.stringify(custom?[target,category,quote,image,verb,refs]:[target,category,quote,image]))):"";
    const hash=digest(content);
    root=add({kind:"file",format:"text",hash,size:content.length,label:channel+" / "+msg.nonce,
      sources:["id:public/"+actor+"/"+channel+"/"+msg.nonce+(reply?"/"+reply:"")+suffix]});
    blobs.set(hash,content);
    // A quote of a long post should not trigger one R2 read per card.
    if (rich || content.length>INLINE) context=[target,category,quote,image,
      content.length>INLINE?preview(msg.text):null];
  }
  const action=activity({actor,room:channel,object:root,...actionFields});
  add(action.object);
  blobs.set(action.object.hash,action.bytes);
  const edges=relations(root,action.value,action.id);
  for (const edge of edges) add(edge.object);
  await saveBlobs(db,bucket,batch,blobs);
  const eventIndex=batch.length;
  batch.push(db.prepare(`INSERT INTO events(room,id,actor,created,reply) VALUES(?,?,?,?,?)
    ON CONFLICT(room,id,actor) DO NOTHING`).bind(channel,root,actor,created,reply));
  if (context) batch.push(db.prepare(`INSERT OR IGNORE INTO post_context(seq,target,category,quote_id,image,preview)
    SELECT seq,?,?,?,?,? FROM events WHERE room=? AND id=? AND actor=?`).bind(...context,channel,root,actor));
  batch.push(db.prepare(`INSERT OR IGNORE INTO publication_actions(seq,id,verb,body,edge)
    SELECT seq,?,?,?,? FROM events WHERE room=? AND id=? AND actor=?`)
    .bind(action.id,action.value.verb,JSON.stringify(action.value),edges.at(-1).id,channel,root,actor));
  const referenced=targets(action.value);
  batch.push(db.prepare(`INSERT OR IGNORE INTO publication_refs(ref,seq)
    SELECT j.value,a.seq FROM publication_actions a,json_each(?) j WHERE a.id=?`)
    .bind(JSON.stringify(referenced),action.id));
  const result=await db.batch(batch);
  // The UNIQUE event insert is the idempotency boundary. Replaying a
  // nonce returns the original receipt without waking all readers again.
  if (!isPack && committed && result[eventIndex].meta.changes>0) {
    try { committed(channel); } catch { console.warn("Public chat notice unavailable"); }
  }
  return json(url.searchParams.get("details")==="1"?
    {id:root,action:action.id,image:action.value.image}:{id:root});
}

async function download(db,bucket,root,full) {
  const {results}=await db.prepare(`SELECT o.id,o.body${full?",b.data,b.size":""} FROM members m
    JOIN objects o ON o.id=m.member ${full?"LEFT JOIN blobs b ON b.hash=o.hash":""}
    WHERE m.root=?`).bind(root).all();
  check(results.length,"Unknown graph pack",404);
  const graph={objects:new Map(),blobs:new Map()};
  for (const row of results) graph.objects.set(row.id,JSON.parse(row.body));
  const metadata=pack(graph,false);
  check(digest(metadata)===root,"Stored graph failed verification",503);
  if (!full) return binary(metadata);
  let total=metadata.length;
  for (const row of results) {
    const obj=graph.objects.get(row.id);
    if (obj.kind!=="file" || graph.blobs.has(obj.hash)) continue;
    total+=obj.size;
    check(total<=MAX_PACK,"Full pack exceeds 8 MiB",413);
    if (row.size == null || obj.size > FLAT_LIMIT) {
      const cdc = await db.prepare(
        "SELECT id FROM blob_manifests WHERE root_hash=? AND byte_len=? AND mode='cdc-v1' LIMIT 1",
      ).bind(obj.hash, obj.size).first();
      if (cdc) {
        const { stream } = await getGraphBlobRange(db, bucket, cdc.id);
        graph.blobs.set(obj.hash, new Uint8Array(await new Response(stream).arrayBuffer()));
        continue;
      }
    }
    check(row.size === obj.size, "Only references are available for some files", 409);
    graph.blobs.set(obj.hash,await loadBlob(bucket,obj,row));
  }
  return binary(pack(graph,true));
}

function preview(text) {
  const chars=Array.from(text);
  return chars.length>320?chars.slice(0,320).join("")+"…":text;
}

function inlineText(object,data,size) {
  if (object.format==="text" && data!=null && size===object.size) {
    const bytes=new Uint8Array(data);
    if (digest(bytes)===object.hash) return new TextDecoder("utf-8",{ignoreBOM:true}).decode(bytes);
  }
}

function item(row) {
  const {seq,id,actor,created,reply,body}=row, object=JSON.parse(body);
  const result={seq,id,actor,created,object};
  if (reply) result.replyTo=reply;
  if (row.children!=null) result.hasReplies=!!row.children;
  const text=inlineText(object,row.data,row.size);
  if (text!=null) result.text=text;
  for (const field of ["room","target","category","image","action"]) {
    if (row[field]!=null) result[field]=row[field];
  }
  if (row.in_forum) result.hasForumQuotes=true;
  if (row.quote_id && row.qactor) {
    result.quote=row.quote_id;
    const quoted={id:row.quote_id,room:row.qroom,actor:row.qactor};
    if (row.qtarget) quoted.target=row.qtarget;
    const source=row.qpreview ?? inlineText(JSON.parse(row.qbody),row.qdata,row.qsize);
    if (source!=null) quoted.text=preview(source);
    result.quoted=quoted;
  }
  return result;
}

// Rich metadata is opt-in so strict graph clients can keep verifying their
// original item schema. For a pack published more than once, attribute its
// first publication. A quote never expands a quote of its own.
const detailFields=`,(SELECT id FROM publication_actions WHERE seq=e.seq) AS action,e.room,c.target,c.category,c.image,c.quote_id,
    EXISTS(SELECT 1 FROM post_context ref JOIN events f ON f.seq=ref.seq
      WHERE ref.quote_id=e.id AND f.room='forum') AS in_forum,
    q.room AS qroom,q.actor AS qactor,qc.target AS qtarget,qc.preview AS qpreview,
    qo.body AS qbody,qb.data AS qdata,qb.size AS qsize`;
const quoteJoins=`
  LEFT JOIN events q ON q.seq=(SELECT seq FROM events WHERE id=c.quote_id ORDER BY seq LIMIT 1)
  LEFT JOIN post_context qc ON qc.seq=q.seq
  LEFT JOIN objects qo ON qo.id=q.id
  LEFT JOIN blobs qb ON qb.hash=qo.hash`;

// The room event (not a raw object or link) is the authority for membership.
// Only direct children are fetched. Opening a nested reply costs one page,
// independent of the depth or age of the conversation.
function roomRows(details,filtered) {
  const context=filtered?" JOIN post_context c ON c.seq=e.seq":
    details?" LEFT JOIN post_context c ON c.seq=e.seq":"";
  return `SELECT e.seq,e.id,e.actor,e.created,e.reply,o.body,b.data,b.size,
    EXISTS(SELECT 1 FROM events child WHERE child.room=e.room AND child.reply=e.id) AS children
    ${details?detailFields:""}
  FROM events e JOIN objects o ON e.id=o.id
  LEFT JOIN blobs b ON o.hash=b.hash${context}${details?quoteJoins:""} WHERE e.room=?`;
}

async function spritePage(db,p,viewer,limit,before) {
  // Filter the metadata index before loading any blob. Literal substring
  // matching leaves '_' in identifiers intact. Exact filters compose with q.
  let sql=`SELECT e.seq,e.id,e.actor,e.created,o.body,
    s.parent,s.sha256,s.slot,s.width,s.height,s.frames
    FROM sprite_index s JOIN events e ON e.seq=s.seq AND e.id=s.id
    JOIN objects o ON o.id=s.id WHERE e.room='sprites'`;
  const args=[];
  for (const key of ["sprite","name","slot","sha256","origin","q","width","height","frames"]) {
    if (!p.has(key)) continue;
    check(p.getAll(key).length===1,"Duplicate sprite filter");
    const value=p.get(key);
    if (key==="origin") {
      check(value==="catalog" || value==="user","Expected origin catalog or user");
      sql+=value==="catalog"?" AND e.actor=?":" AND e.actor<>?";
      args.push(CATALOG);
      continue;
    }
    if (key==="q") {
      const term=value.trim().toLowerCase();
      check(term.length>0 && term.length<=240 && !/[\u0000-\u001f]/u.test(term),"Invalid catalog search");
      sql+=" AND (instr(lower(s.name),?)>0 OR instr(lower(s.slot),?)>0)";
      args.push(term,term);
      continue;
    }
    if (key==="width" || key==="height" || key==="frames") {
      sql+=" AND s."+key+"=?";
      args.push(number(value,key==="frames"?120:512));
      continue;
    }
    if (key==="sprite") id(value);
    else check(key==="sha256"?hex.test(value):validName(value),"Invalid sprite filter");
    sql+=" AND s."+(key==="sprite"?"id":key)+"=?";
    args.push(value);
  }
  const newer=p.has("after");
  sql+=newer ? " AND s.seq>? ORDER BY s.seq ASC LIMIT ?" : " AND s.seq<? ORDER BY s.seq DESC LIMIT ?";
  const {results}=await db.prepare(sql).bind(...args,
    newer?number(p.get("after"),Number.MAX_SAFE_INTEGER):before,limit+1).all();
  const items=results.slice(0,limit).map(row=>{
    const {parent,sha256,slot,width,height,frames}=row;
    const origin=row.actor===CATALOG?"catalog":"user";
    return {...item(row),sprite:{parent,sha256,slot,width,height,frames,origin}};
  });
  return json({items,next:results.length>limit?items[limit-1].seq:null,viewer});
}


// Resolve only authoritative publication fields. This works for messages
// published before the action index as well as new application actions.
async function pull(db,bucket,key) {
  const row=await db.prepare(`SELECT o.id,o.body,b.size,b.data,e.actor,e.room,e.reply,
    c.target,c.category,c.quote_id,c.image,a.id AS aid,a.body AS action
    FROM objects o LEFT JOIN blobs b ON b.hash=o.hash
    LEFT JOIN events e ON e.seq=coalesce(
      (SELECT seq FROM publication_actions WHERE id=?1),
      (SELECT seq FROM events WHERE id=?1 ORDER BY seq LIMIT 1))
    LEFT JOIN post_context c ON c.seq=e.seq
    LEFT JOIN publication_actions a ON a.seq=e.seq
    WHERE o.id=coalesce((SELECT e.id FROM events e JOIN publication_actions a ON a.seq=e.seq WHERE a.id=?1),?1)`)
    .bind(key).first();
  check(row,"Unknown graph object",404);
  const result={id:row.id,object:JSON.parse(row.body),edges:[],refs:[]};
  if (result.object.format==="text" && result.object.size<=32768 && row.size===result.object.size) {
    result.text=new TextDecoder("utf-8",{fatal:true,ignoreBOM:true}).decode(await loadBlob(bucket,result.object,row));
  }
  if (!row.room) return json(result);
  let value={object:row.id,replyTo:row.reply,subject:subjectOf(row.target),category:row.category,
    quote:row.quote_id,image:row.image,refs:[]};
  if (row.aid) {
    const {id,object,value:stored}=activity(JSON.parse(row.action));
    check(id===row.aid && stored.actor===row.actor && stored.room===row.room && stored.object===row.id,
      "Stored action failed verification",503);
    result.action={id,object,value:stored};
    value=stored;
  }
  result.edges=relations(row.id,value,row.aid);
  const ids=targets(value).filter(x=>x!==row.id);
  if (ids.length) {
    const {results}=await db.prepare("SELECT id,body FROM objects WHERE id IN ("+ids.map(()=>"?").join(",")+")")
      .bind(...ids).all();
    check(results.length===ids.length,"Missing referenced object",503);
    result.refs=results.map(r=>({id:r.id,object:JSON.parse(r.body)}));
    if (value.image) result.image=result.refs.find(r=>r.id===value.image);
  }
  return json(result);
}

async function actionsFor(db,ref,p) {
  const limit=number(p.get("limit")??"25",50);
  const newer=p.has("after");
  const cursor=newer?number(p.get("after"),Number.MAX_SAFE_INTEGER):
    number(p.get("before")??String(Number.MAX_SAFE_INTEGER),Number.MAX_SAFE_INTEGER);
  const args=[ref];
  let sql=`SELECT r.seq,a.id,a.body,e.created FROM publication_refs r
    JOIN publication_actions a ON a.seq=r.seq JOIN events e ON e.seq=r.seq WHERE r.ref=?`;
  if (p.has("verb")) {
    const verb=p.get("verb");
    check(appVerb.test(verb)||["post","reply","quote","comment","collection"].includes(verb),"Invalid verb");
    sql+=" AND a.verb=?";
    args.push(verb);
  }
  sql+=newer?" AND r.seq>? ORDER BY r.seq ASC LIMIT ?":" AND r.seq<? ORDER BY r.seq DESC LIMIT ?";
  const {results}=await db.prepare(sql).bind(...args,cursor,limit+1).all();
  return json({items:results.slice(0,limit).map(r=>({id:r.id,seq:r.seq,created:r.created,value:JSON.parse(r.body)})),
    next:results.length>limit?results[limit-1].seq:null});
}

// Resolve the cursor and scope in one index before looking up descriptors.
// A feed contains public *events*. Pack members and arbitrary imported links
// cannot claim authorship or create a publication in another room.
export function feedQuery(p,viewer=null,range=null) {
  const feed=p.get("feed");
  check(["recent","forum","chat","links","connections","room","mine","target"].includes(feed),
    "Unknown public feed");
  const allowed=new Set(["feed","limit","before","after"]);
  if (feed==="room" || feed==="target") allowed.add(feed);
  if (feed==="mine") allowed.add("target");
  for (const key of p.keys()) check(allowed.delete(key),"Unexpected or duplicate feed parameter");
  const newer=p.has("after");
  check(!newer || !p.has("before"),"Choose before or after");
  const limit=number(p.get("limit")??"10",50);
  // Optional inclusive bounds come from the trusted shard catalog only.
  // Intersect before binding so SQLite can seek straight into a sparse
  // archive even when the cursor lies outside that archive's interval.
  let first=1,last=Number.MAX_SAFE_INTEGER;
  if (range) {
    check(Number.isSafeInteger(range.first) && Number.isSafeInteger(range.last) &&
      range.first>0 && range.first<=range.last,"Invalid graph archive interval",503);
    first=range.first;
    last=range.last;
  }
  if (newer) {
    const rawAfter = p.get("after");
    if (rawAfter === "0" && range?.allowZeroAfter) {
      // Internal ascending scan from start of shard.
    } else {
      const after = number(rawAfter, Number.MAX_SAFE_INTEGER);
      if (after >= last) last = 0;
      else first = Math.max(first, after + 1);
    }
  } else if (p.has("before")) last=Math.min(last,number(p.get("before"),Number.MAX_SAFE_INTEGER)-1);
  const order=newer?"ASC":"DESC";
  const compact=range?.format==="preview-v1";
  let source="events", scope="";
  const args=[];
  if (feed==="target") {
    source=compact?"events INDEXED BY by_target":"post_context INDEXED BY by_target";
    scope="target=? AND ";
    args.push(normalized(normalizeTarget,p.get("target")));
  } else if (feed==="mine") {
    check(viewer,"Sign in at Launchpad to view your public history",401);
    if (p.has("target"))
      return ownTarget(viewer,normalized(normalizeTarget,p.get("target")),first,last,order,limit,compact);
    source="events INDEXED BY event_actor";
    scope="actor=? AND ";
    args.push(viewer);
  } else if (feed!=="recent") {
    source="events INDEXED BY timeline";
    scope="room=? AND ";
    args.push(feed==="room"?room(p.get("room")):feed);
  }
  args.push(first,last,limit+1);
  // A compact immutable snapshot has only public card fields. It can
  // satisfy a page directly from one range without touching payloads.
  if (compact) return {sql:`SELECT id,seq,room,actor,created,reply,
      target,category,image,quote_id,preview,pack_label FROM ${source}
      WHERE ${scope}seq BETWEEN ? AND ? ORDER BY seq ${order} LIMIT ?`,args,limit};
  const sql=`SELECT e.id,e.seq,e.room,e.actor,e.created,e.reply,
      c.target,c.category,c.image,c.quote_id,c.preview,o.body,b.data,b.size
    FROM (SELECT seq FROM ${source} WHERE ${scope}seq BETWEEN ? AND ?
      ORDER BY seq ${order} LIMIT ?) page
    CROSS JOIN events e ON e.seq=page.seq
    LEFT JOIN post_context c ON c.seq=e.seq
    LEFT JOIN objects o ON o.id=e.id AND c.preview IS NULL
    LEFT JOIN blobs b ON b.hash=o.hash
    ORDER BY page.seq ${order}`;
  return {sql,args,limit};
}

// Filter a fixed slice of this account's public event index. Resolve only
// matching cards. The progress row survives even if none matched. An actor
// cannot be chosen by a request and the target is compared as data only.
function ownTarget(viewer,target,first,last,order,limit,compact) {
  const budget=256;
  const context=compact?"events":"post_context";
  const fields=compact?"e.target,e.category,e.image,e.quote_id,e.preview,e.pack_label":
    "c.target,c.category,c.image,c.quote_id,c.preview,o.body,b.data,b.size";
  const joins=compact?"":`LEFT JOIN post_context c ON c.seq=e.seq
    LEFT JOIN objects o ON o.id=e.id AND c.preview IS NULL
    LEFT JOIN blobs b ON b.hash=o.hash`;
  // Bound the actor seek before probing the target. CROSS JOIN preserves
  // this loop order even if a single target has millions of comments.
  const sql=`WITH candidates AS MATERIALIZED (
      SELECT seq FROM events INDEXED BY event_actor
      WHERE actor=? AND seq BETWEEN ? AND ? ORDER BY seq ${order} LIMIT ${budget+1}
    ), progress AS (
      SELECT CASE WHEN count(*)>${budget} THEN
        (SELECT seq FROM candidates ORDER BY seq ${order} LIMIT 1 OFFSET ${budget-1})
      END AS scanned FROM candidates
    ), matched AS MATERIALIZED (
      SELECT page.seq FROM (SELECT seq FROM candidates ORDER BY seq ${order} LIMIT ${budget}) page
      CROSS JOIN ${context} x ON x.seq=page.seq
      WHERE x.target=? ORDER BY page.seq ${order} LIMIT ?
    )
    SELECT progress.scanned,e.id,e.seq,e.room,e.actor,e.created,e.reply,${fields}
    FROM progress LEFT JOIN matched ON 1
    LEFT JOIN events e ON e.seq=matched.seq
    ${joins}
    ORDER BY matched.seq ${order}`;
  return {sql,args:[viewer,first,last,target,limit+1],limit,intersection:target};
}

function feedItem(row) {
  const {id,seq,room,actor,created}=row, result={id,seq,room,actor,created};
  for (const name of ["target","category","image"]) {
    if (row[name]!=null) result[name]=row[name];
  }
  if (row.reply) result.replyTo=row.reply;
  if (row.quote_id) result.quote=row.quote_id;
  // Use the bounded preview saved on publication for large files. Never
  // fetch external bytes, quote bodies, thumbnails or pack members here.
  if (row.pack_label!=null) result.label=row.pack_label;
  if (row.preview!=null) result.text=preview(row.preview);
  else if (row.body!=null) {
    const object=JSON.parse(row.body);
    if (object.kind==="pack") result.label=object.label;
    const text=inlineText(object,row.data,row.size);
    if (text!=null) result.text=preview(text);
  }
  return result;
}

export async function readFeed(db,p,viewer=null,range=null) {
  const {sql,args,limit,intersection}=feedQuery(p,viewer,range);
  // Mirrors and scoped intersections require pre-existing indexes. Never
  // initialize or rebuild a large database on an intersection request.
  if (!range && !intersection) await init(db);
  const {results}=await db.prepare(sql).bind(...args).all();
  if (intersection) {
    const hits=results.filter(r=>r.seq!=null);
    check(hits.every(r=>r.actor===viewer && r.target===intersection),"Graph scope mismatch",503);
    return {items:hits.slice(0,limit).map(feedItem),
      next:hits.length>limit?hits[limit-1].seq:(results[0]?.scanned??null)};
  }
  return {items:results.slice(0,limit).map(feedItem),next:results.length>limit?results[limit-1].seq:null};
}

// Optional read-only D1 mirrors of consecutive, sealed public event ranges.
// Never derive binding names, cutoffs or the primary from request parameters.
function historyRanges(env) {
  const invalid = "Invalid graph history configuration";
  let catalog;
  try { catalog = JSON.parse(env.GRAPH_HISTORY); }
  catch { throw new Problem(invalid,503); }
  check(Array.isArray(catalog) && catalog.length<=128,invalid,503);
  const ranges=[], seen=new Set([env.GRAPH]);
  let first=1;
  for (const entry of catalog) {
    const {binding,through,format}=entry ?? {};
    check(format===undefined || format==="preview-v1",invalid,503);
    check(typeof binding==="string" && /^GRAPH_LOG_[A-Z0-9_]{1,32}$/.test(binding) &&
      Number.isSafeInteger(through) && through>=first && through<Number.MAX_SAFE_INTEGER,invalid,503);
    const db=env[binding];
    check(db && typeof db.prepare==="function" && !seen.has(db),invalid,503);
    seen.add(db);
    ranges.push({db,first,last:through,format});
    first=through+1;
  }
  ranges.push({db:env.GRAPH,first,last:Number.MAX_SAFE_INTEGER});
  return ranges;
}

// Sealed mirrors are immutable and the primary is append-only. Validate
// both endpoint events on first use, without counting an entire interval
// on the request path. Operators verify the full snapshot before binding.
const checkedMirrors=new WeakMap();
async function checkMirror(primary,{db,first,last,format}) {
  const cached=checkedMirrors.get(db);
  if (cached?.primary===primary && cached.first===first && cached.last===last && cached.format===format) return;
  if (format==="preview-v1") {
    const seal=await db.prepare("SELECT first_seq,last_seq FROM sealed_window").first();
    check(seal && seal.first_seq===first && seal.last_seq===last,"Incomplete graph history",503);
  }
  const boundaries=async source=>(await source.prepare(
    "SELECT seq,room,id,actor,created,reply FROM events WHERE seq IN (?,?) ORDER BY seq"
  ).bind(first,last).all()).results;
  let [expected,actual]=await Promise.all([boundaries(primary),boundaries(db)]);
  const expectedCount = first===last ? 1 : 2;
  if (expected.length === 0) {
    try {
      const anchor = await primary.prepare(
        "SELECT first_json,last_json FROM archived_windows WHERE first_seq=? AND last_seq=?",
      ).bind(first, last).first();
      if (anchor) {
        expected = first === last
          ? [JSON.parse(anchor.first_json)]
          : [JSON.parse(anchor.first_json), JSON.parse(anchor.last_json)];
      }
    } catch { /* Older primary schema without archived_windows table fails closed below. */ }
  }
  const keys=["seq","room","id","actor","created","reply"];
  check(expected.length===expectedCount && actual.length===expected.length &&
    expected.every((row,i)=>keys.every(k=>row[k]===actual[i][k])),"Graph history mismatch",503);
  checkedMirrors.set(db,{primary,first,last,format});
}

async function historyPage(env,p,viewer) {
  if (env.GRAPH_HISTORY===undefined) return readFeed(env.GRAPH,p,viewer);
  // Validate scope, viewer and cursors before consulting any archive.
  const {limit,intersection}=feedQuery(p,viewer);
  const newer=p.has("after");
  const cursor=Number(p.get(newer?"after":"before") ?? (newer?0:Infinity));
  const catalog=historyRanges(env);
  if (!intersection) await init(env.GRAPH);
  if (catalog.length>1) {
    const head=await env.GRAPH.prepare("SELECT seq FROM events ORDER BY seq DESC LIMIT 1").first();
    check(head && head.seq>=catalog.at(-2).last,"Graph history ahead of primary",503);
  }
  const ranges=catalog.filter(r=>newer?r.last>cursor:r.first<cursor);
  if (!newer) ranges.reverse();
  const items=[];
  const query=new URLSearchParams(p);
  for (const [i,range] of ranges.entries()) {
    if (range.db!==env.GRAPH) await checkMirror(env.GRAPH,range);
    query.set("limit",String(limit-items.length));
    const page=await readFeed(range.db,query,viewer,range);
    items.push(...page.items);
    if (page.next!==null) return {items,next:page.next};
    if (i===ranges.length-1) break;
    // A sparse room can skip at most four windows per request. Even an
    // empty page then has an exclusive cursor at the last covered boundary.
    if (items.length===limit || i===3) return {items,next:newer?range.last:range.first};
  }
  return {items,next:null};
}

// Horizontal write/read shard topology (optional env.GRAPH_SHARDS).
function fnv1a32(str) {
  let h = 0x811c9dc5;
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return h >>> 0;
}

function parseShardConfig(env) {
  if (env?.GRAPH_SHARDS === undefined) return null;
  const invalid = "Invalid graph shard configuration";
  let raw;
  try {
    raw = typeof env.GRAPH_SHARDS === "string" ? JSON.parse(env.GRAPH_SHARDS) : env.GRAPH_SHARDS;
  } catch { throw new Problem(invalid, 503); }
  const epoch = Number.isSafeInteger(raw?.epoch) && raw.epoch > 0 ? raw.epoch : 1;
  const entries = Array.isArray(raw) ? raw : raw?.shards;
  check(Array.isArray(entries) && entries.length >= 1 && entries.length <= 128, invalid, 503);
  const shards = [];
  const byBinding = new Map();
  const seenBindings = new Set();
  const seenIds = new Set();
  for (let i = 0; i < entries.length; i++) {
    const e = typeof entries[i] === "string" ? { binding: entries[i] } : entries[i];
    const binding = e?.binding;
    check(typeof binding === "string" && /^(?:GRAPH|GRAPH_SHARD_[A-Z0-9_]{1,32})$/.test(binding), invalid, 503);
    const db = env[binding];
    check(db && typeof db.prepare === "function", invalid, 503);
    const state = e.state ?? "active";
    check(["active", "frozen", "sealed"].includes(state), invalid, 503);
    const shardId = e.id === undefined ? binding : e.id;
    check(
      typeof shardId === "string" &&
      shardId.length >= 1 && shardId.length <= 64 &&
      shardId !== "__proto__" && shardId !== "constructor" && shardId !== "prototype",
      invalid,
      503,
    );
    check(!seenBindings.has(binding) && !seenIds.has(shardId), invalid, 503);
    check(!byBinding.has(binding) && !byBinding.has(shardId), invalid, 503);
    seenBindings.add(binding);
    seenIds.add(shardId);
    const shardEpoch = Number.isSafeInteger(e.epoch) && e.epoch > 0 ? e.epoch : epoch;
    const shard = {
      idx: i,
      shardId,
      binding,
      db,
      epoch: shardEpoch,
      state,
      preindexed: e.preindexed === true,
    };
    shards.push(shard);
    byBinding.set(binding, shard);
    byBinding.set(shard.shardId, shard);
  }
  const rooms = raw && !Array.isArray(raw) && raw.rooms != null ? raw.rooms : {};
  check(rooms && typeof rooms === "object" && !Array.isArray(rooms), invalid, 503);
  for (const [, target] of Object.entries(rooms)) {
    check(typeof target === "string" && byBinding.has(target), invalid, 503);
  }
  return { epoch, shards, byBinding, rooms };
}

export function resolveGraphShard(env, keyOrRoom = "general", options = {}) {
  const cfg = parseShardConfig(env);
  if (!cfg) {
    check(env?.GRAPH, "Public graph unavailable", 503);
    if (options.expectedEpoch != null) {
      check(Number(options.expectedEpoch) === 1, "Graph shard epoch mismatch", 409);
    }
    return { idx: 0, shardId: "GRAPH", binding: "GRAPH", db: env.GRAPH, epoch: 1, state: "active", sharded: false };
  }
  const keyStr = String(keyOrRoom ?? "general");
  let selected = null;
  if (Object.hasOwn(cfg.rooms, keyStr)) {
    selected = cfg.byBinding.get(cfg.rooms[keyStr]);
    check(selected, "Invalid graph shard mapping", 503);
  } else {
    selected = cfg.shards[fnv1a32(keyStr) % cfg.shards.length];
  }
  if (options.expectedEpoch != null) {
    check(Number(options.expectedEpoch) === selected.epoch, "Graph shard epoch mismatch", 409);
  }
  if (options.write) {
    check(selected.state === "active", "Graph shard is frozen for migration", 503);
  }
  return { ...selected, sharded: true };
}

function encodeShardCursor(obj) {
  const bytes = utf8.encode(JSON.stringify(obj));
  let bin = "";
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return "gs1." + btoa(bin).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

function decodeShardCursor(raw, validShardIds = null) {
  check(typeof raw === "string" && raw.startsWith("gs1.") && raw.length <= 2048, "Invalid shard cursor");
  try {
    const b64 = raw.slice(4).replaceAll("-", "+").replaceAll("_", "/");
    const bin = atob(b64 + "=".repeat((4 - (b64.length % 4)) % 4));
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    const parsed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
    check(parsed && typeof parsed === "object" && !Array.isArray(parsed), "Invalid shard cursor");
    const allowedTopKeys = new Set(["v", "dir", "watermarks"]);
    const topKeys = Object.getOwnPropertyNames(parsed);
    check(
      topKeys.length === 3 && topKeys.every(k => allowedTopKeys.has(k)) &&
      parsed.v === 1 &&
      (parsed.dir === "after" || parsed.dir === "before") &&
      parsed.watermarks && typeof parsed.watermarks === "object" && !Array.isArray(parsed.watermarks),
      "Invalid shard cursor",
    );
    const cleanWatermarks = Object.create(null);
    for (const k of Object.getOwnPropertyNames(parsed.watermarks)) {
      check(k !== "__proto__" && k !== "constructor" && k !== "prototype", "Invalid shard cursor");
      if (validShardIds) check(validShardIds.has(k), "Invalid shard cursor");
      const v = parsed.watermarks[k];
      check(typeof v === "number" && Number.isSafeInteger(v) && v >= 1, "Invalid shard cursor");
      cleanWatermarks[k] = v;
    }
    return { v: 1, dir: parsed.dir, watermarks: cleanWatermarks };
  } catch {
    throw new Problem("Invalid shard cursor", 400);
  }
}

export async function federatedFeed(env, p, viewer = null) {
  if (env.GRAPH_SHARDS === undefined) return historyPage(env, p, viewer);
  const feed = p.get("feed");
  check(["recent","forum","chat","links","connections","room","mine","target"].includes(feed), "Unknown public feed");
  const hasCompositeCursor = p.has("cursor");
  if (!hasCompositeCursor) {
    const singleRoom = feed === "room" ? room(p.get("room")) : ["forum","chat","links","connections"].includes(feed) ? feed : null;
    if (singleRoom) {
      const shard = resolveGraphShard(env, singleRoom);
      if (shard.binding === "GRAPH" && env.GRAPH_HISTORY !== undefined) return historyPage(env, p, viewer);
      const range = shard.preindexed ? { first: 1, last: Number.MAX_SAFE_INTEGER } : null;
      const res = await readFeed(shard.db, p, viewer, range);
      return { ...res, shard: shard.shardId, epoch: shard.epoch };
    }
  }
  const allowed = new Set(["feed","limit","before","after","cursor"]);
  if (feed === "room" || feed === "target") allowed.add(feed);
  if (feed === "mine") allowed.add("target");
  for (const key of p.keys()) check(allowed.delete(key), "Unexpected or duplicate feed parameter");
  const cfg = parseShardConfig(env);
  const validShardIds = new Set(cfg.shards.map(s => s.shardId));
  const decoded = hasCompositeCursor ? decodeShardCursor(p.get("cursor"), validShardIds) : null;
  const newer = decoded ? decoded.dir === "after" : p.has("after");
  check(!(newer && p.has("before")), "Choose before or after");
  check(!(hasCompositeCursor && (p.has("before") || p.has("after"))), "Choose cursor or before/after");
  const initialBound = !hasCompositeCursor && (p.has("after") || p.has("before"))
    ? number(p.get(newer ? "after" : "before"), Number.MAX_SAFE_INTEGER)
    : null;
  const limit = number(p.get("limit") ?? "10", 50);
  if (feed === "mine") check(viewer, "Sign in at Launchpad to view your public history", 401);
  const isIntersection = feed === "mine" && p.has("target");

  const singleRoom = feed === "room" ? room(p.get("room")) : ["forum","chat","links","connections"].includes(feed) ? feed : null;
  const targetShards = singleRoom ? [resolveGraphShard(env, singleRoom)] : cfg.shards;

  const watermarks = Object.create(null);
  if (decoded?.watermarks) {
    for (const k of Object.getOwnPropertyNames(decoded.watermarks)) watermarks[k] = decoded.watermarks[k];
  }
  const perShardResults = new Map();
  await putPool(targetShards, MAX_R2_CONCURRENCY, async (shard) => {
    if (!shard.preindexed && !isIntersection) await init(shard.db);
    const sp = new URLSearchParams(p);
    sp.delete("cursor");
    sp.set("limit", String(limit));
    const wm = Object.hasOwn(watermarks, shard.shardId) ? watermarks[shard.shardId] : undefined;
    let internalRange = shard.preindexed ? { first: 1, last: Number.MAX_SAFE_INTEGER } : null;
    if (wm != null) {
      sp.delete("before");
      sp.delete("after");
      sp.set(newer ? "after" : "before", String(wm));
    } else if (newer && !sp.has("after")) {
      sp.delete("before");
      sp.set("after", "0");
      internalRange = { first: 1, last: Number.MAX_SAFE_INTEGER, allowZeroAfter: true };
    }
    const page = await readFeed(shard.db, sp, viewer, internalRange);
    perShardResults.set(shard.shardId, { shard, items: page.items, next: page.next, hasMore: page.next !== null });
  });

  // Bounded k-way merge ordering by (created, shard.idx, seq).
  const heap = [];
  for (const { shard, items } of perShardResults.values()) {
    for (const row of items) {
      heap.push({ ...row, shardId: shard.shardId, shardIdx: shard.idx, epoch: shard.epoch });
    }
  }
  heap.sort((a, b) => {
    if (a.created !== b.created) return newer ? a.created - b.created : b.created - a.created;
    if (a.shardIdx !== b.shardIdx) return a.shardIdx - b.shardIdx;
    return newer ? a.seq - b.seq : b.seq - a.seq;
  });

  const merged = heap.slice(0, limit);
  const nextWatermarks = Object.create(null);
  for (const k of Object.getOwnPropertyNames(watermarks)) nextWatermarks[k] = watermarks[k];
  const takenCount = new Map();
  let anyMore = heap.length > limit;
  for (const itemRow of merged) {
    takenCount.set(itemRow.shardId, (takenCount.get(itemRow.shardId) ?? 0) + 1);
    const prev = Object.hasOwn(nextWatermarks, itemRow.shardId) ? nextWatermarks[itemRow.shardId] : undefined;
    nextWatermarks[itemRow.shardId] = prev == null
      ? itemRow.seq
      : (newer ? Math.max(prev, itemRow.seq) : Math.min(prev, itemRow.seq));
  }
  for (const { shard, items, next, hasMore } of perShardResults.values()) {
    if (hasMore) anyMore = true;
    // Advance past ownTarget()'s bounded 256-row scan window when every hit from this shard was consumed.
    if (isIntersection && next != null && (takenCount.get(shard.shardId) ?? 0) === items.length) {
      const prev = Object.hasOwn(nextWatermarks, shard.shardId) ? nextWatermarks[shard.shardId] : undefined;
      nextWatermarks[shard.shardId] = prev == null
        ? next
        : (newer ? Math.max(prev, next) : Math.min(prev, next));
    }
    // Preserve caller's initial after/before bound for shards that contributed zero items on page 1.
    if (!Object.hasOwn(nextWatermarks, shard.shardId) && initialBound != null) {
      nextWatermarks[shard.shardId] = initialBound;
    }
  }
  const nextCursor = anyMore ? encodeShardCursor({ v: 1, dir: newer ? "after" : "before", watermarks: nextWatermarks }) : null;
  return {
    items: merged,
    next: nextCursor,
    cursor: nextCursor,
    shardEpochs: Object.fromEntries(targetShards.map(s => [s.shardId, s.epoch])),
  };
}

// Sorting an OR over all incident edges is expensive for a hub. Take a
// page from each ordered index, union by sequence (including self-loops
// just once), and fetch full objects only for the final page.
export function adjacencyQuery(direction,activity=false) {
  // Keep legacy incoming lists stable. Filter before taking the page so
  // pagination and ordered index seeks still agree on high-degree nodes.
  const visible = activity ? "" : "AND NOT EXISTS(SELECT 1 FROM publication_actions WHERE edge=objects.id)";
  check(["in","out","both"].includes(direction),"Expected in, out or both");
  const side=(field,index,symmetric)=>`SELECT seq FROM (
    SELECT seq FROM objects INDEXED BY ${symmetric?"symmetric_":""}${index}
    WHERE ${field}=?1 ${symmetric?"AND symmetric=1":""} AND seq<?2 ${field==="dst" ? visible : ""} ORDER BY seq DESC LIMIT ?3)`;
  return `SELECT o.* FROM (
    ${side("src","outgoing",direction==="in")}
    UNION
    ${side("dst","incoming",direction==="out")}
    ORDER BY seq DESC LIMIT ?3
  ) page CROSS JOIN objects o ON o.seq=page.seq ORDER BY page.seq DESC`;
}

// Bounded 2-hop graph traversal using covering adjacency indexes, cycle guard, and keyset pagination.
export async function queryTwoHop(db, nodeId, options = {}) {
  check(db, "Public graph unavailable", 503);
  id(nodeId);
  await init(db);
  const {
    direction = "out",
    activity = false,
    allowCycles = false,
    relation = null,
    relation2 = null,
    limit = 25,
    before = null,
    cursor = null,
    maxQueries: maxQueriesOpt = null,
    budget = null,
  } = options;
  check(["in", "out", "both"].includes(direction), "Expected in, out or both");
  const boundedLimit = Math.min(Math.max(1, Number(limit) || 25), 50);
  let cursor1 = Number.MAX_SAFE_INTEGER, cursor2 = Number.MAX_SAFE_INTEGER;
  if (cursor != null) {
    const m = /^([1-9]\d*):([1-9]\d*)$/.exec(String(cursor));
    check(m, "Invalid 2-hop cursor");
    cursor1 = Number(m[1]);
    cursor2 = Number(m[2]);
    check(Number.isSafeInteger(cursor1) && cursor1 > 0 && Number.isSafeInteger(cursor2) && cursor2 > 0, "Invalid 2-hop cursor");
  } else if (before != null) {
    cursor1 = number(String(before), Number.MAX_SAFE_INTEGER);
    cursor2 = 0;
  }

  const visible = activity ? "" : "AND NOT EXISTS(SELECT 1 FROM publication_actions WHERE edge=objects.id)";
  const sideLe = (field, index, symmetric) => `SELECT seq FROM (
    SELECT seq FROM objects INDEXED BY ${symmetric ? "symmetric_" : ""}${index}
    WHERE ${field}=?1 ${symmetric ? "AND symmetric=1" : ""} AND seq<=?2 ${field === "dst" ? visible : ""} ORDER BY seq DESC LIMIT ?3)`;
  const hop1Sql = `SELECT o.* FROM (
    ${sideLe("src", "outgoing", direction === "in")}
    UNION
    ${sideLe("dst", "incoming", direction === "out")}
    ORDER BY seq DESC LIMIT ?3
  ) page CROSS JOIN objects o ON o.seq=page.seq ORDER BY page.seq DESC`;
  const hop2Sql = adjacencyQuery(direction, activity);

  const hop1Stmt = db.prepare(hop1Sql);
  const hop2Stmt = db.prepare(hop2Sql);
  const hop1PageSize = relation ? 128 : 64;
  const maxWaves = 16;
  const maxQueries = maxQueriesOpt == null ? 32 : Math.max(1, Number(maxQueriesOpt) || 32);
  let queriesUsed = 0;
  const hasBudget = () => queriesUsed < maxQueries && (!budget || budget.remaining > 0);
  const takeBudget = () => {
    queriesUsed++;
    if (budget) budget.remaining--;
  };
  if (!hasBudget()) {
    return { items: [], next: null, hops: 2, truncated: true };
  }

  const seen = new Set();
  const collected = [];
  let hop1Before = cursor1;
  let lastDoneE1Seq = null;
  let hasMore = false;
  let resumeCursor = null;

  for (let wave = 0; wave < maxWaves; wave++) {
    if (!hasBudget()) {
      if (lastDoneE1Seq != null && lastDoneE1Seq > 1) resumeCursor = `${lastDoneE1Seq}:1`;
      break;
    }
    takeBudget();
    const hop1Rows = (await hop1Stmt.bind(nodeId, hop1Before, hop1PageSize).all()).results;
    if (!hop1Rows.length) break;

    for (const e1 of hop1Rows) {
      if (e1.seq === cursor1 && cursor2 <= 1) {
        lastDoneE1Seq = e1.seq;
        continue;
      }
      const obj1 = JSON.parse(e1.body);
      if (relation && obj1.relation !== relation) {
        lastDoneE1Seq = e1.seq;
        continue;
      }
      const mid = e1.src === nodeId ? e1.dst : e1.src;
      if (!allowCycles && mid === nodeId) {
        lastDoneE1Seq = e1.seq;
        continue;
      }

      let e2Before = e1.seq === cursor1 ? cursor2 : Number.MAX_SAFE_INTEGER;
      if (!hasBudget()) {
        resumeCursor = `${e1.seq}:${e2Before}`;
        break;
      }
      const needed = boundedLimit + 1 - collected.length;
      const hop2Fetch = relation2 ? 128 : Math.max(needed + 4, 64);
      const maxSub = 16;
      for (let sub = 0; sub < maxSub; sub++) {
        if (!hasBudget()) {
          resumeCursor = `${e1.seq}:${e2Before}`;
          break;
        }
        takeBudget();
        const hop2Rows = (await hop2Stmt.bind(mid, e2Before, hop2Fetch).all()).results;
        if (!hop2Rows.length) break;
        for (const e2 of hop2Rows) {
          if (e2.id === e1.id) continue;
          const target = e2.src === mid ? e2.dst : e2.src;
          if (!allowCycles && target === nodeId) continue;
          const obj2 = JSON.parse(e2.body);
          if (relation2 && obj2.relation !== relation2) continue;
          const pairKey = `${e1.id}:${e2.id}`;
          if (seen.has(pairKey)) continue;
          seen.add(pairKey);
          collected.push({
            seq: e2.seq,
            firstSeq: e1.seq,
            secondSeq: e2.seq,
            via: mid,
            target,
            firstEdge: { id: e1.id, object: obj1 },
            secondEdge: { id: e2.id, object: obj2 },
            id: e2.id,
            object: obj2,
            actor: e2.actor,
            created: e2.created,
          });
          if (collected.length > boundedLimit) {
            hasMore = true;
            break;
          }
        }
        if (hasMore || hop2Rows.length < hop2Fetch) break;
        e2Before = hop2Rows.at(-1).seq;
        if (e2Before <= 1) break;
        if (sub === maxSub - 1 || !hasBudget()) {
          resumeCursor = `${e1.seq}:${e2Before}`;
          break;
        }
      }
      if (hasMore || resumeCursor) break;
      lastDoneE1Seq = e1.seq;
    }
    if (hasMore || resumeCursor || hop1Rows.length < hop1PageSize) break;
    hop1Before = hop1Rows.at(-1).seq - 1;
    if (hop1Before < 1) break;
    if (wave === maxWaves - 1 || !hasBudget()) {
      resumeCursor = `${hop1Rows.at(-1).seq}:1`;
      break;
    }
  }

  const items = collected.slice(0, boundedLimit);
  const last = items.at(-1);
  const next = hasMore && last ? `${last.firstSeq}:${last.secondSeq}` : resumeCursor;
  return { items, next, hops: 2 };
}

const escapeLike = (s) => s.replaceAll("\\", "\\\\").replaceAll("%", "\\%").replaceAll("_", "\\_");

function searchResult(row) {
  const object = JSON.parse(row.body);
  let text = row.preview != null ? preview(row.preview) : undefined;
  if (text === undefined) {
    const inline = inlineText(object, row.data, row.size);
    if (inline != null) text = preview(inline);
  }
  return {
    id: row.id,
    seq: row.seq,
    object,
    actor: row.actor,
    created: row.created,
    ...(row.room != null ? { room: row.room } : {}),
    ...(row.reply != null ? { replyTo: row.reply } : {}),
    ...(text !== undefined ? { text } : {}),
  };
}

const DENSE_FTS_THRESHOLD = 64;

function parseSearchCursor(cursor) {
  if (cursor == null) return null;
  check(typeof cursor === "string", "Invalid search cursor");
  if (cursor.startsWith("like:")) {
    const seqStr = cursor.slice(5);
    check(/^[1-9]\d*$/.test(seqStr), "Invalid search cursor");
    const seq = Number(seqStr);
    check(Number.isSafeInteger(seq) && seq > 0, "Invalid search cursor");
    return { kind: "like", seq };
  }
  if (cursor.startsWith("recent:") || cursor.startsWith("recentp:")) {
    const exact = cursor.startsWith("recent:");
    const seqStr = cursor.slice(exact ? 7 : 8);
    check(/^[1-9]\d*$/.test(seqStr), "Invalid search cursor");
    const seq = Number(seqStr);
    check(Number.isSafeInteger(seq) && seq > 0, "Invalid search cursor");
    return { kind: "recent", exact, seq };
  }
  const m = /^(-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?):([1-9]\d*)$/.exec(cursor);
  check(m && m[1] !== "-0" && !/^-0(?:\.0+)?(?:[eE][+-]?\d+)?$/.test(m[1]), "Invalid search cursor");
  const rank = Number(m[1]);
  const seq = Number(m[2]);
  check(Number.isFinite(rank) && Number.isSafeInteger(seq) && seq > 0, "Invalid search cursor");
  return { kind: "fts", rank, seq };
}

export const DEFAULT_GRAPH_EXCLUDED_KINDS = Object.freeze([
  "pack",
  "code",
  "source",
  "submission",
  "external_code",
  "external_doc",
  "blob",
]);

const GRAPH_EXCLUDED_LABELS = Object.freeze([
  "id.blob/v1",
  "id.file-tree/v1",
  "id.file-slice/v1",
  "id.public-action/v1",
]);

const GRAPH_EXCLUDED_ROOMS = Object.freeze(["code", "docs"]);

export function parseSearchScope(scope = "all", excludeKinds = null) {
  const normalizedScope = scope == null || scope === "" ? "all" : String(scope).toLowerCase();
  check(normalizedScope === "all" || normalizedScope === "graph", "Invalid search scope");
  const extra = [];
  if (excludeKinds != null && excludeKinds !== "") {
    const rawList = Array.isArray(excludeKinds) ? excludeKinds : String(excludeKinds).split(",");
    check(rawList.length <= 16, "Too many excluded kinds");
    for (const item of rawList) {
      const kind = String(item).trim().toLowerCase();
      if (!kind) continue;
      check(/^[a-z0-9_-]{1,32}$/.test(kind), "Invalid excludeKinds parameter");
      extra.push(kind);
    }
  }
  const merged = normalizedScope === "graph"
    ? [...new Set([...DEFAULT_GRAPH_EXCLUDED_KINDS, ...extra])]
    : [...new Set(extra)];
  return { scope: normalizedScope, excludeKinds: merged };
}

function buildSearchScopeFilter(alias, { scope, excludeKinds }) {
  const clauses = [];
  const args = [];
  if (excludeKinds.length) {
    clauses.push(`lower(COALESCE(json_extract(${alias}.body, '$.kind'), '')) NOT IN (${excludeKinds.map(() => "?").join(",")})`);
    args.push(...excludeKinds);
  }
  if (scope === "graph") {
    clauses.push(`lower(COALESCE(json_extract(${alias}.body, '$.format'), '')) != 'bytes'`);
    clauses.push(`COALESCE(json_extract(${alias}.body, '$.external'), 0) != 1`);
    clauses.push(`COALESCE(json_extract(${alias}.body, '$.label'), '') NOT IN (${GRAPH_EXCLUDED_LABELS.map(() => "?").join(",")})`);
    args.push(...GRAPH_EXCLUDED_LABELS);
    clauses.push(`lower(COALESCE(json_extract(${alias}.body, '$.mime'), '')) NOT LIKE 'application/octet-stream%'`);
    clauses.push(`lower(COALESCE(json_extract(${alias}.body, '$.mime'), '')) NOT LIKE 'application/javascript%'`);
    clauses.push(`lower(COALESCE(json_extract(${alias}.body, '$.mime'), '')) NOT LIKE 'text/javascript%'`);
    clauses.push(`lower(COALESCE(json_extract(${alias}.body, '$.mime'), '')) NOT LIKE 'text/x-%'`);
    clauses.push(`NOT EXISTS (SELECT 1 FROM events e_ex WHERE e_ex.id = ${alias}.id AND e_ex.room IN (${GRAPH_EXCLUDED_ROOMS.map(() => "?").join(",")}))`);
    args.push(...GRAPH_EXCLUDED_ROOMS);
  }
  return { clauses, args };
}

export async function searchGraph(db, rawQuery, { room: filterRoom = null, limit = 20, forceLike = false, cursor = null, sort = "auto", scope = "all", excludeKinds = null } = {}) {
  check(typeof rawQuery === "string", "Enter a search query.");
  const q = rawQuery.trim().normalize("NFC");
  check(q.length >= 1 && q.length <= 128 && !/[\0\ud800-\udfff]/u.test(q), "Search query must be 1–128 characters.");
  if (filterRoom != null) room(filterRoom);
  const sortMode = sort == null ? "auto" : String(sort);
  check(sortMode === "auto" || sortMode === "recent" || sortMode === "relevance", "Invalid search sort");
  const scopeFilter = parseSearchScope(scope, excludeKinds);
  const hasScopeFilter = scopeFilter.scope === "graph" || scopeFilter.excludeKinds.length > 0;
  const boundedLimit = Math.min(Math.max(1, Number(limit) || 20), 50);
  const parsedCursor = parseSearchCursor(cursor);
  check(!(sortMode === "relevance" && parsedCursor?.kind === "recent"), "Invalid search cursor");
  check(!(sortMode === "recent" && parsedCursor?.kind === "fts"), "Invalid search cursor");
  await init(db);
  const tokens = [...q.matchAll(/[\p{L}\p{N}_-]+/gu)].map((m) => m[0]).slice(0, 8);
  if (!forceLike && !tokens.length && parsedCursor?.kind !== "like") {
    return { query: q, items: [], next: null };
  }
  if (!forceLike && tokens.length && parsedCursor?.kind !== "like") {
    const hasRoomTok = ftsRoomIndexed.get(db) === true;
    try {
      if (hasRoomTok) {
        const roomFilter = filterRoom ? `room_tok:${encodeRoomToken(filterRoom)} ` : "";
        const exactFts = roomFilter + tokens.map((t) => `{body preview}:"${t}"`).join(" ");
        const prefixFts = roomFilter + tokens.map((t) => (t.length >= 2 ? `{body preview}:"${t}"*` : `{body preview}:"${t}"`)).join(" ");
        const hasPrefixDiff = prefixFts !== exactFts;
        const ftsScope = buildSearchScopeFilter("o_f", scopeFilter);

        const runRecentQuery = async (matchExpr, beforeSeq, cursorTag) => {
          const innerJoin = hasScopeFilter ? "JOIN objects o_f ON o_f.seq = objects_fts.rowid " : "";
          const innerWhere = [
            "objects_fts MATCH ?",
            ...(beforeSeq != null ? ["objects_fts.rowid < ?"] : []),
            ...ftsScope.clauses,
          ].join(" AND ");
          const sql = `SELECT o.seq, o.id, o.body, b.data, b.size,
              COALESCE(e.actor, o.actor) AS actor, COALESCE(e.created, o.created) AS created,
              e.room, e.reply, c.preview
            FROM (
              SELECT objects_fts.rowid AS seq
              FROM objects_fts
              ${innerJoin}WHERE ${innerWhere}
              ORDER BY objects_fts.rowid DESC
              LIMIT ?
            ) hit
            JOIN objects o ON o.seq = hit.seq
            LEFT JOIN blobs b ON o.hash = b.hash
            LEFT JOIN events e ON e.seq = (SELECT seq FROM events WHERE id = o.id${filterRoom ? " AND room = ?" : ""} ORDER BY seq LIMIT 1)
            LEFT JOIN post_context c ON c.seq = e.seq
            ORDER BY o.seq DESC`;
          const args = [matchExpr];
          if (beforeSeq != null) args.push(beforeSeq);
          args.push(...ftsScope.args, boundedLimit + 1);
          if (filterRoom) args.push(filterRoom);
          const { results } = await db.prepare(sql).bind(...args).all();
          const pageRows = results.slice(0, boundedLimit);
          const lastRow = pageRows.at(-1);
          const next = results.length > boundedLimit && lastRow ? `${cursorTag}:${lastRow.seq}` : null;
          return { query: q, items: pageRows.map(searchResult), next, count: results.length };
        };

        // Single-RPC probe+hydrate: if >DENSE_FTS_THRESHOLD rows match, hydrates top boundedLimit+1 rows in the same query.
        const tryDenseRecent = async (matchExpr, cursorTag) => {
          const probeLimit = DENSE_FTS_THRESHOLD + 1;
          const sql = `WITH probe AS MATERIALIZED (
              SELECT rowid AS seq
              FROM objects_fts
              WHERE objects_fts MATCH ?
              ORDER BY rowid DESC
              LIMIT ?
            ),
            probe_meta AS (
              SELECT count(*) AS total_hits FROM probe
            )
            SELECT o.seq, o.id, o.body, b.data, b.size,
              COALESCE(e.actor, o.actor) AS actor, COALESCE(e.created, o.created) AS created,
              e.room, e.reply, c.preview
            FROM (SELECT seq FROM probe ORDER BY seq DESC LIMIT ?) hit
            CROSS JOIN probe_meta p
            JOIN objects o ON o.seq = hit.seq
            LEFT JOIN blobs b ON o.hash = b.hash
            LEFT JOIN events e ON e.seq = (SELECT seq FROM events WHERE id = o.id${filterRoom ? " AND room = ?" : ""} ORDER BY seq LIMIT 1)
            LEFT JOIN post_context c ON c.seq = e.seq
            WHERE p.total_hits > ?
            ORDER BY o.seq DESC`;
          const args = [matchExpr, probeLimit, boundedLimit + 1];
          if (filterRoom) args.push(filterRoom);
          args.push(DENSE_FTS_THRESHOLD);
          const { results } = await db.prepare(sql).bind(...args).all();
          if (!results.length) return null;
          const pageRows = results.slice(0, boundedLimit);
          const lastRow = pageRows.at(-1);
          const next = results.length > boundedLimit && lastRow ? `${cursorTag}:${lastRow.seq}` : null;
          return { query: q, items: pageRows.map(searchResult), next };
        };

        // 1. Explicit recency-first mode or resuming a recency cursor (single-RPC O(limit) FTS5 reverse scan).
        if (sortMode === "recent" || parsedCursor?.kind === "recent") {
          if (parsedCursor?.kind === "recent") {
            const matchExpr = parsedCursor.exact ? exactFts : prefixFts;
            const res = await runRecentQuery(matchExpr, parsedCursor.seq, parsedCursor.exact ? "recent" : "recentp");
            return { query: res.query, items: res.items, next: res.next };
          }
          const exactRes = await runRecentQuery(exactFts, null, "recent");
          if (exactRes.count > boundedLimit || !hasPrefixDiff) {
            return { query: exactRes.query, items: exactRes.items, next: exactRes.next };
          }
          const prefixRes = await runRecentQuery(prefixFts, null, "recentp");
          return { query: prefixRes.query, items: prefixRes.items, next: prefixRes.next };
        }

        // 2. Adaptive mode (default): single-RPC bounded probe detects dense tokens (>64 hits) and avoids full-corpus BM25 scans.
        // Skip dense recent shortcut when scope/excludeKinds filtering is active so BM25 ranking stays strict.
        if (sortMode === "auto" && parsedCursor == null && !hasScopeFilter) {
          const denseExact = await tryDenseRecent(exactFts, "recent");
          if (denseExact) return denseExact;
          if (hasPrefixDiff) {
            const densePrefix = await tryDenseRecent(prefixFts, "recentp");
            if (densePrefix) return densePrefix;
          }
        }

        // 3. Sparse auto / explicit relevance / BM25 cursor: single-row-per-object deduplicated BM25 (no GROUP BY or EXISTS).
        const filterClauses = [];
        if (parsedCursor?.kind === "fts") filterClauses.push("(h.rank > ? OR (h.rank = ? AND h.seq < ?))");
        if (hasScopeFilter) filterClauses.push(...ftsScope.clauses);
        const filterJoin = hasScopeFilter ? "JOIN objects o_f ON o_f.seq = h.seq " : "";
        const cursorFilter = filterClauses.length ? `WHERE ${filterClauses.join(" AND ")} ` : "";
        const sql = `WITH fts_hits AS (
            SELECT rowid AS seq, bm25(objects_fts) AS rank
            FROM objects_fts
            WHERE objects_fts MATCH ?
          )
          SELECT o.seq, o.id, o.body, b.data, b.size,
            COALESCE(e.actor, o.actor) AS actor, COALESCE(e.created, o.created) AS created,
            e.room, e.reply, c.preview, hit.rank
          FROM (
            SELECT h.seq, h.rank
            FROM fts_hits h
            ${filterJoin}${cursorFilter}ORDER BY h.rank ASC, h.seq DESC
            LIMIT ?
          ) hit
          JOIN objects o ON o.seq = hit.seq
          LEFT JOIN blobs b ON o.hash = b.hash
          LEFT JOIN events e ON e.seq = (SELECT seq FROM events WHERE id = o.id${filterRoom ? " AND room = ?" : ""} ORDER BY seq LIMIT 1)
          LEFT JOIN post_context c ON c.seq = e.seq
          ORDER BY hit.rank ASC, o.seq DESC`;
        const args = [prefixFts];
        if (parsedCursor?.kind === "fts") args.push(parsedCursor.rank, parsedCursor.rank, parsedCursor.seq);
        if (hasScopeFilter) args.push(...ftsScope.args);
        args.push(boundedLimit + 1);
        if (filterRoom) args.push(filterRoom);
        const { results } = await db.prepare(sql).bind(...args).all();
        const pageRows = results.slice(0, boundedLimit);
        const lastRow = pageRows.at(-1);
        const next = results.length > boundedLimit && lastRow ? `${lastRow.rank}:${lastRow.seq}` : null;
        return { query: q, items: pageRows.map(searchResult), next };
      }

      // Legacy 3-column objects_fts fallback (pre-existing large DBs without room_tok).
      const ftsQuery = tokens.map((t) => (t.length >= 2 ? `"${t}"*` : `"${t}"`)).join(" ");
      const legacyScope = buildSearchScopeFilter("o", scopeFilter);
      const filters = [];
      if (filterRoom) filters.push("EXISTS (SELECT 1 FROM events e_f WHERE e_f.room = ? AND e_f.id = d.oid)");
      if (hasScopeFilter) filters.push(...legacyScope.clauses);
      const wantRecentLegacy = sortMode === "recent" || parsedCursor?.kind === "recent";
      if (parsedCursor?.kind === "fts") filters.push("(d.rank > ? OR (d.rank = ? AND o.seq < ?))");
      if (parsedCursor?.kind === "recent") filters.push("o.seq < ?");
      const whereClause = filters.length ? `WHERE ${filters.join(" AND ")} ` : "";
      // Materialize bm25(objects_fts) before GROUP BY (SQLite/D1 rejects min(bm25(...))) and filter room before LIMIT.
      const orderExpr = wantRecentLegacy ? "o.seq DESC" : "d.rank ASC, o.seq DESC";
      const outerOrder = wantRecentLegacy ? "o.seq DESC" : "hit.rank ASC, o.seq DESC";
      const sql = `WITH fts_hits AS MATERIALIZED (
          SELECT oid, bm25(objects_fts) AS rank
          FROM objects_fts
          WHERE objects_fts MATCH ?
        ),
        deduped AS (
          SELECT oid, min(rank) AS rank
          FROM fts_hits
          GROUP BY oid
        )
        SELECT o.seq, o.id, o.body, b.data, b.size,
          COALESCE(e.actor, o.actor) AS actor, COALESCE(e.created, o.created) AS created,
          e.room, e.reply, c.preview, hit.rank
        FROM (
          SELECT d.oid AS oid, d.rank AS rank, o.seq AS oseq
          FROM deduped d
          JOIN objects o ON o.id = d.oid
          ${whereClause}ORDER BY ${orderExpr}
          LIMIT ?
        ) hit
        JOIN objects o ON o.id = hit.oid
        LEFT JOIN blobs b ON o.hash = b.hash
        LEFT JOIN events e ON e.seq = (SELECT seq FROM events WHERE id = o.id${filterRoom ? " AND room = ?" : ""} ORDER BY seq LIMIT 1)
        LEFT JOIN post_context c ON c.seq = e.seq
        ORDER BY ${outerOrder}`;
      const args = [ftsQuery];
      if (filterRoom) args.push(filterRoom);
      if (hasScopeFilter) args.push(...legacyScope.args);
      if (parsedCursor?.kind === "fts") args.push(parsedCursor.rank, parsedCursor.rank, parsedCursor.seq);
      if (parsedCursor?.kind === "recent") args.push(parsedCursor.seq);
      args.push(boundedLimit + 1);
      if (filterRoom) args.push(filterRoom);
      const { results } = await db.prepare(sql).bind(...args).all();
      const pageRows = results.slice(0, boundedLimit);
      const lastRow = pageRows.at(-1);
      const next = results.length > boundedLimit && lastRow
        ? (wantRecentLegacy ? `recentp:${lastRow.seq}` : `${lastRow.rank}:${lastRow.seq}`)
        : null;
      return { query: q, items: pageRows.map(searchResult), next };
    } catch (err) {
      const msg = String(err?.message ?? err ?? "");
      if (!/no such table:.*objects_fts|no such module: fts5/i.test(msg)) throw err;
      /* Fall back cleanly only when FTS5 is unavailable on this SQLite handle. */
    }
  }
  const terms = tokens.length ? tokens : [q];
  const likeScope = buildSearchScopeFilter("o", scopeFilter);
  const likeScopeClause = likeScope.clauses.length ? `AND ${likeScope.clauses.join(" AND ")} ` : "";
  const termClauses = terms.map(() => `(lower(o.body) LIKE ? ESCAPE '\\' OR lower(COALESCE(c.preview,'')) LIKE ? ESCAPE '\\' OR lower(CASE WHEN b.data IS NOT NULL AND json_extract(o.body, '$.format') IN ('text', 'json') THEN CAST(b.data AS TEXT) ELSE '' END) LIKE ? ESCAPE '\\')`);
  const likeCursorClause = parsedCursor ? (filterRoom ? "AND e.seq < ? " : "AND o.seq < ? ") : "";
  const sql = filterRoom
    ? `SELECT e.seq AS cursor_seq, o.seq, o.id, o.body, b.data, b.size,
        e.actor AS actor, e.created AS created, e.room, e.reply, c.preview
        FROM events e INDEXED BY timeline
        JOIN objects o ON o.id = e.id
        LEFT JOIN blobs b ON o.hash = b.hash
        LEFT JOIN post_context c ON c.seq = e.seq
        WHERE e.room = ? AND (${termClauses.join(" AND ")}) ${likeScopeClause}${likeCursorClause}
          AND NOT EXISTS (SELECT 1 FROM events e2 WHERE e2.room = e.room AND e2.id = e.id AND e2.seq > e.seq)
        ORDER BY e.seq DESC LIMIT ?`
    : `SELECT o.seq AS cursor_seq, o.seq, o.id, o.body, b.data, b.size,
        COALESCE(e.actor, o.actor) AS actor, COALESCE(e.created, o.created) AS created,
        e.room, e.reply, c.preview
        FROM objects o
        LEFT JOIN blobs b ON o.hash = b.hash
        LEFT JOIN events e ON e.seq = (SELECT seq FROM events WHERE id = o.id ORDER BY seq LIMIT 1)
        LEFT JOIN post_context c ON c.seq = e.seq
        WHERE ${termClauses.join(" AND ")} ${likeScopeClause}${likeCursorClause}ORDER BY o.seq DESC LIMIT ?`;
  const args = [];
  if (filterRoom) args.push(filterRoom);
  for (const term of terms) {
    const pattern = "%" + escapeLike(term.toLowerCase()) + "%";
    args.push(pattern, pattern, pattern);
  }
  if (likeScope.args.length) args.push(...likeScope.args);
  if (parsedCursor) args.push(parsedCursor.seq);
  args.push(boundedLimit + 1);
  const { results } = await db.prepare(sql).bind(...args).all();
  const pageRows = results.slice(0, boundedLimit);
  const lastRow = pageRows.at(-1);
  const next = results.length > boundedLimit && lastRow ? `like:${lastRow.cursor_seq}` : null;
  return { query: q, items: pageRows.map(searchResult), next };
}

const MAX_GRAPH_UPLOAD_BYTES = 2 * 1024 * 1024 * 1024;
const MAX_PENDING_GRAPH_UPLOADS = 32;
const MAX_PENDING_GRAPH_BYTES = 4 * 1024 * 1024 * 1024;
const MAX_VERIFIED_UPLOAD_PARTS = 64;
export const MAX_UPLOAD_PART_OPS_PER_MIN = 4800;
export const MAX_UPLOAD_PART_BYTES_PER_MIN = 4 * 1024 * 1024 * 1024;

async function handleUploadRoute(request, env, viewer, url) {
  const op = url.searchParams.get("upload");
  check(["init", "part", "status", "complete", "abort"].includes(op), "Unknown upload operation");
  const urlRoom = url.searchParams.has("room") ? room(url.searchParams.get("room")) : null;
  const now = Date.now();
  if (request.method === "GET") {
    check(op === "status", "Use POST for upload mutations", 405);
    check(viewer && viewer !== CATALOG, "Sign in at Launchpad to inspect upload status", 401);
    const db = resolveGraphShard(env, urlRoom ?? "connections", {
      write: false,
      expectedEpoch: request.headers.get("x-graph-epoch"),
    }).db;
    await init(db);
    const uploadId = url.searchParams.get("id");
    check(typeof uploadId === "string" && uploadId.length >= 8 && uploadId.length <= 64, "Invalid upload ID");
    const row = await db.prepare("SELECT * FROM graph_uploads WHERE upload_id = ?").bind(uploadId).first();
    check(row, "Unknown upload session", 404);
    check(row.actor === viewer, "Upload belongs to another account", 403);
    const parts = (await db.prepare(
      "SELECT part_idx, offset, size, chunk_hash FROM graph_upload_parts WHERE upload_id = ? ORDER BY part_idx ASC",
    ).bind(uploadId).all()).results;
    return json({
      uploadId: row.upload_id,
      status: row.status,
      totalSize: row.total_size,
      chunkBytes: row.chunk_bytes,
      expires: row.expires,
      resultId: row.result_id ?? null,
      uploadedParts: parts.map(p => ({ part: p.part_idx, offset: p.offset, size: p.size, hash: p.chunk_hash })),
      uploadedBytes: parts.reduce((s, p) => s + p.size, 0),
    });
  }
  check(viewer && viewer !== CATALOG, "Sign in at Launchpad to upload", 401);
  if (op === "init") {
    check(request.headers.get("content-type")?.split(";")[0] === "application/json", "Expected JSON upload metadata", 415);
    const rawLen = request.headers.get("content-length");
    check(typeof rawLen === "string" && /^[1-9]\d*$/.test(rawLen), "Invalid upload init payload", 413);
    const len = Number(rawLen);
    check(Number.isSafeInteger(len) && len > 0 && len <= 16384, "Invalid upload init payload", 413);
    const rawBytes = new Uint8Array(await request.arrayBuffer());
    check(rawBytes.byteLength <= 16384, "Invalid upload init payload", 413);
    check(rawBytes.byteLength === len, "Length mismatch", 400);
    let body;
    try { body = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(rawBytes)); }
    catch { throw new Problem("Invalid JSON", 400); }
    const totalSize = nonNegInt(body?.totalSize);
    check(totalSize <= MAX_GRAPH_UPLOAD_BYTES, "Upload exceeds maximum supported size (2 GiB)", 413);
    const chunkBytes = body?.chunkBytes == null ? DEFAULT_CHUNK_BYTES : nonNegInt(body.chunkBytes, MAX_CHUNK_BYTES);
    check(chunkBytes >= 1024 && chunkBytes <= MAX_CHUNK_BYTES, "chunkBytes must be between 1 KiB and 8 MiB");
    const bodyRoom = body?.room == null ? null : room(body.room);
    if (urlRoom && bodyRoom && urlRoom !== bodyRoom) {
      throw new Problem("Room query parameter does not match upload room", 400);
    }
    const targetRoom = bodyRoom ?? urlRoom ?? "connections";
    check(targetRoom !== "sprites", "Use Sprite Studio to publish artwork");
    const db = resolveGraphShard(env, targetRoom, {
      write: true,
      expectedEpoch: request.headers.get("x-graph-epoch"),
    }).db;
    await init(db);
    const expectedHash = body?.expectedHash == null ? null : id(body.expectedHash);
    // Reject unverified expectedHash for >64-part uploads (fail closed; callers receive a deterministic chunk-list digest).
    check(expectedHash == null || Math.ceil(totalSize / chunkBytes) <= MAX_VERIFIED_UPLOAD_PARTS,
      "expectedHash verification is only supported for uploads up to 64 parts", 400);
    const mediaType = typeof body?.mediaType === "string" && body.mediaType.length <= 128 ? body.mediaType : "application/octet-stream";
    const label = typeof body?.label === "string" && body.label.length > 0 && body.label.length <= 256 ? body.label : "id.blob/v1";
    const uploadId = crypto.randomUUID();
    const expires = now + UPLOAD_TTL_MS;
    await cleanupExpiredUploads(db, env.GRAPH_BLOBS, now);
    const ins = await db.prepare(
      `INSERT INTO graph_uploads(upload_id,actor,room,total_size,chunk_bytes,expected_hash,media_type,label,status,created,expires,result_id)
       SELECT ?,?,?,?,?,?,?,?,?,?,?,NULL
       WHERE (SELECT count(*) FROM graph_uploads WHERE actor = ? AND status = 'uploading' AND expires > ?) < ?
         AND (SELECT COALESCE(sum(total_size), 0) FROM graph_uploads WHERE actor = ? AND status = 'uploading' AND expires > ?) + ? <= ?`,
    ).bind(
      uploadId, viewer, targetRoom, totalSize, chunkBytes, expectedHash, mediaType, label, "uploading", now, expires,
      viewer, now, MAX_PENDING_GRAPH_UPLOADS,
      viewer, now, totalSize, MAX_PENDING_GRAPH_BYTES,
    ).run();
    check((ins?.meta?.changes ?? 0) > 0, "Too many pending uploads. Complete or abort an existing upload.", 429);
    return json({ uploadId, totalSize, chunkBytes, room: targetRoom, expires });
  }
  check(op !== "status", "Use GET to inspect upload status", 405);
  const db = resolveGraphShard(env, urlRoom ?? "connections", {
    write: true,
    expectedEpoch: request.headers.get("x-graph-epoch"),
  }).db;
  await init(db);
  const uploadId = url.searchParams.get("id");
  check(typeof uploadId === "string" && uploadId.length >= 8 && uploadId.length <= 64, "Invalid upload ID");
  const row = await db.prepare("SELECT * FROM graph_uploads WHERE upload_id = ?").bind(uploadId).first();
  check(row, "Unknown upload session", 404);
  check(row.actor === viewer, "Upload belongs to another account", 403);
  if (op === "abort") {
    await db.prepare("UPDATE graph_uploads SET status = 'aborted', expires = ? WHERE upload_id = ? AND status = 'uploading'")
      .bind(now, uploadId).run();
    const cleaned = await cleanupExpiredUploads(db, env.GRAPH_BLOBS, now, { graceMs: 0 });
    return json({ uploadId, status: "aborted", ...cleaned });
  }
  check(row.status === "uploading", "Upload session is no longer active", 409);
  check(row.expires > now, "Upload session expired", 410);
  if (op === "part") {
    const partIdx = nonNegInt(url.searchParams.get("part"));
    const offset = partIdx * row.chunk_bytes;
    check(offset < row.total_size || (row.total_size === 0 && partIdx === 0), "Part index exceeds upload size");
    const rawLen = request.headers.get("content-length");
    check(typeof rawLen === "string" && /^(?:0|[1-9]\d*)$/.test(rawLen), "Invalid part size", 413);
    const len = Number(rawLen);
    check(Number.isSafeInteger(len) && len >= 0 && len <= row.chunk_bytes, "Invalid part size", 413);
    const bytes = new Uint8Array(await request.arrayBuffer());
    check(bytes.byteLength === len, "Length mismatch");
    check(offset + bytes.byteLength <= row.total_size, "Part exceeds total upload size");
    check(bytes.byteLength === row.chunk_bytes || offset + bytes.byteLength === row.total_size, "Non-terminal part must equal chunkBytes");
    const chunkHash = digest(bytes);
    const r2Key = key(chunkHash);
    // Hold a short-lived graph_chunk_leases row BEFORE writing to R2 so concurrent cleanupExpiredUploads()
    // cannot delete this chunk mid-put, while leaving any existing graph_upload_parts row untouched until commit.
    const claimId = crypto.randomUUID();
    const claimNow = Date.now();
    const leaseExp = claimNow + CHUNK_LEASE_TTL_MS;
    const claimRes = await db.batch([
      db.prepare(
        `INSERT INTO graph_chunk_leases(r2_key, lease_id, chunk_hash, expires)
         SELECT ?, ?, ?, ?
         WHERE EXISTS (SELECT 1 FROM graph_uploads WHERE upload_id = ? AND status = 'uploading' AND expires > ?)
           AND NOT EXISTS (SELECT 1 FROM graph_retired_chunks WHERE r2_key = ? AND state = 'deleting' AND lease_expires > ?)`,
      ).bind(r2Key, claimId, chunkHash, leaseExp, uploadId, claimNow, r2Key, claimNow),
      db.prepare(
        `DELETE FROM graph_retired_chunks
         WHERE r2_key = ? AND state = 'pending'
           AND EXISTS (SELECT 1 FROM graph_chunk_leases WHERE r2_key = ? AND lease_id = ?)`,
      ).bind(r2Key, r2Key, claimId),
    ]);
    if ((claimRes?.[0]?.meta?.changes ?? 0) === 0) {
      const activeRow = await db.prepare("SELECT status, expires FROM graph_uploads WHERE upload_id = ?").bind(uploadId).first();
      if (!activeRow || activeRow.status !== "uploading" || activeRow.expires <= claimNow) {
        throw new Problem("Upload session is no longer active", 409);
      }
      throw new Problem("Chunk is being reclaimed; retry upload part", 503);
    }
    let deferredErr = null;
    let shouldRetire = false;
    let retireNow = claimNow;
    try {
      const [, verifyMeta] = await Promise.all([
        env.GRAPH_BLOBS.put(r2Key, bytes, { onlyIf: { etagDoesNotMatch: "*" } }),
        computeChunkVerify(bytes),
      ]);
      const commitNow = Date.now();
      const [commitRes] = await db.batch([
        db.prepare(
          `INSERT INTO graph_upload_parts(upload_id,part_idx,offset,size,chunk_hash,r2_key,claim_id)
           SELECT ?,?,?,?,?,?,?
           WHERE EXISTS (SELECT 1 FROM graph_uploads WHERE upload_id = ? AND status = 'uploading' AND expires > ?)
             AND EXISTS (SELECT 1 FROM graph_chunk_leases WHERE r2_key = ? AND lease_id = ? AND expires > ?)
             AND NOT EXISTS (SELECT 1 FROM graph_retired_chunks WHERE r2_key = ? AND state = 'deleting' AND lease_expires > ?)
           ON CONFLICT(upload_id,part_idx) DO UPDATE SET
             offset=excluded.offset,size=excluded.size,chunk_hash=excluded.chunk_hash,r2_key=excluded.r2_key,claim_id=excluded.claim_id
           WHERE EXISTS (SELECT 1 FROM graph_uploads WHERE upload_id = excluded.upload_id AND status = 'uploading' AND expires > ?)
             AND EXISTS (SELECT 1 FROM graph_chunk_leases WHERE r2_key = excluded.r2_key AND lease_id = excluded.claim_id AND expires > ?)
             AND NOT EXISTS (SELECT 1 FROM graph_retired_chunks WHERE r2_key = excluded.r2_key AND state = 'deleting' AND lease_expires > ?)`,
        ).bind(
          uploadId, partIdx, offset, bytes.byteLength, chunkHash, r2Key, claimId,
          uploadId, commitNow,
          r2Key, claimId, commitNow,
          r2Key, commitNow,
          commitNow,
          commitNow,
          commitNow,
        ),
        db.prepare(
          `INSERT OR IGNORE INTO blob_chunk_verify(chunk_hash,size,sha256,leaf_bytes,leaf_hashes)
           SELECT ?,?,?,?,?
           WHERE EXISTS (SELECT 1 FROM graph_upload_parts WHERE upload_id = ? AND part_idx = ? AND chunk_hash = ?)`,
        ).bind(chunkHash, verifyMeta.size, verifyMeta.sha256, verifyMeta.leafBytes, verifyMeta.leafHashes, uploadId, partIdx, chunkHash),
      ]);
      if ((commitRes?.meta?.changes ?? 0) === 0) {
        const stillActive = await db.prepare(
          "SELECT status, expires FROM graph_uploads WHERE upload_id = ?",
        ).bind(uploadId).first();
        if (!stillActive || stillActive.status !== "uploading" || stillActive.expires <= commitNow) {
          shouldRetire = true;
          retireNow = commitNow;
          deferredErr = new Problem("Upload session is no longer active", 409);
        } else {
          deferredErr = new Problem("Chunk lease expired; retry upload part", 503);
        }
      }
    } catch (err) {
      deferredErr = err;
    } finally {
      try {
        await db.prepare("DELETE FROM graph_chunk_leases WHERE r2_key = ? AND lease_id = ?")
          .bind(r2Key, claimId).run();
      } catch { /* Best-effort lease cleanup; expired leases are swept by cleanupExpiredUploads(). */ }
    }
    if (shouldRetire) {
      try {
        await db.prepare(
          `INSERT INTO graph_retired_chunks(r2_key, chunk_hash, retire_after, state, delete_token, lease_expires)
           VALUES(?,?,?,'pending',NULL,0)
           ON CONFLICT(r2_key) DO UPDATE SET retire_after = min(graph_retired_chunks.retire_after, excluded.retire_after)
           WHERE graph_retired_chunks.state = 'pending'`,
        ).bind(r2Key, chunkHash, retireNow).run();
        await drainRetiredChunks(db, env.GRAPH_BLOBS, retireNow);
      } catch { /* Best-effort immediate reclaim; cleanupExpiredUploads() retries safely. */ }
    }
    if (deferredErr) throw deferredErr;
    return json({ uploadId, part: partIdx, offset, size: bytes.byteLength, hash: chunkHash });
  }
  // op === "complete"
  const parts = (await db.prepare(
    "SELECT part_idx, offset, size, chunk_hash, r2_key FROM graph_upload_parts WHERE upload_id = ? ORDER BY part_idx ASC",
  ).bind(uploadId).all()).results;
  let expectedOffset = 0;
  for (let i = 0; i < parts.length; i++) {
    const p = parts[i];
    check(p.part_idx === i && p.offset === expectedOffset, "Missing or out-of-order upload part", 409);
    expectedOffset += p.size;
  }
  check(expectedOffset === row.total_size, "Incomplete upload bytes", 409);

  if (parts.length > MAX_VERIFIED_UPLOAD_PARTS) {
    // Fail closed: never commit an unverified expected_hash as content_id for >64-part uploads.
    check(row.expected_hash == null, "expectedHash verification is only supported for uploads up to 64 parts", 400);
    // Verify every chunk is present in R2 with expected size (pooled <= 4).
    await putPool(parts, MAX_R2_CONCURRENCY, async (p) => {
      const meta = typeof env.GRAPH_BLOBS.head === "function"
        ? await env.GRAPH_BLOBS.head(p.r2_key)
        : await env.GRAPH_BLOBS.get(p.r2_key);
      check(meta != null && (meta.size == null || meta.size === p.size), "Uploaded chunk missing from storage", 503);
    });
  }

  let contentId = row.expected_hash;
  if (parts.length <= MAX_VERIFIED_UPLOAD_PARTS) {
    const h = createBlake3();
    for (const p of parts) {
      const obj = await env.GRAPH_BLOBS.get(p.r2_key);
      const buf = obj ? await obj.arrayBuffer() : null;
      check(buf != null, "Uploaded chunk missing from storage", 503);
      const chunkBytes = new Uint8Array(buf);
      check(chunkBytes.length === p.size && digest(chunkBytes) === p.chunk_hash, "Uploaded chunk failed verification", 503);
      h.update(chunkBytes);
    }
    const actualHash = "content/raw-blake3-256." + h.digestHex();
    if (contentId) {
      check(actualHash === contentId, "Completed payload digest mismatch", 400);
    } else {
      contentId = actualHash;
    }
  } else {
    contentId = digest(utf8.encode(JSON.stringify(parts.map(p => [p.chunk_hash, p.size]))));
  }

  const manifestJson = {
    schema: "id.blob/v1",
    content_id: contentId,
    byte_len: row.total_size,
    chunk_bytes: row.chunk_bytes,
    chunk_count: parts.length,
    mode: "chunked",
    media_type: row.media_type,
    ...(parts.length <= 16384
      ? { chunks: parts.map(p => ({ hash: p.chunk_hash, size: p.size, key: p.r2_key })) }
      : { chunks_external: true }),
  };
  const manifestBytes = utf8.encode(JSON.stringify(manifestJson));
  const manifestHash = digest(manifestBytes);
  const manifestObj = {
    kind: "file",
    format: "json",
    hash: manifestHash,
    size: manifestBytes.length,
    label: row.label,
    sources: ["id:blob/v1/" + contentId],
  };
  const manifestId = descriptor(manifestObj);
  const chunkRowStmts = parts.length
    ? buildChunkRowStmts(db, manifestId, parts.map(p => ({
      idx: p.part_idx, offset: p.offset, size: p.size, chunkHash: p.chunk_hash, r2Key: p.r2_key,
    })), uploadId)
    : [];
  // Keep blob_chunks inside the single atomic commitBatch whenever it fits under MAX_D1_BATCH_STMTS (<= 1,125 parts)
  // so abort/complete races never leave orphans or clobber a concurrent upload sharing the same manifestId.
  const inlineChunks = chunkRowStmts.length > 0 && chunkRowStmts.length <= MAX_D1_BATCH_STMTS - 5;
  if (!inlineChunks && chunkRowStmts.length) await runBatched(db, chunkRowStmts, 50);
  const isExtManifest = manifestBytes.length > INLINE;
  if (isExtManifest) {
    const active = await db.prepare("SELECT status FROM graph_uploads WHERE upload_id = ?").bind(uploadId).first();
    check(active?.status === "uploading", "Upload session is no longer active", 409);
    await env.GRAPH_BLOBS.put(key(manifestHash), manifestBytes, { onlyIf: { etagDoesNotMatch: "*" } });
  }
  const commitBatch = [
    ...(inlineChunks ? chunkRowStmts : []),
    db.prepare(
      `INSERT OR IGNORE INTO objects(id,body,hash,src,dst,symmetric,subject,actor,created)
       SELECT ?,?,?,?,?,?,?,?,?
       WHERE EXISTS (SELECT 1 FROM graph_uploads WHERE upload_id = ? AND status = 'uploading')`,
    ).bind(manifestId, JSON.stringify(manifestObj), manifestObj.hash ?? null,
      manifestObj.from ?? null, manifestObj.to ?? null, manifestObj.undirected ? 1 : 0,
      manifestObj.subject ?? null, viewer, now, uploadId),
    db.prepare(
      `INSERT OR IGNORE INTO blobs(hash,size,data)
       SELECT ?,?,?
       WHERE EXISTS (SELECT 1 FROM graph_uploads WHERE upload_id = ? AND status = 'uploading')`,
    ).bind(manifestHash, manifestBytes.length, isExtManifest ? null : manifestBytes.slice().buffer, uploadId),
    db.prepare(
      `INSERT OR IGNORE INTO blob_manifests(id,root_hash,byte_len,chunk_bytes,chunk_count,media_type,tree_root,mode,actor,created)
       SELECT ?,?,?,?,?,?,?,?,?,? WHERE EXISTS (SELECT 1 FROM graph_uploads WHERE upload_id = ? AND status = 'uploading')`,
    ).bind(manifestId, contentId, row.total_size, row.chunk_bytes, parts.length, row.media_type, null, "chunked", viewer, now, uploadId),
    db.prepare("DELETE FROM graph_upload_parts WHERE upload_id = ? AND EXISTS (SELECT 1 FROM graph_uploads WHERE upload_id = ? AND status = 'uploading')").bind(uploadId, uploadId),
    db.prepare("UPDATE graph_uploads SET status = 'completed', result_id = ? WHERE upload_id = ? AND status = 'uploading'").bind(manifestId, uploadId),
  ];
  const statusIdx = commitBatch.length - 1;
  const batchRes = await runBatched(db, commitBatch);
  if ((batchRes[statusIdx]?.meta?.changes ?? 0) === 0) {
    throw new Problem("Upload session is no longer active", 409);
  }
  return json({ id: manifestId, contentId, byteLength: row.total_size, chunkBytes: row.chunk_bytes, chunkCount: parts.length });
}

// A directory row describes public conversation activity only. Never enumerate
// registered users, private circles, game seats, import packs or object bodies.
const systemRooms=["connections","sprites",...GRAPH_EXCLUDED_ROOMS];
export async function discussionDirectory(env,p) {
  const sections=p.get("directory")==="sections";
  check(sections||p.get("directory")==="rooms","Unknown discussion directory");
  for(const key of p.keys())check(["directory","limit","after",...(sections?["room"]:[])].includes(key)&&p.getAll(key).length===1,"Invalid directory parameters");
  const channel=sections?room(p.get("room")):null;
  check(!systemRooms.includes(channel),"Expected a discussion room");
  const limit=number(p.get("limit")??"30",50);
  const after=p.has("after")?(sections&&p.get("after")==="-"?"-":room(p.get("after"))):"";
  const shards=sections?[resolveGraphShard(env,channel)]:(parseShardConfig(env)?.shards??[{db:env.GRAPH}]);
  const merged=new Map();
  await putPool(shards,MAX_R2_CONCURRENCY,async shard=>{
    const db=shard.db;
    if(!shard.preindexed)await init(db);
    // '-' cannot be a category. A left join keeps posts from before the
    // introduction of post_context visible in the General section.
    const name=sections?"COALESCE(c.category,'-')":"e.room";
    const sql=`SELECT ${name} AS name,COUNT(*) AS posts,
      SUM(CASE WHEN e.reply IS NULL THEN 1 ELSE 0 END) AS topics
      FROM events e LEFT JOIN publication_actions a ON a.seq=e.seq
      ${sections?"LEFT JOIN post_context c ON c.seq=e.seq":""}
      WHERE ${sections?"e.room=?":"e.room NOT IN ("+systemRooms.map(()=>"?").join(",")+")"}
      AND ${name}>? AND (a.verb IS NULL OR a.verb IN ('post','reply','comment','quote'))
      GROUP BY ${name} ORDER BY ${name} LIMIT ?`;
    const {results}=await db.prepare(sql).bind(...(sections?[channel]:systemRooms),after,limit+1).all();
    for(const {name,posts,topics} of results){
      const prior=merged.get(name);
      merged.set(name,{name,posts:posts+(prior?.posts??0),topics:topics+(prior?.topics??0)});
    }
  });
  const items=[...merged.keys()].sort().slice(0,limit).map(key=>merged.get(key));
  return {items,next:merged.size>limit?items.at(-1).name:null};
}

async function read(db,bucket,p,viewer,request=null,queryBudget=null) {
  const unfiled=p.has("unfiled");
  if(unfiled)check(p.getAll("unfiled").length===1&&p.get("unfiled")==="1"&&p.has("room")&&
    p.get("room")!=="sprites"&&p.get("details")==="1"&&!p.has("category")&&!p.has("thread")&&!p.has("q"),"Expected a room without a category");
  const keys=["pull","actionsFor","pack","blob","image","id","node","hash","room","subject","member"];
  const hasSearch=p.has("q") && p.get("room")!=="sprites";
  const modes=keys.filter(k=>p.has(k));
  if (hasSearch) {
    check(modes.length===0 || (modes.length===1 && modes[0]==="room"),"Choose one graph query");
    for (const key of ["q","room","limit","cursor","sort","scope","excludeKinds"]) check(p.getAll(key).length<=1,"Duplicate page parameter");
    for (const key of p.keys()) check(["q","room","limit","cursor","sort","scope","excludeKinds"].includes(key),"Unexpected search parameter");
    const filterRoom=p.has("room")?room(p.get("room")):null;
    const limit=number(p.get("limit")??"20",50);
    return json(await searchGraph(db,p.get("q")??"",{
      room:filterRoom,limit,cursor:p.get("cursor"),sort:p.get("sort")??"auto",
      scope:p.get("scope")??"all",excludeKinds:p.get("excludeKinds"),
    }));
  }
  check(modes.length<=1,"Choose one graph query");
  const mode=modes[0]??"room";
  for (const key of [...keys,"verb","activity","topics","thread","before","after","limit","target","category","images","details","quoting","hops","cursor","range","offset","length"]) {
    check(p.getAll(key).length<=1,"Duplicate page parameter");
  }
  const topics=p.has("topics"), thread=p.has("thread"), newer=p.has("after");
  const filtered=p.has("target") || p.has("category") || p.has("images") || p.has("quoting"), details=p.has("details");
  check(mode==="room" || !(topics || thread || (newer && mode!=="actionsFor") || filtered),"Expected a room query");
  check(!p.has("verb") || mode==="actionsFor","Expected actionsFor with verb");
  check(!p.has("activity") || (mode==="node" && p.get("activity")==="1"),"Expected activity=1 on a node");
  check(!p.has("hops") || (mode==="node" && ["1","2"].includes(p.get("hops"))), "Expected hops=1 or hops=2 on a node");
  check(!p.has("cursor") || (mode==="node" && p.get("hops")==="2"), "Unexpected cursor parameter");
  check(!(p.has("range") || p.has("offset") || p.has("length")) || mode==="blob", "Range parameters require blob query");
  check(!(p.has("quoting") && thread),"Choose quoting or thread");
  check(!p.has("images") || p.get("images")==="1","Expected images=1");
  check(!details || (p.get("details")==="1" && (mode==="id" || mode==="room")),"Expected details=1 on a room or object");
  check(!topics || (!thread && p.get("topics")==="1"),"Choose topics=1 or thread");
  check(!newer || !p.has("before"),"Choose before or after");
  const query=mode==="room"?room(p.get("room")??"general"):id(p.get(mode));
  if (mode==="pull") return pull(db,bucket,query);
  if (mode==="actionsFor") return actionsFor(db,query,p);
  if (mode==="pack") {
    check(["0","1",null].includes(p.get("full")),"Choose full=0 or full=1");
    return download(db,bucket,query,p.get("full")==="1");
  }
  if (mode==="image") {
    const {bytes,type}=await publicRaster(db,bucket,query);
    return new Response(bytes,{headers:{...common,"content-type":type,
      "cross-origin-resource-policy":"same-origin","content-security-policy":"default-src 'none'; sandbox"}});
  }
  if (mode==="blob") {
    check(!(p.has("range") && (p.has("offset") || p.has("length"))), "Choose range or offset/length");
    let rangeHeader = request?.headers?.get("range") ?? (p.has("range") ? p.get("range") : null);
    let offset = p.has("offset") ? p.get("offset") : undefined;
    let length = p.has("length") ? p.get("length") : undefined;
    if (p.has("length") && !p.has("offset")) throw new Problem("offset is required with length", 400);
    // Peek manifest/object ETag (including >4 MiB promoted manifests keyed by root_hash) to honor If-Range.
    const metaRow = await db.prepare(
      `SELECT m.root_hash AS mhash, o.body,
              (SELECT bm.root_hash FROM blob_manifests bm WHERE bm.root_hash = json_extract(o.body, '$.hash') AND bm.byte_len = json_extract(o.body, '$.size') LIMIT 1) AS bmhash
       FROM objects o LEFT JOIN blob_manifests m ON m.id = o.id WHERE o.id = ?
       UNION ALL
       SELECT root_hash AS mhash, NULL AS body, root_hash AS bmhash FROM blob_manifests WHERE root_hash = ?
       UNION ALL
       SELECT * FROM (SELECT NULL AS mhash, body, NULL AS bmhash FROM objects WHERE hash = ? ORDER BY seq LIMIT 1) LIMIT 1`,
    ).bind(query, query, query).first();
    check(metaRow, "Unknown graph object", 404);
    const ifRange = request?.headers?.get("if-range");
    if (ifRange != null && (rangeHeader != null || offset !== undefined || length !== undefined)) {
      const objHash = metaRow.mhash ?? metaRow.bmhash ?? JSON.parse(metaRow.body).hash;
      const expectedTag = `"${objHash}"`;
      if (ifRange.trim() !== expectedTag) {
        rangeHeader = null;
        offset = undefined;
        length = undefined;
      }
    }
    const res = await getGraphBlobRange(db, bucket, query, { rangeHeader, offset, length, signal: request?.signal });
    const respHeaders = {
      ...common,
      "content-type": res.contentType || "application/octet-stream",
      "content-disposition": "attachment",
      "content-security-policy": "default-src 'none'; sandbox",
      "accept-ranges": "bytes",
      "etag": `"${res.etag}"`,
      "content-length": String(res.length),
      ...(res.isPartial ? { "content-range": `bytes ${res.start}-${res.end}/${res.totalSize}` } : {}),
    };
    return new Response(res.stream, { status: res.isPartial ? 206 : 200, headers: respHeaders });
  }
  if (mode==="id") {
    // An imported descriptor might predate the user's actual post. Use
    // the publisher and timestamp from events for any signed publication.
    const row=await db.prepare(`SELECT o.seq,o.id,o.body,b.data,b.size,e.reply,
      COALESCE(e.actor,o.actor) AS actor,COALESCE(e.created,o.created) AS created
      ${details?detailFields:""}
      FROM objects o LEFT JOIN blobs b ON o.hash=b.hash
      LEFT JOIN events e ON e.seq=(SELECT seq FROM events WHERE id=o.id ORDER BY seq LIMIT 1)
      ${details?"LEFT JOIN post_context c ON c.seq=e.seq"+quoteJoins:""} WHERE o.id=?`).bind(query).first();
    check(row,"Unknown graph object",404);
    const out = item(row);
    const manifest = await db.prepare(
      `SELECT id,root_hash,byte_len,chunk_bytes,chunk_count,mode,media_type,tree_root
       FROM blob_manifests WHERE id=?1 OR (mode='cdc-v1' AND root_hash=?2 AND byte_len=?3)
       ORDER BY id=?1 DESC LIMIT 1`,
    ).bind(query, out.object?.hash ?? null, out.object?.size ?? null).first();
    if (manifest) {
      out.manifest = {
        schema: manifest.mode === "cdc-v1" ? MANIFEST : "id.blob/v1",
        ...(manifest.mode === "cdc-v1" ? { descriptor: manifest.id, root: manifest.tree_root } : {}),
        contentId: manifest.root_hash,
        byteLength: manifest.byte_len,
        chunkBytes: manifest.chunk_bytes,
        chunkCount: manifest.chunk_count,
        mode: manifest.mode,
        mediaType: manifest.media_type,
      };
    }
    return json(out);
  }
  const limit=number(p.get("limit")??"25",50);
  if (mode==="node" && p.get("hops")==="2") {
    const res = await queryTwoHop(db, query, {
      direction: p.get("direction") ?? "both",
      activity: p.has("activity"),
      limit,
      before: p.get("before"),
      cursor: p.get("cursor"),
      ...(queryBudget ? { budget: queryBudget.budget, maxQueries: queryBudget.perShard } : {}),
    });
    return json({ parent: undefined, ...res, viewer });
  }
  const before=number(p.get("before")??String(Number.MAX_SAFE_INTEGER),Number.MAX_SAFE_INTEGER);
  let statement, parent;
  if (mode==="room" && query==="sprites") {
    check(!thread && !filtered && !details,"Expected a sprite gallery query");
    return spritePage(db,p,viewer,limit,before);
  }
  if (mode==="room") {
    let sql=roomRows(details,filtered);
    if(unfiled)sql+=" AND c.category IS NULL";
    const args=[query];
    for (const [name,parse] of [["target",normalizeTarget],["category",normalizeCategory]]) {
      if (!p.has(name)) continue;
      sql+=" AND c."+name+"=?";
      args.push(normalized(parse,p.get(name)));
    }
    if (p.has("quoting")) {
      sql+=" AND c.quote_id=?";
      args.push(id(p.get("quoting")));
    }
    if (thread) {
      const target=id(p.get("thread"));
      const original=p.has("images") && !p.has("target") && !p.has("category")?roomRows(details,false):sql;
      const row=await db.prepare(original+" AND e.id=? LIMIT 1").bind(...args,target).first();
      check(row,"Post not found in this room",404);
      parent=item(row);
      sql+=" AND e.reply=?";
      args.push(target);
    } else if (topics) {
      sql+=" AND e.reply IS NULL";
    }
    // Keep the original post visible even when only replies have images.
    if (p.has("images")) sql+=" AND c.image IS NOT NULL";
    sql+=newer ? " AND e.seq>? ORDER BY e.seq ASC LIMIT ?" : " AND e.seq<? ORDER BY e.seq DESC LIMIT ?";
    statement=db.prepare(sql).bind(...args,newer?number(p.get("after"),Number.MAX_SAFE_INTEGER):before,limit+1);
  } else {
    const direction=p.get("direction")??"both";
    check(["in","out","both"].includes(direction),"Expected in, out or both");
    const where={
      subject:"subject=?1",hash:"hash=?1",member:"id IN (SELECT root FROM members WHERE member=?1)",
    }[mode];
    const sql=mode==="node"?adjacencyQuery(direction,p.has("activity")):
      `SELECT * FROM objects WHERE ${where} AND seq<?2 ORDER BY seq DESC LIMIT ?3`;
    statement=db.prepare(sql).bind(query,before,limit+1);
  }
  const {results}=await statement.all();
  return json({parent,items:results.slice(0,limit).map(item),next:results.length>limit?results[limit-1].seq:null,viewer});
}

// Names live on one shard so that a name has a single newest binding.
const NAME_PARAMS = ["name", "names", "history", "version", "limit", "before"];
async function graphNames(request, env, p, viewer, authority) {
  for (const key of p.keys()) check(NAME_PARAMS.includes(key) && p.getAll(key).length === 1, "Invalid name parameters");
  const db = resolveGraphShard(env, "names", { write: request.method === "POST" }).db;
  await init(db);
  if (request.method === "POST") {
    check([...p].length === 1 && p.get("names") === "1", "Use POST with names=1");
    check(request.headers.get("content-type")?.split(";")[0] === "application/json", "Expected JSON", 415);
    const length = Number(request.headers.get("content-length"));
    check(length > 0 && length <= 2048, "Missing or excessive request size", 413);
    const bytes = await request.arrayBuffer();
    check(bytes.byteLength === length, "Length mismatch");
    let message;
    try { message = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)); }
    catch { throw new Problem("Invalid JSON", 400); }
    const exists = async target => {
      id(target);
      for (const { db: shard } of parseShardConfig(env)?.shards ?? [{ db: env.GRAPH }]) {
        await init(shard);
        if (await shard.prepare(`SELECT 1 AS found FROM objects WHERE id=?1 OR hash=?1
          UNION ALL SELECT 1 FROM blob_manifests WHERE root_hash=?1 LIMIT 1`).bind(target).first()) return true;
      }
      return false;
    };
    return json(await bindName(db, message, viewer, Date.now(), { check, exists, authority }), 201);
  }
  const limit = number(p.get("limit") ?? "25", 50);
  const before = number(p.get("before") ?? String(Number.MAX_SAFE_INTEGER), Number.MAX_SAFE_INTEGER);
  if (p.has("names")) {
    check(!p.has("name") && !p.has("version") && !p.has("history"), "Choose name or names");
    return json(await namesOf(db, id(p.get("names")), limit, before));
  }
  if (p.has("history")) {
    check(p.get("history") === "1" && !p.has("version"), "Expected history=1");
    return json(await nameHistory(db, p.get("name"), limit, before, { check }));
  }
  check(!p.has("limit") && !p.has("before"), "Expected history=1 with a page");
  return json(await resolveName(db, p.get("name"), p.get("version"), { check }));
}

async function resolveReadShardForQuery(env, p) {
  const cfg = parseShardConfig(env);
  if (!cfg) return [env.GRAPH];
  if (p.has("room") && (!p.has("q") || p.get("room") !== "sprites")) {
    return [resolveGraphShard(env, room(p.get("room"))).db];
  }
  return cfg.shards.map(s => s.db);
}

export async function graphResponse(request,env,actor=null,admit=null,committed=null,authority=null) {
  try {
    const url=new URL(request.url), viewer=actor && !actor.guest?actor.id:null;
    const write=request.method==="POST";
    const reference=url.searchParams.has("reference");
    check(write || request.method==="GET","Use GET or POST",405);
    if (reference) {
      const p=url.searchParams;
      check(write && p.get("reference")==="1" && p.get("room")==="sprites" && [...p].length===2,
        "Use POST with room=sprites and reference=1");
    }
    const uploadValues = url.searchParams.getAll("upload");
    check(uploadValues.length <= 1, "Duplicate upload parameter");
    const uploadOp = uploadValues.length === 1 ? uploadValues[0] : null;
    if (write) {
      check(!url.searchParams.has("feed"),"Use GET to read a feed",405);
      check(request.headers.get("origin")===url.origin,"Same-origin publishing required",403);
      if (reference) {
        check(admit && admit("catalog"),"Too many catalog requests. Try again in a minute.",429);
      } else {
        check(viewer && viewer!==CATALOG && admit,"Sign in at Launchpad to publish",401);
        const expected=request.headers.get("X-ID-Viewer");
        check(expected===null || expected===viewer,"Account changed. Refresh before posting.",409);
        if (uploadOp === "part") {
          const rawLen = request.headers.get("content-length");
          check(typeof rawLen === "string" && /^(?:0|[1-9]\d*)$/.test(rawLen), "Invalid part size", 413);
          const partLen = Number(rawLen);
          check(Number.isSafeInteger(partLen) && partLen >= 0 && partLen <= MAX_CHUNK_BYTES, "Invalid part size", 413);
          check(
            admit("upload-part:" + viewer, MAX_UPLOAD_PART_OPS_PER_MIN, partLen, MAX_UPLOAD_PART_BYTES_PER_MIN),
            "Upload throughput temporarily limited. Try again in a minute.",
            429,
          );
        } else {
          check(admit(viewer),"Public posting temporarily limited. Try again in a minute.",429);
        }
      }
    }
    if (url.searchParams.has("op")) {
      const op = String(url.searchParams.get("op") || "").trim().toLowerCase();
      if (op !== "activity") check(!write, "Use GET for graph service queries", 405);
      const rawLimit = Number(url.searchParams.get("limit"));
      const limit = Number.isFinite(rawLimit) && rawLimit > 0 ? Math.min(64, Math.max(1, Math.floor(rawLimit))) : 16;
      const q = String(url.searchParams.get("q") || "").trim();
      const ql = q.toLowerCase();
      if (op === "atlas") {
        const doorConfigured = Boolean((env?.PM_SEARCH_DOOR_SVC || env?.ATLAS_DOOR_URL) && env?.ATLAS_DOOR_TOKEN);
        if (actor && !actor.guest && doorConfigured) {
          try {
            const atlasReq = new Request(
              `${url.origin}/try/store/api/atlas?q=${encodeURIComponent(q)}&limit=${encodeURIComponent(String(Math.min(10, limit)))}`,
              { method: "GET" },
            );
            const atlasRes = await atlasSearchResponse(atlasReq, env, actor);
            if (atlasRes.ok) {
              const payload = await atlasRes.json();
              const hits = (Array.isArray(payload?.results) ? payload.results : []).map((row) => ({
                title: String(row.title || row.url || "Untitled"),
                snippet: String(row.snippet || ""),
                url: String(row.url || ""),
                source: String(row.source || "atlas-live"),
                score: Number.isFinite(row.score) ? row.score : 0,
              }));
              const result = json({ ok: true, op: "atlas", available: true, source: "atlas-live", hits });
              return actor ? result : anonymous(result);
            }
          } catch {
            // Fall through to graph index fallback if available.
          }
        }
        if (env?.GRAPH) {
          let hits = [];
          let queryOk = true;
          try {
            let rows = [];
            if (typeof env.GRAPH.batch === "function" || typeof env.GRAPH.exec === "function") {
              const dir = await discussionDirectory(
                env,
                new URLSearchParams({ directory: "rooms", limit: String(Math.min(50, limit * 2)) }),
              );
              rows = Array.isArray(dir?.rooms) ? dir.rooms : Array.isArray(dir?.items) ? dir.items : [];
            } else if (typeof env.GRAPH.prepare === "function") {
              const res = await env.GRAPH
                .prepare("SELECT room, title, summary FROM events LIMIT ?")
                .bind(Math.min(50, limit * 2))
                .all();
              rows = Array.isArray(res?.results) ? res.results : [];
            } else {
              queryOk = false;
            }
            hits = rows
              .map((r) => {
                const roomId = String(r.room || r.id || r.name || "").trim();
                const title = String(r.title || r.label || roomId).trim();
                const snippet = String(r.summary || r.room || "");
                return {
                  title,
                  snippet,
                  ref: roomId ? `room:${roomId}` : "",
                  url: roomId ? `/try/graph/?room=${encodeURIComponent(roomId)}` : "",
                  source: "graph-index",
                  score: 1,
                };
              })
              .filter((h) => h.ref && (!ql || `${h.ref} ${h.title} ${h.snippet}`.toLowerCase().includes(ql)))
              .slice(0, limit);
          } catch {
            queryOk = false;
            hits = [];
          }
          const result = json({
            ok: true,
            op: "atlas",
            available: queryOk,
            source: "graph-index",
            hits,
            ...(!queryOk ? { reason: "graph_index_error" } : {}),
            ...(doorConfigured && !actor ? { atlasDoorAuthRequired: true } : {}),
          });
          return actor ? result : anonymous(result);
        }
        // Honest fallback when neither Atlas door nor env.GRAPH is attached to this worker.
        const result = json({ ok: true, op: "atlas", available: false, hits: [], reason: "atlas_backend_unavailable" });
        return actor ? result : anonymous(result);
      }
      if (op === "activity") {
        if (write) {
          check(actor && !actor.guest, "Sign in to record cross-device activity", 401);
          check(env?.GRAPH, "Public graph unavailable", 503);
          const rawBody = await request.text();
          check(rawBody.length <= 8192, "Activity payload too large", 413);
          let payload;
          try { payload = JSON.parse(rawBody); } catch { throw new Problem("Invalid activity JSON", 400); }
          check(payload && typeof payload === "object" && !Array.isArray(payload), "Invalid activity payload", 400);
          const app = String(payload.app || "graph").trim().slice(0, 64) || "graph";
          const ref_id = String(payload.ref_id ?? payload.refId ?? "").trim().slice(0, 256);
          const device = payload.device != null && String(payload.device).trim()
            ? String(payload.device).trim().slice(0, 64)
            : null;
          const summary = String(payload.summary || ref_id || app).trim().slice(0, 240);
          const rawTs = Number(payload.ts_ms ?? payload.ts);
          const ts_ms = Number.isSafeInteger(rawTs) && rawTs > 0 ? rawTs : Date.now();
          await env.GRAPH.prepare(
            "CREATE TABLE IF NOT EXISTS user_activity_log (actor TEXT NOT NULL, ts_ms INTEGER NOT NULL, app TEXT NOT NULL, ref_id TEXT NOT NULL, device TEXT, summary TEXT NOT NULL)",
          ).run();
          await env.GRAPH.prepare(
            "CREATE INDEX IF NOT EXISTS user_activity_log_actor_ts ON user_activity_log(actor, ts_ms DESC)",
          ).run();
          await env.GRAPH.prepare(
            "INSERT INTO user_activity_log (actor, ts_ms, app, ref_id, device, summary) VALUES (?, ?, ?, ?, ?, ?)",
          )
            .bind(actor.id, ts_ms, app, ref_id, device, summary)
            .run();
          const entry = { ts_ms, app, ref_id, device, summary };
          return json({ ok: true, op: "activity", available: true, entry, entries: [entry], items: [entry] });
        }
        const personalEntries = [];
        if (actor && !actor.guest && env?.GRAPH) {
          try {
            const personal = await env.GRAPH.prepare(
              "SELECT ts_ms, app, ref_id, device, summary FROM user_activity_log WHERE actor = ? ORDER BY ts_ms DESC LIMIT ?",
            )
              .bind(actor.id, limit)
              .all();
            for (const row of Array.isArray(personal?.results) ? personal.results : []) {
              personalEntries.push({
                ts_ms: Number(row.ts_ms ?? Date.now()),
                app: String(row.app || "graph"),
                ref_id: String(row.ref_id || ""),
                device: row.device ? String(row.device) : null,
                summary: String(row.summary || row.ref_id || "Activity"),
              });
            }
          } catch {
            // Table may not exist yet for users who have not logged cross-device activity.
          }
        }
        let publicEntries = [];
        try {
          const feed = await federatedFeed(env, new URLSearchParams({ feed: "recent", limit: String(limit) }), viewer);
          const rows = Array.isArray(feed?.entries) ? feed.entries : Array.isArray(feed?.items) ? feed.items : [];
          publicEntries = rows.slice(0, limit).map((row) => ({
            ts_ms: Number(row.ts_ms ?? row.ts ?? row.createdAt ?? row.created ?? Date.now()),
            app: String(row.room || row.app || "graph"),
            ref_id: String(row.id || row.ref_id || ""),
            device: row.device ? String(row.device) : null,
            summary: String(row.text || row.summary || row.title || row.id || "Graph activity"),
          }));
        } catch {
          publicEntries = [];
        }
        const entries = [...personalEntries, ...publicEntries].slice(0, limit);
        const result = json({ ok: true, op: "activity", available: entries.length > 0, entries, items: entries });
        return actor ? result : anonymous(result);
      }
      if (op === "hints" || op === "query") {
        let nodes = [];
        try {
          const dir = await discussionDirectory(
            env,
            new URLSearchParams({ directory: "rooms", limit: String(Math.min(50, limit * 2)) }),
          );
          const rows = Array.isArray(dir?.rooms) ? dir.rooms : Array.isArray(dir?.items) ? dir.items : [];
          nodes = rows
            .map((r) => {
              const id = String(r.room || r.id || r.name || "").trim();
              const label = String(r.title || r.label || id).trim();
              return { id, ref: id ? `room:${id}` : "", label, app: "graph", source: "graph", detail: String(r.summary || r.room || "") };
            })
            .filter((n) => n.ref && (!ql || `${n.ref} ${n.label} ${n.detail}`.toLowerCase().includes(ql)))
            .slice(0, limit);
        } catch {
          nodes = [];
        }
        if (op === "hints") {
          const result = json({ ok: true, op: "hints", available: nodes.length > 0, hints: nodes, items: nodes });
          return actor ? result : anonymous(result);
        }
        const result = json({ ok: true, op: "query", available: nodes.length > 0, nodes, edges: [], rows: nodes });
        return actor ? result : anonymous(result);
      }
      throw new Problem(`Unknown graph op: ${op}`, 400);
    }
    check(env.GRAPH,"Public graph unavailable",503);
    // Gallery searches also filter by name. Only a query without a room is a graph name.
    if (url.searchParams.has("names") || (url.searchParams.has("name") && !url.searchParams.has("room"))) {
      const result=await graphNames(request,env,url.searchParams,viewer,authority);
      return actor?result:anonymous(result);
    }
    if (url.searchParams.has("directory")) {
      check(!write,"Use GET to browse public discussions",405);
      const result=json(await discussionDirectory(env,url.searchParams));
      return actor?result:anonymous(result);
    }
    if (url.searchParams.has("feed")) {
      const result=json(await federatedFeed(env,url.searchParams,viewer));
      return actor?result:anonymous(result);
    }
    check(env.GRAPH_BLOBS,"Public graph unavailable",503);
    if (url.searchParams.has("upload")) {
      const result = await handleUploadRoute(request, env, viewer, url);
      return actor ? result : anonymous(result);
    }
    if (reference) {
      const spritesDb = resolveGraphShard(env, "sprites", {
        write: true,
        expectedEpoch: request.headers.get("x-graph-epoch"),
      }).db;
      await init(spritesDb);
      return await referenceSprite(request, env, spritesDb);
    }
    if (write) {
      let targetKey = url.searchParams.get("room") ?? "general";
      let reqForPublish = request;
      if (env.GRAPH_SHARDS !== undefined) {
        check(url.searchParams.getAll("room").length <= 1, "Duplicate room");
        const type = request.headers.get("content-type")?.split(";")[0];
        const isPack = type === "application/octet-stream";
        const hasRoomParam = url.searchParams.has("room");
        if (!hasRoomParam) {
          check(type === "application/json", "Expected a graph pack with room=connections or JSON message", 415);
          const rawLen = request.headers.get("content-length");
          check(typeof rawLen === "string" && /^[1-9]\d*$/.test(rawLen), "Missing or excessive request size", 413);
          const length = Number(rawLen);
          check(Number.isSafeInteger(length) && length <= 900000, "Missing or excessive request size", 413);
          const rawBytes = new Uint8Array(await request.arrayBuffer());
          check(rawBytes.length === length, "Length mismatch");
          let parsed;
          try { parsed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(rawBytes)); }
          catch { throw new Problem("Invalid JSON", 400); }
          if (typeof parsed?.room === "string") targetKey = parsed.room;
          reqForPublish = new Request(request.url, { method: "POST", headers: request.headers, body: rawBytes });
        } else if (!isPack && type === "application/json" && url.searchParams.get("room") !== "sprites") {
          const rawLen = request.headers.get("content-length");
          check(typeof rawLen === "string" && /^[1-9]\d*$/.test(rawLen), "Missing or excessive request size", 413);
          const length = Number(rawLen);
          check(Number.isSafeInteger(length) && length <= 900000, "Missing or excessive request size", 413);
          const rawBytes = new Uint8Array(await request.arrayBuffer());
          check(rawBytes.length === length, "Length mismatch");
          let parsed;
          try { parsed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(rawBytes)); }
          catch { throw new Problem("Invalid JSON", 400); }
          if (parsed?.room !== undefined) {
            check(typeof parsed.room === "string" && parsed.room === url.searchParams.get("room"),
              "Room query parameter does not match message room", 400);
          }
          reqForPublish = new Request(request.url, { method: "POST", headers: request.headers, body: rawBytes });
        }
      }
      const shard = resolveGraphShard(env, targetKey, {
        write: true,
        expectedEpoch: request.headers.get("x-graph-epoch"),
      });
      await init(shard.db);
      return await publish(reqForPublish, shard.db, env.GRAPH_BLOBS, viewer, url, committed);
    }
    if (env.GRAPH_SHARDS === undefined) {
      await init(env.GRAPH);
      const result = await read(env.GRAPH, env.GRAPH_BLOBS, url.searchParams, viewer, request);
      return actor || url.searchParams.has("image") ? result : anonymous(result);
    }
    const candidates = await resolveReadShardForQuery(env, url.searchParams);
    let lastNotFound = null;
    const isSearch = url.searchParams.has("q") && url.searchParams.get("room") !== "sprites";
    if (isSearch && candidates.length > 1) {
      const p = url.searchParams;
      const modes = ["pull","actionsFor","pack","blob","image","id","node","hash","room","subject","member"].filter(k => p.has(k));
      check(modes.length === 0 || (modes.length === 1 && modes[0] === "room"), "Choose one graph query");
      for (const k of ["q","room","limit","cursor","sort","scope","excludeKinds"]) check(p.getAll(k).length <= 1, "Duplicate page parameter");
      for (const k of p.keys()) check(["q","room","limit","cursor","sort","scope","excludeKinds"].includes(k), "Unexpected search parameter");
      check(!p.has("cursor"), "Cursor pagination requires a single room shard");
      const q = p.get("q") ?? "";
      const limit = number(p.get("limit") ?? "20", 50);
      const sort = p.get("sort") ?? "auto";
      const scope = p.get("scope") ?? "all";
      const excludeKinds = p.get("excludeKinds");
      const byId = new Map();
      await putPool(candidates, MAX_R2_CONCURRENCY, async (db) => {
        await init(db);
        const res = await searchGraph(db, q, { limit, sort, scope, excludeKinds });
        for (const row of res.items) {
          if (!byId.has(row.id)) byId.set(row.id, row);
        }
      });
      const collected = [...byId.values()].sort((a, b) => (b.created - a.created) || a.id.localeCompare(b.id));
      const result = json({ query: q, items: collected.slice(0, limit), next: null });
      return actor ? result : anonymous(result);
    }
    if (url.searchParams.has("node") && candidates.length > 1) {
      const limit = number(url.searchParams.get("limit") ?? "25", 50);
      const isTwoHop = url.searchParams.get("hops") === "2";
      const maxTotalQueries = 32;
      const budget = { remaining: maxTotalQueries };
      const shardsToQuery = isTwoHop ? candidates.slice(0, 16) : candidates;
      const perShard = isTwoHop ? Math.max(2, Math.floor(maxTotalQueries / shardsToQuery.length)) : 32;
      const byEdge = new Map();
      let anyMore = isTwoHop && candidates.length > shardsToQuery.length;
      await putPool(shardsToQuery, MAX_R2_CONCURRENCY, async (db) => {
        if (isTwoHop && budget.remaining <= 0) {
          anyMore = true;
          return;
        }
        await init(db);
        const res = await read(
          db,
          env.GRAPH_BLOBS,
          url.searchParams,
          viewer,
          request,
          isTwoHop ? { budget, perShard } : null,
        );
        const data = await res.json();
        if (data.next != null || data.truncated) anyMore = true;
        for (const row of data.items ?? []) {
          const edgeKey = isTwoHop ? `${row.firstEdge?.id}:${row.secondEdge?.id}` : row.id;
          if (!byEdge.has(edgeKey)) byEdge.set(edgeKey, row);
        }
      });
      const collected = [...byEdge.values()].sort((a, b) => (b.created - a.created) || (b.seq - a.seq));
      const truncated = anyMore || collected.length > limit;
      const out = isTwoHop
        ? { items: collected.slice(0, limit), next: null, hops: 2, viewer, ...(truncated ? { truncated: true } : {}) }
        : { items: collected.slice(0, limit), next: null, viewer, ...(truncated ? { truncated: true } : {}) };
      const result = json(out);
      return actor ? result : anonymous(result);
    }
    for (const db of candidates) {
      await init(db);
      try {
        const result = await read(db, env.GRAPH_BLOBS, url.searchParams, viewer, request);
        if (candidates.length > 1 && result.status === 200) {
          const clone = result.clone();
          const ct = result.headers.get("content-type") ?? "";
          if (ct.includes("application/json")) {
            const payload = await clone.json().catch(() => null);
            if (payload && Array.isArray(payload.items) && payload.items.length === 0) {
              lastNotFound = result;
              continue;
            }
          }
        }
        return actor || url.searchParams.has("image") ? result : anonymous(result);
      } catch (err) {
        if (err instanceof Problem && err.status === 404 && candidates.length > 1) {
          lastNotFound = json({ error: err.message }, 404);
          continue;
        }
        throw err;
      }
    }
    const fallback = lastNotFound ?? json({ error: "Unknown graph object" }, 404);
    return actor || url.searchParams.has("image") ? fallback : anonymous(fallback);
  } catch (e) {
    if (e instanceof Problem) {
      const hdrs = e.headers ? { ...common, ...e.headers } : common;
      return Response.json({error:e.message}, { status: e.status, headers: hdrs });
    }
    console.error("Public graph storage operation failed",e.name);
    return json({error:"Public graph temporarily unavailable"},503);
  }
}
