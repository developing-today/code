import assert from "node:assert/strict";
import test from "node:test";
import {Water} from "../reach/world.mjs";
import {expandVista} from "../reach/protocol.mjs";
import {Lookout} from "../src/lookout.mjs";
import {FleetWater} from "../src/reach.mjs";
import {catalogDb} from "./catalog-db.mjs";

const clock=t=>t.mock.timers.enable({apis:["Date","setInterval","setTimeout"],now:100000});
const frame=(z,seq=1)=>({t:"frame",z,seq,mask:0,n:0,players:[]});

class Socket extends EventTarget {
  sent=[];
  accept() { this.accepted=true; }
  send(data) { this.sent.push(JSON.parse(data)); }
  close() {
    if(this.closed) return;
    this.closed=true;
    this.dispatchEvent(new Event("close"));
  }
  receive(value) { this.dispatchEvent(new MessageEvent("message",{data:JSON.stringify(value)})); }
}

function fixture(t) {
  clock(t);
  const upstream=new Map();
  const store={
    idFromName:key=>Number(key.split(":").at(-1)),
    get:z=>({fetch() {
      const webSocket=new Socket();
      upstream.set(z,webSocket);
      return {webSocket};
    }}),
  };
  const lookout=new Lookout({z:0,send:(ws,text)=>ws.send(text)},store);
  const home=seq=>lookout.refresh(JSON.stringify(frame(0,seq)));
  const watch=(x,y,ws=new Socket())=>{ lookout.watch(ws,{x,y}); return ws; };
  const tick=(ms=65)=>t.mock.timers.tick(ms);
  return {lookout,home,watch,upstream,tick};
}

test("128 viewers share eight edges, only the affected corners get full snapshots",async t=>{
  const {home,watch,upstream,tick}=fixture(t);
  // Sector zero wraps north and west. Each of its four corners watches
  // two sides and a distinct diagonal, with 32 viewers at each corner.
  const corners=[[0,0],[63,0],[0,63],[63,63]].map(
    ([x,y])=>Array.from({length:32},()=>watch(x,y)));
  await Promise.resolve();
  assert.equal(upstream.size,8);
  for(const [z,ws] of upstream) ws.receive(frame(z));
  home(1);
  tick();
  const counts=()=>corners.map(group=>group.reduce((n,ws)=>n+ws.sent.length,0));
  assert.deepEqual(counts(),[32,32,32,32]);
  for(const ws of corners.flat()) assert.equal(ws.sent[0].frames.length,4);

  upstream.get(4095).receive(frame(4095,2));
  upstream.get(4095).receive(frame(4095,3));
  tick(64);
  assert.deepEqual(counts(),[32,32,32,32]);
  tick(1);
  assert.deepEqual(counts(),[64,32,32,32]);
  for(const ws of corners[0]) {
    assert.deepEqual(ws.sent[1],{t:"vista",frames:[
      frame(0),frame(4095,3),frame(4032),frame(63),
    ]});
  }
  upstream.get(4095).receive(frame(4095,3));
  tick();
  assert.deepEqual(counts(),[64,32,32,32],"an identical upstream frame does no work");

  // North and west overlap in the northwest, so it still gets one send.
  upstream.get(4032).receive(frame(4032,2));
  upstream.get(63).receive(frame(63,2));
  tick();
  assert.deepEqual(counts(),[96,64,64,32]);
  upstream.get(65).receive(frame(65,2));
  home(2);
  tick();
  assert.deepEqual(counts(),[128,96,96,64]);
  for(const ws of corners.flat()) assert.equal(ws.sent.at(-1).frames[0].seq,2);
});

test("a lost edge clears only its viewers and changing views keeps shared sockets",async t=>{
  const {lookout,home,watch,upstream,tick}=fixture(t);
  const west=watch(0,0),east=watch(63,63);
  await Promise.resolve();
  for(const [z,ws] of upstream) ws.receive(frame(z));
  home(1);
  tick();
  upstream.get(4095).close();
  tick();
  assert.deepEqual(west.sent.at(-1).frames.map(f=>f.z),[0,4032,63]);
  assert.equal(east.sent.length,1);

  const shared=upstream.get(63);
  watch(0,63,west);
  await Promise.resolve();
  assert.equal(upstream.get(63),shared);
  assert.ok(!shared.closed);
  assert.ok(upstream.get(4032).closed);
  shared.receive(frame(63,3));
  tick();
  assert.deepEqual(west.sent.at(-1).frames.map(f=>f.z),[0,63,64]);
  assert.equal(east.sent.length,1);
  home(2);
  lookout.watch(west,null);
  lookout.watch(east,null);
  tick(2000);
  assert.equal(west.sent.length,3);
  assert.equal(east.sent.length,1);
  assert.equal(lookout.edges.size,0);
  assert.equal(lookout.viewers.size,0);
  assert.ok([...upstream.values()].every(ws=>ws.closed));
});

test("a central boat can switch back to raw frames and releases its last pending view",t=>{
  clock(t);
  const db=catalogDb();
  t.after(()=>db.close());
  const sea=new FleetWater(0,db.sql);
  const ws=new Socket();
  sea.add(ws);
  const boat={t:"pose",x:32,y:32,id:"a".repeat(16),h:0,c:0,watch:true};
  ws.receive({...boat,seq:1});
  t.mock.timers.tick(200);
  t.mock.timers.tick(65);
  assert.equal(ws.sent.at(-1).t,"vista");
  ws.receive({t:"watch"});
  t.mock.timers.tick(200);
  assert.deepEqual(ws.sent.at(-1),frame(0,2));
  ws.receive({...boat,seq:2});
  t.mock.timers.tick(200);
  const count=ws.sent.length;
  sea.drop(ws);
  t.mock.timers.tick(1000);
  assert.equal(ws.sent.length,count);
  assert.equal(sea.lookout.viewers.size,0);
  assert.equal(sea.lookout.local,null);
});

test("public Water negotiates compact updates while legacy observers keep complete rosters",t=>{
  clock(t);
  for(const [key,value] of [
    ["location",{href:"https://id.test/try/reach/"}],
    ["WebSocket",class extends Socket {
      readyState=1;
      close() { super.close(); this.onclose?.({code:1000}); }
    }],
  ]) {
    const old=Object.getOwnPropertyDescriptor(globalThis,key);
    Object.defineProperty(globalThis,key,{configurable:true,value});
    t.after(()=>old ? Object.defineProperty(globalThis,key,old) : delete globalThis[key]);
  }
  const db=catalogDb();
  t.after(()=>db.close());
  const sea=new FleetWater(0,db.sql);
  const water=new Water("cloud",{status(){}});
  t.after(()=>water.close());
  water.move({x:32,y:32,h:2,c:1});
  const conn=water.links.get(0), client=conn.ws;
  client.onopen();
  assert.equal(client.sent[0].patch,true);
  const fast=new Socket(), legacy=new Socket();
  sea.add(fast);
  sea.add(legacy);
  const flush=()=>{
    t.mock.timers.tick(200);
    t.mock.timers.tick(65);
    const packet=fast.sent.at(-1);
    client.onmessage({data:JSON.stringify(packet)});
    return packet;
  };
  const pose={t:"pose",x:32,y:32,h:1,c:0,id:"b".repeat(16),watch:true};
  fast.receive(client.sent[0]);
  legacy.receive({...pose,seq:1});
  const first=flush();
  assert.equal(first.t,"vista");
  assert.deepEqual(first.frames,legacy.sent.at(-1).frames);
  assert.equal(legacy.sent.at(-1).key,undefined);
  const prior=structuredClone(conn.base);
  legacy.receive({...pose,seq:2,x:33});
  const update=flush();
  assert.equal(update.t,"patch");
  assert.equal(update.base,first.key);
  assert.deepEqual(conn.frames,legacy.sent.at(-1).frames);
  assert.equal(water.nearby()[0].x,33);
  assert.equal(prior.frames[0].players[1][1],32);

  // Switch in place. The roster has not changed, so only negotiation
  // forces the new reader and its whole group to get a common baseline.
  legacy.receive({...pose,seq:3,patch:true});
  const joined=flush();
  assert.equal(joined.t,"vista");
  assert.deepEqual(legacy.sent.at(-1),joined);
  legacy.receive({...pose,seq:4,x:33,patch:true});
  const next=flush();
  assert.equal(next.t,"patch");
  assert.deepEqual(legacy.sent.at(-1),next);

  const base=conn.base, copy=structuredClone(base);
  // One plausible home edit followed by a nonexistent sector is atomic.
  client.onmessage({data:JSON.stringify({t:"patch",base:base.key,key:base.key+1,
    changes:[[0,99,1,0],[1,99,1]]})});
  assert.ok(client.closed);
  assert.deepEqual(base,copy);
  assert.equal(conn.base,null);
  assert.equal(water.lights.get(0),0);
  sea.drop(fast);
  sea.drop(legacy);
  assert.equal(sea.lookout.groups.size,0);
  assert.equal(sea.lookout.viewers.size,0);
});

test("a patch group gets a fresh baseline on late join, edge loss or changing corners",async t=>{
  const {lookout,home,upstream,tick}=fixture(t);
  const a=new Socket(), b=new Socket();
  lookout.watch(a,{x:0,y:0,patch:true});
  await Promise.resolve();
  for(const [z,ws] of upstream) ws.receive(frame(z));
  home(1);
  tick();
  const initial=a.sent.at(-1);
  upstream.get(4095).receive(frame(4095,2));
  tick();
  assert.equal(a.sent.at(-1).t,"patch");
  assert.equal(expandVista(a.sent.at(-1),initial).frames[1].seq,2);
  lookout.watch(b,{x:0,y:0,patch:true});
  home(2);
  tick();
  assert.equal(b.sent[0].t,"vista");
  assert.deepEqual(b.sent[0],a.sent.at(-1));
  upstream.get(4095).close();
  tick();
  const lost=b.sent.at(-1);
  assert.equal(lost.t,"vista");
  assert.deepEqual(lost.frames.map(f=>f.z),[0,4032,63]);
  lookout.watch(b,{x:63,y:63,patch:true});
  await Promise.resolve();
  for(const z of [1,64,65]) upstream.get(z).receive(frame(z));
  home(3);
  tick();
  const changed=b.sent.at(-1);
  assert.equal(changed.t,"vista");
  assert.deepEqual(changed.frames.map(f=>f.z),[0,1,64,65]);
  assert.equal(a.sent.at(-1).t,"patch");
  assert.deepEqual(expandVista(a.sent.at(-1),lost).frames,[frame(0,3),frame(4032),frame(63)]);
  lookout.watch(a,null);
  lookout.watch(b,null);
  tick(2000);
  assert.equal(lookout.groups.size,0);
  assert.equal(lookout.edges.size,0);
  assert.ok([...upstream.values()].every(ws=>ws.closed));
});
