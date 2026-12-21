import assert from "node:assert/strict";
import test from "node:test";
import { pagesResponse, visiblePageActivity } from "../src/pages.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { origin, worker } from "./launchpad-fixture.mjs";

const alice = "u-"+"a".repeat(64), bob = "u-"+"b".repeat(64), cam = "u-"+"c".repeat(64);
const client = "c".repeat(32), other = "d".repeat(32);
const create = {op:"create",title:"Orchard",scope:"personal",write:"owner"};
const insert = (text, from = 1) => ({
  stepType:"replace",from,to:from,slice:{content:[{type:"text",text}]},
});
function fixture(t) {
  const db = catalogDb();
  t.after(db.close);
  async function send(id, command, status=200, headers={}) {
    const body = JSON.stringify({actor:id,...command});
    const r = await pagesResponse(new Request(origin+"/try/pages/api",{method:"POST",
      headers:{origin,"content-type":"application/json","content-length":String(Buffer.byteLength(body)),...headers},
      body}), db, {actor:async()=>({id,guest:!id})}, ()=>true);
    const data = await r.json();
    assert.equal(r.status,status,JSON.stringify(data).slice(0,300));
    assert.match(r.headers.get("cache-control"),/no-store/);
    return data;
  }
  return {db,send};
}

test("oracle: only the release certificate gets an HTTPS application association",async t=>{
  const mf = await worker(t);
  const response = await mf.dispatchFetch(origin+"/.well-known/assetlinks.json",{redirect:"manual"});
  assert.equal(response.status,200);
  assert.match(response.headers.get("content-type"),/application\/json/);
  assert.deepEqual(await response.json(),[{
    relation:["delegate_permission/common.handle_all_urls"],
    target:{namespace:"android_app",package_name:"today.developing.id.launchpad",
      sha256_cert_fingerprints:["9F:01:E7:29:F5:6F:FC:9C:BC:5B:DF:5C:9E:B6:16:C6:6A:99:D2:CA:7D:1D:B7:E8:7D:8D:F9:22:6E:87:DB:A5"]},
  }]);
});

test("oracle: direct grants, forks and subjects are filtered by the current viewer",async t=>{
  const {db,send} = fixture(t);
  await send(null,create,403);
  await send(alice,create,403,{origin:"https://elsewhere.invalid"});
  await send(bob,{...create,actor:alice},409);
  await send(alice,{...create,write:"public"},400);
  const {page:{id,policy}}=await send(alice,{...create,readers:[cam],writers:[bob]});
  const open = {op:"open",id};
  const write = {op:"sync",id,version:0,client,steps:[insert("Shared")]};
  assert.equal((await send(cam,open)).page.canEdit,false);
  assert.equal((await send(cam,write,403)).viewer,cam);
  const result=await send(bob,write);
  assert.equal(result.page.version,1);
  assert.ok(!("writers" in result.page));
  await send(null,open,404);
  assert.equal((await send(null,{op:"list"})).pages.length,0);
  assert.deepEqual(visiblePageActivity(db,null,bob),[]);
  const fork=(await send(cam,{op:"fork",id,title:"Personal copy",scope:"public"})).page;
  assert.equal(fork.scope,"personal");
  assert.equal(fork.source,id);
  const copy={op:"open",id:fork.id};
  await send(alice,copy,404);
  const access={...create,op:"access",id,policy};
  await send(bob,access,403);
  await send(alice,access);
  await send(alice,access,409);
  await send(cam,open,404);
  await send(bob,{...write,version:1},404);
  const mine=await send(cam,copy);
  assert.equal(mine.page.source,null);
  assert.equal(mine.doc.content[0].content[0].text,"Shared");
  assert.equal((await send(cam,{op:"list",q:"COPY"})).pages.length,1);
  await send(cam,{op:"delete",id:fork.id,policy:fork.policy});
  await send(cam,copy,404);
  assert.deepEqual(visiblePageActivity(db,cam,cam),[]);
});

test("oracle: conflicting clients pull committed steps, retries cannot double-apply, failed batches roll back",async t=>{
  const {send}=fixture(t);
  const {page:{id}}=await send(alice,{...create,scope:"public",write:"public"});
  const sync = {op:"sync",id,client,version:0};
  const first = {...sync,steps:[insert("one")]};
  assert.deepEqual((await send(alice,first)).clients,[client]);
  assert.equal((await send(alice,first)).version,1);
  const conflict=await send(bob,{...sync,steps:[insert("two")]});
  assert.equal(conflict.version,1);
  assert.notEqual(conflict.clients[0],client);
  assert.deepEqual(conflict.steps,first.steps);
  await send(bob,{...sync,client:other,version:1,steps:[insert(" two",4)]});
  const head={...sync,version:2};
  await send(alice,{...head,cursor:{anchor:3,head:4}});
  const peek=await send(bob,{...head,client:other});
  // Another tab with the same raw client ID must not hide Alice's selection.
  assert.deepEqual(peek.peers.map(p=>p.id).sort(),[alice,bob]);
  const caret=peek.peers.find(p=>p.id===alice && p.client===client);
  assert.equal(caret.anchor,3);
  assert.equal(caret.head,4);
  await send(bob,{...head,steps:[insert("lost"),insert("invalid",200)]},400);
  const unsafe={stepType:"addMark",from:1,to:3,mark:{type:"link",attrs:{href:"javascript:void(0)"}}};
  await send(bob,{...head,steps:[unsafe]},400);
  await send(null,{...head,steps:[insert("oops")]},403);
  const view=await send(null,{op:"open",id});
  assert.equal(view.page.version,2);
  assert.equal(view.doc.content[0].content[0].text,"one two");
});

test("oracle: republishing never grants access to the prior step log or stale private presence",async t=>{
  const {send}=fixture(t);
  const {page:{id,policy}}=await send(alice,create);
  const sync = {op:"sync",id,version:0,client};
  await send(alice,{...sync,steps:[insert("draft"),{stepType:"replace",from:1,to:6}]});
  await send(alice,{...create,op:"access",id,policy,scope:"public"});
  const reset = await send(null,sync,409);
  assert.equal(reset.reset,true);
  const view = await send(null,{op:"open",id});
  assert.equal(JSON.stringify(view).includes("draft"),false);
  assert.deepEqual(view.peers,[]);
});

test("oracle: pending steps and private cursor leases cannot cross a sharing change",async t=>{
  const {send}=fixture(t);
  const {page:{id,policy}}=await send(alice,{...create,writers:[bob]});
  const sync={op:"sync",id,client,version:0,policy,cursor:{anchor:1,head:1}};
  await send(bob,sync);
  const {page}=await send(alice,{...create,op:"access",id,policy,scope:"public",writers:[bob]});
  assert.equal(page.version,0);
  for (const seen of [policy,undefined,null,0,page.policy+1]) {
    assert.equal((await send(bob,{...sync,policy:seen,steps:[insert("Private")]},409)).reset,true);
  }
  await send(bob,sync);
  const view=await send(null,{op:"open",id});
  assert.deepEqual(view.peers,[]);
  assert.equal(JSON.stringify(view).includes("Private"),false);
  assert.equal((await send(bob,{...sync,policy:page.policy,steps:[insert("Reviewed")]})).version,1);
});

test("oracle: membership removal evicts cursors, blocks polling and overrides named writers",async t=>{
  const {db,send}=fixture(t),group=crypto.randomUUID();
  await send(alice,{op:"list"});
  db.sql.exec("INSERT INTO circles VALUES(?,?,?)",group,alice,"Birch");
  for(const id of [alice,bob])db.sql.exec("INSERT INTO circle_members VALUES(?,?)",group,id);
  const {page:{id}}=await send(alice,{...create,scope:"group",group,writers:[bob]});
  const sync={op:"sync",id,client,version:0};
  await send(bob,{...sync,cursor:{anchor:1,head:1}});
  assert.equal((await send(alice,{...sync,client:other})).peers.length,1);
  db.sql.exec("DELETE FROM circle_members WHERE actor=?",bob);
  await send(bob,sync,404);
  assert.deepEqual((await send(alice,{...sync,client:other})).peers,[]);
  assert.deepEqual(visiblePageActivity(db,bob,alice),[]);
  assert.equal((await send(bob,{op:"list"})).pages.length,0);
});
