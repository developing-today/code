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
