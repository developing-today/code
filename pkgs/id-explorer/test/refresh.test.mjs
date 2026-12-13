import assert from "node:assert/strict";
import test from "node:test";
import { createReadPool, retryAfter, readJson } from "../community/refresh.mjs";

// Virtual monotonic time, no network and no wall-clock timing assertions.
function clock(seed = 123456789) {
  let time = 0, peak = 0;
  const timers = new Map();
  const random = () => {
    seed = (Math.imul(1664525,seed) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  function schedule(fn,ms) {
    const key = Symbol();
    timers.set(key,{fn,at:time+ms});
    peak = Math.max(peak,timers.size);
    return key;
  }
  async function advance(ms) {
    const until = time + ms;
    for (let n=0;n<100000;n++) {
      // Settle the promise from the reader and its continuation.
      await Promise.resolve();
      await Promise.resolve();
      let key;
      let at = Infinity;
      for (const [id,t] of timers) {
        if (t.at < at) { key=id; at=t.at; }
      }
      if (at>until) { time=until; return; }
      time=at;
      const {fn} = timers.get(key);
      timers.delete(key);
      fn();
    }
    throw new Error("timer loop");
  }
  return {
    now:()=>time, schedule, clear:key=>timers.delete(key), random, advance,
    size:()=>timers.size, peak:()=>peak,
  };
}

test("read slots are bounded, fair and reusable with thousands of watches",async t=>{
  const c=clock(), pool=createReadPool({...c,concurrency:8,capacity:2048});
  const starts=[], applied=[], subscriptions=[];
  for (let i=0;i<2048;i++) subscriptions.push(pool.watch({
    interval:60000,immediate:true,
    read() {
      starts.push(i);
      return new Promise(resolve=>c.schedule(()=>resolve(i),10));
    },
    apply:v=>applied.push(v),
  }));
  assert.throws(()=>pool.watch({interval:1,read(){}}),RangeError);
  assert.equal(c.size(),1);
  await c.advance(0);
  assert.equal(starts.length,8);
  assert.equal(pool.stats().queued,2040);
  await c.advance(2560);
  assert.deepEqual(starts,Array.from({length:2048},(_,i)=>i));
  assert.deepEqual(applied,starts);
  assert.equal(pool.stats().peak,8);
  assert.ok(c.peak()<=17); // One deadline plus a timeout and test reply per active request.
  t.diagnostic(JSON.stringify({virtualMilliseconds:c.now(),timerPeak:c.peak(),...pool.stats()}));
  for (const s of subscriptions) s.stop();
  assert.equal(pool.stats().queued,0);
  assert.equal(c.size(),0);
});

test("moving and removing deadlines matches an independent sorted schedule",async()=>{
  const c=clock(77),pool=createReadPool({...c,concurrency:3,random:()=>0});
  let seq=0;
  const expected=new Map(),seen=[],handles=[];
  const add=i=>{
    const ms=10+(i*17)%91;
    expected.set(i,{at:c.now()+ms,seq:++seq,ms});
    handles[i]=pool.watch({interval:ms,read:()=>{ seen.push(i); }});
  };
  for(let i=0;i<256;i++) add(i);
  for(let round=0;round<128;round++) {
    for(let op=0;op<32;op++) {
      const i=Math.floor(c.random()*256), x=expected.get(i);
      if (!x) add(i);
      else if (c.random()<0.4) { handles[i].stop(); expected.delete(i); }
      else { handles[i].defer(); x.at=c.now()+x.ms; x.seq=++seq; }
    }
    const due=[...expected].filter(([,x])=>x.at<=c.now()+7)
      .sort(([,a],[,b])=>a.at-b.at||a.seq-b.seq);
    for(const [,x] of due) { x.at+=x.ms; x.seq=++seq; }
    await c.advance(7);
    assert.deepEqual(seen.splice(0),due.map(([id])=>id));
    assert.equal(pool.stats().queued,expected.size);
    assert.equal(c.size(),1);
  }
});

test("late reads cannot commit after a user action, hide or disposal",async()=>{
  const c=clock(), pool=createReadPool({...c,random:()=>0,concurrency:1});
  const owner=new AbortController(), reads=[],writes=[];
  const watch=pool.watch({
    signal:owner.signal, immediate:true, interval:1000,
    read:signal=>new Promise(resolve=>reads.push({signal,resolve})),
    apply:value=>writes.push(value),
  });
  await c.advance(0);
  watch.defer();
  assert.ok(reads[0].signal.aborted);
  await c.advance(2000);
  assert.equal(reads.length,1); // Even a slow cancellation retains its slot.
  reads[0].resolve("old");
  await c.advance(1000);
  assert.equal(reads.length,2);
  pool.pause(true);
  assert.ok(reads[1].signal.aborted);
  pool.pause(false);
  pool.pause(false);
  reads[1].resolve("hidden");
  await c.advance(0);
  assert.equal(reads.length,3);
  reads[2].resolve("current");
  await c.advance(1000);
  owner.abort();
  reads[3].resolve("disposed");
  await c.advance(50000);
  assert.deepEqual(writes,["current"]);
  assert.equal(pool.stats().watching,0);
  assert.equal(c.size(),0);
});

test("timeouts release cooperating tasks, retry hints survive reconnect and success resets delay",async()=>{
  const c=clock(), pool=createReadPool({...c,random:()=>0});
  const starts=[], errors=[], applied=[];
  let enabled=true;
  pool.watch({interval:100, timeout:50, immediate:true, enabled:()=>enabled,
    read(signal) {
      starts.push(c.now());
      if (starts.length===1) return new Promise((_,reject)=>{
        signal.addEventListener("abort",()=>reject(signal.reason),{once:true});
      });
      if (starts.length===2) throw Object.assign(Error("busy"),{retryAfterMs:2500});
      if (starts.length===3) enabled=false;
      return "new";
    },
    apply:value=>applied.push(value),
    onError:error=>errors.push(error),
  });
  await c.advance(250);
  assert.deepEqual(starts,[0,250]);
  assert.equal(pool.stats().timeouts,1);
  assert.match(errors[0].message,/timed out/);
  for(let i=0;i<20;i++) { pool.pause(true); pool.pause(false); }
  await c.advance(2499);
  assert.equal(starts.length,2);
  await c.advance(101);
  assert.equal(errors.length,2);
  assert.deepEqual(applied,[]);
  assert.equal(pool.stats().skipped,1);
  enabled=true;
  await c.advance(100);
  assert.deepEqual(starts,[0,250,2750,2950]);
  assert.deepEqual(applied,["new"]);
  const delay=value=>retryAfter(new Response(null,{headers:{"Retry-After":value}}),1000);
  assert.equal(delay("15"),15000);
  assert.equal(delay(new Date(7000).toUTCString()),6000);
  assert.equal(delay("invalid"),0);
});

test("2,048 reconnecting clients spread their first reads across the recovery window",async t=>{
  const c=clock(92008);
  const bins=Array(50).fill(0);
  const clients=Array.from({length:2048},()=>{
    const pool=createReadPool(c);
    const subscription=pool.watch({interval:30000,read:()=>{bins[Math.floor(c.now()/100)]++;}});
    pool.pause(true);
    return {pool,subscription};
  });
  assert.equal(c.size(),0);
  for(const {pool} of clients) { pool.pause(false); pool.pause(false); }
  await c.advance(5000);
  assert.equal(bins.reduce((a,b)=>a+b,0),2048);
  assert.ok(Math.max(...bins)<80);
  for(const {subscription} of clients) subscription.stop();
  assert.equal(c.size(),0);
  t.diagnostic(JSON.stringify({virtualClients:clients.length,windowMs:5000,bucketMs:100,
    synchronizedPeak:clients.length,spreadPeak:Math.max(...bins)}));
});

test("proxy overload keeps the retry hint even without JSON",async()=>{
  for(const body of ["<html>busy</html>","","null"]) {
    const res=new Response(body,{status:503,headers:{"Retry-After":"45"}});
    assert.deepEqual(await readJson(res),{});
    assert.equal(retryAfter(res),45000);
  }
  await assert.rejects(readJson(new Response("invalid")),SyntaxError);
});

test("event bursts request one follow-up and never bypass backoff or disposal",async()=>{
  const c=clock(),pool=createReadPool({...c,random:()=>0});
  const starts=[];
  let release;
  const sub=pool.watch({interval:30000,read(){
    starts.push(c.now());
    if (starts.length===1) return new Promise(r=>{ release=r; });
    if (starts.length===2) throw Object.assign(Error("busy"),{retryAfterMs:120000});
  }});
  const burst=()=>{ for(let i=0;i<10000;i++) sub.invalidate(); };
  burst();
  await c.advance(10);
  burst();
  release();
  await c.advance(989);
  assert.deepEqual(starts,[0]);
  await c.advance(1);
  burst();
  await c.advance(119999);
  assert.deepEqual(starts,[0,1000]);
  await c.advance(1);
  assert.deepEqual(starts,[0,1000,121000]);
  sub.stop();
  burst();
  assert.equal(c.size(),0);
});

test("chat notifications are coalesced independently of the idle polling period",async()=>{
  const c=clock(),pool=createReadPool({...c,random:()=>0});
  const starts=[];
  const chat=pool.watch({interval:24000,minSpacing:180,immediate:true,read(){starts.push(c.now());}});
  await c.advance(5);
  for(let i=0;i<500;i++) chat.invalidate();
  await c.advance(174);
  assert.deepEqual(starts,[0]);
  await c.advance(1);
  assert.deepEqual(starts,[0,180]);
  chat.stop();
  assert.equal(c.size(),0);
});
