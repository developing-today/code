// Opt in with node test/store-worker.mjs --load. One isolated SQLite
// Durable Object. No upstream identity provider or public network.
import assert from "node:assert/strict";
import { presenceClient } from "../community/presence.mjs";

export async function exercisePopulation(runtime) {
  const origin="https://id.test";
  const users=2048, concurrency=64, id="irc";
  const people=Array.from({length:users},(_,index)=>({
    owner:"u-"+(index+1).toString(16).padStart(64,"0"),index,
  }));
  const timings=new Map();
  const round=n=>Math.round(n*100)/100;
  let active=0,peak=0;
  async function call(owner,command) {
    const op=command?.op || "catalog";
    const started=performance.now();
    peak=Math.max(peak,++active);
    try {
      const response=await runtime.dispatchFetch(origin+"/try/store/api",{
        headers:{origin,"content-type":"application/json","x-publisher":owner,"x-curator":"0"},
        method:command?"POST":"GET",body:command?JSON.stringify(command):undefined,
      });
      const data=await response.json();
      assert.equal(response.status,200,op+": "+data.error);
      if (command?.lease) assert.equal(data.applied,true);
      if (!timings.has(op)) timings.set(op,[]);
      timings.get(op).push(performance.now()-started);
      return data;
    } finally { active--; }
  }
  async function phase(work) {
    let next=0;
    const lanes=Array.from({length:concurrency},async()=>{
      while (next<users) await work(people[next++]);
    });
    const settled=await Promise.allSettled(lanes);
    for (const result of settled) if (result.status==="rejected") throw result.reason;
  }
  const row=snapshot=>snapshot.listings.find(item=>item.id===id);
  const listing=row(await call(people[0].owner));
  assert.equal(listing.active,0);
  timings.clear();
  const start=performance.now();
  await phase(async user=>{
    const {owner,index}=user;
    const launch=presenceClient(cmd=>call(owner,cmd));
    user.handle=launch({id,owner,shard:1});
    await user.handle.ping();
    if (index%2===0) await call(owner,{
      op:"bookmark",owner,id,saved:true,version:listing.version ?? "",digest:null,
    });
  });
  // Hold all leases open. Alternate read/write order to mix cache hits,
  // private lookups and renewals. Verify against the known population.
  await phase(async({owner,index,handle})=>{
    if (index%2===0) await handle.ping();
    const snapshot=await call(owner);
    assert.equal(snapshot.actor.id,owner);
    assert.deepEqual(snapshot.library.map(entry=>entry.id),index%2===0?[id]:[]);
    const item=row(snapshot);
    assert.deepEqual([item.users,item.active,item.peak,item.shardPeak],[users,users,users,users]);
    if (index%2!==0) await handle.ping();
  });
  await phase(user=>user.handle.leave());
  const elapsedMs=round(performance.now()-start);
  assert.equal(active,0);
  assert.equal(peak,concurrency);
  const samples={};
  for (const [op,times] of timings) {
    times.sort((a,b)=>a-b);
    const quantile=q=>round(times[Math.ceil(q*times.length)-1]);
    samples[op]={requests:times.length,p50Ms:quantile(.5),p95Ms:quantile(.95),p99Ms:quantile(.99)};
  }
  assert.deepEqual(Object.fromEntries(Object.entries(samples).map(([k,v])=>[k,v.requests])),
    {ping:users*2,bookmark:users/2,catalog:users,leave:users});
  const closed=row(await call(people[0].owner));
  assert.deepEqual([closed.users,closed.active,closed.peak],[users,0,users]);
  console.log("Verified isolated workerd population",JSON.stringify({users,peak,elapsedMs,samples}));
}
