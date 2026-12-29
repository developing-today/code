import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { digest } from "../graph/pack.mjs";
import { Catalog } from "../src/catalog.mjs";
import { storeCatalog, storeResponse } from "../src/store.mjs";
import { sweepPackages } from "../src/r2.mjs";
import { catalogDb } from "./catalog-db.mjs";

const MiB = 1048576;
const origin = "https://store.test";
const url = origin + "/try/store/api";
const alice = { id:"u-" + "a".repeat(64), admin:false };
const bob = { id:"u-" + "b".repeat(64), admin:false };
const curator = { id:"u-" + "c".repeat(64), admin:true };
const guest = { id:"u-" + "0".repeat(64), guest:true };
const file = Buffer.alloc(MiB + 3, 112);
const sha256 = createHash("sha256").update(file).digest("hex");
const listing = { namespace:alice.id, name:"Art / 遊", kind:"app", primaryGenre:"creative", description:"Drawing",
  version:"2", topology:"local", platforms:["Web"] };
const prepare = { op:"prepare", listing, size:file.length, sha256, filename:"a.zip" };
const small = { op:"publish", listing:{...listing,version:"1"}, filename:"a.bin", base64:"YWJj" };

function setup(t) {
  const db = catalogDb();
  t.after(db.close);
  const objects = new Map();
  let alarm = null;
  db.getAlarm = async () => alarm;
  db.setAlarm = async n => { alarm = n; };
  const bucket = {
    async put(key, stream, {sha256}) {
      assert.ok(stream instanceof ReadableStream);
      const bytes = Buffer.from(await new Response(stream).arrayBuffer());
      if (!createHash("sha256").update(bytes).digest().equals(Buffer.from(sha256))) throw new Error("checksum");
      objects.set(key, {bytes,sha256});
      return {size:bytes.length};
    },
    async delete(key) { objects.delete(key); },
    async get(key) {
      const obj = objects.get(key);
      return obj && { size:obj.bytes.length, checksums:{sha256:obj.sha256}, body:new Response(obj.bytes).body };
    },
  };
  const call = (command, actor=alice, store=bucket) => storeResponse(new Request(url, command ? {
    method:"POST", headers:{origin,"content-type":"application/json"}, body:JSON.stringify(command),
  } : {}), db,actor,null,store);
  const put = (upload, actor=alice, bytes=file, source=origin) => storeResponse(
    new Request(url+"?upload="+upload, { method:"PUT",
      headers:{origin:source,"content-length":String(bytes.length),"content-type":"application/octet-stream"},
      body:bytes,
    }),db,actor,null,bucket);
  const start = async (cmd=prepare) => {
    const response = await call(cmd);
    assert.equal(response.status,200);
    const {upload} = await response.json();
    assert.ok(upload);
    return upload;
  };
  return {call,put,start,bucket,db,objects};
}

function journal(db, hash) {
  const rows = new Map();
  const catalog = new Catalog(db.sql, [], { localPackageDecision: id => rows.get(id) });
  function record(action, previous = null, override = {}) {
    const id = digest(Uint8Array.of(rows.size));
    rows.set(id, { id, operator: curator.id, local: true, scope: "object", sha256: hash,
      rationale: "abusive-content", action, previous, ...override });
    return id;
  }
  return { record, catalog, apply: id => db.transactionSync(() => catalog.applyPackageDecision(id)) };
}

test("object suspension removes all matching publisher packages from cached GET, direct access and rollback", async t => {
  const { db, call } = setup(t);
  const hash = createHash("sha256").update("abc").digest("hex");
  const { record, apply, catalog } = journal(db, hash);
  const { id } = await (await call(small)).json();
  const other = await (await call({ ...small, listing: { ...small.listing, namespace: bob.id } }, bob)).json();
  const seq = catalog.releases(alice, id).versions[0].seq;
  assert.equal((await call({ op: "alias", alias: "paper", id }, curator)).status, 200);
  const get = async () => (await call(null, guest)).json();
  assert.equal((await get()).aliases.paper, id);
  const stop = record("suspend");
  for (const bad of [record("file"), record("annotate"), record("suspend", null, { local: false }),
    record("suspend", null, { scope: "name" }), record("suspend", null, { rationale: "" }),
    record("suspend", null, { operator: "" })]) assert.throws(() => apply(bad), { status: 403 });
  assert.throws(() => new Catalog(db.sql, []).applyPackageDecision(stop), { status: 403 });
  assert.equal((await call({ op: "applyPackageDecision", id: stop }, curator)).status, 400);
  assert.throws(() => db.transactionSync(() => {
    catalog.applyPackageDecision(stop);
    throw Error("rollback");
  }), /rollback/);
  assert.equal((await get()).aliases.paper, id);
  assert.equal(await (await call({ op: "download", id }, guest)).text(), "abc");
  assert.equal(apply(stop), true);
  assert.equal(apply(stop), false);
  const snapshot = await get();
  assert.equal(snapshot.aliases.paper, undefined);
  assert.equal(JSON.stringify(snapshot).includes(stop), false);
  const reopened = new Catalog(db.sql, []);
  for (const app of [id, other.id]) {
    assert.equal(snapshot.listings.some(row => row.id === app), false);
    assert.throws(() => reopened.lookup(app), { status: 404 });
    for (const op of ["open", "download"]) assert.equal((await call({ op, id: app }, guest)).status, 404);
    assert.equal((await call({ op: "ping", id: app, shard: 1 }, bob)).status, 404);
  }
  assert.equal((await call({ ...small, listing: { ...small.listing, name: "Copy" } })).status, 403);
  assert.equal((await call({ op: "hide", id: other.id, hidden: true }, curator)).status, 200);
  assert.equal((await call({ ...small, base64: "ZGVm" })).status, 200);
  assert.equal(await (await call({ op: "download", id }, guest)).text(), "def");
  assert.equal((await call({ op: "rollback", id, seq })).status, 403);
  assert.throws(() => apply(record("restore")), { status: 409 });
  assert.equal(apply(record("restore", stop)), true);
  assert.throws(() => apply(stop), { status: 409 });
  assert.equal((await call({ op: "rollback", id, seq })).status, 200);
  assert.equal(await (await call({ op: "download", id }, guest)).text(), "abc");
  assert.equal((await call({ op: "download", id: other.id }, guest)).status, 404);
  assert.equal((await get()).aliases.paper, id);
});

test("R2 does not deliver or count a read across suspension, even after immediate restoration", async t => {
  const { db, start, put, call, bucket } = setup(t);
  const { id } = await (await put(await start())).json();
  const { apply, record } = journal(db, sha256);
  const download = () => call({ op: "download", id }, guest);
  const get = bucket.get;
  let cancelled = false;
  bucket.get = async key => {
    const result = await get(key);
    const stop = record("suspend");
    apply(stop);
    apply(record("restore", stop));
    return { ...result, body: new ReadableStream({ cancel() { cancelled = true; } }) };
  };
  assert.equal((await download()).status, 409);
  assert.equal(cancelled, true);
  assert.equal((await (await call()).json()).listings.find(row => row.id === id).downloads, 0);
  bucket.get = get;
  assert.deepEqual(Buffer.from(await (await download()).arrayBuffer()), file);
  const pending = await start();
  const prior = db.sql.exec("SELECT decision FROM package_decisions WHERE sha256=?", sha256).toArray()[0];
  apply(record("suspend", prior.decision));
  assert.equal((await put(pending)).status, 403);
  bucket.get = assert.fail;
  assert.equal((await download()).status, 404);
});

test("oracle: inline and streamed versions preserve listing identity and round-trip verified bytes",async t=>{
  const {call,put,start,objects,db} = setup(t);
  const first = await (await call(small)).json();
  const {id} = first;
  const catalog = storeCatalog(db);
  const placement = catalog.getPlacement(id);
  assert.equal(placement.id,id);
  assert.deepEqual(first,{id,placement});
  const download = {op:"download",id};
  const upload = await start();
  assert.ok(await db.getAlarm());
  assert.equal((await call(prepare)).status,409);
  assert.equal((await call(small)).status,409);
  assert.equal(await (await call(download)).text(),"abc");
  assert.equal((await put(upload,bob)).status,409);
  assert.equal((await put(upload,alice,file,"https://other.test")).status,403);
  assert.equal((await put(upload,alice,file.subarray(3))).status,400);
  assert.deepEqual(await (await put(upload)).json(),first);
  assert.equal((await put(upload)).status,409);
  const response = await call(download,guest);
  assert.equal(response.headers.get("content-type"),"application/octet-stream");
  assert.match(response.headers.get("content-disposition"),/^attachment/);
  assert.deepEqual(Buffer.from(await response.arrayBuffer()),file);
  const data = await (await call(null,guest)).json();
  const row = data.listings.find(item=>item.id===id);
  assert.equal(data.maxPackageBytes,64*MiB);
  assert.equal(row.size,file.length);
  assert.equal(row.sha256,sha256);
  assert.equal(row.downloads,2);
  assert.deepEqual(row.cabinetPlacement,placement);
  assert.ok(!JSON.stringify(data).includes(upload));
  assert.equal(objects.size,1);
  assert.deepEqual(await (await call(small)).json(),first);
  assert.deepEqual(catalog.getPlacement(id),placement);
  assert.equal(catalog.cabinetHistory(id).history.length,1);
  assert.equal(objects.size,0);
  assert.equal(await (await call(download)).text(),"abc");
});

test("oracle: anonymous readers have no grant, publication, lease, or administrative rights",async t=>{
  const {call,put,start} = setup(t);
  const grant = {op:"grant",namespace:"g-art",member:alice.id};
  await call(grant,curator);
  const view = await (await call(null,guest)).json();
  assert.deepEqual(view.namespaces,[]);
  assert.deepEqual(view.groups,[]);
  assert.equal(view.actor.admin,false);
  for (const op of ["ping","leave","alias","grant","revoke","feature","prepare","publish"]) {
    assert.equal((await call({...prepare,op},guest)).status,403);
  }
  const upload = await start();
  assert.equal((await put(upload,guest)).status,403);
  assert.equal((await call(prepare,bob)).status,403);
  assert.equal((await call({...prepare,filename:"../x"})).status,400);
  assert.equal((await call(prepare,alice,null)).status,503);
  assert.equal((await (await call(null,alice,null)).json()).maxPackageBytes,MiB);
});

test("oracle: invalid checksums and revoked group access cannot promote a pending upload",async t=>{
  const {call,put,start,objects,bucket} = setup(t);
  const id = (await (await call(small)).json()).id;
  const wrong = await start({...prepare,sha256:"0".repeat(64)});
  assert.equal((await put(wrong)).status,422);
  assert.equal(await (await call({op:"download",id})).text(),"abc");
  const grant = {op:"grant",namespace:"g-art",member:alice.id};
  await call(grant,curator);
  const key = await start({...prepare,listing:{...listing,namespace:"g-art"}});
  const original = bucket.put;
  bucket.put = async (...args)=>{
    assert.equal((await put(key)).status,409);
    await call({...grant,op:"revoke"},curator);
    return original(...args);
  };
  assert.equal((await put(key)).status,403);
  assert.equal(objects.size,0);
  const data = await (await call()).json();
  assert.ok(!data.listings.some(item=>item.namespace==="g-art"));
});

test("oracle: missing objects never count, and alarm retries retain only the current release",async t=>{
  const {call,put,start,objects,bucket,db} = setup(t);
  const {id} = await (await put(await start())).json();
  const download = {op:"download",id};
  const get = bucket.get;
  bucket.get = async ()=>null;
  assert.equal((await call(download)).status,503);
  bucket.get = get;
  const del = bucket.delete;
  bucket.delete = async ()=>{ throw new Error("retry"); };
  await put(await start());
  assert.equal(objects.size,2);
  assert.equal((await (await call()).json()).listings.find(item=>item.id===id).downloads,0);
  bucket.delete = del;
  const pending = await start();
  await sweepPackages(db,bucket,Date.now()+31*60000);
  assert.equal((await put(pending)).status,409);
  assert.equal(objects.size,1);
  assert.deepEqual(Buffer.from(await (await call(download)).arrayBuffer()),file);
});

test("oracle: admission bounds include reserved storage and recover on expiry",async t=>{
  const {call,db,bucket} = setup(t);
  for (const size of [0,MiB,64*MiB+1,MiB+1.5]) assert.equal((await call({...prepare,size})).status,413);
  const reserve = (i,actor=alice)=>call({...prepare,listing:{...listing,namespace:actor.id,name:String(i)},size:64*MiB},actor);
  assert.equal((await reserve(1)).status,200);
  assert.equal((await reserve(2)).status,200);
  assert.equal((await reserve(3)).status,409);
  assert.equal((await reserve(4,bob)).status,200);
  await sweepPackages(db,bucket,Date.now()+31*60000);
  assert.equal((await reserve(1)).status,200);
});
