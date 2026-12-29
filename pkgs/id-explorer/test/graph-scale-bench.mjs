// M2c Real Scale, Latency, >= 1 GiB Streaming & Sharding Benchmark Suite
// Operator script contract (#3352): strict flag parsing before any temp files or benchmarks.
// Usage:
//   node test/graph-scale-bench.mjs --tiers 1000000,10000000,100000000 --large-mib 1056 --shards 10 --samples 200
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { cpus, tmpdir } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { DatabaseSync } from "node:sqlite";
import { parseArgs } from "node:util";

import {
  adjacencyQuery,
  federatedFeed,
  feedQuery,
  getGraphBlobRange,
  putChunkedPack,
  putLargeGraphBlob,
  queryTwoHop,
  readFeed,
  searchGraph,
} from "../src/graph.mjs";
import {
  DEFAULT_TOMBSTONE_GRACE_MS,
  routeSaves,
  savePath,
  serveSaves,
  sweepSaves,
} from "../src/save-objects.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { catalogDb } from "./catalog-db.mjs";

let values, tiers, largeMiB, shardCount, sampleCount;
try {
  ({ values } = parseArgs({
    options: {
      tiers: { type: "string", default: "1000000,10000000,100000000" },
      "large-mib": { type: "string", default: "1056" },
      shards: { type: "string", default: "10" },
      samples: { type: "string", default: "200" },
      "compact-all": { type: "boolean", default: false },
      "skip-tiers": { type: "boolean", default: false }, // also skips 10x10M sharded run
      "skip-100m": { type: "boolean", default: false },
      "skip-sharded-100m": { type: "boolean", default: false },
      "skip-tiny": { type: "boolean", default: false },
      "skip-media": { type: "boolean", default: false },
      "skip-churn": { type: "boolean", default: false },
      "skip-save": { type: "boolean", default: false },
    },
    strict: true,
    allowPositionals: false,
  }));

  tiers = values.tiers.split(",").map((s) => Number(s.trim()));
  largeMiB = Number(values["large-mib"]);
  shardCount = Number(values.shards);
  sampleCount = Number(values.samples);
  for (const t of tiers) assert(Number.isSafeInteger(t) && t > 0, "Invalid --tiers");
  assert(Number.isSafeInteger(largeMiB) && largeMiB >= 1, "Invalid --large-mib");
  assert(Number.isSafeInteger(shardCount) && shardCount >= 1 && shardCount <= 128, "Invalid --shards");
  assert(Number.isSafeInteger(sampleCount) && sampleCount >= 10 && sampleCount <= 5000, "Invalid --samples");
} catch (err) {
  console.error("Usage error:", err?.message ?? err);
  process.exit(2);
}

const utf8 = new TextEncoder();
const sha256Hex = (b) => createHash("sha256").update(b).digest("hex");

function pcts(arr) {
  if (!arr.length) return { p50: 0, p95: 0, p99: 0 };
  const s = arr.toSorted((a, b) => a - b);
  const at = (q) => Number(s[Math.ceil((q / 100) * s.length) - 1].toFixed(4));
  return { p50: at(50), p95: at(95), p99: at(99) };
}

function makeD1Adapter(sqlite) {
  return {
    prepare(sql) {
      let args = [];
      return {
        sql,
        bind(...v) {
          args = v.map((x) => (x instanceof ArrayBuffer ? new Uint8Array(x) : x));
          return this;
        },
        first() {
          return sqlite.prepare(sql).get(...args) ?? null;
        },
        all() {
          return { results: sqlite.prepare(sql).all(...args) };
        },
        run() {
          const info = sqlite.prepare(sql).run(...args);
          return { meta: { changes: info.changes, last_row_id: info.lastInsertRowid }, results: [] };
        },
      };
    },
    batch(stmts) {
      sqlite.exec("BEGIN");
      try {
        const res = stmts.map((s) => (s.run ? s.run() : { results: sqlite.prepare(s.sql).all(), meta: { changes: 0 } }));
        sqlite.exec("COMMIT");
        return res;
      } catch (e) {
        sqlite.exec("ROLLBACK");
        throw e;
      }
    },
  };
}

function makeDiskR2(dir) {
  mkdirSync(dir, { recursive: true });
  let putOps = 0, getOps = 0, delOps = 0, bytesWritten = 0, bytesRead = 0;
  const meta = new Map();
  const pathOf = (k) => join(dir, createHash("sha256").update(k).digest("hex"));
  return {
    get ops() {
      return { putOps, getOps, delOps, bytesWritten, bytesRead, uniqueObjects: meta.size };
    },
    async put(k, data, opts = {}) {
      putOps++;
      const p = pathOf(k);
      if (opts?.onlyIf?.etagDoesNotMatch === "*" && meta.has(k)) return null;
      let bytes;
      if (data instanceof Uint8Array) bytes = data;
      else if (data instanceof ArrayBuffer) bytes = new Uint8Array(data);
      else bytes = new Uint8Array(await new Response(data).arrayBuffer());
      writeFileSync(p, bytes);
      bytesWritten += bytes.byteLength;
      const shaBuf = createHash("sha256").update(bytes).digest();
      const rec = { size: bytes.byteLength, checksums: { sha256: shaBuf.buffer }, p };
      meta.set(k, rec);
      return { key: k, size: rec.size, checksums: rec.checksums, etag: shaBuf.toString("hex") };
    },
    async get(k, opts) {
      getOps++;
      const rec = meta.get(k);
      if (!rec || !existsSync(rec.p)) return null;
      const full = new Uint8Array(await readFile(rec.p));
      const slice = opts?.range
        ? full.subarray(opts.range.offset, opts.range.offset + opts.range.length)
        : full;
      bytesRead += slice.byteLength;
      return {
        size: rec.size,
        checksums: rec.checksums,
        body: new ReadableStream({
          start(c) {
            if (slice.byteLength) c.enqueue(slice);
            c.close();
          },
        }),
        async arrayBuffer() {
          return slice.slice().buffer;
        },
      };
    },
    async delete(k) {
      delOps++;
      const rec = meta.get(k);
      if (rec) {
        rmSync(rec.p, { force: true });
        meta.delete(k);
      }
    },
  };
}

// 1. Mixed graph fixture:
// - Full schema (1M / 10M): 64-hex content IDs, full JSON body, all 12+ secondary indexes (+ FTS5 at 1M).
// - Compact tight-encoded S3.2 schema (100M single-shard & 10x10M shards): compact IDs + <=4 core covering indexes.
async function populateMixedTier(file, rowCount, { withFts = false, compact = false, hubEdges = 50000 } = {}) {
  const sqlite = new DatabaseSync(file);
  sqlite.exec(`PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA temp_store=${rowCount >= 10_000_000 ? "FILE" : "MEMORY"}; PRAGMA cache_size=-131072`);
  const db = makeD1Adapter(sqlite);
  let indexes = [];
  if (compact) {
    // S3.2/S3.3 tight-encoding schema: omit live TEXT UNIQUE autoindexes during bulk load; build <=4 covering indexes post-load.
    sqlite.exec(`
      CREATE TABLE IF NOT EXISTS objects(seq INTEGER PRIMARY KEY, id TEXT NOT NULL, body TEXT NOT NULL, hash TEXT, src TEXT, dst TEXT, symmetric INTEGER, subject TEXT, actor TEXT NOT NULL, created INTEGER NOT NULL);
      CREATE TABLE IF NOT EXISTS blobs(hash TEXT PRIMARY KEY, size INTEGER NOT NULL, data BLOB);
      CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY, room TEXT NOT NULL, id TEXT NOT NULL, actor TEXT NOT NULL, created INTEGER NOT NULL, reply TEXT);
      CREATE TABLE IF NOT EXISTS post_context(seq INTEGER PRIMARY KEY, target TEXT, category TEXT, quote_id TEXT, image TEXT, preview TEXT);
      CREATE TABLE IF NOT EXISTS publication_actions(seq INTEGER PRIMARY KEY,id TEXT UNIQUE NOT NULL,verb TEXT NOT NULL,body TEXT NOT NULL,edge TEXT UNIQUE NOT NULL);
      CREATE TABLE IF NOT EXISTS members(root TEXT, member TEXT, PRIMARY KEY(root,member)) WITHOUT ROWID;
    `);
    indexes = [
      { name: "objects_id", sql: "CREATE UNIQUE INDEX IF NOT EXISTS objects_id ON objects(id)" },
      { name: "timeline", sql: "CREATE INDEX IF NOT EXISTS timeline ON events(room,seq)" },
      { name: "event_actor", sql: "CREATE INDEX IF NOT EXISTS event_actor ON events(actor,seq)" },
      { name: "outgoing", sql: "CREATE INDEX IF NOT EXISTS outgoing ON objects(src,seq) WHERE src IS NOT NULL" },
      { name: "by_target", sql: "CREATE INDEX IF NOT EXISTS by_target ON post_context(target,seq) WHERE target IS NOT NULL" },
    ];
  } else {
    await readFeed(db, new URLSearchParams("feed=recent"));
    const triggers = sqlite.prepare("SELECT name FROM sqlite_schema WHERE type='trigger' AND sql IS NOT NULL").all();
    for (const { name } of triggers) sqlite.exec(`DROP TRIGGER IF EXISTS "${name}"`);
    indexes = sqlite.prepare("SELECT name,sql FROM sqlite_schema WHERE type='index' AND tbl_name IN ('events','objects','post_context','blobs') AND sql IS NOT NULL").all();
    for (const { name } of indexes) sqlite.exec(`DROP INDEX IF EXISTS "${name}"`);
  }

  const tLoadStart = performance.now();
  const chunk = 500000;
  const idExpr = compact ? "'g:'||n" : "'content/raw-blake3-256.'||printf('%064x', n)";
  const hubNode = compact ? "g:1" : "content/raw-blake3-256." + String(1).padStart(64, "0");

  const stmtObj = compact
    ? sqlite.prepare(`WITH RECURSIVE s(n) AS (VALUES(?) UNION ALL SELECT n+1 FROM s WHERE n<?)
        INSERT INTO objects(seq,id,body,hash,src,dst,symmetric,subject,actor,created)
        SELECT n, 'g:'||n,
          CASE WHEN n%10 IN (6,7) THEN '{"kind":"link"}' ELSE '{"kind":"file","size":64}' END,
          CASE WHEN n%20 IN (0,1,2) THEN 'h:'||(999000+(n%500)) ELSE NULL END,
          CASE WHEN n%10=6 THEN 'g:'||(1+(n%1000)) WHEN n%10=7 THEN 'g:'||(1+(n%5)) ELSE NULL END,
          CASE WHEN n%10=6 THEN 'g:'||(1+((n+1)%1000)) WHEN n%10=7 THEN 'g:'||(1+(n%1000)) ELSE NULL END,
          0, NULL, CAST(n%997 AS TEXT), 1700000000000+n FROM s`)
    : sqlite.prepare(`WITH RECURSIVE s(n) AS (VALUES(?) UNION ALL SELECT n+1 FROM s WHERE n<?)
        INSERT INTO objects(seq,id,body,hash,src,dst,symmetric,subject,actor,created)
        SELECT n, ${idExpr},
          CASE
            WHEN n%10=6 THEN '{"kind":"link","from":"content/raw-blake3-256.'||printf('%064x', 1+(n%1000))||'","to":"content/raw-blake3-256.'||printf('%064x', 1+((n+1)%1000))||'","relation":"cycle","note":""}'
            WHEN n%10=7 THEN '{"kind":"link","from":"content/raw-blake3-256.'||printf('%064x', 1+(n%5))||'","to":"content/raw-blake3-256.'||printf('%064x', 1+(n%10000))||'","relation":"hub","note":""}'
            ELSE '{"kind":"file","format":"text","size":64,"label":"item-'||n||'","sources":[]}'
          END,
          CASE WHEN n%20 IN (0,1,2) THEN 'content/raw-blake3-256.'||printf('%064x', 999000+(n%500)) ELSE 'content/raw-blake3-256.'||printf('%064x', n) END,
          CASE WHEN n%10=6 THEN 'content/raw-blake3-256.'||printf('%064x', 1+(n%1000)) WHEN n%10=7 THEN 'content/raw-blake3-256.'||printf('%064x', 1+(n%5)) ELSE NULL END,
          CASE WHEN n%10=6 THEN 'content/raw-blake3-256.'||printf('%064x', 1+((n+1)%1000)) WHEN n%10=7 THEN 'content/raw-blake3-256.'||printf('%064x', 1+(n%10000)) ELSE NULL END,
          CASE WHEN n%20=6 THEN 1 ELSE 0 END,
          NULL, 'u-'||printf('%064x', n%997), 1700000000000+n FROM s`);

  const stmtEvt = compact
    ? sqlite.prepare(`WITH RECURSIVE s(n) AS (VALUES(?) UNION ALL SELECT n+1 FROM s WHERE n<?)
        INSERT INTO events(seq,room,id,actor,created)
        SELECT n, CASE WHEN n%20=19 THEN 'maps' WHEN n%2=0 THEN 'forum' ELSE 'chat' END, 'g:'||n, CAST(n%997 AS TEXT), 1700000000000+n FROM s`)
    : sqlite.prepare(`WITH RECURSIVE s(n) AS (VALUES(?) UNION ALL SELECT n+1 FROM s WHERE n<?)
        INSERT INTO events(seq,room,id,actor,created)
        SELECT n, CASE WHEN n%20=19 THEN 'maps' WHEN n%2=0 THEN 'forum' ELSE 'chat' END, ${idExpr}, 'u-'||printf('%064x', n%997), 1700000000000+n FROM s`);

  for (let start = 1; start <= rowCount; start += chunk) {
    const end = Math.min(rowCount, start + chunk - 1);
    sqlite.exec("BEGIN");
    stmtObj.run(start, end);
    stmtEvt.run(start, end);
    sqlite.exec("COMMIT");
  }

  // Ensure a 50k-degree hub on hubNode.
  const extraHub = Math.min(hubEdges, Math.floor(rowCount / 10));
  sqlite.exec("BEGIN");
  const insHub = sqlite.prepare(`INSERT OR IGNORE INTO objects(seq,id,body,hash,src,dst,symmetric,subject,actor,created) VALUES(?,?,?,?,?,?,?,?,?,?)`);
  for (let h = 1; h <= extraHub; h++) {
    const seq = rowCount + h;
    const idStr = compact ? "g:" + seq : "content/raw-blake3-256." + seq.toString(16).padStart(64, "0");
    const dst = compact ? "g:" + ((h % 1000) + 2) : "content/raw-blake3-256." + ((h % 1000) + 2).toString(16).padStart(64, "0");
    insHub.run(
      seq, idStr, JSON.stringify({ kind: "link", from: hubNode, to: dst, relation: "hub-edge", note: "" }),
      null, hubNode, dst, 0, null, compact ? "1" : "u-" + "1".padStart(64, "0"), 1700000000000 + seq,
    );
  }
  sqlite.exec("COMMIT");

  const loadMs = performance.now() - tLoadStart;
  const tIdxStart = performance.now();
  for (const { sql } of indexes) sqlite.exec(sql);
  sqlite.exec(`INSERT INTO post_context(seq,target,category,preview)
    SELECT seq,'id:weekly',CASE WHEN room='maps' THEN 'maps' ELSE 'tips' END,
      CASE WHEN room='maps' THEN 'quantum maps beacon '||seq ELSE 'quantum telemetry forum '||seq END
    FROM events WHERE seq%20=0 OR room='maps'`);
  if (withFts) {
    sqlite.exec(`INSERT INTO objects_fts(rowid,oid,room_tok,body,preview)
      SELECT o.seq, o.id,
        COALESCE('r' || replace(replace(replace(e.room, 'z', 'zz'), '_', 'z0'), '-', 'z1'), ''),
        o.body, COALESCE(c.preview,'')
      FROM objects o
      LEFT JOIN events e ON e.seq=o.seq
      LEFT JOIN post_context c ON c.seq=o.seq`);
  }
  const indexMs = performance.now() - tIdxStart;
  const totalMs = loadMs + indexMs;
  const fileBytes = statSync(file).size;
  return { sqlite, db, loadMs, indexMs, totalMs, fileBytes, hubNode };
}

async function measureQueries(sqlite, db, rowCount, hubNode, samples, { withFts = false, compact = false } = {}) {
  const feedLat = {};
  const computeUs = [];
  const actorId = compact ? "0" : "u-" + (0).toString(16).padStart(64, "0");
  for (const [feed, actor] of [
    ["recent", null],
    ["forum", null],
    ["mine", actorId],
    ["target", null],
  ]) {
    const times = [];
    for (let i = 0; i < samples; i++) {
      const cursor = Math.max(2, rowCount - ((i * 7919) % Math.max(100, rowCount - 10)));
      const p = new URLSearchParams({ feed, before: String(cursor), limit: "25" });
      if (feed === "target") p.set("target", "id:weekly");
      const tC = performance.now();
      const { sql, args } = feedQuery(p, actor);
      computeUs.push((performance.now() - tC) * 1000);
      if (i === 0) {
        const plan = sqlite.prepare("EXPLAIN QUERY PLAN " + sql).all(...args).map((r) => r.detail).join(" | ");
        assert(!/\bSCAN (events|objects|post_context|e|o|c)\b/.test(plan) && !/AUTOMATIC/.test(plan),
          "Unexpected full SCAN or AUTOMATIC index in " + feed + ": " + plan);
      }
      const t0 = performance.now();
      sqlite.prepare(sql).all(...args);
      times.push(performance.now() - t0);
    }
    feedLat[feed] = pcts(times);
  }

  let adjStats = null, twoHopStats = null;
  if (!compact) {
    const adjTimes = [];
    const adjStmt = sqlite.prepare(adjacencyQuery("out", true));
    for (let i = 0; i < samples; i++) {
      const before = rowCount + 50000 - i * 17;
      const t0 = performance.now();
      adjStmt.all(hubNode, before, 26);
      adjTimes.push(performance.now() - t0);
    }
    adjStats = pcts(adjTimes);

    const twoHopTimes = [];
    for (let i = 0; i < Math.min(samples, 50); i++) {
      const t0 = performance.now();
      await queryTwoHop(db, hubNode, { direction: "out", activity: true, limit: 25 });
      twoHopTimes.push(performance.now() - t0);
    }
    twoHopStats = pcts(twoHopTimes);
  } else {
    const outStmt = sqlite.prepare("SELECT seq,dst FROM objects INDEXED BY outgoing WHERE src=? AND seq<? ORDER BY seq DESC LIMIT 26");
    const adjTimes = [];
    for (let i = 0; i < samples; i++) {
      const t0 = performance.now();
      outStmt.all(hubNode, rowCount + 50000 - i * 17);
      adjTimes.push(performance.now() - t0);
    }
    adjStats = pcts(adjTimes);
  }

  let ftsStats = null, ftsRecentStats = null, likeStats = null;
  if (withFts) {
    const ftsTimes = [];
    for (let i = 0; i < Math.min(samples, 20); i++) {
      const t0 = performance.now();
      const res = await searchGraph(db, "quantum", { room: "maps", limit: 20 });
      ftsTimes.push(performance.now() - t0);
      assert.equal(res.items.length, 20);
      assert.ok(res.next != null && !String(res.next).startsWith("like:"),
        `Expected real FTS5 cursor (non-like:), got ${res.next}`);
    }
    const ftsRecentTimes = [];
    let recentCursor = null;
    for (let i = 0; i < Math.min(samples, 20); i++) {
      const t0 = performance.now();
      const res = await searchGraph(db, "quantum", { room: "maps", limit: 20, sort: "recent", cursor: recentCursor });
      ftsRecentTimes.push(performance.now() - t0);
      assert.equal(res.items.length, 20);
      assert.ok(res.next != null && String(res.next).startsWith("recent:"),
        `Expected FTS5 recent: cursor, got ${res.next}`);
      recentCursor = i % 4 === 3 ? null : res.next;
    }
    const likeTimes = [];
    for (let i = 0; i < 5; i++) {
      const t0 = performance.now();
      const res = await searchGraph(db, "beacon", { room: "maps", limit: 10, forceLike: true });
      likeTimes.push(performance.now() - t0);
      assert.ok(res.items.length > 0);
      assert.ok(res.next == null || String(res.next).startsWith("like:"));
    }
    ftsStats = pcts(ftsTimes);
    ftsRecentStats = pcts(ftsRecentTimes);
    likeStats = pcts(likeTimes);
  }

  return {
    local_compute_us: pcts(computeUs),
    feeds_ms: feedLat,
    hub_1hop_ms: adjStats,
    hub_2hop_ms: twoHopStats,
    fts5_room_search_ms: ftsStats,
    fts5_room_recent_ms: ftsRecentStats,
    like_fallback_ms: likeStats,
  };
}

const rootTemp = mkdtempSync(join(tmpdir(), "m2c-bench-"));
const report = {
  timestamp: new Date().toISOString(),
  node: process.version,
  cpu: cpus()[0]?.model ?? "unknown",
  cpuCores: cpus().length,
  scope: "Local Node 22 node:sqlite + disk-backed R2 stream + in-memory DO SQLite. Strictly separates local compute/SQLite from Cloudflare WAN RTT.",
  tierBenchmarks: [],
  sharded10x10M: null,
  tinyBatchScaling: [],
  largeMediaStreaming: [],
  saveObjectsLargeStreaming: null,
  saveObjectsChurn65536: null,
};

try {
  // 1. Single-shard 1M -> 10M -> 100M
  if (!values["skip-tiers"]) for (const rowCount of tiers) {
    if (rowCount >= 100_000_000 && values["skip-100m"]) continue;
    const tierDir = join(rootTemp, "tier-" + rowCount);
    mkdirSync(tierDir, { recursive: true });
    const dbPath = join(tierDir, "graph.sqlite");
    const compact = values["compact-all"] || rowCount >= 100_000_000;
    const withFts = !compact && rowCount <= 1_000_000;
    const { sqlite, db, loadMs, indexMs, totalMs, fileBytes, hubNode } = await populateMixedTier(dbPath, rowCount, { withFts, compact });
    try {
      const queries = await measureQueries(sqlite, db, rowCount, hubNode, sampleCount, { withFts, compact });
      const countObj = sqlite.prepare("SELECT count(*) n FROM objects").get().n;
      assert.ok(countObj >= rowCount);
      report.tierBenchmarks.push({
        rows: rowCount,
        schemaMode: compact ? "compact-s3.2" : (withFts ? "full-fts5" : "full-no-fts"),
        totalObjectRows: countObj,
        fileBytes,
        fileGiB: Number((fileBytes / (1024 ** 3)).toFixed(3)),
        bytesPerRow: Number((fileBytes / countObj).toFixed(1)),
        exceedsCloudflareD1Cap10GB: fileBytes > 10 * 1000 * 1000 * 1000,
        loadMs: Number(loadMs.toFixed(1)),
        indexMs: Number(indexMs.toFixed(1)),
        totalBuildMs: Number(totalMs.toFixed(1)),
        rowsPerSec: Math.round((countObj * 1000) / totalMs),
        queries,
      });
      console.error(`[M2c-B1/B2] Tier ${rowCount} (${compact ? "compact" : "full"}): ${(fileBytes / (1024 ** 3)).toFixed(3)} GiB, ${Math.round((countObj * 1000) / totalMs)} rows/s`);
    } finally {
      sqlite.close();
      rmSync(tierDir, { recursive: true, force: true });
    }
  }

  // 2. Horizontal GRAPH_SHARDS 10 x 10M (100M total across 10 shards) k-way merge benchmark
  if (!values["skip-tiers"] && !values["skip-sharded-100m"] && tiers.includes(10_000_000)) {
    const shardedDir = join(rootTemp, "shards-10x10M");
    mkdirSync(shardedDir, { recursive: true });
    const envShards = {};
    const shardList = [];
    const openSqlites = [];
    let totalBytes = 0;
    let totalBuildMs = 0;
    try {
      const perShardRows = 10_000_000;
      for (let s = 0; s < shardCount; s++) {
        const fp = join(shardedDir, `shard-${s}.sqlite`);
        const { sqlite, db, totalMs, fileBytes } = await populateMixedTier(fp, perShardRows, {
          withFts: false, compact: true, hubEdges: 1000,
        });
        openSqlites.push(sqlite);
        totalBytes += fileBytes;
        totalBuildMs += totalMs;
        const binding = s === 0 ? "GRAPH" : "GRAPH_SHARD_" + s;
        envShards[binding] = db;
        shardList.push({ id: "s" + s, binding, epoch: 1, state: "active", preindexed: true });
      }
      envShards.GRAPH_SHARDS = JSON.stringify({ epoch: 1, shards: shardList });

      const mergeTimes = [];
      let cursor = null;
      for (let p = 0; p < Math.min(sampleCount, 40); p++) {
        const sp = new URLSearchParams({ feed: "recent", limit: "25" });
        if (cursor) sp.set("cursor", cursor);
        const t0 = performance.now();
        const res = await federatedFeed(envShards, sp, null);
        mergeTimes.push(performance.now() - t0);
        assert.equal(res.items.length, 25);
        cursor = res.next;
      }
      const roomTimes = [];
      for (let p = 0; p < Math.min(sampleCount, 100); p++) {
        const sp = new URLSearchParams({ feed: "room", room: "forum", limit: "25" });
        const t0 = performance.now();
        const res = await federatedFeed(envShards, sp, null);
        roomTimes.push(performance.now() - t0);
        assert.equal(res.items.length, 25);
      }
      report.sharded10x10M = {
        shards: shardCount,
        rowsPerShard: perShardRows,
        totalRows: shardCount * perShardRows,
        totalBytes,
        avgShardGiB: Number(((totalBytes / shardCount) / (1024 ** 3)).toFixed(3)),
        allShardsFitUnder10GB: (totalBytes / shardCount) < 10 * 1000 * 1000 * 1000,
        sequentialBuildTotalMs: Number(totalBuildMs.toFixed(1)),
        crossShardRecentMergeMs: pcts(mergeTimes),
        singleShardRoomFeedMs: pcts(roomTimes),
      };
      console.error(`[M2c-B2] 10x10M GRAPH_SHARDS merge p95=${report.sharded10x10M.crossShardRecentMergeMs.p95}ms, room p95=${report.sharded10x10M.singleShardRoomFeedMs.p95}ms`);
    } finally {
      for (const s of openSqlites) s.close();
      rmSync(shardedDir, { recursive: true, force: true });
    }
  }

  // 3. Tiny-object batch chunk sizing via putChunkedPack (250 vs 1,000 vs 10,000)
  if (!values["skip-tiny"]) for (const count of [250, 1000, 10000]) {
    const sq = new DatabaseSync(":memory:");
    const db = makeD1Adapter(sq);
    const r2 = makeDiskR2(join(rootTemp, "tiny-" + count));
    const objs = new Map();
    const blobs = new Map();
    for (let i = 0; i < count; i++) {
      const b = utf8.encode("tiny-" + (i % Math.max(1, Math.floor(count * 0.85))));
      const h = digest(b);
      blobs.set(h, b);
      const f = { kind: "file", format: "text", label: "obj-" + i, size: b.length, hash: h, sources: [] };
      objs.set(descriptor(f), f);
    }
    const t0 = performance.now();
    const res = await putChunkedPack(db, r2, { objects: objs, blobs }, { batchChunkSize: 80 });
    const ms = performance.now() - t0;
    report.tinyBatchScaling.push({
      objects: count,
      uniqueBlobs: res.uniqueBlobs,
      batches: res.batchCount,
      elapsedMs: Number(ms.toFixed(2)),
      objectsPerSec: Math.round((count * 1000) / ms),
    });
    sq.close();
    rmSync(join(rootTemp, "tiny-" + count), { recursive: true, force: true });
  }

  // 4A. >= 1 GiB Public Graph R2 streaming (256 KiB chunks, per-chunk BLAKE3 verify) + 40B & 64KiB Range 206
  if (!values["skip-media"]) {
    const mediaDir = join(rootTemp, "large-media");
    mkdirSync(mediaDir, { recursive: true });
    const sq = new DatabaseSync(join(mediaDir, "media.sqlite"));
    const db = makeD1Adapter(sq);
    const r2 = makeDiskR2(join(mediaDir, "r2"));
    const chunkBytes = 256 * 1024;
    const totalBytes = largeMiB * 1024 * 1024;
    const totalChunks = Math.ceil(totalBytes / chunkBytes);

    async function* generateLarge() {
      for (let i = 0; i < totalChunks; i++) {
        const len = Math.min(chunkBytes, totalBytes - i * chunkBytes);
        const buf = new Uint8Array(len);
        buf[0] = i & 255;
        buf[len - 1] = (i * 7) & 255;
        if (len >= 64) buf[32] = (i >> 8) & 255;
        yield buf;
      }
    }

    const rssBefore = process.resourceUsage().maxRSS;
    const tW = performance.now();
    const put = await putLargeGraphBlob(db, r2, generateLarge(), {
      chunkBytes,
      multipart: false,
      merkle: largeMiB >= 64,
      maxConcurrency: 4,
    });
    const writeMs = performance.now() - tW;
    const rssAfterWrite = process.resourceUsage().maxRSS;

    const tR = performance.now();
    let streamed = 0;
    const { stream } = await getGraphBlobRange(db, r2, put.id);
    const reader = stream.getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      streamed += value.byteLength;
    }
    const readMs = performance.now() - tR;
    assert.equal(streamed, totalBytes);

    const range40Ms = [], range64kMs = [];
    for (let i = 0; i < 16; i++) {
      const start = Math.floor((i * (totalBytes - 40)) / 16);
      const t0 = performance.now();
      const r = await getGraphBlobRange(db, r2, put.id, { rangeHeader: `bytes=${start}-${start + 39}` });
      const rd = r.stream.getReader();
      let got = 0;
      for (;;) { const { done, value } = await rd.read(); if (done) break; got += value.byteLength; }
      range40Ms.push(performance.now() - t0);
      assert.equal(got, 40);
    }
    for (let i = 0; i < 16; i++) {
      const start = Math.floor((i * (totalBytes - 65536)) / 16);
      const t0 = performance.now();
      const r = await getGraphBlobRange(db, r2, put.id, { rangeHeader: `bytes=${start}-${start + 65535}` });
      const rd = r.stream.getReader();
      let got = 0;
      for (;;) { const { done, value } = await rd.read(); if (done) break; got += value.byteLength; }
      range64kMs.push(performance.now() - t0);
      assert.equal(got, 65536);
    }

    report.largeMediaStreaming.push({
      totalBytes,
      totalMiB: largeMiB,
      chunkBytes,
      chunkCount: put.chunkCount,
      writeMs: Number(writeMs.toFixed(1)),
      writeMiBps: Number(((totalBytes / (1024 * 1024)) / (writeMs / 1000)).toFixed(2)),
      readMs: Number(readMs.toFixed(1)),
      readMiBps: Number(((totalBytes / (1024 * 1024)) / (readMs / 1000)).toFixed(2)),
      range40B_ms: pcts(range40Ms),
      range64KiB_ms: pcts(range64kMs),
      r2Ops: r2.ops,
      rssBeforeKiB: rssBefore,
      rssAfterWriteKiB: rssAfterWrite,
      rssPeakKiB: process.resourceUsage().maxRSS,
      rssDeltaMiB: Number(((process.resourceUsage().maxRSS - rssBefore) / 1024).toFixed(2)),
    });
    console.error(`[M2c-B4 graph BLAKE3] ${largeMiB} MiB: write=${report.largeMediaStreaming[0].writeMiBps} MiB/s, read=${report.largeMediaStreaming[0].readMiBps} MiB/s, rssDelta=${report.largeMediaStreaming[0].rssDeltaMiB} MiB`);
    sq.close();
    rmSync(mediaDir, { recursive: true, force: true });
  }

  // 4B + 5. save-objects.mjs >= 1 GiB (WebCrypto SHA-256) chunked upload + 206 Range + 65,536 tombstone churn & compaction
  if (!values["skip-save"] || !values["skip-churn"]) {
    const id = "u-" + "b".repeat(64);
    const storage = catalogDb();
    let marker = null, alarm = null;
    Object.assign(storage, {
      put: async (_k, v) => { marker = v; },
      get: async () => marker,
      getAlarm: async () => alarm,
      setAlarm: async (t) => { alarm = t; },
      deleteAlarm: async () => { alarm = null; },
    });
    const r2 = makeDiskR2(join(rootTemp, "saves-r2"));
    const state = { id: "private-saves-v1-" + id, storage };
    // One object stands in for the owner's saves, as for owners placed before
    // sharding (#27758), so record that placement before the first request.
    storage.sql.exec("CREATE TABLE IF NOT EXISTS save_placement (slot INTEGER PRIMARY KEY, mode TEXT NOT NULL)");
    storage.sql.exec("INSERT OR REPLACE INTO save_placement VALUES(1,'legacy')");
    const store = {
      idFromName: (n) => n,
      get: () => ({ fetch: (u, init) => serveSaves(state, store, new Request(u, { ...init, duplex: "half" }), r2) }),
    };
    const sendSave = (cmd, body = null) => routeSaves(new Request("https://id.test" + savePath, {
      method: "POST",
      body,
      headers: {
        origin: "https://id.test",
        "content-type": "application/octet-stream",
        "content-length": String(body ? body.byteLength : 0),
        "x-id-save": encodeURIComponent(JSON.stringify({ owner: id, kind: "flight", ...cmd })),
      },
    }), store, { id, guest: false });

    if (!values["skip-media"]) {
      const partSize = 4 * 1024 * 1024;
      const totalBytes = largeMiB * 1024 * 1024;
      const numParts = Math.ceil(totalBytes / partSize);
      const reusablePart = new Uint8Array(partSize);
      reusablePart[0] = 77;
      const partSha = sha256Hex(reusablePart);
      const tSw = performance.now();
      const sInit = await (await sendSave({
        op: "upload_init", name: "large-flight-1g", base: null, totalSize: totalBytes, chunkBytes: partSize, hash: partSha,
      })).json();
      for (let i = 0; i < numParts; i++) {
        const len = Math.min(partSize, totalBytes - i * partSize);
        const slice = len === partSize ? reusablePart : reusablePart.subarray(0, len);
        const h = len === partSize ? partSha : sha256Hex(slice);
        const r = await sendSave({ op: "upload_part", uploadId: sInit.uploadId, idx: i, hash: h }, slice);
        assert.equal(r.status, 200);
      }
      const sCommit = await (await sendSave({
        op: "upload_commit", uploadId: sInit.uploadId, name: "large-flight-1g", base: null,
      })).json();
      const saveWriteMs = performance.now() - tSw;
      assert.equal(sCommit.item.size, totalBytes);

      const saveRangeMs = [];
      for (let i = 0; i < 16; i++) {
        const start = Math.floor((i * (totalBytes - 40)) / 16);
        const t0 = performance.now();
        const rr = await sendSave({ op: "read", name: "large-flight-1g", rev: sCommit.item.rev, range: `bytes=${start}-${start + 39}` });
        assert.equal(rr.status, 206);
        assert.equal((await rr.arrayBuffer()).byteLength, 40);
        saveRangeMs.push(performance.now() - t0);
      }
      report.saveObjectsLargeStreaming = {
        totalBytes,
        totalMiB: largeMiB,
        chunkBytes: partSize,
        parts: numParts,
        writeMs: Number(saveWriteMs.toFixed(1)),
        writeMiBps: Number(((totalBytes / (1024 * 1024)) / (saveWriteMs / 1000)).toFixed(2)),
        range40B_ms: pcts(saveRangeMs),
      };
      console.error(`[M2c-B4 save-objects SHA-256] ${largeMiB} MiB: write=${report.saveObjectsLargeStreaming.writeMiBps} MiB/s`);
    }

    if (!values["skip-churn"]) {
      if (values["skip-media"]) {
        await sendSave({ op: "quota" });
        await storage.put("private-save-tenant", true);
      }
      const sql = storage.sql;
      const agedTs = Date.now() - DEFAULT_TOMBSTONE_GRACE_MS - 60_000;
      const tSeed = performance.now();
      let metaBytes = 0;
      const rowsSql = [];
      const emptySha = sha256Hex(new Uint8Array());
      for (let i = 0; i < 65536; i++) {
        const nm = "churn/" + i;
        metaBytes += 256 + nm.length;
        rowsSql.push(`('app','${nm}','00000000-0000-4000-9000-${String(i).padStart(12, "0")}',NULL,'${emptySha}',0,${agedTs},1)`);
      }
      for (let i = 0; i < rowsSql.length; i += 1000) {
        storage.transactionSync(() => {
          sql.exec(`INSERT INTO save_heads(kind,name,rev,prior,hash,size,updated,deleted) VALUES ${rowsSql.slice(i, i + 1000).join(",")}`);
        });
      }
      sql.exec("UPDATE save_usage SET names = names + 65536, bytes = bytes + ?", metaBytes);
      const seedMs = performance.now() - tSeed;

      // Each alarm reclaims a bounded batch (#27758). Report the whole drain
      // and the slowest single sweep, which is what one alarm must fit.
      const tCompact = performance.now();
      let sweeps = 0, maxSweepMs = 0;
      while (sql.exec("SELECT count(*) AS n FROM save_heads WHERE deleted=1").toArray()[0].n > 0 && sweeps < 64) {
        const tSweep = performance.now();
        await sweepSaves(state, r2, Date.now());
        maxSweepMs = Math.max(maxSweepMs, performance.now() - tSweep);
        sweeps++;
      }
      const compactMs = performance.now() - tCompact;

      const afterQuota = await (await sendSave({ op: "quota" })).json();
      assert.equal(afterQuota.quota.tombstones, 0);
      assert.equal(afterQuota.quota.names, values["skip-media"] ? 0 : 1);
      report.saveObjectsChurn65536 = {
        tombstonesSeeded: 65536,
        seedMs: Number(seedMs.toFixed(1)),
        compactMs: Number(compactMs.toFixed(1)),
        sweeps,
        maxSweepMs: Number(maxSweepMs.toFixed(1)),
        reclaimedNames: 65536,
        postCompactNames: afterQuota.quota.names,
        postCompactBytes: afterQuota.quota.bytes,
        postCompactChunkedBytes: afterQuota.quota.chunkedBytes,
      };
      console.error(`[M2c-B5] 65,536 tombstones compacted in ${report.saveObjectsChurn65536.compactMs}ms over ${sweeps} sweeps, slowest ${report.saveObjectsChurn65536.maxSweepMs}ms`);
    }
    storage.close();
  }
} finally {
  rmSync(rootTemp, { recursive: true, force: true });
}

report.maxRssKiB = process.resourceUsage().maxRSS;
console.log(JSON.stringify(report, null, 2));
