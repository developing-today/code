import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import test from "node:test";
import {TOMBSTONE_SWEEP_STEP, routeSaves, saveInternal, savePath, serveSaves, sweepSaves} from "../src/save-objects.mjs";
import {catalogDb} from "./catalog-db.mjs";
import {worker, origin, signIn} from "./launchpad-fixture.mjs";

const bytes = text => new TextEncoder().encode(text);
const digest = data => createHash("sha256").update(data).digest("hex");
const encoded = command => encodeURIComponent(JSON.stringify(command));
const headers = {origin, "content-type":"application/octet-stream"};
const MiB = 1024 * 1024;

test("private save ingress requires the active account and never adds public objects", async t => {
  // Oracle: two independently signed-in sessions against a real Worker.
  const mf = await worker(t);
  const a = await signIn(mf), b = await signIn(mf);
  const url = origin + savePath;
  const send = async (fields, status = 200, body, user = a, extra = {}) => {
    const response = await mf.dispatchFetch(url, {
      method:"POST", body, headers:{
        ...headers, cookie:user.cookie, "x-id-save":encoded({owner:user.actor,kind:"sprite",...fields}), ...extra,
      },
    });
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    assert.equal(response.headers.has("access-control-allow-origin"), false);
    if (response.status !== status) assert.fail(response.status + " instead of " + status + " for " + fields.op);
    if (fields.op === "read" && response.ok) {
      assert.equal(response.headers.get("content-type"), "application/octet-stream");
      return new Uint8Array(await response.arrayBuffer());
    }
    return response.json();
  };
  const name = "custom/pilot #2 🌱";
  const payload = bytes("private artwork");
  const list = {op:"list"}, empty = {items:[],cursor:null};
  const write = {op:"write", name, base:null, hash:digest(payload)};
  assert.equal((await mf.dispatchFetch(origin + saveInternal)).status,404);
  assert.equal((await mf.dispatchFetch(url)).status,405);
  await send(write,401,payload,a,{cookie:"","x-private-owner":a.actor});
  await send(write,403,payload,a,{origin:"https://elsewhere.test"});
  await send(write,403,payload,a,{"content-type":"text/plain"});
  await send({...write,owner:b.actor},403,payload,a,{"x-private-owner":b.actor});
  await send(write,400,payload,a,{"x-id-save":"malformed%"});
  await send(write,400,payload,a,{"x-id-save":"x".repeat(8193)});
  for (const bad of [{op:"publish"},{kind:"login"},{name:""},{name:"x".repeat(513)},{name:"a\0b"},
    {name:"\ud800"},{base:undefined},{base:0},{base:"bad"},{hash:"0".repeat(64)}])
    await send({...write,...bad},400,payload);
  await send(list,413,payload);
  assert.deepEqual(await send(list), empty);
  const {item} = await send(write,200,payload);
  assert.equal(item.name,name);
  assert.equal(item.hash,write.hash);
  assert.equal(item.size,payload.length);
  assert.equal(item.deleted,false);
  assert.ok(Number.isSafeInteger(item.updated));
  assert.deepEqual(await send(list),{items:[item],cursor:null});
  const timed=await send({...list,includeServerTime:true});
  assert.deepEqual(timed.items,[item]);
  assert.ok(Number.isSafeInteger(timed.serverTime)&&timed.serverTime>=item.updated);
  await send({...list,includeServerTime:true,owner:b.actor},403);
  assert.deepEqual(await send(write,200,payload),{item});
  assert.deepEqual(await send(list,200,undefined,b),empty);
  const read = {op:"read",name,rev:item.rev};
  assert.deepEqual(await send(read),payload);
  assert.deepEqual(await send(read,409,undefined,b),{item:null});
  assert.deepEqual(await send({...read,kind:"app"},409),{item:null});
  await send({...read,owner:a.actor},403,undefined,b);
  const feed = await mf.dispatchFetch(origin + "/try/graph/api?feed=recent");
  assert.equal(feed.status,200);
  assert.deepEqual((await feed.json()).items,[]);

  const next = {...write,base:item.rev,hash:undefined};
  const second = (await send(next,200,bytes("other"))).item;
  assert.deepEqual(await send(write,409,payload),{item:second});
  assert.deepEqual(await send(read,409),{item:second});
  const remove = {op:"remove",name,base:second.rev};
  assert.deepEqual(await send({...remove,base:item.rev},409),{item:second});
  const removed = (await send(remove)).item;
  assert.equal(removed.deleted,true);
  assert.equal(removed.size,0);
  assert.equal(removed.hash,digest(""));
  assert.deepEqual(await send(remove),{item:removed});
  assert.deepEqual(await send(list),{items:[removed],cursor:null});
  assert.deepEqual(await send(write,409,payload),{item:removed});
  await send({...read,rev:removed.rev},404);
  const restored = (await send({...write,base:removed.rev},200,payload)).item;
  assert.notEqual(restored.rev,item.rev);
  assert.deepEqual(await send({...read,rev:restored.rev}),payload);

  // A large binary goes through R2 with the identical privacy contract.
  const bulk = new Uint8Array(MiB+4096).fill(217);
  const flight = {...write,kind:"flight",hash:digest(bulk)};
  // Keep the signed-in rejection on the HTTP bridge small. Exercise the
  // large, header-only rejection directly at the router below.
  await send({...flight,hash:"invalid"},400,payload);
  assert.deepEqual(await send({...list,kind:"flight"}),empty);
  const large = (await send(flight,200,bulk)).item;
  assert.equal(large.size,bulk.length);
  assert.equal(large.hash,digest(bulk));
  const get = {...read,kind:"flight",rev:large.rev};
  assert.deepEqual(await send(get,409,undefined,b),{item:null});
  assert.equal(digest(await send(get)),flight.hash);
  assert.deepEqual(await send({...list,kind:"flight"},200,undefined,b),empty);
  const afterUpload = await mf.dispatchFetch(origin + "/try/graph/api?feed=recent");
  assert.equal(afterUpload.status,200);
  assert.deepEqual((await afterUpload.json()).items,[]);
  const replaced = (await send({...write,kind:"flight",base:large.rev},200,payload)).item;
  assert.deepEqual(await send(get,409),{item:replaced});
  assert.deepEqual(await send({...get,rev:replaced.rev}),payload);
});

test("private save size and identity checks reject before reading a large body or selecting a tenant", async () => {
  // Miniflare can finish an early response while Undici is still writing
  // the body. A real Request here lets us also prove it remained unread.
  const actor = {id:"u-" + "a".repeat(64),guest:false};
  const store = {idFromName(){ assert.fail("Rejected save reached tenant selection"); }};
  const write = {owner:actor.id,kind:"flight",op:"write",name:"pilot",base:null};
  const bulk = new Uint8Array(MiB+4096).fill(217);
  async function reject(body,fields,status,error,size=body.byteLength) {
    const request = new Request(origin + savePath, {
      method:"POST", body, headers:{
        ...headers, "content-length":String(size), "x-id-save":encoded({...write,...fields}),
      },
    });
    const response = await routeSaves(request,store,actor);
    assert.equal(request.bodyUsed,false);
    assert.equal(response.status,status);
    assert.equal(response.headers.get("cache-control"),"private, no-store");
    assert.equal(response.headers.has("access-control-allow-origin"),false);
    assert.deepEqual(await response.json(),{error});
  }
  await reject(bulk.subarray(0,MiB+1),{},400,"Invalid save request.");
  await reject(bulk,{},400,"Invalid save request.");
  await reject(bulk,{owner:"u-" + "b".repeat(64)},403,"Save ID changed. Reload to continue.");
  // The declared limit is checked independently of the digest requirement.
  await reject(bulk,{hash:digest(bulk)},413,"Unexpected save size.",32*MiB+1);
});

function fixture(t, bucket) {
  const id = "u-" + "a".repeat(64);
  const storage = catalogDb();
  t.after(() => storage.close());
  let marker, alarm;
  Object.assign(storage, {
    put:async (key,value)=>{ marker=value; }, get:async ()=>marker,
    getAlarm:async ()=>alarm, setAlarm:async time=>{ alarm=time; }, deleteAlarm:async ()=>{ alarm=null; },
  });
  const state = {id:"private-saves-v1-"+id,storage};
  // One object stands in for the owner's saves, as for owners placed before
  // sharding (#27758), so record that placement before the first request.
  storage.sql.exec("CREATE TABLE IF NOT EXISTS save_placement (slot INTEGER PRIMARY KEY, mode TEXT NOT NULL)");
  storage.sql.exec("INSERT OR REPLACE INTO save_placement VALUES(1,'legacy')");
  const store = {
    idFromName:name=>name,
    get:tenant=>{
      assert.equal(tenant,state.id);
      return {fetch:(url,init)=>serveSaves(state,store,new Request(url,{...init,duplex:"half"}),bucket)};
    },
  };
  const send = async (fields, body, size=body?.byteLength??0) => {
    const header = encoded({owner:id,kind:"app",...fields});
    const request = new Request(origin + savePath, {method:"POST",body,
      headers:{...headers,"x-id-save":header,"content-length":String(size)}});
    const res = await routeSaves(request,store,{id,guest:false});
    const value = fields.op==="read" && res.ok ? new Uint8Array(await res.arrayBuffer()) : await res.json();
    return {status:res.status,...(value instanceof Uint8Array ? {value} : value)};
  };
  return {send,state,sql:storage.sql};
}

test("save pages, quotas and integrity are scoped to one immutable head", async t => {
  // Oracle: the sorted set of inserted names, including tombstones. SQL
  // damage and quota failures must leave the previous metadata untouched.
  const {send,sql} = fixture(t);
  const names = Array.from({length:207},(_,i)=>"space/"+i).sort();
  for (const name of [...names].reverse()) {
    const result = await send({op:"write",name,base:null},bytes(name));
    assert.equal(result.status,200);
  }
  const first = await send({op:"list"});
  assert.equal(first.items.length,200);
  const edit = {op:"remove",name:names[0],base:first.items[0].rev};
  assert.equal((await send(edit)).status,200);
  const second = await send({op:"list",cursor:first.cursor});
  assert.equal(second.cursor,null);
  assert.deepEqual([...first.items,...second.items].map(r=>r.name),names);
  const {rev,name} = second.items[0];
  const write = {op:"write",name,base:rev};
  assert.equal((await send(write,bytes("a"),32*MiB+1)).status,413);
  sql.exec("UPDATE save_usage SET bytes=?",512*MiB);
  assert.equal((await send(write,bytes(name+"more"))).status,413);
  assert.equal((await send({op:"read",rev,name})).status,200);
  sql.exec("UPDATE save_bodies SET data=? WHERE rev=?",bytes("x".repeat(name.length)).buffer,rev);
  assert.equal((await send({op:"read",rev,name})).status,503);
  const minute = Math.floor(Date.now()/60000);
  sql.exec("INSERT OR REPLACE INTO save_rates VALUES(?,2400,0),(?,2400,0)", minute, minute+1);
  assert.equal((await send({op:"list"})).status,429);
});

test("out-of-order large writes cannot replace the winner and only unreferenced objects are swept", async t => {
  // Oracle: the fast commit wins this forced interleaving. An R2 failure
  // leaves the exact winning bytes reachable until replaced.
  const slow = Promise.withResolvers(), entered = Promise.withResolvers();
  const objects = new Map();
  let broken = false;
  const bucket = {
    async put(key, stream, checksums) {
      const body = new Uint8Array(await new Response(stream).arrayBuffer());
      assert.ok(key.startsWith("launchpad-private/v1/"));
      assert.ok(!key.includes("secret name"));
      assert.equal(digest(body),Buffer.from(checksums.sha256).toString("hex"));
      if (body[0]===1) { entered.resolve(); await slow.promise; }
      const obj = {body,checksums,size:body.length};
      objects.set(key,obj);
      return obj;
    },
    get:async key=>objects.get(key),
    delete:async key=>{ if (broken) throw Error(); objects.delete(key); },
  };
  const {send,state} = fixture(t,bucket);
  const name = "secret name";
  const write = value=>{
    const body = new Uint8Array(MiB+10).fill(value);
    return send({op:"write",name,base:null,hash:digest(body)},body);
  };
  const waiting = write(1);
  await entered.promise;
  const {status,item} = await write(2);
  assert.equal(status,200);
  slow.resolve();
  assert.deepEqual(await waiting,{item,status:409});
  assert.equal(objects.size,2);
  const read = {op:"read",name,rev:item.rev};
  broken=true;
  await sweepSaves(state,bucket);
  assert.equal(objects.size,2);
  broken=false;
  await sweepSaves(state,bucket);
  assert.equal(objects.size,1);
  assert.equal(digest((await send(read)).value),item.hash);
  assert.equal((await send({op:"remove",name,base:item.rev})).status,200);
  await sweepSaves(state,bucket);
  assert.equal(objects.size,0);
  assert.equal(await state.storage.getAlarm(),null);
});

test("each sweep reclaims a bounded batch of aged tombstones and re-arms until none remain", async t => {
  // Oracle: a count of seeded tombstones. Every alarm stays within its step
  // and the alarm is cleared once the last batch is gone.
  const {send,state,sql} = fixture(t,{delete:async ()=>{}});
  assert.equal((await send({op:"write",name:"keep",base:null},bytes("keep"))).status,200);
  await state.storage.put("private-save-tenant",true);
  const total = TOMBSTONE_SWEEP_STEP*2 + 5, aged = Date.now() - 400*24*3600*1000;
  const rows = Array.from({length:total},(_,i)=>`('app','gone/${i}','00000000-0000-4000-9000-${String(i).padStart(12,"0")}',NULL,'${digest(new Uint8Array())}',0,${aged},1)`);
  for (let i = 0; i < rows.length; i += 1000)
    sql.exec(`INSERT INTO save_heads(kind,name,rev,prior,hash,size,updated,deleted) VALUES ${rows.slice(i,i+1000).join(",")}`);
  sql.exec("UPDATE save_usage SET names = names + ?", total);
  const left = () => sql.exec("SELECT count(*) AS n FROM save_heads WHERE deleted=1").toArray()[0].n;
  const counts = [];
  for (let sweep = 0; sweep < 4 && left() > 0; sweep++) {
    const now = Date.now();
    assert.equal(await sweepSaves(state,{delete:async ()=>{}},now),true);
    counts.push(left());
    if (left() > 0) assert.equal(await state.storage.getAlarm(), now + 60000);
  }
  assert.deepEqual(counts,[total - TOMBSTONE_SWEEP_STEP, 5, 0]);
  assert.equal(await state.storage.getAlarm(),null);
  assert.equal((await send({op:"quota"})).quota.tombstones,0);
});
