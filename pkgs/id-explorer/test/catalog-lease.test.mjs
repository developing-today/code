import assert from "node:assert/strict";
import { test } from "node:test";
import { Catalog } from "../src/catalog.mjs";
import { catalogDb } from "./catalog-db.mjs";

const actor = n => ({id:"u-"+n.toString(16).padStart(64,"0")});
const alice = actor(1);
const seeds = [{id:"tool", namespace:"id", name:"Tool", shards:3}];
const now = 1_800_000_000_000;
const legacy = {op:"ping", id:"tool", owner:alice.id, shard:1};
function launch(session, started = now, shard = 1) {
  return (revision = 1, op = "ping") => ({
    ...legacy, op, shard, lease:{session, started, revision},
  });
}

function fixture(t) {
  const db = catalogDb();
  t.after(db.close);
  let catalog = new Catalog(db.sql, seeds);
  const send = (command, at = now, user = alice) => db.transactionSync(()=>catalog.write(user, command, at));
  const read = (at = now) => {
    const view = JSON.parse(catalog.responseBody(alice, 100, at));
    assert.deepEqual(view.listings, catalog.read(alice, at).listings);
    return view.listings[0];
  };
  return {db, send, read, reopen:()=>{ catalog = new Catalog(db.sql, seeds); }};
}

test("newer launch wins on the same shard, across shards and after a restart", t=>{
  const {send, read, reopen} = fixture(t);
  const old = launch("first-tab", now-200);
  const same = launch("second-tab", now-100);
  const moved = launch("third-tab", now, 2);
  assert.deepEqual(send(old()), {id:"tool", applied:true});
  assert.equal(read().active, 1);
  assert.equal(send(same()).applied, true);
  assert.equal(send(same(3)).applied, true);
  for (const stale of [old(4,"leave"), old(3), old(), same(), same(2)]) {
    assert.equal(send(stale).applied, false);
    assert.equal(read().active, 1);
  }
  assert.equal(send(moved()).applied, true);
  assert.deepEqual(read().activeByShard, {2:1});
  reopen();
  for (const stale of [same(20), same(21,"leave"), moved(), {...moved(2),shard:1}]) {
    assert.equal(send(stale).applied, false);
    assert.deepEqual(read().activeByShard, {2:1});
  }
  assert.equal(send(moved(4,"leave")).applied, true);
  assert.equal(read().active, 0);
  reopen();
  for (const stale of [moved(3), moved(5), moved(4,"leave"), same()]) {
    assert.equal(send(stale).applied, false);
  }
  const row = read();
  assert.deepEqual([row.active,row.users,row.peak,row.shardPeak], [0,1,1,1]);
});

test("leave before opening prevents a phantom visitor, including after a database reopen", t=>{
  const {send, read, reopen} = fixture(t);
  const early = launch("early-tab");
  assert.equal(send(early(2)).applied, false);
  assert.equal(send(early(3,"leave")).applied, true);
  reopen();
  assert.equal(send(early()).applied, false);
  assert.equal(send(early(4)).applied, false);
  const row = read();
  assert.deepEqual([row.users,row.peak,row.active], [0,0,0]);
  // Same millisecond on different devices uses a stable lexical tie-break.
  assert.equal(send(launch("aaaa-tab")()).applied, false);
  assert.equal(send(launch("zzzz-tab")()).applied, true);
  assert.equal(send(early(5,"leave")).applied, false);
  assert.equal(read().active, 1);
});

test("legacy clients can take over on expiry but cannot overwrite a live ordered visit", t=>{
  const {send, read} = fixture(t);
  const current = launch("mobile-01", now, 2);
  assert.deepEqual(send(legacy), {id:"tool"});
  assert.equal(send(current()).applied, true);
  assert.deepEqual(send({...legacy,op:"leave",shard:2}), {id:"tool"});
  assert.deepEqual(send(legacy,now+89999), {id:"tool"});
  assert.deepEqual(read(now+89999).activeByShard, {2:1});
  assert.equal(read(now+90000).active, 0);
  assert.deepEqual(send(legacy,now+90000), {id:"tool"});
  assert.equal(send(current(2),now+90001).applied, false);
  assert.deepEqual(read(now+90001).activeByShard, {1:1});
  assert.deepEqual(send({...legacy,op:"leave"},now+90001), {id:"tool"});
  assert.equal(read(now+90001).active, 0);
});

test("clock skew is bounded at admission, live TTL and renewals use the server clock", t=>{
  const {send, read} = fixture(t);
  const window = 300_000;
  assert.equal(send(launch("far-clock",now+window+1)()).applied, false);
  assert.equal(send(launch("stale-one",now-window-1)()).applied, false);
  const slow = launch("slow-one",now-window);
  assert.equal(send(slow()).applied, true);
  assert.equal(send(slow(2),now+30000).applied, true);
  assert.equal(send(slow(2),now+60000).applied, false);
  assert.equal(read(now+120000).active, 0);
  const fast = launch("fast-one",now+window);
  assert.equal(send(fast(),now+120000).applied, true);
  assert.equal(read(now+210000).active, 0);
  const later = now+window+1;
  assert.equal(send(launch("normal-clock",later)(),later).applied, true);
  assert.equal(send(fast(3,"leave"),later).applied, false);
});

test("identity and lease validation fail closed and each account has independent order", t=>{
  const {send, read} = fixture(t);
  const ping = launch("first-tab")();
  for (const lease of [null, {}, {...ping.lease,session:"x".repeat(65)}, {...ping.lease,started:1.1},
    {...ping.lease,revision:0}, {...ping.lease,revision:Number.MAX_SAFE_INTEGER+1}]) {
    assert.throws(()=>send({...ping,lease}), {status:400});
  }
  assert.throws(()=>send({...ping,op:"leave"}), {status:400});
  assert.throws(()=>send({...ping,owner:undefined}), {status:409});
  assert.throws(()=>send(ping,now,actor(2)), {status:409});
  assert.equal(send(ping).applied, true);
  assert.equal(send({...ping,owner:actor(2).id},now,actor(2)).applied, true);
  const row = read();
  assert.deepEqual([row.users,row.peak,row.active], [2,2,2]);
  assert.equal(JSON.stringify(row).includes("first-tab"), false);
});

test("at capacity only closed records past the admission window can be recycled", t=>{
  const {db, send, read} = fixture(t);
  db.sql.exec(`WITH RECURSIVE rows(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM rows WHERE n<99999)
    INSERT INTO visit_order(id,actor,session,started,revision)
    SELECT 'tool',printf('u-%064x',n+10),'old-lease',?,NULL FROM rows`, now);
  const ping = launch("new-lease",now+300000)();
  assert.throws(()=>send(ping,now+300000), {status:409});
  assert.equal(read(now+300000).users, 0);
  assert.equal(send(ping,now+300001).applied, true);
  const [{n}] = db.sql.exec("SELECT count(*) AS n FROM visit_order").toArray();
  assert.ok(n > 99900 && n <= 100000);
  assert.equal(read(now+300001).users, 1);
});

test("#29589 at capacity, open records whose tab never left are recycled once the lease expires", t=>{
  const {db, send, read} = fixture(t);
  const fill = seen => db.transactionSync(()=>{
    db.sql.exec(`WITH RECURSIVE rows(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM rows WHERE n<99999)
      INSERT INTO visit_order(id,actor,session,started,revision)
      SELECT 'tool',printf('u-%064x',n+10),'lost-tab',?,1 FROM rows`, now);
    db.sql.exec(`INSERT INTO visits(id,actor,shard,seen) SELECT id,actor,1,? FROM visit_order`, seen);
  });
  // Every lease was last renewed at the start: by the admission window it has expired.
  fill(now);
  const at = now + 300001;
  assert.equal(send(launch("new-lease",at)(),at).applied, true);
  const [{n}] = db.sql.exec("SELECT count(*) AS n FROM visit_order").toArray();
  assert.ok(n > 99900 && n <= 100000, String(n));
  assert.equal(read(at).active, 1);
  // A late ping or leave from a recycled session cannot apply.
  const lost = actor(10);
  assert.equal(send({...launch("lost-tab",now)(2),owner:lost.id},at,lost).applied, false);
  assert.equal(send({...launch("lost-tab",now)(3,"leave"),owner:lost.id},at,lost).applied, false);
});

test("#29589 at capacity, open records with live leases still refuse a new visitor", t=>{
  const {db, send} = fixture(t);
  const at = now + 300001;
  db.transactionSync(()=>{
    db.sql.exec(`WITH RECURSIVE rows(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM rows WHERE n<99999)
      INSERT INTO visit_order(id,actor,session,started,revision)
      SELECT 'tool',printf('u-%064x',n+10),'long-tab',?,40 FROM rows`, now);
    db.sql.exec(`INSERT INTO visits(id,actor,shard,seen) SELECT id,actor,1,? FROM visit_order`, at - 1000);
  });
  assert.throws(()=>send(launch("new-lease",at)(),at), {status:409});
});

test("2,048 ordered renewals and 2,048 delayed leaves need no occupancy scans", t=>{
  const db = catalogDb();
  t.after(db.close);
  let scans = 0, statements = 0;
  const catalog = new Catalog({exec(query, ...args) {
    statements++;
    if (/count\s*\(|group by/i.test(query)) scans++;
    return db.sql.exec(query, ...args);
  }}, seeds);
  const users = 2048;
  db.sql.exec(`WITH RECURSIVE rows(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM rows WHERE n<?)
    INSERT INTO visits(id,actor,shard,seen)
    SELECT 'tool',printf('u-%064x',n),1,? FROM rows`, users-1, now);
  db.sql.exec(`INSERT INTO visit_order(id,actor,session,started,revision)
    SELECT id,actor,'live-tab',?,1 FROM visits`, now);
  const renew = launch("live-tab")(2);
  const stale = launch("dead-tab",now-1)(3,"leave");
  statements = scans = 0;
  for (let i=0;i<users;i++) {
    const user = actor(i);
    const submit = command => db.transactionSync(()=>catalog.write(user,{...command,owner:user.id},now+30000));
    assert.equal(submit(renew).applied, true);
    assert.equal(submit(stale).applied, false);
  }
  t.diagnostic(JSON.stringify({renewals:users, staleLeaves:users, statements, scans}));
  assert.equal(scans, 0);
  assert.ok(statements <= 6*users);
  assert.equal(catalog.read(alice,now+90000).listings[0].active, users);
});
