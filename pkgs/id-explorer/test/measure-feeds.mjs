// Node 22/24, after npm install. For a 100M-key sequential or sharded run:
// node test/measure-feeds.mjs --rows 100000000 --shard-size 1000000
// Operator script contract (#3352): strict flag validation before any SQLite or temp dir creation.
// Measure indexed feed reads on consecutive, independently materialized SQLite
// ranges. Only one file is resident at a time. Strictly separates local compute
// (query build + projection) from SQLite execution and excludes network RTT.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { parseArgs } from "node:util";
import { feedQuery, readFeed } from "../src/graph.mjs";

let values, rows, size, explicitShards;
try {
  ({ values } = parseArgs({
    options: {
      rows: { type: "string", default: "100000" },
      "shard-size": { type: "string", default: "25000" },
      shards: { type: "string", default: "0" },
      mixed: { type: "boolean", default: false },
    },
    strict: true,
    allowPositionals: false,
  }));
  rows = Number(values.rows);
  size = Number(values["shard-size"]);
  explicitShards = Number(values.shards);
  for (const n of [rows, size]) assert(Number.isSafeInteger(n) && n > 0, "Expected positive integers for --rows and --shard-size");
  assert(Number.isSafeInteger(explicitShards) && explicitShards >= 0, "Expected non-negative integer for --shards");
} catch (err) {
  console.error("Usage error:", err?.message ?? err);
  process.exit(2);
}

// Exercise the Worker's own schema initializer, including every event index.
async function populate(db, first, last, mixed) {
  db.exec("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-262144");
  const adapter = {
    prepare: sql => ({ sql, bind: (...args) => ({ all: () => ({ results: db.prepare(sql).all(...args) }) }) }),
    batch: statements => db.exec(statements.map(s => s.sql).join(";")),
  };
  await readFeed(adapter, new URLSearchParams("feed=recent"));
  // Bulk build secondary indexes after loading. Keep the UNIQUE constraint.
  const triggers = db.prepare("SELECT name FROM sqlite_schema WHERE type='trigger' AND sql IS NOT NULL").all();
  for (const { name } of triggers) db.exec(`DROP TRIGGER IF EXISTS "${name}"`);
  const indexes = db.prepare("SELECT name,sql FROM sqlite_schema WHERE type='index' AND tbl_name IN ('events','post_context','objects') AND sql IS NOT NULL").all();
  for (const { name } of indexes) db.exec(`DROP INDEX "${name}"`);
  // Compact synthetic IDs and actor names, plus optional mixed tiny objects & previews.
  const result = db.prepare(`WITH RECURSIVE series(n) AS (
      VALUES(CAST(? AS INTEGER)) UNION ALL SELECT n+1 FROM series WHERE n<?)
    INSERT INTO events(seq,room,id,actor,created)
    SELECT n,CASE n%2 WHEN 0 THEN 'forum' ELSE 'chat' END,n,n%997,n FROM series`).run(first, last);
  assert.equal(result.changes, last - first + 1);
  if (mixed) {
    db.prepare(`WITH RECURSIVE series(n) AS (
        VALUES(CAST(? AS INTEGER)) UNION ALL SELECT n+1 FROM series WHERE n<?)
      INSERT INTO objects(seq,id,body,hash,src,dst,symmetric,subject,actor,created)
      SELECT n,CAST(n AS TEXT),'{"kind":"file","format":"text","size":32,"label":"tiny","sources":[]}',
        CASE WHEN n%7=0 THEN 'h-'||(n%1000) ELSE NULL END,
        CASE WHEN n%3=0 THEN CAST((n-1) AS TEXT) ELSE NULL END,
        CASE WHEN n%3=0 THEN CAST((n%100) AS TEXT) ELSE NULL END,
        CASE WHEN n%10=0 THEN 1 ELSE 0 END,
        NULL,CAST(n%997 AS TEXT),n FROM series`).run(first, last);
  }
  for (const { sql } of indexes) db.exec(sql);
  db.exec(`INSERT INTO post_context(seq,target,category,preview)
    SELECT seq,'id:weekly',CASE seq%3 WHEN 0 THEN 'tips' ELSE 'maps' END,'preview-'||seq FROM events WHERE actor='0'`);
}

const samples = new Map();
const computeUs = [];
function measure(db, range) {
  const { first, last } = range;
  const cursor = first + Math.floor((last - first) / 2);
  for (const [feed, stride, index] of [
    ["recent", 1, "INTEGER PRIMARY KEY"],
    ["forum", 2, "timeline"],
    ["mine", 997, "event_actor"],
    ["target", 997, "by_target"],
  ]) {
    for (const direction of ["before", "after"]) {
      const p = new URLSearchParams({ feed, [direction]: String(cursor), limit: "25" });
      if (feed === "target") p.set("target", "id:weekly");
      const tComp = performance.now();
      const { sql, args, limit } = feedQuery(p, "0", range);
      computeUs.push((performance.now() - tComp) * 1000);
      const plan = db.prepare("EXPLAIN QUERY PLAN " + sql).all(...args).map(row => row.detail);
      assert(plan.some(line => /^SEARCH (events|post_context) /.test(line) &&
        line.includes(index) && /(?:seq|rowid)>\? AND (?:seq|rowid)<\?/.test(line)), plan.join("\n"));
      const start = performance.now();
      const page = db.prepare(sql).all(...args);
      const ms = performance.now() - start;
      const key = feed + "-" + direction;
      if (!samples.has(key)) samples.set(key, []);
      samples.get(key).push(ms);

      // Independent arithmetic oracle, including the extra pagination row.
      const newer = direction === "after";
      let n = (newer ? Math.ceil((cursor + 1) / stride) : Math.floor((cursor - 1) / stride)) * stride;
      const expected = [];
      while (n >= first && n <= last && expected.length <= limit) {
        expected.push(n);
        n += newer ? stride : -stride;
      }
      assert.deepEqual(page.map(row => row.seq), expected, key);
      if (feed === "target") for (const row of page) assert.equal(row.preview, "preview-" + row.seq);
    }
  }
}

const start = performance.now();
let peakBytes = 0, shards = 0;
const maxShards = explicitShards > 0 ? explicitShards : Math.ceil(rows / size);
for (let first = 1; first <= rows && shards < maxShards; first += size) {
  const last = Math.min(rows, first + size - 1);
  const dir = mkdtempSync(join(tmpdir(), "id-feed-"));
  try {
    const file = join(dir, "events.sqlite");
    const db = new DatabaseSync(file);
    try {
      await populate(db, first, last, values.mixed);
      measure(db, { first, last });
      peakBytes = Math.max(peakBytes, statSync(file).size);
    } finally { db.close(); }
  } finally { rmSync(dir, { recursive: true, force: true }); }
  if (++shards % 10 === 0) console.error("Verified event indexes through", last);
}

const percentile = (arr, p) => {
  const sorted = arr.toSorted((a, b) => a - b);
  return Number(sorted[Math.ceil(p * sorted.length) - 1].toFixed(4));
};
const timing = {};
for (const [key, times] of samples) {
  timing[key] = {
    p50_ms: percentile(times, 0.5),
    p95_ms: percentile(times, 0.95),
    p99_ms: percentile(times, 0.99),
  };
}
console.log(JSON.stringify({
  rows: Math.min(rows, shards * size),
  shards,
  shard_size: size,
  mixed: values.mixed,
  peak_file_bytes: peakBytes,
  bytes_per_row: Number((peakBytes / Math.min(size, rows)).toFixed(2)),
  elapsed_s: Number(((performance.now() - start) / 1000).toFixed(3)),
  max_rss_kib: process.resourceUsage().maxRSS,
  local_compute_us: {
    p50: percentile(computeUs, 0.5),
    p95: percentile(computeUs, 0.95),
    p99: percentile(computeUs, 0.99),
  },
  method: "warm SQLite prepare + page incl. lookahead, one sample per shard (excludes WAN RTT & R2)",
  fixture: values.mixed
    ? "sequential files, compact IDs, objects+events+post_context+hubs+dup_hashes"
    : "sequential files, compact synthetic IDs, sparse previews, no payloads",
  timing,
}));
