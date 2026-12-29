import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { searchGraph } from "../src/graph.mjs";
import { worker, signIn, ok, origin } from "./launchpad-fixture.mjs";

const api = origin + "/try/graph/api";

test("public graph FTS5 search matches indexed posts, sanitizes queries, and filters by room", async (t) => {
  const mf = await worker(t);
  const { cookie } = await signIn(mf);

  const post = (body) => ok(mf.dispatchFetch(api, {
    method: "POST",
    headers: { Origin: origin, Cookie: cookie, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  })).then((r) => r.json());

  const squirrel = await post({
    room: "forum",
    text: "Squirrel Notes\n\nCataloging pine cone caches across northern trails.",
    nonce: crypto.randomUUID(),
  });
  const bench = await post({
    room: "chat",
    text: "Quantum lattice benchmark passed cleanly",
    nonce: crypto.randomUUID(),
  });
  const ops = await post({
    room: "forum",
    text: "Using AND OR NOT operators safely",
    nonce: crypto.randomUUID(),
  });

  const discovery = await (await ok(mf.dispatchFetch(origin + "/.well-known/id-graph"))).json();
  assert.equal(discovery.search, true);
  assert.equal(discovery.searchQuery, "q");

  const hit1 = await (await ok(mf.dispatchFetch(api + "?q=squirrel"))).json();
  assert.ok(hit1.items.some((x) => x.id === squirrel.id));

  const hit2 = await (await ok(mf.dispatchFetch(api + "?q=quantum&room=chat"))).json();
  assert.deepEqual(hit2.items.map((x) => x.id), [bench.id]);

  const missRoom = await (await ok(mf.dispatchFetch(api + "?q=quantum&room=forum"))).json();
  assert.equal(missRoom.items.length, 0);

  // Reserved FTS5 operators and punctuation cannot cause syntax errors.
  const operatorHit = await (await ok(mf.dispatchFetch(api + "?q=" + encodeURIComponent("NOT AND OR operators")))).json();
  assert.ok(operatorHit.items.some((x) => x.id === ops.id));

  const punctRes = await ok(mf.dispatchFetch(api + "?q=" + encodeURIComponent("???***")));
  assert.equal(punctRes.status, 200);
  assert.deepEqual((await punctRes.json()).items, []);

  assert.equal((await mf.dispatchFetch(api + "?q=")).status, 400);
  assert.equal((await mf.dispatchFetch(api + "?q=test&id=foo")).status, 400);
});

test("searchGraph falls back cleanly to escaped LIKE queries when FTS5 is bypassed", async (t) => {
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = {
    prepare(sql) {
      return {
        sql,
        first: (...args) => sqlite.prepare(sql).get(...args),
        bind: (...args) => ({
          all: () => ({ results: sqlite.prepare(sql).all(...args) }),
        }),
      };
    },
    batch: (stmts) => sqlite.exec(stmts.map((s) => s.sql).join(";")),
  };
  await searchGraph(db, "warm");
  sqlite.prepare(`INSERT INTO objects(id,body,hash,src,dst,symmetric,subject,actor,created)
    VALUES(?,?,?,?,?,?,?,?,?)`).run(
    "id:test/note1",
    JSON.stringify({ kind: "file", label: "100% Fiber_Graph", sources: [] }),
    null, null, null, 0, null, "u-" + "a".repeat(64), 1000,
  );
  const res = await searchGraph(db, "100% Fiber_Graph", { forceLike: true });
  assert.equal(res.items.length, 1);
  assert.equal(res.items[0].id, "id:test/note1");
});

test("public graph FTS5 search supports sort=recent/relevance and isolates hyphen/underscore room tokens (#27755)", async (t) => {
  const mf = await worker(t);
  const { cookie } = await signIn(mf);

  const post = (body) => ok(mf.dispatchFetch(api, {
    method: "POST",
    headers: { Origin: origin, Cookie: cookie, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  })).then((r) => r.json());

  const p1 = await post({ room: "maps", text: "nebula beacon first entry", nonce: crypto.randomUUID() });
  const p2 = await post({ room: "maps-2", text: "nebula beacon hyphen room", nonce: crypto.randomUUID() });
  const p3 = await post({ room: "maps_2", text: "nebula beacon underscore room", nonce: crypto.randomUUID() });
  const p4 = await post({ room: "maps", text: "nebula beacon newest entry", nonce: crypto.randomUUID() });

  // Bijective room token encoding isolates maps, maps-2, and maps_2 cleanly.
  const mapsHits = await (await ok(mf.dispatchFetch(`${api}?q=nebula&room=maps&sort=recent`))).json();
  assert.deepEqual(mapsHits.items.map((x) => x.id), [p4.id, p1.id]);

  const hyphenHits = await (await ok(mf.dispatchFetch(`${api}?q=nebula&room=maps-2&sort=recent`))).json();
  assert.deepEqual(hyphenHits.items.map((x) => x.id), [p2.id]);

  const underHits = await (await ok(mf.dispatchFetch(`${api}?q=nebula&room=maps_2&sort=recent`))).json();
  assert.deepEqual(underHits.items.map((x) => x.id), [p3.id]);

  // sort=recent cursor pagination returns non-like recent: cursor and deterministic reverse seq order.
  const page1 = await (await ok(mf.dispatchFetch(`${api}?q=nebula&room=maps&sort=recent&limit=1`))).json();
  assert.deepEqual(page1.items.map((x) => x.id), [p4.id]);
  assert.ok(page1.next && page1.next.startsWith("recent:"), `Expected recent: cursor, got ${page1.next}`);
  const page2 = await (await ok(mf.dispatchFetch(`${api}?q=nebula&room=maps&sort=recent&limit=1&cursor=${encodeURIComponent(page1.next)}`))).json();
  assert.deepEqual(page2.items.map((x) => x.id), [p1.id]);
  assert.equal(page2.next, null);

  // Explicit sort=relevance works and rejects mismatched recent: cursor with 400.
  const rel = await (await ok(mf.dispatchFetch(`${api}?q=nebula&room=maps&sort=relevance`))).json();
  assert.deepEqual(new Set(rel.items.map((x) => x.id)), new Set([p1.id, p4.id]));
  assert.equal((await mf.dispatchFetch(`${api}?q=nebula&room=maps&sort=relevance&cursor=${encodeURIComponent(page1.next)}`)).status, 400);
  assert.equal((await mf.dispatchFetch(`${api}?q=nebula&room=maps&sort=bogus`)).status, 400);

  // Internal room_tok tokens never leak into unfiltered content searches.
  const leakCheck = await (await ok(mf.dispatchFetch(`${api}?q=rmaps`))).json();
  assert.equal(leakCheck.items.length, 0);
});

test("oracle: parseSearchScope validates scope and excludeKinds and searchGraph scope=graph excludes code/docs/pack blobs", async (t) => {
  const { parseSearchScope, DEFAULT_GRAPH_EXCLUDED_KINDS } = await import("../src/graph.mjs");
  assert.deepEqual(parseSearchScope(), { scope: "all", excludeKinds: [] });
  assert.deepEqual(parseSearchScope("graph"), { scope: "graph", excludeKinds: [...DEFAULT_GRAPH_EXCLUDED_KINDS] });
  assert.ok(parseSearchScope("graph", "link,property").excludeKinds.includes("link"));
  assert.ok(parseSearchScope("graph", "link,property").excludeKinds.includes("pack"));
  assert.throws(() => parseSearchScope("invalid"));
  assert.throws(() => parseSearchScope("graph", "bad kind!"));

  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = {
    prepare(sql) {
      return {
        sql,
        first: (...args) => sqlite.prepare(sql).get(...args),
        bind: (...args) => ({
          all: () => ({ results: sqlite.prepare(sql).all(...args) }),
        }),
      };
    },
    batch: (stmts) => sqlite.exec(stmts.map((s) => s.sql).join(";")),
  };
  await searchGraph(db, "warm");
  const actor = "u-" + "a".repeat(64);
  const insert = (id, body, seq) => sqlite.prepare(
    `INSERT INTO objects(seq,id,body,hash,src,dst,symmetric,subject,actor,created) VALUES(?,?,?,?,?,?,?,?,?,?)`
  ).run(seq, id, JSON.stringify(body), null, null, null, 0, null, actor, 1000 + seq);

  insert("id:graph/note", { kind: "file", format: "text", label: "Squirrel Graph Note", sources: [] }, 1);
  insert("id:graph/link", { kind: "link", relation: "Squirrel Link", from: "id:a", to: "id:b", note: "" }, 2);
  insert("id:graph/pack", { kind: "pack", label: "Squirrel Pack", size: 10 }, 3);
  insert("id:graph/ext-code", { kind: "external_code", format: "text", label: "Squirrel Code Blob", sources: [] }, 4);
  insert("id:graph/ext-doc", { kind: "external_doc", format: "text", label: "Squirrel Doc Submission", sources: [] }, 5);
  insert("id:graph/bytes", { kind: "file", format: "bytes", label: "Squirrel Binary", sources: [] }, 6);
  insert("id:graph/js-mime", { kind: "file", format: "text", mime: "application/javascript", label: "Squirrel Script", sources: [] }, 7);
  insert("id:graph/room-code", { kind: "file", format: "text", label: "Squirrel Room Code", sources: [] }, 8);
  sqlite.prepare(`INSERT INTO events(room,id,actor,created) VALUES(?,?,?,?)`).run("code", "id:graph/room-code", actor, 1008);
  insert("id:graph/action", { kind: "file", format: "json", label: "id.public-action/v1", sources: ["Squirrel"] }, 9);

  // Default scope="all" preserves backward compatibility and returns all matching rows.
  const allRes = await searchGraph(db, "Squirrel", { forceLike: true });
  assert.equal(allRes.items.length, 9);

  // scope="graph" keeps only real graph objects (note + link) and excludes packs, code, docs, bytes, and internal action envelopes.
  const graphRes = await searchGraph(db, "Squirrel", { forceLike: true, scope: "graph" });
  assert.deepEqual(graphRes.items.map((x) => x.id).sort(), ["id:graph/link", "id:graph/note"]);

  // Optional excludeKinds further narrows graph results.
  const noLinks = await searchGraph(db, "Squirrel", { forceLike: true, scope: "graph", excludeKinds: "link" });
  assert.deepEqual(noLinks.items.map((x) => x.id), ["id:graph/note"]);
});

test("oracle: GET /try/graph/api?q=...&scope=graph ranks graph posts by BM25 and excludes code/docs rooms", async (t) => {
  const mf = await worker(t);
  const { cookie } = await signIn(mf);
  const post = (body) => ok(mf.dispatchFetch(api, {
    method: "POST",
    headers: { Origin: origin, Cookie: cookie, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  })).then((r) => r.json());

  const forumPost = await post({ room: "forum", text: "Atlas graph anchor note", nonce: crypto.randomUUID() });
  const codePost = await post({ room: "code", text: "Atlas graph anchor external code", nonce: crypto.randomUUID() });
  const docsPost = await post({ room: "docs", text: "Atlas graph anchor external docs", nonce: crypto.randomUUID() });

  const allHits = await (await ok(mf.dispatchFetch(`${api}?q=anchor&sort=relevance`))).json();
  const allIds = allHits.items.map((x) => x.id);
  assert.ok(allIds.includes(forumPost.id));
  assert.ok(allIds.includes(codePost.id));
  assert.ok(allIds.includes(docsPost.id));

  const graphHits = await (await ok(mf.dispatchFetch(`${api}?q=anchor&scope=graph&sort=relevance`))).json();
  assert.deepEqual(graphHits.items.map((x) => x.id), [forumPost.id]);

  assert.equal((await mf.dispatchFetch(`${api}?q=anchor&scope=bogus`)).status, 400);
  assert.equal((await mf.dispatchFetch(`${api}?q=anchor&excludeKinds=bad!`)).status, 400);
});
