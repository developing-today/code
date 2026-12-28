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
  assert.equal((await api("page=1", member, false)).status, 403);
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
