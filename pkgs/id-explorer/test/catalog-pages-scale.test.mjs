import assert from "node:assert/strict";
import test from "node:test";
import { performance } from "node:perf_hooks";
import { Catalog } from "../src/catalog.mjs";
import { storeResponse } from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

test("100,000 published listings support indexed browsing, words, genres and categories", async t => {
  const db = catalogDb();
  t.after(db.close);
  const actor = { id: "u-" + "c".repeat(64) };
  const catalog = new Catalog(db.sql, []);
  // Model existing publisher data before the index is created. Independent
  // publication tests exercise the actual writes and moderation transitions.
  db.transactionSync(() => catalog.rows(`WITH RECURSIVE entries(n) AS (
    VALUES(0) UNION ALL SELECT n+1 FROM entries WHERE n<99999)
    INSERT INTO releases(id,namespace,name,manifest,filename,sha256,package)
      SELECT printf('app-%06d',n),printf('u-%064x',n/40),printf('Puzzle %06d',n),
      json_object('kind','app','title',CASE WHEN n%5=0 THEN 'Garden' ELSE 'Tower' END,
        'primaryGenre',CASE WHEN n%2=0 THEN 'arcade' ELSE 'logic' END,'version','1.0','shards',1,
        'genres',json_array(CASE WHEN n%2=0 THEN 'demo-arcade' ELSE 'demo-logic' END),
        'tags',json_array(CASE WHEN n%5=0 THEN 'demoGarden' ELSE 'demoTower' END)),
      'demo.roc',printf('%064x',n),X'41' FROM entries`));
  const page = query => db.transactionSync(() => catalog.page(actor, query));
  const start = performance.now();
  assert.deepEqual(page({}).counts.atLeast,
    { listings: 100000, apps: 100000, versions: 100000, variants: 100000 });
  t.diagnostic("index migration ms " + Math.round(performance.now() - start));
  const exec = db.sql.exec.bind(db.sql);
  let maxRows = 0;
  db.sql.exec = (sql, ...args) => {
    assert.doesNotMatch(sql, /\bOFFSET\b/i);
    const result = exec(sql, ...args);
    const rows = result.toArray();
    maxRows = Math.max(maxRows, rows.length);
    return { toArray: () => rows };
  };
  for (const [query, count, step] of [[{}, 100000, 1], [{ q:"garden" }, 20000, 5],
    [{ genre:"arcade" }, 50000, 2], [{ category:"community" }, 100000, 1],
    [{ q:"garden", genre:"arcade" }, null, 10]]) {
    const timings = [];
    let cursor, n = 0;
    for (let i = 0; i < 30; i++) {
      const before = performance.now();
      const result = page({ ...query, cursor, limit: 40 });
      timings.push(performance.now() - before);
      if (count !== null) assert.equal(result.counts.atLeast.apps, count);
      assert.equal(result.listings.length, 40);
      for (const row of result.listings) assert.equal(row.id, "app-" + String(n++ * step).padStart(6, "0"));
      cursor = result.nextCursor;
      assert.ok(cursor);
    }
    timings.sort((a,b) => a - b);
    t.diagnostic(JSON.stringify({ query, pages: timings.length, p50ms: timings[14], p95ms: timings[28], maxRows }));
  }
  // HTTP oracle: the same independent numeric sequence must cross the
  // bundled landing boundary, JSON projection and anonymous continuations.
  const api = async query => {
    const req = new Request("https://host.test/try/store/api?" + new URLSearchParams(query));
    const response = await storeResponse(req, db, { ...actor, guest:true });
    assert.equal(response.status, 200);
    return response.json();
  };
  for (const [query, step] of [[{},1], [{q:"demogarden"},5], [{genre:"demo-arcade"},2],
    [{q:"demogarden", genre:"demo-arcade", category:"community"},10]]) {
    const times = [];
    let cursor, n = 0;
    for (let i = 0; i < 30; i++) {
      const before = performance.now();
      const result = await api(cursor ? {...query, cursor} : query);
      times.push(performance.now() - before);
      const rows = result.listings.filter(row => row.namespace !== "id");
      assert.equal(rows.length, 40);
      assert.ok(result.window.counts.atLeast.apps >= 40);
      for (const row of rows) assert.equal(row.id, "app-" + String(n++ * step).padStart(6, "0"));
      cursor = result.window.nextCursor;
      assert.ok(cursor);
    }
    times.sort((a,b) => a - b);
    t.diagnostic(JSON.stringify({ publicQuery:query, pages:times.length, p95ms:times[28], maxRows }));
  }
  assert.ok((await api({ id:"app-099999" })).listings.some(row => row.id === "app-099999"));
  assert.ok(maxRows <= 129);
  assert.equal(page({ q:"099999" }).listings[0].id, "app-099999");
  assert.equal(page({ q:"absent" }).nextCursor, null);
  const plan = catalog.rows("EXPLAIN QUERY PLAN SELECT id FROM catalog_hits WHERE term=? AND id>? ORDER BY id LIMIT 129", "all", "app-090000");
  assert.match(plan.map(row => row.detail).join(" "), /SEARCH catalog_hits USING PRIMARY KEY/);
});
