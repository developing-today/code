import assert from "node:assert/strict";
import { test } from "node:test";
import { Catalog } from "../src/catalog.mjs";
import { storeResponse } from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

const actor = n => ({id:"u-" + n.toString(16).padStart(64, "0"), admin:false});
const admin = {...actor(0), admin:true};
const guest = {...actor(1), guest:true};
const alice = actor(1);
const bob = actor(2);
const seeds = [
  {id:"a", name:"A", namespace:"id", asset:"a.dat", shards:4, featured:true},
  {id:"b", name:"B", namespace:"id", shards:1},
];
const upload = (version, shards=2) => ({
  op:"publish", listing:{namespace:alice.id, name:'🦀"}, "groups":[1]', version, shards},
  filename:"project.roc", sha256:version.repeat(64), bytes:new Uint8Array([1,2,3]).buffer,
});
function fixture(t) {
  const db = catalogDb();
  t.after(db.close);
  const catalog = new Catalog(db.sql, seeds);
  const write = (user, command, now) => db.transactionSync(()=>catalog.write(user, command, now));
  function compare(user, now, maxPackageBytes=1024) {
    // Oracle: exact wire bytes including order, escapes, aliases and all
    // private fields must agree with a fresh uncached SQLite projection.
    const body = catalog.responseBody(user, maxPackageBytes, now);
    assert.equal(body,JSON.stringify({...catalog.read(user,now), maxPackageBytes}));
    return JSON.parse(body);
  }
  return {db, catalog, write, compare};
}

test("oracle: shared catalog responses match fresh SQL through suspension, replacement and rollback", t=>{
  const {db, catalog, write, compare} = fixture(t);
  compare(guest,0);
  const {id} = write(alice,upload("a"));
  const alias = 'Alias"\n}, {"actor":true';
  write(admin,{op:"alias",id,alias});
  write(admin,{op:"feature",id,featured:true});
  write(alice,{op:"ping",id,shard:2},100);
  write(bob,{op:"follow",owner:bob.id,id,namespace:alice.id,following:true});
  write(bob,{op:"bookmark",owner:bob.id,id,saved:true,version:"a",digest:"a".repeat(64)});
  const normal = compare(bob,100);
  assert.equal(normal.aliases[alias],id);
  assert.equal(normal.library.length,1);
  assert.equal(compare(alice,100).library.length,0);
  assert.deepEqual(compare(guest,100).following,[]);
  // An admin can see the hidden item. Neither administrator state nor the
  // bookmarked entry may leak through the subsequent ordinary response.
  write(admin,{op:"hide",id,hidden:true});
  assert.equal(compare(admin,101).listings.at(-1).hidden,true);
  assert.equal(compare(bob,101).library.length,0);
  assert.deepEqual(compare(bob,101).following,[]);
  assert.equal(compare(guest,101).aliases[alias],undefined);
  write(admin,{op:"hide",id,hidden:false});
  assert.equal(compare(bob,102).library[0].version,"a");
  db.transactionSync(()=>catalog.download(id));
  assert.equal(compare(alice,102).listings.at(-1).downloads,1);
  write(alice,upload("b",1));
  assert.equal(compare(bob,103).listings.at(-1).active,0);
  // Cross-instance invalidation also applies to publication outside write().
  const other = new Catalog(db.sql,seeds);
  db.transactionSync(()=>other.publish(alice,upload("c")));
  assert.equal(compare(alice,104).listings.at(-1).version,"c");
  assert.throws(()=>db.transactionSync(()=>{
    catalog.write(admin,{op:"alias",id:"",alias});
    throw Error("simulated rollback");
  }),/simulated rollback/);
  assert.equal(compare(guest,105).aliases[alias],id);
  write(admin,{op:"alias",id:"",alias});
  assert.equal(compare(guest,106).aliases[alias],undefined);
});

test("oracle: generated lease changes, clock reversals and private actions match uncached reads", t=>{
  const {catalog,write,compare} = fixture(t);
  const ping = {op:"ping",id:"a",shard:1};
  write(alice,ping,100);
  assert.equal(compare(guest,100).listings[0].active,1);
  write(alice,ping,200);
  assert.equal(compare(guest,90100).listings[0].active,1);
  assert.equal(compare(guest,90200).listings[0].active,0);
  // The wall clock rewinds after a read excluded Alice. Her next renewal
  // would otherwise keep that exclusion cached indefinitely.
  write(alice,ping,90000);
  assert.equal(compare(bob,90200).listings[0].active,1);
  let state = 0x8cc7a91;
  const random = n => ((state=Math.imul(state,1664525)+1013904223>>>0)>>>8)%n;
  let now = 100000;
  for (let i=0; i<768; i++) {
    const user = actor(random(16)+1);
    const shard = random(4)+1;
    const id = "a";
    now += [0,1,30000,89999,90000,90001,-20000][random(7)];
    const command = [
      {op:"ping",id,shard}, {op:"ping",id,shard}, {op:"leave",id,shard},
      {op:"bookmark",id,owner:user.id,saved:Boolean(random(2)),version:"",digest:null},
      {op:"follow",id,owner:user.id,namespace:"id",following:Boolean(random(2))},
      {op:"feature",id,featured:Boolean(random(2))},
      {op:random(2) ? "grant" : "revoke",namespace:"g-group",member:user.id},
    ][random(7)];
    write(["feature","grant","revoke"].includes(command.op)?admin:user,command,now);
    for (const viewer of [user,guest,bob,admin]) compare(viewer,now,random(2)?1024:2048);
  }
  assert.throws(()=>catalog.responseBody({id:"bad"},1024,now),/personal identity/i);
});

test("oracle: cache lifetime follows one storage and never replaces per-actor checks", async t=>{
  const first=catalogDb(), second=catalogDb();
  t.after(first.close);
  t.after(second.close);
  const href="https://id.test/try/store/api";
  async function get(db, user) {
    const result = await storeResponse(new Request(href),db,user,null,null,{ now: () => 1800000000000 });
    assert.equal(result.status,200);
    assert.equal(result.headers.get("cache-control"),"private, no-store");
    assert.equal(result.headers.get("content-type"),"application/json");
    return result.json();
  }
  const before=await get(first,guest);
  const catalog=new Catalog(first.sql,seeds);
  const {id}=first.transactionSync(()=>catalog.write(alice,upload("a")));
  assert.ok((await get(first,bob)).listings.some(x=>x.id===id));
  assert.deepEqual(await get(second,guest),before);
  first.transactionSync(()=>catalog.write(admin,{op:"grant",namespace:"g-friends",member:alice.id}));
  assert.deepEqual((await get(first,alice)).namespaces,[alice.id,"g-friends"]);
  assert.deepEqual((await get(first,bob)).namespaces,[bob.id]);
  assert.deepEqual((await get(first,guest)).namespaces,[]);
  first.transactionSync(()=>catalog.write(admin,{op:"revoke",namespace:"g-friends",member:alice.id}));
  assert.deepEqual((await get(first,alice)).namespaces,[alice.id]);
  assert.equal((await storeResponse(new Request(href), first, null)).status,403);
});

test("oracle: per-user usage tracking & recordGuestPlay immediately invalidate shared catalog cache", t => {
  const { catalog, write, compare } = fixture(t);
  write(alice, { op: "ping", id: "a", shard: 1 }, 1000);
  write(alice, { op: "ping", id: "a", shard: 1 }, 61000);
  const usage = catalog.getUserUsage(alice.id);
  assert.equal(usage.usageMs, 60000);
  assert.equal(usage.totalOpens, 1);
  assert.equal(usage.topApps[0].id, "a");
  assert.equal(compare(guest, 61000).listings[0].playMs, 60000);
  assert.equal(compare(guest, 61000).listings[0].playMinutes, 1);
  catalog.recordGuestPlay("a", 60000);
  assert.equal(compare(guest, 61001).listings[0].playMs, 120000);
  assert.equal(compare(guest, 61001).listings[0].playMinutes, 2);
});

