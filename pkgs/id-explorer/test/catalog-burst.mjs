// Usage: node test/catalog-burst.mjs (no arguments). No network, persistent
// database or production credentials. The test runs the actual store handler.
import assert from "node:assert/strict";
import { catalogDb } from "./catalog-db.mjs";
import { storeResponse } from "../src/store.mjs";

if (process.argv.length !== 2) throw Error("usage: node test/catalog-burst.mjs");
const db = catalogDb();
const url = "https://id.test/try/store/api";
const users = 2048;
const actor = i=>({id:"u-"+i.toString(16).padStart(64,"0"),admin:false});
const counters = ()=>({sql:0, schema:0, visits:0});
let measured = counters();
const storage = {transactionSync:db.transactionSync,sql:{
  exec(sql,...params) {
    measured.sql++;
    if (/^CREATE/i.test(sql)) measured.schema++;
    if (/FROM visits/i.test(sql)) measured.visits++;
    return db.sql.exec(sql,...params);
  },
}};
async function observe(store,who) {
  const response = await storeResponse(new Request(url),store,who);
  assert.equal(response.status,200);
  const snapshot=await response.json();
  assert.deepEqual(snapshot.actor,who.guest ? {...who,guest:true} : who);
  return snapshot;
}
function verify(snapshot,i) {
  // Oracle: known fixture cardinality and mutually distinct viewer rows.
  const row = snapshot.listings.find(x=>x.id==="flight");
  assert.equal(row.users,100000);
  assert.equal(row.active,4096);
  assert.equal(row.activeByShard["1"],4096);
  assert.deepEqual(snapshot.groups,[]);
  assert.deepEqual(snapshot.namespaces,[actor(i).id,"g-reader-"+i]);
  assert.deepEqual(snapshot.following,i%2 ? ["id"] : []);
  assert.deepEqual(snapshot.library,i%3 ? [] : [{id:"flight",version:"Bundled",digest:null}]);
}
async function measure(cold,readers) {
  measured = counters();
  const start = performance.now();
  for(let offset=0;offset<readers;offset+=32) {
    await Promise.all(Array.from({length:Math.min(32,readers-offset)},async(_,index)=>{
      const i=offset+index;
      // A fresh wrapper on the same seeded SQLite database simulates the
      // schema and projection work of rebuilding the catalog per request.
      const store=cold ? {transactionSync:db.transactionSync,sql:{exec:storage.sql.exec}} : storage;
      verify(await observe(store,actor(i)),i);
    }));
  }
  const elapsedMs = Math.round(performance.now()-start);
  return {readers, ...measured, elapsedMs};
}

try {
  // Initialise tables separately. Insert history directly before the first
  // measured request, under a SQL handle that has never published a view.
  await observe(db,actor(0));
  const now=Date.now();
  db.transactionSync(()=>{
    db.sql.exec(`WITH RECURSIVE rows(n) AS (
        SELECT 0 UNION ALL SELECT n+1 FROM rows WHERE n<99999)
      INSERT INTO visits(id,actor,shard,seen)
      SELECT 'flight',printf('u-%064x',n),1,CASE WHEN n<4096 THEN ? ELSE NULL END FROM rows`,now);
    for (let i=0;i<users;i++) {
      const {id}=actor(i);
      db.sql.exec("INSERT INTO publishers VALUES (?,?)","g-reader-"+i,id);
      if (i%2) db.sql.exec("INSERT INTO follows VALUES (?,?)",id,"id");
      if (!(i%3)) db.sql.exec("INSERT INTO library VALUES (?,?,?,NULL)",id,"flight","Bundled");
    }
  });
  const cold=await measure(true,64);
  const warm=await measure(false,users);
  // One live-lease read per projection. Lifetime users come from the
  // trigger-kept visit_users table, not from counting every visit (#29589).
  assert.equal(cold.visits,64);
  assert.equal(warm.visits,1);
  assert.equal(warm.schema,cold.schema/64);
  // Bound the new fixed work separately from per-viewer queries. First
  // use adds five allowance schema statements, four checks of index state
  // and two keyset reads. Once warm, each new viewer still costs three.
  assert.ok(warm.sql < users*3+32+11);
  const hot = await measure(false,32);
  assert.equal(hot.sql,32*3);
  assert.equal(hot.visits,0);
  assert.equal(hot.schema,0);
  measured=counters();
  for(let i=0;i<users;i++) {
    const snapshot=await observe(storage,{...actor(i),guest:true});
    assert.deepEqual(snapshot.library,[]);
    assert.deepEqual(snapshot.following,[]);
    assert.deepEqual(snapshot.namespaces,[]);
  }
  assert.equal(measured.sql,0);
  console.log(JSON.stringify({visits:100000,active:4096,cold,warm,hot,guest:{readers:users,...measured}}));
} finally { db.close(); }
