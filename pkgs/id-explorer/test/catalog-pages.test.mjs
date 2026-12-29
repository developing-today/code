import assert from "node:assert/strict";
import test from "node:test";
import { Catalog } from "../src/catalog.mjs";
import { storeResponse } from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

const member = { id: "u-" + "1".repeat(64) };
const admin = { id: "u-" + "a".repeat(64), admin: true };
const now = Date.parse("2026-12-27T08:00:00Z");
const upload = (name, version, sha = "a", genre = "arcade") => ({
  listing: { namespace: member.id, name, title: name, version, shards: 1,
    kind: "app", genres: [genre], primaryGenre: genre },
  filename: "app.roc", bytes: new Uint8Array([4, 6]).buffer, sha256: sha.repeat(64),
});

function fixture(t, seeds = [], options) {
  const db = catalogDb();
  t.after(db.close);
  const catalog = new Catalog(db.sql, seeds, options);
  const page = (query = {}, actor = member) => db.transactionSync(() => catalog.page(actor, query, now));
  const publish = (...args) => db.transactionSync(() => catalog.publish(member, upload(...args))).id;
  const write = command => db.transactionSync(() => catalog.write(admin, command));
  return { db, catalog, page, publish, write };
}

test("private catalog pages enforce host, member, token, limit and cursor boundaries", async t => {
  const db = catalogDb();
  t.after(db.close);
  const api = (query, actor = member, privatePages = true) =>
    storeResponse(new Request("https://host.test/try/store/api?" + query), db, actor,
      null, null, { privatePages, now: () => now });
  const first = await api("page=1&limit=2");
  assert.equal(first.status, 200);
  assert.equal(first.headers.get("cache-control"), "private, no-store");
  const data = await first.json();
  assert.equal(data.schema, "id.catalog-page/v1");
  assert.equal(data.listings.length, 2);
  assert.match(data.nextCursor, /^[\w-]+$/);
  assert.equal(data.counts.observedAt, new Date(now).toISOString());
  assert.match(data.counts.scope, /this server.*query/);
  assert.ok(data.counts.atLeast.listings > data.counts.atLeast.apps);
  assert.ok(data.counts.atLeast.apps >= data.counts.atLeast.versions);
  assert.ok(data.counts.atLeast.versions >= data.counts.atLeast.variants);
  const next = await (await api("page=1&limit=2&cursor=" + data.nextCursor)).json();
  assert.equal(next.listings.length, 2);
  assert.equal(new Set([...data.listings, ...next.listings].map(row => row.id)).size, 4);
  assert.equal((await api("page=1", member, false)).status, 200);
  assert.equal((await api("page=1", { ...member, guest: true }, false)).status, 200);
  assert.equal((await api("page=1", { ...member, guest: true })).status, 403);
  assert.equal((await api("page=1", { ...member, apiToken: true, scopes: ["publish"] })).status, 403);
  for (const invalid of ["page=2", "page=1&page=1", "page=1&limit=0", "page=1&limit=41",
    "page=1&limit=1.0", "page=1&limit=3&limit=5", "page=1&genre=..", "page=1&category=!",
    "page=1&q=" + "x".repeat(129), "page=1&cursor=bad", "page=1&discovery=1",
    "page=1&cursor=" + data.nextCursor + "&q=other"]) {
    assert.equal((await api(invalid)).status, 400, invalid);
  }
});

test("only current visible app bindings contribute to the server and query floors", t => {
  const digest = "a".repeat(64);
  let decision;
  const { db, catalog, page, publish, write } = fixture(t, [
    { id: "seed", name: "Café", namespace: "id", kind: "app", version: "1", genres: ["arcade"], shards: 1 },
    { id: "host", name: "Web", namespace: "id", kind: "platform", version: "1", shards: 1 },
  ], { localPackageDecision: () => decision });
  const id = publish("Cafe\u0301 Puzzle", "1");
  assert.deepEqual(page().counts.atLeast, { listings: 3, apps: 2, versions: 2, variants: 1 });
  assert.equal(page({ q: "CAFÉ" }).listings.length, 2);
  assert.equal(page({ q: "cafe\u0301", category: "community", genre: "arcade" }).listings[0].id, id);
  assert.equal(page({ genre: "strategy" }).counts.atLeast.apps, 0);
  assert.deepEqual(page({ genre: "arcade" }).counts.atLeast, { listings: 2, apps: 2, versions: 2, variants: 1 });
  const first = catalog.releases(member, id).versions[0];
  publish("Café Puzzle", "2", "a", "strategy");
  assert.equal(page({ genre: "strategy" }).listings[0].version, "2");
  assert.equal(page({ genre: "arcade" }).counts.atLeast.apps, 1);
  db.transactionSync(() => catalog.rollback(member, { id, seq: first.seq }));
  assert.equal(page({ genre: "strategy" }).counts.atLeast.apps, 0);
  assert.equal(page({ q: "puzzle" }).listings[0].version, "1");
  assert.equal(page().counts.atLeast.versions, 2, "private history is excluded");
  write({ op: "alias", id, alias: "game" });
  write({ op: "hide", id, hidden: true });
  for (const actor of [admin, member]) {
    assert.equal(page({ q: "puzzle" }, actor).listings.length, 0);
    assert.equal(page({}, actor).aliases.game, undefined);
    assert.equal(page({}, actor).counts.atLeast.apps, 1);
  }
  decision = { id: "content/raw-blake3-256." + "1".repeat(64), local: true, scope: "object",
    operator: admin.id, rationale: "misattribution", action: "suspend", sha256: digest, previous: null };
  db.transactionSync(() => catalog.applyPackageDecision(decision.id));
  write({ op: "hide", id, hidden: false });
  assert.equal(page().counts.atLeast.apps, 1);
  decision = { ...decision, previous: decision.id, id: "content/raw-blake3-256." + "2".repeat(64), action: "restore" };
  db.transactionSync(() => catalog.applyPackageDecision(decision.id));
  assert.equal(page().counts.atLeast.apps, 2);
  assert.equal(page({ q: "puzzle" }).aliases.game, id);
  assert.equal(page({ q: "web" }).aliases.game, undefined);
  assert.throws(() => db.transactionSync(() => {
    catalog.publish(member, upload("Rolled Back", "1"));
    throw Error("abort write");
  }), /abort write/);
  assert.equal(page({ q: "rolled" }).counts.atLeast.apps, 0);
  const reopened = new Catalog(db.sql, []);
  db.transactionSync(() => reopened.publish(member, upload("Fresh", "3", "b")));
  assert.equal(page({ q: "fresh" }).counts.atLeast.versions, 1);
  assert.deepEqual(page().counts.atLeast, { listings: 4, apps: 3, versions: 3, variants: 2 });
});

test("keyset pages survive changes to preceding rows without leaking private saves", t => {
  const { db, catalog, publish, page, write } = fixture(t);
  const ids = Array.from({length: 15}, (_, i) => publish("Book " + i, "1")).sort();
  const saved = ids[4];
  db.transactionSync(() => catalog.write(member, { op:"bookmark", owner:member.id,
    id:saved, version:"1", digest:"a".repeat(64), saved:true }));
  const first = page({ q: "book", limit: 4 });
  assert.deepEqual(first.listings.map(row => row.id), ids.slice(0, 4));
  assert.deepEqual(first.library, []);
  write({ op: "hide", id: ids[0], hidden: true });
  write({ op: "hide", id: ids[3], hidden: true });
  const query = { q: "Book", cursor: first.nextCursor, limit: 4 };
  const second = page(query);
  assert.deepEqual(second.listings.map(row => row.id), ids.slice(4, 8));
  assert.deepEqual(second.library.map(row => row.id), [saved]);
  assert.deepEqual(page(query, admin).library, []);
  assert.equal(second.counts.atLeast.apps, 13);
});

test("a sparse intersection may continue after an empty page without skipping its next match", t => {
  const seeds = Array.from({ length: 300 }, (_, i) => ({
    id: "seed-" + String(i).padStart(3, "0"), name: "App " + i, kind: "app", namespace: "id",
    title: i <= 128 ? "Blue" : "Red", primaryGenre: i >= 128 ? "arcade" : "logic",
  }));
  const { page } = fixture(t, seeds);
  const query = { q: "blue", genre: "arcade" };
  const first = page(query);
  assert.deepEqual(first.listings, []);
  assert.ok(first.nextCursor);
  const second = page({ ...query, cursor: first.nextCursor });
  assert.deepEqual(second.listings.map(row => row.id), ["seed-128"]);
  assert.equal(second.nextCursor, null);
  assert.equal(second.counts.atLeast.apps, 1);
  assert.deepEqual(second.counts.query, { q:"blue", category:"", genre:"arcade" });
  assert.throws(() => page({ ...query, cursor: first.nextCursor, genre:"logic" }), { status:400 });
});

test("cursor and query limits cannot bypass suspension of two releases sharing one object", t => {
  const digest = "c".repeat(64);
  const decision = { id:"content/raw-blake3-256." + "b".repeat(64), local:true,
    scope:"object", operator:admin.id, rationale:"misattribution",
    action:"suspend", sha256:digest, previous:null };
  const { db, catalog, publish, page } = fixture(t, [], { localPackageDecision: () => decision });
  publish("Garden A", "1", "c");
  publish("Garden B", "2", "c");
  const first = page({ q:"garden", limit:1 });
  assert.equal(first.counts.atLeast.apps, 2);
  db.transactionSync(() => catalog.applyPackageDecision(decision.id));
  const next = page({ q:"garden", cursor:first.nextCursor });
  assert.deepEqual(next.listings, []);
  assert.equal(next.counts.atLeast.apps, 0);
  assert.equal(page().counts.atLeast.variants, 0);
});

test("private windows bound normal and discovery reads, deep links and publisher searches", async t => {
  const { db, catalog, publish, write } = fixture(t);
  const ids = Array.from({ length: 48 }, (_, i) => publish("Evergreen " + i, "1")).sort();
  const target = ids.at(-1);
  const { name } = catalog.lookup(target);
  write({ op:"alias", id:target, alias:"Garden" });
  const api = (query = {}, actor = member, privatePages = true) =>
    storeResponse(new Request("https://host.test/try/store/api?" + new URLSearchParams(query)),
      db, actor, null, null, { privatePages, now: () => now });
  const get = async (query, actor) => {
    const response = await api(query,actor);
    assert.equal(response.status,200);
    return response.json();
  };
  const published = result => result.listings.filter(row=>row.namespace === member.id).map(row=>row.id);
  const first = await get();
  assert.deepEqual(published(first),ids.slice(0,40));
  assert.ok(first.listings.length > 40);
  assert.equal(first.aliases.Garden,undefined);
  assert.equal(first.window.counts.observedAt,new Date(now).toISOString());
  const last = await get({cursor:first.window.nextCursor});
  assert.equal(last.window.nextCursor,null);
  assert.equal(last.listings.length,8);
  assert.deepEqual(published(last),ids.slice(40));
  for (const query of [{id:target},{alias:"Garden"},{namespace:member.id,name}]) {
    const focused = await get(query);
    assert.deepEqual(published(focused),[...ids.slice(0,40),target]);
    assert.equal(focused.window.nextCursor,first.window.nextCursor);
    assert.equal(focused.aliases.Garden,target);
  }
  const genre = await get({q:"evergreen",category:"community",genre:"arcade"});
  assert.equal(genre.window.counts.atLeast.apps,48);
  assert.deepEqual(published(genre),ids.slice(0,40));
  assert.equal((await get({q:"evergreen",genre:"strategy"})).listings.length,0);
  const byPublisher = await get({mode:"publisher",publisher:member.id});
  assert.equal(byPublisher.window.counts.query.publisher,member.id);
  assert.equal(byPublisher.window.counts.atLeast.apps,48);
  assert.deepEqual(published(byPublisher),ids.slice(0,40));
  const discovery = await get({discovery:"1",cursor:first.window.nextCursor});
  assert.equal(discovery.appCount,8);
  assert.match(discovery.appCountScope,/this page/);
  assert.deepEqual(discovery.apps.map(row=>row.id).sort(),ids.slice(40));
  const guest = { ...member, guest:true };
  const landing = await (await api({},guest,false)).json();
  assert.deepEqual(landing.window,first.window);
  assert.deepEqual(published(landing),published(first));
  const continuation = await (await api({cursor:landing.window.nextCursor},guest,false)).json();
  assert.deepEqual(published(continuation),ids.slice(40));
  assert.equal((await api({mode:"saved"},guest,false)).status,403);
  assert.equal((await api({mode:"moderate"},guest,false)).status,403);
  for (const query of [{mode:"other"},{mode:"publisher",publisher:"!"},{cursor:"@"},
    {cursor:first.window.nextCursor,q:"other"},{mode:"saved",cursor:byPublisher.window.nextCursor},
    {mode:"moderate",discovery:"1"}]) {
    assert.equal((await api(query, admin)).status,400);
  }
});

test("only explicit authorized moderation can page through hidden listings", t => {
  const { db, catalog, publish, write } = fixture(t);
  const ids = Array.from({length:44}, (_, i)=>publish("Hidden test " + i,"1")).sort();
  const view = (query, actor = member) => db.transactionSync(()=>catalog.storeWindow(actor,query,now));
  for (const id of ids) db.transactionSync(()=>catalog.write(member,{
    op:"bookmark",owner:member.id,id,version:"1",digest:"a".repeat(64),saved:true,
  }));
  write({op:"hide",id:ids[40],hidden:true});
  write({op:"alias",alias:"hidden test",id:ids[40]});
  assert.throws(()=>view({mode:"moderate"}),{status:403});
  assert.throws(()=>view({}, {...member,guest:true}),{status:403});
  const bookmarks = view({mode:"saved"});
  assert.equal(bookmarks.library.length,40);
  const rest = view({mode:"saved",cursor:bookmarks.window.nextCursor});
  assert.deepEqual(rest.listings.map(row=>row.id),ids.slice(41));
  assert.deepEqual(view({mode:"saved"},admin).listings,[]);
  const moderation = view({mode:"moderate"},admin);
  const next = view({mode:"moderate",cursor:moderation.window.nextCursor},admin);
  assert.equal(next.listings[0].id,ids[40]);
  assert.equal(next.listings[0].hidden,true);
  assert.equal(next.window.counts,undefined);
  for (const actor of [admin,member]) {
    for (const query of [{id:ids[40]},{alias:"hidden test"},{mode:"publisher",publisher:member.id}]) {
      const snapshot = view(query,actor);
      assert.equal(snapshot.aliases["hidden test"],undefined);
      assert.equal(snapshot.window.counts.atLeast.apps,43);
      assert.equal(snapshot.listings.some(row=>row.id===ids[40]),false);
    }
  }
});

test("pre-publisher indexes upgrade atomically without reviving hidden apps or counting a write twice", t => {
  const { catalog, db, publish, write, page } = fixture(t);
  const existing = publish("Existing","1");
  const hidden = publish("Private","1");
  write({op:"hide",id:hidden,hidden:true});
  page();
  // Reproduce the schema and postings from before publisher windows.
  catalog.rows("DELETE FROM catalog_hits WHERE term GLOB 'publisher:*'");
  catalog.rows("DELETE FROM catalog_tallies WHERE term GLOB 'publisher:*'");
  catalog.rows("DROP TABLE catalog_index_features");
  const fresh = publish("New","2");
  const query = { mode:"publisher", publisher:member.id };
  const read = () => catalog.storeWindow(member,query,now);
  assert.throws(()=>db.transactionSync(()=>{
    assert.equal(read().window.counts.atLeast.apps,2);
    throw Error("rollback upgrade");
  }),/rollback upgrade/);
  assert.equal(catalog.one("SELECT count(*) AS n FROM catalog_hits WHERE term GLOB 'publisher:*'").n,1);
  for (let i=0;i<2;i++) {
    const result = db.transactionSync(read);
    assert.deepEqual(result.listings.map(row=>row.id),[existing,fresh].sort());
    assert.deepEqual(result.window.counts.atLeast,{listings:2,apps:2,versions:2,variants:2});
  }
  write({op:"hide",id:hidden,hidden:false});
  assert.equal(db.transactionSync(read).window.counts.atLeast.apps,3);
});

test("public migration commits atomically and typed windows use the visible release set", async t => {
  const db = catalogDb();
  t.after(db.close);
  const legacy = new Catalog(db.sql, []);
  const req = (query = {}, actor = { ...member, guest:true }) => storeResponse(
    new Request("https://host.test/try/store/api?" + new URLSearchParams(query)), db, actor);
  const get = async (query, actor) => {
    const response = await req(query, actor);
    assert.equal(response.status, 200);
    return response.json();
  };
  const ids = db.transactionSync(() => Array.from({length:43}, (_,i) => {
    const command = upload("Legacy " + i, "1");
    Object.assign(command.listing, { kind:"cartridge", systemId:"chip8" });
    return legacy.publish(member, command).id;
  })).sort();
  const hidden = ids.splice(3,1)[0];
  db.transactionSync(() => legacy.write(admin, {op:"hide",id:hidden,hidden:true}));
  const exec = db.sql.exec.bind(db.sql);
  db.sql.exec = (sql,...args) => {
    if (sql.includes("CREATE TABLE IF NOT EXISTS publication_allowances")) throw Error("interrupt");
    return exec(sql,...args);
  };
  assert.equal((await req()).status,500);
  db.sql.exec = exec;
  assert.equal(legacy.one("SELECT 1 FROM sqlite_master WHERE name='catalog_hits'"),undefined);
  const landing = await get();
  assert.equal(landing.listings.some(row => row.id === hidden),false);
  assert.equal((await get({ id:hidden },admin)).listings.some(row => row.id === hidden),false);
  assert.ok((await get({mode:"moderate"},admin)).listings.some(row => row.id === hidden));
  // Simulate the earlier index format without type postings. Interleave
  // a write before first use, then verify no double counts or hidden hits.
  db.transactionSync(() => {
    legacy.rows("DELETE FROM catalog_index_features WHERE feature='kind-system'");
    for (const table of ["catalog_tallies", "catalog_hits"])
      legacy.rows(`DELETE FROM ${table} WHERE term GLOB 'kind:*' OR term GLOB 'systemId:*'`);
    const updated = upload("Legacy 42", "2");
    Object.assign(updated.listing, { kind:"cartridge", systemId:"chip8" });
    legacy.publish(member, updated);
  });
  const filter = {kind:"cartridge",systemId:"chip8"};
  const first = await get(filter);
  assert.equal(first.listings.length,40);
  assert.ok(first.window.nextCursor);
  const next = await get({...filter,cursor:first.window.nextCursor});
  assert.equal(next.window.nextCursor,null);
  assert.deepEqual([...first.listings,...next.listings].map(row=>row.id),ids);
  assert.equal((await get({systemId:"chip8"})).window.counts.atLeast.listings,42);
  assert.equal((await req({...filter,systemId:"nes",cursor:first.window.nextCursor})).status,400);
  db.transactionSync(() => legacy.write(admin, {op:"hide",id:ids[41],hidden:true}));
  const after = await get({...filter,cursor:first.window.nextCursor});
  assert.deepEqual(after.listings.map(row=>row.id),[ids[40]]);
  assert.equal((await get({systemId:"chip8"})).window.counts.atLeast.listings,41);
});
