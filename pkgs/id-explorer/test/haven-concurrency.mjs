// Usage: node test/haven-concurrency.mjs (no arguments, Node 24).
// Opt-in loopback workload. Real HTTP sockets, routing, commands and SQLite.
// The client identities below replace Launchpad sessions. No public endpoint,
// external credentials, Cloudflare scheduler, TLS or production database.
import assert from "node:assert/strict";
import { once } from "node:events";
import { Agent, createServer, request } from "node:http";
import { routeHaven, serveHaven } from "../src/haven.mjs";
import { catalogDb } from "./catalog-db.mjs";

if (process.argv.length!==2) throw Error("Usage: node test/haven-concurrency.mjs");

const docks=64, berths=32, clients=docks*berths;
const host="127.0.0.1", shards=new Map(), sockets=new Set();
const report={clients,docks,berths,peakSockets:0,requests:0,failures:0,phases:{}};
let queries=0,connections=0;
const store={
  idFromName:name=>name,
  get(id) {
    if (!shards.has(id)) {
      const storage=catalogDb(), exec=storage.sql.exec;
      storage.sql.exec=(...args)=>{queries++; return exec(...args);};
      shards.set(id,{id,storage});
    }
    return {fetch:(url,init)=>serveHaven(shards.get(id),store,new Request(url,init))};
  },
};
const agent=()=>new Agent({keepAlive:true,maxSockets:1,maxFreeSockets:1});
const people=Array.from({length:clients},(_,i)=>({
  agent:agent(),token:crypto.randomUUID(),dock:i%docks+1,seat:Math.floor(i/docks)+1,
}));
const actors=new Map(people.map((p,i)=>[p.token,{id:"synthetic-"+i}]));
let origin;
let barrier;

const server=createServer({keepAliveTimeout:120_000},async(req,res)=>{
  try {
    // Only the in-process clients receive a nonce. Never forward a supplied
    // URL, credential, or host name into another service.
    const actor=actors.get(req.headers["x-test-session"]);
    if (!actor || !/^[/]try[/]haven[/]api[?]dock=[1-9][0-9]?$/.test(req.url) ||
        !["GET","POST"].includes(req.method) || req.headers["transfer-encoding"] ||
        Number(req.headers["content-length"]??0)>256) {
      res.writeHead(400).end();
      return;
    }
    const headers=new Headers();
    for (const k of ["origin","content-type","content-length","if-none-match","x-haven-view"])
      if (req.headers[k]) headers.set(k,req.headers[k]);
    let body="";
    for await (const chunk of req) body+=chunk;
    const incoming=new Request(origin+req.url,{method:req.method,headers,body:body||undefined});
    if (barrier) await barrier(req.socket);
    const result=await routeHaven(incoming,store,actor);
    res.writeHead(result.status,Object.fromEntries(result.headers));
    res.end(Buffer.from(await result.arrayBuffer()));
  } catch (error) {
    if (!res.headersSent) res.writeHead(500);
    res.end();
    console.error(error.message);
  }
});
server.on("connection",socket=>{
  connections++;
  sockets.add(socket);
  report.peakSockets=Math.max(report.peakSockets,sockets.size);
  socket.once("close",()=>sockets.delete(socket));
});

function exchange(p,order,conditional=false,reuse=false) {
  const body=order && JSON.stringify(order);
  const headers={"x-test-session":p.token};
  if (body) Object.assign(headers,{origin,"content-type":"application/json","content-length":Buffer.byteLength(body)});
  if (conditional) headers["if-none-match"]=p.tag;
  if (reuse) headers["x-haven-view"]=p.view;
  return new Promise((resolve,reject)=>{
    const req=request(origin+"/try/haven/api?dock="+p.dock,{
      headers,method:body?"POST":"GET",agent:p.agent,signal:AbortSignal.timeout(45_000),
    },res=>{
      const chunks=[];
      res.on("data",chunk=>chunks.push(chunk));
      res.once("error",reject);
      res.once("end",()=>resolve({status:res.statusCode,tag:res.headers.etag,view:res.headers["x-haven-view"],body:Buffer.concat(chunks)}));
    });
    req.once("error",reject);
    req.end(body);
  });
}

// Whole client request latency, including scheduling and the barrier when used.
// Report status counts separately so expected conflicts never hide failures.
async function phase(name,rounds,send,check) {
  const times=[],status={};
  const start=performance.now(),before=queries;
  let bytes=0;
  for (const group of rounds) {
    const outcomes=await Promise.allSettled(group.map(async p=>{
      const t=performance.now();
      const response=await send(p);
      times.push(performance.now()-t);
      status[response.status]=(status[response.status]??0)+1;
      bytes+=response.body.length;
      check(p,response);
    }));
    report.requests+=group.length;
    const failed=outcomes.filter(o=>o.status==="rejected");
    report.failures+=failed.length;
    if (failed.length) throw failed[0].reason;
  }
  times.sort((a,b)=>a-b);
  const q=p=>+times[Math.ceil(times.length*p/100)-1].toFixed(2);
  report.phases[name]={requests:times.length,status,bytes,sql:queries-before,
    elapsedMs:Math.round(performance.now()-start),p50Ms:q(50),p95Ms:q(95),p99Ms:q(99)};
}

const read=(p,res,version,reuse=false)=>{
  assert.equal(res.status,200);
  assert.ok(res.tag);
  const data=JSON.parse(res.body);
  assert.ok(res.view);
  assert.equal(Object.hasOwn(data,"reuse"),reuse);
  if (reuse) {
    assert.equal(data.reuse,p.view);
    assert.equal(res.view,p.view);
    assert.deepEqual(Object.keys(data).sort(),["me","reuse","signedIn","version"]);
  }
  const frame=reuse ? {...p.frame,me:data.me,signedIn:data.signedIn,version:data.version} : data;
  p.frame=frame;
  p.view=res.view;
  if (version!==undefined) assert.equal(frame.version,version);
  assert.equal(frame.me.id,p.seat);
  assert.equal(frame.signedIn,true);
  assert.doesNotMatch(JSON.stringify(frame.members),/synthetic-|"(owner|energy|stock|refill|seatRevision)":/);
  p.tag=res.tag;
  p.seatRevision=frame.me.seatRevision;
  assert.ok(p.seatRevision);
  return frame;
};
const disconnect=async()=>{
  const pending=Array.from(sockets,s=>once(s,"close"));
  for (const p of people) p.agent.destroy();
  await Promise.all(pending);
};

try {
  server.listen(0,host,clients);
  await once(server,"listening");
  origin="http://"+host+":"+server.address().port;
  // One founder per dock per round. Unique account and persistent socket
  // per berth, using the revision just committed by the previous round.
  const groups=Array.from({length:berths},(_,i)=>people.slice(i*docks,(i+1)*docks));
  await phase("join",groups,p=>exchange(p,{op:"join",pet:0,version:p.seat-1}),
    (p,res)=>assert.equal(read(p,res,p.seat).members.length,p.seat));
  assert.equal(shards.size,docks);
  assert.equal(sockets.size,clients);
  await phase("full",[people],p=>exchange(p),(p,res)=>{
    const frame=read(p,res,berths);
    assert.equal(frame.members.length,berths);
    assert.deepEqual(frame.me.stock,[1,1,1]);
  });

  // Hold every request open until every distinct socket has arrived.
  // Timeout turns FD exhaustion or a dropped client into a failed run.
  const waiting=new Set();
  let release;
  const gate=new Promise(resolve=>{release=resolve;});
  let timedOut=false;
  const timeout=setTimeout(()=>{timedOut=true;release();},30_000);
  barrier=socket=>{
    waiting.add(socket);
    if (waiting.size===clients) release();
    return gate;
  };
  try {
    await phase("idle",[people],p=>exchange(p,null,true),(p,res)=>{
      assert.equal(res.status,304);
      assert.equal(res.tag,p.tag);
      assert.equal(res.body.length,0);
    });
  } finally {
    clearTimeout(timeout);
    barrier=null;
  }
  assert.equal(timedOut,false,"not all sockets reached the poll barrier");
  report.simultaneousPolls=waiting.size;
  assert.equal(waiting.size,clients);
  assert.equal(connections,clients);
  assert.equal(report.phases.idle.sql,0);

  // Everyone acts on the same full read. Each owner's independent gather
  // must commit once and every dock revision in the interval must appear.
  const commits=new Set();
  let fullBodies=0;
  await phase("independent",[people],p=>exchange(p,{
    op:"gather",good:1,version:berths,seatRevision:p.seatRevision,
  },false,true),(p,res)=>{
    const previous=p.seatRevision;
    const frame=read(p,res,undefined,true);
    fullBodies+=Buffer.byteLength(JSON.stringify(frame));
    assert.notEqual(frame.me.seatRevision,previous);
    assert.deepEqual(frame.me.stock,[1,2,1]);
    assert.equal(frame.me.energy,5);
    assert.ok(frame.version>berths && frame.version<=2*berths);
    commits.add(p.dock+"-"+frame.version);
  });
  assert.equal(commits.size,clients);
  report.independentFullBodyBytes=fullBodies;
  assert.ok(report.phases.independent.bytes*10<fullBodies);
  // The current owner stock and version must match an unhinted full read
  // even if many other seats gathered since our particular response.
  await phase("settled",[people],p=>exchange(p,null,false,true),(p,res)=>{
    const frame=read(p,res,2*berths,true);
    assert.deepEqual(frame.me.stock,[1,2,1]);
  });
  await phase("compare",[people],p=>exchange(p),(p,res)=>{
    const prior=p.frame;
    const frame=read(p,res,2*berths);
    // Refill is a live countdown and can tick between HTTP requests.
    assert.deepEqual(frame,{...prior,me:{...prior.me,refill:frame.me.refill}});
  });
  assert.equal(report.phases.settled.sql,0);
  assert.ok(report.phases.settled.bytes*10<report.phases.compare.bytes);

  // The legacy conflict oracle is one accepted spend per dock, regardless of arrival
  // order. Every stale sibling must be refused, never retried automatically.
  const winners=new Map();
  await phase("contended",[people],p=>exchange(p,{op:"gather",good:0,version:2*berths}),(p,res)=>{
    if (res.status===409) return;
    const frame=read(p,res,2*berths+1);
    assert.deepEqual(frame.me.stock,[2,2,1]);
    assert.ok(!winners.has(p.dock));
    winners.set(p.dock,p.seat);
  });
  assert.equal(winners.size,docks);
  assert.equal(report.phases.contended.status[409],clients-docks);
  await disconnect();
  // Evict in-memory projections by replacing each storage facade while
  // keeping its SQLite database. Every reconnect must rebuild from the row.
  for (const shard of shards.values()) shard.storage={...shard.storage};
  for (const p of people) p.agent=agent();
  await phase("reconnect",[people],p=>exchange(p,null,true,true),(p,res)=>{
    const frame=read(p,res,2*berths+1);
    assert.equal(frame.members.length,berths);
    assert.deepEqual(frame.me.stock,winners.get(p.dock)===p.seat?[2,2,1]:[1,2,1]);
  });
  assert.equal(connections,2*clients);
  assert.equal(sockets.size,clients);
  report.verified=true;
} finally {
  for (const p of people) p.agent.destroy();
  server.close();
  server.closeAllConnections();
  for (const shard of shards.values()) shard.storage.close();
  console.log("HAVEN LOOPBACK",JSON.stringify(report));
}
