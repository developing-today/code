import assert from "node:assert/strict";
import { test } from "node:test";
import { dockFrame, routeHaven, serveHaven } from "../src/haven.mjs";
import { catalogDb } from "./catalog-db.mjs";

const now=1_800_000_000_000;
const join=version=>({op:"join",pet:1,version});
const tag=res=>res.headers.get("etag");

// Oracle: a warm conditional read must represent the same JSON as a cold
// SQLite read. An invalidated projection must return the complete new view.
test("validators isolate dock, guest, visitor, owner, clock and commit boundaries",async t=>{
  const db=catalogDb(), other=catalogDb();
  t.after(db.close);
  t.after(other.close);
  for (const store of [db,other]) {
    assert.equal(dockFrame(store,"Alice",join(0),now).status,200);
    assert.equal(dockFrame(store,"Bob",join(1),now).status,200);
  }
  const read=(id,validator,ms=0)=>dockFrame(db,id,null,now+ms,validator);
  const alice=tag(read("Alice"));
  assert.ok(alice && alice.length<=128 && !alice.includes("Alice"));
  const unchanged=read("Alice",alice);
  assert.equal(unchanged.status,304);
  assert.equal(unchanged.body,null);
  assert.equal(tag(unchanged),alice);
  assert.equal(unchanged.headers.get("cache-control"),"private, no-store");
  assert.equal(dockFrame(other,"Alice",null,now,alice).status,200);
  for (const [id,seat] of [["Bob",2],["Cara",0],["",0]]) {
    const response=read(id,alice);
    assert.equal(response.status,200);
    const view=await response.json();
    assert.equal(view.signedIn,!!id);
    assert.equal(view.me?.id??0,seat);
    assert.doesNotMatch(JSON.stringify(view.members),/Alice|Bob|owner|stock|energy|refill/);
    assert.deepEqual(view,await dockFrame({...db},id,null,now).json());
  }
  assert.equal(read("",tag(read("Cara"))).status,200);
  const gathered=dockFrame(db,"Alice",{version:2,op:"gather",good:0},now,alice);
  assert.equal(gathered.status,200);
  assert.equal(read("Alice",alice).status,200);
  const spent=tag(gathered);
  const guest=tag(read(""));
  assert.equal(read("Alice",spent,999).status,304);
  assert.equal((await read("Alice",spent,1000).json()).me.refill,59);
  assert.equal((await read("Alice",spent,60_000).json()).me.energy,6);
  assert.equal(read("",guest,299_999).status,304);
  const expired=read("",guest,300_000);
  assert.ok((await expired.json()).members.every(p=>!p.recent));
  assert.equal(read("",tag(expired),300_001).status,304);
  assert.ok((await read("",tag(expired),1).json()).members.every(p=>p.recent));
  const before=tag(read("Alice"));
  assert.equal(dockFrame(db,"Alice",join(0),now,before).status,409);
  assert.equal(read("Alice",before).status,304);
  const exec=db.sql.exec;
  db.sql.exec=(query,...args)=>{
    if (query.startsWith("INSERT")) throw Error("write failed");
    return exec(query,...args);
  };
  assert.throws(()=>dockFrame(db,"Alice",{version:3,op:"gift",to:2,good:0},now),/write failed/);
  db.sql.exec=exec;
  const after=await read("Alice",before).json();
  assert.deepEqual(after.me.stock,[2,1,1]);
  assert.equal(after.version,3);
});

// Oracle: every original and new dock accepts exactly 64 different accounts.
// The next founder, a stale writer and an out-of-range dock fail. A complete
// conditional sweep must transfer no body bytes and execute no SQL.
// This is a sequential in-process workload, excluding identity and network.
test("4,096 synthetic residents join, refresh and exchange supplies across 64 docks",async t=>{
  let queries=0,fullBytes=0;
  const shards=new Map();
  const store={
    idFromName:n=>n,
    get(id) {
      if (!shards.has(id)) {
        const storage=catalogDb(), exec=storage.sql.exec;
        t.after(storage.close);
        storage.sql.exec=(...args)=>{queries++;return exec(...args);};
        shards.set(id,{id,storage});
      }
      return {fetch:(url,init)=>serveHaven(shards.get(id),store,new Request(url,init))};
    },
  };
  const origin="https://id.test";
  const call=(dock,seat,order,validator)=>{
    const body=order && JSON.stringify(order);
    const headers=order ? {origin,"content-type":"application/json","content-length":String(body.length)}
      : validator ? {"if-none-match":validator} : {};
    const request=new Request(origin+"/try/haven/api?dock="+dock,{method:order?"POST":"GET",headers,body});
    return routeHaven(request,store,{id:"resident-"+dock+"-"+seat});
  };
  for (const invalid of [0,65,"01","-1","1e1"]) assert.equal((await call(invalid,1)).status,400);
  assert.equal(shards.size,0);
  const residents=[];
  const start=performance.now();
  for (let dock=1;dock<=64;dock++) {
    for (let seat=1;seat<=64;seat++) {
      const res=await call(dock,seat,join(seat-1));
      assert.equal(res.status,200);
      assert.equal((await res.json()).me.id,seat);
      residents.push({dock,seat});
    }
    assert.equal((await call(dock,65,join(64))).status,409);
  }
  const joined=performance.now();
  assert.equal(shards.size,64);
  const before=queries;
  for (const p of residents) {
    const res=await call(p.dock,p.seat);
    p.validator=tag(res);
    const text=await res.text();
    const view=JSON.parse(text);
    assert.equal(view.members.length,64);
    assert.equal(view.me.id,p.seat);
    assert.equal(view.version,64);
    fullBytes+=Buffer.byteLength(text);
  }
  const full=performance.now();
  for (const p of residents) {
    const res=await call(p.dock,p.seat,null,p.validator);
    assert.equal(res.status,304);
    assert.equal(res.body,null);
  }
  const idle=performance.now();
  assert.equal(queries,before);
  for (let dock=1;dock<=64;dock++) {
    const gift={version:64,op:"gift",to:2,good:1};
    const pair=residents.slice((dock-1)*64,(dock-1)*64+2);
    const sent=await call(dock,1,gift,pair[0].validator);
    assert.deepEqual((await sent.json()).me.stock,[1,0,1]);
    assert.equal((await call(dock,1,gift)).status,409);
    const updated=await call(dock,2,null,pair[1].validator);
    assert.deepEqual((await updated.json()).me.stock,[1,2,1]);
  }
  console.log("HAVEN SQLITE",JSON.stringify({
    residents:residents.length,docks:shards.size,joinMs:Math.round(joined-start),
    fullMs:Math.round(full-joined),fullBytes,idleMs:Math.round(idle-full),idleBytes:0,idleQueries:0,
  }));
});
