import assert from "node:assert/strict";
import { test } from "node:test";
import { Catalog } from "../src/catalog.mjs";
import { catalogDb } from "./catalog-db.mjs";

const actor = i => ({id:"u-"+i.toString(16).padStart(64,"0")});
const app = {id:"app", namespace:"id", name:"App", shards:1};
const ping = {op:"ping", id:app.id, shard:1};
const leave = {...ping,op:"leave"};
const visit = (i, session, started, revision = 1, op = "ping") =>
  ({...ping, owner:actor(i).id, lease:{session,started,revision}, op});

function setup(t, db = catalogDb()) {
  t.after(db.close);
  let c = new Catalog(db.sql,[app]);
  const send = (i, now, cmd = ping) => db.transactionSync(()=>c.write(actor(i),cmd,now));
  const check = (now, active, peak, users) => {
    const row = JSON.parse(c.responseBody(actor(0),100,now)).listings[0];
    assert.deepEqual([row.active,row.peak,row.shardPeak,row.users], [active,peak,peak,users]);
  };
  return {db, send, check, reopen:()=>{ c = new Catalog(db.sql,[app]); }};
}

test("oracle: 1,500 joins, renewals, leaves and clock reversals match an independent lease map", t=>{
  const {send, check, reopen} = setup(t);
  let state = 13285, peak = 0, now = 1_000_000;
  const draw = n => {
    state = (Math.imul(1664525,state)+1013904223) >>> 0;
    return Math.floor(state/4294967296*n);
  };
  const seen = new Map();
  for (let step=0;step<1500;step++) {
    now += draw(12) === 0 ? -draw(55000) : draw(9000);
    const i = draw(31);
    const cmd = draw(5) ? ping : leave;
    send(i,now,cmd);
    if (cmd === ping) seen.set(i,now);
    else if (seen.has(i)) seen.set(i,null);
    // Retain expired timestamps. They can become active again on rewind.
    const active = [...seen.values()].filter(at=>at !== null && at+90000 > now).length;
    if (cmd === ping) peak = Math.max(peak,active);
    if (step%113 === 0) reopen();
    check(now,active,peak,seen.size);
  }
});

test("old visit rows hydrate lazily, including expiry at the exact TTL and future renewals", t=>{
  const db = catalogDb();
  db.sql.exec(`CREATE TABLE visits(id TEXT NOT NULL, actor TEXT NOT NULL, shard INTEGER NOT NULL,
    seen INTEGER, PRIMARY KEY(id,actor))`);
  db.sql.exec("INSERT INTO visits VALUES ('app',?,1,0), ('app',?,1,100)",actor(1).id,actor(2).id);
  const {send, check, reopen} = setup(t,db);
  send(3,90000);
  check(90000,2,2,3);
  // Renewal before the previous count revives an expired visitor.
  send(1,89999);
  check(89999,3,3,3);
  send(3,89999);
  check(89999,3,3,3);
  send(2,105000);
  // This actor had expired, so the rejoin includes two other leases.
  check(105000,3,3,3);
  send(3,115000);
  send(3,110000);
  reopen();
  send(4,110001);
  check(110001,4,4,4);
});

test("rollback, delayed ordered leaves and a legacy join preserve exact peaks", t=>{
  const {db, send, check, reopen} = setup(t);
  const first = (rev,op)=>visit(1,"first-tab",100,rev,op);
  const next = (rev,op)=>visit(1,"second-tab",110,rev,op);
  send(1,100,first(1));
  const other = new Catalog(db.sql,[app]);
  assert.throws(()=>db.transactionSync(()=>{
    other.write(actor(2),ping,105);
    throw Error("abort join");
  }),/abort join/);
  send(1,110,next(1));
  assert.equal(send(1,111,first(3,"leave")).applied,false);
  send(3,112);
  check(112,2,2,2);
  assert.throws(()=>db.transactionSync(()=>{
    other.write(actor(1),next(3,"leave"),113);
    throw Error("abort leave");
  }),/abort leave/);
  reopen();
  send(4,114);
  check(114,3,3,3);
  assert.equal(send(1,115,next(3,"leave")).applied,true);
  assert.equal(send(1,116,next(2)).applied,false);
  send(2,117);
  check(117,3,3,4);
});

test("publication can expand and shrink a listing without carrying counts across topologies", t=>{
  const db = catalogDb();
  t.after(db.close);
  const c = new Catalog(db.sql,[]);
  const send = (i,cmd)=>db.transactionSync(()=>c.write(actor(i),cmd,100));
  const publish = shards => send(0,{op:"publish",listing:{namespace:actor(0).id,name:"A",shards},
    bytes:new Uint8Array([1]).buffer, filename:"app.dat", sha256:"a".repeat(64)});
  const {id} = publish(1);
  const join = (i,shard=1)=>send(i,{...ping,id,shard});
  join(1);
  publish(2);
  join(2,2);
  join(3);
  join(4,2);
  const read = ()=>c.read(actor(0),100).listings[0];
  const multi = read();
  assert.deepEqual([multi.active,multi.peak,multi.shardPeak],[4,4,2]);
  publish(1);
  join(5);
  const one = read();
  assert.deepEqual([one.active,one.peak,one.shardPeak],[3,4,3]);
});

test("ordered launch burst compares single-shard counts with the original multi-shard scan", t=>{
  const users = 2048;
  for (const shards of [2,1]) {
    const db = catalogDb();
    t.after(db.close);
    let statements = 0, scans = 0, quotas = 0, counted = 0;
    const c = new Catalog({exec(query,...args) {
      statements++;
      if (/count\(\*\).*FROM visits WHERE id = \? AND seen >/s.test(query)) scans++;
      if (/^SELECT count\(\*\) AS n FROM (visits|visit_order)$/.test(query)) quotas++;
      if (/^SELECT coalesce\(sum\(n\), 0\) AS n FROM (visit_users|table_counts)/.test(query)) counted++;
      return db.sql.exec(query,...args);
    }},[{...app,shards}]);
    statements = 0;
    for (let i=0;i<users;i++) db.transactionSync(()=>
      c.write(actor(i),visit(i,"burst-session",100),100));
    t.diagnostic(JSON.stringify({shards,users,statements,occupancyAggregates:scans,capacityScans:quotas,capacityCounters:counted}));
    assert.equal(scans,shards === 1 ? 1 : users);
    // Both capacity checks read trigger-kept counters, never a full count (#29589).
    assert.equal(quotas,0);
    assert.equal(counted,users*2);
    const row = c.read(actor(0),100).listings[0];
    assert.deepEqual([row.active,row.peak,row.shardPeak,row.users],[users,users,users,users]);
  }
});

test("#29589 counters: a store written before the lifetime counters counts its visits once, then follows every write", t=>{
  const db = catalogDb();
  t.after(db.close);
  db.sql.exec(`CREATE TABLE visits (id TEXT NOT NULL, actor TEXT NOT NULL, shard INTEGER NOT NULL, seen INTEGER, PRIMARY KEY(id, actor))`);
  db.sql.exec(`CREATE TABLE visit_order (id TEXT NOT NULL, actor TEXT NOT NULL, session TEXT NOT NULL, started INTEGER NOT NULL, revision INTEGER, PRIMARY KEY(id, actor))`);
  for (let i=0;i<300;i++) {
    db.sql.exec("INSERT INTO visits VALUES (?,?,1,NULL)", i%3 ? app.id : "other", actor(1000+i).id);
    db.sql.exec("INSERT INTO visit_order VALUES (?,?,'s',1,NULL)", app.id, actor(1000+i).id);
  }
  let c = new Catalog(db.sql,[app]);
  const users = () => JSON.parse(c.responseBody(actor(0),100,100)).listings[0].users;
  assert.equal(users(), 200);
  assert.deepEqual(db.sql.exec("SELECT id, n FROM visit_users ORDER BY id").toArray(), [{id:"app",n:200},{id:"other",n:100}]);
  assert.equal(db.sql.exec("SELECT n FROM table_counts WHERE name='visit_order'").toArray()[0].n, 300);
  for (let i=0;i<5;i++) db.transactionSync(()=>c.write(actor(i),visit(i,"burst-session",100),100));
  // A renewal or a second session for the same account adds no lifetime user.
  db.transactionSync(()=>c.write(actor(0),visit(0,"burst-session",100,2),101));
  assert.equal(users(), 205);
  // Reopening the object keeps the counters instead of counting again.
  c = new Catalog(db.sql,[app]);
  assert.equal(users(), 205);
  assert.equal(db.sql.exec("SELECT n FROM table_counts WHERE name='visit_order'").toArray()[0].n, 305);
  assert.deepEqual(db.sql.exec("SELECT n FROM visit_users WHERE id='app'").toArray()[0].n,
    db.sql.exec("SELECT count(*) AS n FROM visits WHERE id='app'").toArray()[0].n);
});

test("#29589 capacity: at 100,000 visit records a new account recycles closed records and keeps lifetime users; live leases still refuse", t=>{
  const db = catalogDb();
  t.after(db.close);
  let c = new Catalog(db.sql,[app]);
  const users = now => JSON.parse(c.responseBody(actor(0),100,now)).listings[0].users;
  const fill = seen => db.transactionSync(()=>db.sql.exec(`WITH RECURSIVE rows(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM rows WHERE n<99999)
    INSERT INTO visits(id,actor,shard,seen) SELECT ?,printf('u-%064x',n+100000),1,? FROM rows`, app.id, seen));
  const size = () => db.sql.exec("SELECT count(*) AS n FROM visits").toArray()[0].n;
  // Every record closed: the next account is admitted and counted, and the table stays at the cap.
  fill(null);
  assert.equal(users(100), 100000);
  db.transactionSync(()=>c.write(actor(1),visit(1,"burst-session",100),100));
  assert.equal(users(100), 100001);
  assert.ok(size() <= 100000 && size() > 99900, String(size()));
  assert.equal(db.sql.exec("SELECT n FROM table_counts WHERE name='visits'").toArray()[0].n, size());
  // The newcomer's own record is the newest, so it is never the first recycled.
  assert.equal(db.sql.exec("SELECT count(*) AS n FROM visits WHERE actor=?", actor(1).id).toArray()[0].n, 1);
  // A full directory of live leases still refuses a new account.
  const live = catalogDb();
  t.after(live.close);
  c = new Catalog(live.sql,[app]);
  live.transactionSync(()=>live.sql.exec(`WITH RECURSIVE rows(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM rows WHERE n<99999)
    INSERT INTO visits(id,actor,shard,seen) SELECT ?,printf('u-%064x',n+100000),1,? FROM rows`, app.id, 100));
  assert.throws(()=>live.transactionSync(()=>c.write(actor(2),visit(2,"burst-session",100),100)), {status:409});
  // Once those leases expire, the same account is admitted.
  live.transactionSync(()=>c.write(actor(2),visit(2,"burst-session",200000),200000));
  assert.equal(JSON.parse(c.responseBody(actor(0),100,200000)).listings[0].users, 100001);
});

test("#29589 retired keys: a recycled account that returns is not counted twice, the newest keys are kept, and older counters survive the upgrade", t=>{
  const db = catalogDb();
  t.after(db.close);
  let c = new Catalog(db.sql,[app],{retiredKeys:40});
  const users = now => JSON.parse(c.responseBody(actor(0),100,now)).listings[0].users;
  const count = q => db.sql.exec(q).toArray()[0].n;
  const join = (i, now = 100) => db.transactionSync(()=>c.write(actor(i),visit(i,"burst-session",now),now));
  db.transactionSync(()=>db.sql.exec(`WITH RECURSIVE rows(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM rows WHERE n<99999)
    INSERT INTO visits(id,actor,shard,seen) SELECT ?,printf('u-%064x',n+100000),1,NULL FROM rows`, app.id));
  join(1);
  assert.equal(users(100), 100001);
  // The first 32 closed records were recycled and their keys retired.
  assert.equal(count("SELECT count(*) AS n FROM visit_retired"), 32);
  assert.equal(count(`SELECT count(*) AS n FROM visit_retired WHERE actor = '${actor(100000).id}'`), 1);
  // Returning accounts take their key back and add no lifetime user.
  join(100000);
  join(100031);
  assert.equal(users(100), 100001);
  assert.equal(count("SELECT count(*) AS n FROM visit_retired"), 30);
  // A second recycle at capacity keeps only the newest 40 retired keys.
  for (let i=2;count("SELECT count(*) AS n FROM visits")<100000;i++) join(i);
  const before = users(100);
  join(500);
  assert.equal(users(100), before+1);
  assert.equal(count("SELECT count(*) AS n FROM visit_retired"), 40);
  // The oldest retired key was dropped, so that account counts once more.
  assert.equal(count(`SELECT count(*) AS n FROM visit_retired WHERE actor = '${actor(100001).id}'`), 0);
  join(100001);
  assert.equal(users(100), before+2);
  // A newer retired key still holds.
  const kept = db.sql.exec("SELECT actor FROM visit_retired ORDER BY seq DESC LIMIT 1").toArray()[0].actor;
  db.transactionSync(()=>c.write({id:kept},{...ping,owner:kept,lease:{session:"burst-session",started:100,revision:1}},100));
  assert.equal(users(100), before+2);
  // The visits counter still matches the table after both recycles.
  assert.equal(count("SELECT n FROM table_counts WHERE name='visits'"), count("SELECT count(*) AS n FROM visits"));

  // A store counted before retired keys existed keeps its counters on upgrade.
  const old = catalogDb();
  t.after(old.close);
  new Catalog(old.sql,[app]);
  for (const name of ["visits_users_first","visits_retire_delete"]) old.sql.exec(`DROP TRIGGER ${name}`);
  old.sql.exec("DROP TABLE visit_retired");
  old.sql.exec(`CREATE TRIGGER visits_users_insert AFTER INSERT ON visits BEGIN
    INSERT INTO visit_users(id, n) VALUES (NEW.id, 1) ON CONFLICT(id) DO UPDATE SET n = n + 1; END`);
  old.sql.exec("INSERT INTO visit_users(id, n) VALUES (?, 500)", app.id);
  c = new Catalog(old.sql,[app]);
  assert.equal(JSON.parse(c.responseBody(actor(0),100,100)).listings[0].users, 500);
  old.transactionSync(()=>c.write(actor(7),visit(7,"burst-session",100),100));
  assert.equal(JSON.parse(c.responseBody(actor(0),100,100)).listings[0].users, 501);
  const names = old.sql.exec("SELECT name FROM sqlite_master WHERE type='trigger' AND name LIKE 'visits_users%'").toArray().map(r=>r.name);
  assert.deepEqual(names, ["visits_users_first"]);
});
