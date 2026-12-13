// Node 24, after npm install. For a 100M-key run:
// node test/measure-feeds.mjs --rows 100000000 --shard-size 1000000
// Measure indexed feed reads on consecutive, independently materialized SQLite
// ranges. Only one file is resident at a time. This measures warm local SQL,
// excluding Worker routing, network latency, R2, and archive provisioning.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { parseArgs } from "node:util";
import { feedQuery, readFeed } from "../src/graph.mjs";

const { values } = parseArgs({ options: {
  rows: { type: "string", default: "100000" },
  "shard-size": { type: "string", default: "25000" },
} });
const rows = Number(values.rows), size = Number(values["shard-size"]);
for (const n of [rows, size]) assert(Number.isSafeInteger(n) && n > 0, "Expected a positive integer");

// Exercise the Worker's own schema initializer, including every event index.
async function populate(db, first, last) {
  db.exec("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-262144");
  const adapter = {
    prepare: sql => ({ sql, bind: (...args) => ({ all: () => ({results: db.prepare(sql).all(...args)}) }) }),
    batch: statements => db.exec(statements.map(s => s.sql).join(";")),
  };
  await readFeed(adapter, new URLSearchParams("feed=recent"));
  // Bulk build secondary indexes after loading. Keep the UNIQUE constraint.
  const indexes = db.prepare("SELECT name,sql FROM sqlite_schema WHERE type='index' AND tbl_name='events' AND sql IS NOT NULL").all();
  for (const {name} of indexes) db.exec(`DROP INDEX "${name}"`);
  // Compact synthetic IDs and actor names. No object or blob payloads.
  const result = db.prepare(`WITH RECURSIVE series(n) AS (
      VALUES(CAST(? AS INTEGER)) UNION ALL SELECT n+1 FROM series WHERE n<?)
    INSERT INTO events(seq,room,id,actor,created)
    SELECT n,CASE n%2 WHEN 0 THEN 'forum' ELSE 'chat' END,n,n%997,n FROM series`).run(first, last);
  assert.equal(result.changes, last-first+1);
  for (const {sql} of indexes) db.exec(sql);
  db.exec(`INSERT INTO post_context(seq,target,preview)
    SELECT seq,'id:weekly','preview-'||seq FROM events WHERE actor='0'`);
}

const samples = new Map();
function measure(db, range) {
  const {first, last} = range;
  const cursor = first + Math.floor((last-first)/2);
  for (const [feed, stride, index] of [
    ["recent", 1, "INTEGER PRIMARY KEY"],
    ["forum", 2, "timeline"],
    ["mine", 997, "event_actor"],
    ["target", 997, "by_target"],
  ]) {
    for (const direction of ["before", "after"]) {
      const p = new URLSearchParams({feed, [direction]: String(cursor), limit:"25"});
      if (feed==="target") p.set("target", "id:weekly");
      const {sql, args, limit} = feedQuery(p, "0", range);
      const plan = db.prepare("EXPLAIN QUERY PLAN "+sql).all(...args).map(row => row.detail);
      assert(plan.some(line => /^SEARCH (events|post_context) /.test(line) &&
        line.includes(index) && /(?:seq|rowid)>\? AND (?:seq|rowid)<\?/.test(line)), plan.join("\n"));
      const start = performance.now();
      const page = db.prepare(sql).all(...args);
      const ms = performance.now()-start;
      const key = feed+"-"+direction;
      if (!samples.has(key)) samples.set(key, []);
      samples.get(key).push(ms);

      // Independent arithmetic oracle, including the extra pagination row.
      const newer = direction==="after";
      let n = (newer ? Math.ceil((cursor+1)/stride) : Math.floor((cursor-1)/stride))*stride;
      const expected = [];
      while (n>=first && n<=last && expected.length<=limit) {
        expected.push(n);
        n += newer ? stride : -stride;
      }
      assert.deepEqual(page.map(row => row.seq), expected, key);
      if (feed==="target") for (const row of page) assert.equal(row.preview, "preview-"+row.seq);
    }
  }
}

const start = performance.now();
let peakBytes = 0, shards = 0;
for (let first=1; first<=rows; first+=size) {
  const last = Math.min(rows, first+size-1);
  const dir = mkdtempSync(join(tmpdir(), "id-feed-"));
  try {
    const file = join(dir, "events.sqlite");
    const db = new DatabaseSync(file);
    try {
      await populate(db, first, last);
      measure(db, {first, last});
      peakBytes = Math.max(peakBytes, statSync(file).size);
    } finally { db.close(); }
  } finally { rmSync(dir, {recursive:true, force:true}); }
  if (++shards%10===0) console.error("Verified event indexes through", last);
}
const timing = {};
for (const [key, times] of samples) {
  times.sort((a,b) => a-b);
  const percentile = p => Number(times[Math.ceil(p*times.length)-1].toFixed(3));
  timing[key] = {p50_ms: percentile(0.5), p95_ms: percentile(0.95)};
}
console.log(JSON.stringify({rows, shards, shard_size:size, peak_file_bytes:peakBytes,
  elapsed_s:(performance.now()-start)/1000, method:"warm SQLite prepare + page incl. lookahead, one sample per shard",
  fixture:"sequential files, compact synthetic IDs, sparse previews, no payloads", timing}));
