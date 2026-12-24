import assert from "node:assert/strict";
import test from "node:test";
import {Water, meeting} from "../reach/world.mjs";
import {FleetWater, routeReach} from "../src/reach.mjs";
import {catalogDb} from "./catalog-db.mjs";

const id = "0123456789abcdef";
const pose = (x,seq,y=32) => ({t:"pose",id,x,y,h:1,c:2,seq});
const row = (x,y=32) => [id,x,y,1,2];
const frame = (z,seq,players=[],mask=0) => ({t:"frame",z,seq,n:players.length,players,mask});
const clock = t => t.mock.timers.enable({apis:["Date","setInterval","setTimeout"],now:100000});
function install(t,name,value) {
  const old=Object.getOwnPropertyDescriptor(globalThis,name);
  Object.defineProperty(globalThis,name,{value,configurable:true});
  t.after(()=>{
    if(old) Object.defineProperty(globalThis,name,old);
    else delete globalThis[name];
  });
}

class Socket extends EventTarget {
  sent=[];
  bufferedAmount=0;
  readyState=0;
  constructor(url) { super(); this.url=String(url); }
  open() { this.readyState=1; this.onopen(); }
  send(text) { this.sent.push(JSON.parse(text)); }
  close(code=1000) { this.readyState=3; this.code=code; this.onclose?.({code}); }
  receive(value) {
    const data=JSON.stringify(value);
    if(this.onmessage) this.onmessage({data});
    else this.dispatchEvent(new MessageEvent("message",{data}));
  }
}

function cloud(t,x) {
  clock(t);
  install(t,"location",{href:"https://id.test/try/reach/#meet=0,32"});
  install(t,"WebSocket",Socket);
  const sea=new Water("cloud",{status:()=>{}});
  t.after(()=>sea.close());
  sea.move(pose(x,0));
  for(const link of sea.links.values()) link.ws.open();
  return sea;
}

test("meeting coordinates are decimal world cells",()=>{
  assert.deepEqual(meeting("#meet=4095,0"),{x:4095,y:0});
  for(const bad of ["", "4096,0","00,1","3,1.2","-1,0","0,1,2"]) assert.equal(meeting("#meet="+bad),null);
});

test("one socket can see both edges and hands the player to the correct home sector on crossing",t=>{
  const sea=cloud(t,0);
  assert.deepEqual([...sea.links.keys()],[0]);
  const east=sea.links.get(0).ws;
  assert.equal(east.sent[0].watch,true);
  east.receive({t:"vista",frames:[frame(0,3),frame(63,2,[row(4095)],1)]});
  east.receive(frame(0,1));
  assert.equal(sea.lights.get(63),1);
  assert.deepEqual(sea.nearby().map(p=>p.x),[4095]);
  sea.move(pose(4095,1));
  assert.equal(east.readyState,3);
  assert.equal(sea.links.size,1);
  const west=sea.links.get(63).ws;
  assert.equal(west.url,"wss://id.test/try/reach/ws?z=63");
  west.open();
  assert.equal(west.sent.at(-1).x,4095);
  sea.move(pose(0,2));
  assert.equal(west.readyState,3);
  const back=sea.links.get(0).ws;
  back.open();
  assert.equal(back.sent.at(-1).id,east.sent[0].id);
  assert.ok(back.sent.at(-1).seq>west.sent[0].seq);
  assert.deepEqual(sea.nearby(),[]);
  back.receive({t:"vista",frames:[frame(0,4),frame(0,5)]});
  assert.equal(back.readyState,3);
});

test("waiting for an echo coalesces moves, recovers after timeout and respects socket pressure",t=>{
  const sea=cloud(t,32), ws=sea.links.get(0).ws;
  sea.move(pose(33,1));
  sea.move(pose(34,2));
  t.mock.timers.tick(1000);
  assert.equal(ws.sent.length,1);
  t.mock.timers.tick(125);
  assert.deepEqual(ws.sent.map(p=>p.x),[32,34]);
  ws.receive(frame(0,1,[[sea.id,34,32,1,2]]));
  assert.deepEqual(sea.nearby(),[]);
  ws.bufferedAmount=9000;
  sea.move(pose(35,3));
  t.mock.timers.tick(250);
  assert.equal(ws.sent.length,2);
  ws.bufferedAmount=0;
  t.mock.timers.tick(125);
  assert.equal(ws.sent.at(-1).x,35);
  sea.move(pose(8,4,8));
  assert.equal(ws.sent.at(-1).x,8,"a lighthouse gets priority");
});

test("reconnect advertises the latest boat and ignores old sockets, pings and retires a silent link",t=>{
  const sea=cloud(t,32), link=sea.links.get(0), old=link.ws;
  old.receive(frame(0,3,[row(64)])); // wrong sector
  assert.equal(old.readyState,3);
  sea.move(pose(33,1));
  t.mock.timers.tick(500);
  assert.equal(link.ws,null);
  t.mock.timers.tick(750);
  const ws=link.ws;
  assert.notEqual(ws,old);
  ws.open();
  assert.equal(ws.sent[0].x,33);
  ws.receive(frame(0,0,[row(31)],2));
  old.receive(frame(0,99,[],4));
  assert.equal(sea.lights.get(0),2);
  assert.equal(sea.nearby()[0].x,31);
  t.mock.timers.tick(16000);
  assert.deepEqual(ws.sent.at(-1),{t:"ping"});
  ws.receive({t:"pong"});
  t.mock.timers.tick(30000);
  assert.equal(ws.readyState,1);
  t.mock.timers.tick(16000);
  assert.equal(ws.readyState,3);
  sea.close();
  t.mock.timers.tick(30000);
  assert.equal(sea.links.size,0);
});

test("private crew deduplicates positions, joins masks, answers lookups and expires departed peers",async t=>{
  clock(t);
  const sent=[];
  let worker;
  install(t,"Worker",class {
    constructor(){ worker=this; }
    postMessage(message) { if(message.type==="send") sent.push(message.data); }
    terminate() {}
  });
  const sea=new Water("host",{});
  t.after(()=>sea.close());
  sea.move(pose(0,0));
  await Promise.resolve();
  worker.onmessage({data:{type:"ready"}});
  const feed=data=>worker.onmessage({data:{type:"data",data}});
  feed(pose(4095,2));
  feed(pose(1,1));
  feed(pose(2,2));
  feed({...pose(3,3),id:sea.id});
  assert.deepEqual(sea.nearby().map(p=>p.x),[4095]);
  sea.move(pose(8,1,8));
  feed({t:"lights",z:0,mask:2});
  feed({t:"ask",z:0});
  assert.deepEqual(sent.at(-1),{t:"lights",z:0,mask:3});
  t.mock.timers.tick(16000);
  assert.deepEqual(sea.nearby(),[]);
});

test("only the sector reaches its public object, without credentials or meeting material",()=>{
  const headers={Upgrade:"websocket",Origin:"https://id.test",Cookie:"session=private"};
  const req=query=>new Request("https://id.test/try/reach/ws?"+query,{headers});
  for(const bad of ["z=-1","z=01","z=4096","z=1&z=2","z=1&token=private"]) {
    assert.equal(routeReach(req(bad),null).status,400);
  }
  const store={idFromName:key=>key,get:key=>({fetch:(url,options)=>({key,url,options})})};
  assert.deepEqual(routeReach(req("z=4095"),store),{
    key:"aurora:v1:4095",url:"https://reach.internal/try/reach/ws?z=4095",options:{headers:{Upgrade:"websocket"}},
  });
});

function sector(t) {
  clock(t);
  const db=catalogDb();
  t.after(()=>db.close());
  const sea=new FleetWater(0,db.sql);
  const join=()=>{
    const ws=new Socket();
    sea.add(ws);
    return ws;
  };
  return {sea,join,sql:db.sql};
}

test("one SQLite write per new light, no stale moves after watch, no boats after cold start",t=>{
  const {sea,join,sql}=sector(t);
  const a=join(), b=join(), observer=join();
  a.receive(pose(8,1,8));
  a.receive(pose(24,0,8));
  a.receive(pose(24,1,8));
  b.receive(pose(9,1));
  assert.equal(b.code,4006);
  a.receive({t:"watch"});
  a.receive(pose(24,1,8));
  t.mock.timers.tick(200);
  assert.deepEqual(observer.sent,[frame(0,0),frame(0,1,[],1)]);
  a.receive(pose(8,2,8));
  a.receive(pose(24,3,8));
  t.mock.timers.tick(199);
  assert.equal(observer.sent.length,2);
  t.mock.timers.tick(1);
  assert.deepEqual(observer.sent.at(-1),frame(0,2,[row(24,8)],3));
  assert.equal(sql.exec("SELECT total_changes() AS writes").toArray()[0].writes,2);
  sea.drop(a);
  sea.drop(observer);
  assert.deepEqual(JSON.parse(new FleetWater(0,sql).view()),frame(0,0,[],3));
});

test("failed light writes never publish phantom progress",t=>{
  const {sea,join,sql}=sector(t);
  const a=join(), b=join();
  sql.exec("DROP TABLE reach_lights");
  a.receive(pose(8,0,8));
  t.mock.timers.tick(200);
  assert.equal(a.code,4010);
  assert.equal(sea.mask,0);
  assert.equal(b.sent.at(-1).n,0);
});

test("reject bad coordinates and slow receivers, refill eight credits a second, sweep idle seats",t=>{
  const {sea,join}=sector(t);
  const bad=join(), slow=join(), active=join(), idle=join();
  bad.receive(pose(64,0));
  assert.equal(bad.code,4000);
  slow.bufferedAmount=32769;
  slow.receive({t:"ping"});
  assert.equal(slow.code,4009);
  const ping=()=>active.receive({t:"ping"});
  for(let i=0;i<12;i++) ping();
  t.mock.timers.tick(125);
  ping();
  assert.equal(active.sent.filter(f=>f.t==="pong").length,13);
  ping();
  assert.equal(active.code,4007);
  idle.receive(pose(7,0));
  for(let i=0;i<6;i++) t.mock.timers.tick(15000);
  assert.equal(idle.code,4001);
  assert.equal(sea.members.size,0);
  assert.equal(sea.boats.size,0);
  assert.equal(sea.sweep,null);
});
