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

test("private and public hosts scope allowances separately and refuse guest and token overrides", async t => {
  const db = catalogDb();
  t.after(db.close);
  const call = (actor, body, privatePages = true) => storeResponse(new Request("https://demo.test/try/store/api",
    body ? { method:"POST",headers:{origin:"https://demo.test","content-type":"application/json"},
      body:JSON.stringify(body) } : {}), db,actor,null,null,{privatePages});
  const op = { op:"set_allowance", namespace:alice.id, limits:{ ...defaults, apps:1 } };
  assert.equal((await call(alice, op, false)).status, 403);
  const fromPublic = await call(alice, null, false);
  assert.equal(fromPublic.headers.get("x-private-publication-allowances"), null);
  assert.equal(fromPublic.headers.get("x-launchpad-publication-allowances"), "1");
  assert.equal((await call(admin, { ...op, limits: { ...defaults, apps: 2 } }, false)).status, 200);
  assert.equal((await call({ ...admin, guest:true }, op)).status, 403);
  assert.equal((await call({ ...admin, apiToken:true, scopes:["publish"] },op)).status,403);
  assert.equal((await call(alice, op)).status,403);
  assert.equal((await call(admin, op)).status,200);
  assert.equal((await call(alice)).headers.get("x-private-publication-allowances"),"1");
  const publish = name => call(alice,{ op:"publish", filename:"app.bin", listing:listing(alice.id,name),base64:"YWJj" });
  assert.equal((await publish("Canvas")).status,200);
  assert.equal((await publish("Other")).status,409);
  const other = await (await call(alice,{op:"allowance",namespace:alice.id},false)).json();
  assert.equal(other.limits.apps,2);
  assert.equal(other.usage.uploadsPerMinute,0);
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

test("independent HTTP publishers cross the former metadata and count ceilings on both stores", async t => {
  const db = catalogDb();
  t.after(db.close);
  const api = (actor, body, privatePages = true) => storeResponse(new Request("https://demo.test/try/store/api",
    body ? { method:"POST",headers:{origin:"https://demo.test","content-type":"application/json"},
      body:JSON.stringify(body) } : {}), db,actor,null,null,{privatePages});
  const body = (actor,name) => ({ op:"publish", filename:"app.bin", base64:"YWJj",
    listing:{...listing(actor.id,name),pages:Array.from({length:4},()=>({title:"Notes",markdown:"a".repeat(4800)}))} });
  const exec = db.sql.exec.bind(db.sql);
  db.sql.exec = (sql,...args) => {
    assert.doesNotMatch(sql,/count\(\*\) AS total,[\s\S]+FROM releases/i);
    return exec(sql,...args);
  };
  for (let i=0;i<15;i++) {
    const actor = { id:"u-"+i.toString(16).padStart(64,"0") };
    for (let j=0;j<20;j++) {
      const response = await api(actor,body(actor,"Drawing "+j));
      assert.equal(response.status,200);
    }
  }
  const added = await api(alice,body(alice,"Independent"));
  assert.equal(added.status,200);
  const id = (await added.json()).id;
  assert.equal((await (await api(alice,body(alice,"Independent"))).json()).id,id);
  const stats = exec("SELECT count(*) AS n,sum(length(CAST(manifest AS BLOB))) AS bytes FROM releases").toArray()[0];
  assert.equal(stats.n,301);
  assert.ok(stats.bytes>4*MiB);
  const window = await (await api(alice)).json();
  assert.equal(window.listings.filter(row=>row.namespace !== "id").length,40);
  const visible = await (await api(alice,{op:"allowance",namespace:alice.id})).json();
  assert.equal(visible.usage.apps,1);
  assert.equal(visible.usage.storageBytes,3);
  const indexed = await storeResponse(new Request("https://demo.test/try/store/api?page=1&q=independent"),
    db,alice,null,null,{privatePages:true});
  assert.equal((await indexed.json()).listings[0].id,id);
  const published = await api(bob,body(bob,"Public"),false);
  assert.equal(published.status,200);
  const publicId = (await published.json()).id;
  assert.equal((await (await api(bob,body(bob,"Public"),false)).json()).id,publicId);
  assert.equal((await api(bob,body(bob,"Private"))).status,200);
  const publicWindow = await (await api(bob, null, false)).json();
  assert.equal(publicWindow.listings.filter(row => row.namespace !== "id").length,40);
  assert.ok(publicWindow.window.nextCursor);
  db.sql.exec = exec;
});

test("scoped metadata and rollback stay bounded after removing the shared app limit", t => {
  const { catalog, db, save } = fixture(t);
  const large = (name,size) => db.transactionSync(()=>{
    const command = project(alice.id,name,1);
    command.listing.description = "x".repeat(size);
    return catalog.write(alice,command,now);
  });
  const {id} = large("Original",50000);
  const seq = catalog.releases(alice,id).versions[0].seq;
  save(alice,"Original",1);
  for (let i=0;i<10;i++) large("Large "+i,48000);
  assert.throws(()=>large("Additional",48000),{status:409});
  assert.throws(()=>large("Huge",65536),{status:413});
  assert.throws(()=>db.transactionSync(()=>catalog.rollback(alice,{id,seq},now)),{status:409});
  assert.equal(catalog.lookup(id).description,"Drawing");
  assert.ok(save(bob,"New namespace",1).id);
});

test("private grants page safely beyond 4096 total memberships and bound each individual list", async t => {
  const { db, catalog, save, grant } = fixture(t);
  const call = (actor, cursor, privatePages = true) => storeResponse(new Request("https://demo.test/try/store/api",
    { method:"POST",headers:{origin:"https://demo.test","content-type":"application/json"},
      body:JSON.stringify({op:"publisher_grants",cursor}) }), db,actor,null,null,{privatePages});
  db.transactionSync(()=>catalog.rows(`WITH RECURSIVE items(n) AS (
    VALUES(0) UNION ALL SELECT n+1 FROM items WHERE n<4095)
    INSERT INTO publishers(namespace,member)
      SELECT 'g-one',printf('u-%064x',n) FROM items`));
  grant(alice);
  grant(alice);
  grant(bob);
  assert.ok(save(alice,"Group app",1,group).id);
  assert.equal(catalog.one("SELECT count(*) AS n FROM publishers").n,4098);
  const first = catalog.storeWindow(admin);
  assert.equal(first.groups.length,1);
  assert.equal(first.groups[0].members.length,40);
  assert.ok(first.grantCursor);
  const second = await (await call(admin,first.grantCursor)).json();
  assert.equal(second.groups[0].members[0],"u-"+"28".padStart(64,"0"));
  assert.equal(second.groups[0].members.length,40);
  const members = new Set(first.groups[0].members);
  let cursor = first.grantCursor;
  while (cursor) {
    const page = catalog.publisherGrants(admin,cursor);
    const rows = page.groups.flatMap(g=>g.members);
    assert.ok(rows.length<=40);
    for (const member of rows) members.add(member);
    cursor = page.grantCursor;
  }
  assert.equal(members.size,4098);
  assert.equal((await call(alice,first.grantCursor)).status,403);
  assert.equal((await call(admin,first.grantCursor,false)).status,200);
  assert.equal((await call(alice,first.grantCursor,false)).status,403);
  assert.equal((await call({...admin,guest:true},first.grantCursor)).status,403);
  assert.equal((await call({...admin,apiToken:true},first.grantCursor)).status,403);
  assert.equal((await call(admin,"!")).status,400);
  assert.equal((await call(admin,btoa(JSON.stringify(["g-a",bob.id,"extra"])))).status,400);
  const another = {id:"u-"+"f".repeat(64)};
  db.transactionSync(()=>catalog.rows(`WITH RECURSIVE items(n) AS (
    VALUES(0) UNION ALL SELECT n+1 FROM items WHERE n<4095)
    INSERT INTO publishers(namespace,member)
      SELECT printf('g-membership-%d',n),? FROM items`,another.id));
  assert.throws(()=>grant(another),{status:409});
  grant(admin);
  assert.deepEqual(catalog.storeWindow(bob).namespaces,[bob.id,group]);
  assert.deepEqual(catalog.storeWindow(bob).groups,[]);
});
