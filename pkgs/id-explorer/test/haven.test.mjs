// Run with the Explorer node:test suite. Exercise persisted frames through
// the Worker storage interface, never by editing the serialized dock state.
import assert from "node:assert/strict";
import { test } from "node:test";
import { dockFrame, validOrder } from "../src/haven.mjs";
import { catalogDb } from "./catalog-db.mjs";

const alice = "private-alice", bob = "private-bob";
const join = {op:"join",pet:1};
const minute = 60_000, day = 1440 * minute;

function dock(t) {
  const db = catalogDb();
  t.after(db.close);
  let version = 0, now = 1_800_000_000_000;
  return {
    tick(ms) { now += ms; },
    async read(owner = "") {
      const res = dockFrame(db,owner,null,now);
      assert.equal(res.status,200);
      const frame = await res.json();
      assert.equal(frame.version,version);
      return frame;
    },
    async act(owner,action,expected=200) {
      const res = dockFrame(db,owner,{version,...action},now);
      const frame = await res.json();
      if (expected !== null) assert.equal(res.status,expected,JSON.stringify({action,frame}));
      if (res.ok) assert.equal(frame.version,++version);
      else {
        assert.ok([400,403,409,429].includes(res.status));
        assert.ok(frame.error);
      }
      return res.ok ? frame : null;
    },
  };
}

test("replay only verified solutions for the current beacon, without awarding duplicate stars",async t=>{
  const h=dock(t);
  const relay=moves=>({op:"relay",board:1,moves});
  await h.act(alice,join);
  await h.act(bob,relay("571"),403);
  for (const moves of ["57","z","5710","5".repeat(151)]) await h.act(alice,relay(moves),400);
  await h.act(alice,{...relay("571"),board:2},409);
  const first=await h.act(alice,relay("0000571"));
  assert.equal(first.members[0].turns,7);
  assert.equal(first.me.stars,1);
  const best=await h.act(alice,relay("571"));
  assert.equal(best.me.stars,1);
  await h.act(alice,relay("571"),409);
  assert.equal((await h.read()).members[0].turns,3);
});

test("cabin guestbooks cap unique greetings, allow retraction and clear departed names",async t=>{
  const h=dock(t);
  await h.act(alice,join);
  const sign=kind=>({op:"stamp",to:1,kind});
  await h.act(alice,sign(0),409);
  await h.act(alice,{op:"clearbook"},409);
  for(let i=0;i<7;i++) {
    const visitor="v"+i;
    await h.act(visitor,join);
    await h.act(visitor,sign(0));
  }
  const read=async()=> (await h.read()).members[0].book;
  assert.deepEqual((await read()).map(e=>e.id),[8,7,6,5,4,3]);
  await h.act("v0",sign(3),409);
  await h.act("v1",sign(0),409);
  await h.act("v1",sign(4),400);
  await h.act("v1",sign(1));
  assert.deepEqual((await read())[0],{id:3,kind:1});
  assert.equal((await read()).length,6);
  await h.act("v1",sign(3));
  await h.act("v2",{op:"leave"});
  assert.deepEqual((await read()).map(e=>e.id),[8,7,6,5]);
  await h.act(alice,{op:"clearbook"});
  assert.deepEqual(await read(),[]);
});

test("an offer reserves inventory once, only one acceptance transfers it and observers see no account or cargo",async t=>{
  const h = dock(t);
  await h.act(alice,join);
  await h.act(bob,join);
  const first = await h.act(alice,{op:"offer",give:0,want:1});
  assert.deepEqual(first.me.stock,[0,1,1]);
  const guest = await h.read();
  assert.equal(guest.signedIn,false);
  assert.equal(guest.me,null);
  assert.deepEqual(guest.members[0].offer,{give:0,want:1});
  assert.doesNotMatch(JSON.stringify(guest),/private-|"(?:owner|stock|energy|refill|active|departures)":/);
  const action = {op:"trade",to:first.me.id};
  await h.act(alice,action,409);
  await h.act(alice,{op:"gift",to:2,good:0},409);
  const result = await h.act(bob,action);
  assert.deepEqual(result.me.stock,[2,0,1]);
  assert.equal(result.members[0].offer,null);
  await h.act(bob,{...action,version:first.version},409);
  await h.act(bob,action,409);
  assert.deepEqual((await h.read(alice)).me.stock,[0,2,1]);
  assert.deepEqual(await h.read(bob),result);
});

test("only complete typed commands from a resident can spend resources",async t=>{
  const h = dock(t);
  for (const invalid of [null,{}, {op:"constructor",version:0},{...join,version:-1},
    {...join,version:0,owner:bob},{...join,version:0,pet:"1"},{op:"gather",version:0,good:3},
    {op:"decorate",version:0,pet:0},{op:"trade",version:0,to:1.5},{op:"wave",version:0,to:0},
    {op:"donate",version:Number.MAX_SAFE_INTEGER+1,good:0}]) assert.equal(validOrder(invalid),false);
  await h.act("",join,400);
  const initial = await h.act(alice,join);
  await h.act(alice,{op:"gather",good:0,credits:100},400);
  await h.act(bob,{op:"donate",good:0},403);
  await h.act(alice,{op:"offer",give:1,want:1},409);
  assert.deepEqual(await h.read(alice),initial);
});

test("six charges regenerate one per whole minute and reads preserve fractional time",async t=>{
  const h = dock(t);
  await h.act(alice,join);
  const gather = {op:"gather",good:0};
  for (let n=5;n>=0;n--) assert.equal((await h.act(alice,gather)).me.energy,n);
  h.tick(minute-1);
  await h.act(alice,gather,409);
  assert.equal((await h.read(alice)).me.refill,1);
  h.tick(1);
  assert.equal((await h.act(alice,gather)).me.energy,0);
  h.tick(2.5*minute);
  assert.equal((await h.act(alice,gather)).me.energy,1);
  h.tick(minute/2);
  assert.equal((await h.read(alice)).me.energy,2);
  h.tick(day);
  assert.equal((await h.act(alice,gather)).me.energy,5);
  assert.equal((await h.read(alice)).me.refill,60);
});

test("a full slot includes escrow, failed gifts and trades roll back both accounts, cancellation always fits",async t=>{
  const h = dock(t);
  await h.act(alice,join);
  await h.act(bob,join);
  for (let i=0;i<29;i++) {
    await h.act(alice,{op:"gather",good:0});
    h.tick(minute);
  }
  await h.act(alice,{op:"offer",give:0,want:1});
  const b = await h.act(bob,{op:"offer",give:0,want:1});
  const a = await h.read(alice);
  assert.equal(a.me.stock[0],29);
  await h.act(alice,{op:"gather",good:0},409);
  await h.act(alice,{op:"trade",to:b.me.id},409);
  assert.deepEqual(await h.read(alice),a);
  assert.deepEqual(await h.read(bob),b);
  await h.act(bob,{op:"cancel"});
  await h.act(bob,{op:"gift",good:0,to:a.me.id},409);
  assert.equal((await h.read(bob)).me.stock[0],1);
  assert.equal((await h.act(alice,{op:"cancel"})).me.stock[0],30);
});

test("two residents can finish three beacons, earn individual decorations and raise the shared requirement",async t=>{
  const h = dock(t);
  for (const owner of [alice,bob]) await h.act(owner,join);
  const decorate = {op:"decorate",pet:2,decor:3};
  for (let cycle=1;cycle<=3;cycle++) {
    for (const owner of [alice,bob]) {
      for (const good of [0,1,2]) {
        if (cycle>1) await h.act(owner,{op:"gather",good});
        await h.act(owner,{op:"donate",good});
      }
      if (owner===alice) assert.deepEqual((await h.read()).progress,[1,1,1]);
    }
    const s = await h.read(alice);
    assert.equal(s.me.stars,3*cycle);
    assert.equal(s.lit,cycle);
    assert.equal(s.need,cycle===3 ? 3 : 2);
    assert.deepEqual(s.progress,[0,0,0]);
    if (cycle===1) await h.act(alice,decorate,409);
    if (cycle===2) await h.act(alice,decorate);
  }
  const guest = await h.read();
  assert.deepEqual(guest.members.map(p=>[p.pet,p.decor]),[[2,3],[1,0]]);
  assert.equal(guest.events.length,16);
});

test("departure delays re-entry for ten minutes and the old address cannot receive gifts",async t=>{
  const h = dock(t);
  const first = await h.act(alice,join);
  await h.act(bob,join);
  await h.act(alice,{op:"leave"});
  h.tick(10*minute-1);
  await h.act(alice,join,429);
  h.tick(1);
  const next = await h.act(alice,join);
  assert.notEqual(next.me.id,first.me.id);
  await h.act(bob,{op:"gift",good:0,to:first.me.id},409);
});

test("a full dock reclaims only the oldest inactive berth, at the 30-day boundary and only on join",async t=>{
  const h = dock(t);
  const first = await h.act(alice,join);
  h.tick(1);
  const second = await h.act(bob,join);
  h.tick(1);
  for (let id=3;id<=64;id++) await h.act("resident-"+id,join);
  await h.act(alice,{op:"wave",to:second.me.id});
  h.tick(30*day-2);
  await h.act("new",join,409);
  h.tick(1);
  assert.equal((await h.read()).members.length,64);
  const s = await h.act("new",join);
  assert.equal(s.members.length,64);
  assert.equal((await h.read(bob)).me,null);
  assert.equal((await h.read(alice)).me.id,first.me.id);
  assert.ok(s.me.id>64);
});

test("seeded mixed actions conserve each good including active offers, except for gathering and beacon deposits",async t=>{
  const h = dock(t);
  for (const owner of [alice,bob]) await h.act(owner,join);
  const total = [2,2,2];
  let seed = 817;
  const pick = n=>((seed=Math.imul(seed,1664525)+1013904223>>>0)>>>12)%n;
  for (let i=0;i<180;i++) {
    const owner = pick(2) ? alice : bob;
    const to = owner===alice ? 2 : 1;
    const good = pick(3);
    const action = [{op:"gather",good},{op:"offer",give:good,want:(good+1)%3},
      {op:"trade",to},{op:"gift",to,good},{op:"cancel"},{op:"donate",good}][pick(6)];
    h.tick(20_000);
    const accepted = await h.act(owner,action,null);
    if (accepted && action.op==="gather") total[good]++;
    if (accepted && action.op==="donate") total[good]--;
    const holdings = [0,0,0];
    for (const player of [alice,bob]) {
      const {me} = await h.read(player);
      if (me.offer) holdings[me.offer.give]++;
      me.stock.forEach((v,k)=>{
        assert.ok(Number.isInteger(v) && v>=0 && v<=30);
        holdings[k]+=v;
      });
    }
    assert.deepEqual(holdings,total,"turn "+i);
  }
});

// Oracle: only a matching private revision can cross another member's
// commits. Every accepted command consumes a single charge at most once.
test("independent gathering is seat-bound, single-use and private across restarts",async t=>{
  const db=catalogDb(), second=catalogDb(), now=1_800_000_000_000;
  t.after(db.close);
  t.after(second.close);
  const read=(id,tag)=>dockFrame(db,id,null,now,tag);
  const send=(id,order,status)=>assert.equal(dockFrame(db,id,order,now).status,status);
  const gather={op:"gather",good:1,version:2};
  send(alice,{...join,version:0},200);
  send(bob,{...join,version:1},200);
  const own=read(alice), tag=own.headers.get("etag");
  const a=await own.json(), b=await read(bob).json();
  const order={...gather,seatRevision:a.me.seatRevision};
  const sibling={...gather,seatRevision:b.me.seatRevision};
  assert.ok(order.seatRevision && sibling.seatRevision!==order.seatRevision);
  assert.doesNotMatch(JSON.stringify(a.members),/seatRevision|seatChangedAt/);
  assert.doesNotMatch(JSON.stringify(await read("").json()),/seatRevision|seatChangedAt/);
  assert.equal(read(alice,tag).status,304);
  send(alice,sibling,409);
  send(bob,order,409);
  send("visitor",order,403);
  send(alice,{...order,version:0},409);
  send(alice,{...order,version:3},409);
  send(alice,{...order,seatRevision:crypto.randomUUID()},409);
  send(alice,{...order,seatRevision:null},400);
  send(alice,{...order,seatRevision:""},400);
  send(alice,{...order,owner:bob},400);
  for (const op of ["gift","trade","donate","offer","join","leave"])
    send(alice,{...order,op},400);
  assert.equal(read(alice,tag).status,304);
  assert.equal(dockFrame(second,alice,{...join,version:0},now).status,200);
  assert.equal(dockFrame(second,bob,{...join,version:1},now).status,200);
  assert.equal(dockFrame(second,alice,order,now).status,409);
  send(bob,sibling,200);
  send(alice,gather,409);
  send(alice,{op:"donate",version:2,good:0},409);
  const newer=read(alice,tag);
  assert.equal(newer.status,200);
  assert.equal((await newer.json()).me.seatRevision,order.seatRevision);
  send(alice,order,200);
  send(alice,order,409);
  send(alice,{...order,version:4,good:2},409);
  assert.equal(dockFrame({...db},alice,order,now).status,409);
  const committed=await read(alice).json();
  assert.notEqual(committed.me.seatRevision,order.seatRevision);
  assert.equal(committed.version,4);
  assert.equal(committed.me.energy,5);
  assert.deepEqual(committed.me.stock,[1,2,1]);
  assert.deepEqual(await dockFrame({...db},alice,null,now).json(),committed);
});

test("incoming gifts, stamps, trades, legacy commands and rejoining invalidate prior gathers",async t=>{
  const h=dock(t);
  await h.act(alice,join);
  await h.act(bob,join);
  const stale=async()=>{
    const old=await h.read(alice);
    return {op:"gather",good:2,version:old.version,seatRevision:old.me.seatRevision};
  };
  for (const action of [{op:"gift",to:1,good:0},{op:"stamp",to:1,kind:1},{op:"trade",to:1}]) {
    if (action.op==="trade") await h.act(alice,{op:"offer",give:0,want:1});
    const saved=await stale();
    await h.act(bob,action);
    await h.act(alice,saved,409);
  }
  const prior=await stale();
  await h.act(alice,{op:"gather",good:0});
  await h.act(alice,prior,409);
  const pending=await stale();
  await h.act(bob,{op:"leave"});
  await h.act(alice,pending,409);
  const departed=await stale();
  await h.act(alice,{op:"leave"});
  h.tick(10*minute);
  await h.act(alice,join);
  await h.act(alice,departed,409);
  assert.deepEqual((await h.read(alice)).me.stock,[1,1,1]);
});

test("legacy rows upgrade on commit only and a failed spend leaves its revision usable",async t=>{
  const db=catalogDb(), now=1_800_000_000_000;
  t.after(db.close);
  const cold=(id,order)=>dockFrame({...db},id,order,now);
  cold(alice,{...join,version:0});
  cold(bob,{...join,version:1});
  const stored=()=>db.sql.exec("SELECT body FROM haven WHERE id=1").toArray()[0].body;
  const state=JSON.parse(stored());
  for (const p of state.members) {delete p.seatRevision;delete p.seatChangedAt;}
  const legacy=JSON.stringify(state);
  db.sql.exec("UPDATE haven SET body=? WHERE id=1",legacy);
  assert.equal((await cold(alice,null).json()).me.seatRevision,undefined);
  assert.equal(stored(),legacy);
  const gather={op:"gather",good:2,version:2};
  assert.equal(cold(alice,{...gather,seatRevision:crypto.randomUUID()}).status,409);
  assert.equal(stored(),legacy);
  const current=await cold(alice,gather).json();
  const revision=(await cold(bob,null).json()).me.seatRevision;
  assert.ok(current.me.seatRevision && revision);
  const order={...gather,version:3,seatRevision:revision};
  const exec=db.sql.exec, before=stored();
  db.sql.exec=(query,...args)=>{
    if (query.startsWith("INSERT")) throw Error("simulated disk failure");
    return exec(query,...args);
  };
  assert.throws(()=>cold(bob,order),/disk failure/);
  db.sql.exec=exec;
  assert.equal(stored(),before);
  assert.equal(cold(bob,order).status,200);
  assert.equal(cold(bob,order).status,409);
});
