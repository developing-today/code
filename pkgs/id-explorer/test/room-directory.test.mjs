import test from "node:test";
import assert from "node:assert/strict";
import {roomPath,roomResponse} from "../src/room-directory.mjs";

const origin="https://games.example", remote="https://other.example";
const key="u-"+"1".repeat(64);
const code="p1.cairn."+"b".repeat(32)+"."+"c".repeat(64)+".4";
function fixture(admit=()=>true) {
  const seats=new Map();
  const request=(method,body,params="",actor={id:key},upstream,from=origin)=>
    roomResponse(new Request(origin+roomPath+"?game=cairn&version=1"+params,
      {method,headers:{origin:from,"content-type":"application/json"},body:JSON.stringify(body)}),
      seats,actor,admit,remote,upstream);
  return {seats,request};
}
const offer={code,action:"publish",public:true};
test("Only fresh, authenticated, explicitly public Iroh seats can be listed",async()=>{
  const {request,seats}=fixture();
  for(const bad of [null,{...offer,public:false},...[code.replace("p1.","i1."),"l1.cairn."+"c".repeat(32),code.slice(0,-1)+"1",
    code.replace("cairn","go"),"https://bad.example/",code+"."].map(code=>({...offer,code}))])
    assert.equal((await request("POST",bad)).status,400);
  assert.equal((await request("POST",offer,"",null)).status,401);
  assert.equal((await request("POST",offer,"",{id:key},undefined,remote)).status,403);
  assert.equal(seats.size,0);
  assert.equal((await request("POST",offer)).status,200);
  assert.equal((await request("POST",offer,"",{id:"u-"+"2".repeat(64)})).status,409);
  const page=await (await request("GET")).json();
  assert.equal(page.rooms[0].code,code);
  assert.ok(!JSON.stringify(page).includes(key));
  assert.equal((await request("POST",{action:"withdraw",code})).status,200);
  assert.equal(seats.size,0);
  await request("POST",offer);
  seats.get(key).expires=Date.now()-1;
  assert.deepEqual((await (await request("GET")).json()).rooms,[]);
});
test("Federation is one hop, strips unknown fields and never falls back",async()=>{
  const {request}=fixture();
  let calls=0;
  const seat={code,ttlMs:30000};
  const upstream=(url,options)=>{
    calls++;
    assert.equal(url,remote+roomPath+"?game=cairn&version=1");
    assert.equal(options.credentials,"omit");
    assert.equal(options.redirect,"manual");
    assert.equal(options.headers,undefined);
    return Response.json({source:remote,game:"cairn",version:"1",rooms:[{...seat,name:"hidden"},seat,
      {...seat,code:code.replace("cairn","go")},{...seat,ttlMs:0}]});
  };
  const get=(host,read=upstream)=>request("GET",undefined,"&source="+host,null,read);
  assert.equal((await get("https://untrusted.example")).status,403);
  assert.equal(calls,0);
  const {rooms}=await (await get(remote)).json();
  assert.equal(rooms.length,1);
  assert.deepEqual(Object.keys(rooms[0]).sort(),["code","ttlMs"]);
  assert.equal(rooms[0].code,code);
  assert.ok(rooms[0].ttlMs>0 && rooms[0].ttlMs<=30000);
  assert.equal((await get(remote,()=>Response.json({source:origin,game:"cairn",version:"1",rooms:[]}))).status,502);
  assert.equal(calls,1);
  await request("POST",offer);
  assert.equal((await get(remote,()=>Response.redirect("https://bad.example"))).status,502);
  assert.equal((await get(remote,()=>Response.error())).status,502);
  assert.equal((await get(remote,()=>new Response("x".repeat(32769)))).status,502);
});
import { worker, signIn, origin as site } from "./launchpad-fixture.mjs";
test("Worker authorizes public rooms through the real account session",async t=>{
  const mf=await worker(t);
  const {cookie}=await signIn(mf);
  const url=site+roomPath+"?game=cairn&version=1";
  const post=cookie=>mf.dispatchFetch(url,{method:"POST",headers:{origin:site,cookie,
    "content-type":"application/json"},body:JSON.stringify(offer)});
  assert.equal((await post("")).status,401);
  assert.equal((await post(cookie)).status,200);
  const listing=await (await mf.dispatchFetch(url)).json();
  assert.equal(listing.rooms[0].code,code);
  assert.deepEqual((await (await mf.dispatchFetch(url+"2")).json()).rooms,[]);
});

test("Two independent Workers retrieve public seats without audience credentials",async t=>{
  const host=await worker(t);
  const {cookie}=await signIn(host);
  const path=roomPath+"?game=cairn&version=1";
  const posted=await host.dispatchFetch(site+path,{method:"POST",headers:{origin:site,cookie,
    "content-type":"application/json"},body:JSON.stringify(offer)});
  assert.equal(posted.status,200);
  let hits=0;
  const guest=await worker(t,null,{origin:site,fetch:async req=>{
    hits++;
    assert.equal(req.url,site+path);
    assert.equal(req.headers.get("cookie"),null);
    assert.equal(req.headers.get("authorization"),null);
    const r=await host.dispatchFetch(req.url);
    return new Response(await r.text(),{status:r.status,headers:{"content-type":"application/json"}});
  }});
  const response=await guest.dispatchFetch(remote+path+"&source="+encodeURIComponent(site),
    {headers:{cookie:"private=never",authorization:"Bearer never"}});
  assert.equal(hits,1);
  assert.equal(response.status,200);
  const page=await response.json();
  assert.equal(page.rooms[0].code,code);
  assert.equal(page.source,site);
});

test("posting quota cannot strand a public seat or let others withdraw it",async()=>{
  let budget=1;
  const {request,seats}=fixture(()=>budget-->0);
  const close={action:"withdraw",code};
  assert.equal((await request("POST",offer)).status,200);
  assert.equal((await request("POST",offer)).status,429);
  assert.equal((await request("POST",close,"",{id:"u-"+"2".repeat(64)})).status,429);
  assert.equal((await request("POST",{...close,code:code.replace("bbb","aaa")})).status,429);
  assert.equal(seats.size,1);
  assert.equal((await request("POST",close)).status,200);
  assert.equal(seats.size,0);
  assert.equal((await request("POST",offer)).status,429);
});
