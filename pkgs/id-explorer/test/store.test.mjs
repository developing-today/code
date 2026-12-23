import assert from "node:assert/strict";
import { test } from "node:test";
import { storeActor, storeResponse, manifest } from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

const origin = "https://id.test";
const owner = "owner@example.org";
const member = "artist@example.org";
const input = {kind:"app",name:"棋 / Board",description:"Play together",platforms:["Web"],version:"1",topology:"local",primaryGenre:"board"};

test("oracle: only allowlisted humans can publish and only the owner curates",async t=>{
  assert.equal(await storeActor("issuer/subject", undefined, owner),null);
  assert.equal(await storeActor("issuer/subject", member, owner),null);
  assert.equal((await storeActor("issuer/subject", owner, owner)).admin,true);
  const actor = await storeActor("issuer/subject", member, owner, member);
  assert.deepEqual(await storeActor("issuer/subject", member.toUpperCase(), owner, member),actor);
  assert.equal(actor.admin,false);
  assert.equal(await storeActor(null, member, owner, member), null);
  assert.notEqual((await storeActor("issuer/other", member, owner, member)).id, actor.id);
  const db = catalogDb();
  t.after(db.close);
  const call = (c,source=origin) => storeResponse(new Request(origin+"/try/store/api",c ? {
    method:"POST",headers:{origin:source,"content-type":"application/json"},body:JSON.stringify(c)
  } : {}),db,actor,{fetch:()=>new Response(null,{status:404})});
  const listing = {...input, namespace:actor.id, featured:true, id:"flight", asset:"/try/", downloads:100};
  const command = {op:"publish",listing,filename:"release.html",base64:"YWJj"};
  assert.equal((await call(command,"https://elsewhere.test")).status,403);
  assert.equal((await call({...command,filename:"a\nb"})).status,400);
  assert.equal((await call({...command,base64:"!"})).status,400);
  const {id} = await (await call(command)).json();
  assert.ok(id && id !== "flight");
  assert.equal((await call({op:"feature",id,admin:true,featured:true})).status,403);
  const res = await call({op:"download",id});
  assert.equal(res.headers.get("content-type"),"application/octet-stream");
  assert.match(res.headers.get("content-disposition"),/^attachment/);
  assert.equal(await res.text(),"abc");
  assert.equal((await call({op:"download",id:"bill-split"})).status,503);
  const {listings} = await (await call()).json();
  assert.equal(listings.find(x=>x.id==="bill-split").downloads,0);
  assert.equal(listings.find(x=>x.id==="table-workshop").launch,"/try/tables/");
  for (const id of ["bill-split","recipe-scaler","unit-price","savings-goal","sale-price","trip-cost","shift-hours","floor-pack","drive-time","power-cost","focus-blocks","reading-pace","print-fit","paint-plan"]) {
    const matching = listings.filter(x=>x.id===id);
    assert.equal(matching.length,1,id);
    assert.equal(matching[0].launch,"/try/#"+id);
  }
  const x = listings.find(x=>x.id===id);
  assert.equal(x.featured,false);
  assert.equal(x.asset,undefined);
  assert.equal(x.downloads,1);
  assert.equal(x.sha256,"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
});
test("the bundled Workshop download points to the offline file", async t=>{
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/subject",owner,owner);
  const res = await storeResponse(new Request(origin+"/try/store/api",{
    method:"POST",headers:{origin,"content-type":"application/json"},body:JSON.stringify({op:"download",id:"table-workshop"}),
  }),db,actor,{fetch:req=>new Response(new URL(req.url).pathname)});
  assert.equal(res.status,200);
  assert.equal(await res.text(),"/try/tables.download");
  assert.match(res.headers.get("content-disposition"), /ID-Tables\.html$/);
});

test("oracle: manifest limits, server targets and HTTPS links are enforced at the host",()=>{
  const listing = {...input,namespace:"g-art"};
  for (const extra of [{image:"data:,x"},{video:"file:///x"},{launch:"javascript:0"},
    {platforms:[]},{minFps:60,recommendedFps:30},{tickRate:-1},{shards:2},
    {topology:"sharded"},{pages:Array(6).fill({title:"x",markdown:"x"})},
    {primaryGenre:undefined},{primaryGenre:""},{primaryGenre:"BOARD"},
    {primaryGenre:"__proto__"},{genres:"board"},{genres:["BAD"]}]) {
    assert.throws(()=>manifest({...listing,...extra}),{status:400});
  }
  const ok = manifest({...listing,topology:"sharded",shards:25,genres:["strategy","board","strategy"]});
  assert.equal(ok.shards,25);
  assert.equal(ok.primaryGenre,"board");
  assert.deepEqual(ok.genres,["board","strategy"]);
});
