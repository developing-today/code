import assert from "node:assert/strict";
import test from "node:test";
import { Catalog } from "../src/catalog.mjs";
import { reserve } from "../src/r2.mjs";
import { storeResponse } from "../src/store.mjs";
import { publicationUsage } from "../store/publish.mjs";
import { catalogDb } from "./catalog-db.mjs";

const alice = { id:"u-" + "a".repeat(64) };
const bob = { id:"u-" + "b".repeat(64) };
const admin = { id:"u-" + "c".repeat(64), admin:true };
const group = "g-studio";
const MiB = 1_048_576;
const now = Date.parse("2026-12-27T10:00:00Z");
const defaults = { apps:64, storageBytes:128 * MiB, uploadsPerMinute:60 };
const listing = (namespace, name) => ({ namespace, name, kind:"app", title:name, description:"Drawing",
  version:"1.0", topology:"local", shards:1, primaryGenre:"creative", platforms:["Web"] });
const project = (namespace, name, size) => ({ op:"publish", filename:"art.bin",
  listing:listing(namespace, name), bytes:new ArrayBuffer(size), sha256:"d".repeat(64) });

function fixture(t) {
  const db = catalogDb();
  t.after(db.close);
  const catalog = new Catalog(db.sql, []);
  catalog.enablePrivateAllowances();
  const set = (namespace, limits, actor = admin) => db.transactionSync(() =>
    catalog.publicationAllowance(actor, {op:"set_allowance", namespace, limits}, now));
  const get = (namespace, actor = alice, at = now) => catalog.publicationAllowance(actor,
    {op:"allowance", namespace}, at);
  const save = (actor, name, size, namespace = actor.id, at = now) => db.transactionSync(() =>
    catalog.write(actor, project(namespace, name, size), at));
  const grant = (actor, op = "grant") => db.transactionSync(() =>
    catalog.write(admin, { op, namespace:group, member:actor.id }));
  return { db, catalog, set, get, save, grant };
}

test("only authorized private publishers see usage and only admins can set or reset it", t => {
  const { db, catalog, set, get, grant } = fixture(t);
  assert.deepEqual(get(alice.id).limits, defaults);
  assert.throws(() => get(bob.id), {status:403});
  assert.throws(() => get(group), {status:403});
  assert.throws(() => set(alice.id, defaults, alice), {status:403});
  assert.throws(() => set(alice.id, defaults, { ...admin, guest:true }), {status:403});
  assert.throws(() => set(alice.id, defaults, { ...admin, apiToken:true }), {status:403});
  assert.throws(() => set("id", defaults), {status:400});
  for (const invalid of [undefined, {}, [], { ...defaults, arbitrary:true }, { ...defaults, apps:-1 },
    { ...defaults, uploadsPerMinute:1.5 }, { ...defaults, storageBytes:2**53 },
    { ...defaults, apps:"9" }]) assert.throws(() => set(group, invalid), {status:400});
  grant(alice);
  set(group, { ...defaults, apps:3 });
  assert.equal(get(group).limits.apps, 3);
  const other = new Catalog(db.sql, []);
  other.enablePrivateAllowances();
  assert.equal(other.publicationAllowance(alice, {op:"allowance", namespace:group}).limits.apps, 3);
  grant(alice, "revoke");
  assert.throws(() => get(group), {status:403});
  assert.equal(set(group, null).overridden, false);
  assert.throws(() => catalog.publicationAllowance(alice, {op:"allowance", namespace:group}), {status:403});
});

test("inline replacement, rollback, hidden releases and group peers share the right allowances", t => {
  const { catalog, db, set, get, grant, save } = fixture(t);
  grant(alice);
  grant(bob);
  set(group, { apps:2, storageBytes:10, uploadsPerMinute:3 });
  const { id } = save(alice, "Café", 7, group);
  const seq = catalog.releases(alice, id).versions[0].seq;
  db.transactionSync(() => catalog.write(admin, {op:"hide", id, hidden:true}));
  assert.throws(() => save(bob, "Extra", 4, group), { status:409 });
  assert.equal(save(bob, "Cafe\u0301", 4, group).id, id);
  save(alice, "Extra", 6, group);
  assert.throws(() => save(bob, "Third", 1, group), { status:409 });
  assert.throws(() => db.transactionSync(() => catalog.rollback(alice, {id,seq}, now)), {status:409});
  assert.deepEqual(get(group,bob).usage,
    { apps:2, storageBytes:10, uploadsPerMinute:3, reservedApps:0, reservedBytes:0 });
  assert.equal(get(alice.id).usage.apps, 0);
  save(alice, "Private", 15);
  assert.equal(get(alice.id).usage.storageBytes, 15);
  assert.throws(() => save(alice, "Extra", 1, group, now + 59_999), { status:429 });
  save(bob, "Extra", 1, group, now + 60_000);
  assert.equal(get(group,bob,now + 60_000).usage.uploadsPerMinute, 1);
});

test("R2 reservations book growth and new names, charge once and recheck before activation", t => {
  const { db, catalog, set, get, save } = fixture(t);
  const namespace = alice.id;
  set(namespace, { apps:2, storageBytes:4 * MiB, uploadsPerMinute:2 });
  save(alice, "Current", 512);
  const prepare = (name, size) => db.transactionSync(() =>
    reserve(catalog, alice, { ...project(namespace, name, 0), size }, now).upload);
  const token = prepare("Current", 3 * MiB);
  assert.deepEqual(get(namespace).usage, { apps:1, storageBytes:3 * MiB, uploadsPerMinute:2,
    reservedApps:0, reservedBytes:3 * MiB - 512 });
  assert.throws(() => prepare("B", 2 * MiB), { status:409 });
  assert.throws(() => save(alice, "B", 1024), { status:429 });
  catalog.rows("UPDATE package_objects SET phase='writing' WHERE token=?", token);
  const complete = () => db.transactionSync(() => catalog.publish(alice, project(namespace,"Current",0),token,now));
  set(namespace, { ...defaults, storageBytes:2 * MiB });
  assert.throws(complete,{status:409});
  set(namespace, { apps:2, storageBytes:6 * MiB, uploadsPerMinute:2 });
  complete();
  assert.equal(get(namespace).usage.uploadsPerMinute, 2);
  assert.equal(get(namespace).usage.reservedBytes, 0);
  set(namespace, { ...defaults, apps:2 });
  prepare("B",2 * MiB);
  assert.equal(get(namespace).usage.reservedApps, 1);
  assert.throws(() => save(alice,"C",8),{status:409});
  assert.equal(get(namespace).usage.storageBytes,5 * MiB);
});

test("private host exposes usage to its form and refuses public, guest and token overrides", async t => {
  const db = catalogDb();
  t.after(db.close);
  const call = (actor, body, privatePages = true) => storeResponse(new Request("https://demo.test/try/store/api",
    body ? { method:"POST",headers:{origin:"https://demo.test","content-type":"application/json"},
      body:JSON.stringify(body) } : {}), db,actor,null,null,{privatePages});
  const op = { op:"set_allowance", namespace:alice.id, limits:{ ...defaults, apps:1 } };
  assert.equal((await call(admin, op, false)).status, 403);
  assert.equal((await call({ ...admin, guest:true }, op)).status, 403);
  assert.equal((await call({ ...admin, apiToken:true, scopes:["publish"] },op)).status,403);
  assert.equal((await call(alice, op)).status,403);
  assert.equal((await call(admin, op)).status,200);
  assert.equal((await call(alice)).headers.get("x-private-publication-allowances"),"1");
  const publish = name => call(alice,{ op:"publish", filename:"app.bin", listing:listing(alice.id,name),base64:"YWJj" });
  assert.equal((await publish("Canvas")).status,200);
  assert.equal((await publish("Other")).status,409);
  const report = await (await call(alice,{op:"allowance",namespace:alice.id})).json();
  assert.match(publicationUsage(report), /1 of 1 listings.*3 of 134217728 package bytes.*1 of 60 uploads/);
  assert.equal((await call(admin,{ ...op,limits:null })).status,200);
  assert.equal((await publish("Other")).status,200);
});

test("an admin can raise the default, freeze a namespace and restore defaults without eviction", t => {
  const { save, get, set, db, catalog } = fixture(t);
  set(alice.id, { ...defaults, apps:65, uploadsPerMinute:70 });
  for (let i = 0; i < 65; i++) save(alice, "Listing " + i, 2);
  assert.equal(get(alice.id).usage.apps, 65);
  assert.throws(() => save(alice,"Listing 65",2), { status:409 });
  assert.equal(get(alice.id).usage.uploadsPerMinute,65);
  set(alice.id, { ...defaults, apps:0 });
  assert.equal(get(alice.id).usage.storageBytes,130);
  assert.throws(() => save(alice,"Listing 0",1), { status:409 });
  set(alice.id, null);
  assert.equal(get(alice.id).limits.apps,64);
  assert.equal(get(alice.id).usage.apps,65);
  assert.throws(() => db.transactionSync(() => {
    catalog.publicationAllowance(admin, { op:"set_allowance", namespace:alice.id,
      limits:{ ...defaults,apps:100,uploadsPerMinute:100 } }, now);
    catalog.publish(alice,project(alice.id,"Temporary",3),undefined,now);
    throw Error("abort");
  }), /abort/);
  assert.equal(get(alice.id).usage.apps,65);
  assert.equal(get(alice.id).usage.uploadsPerMinute,65);
  assert.equal(get(alice.id).overridden,false);
});
