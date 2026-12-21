// Node 24. One disposable SQLite database, one sealed mirror, no network.
import assert from 'node:assert/strict'
import {mkdtempSync,rmSync,statSync} from 'node:fs'
import {availableParallelism,tmpdir} from 'node:os'
import {join} from 'node:path'
import {performance} from 'node:perf_hooks'
import {DatabaseSync} from 'node:sqlite'
import {parseArgs} from 'node:util'
import {isMainThread,parentPort,Worker,workerData} from 'node:worker_threads'
import {graphResponse,readFeed,feedQuery} from '../src/graph.mjs'
import {snapshot} from '../history-snapshot.mjs'

import {baseline,candidate,covering} from './actor-plans.mjs'

const {values}=parseArgs({options:{guard:{type:'string'},smoke:{type:'boolean'},'no-fts':{type:'boolean'}}})
const small=!!values.smoke,fts=!values['no-fts']
const seed=small?2048:16384
const groupSize=32,checkpoint=4096
const clock=()=>performance.now()
const duration=start=>clock()-start
const size=path=>statSync(path,{throwIfNoEntry:false})?.size??0
const origin='https://local.invalid'
const actors=Array.from({length:128},(_,i)=>'u-'+String(1+i).padStart(64,'0'))
const cabinets=Array.from({length:64},(_,i)=>'id:super/cabinet/'+i)
// A seeded, right-skewed distribution. The hottest actor owns roughly one fifth.
function mix(n) {
  n=Math.imul(n^(n>>>16),0x7feb352d)
  n=Math.imul(n^(n>>>15),0x846ca68b)
  return ((n^(n>>>16))>>>0)/2**32
}
const actor=n=>actors[Math.floor(mix(n)**3*actors.length)]
const target=n=>cabinets[Math.floor(mix(n+1000000)**3*cabinets.length)]
const text=n=>'Rally '+n+' scored '+(n*47%113)
const subjects=n=>new Set(Array.from({length:n},(_,i)=>target(i+1))).size

function describe(times) {
  assert.ok(times.length)
  const sorted=times.toSorted((a,b)=>a-b)
  const pct=q=>sorted[Math.ceil(sorted.length*q)-1]
  return {n:times.length,p50Ms:pct(.5),p95Ms:pct(.95),p99Ms:pct(.99),maxMs:sorted.at(-1),
    over1Ms:times.filter(x=>x>1).length,over10Ms:times.filter(x=>x>10).length}
}

// Cache one prepared statement per distinct SQL template on this connection.
// Binding values are per invocation, including repeated statements in a batch.
function adapter(db,write=false) {
  const cache=new Map()
  function prepare(sql) {
    // Defer prepare until execution. The Worker sends table and index DDL
    // in the same ordered batch.
    function statement() {
      if(!cache.has(sql))cache.set(sql,db.prepare(sql))
      return cache.get(sql)
    }
    function bind(...args) {
      return {sql,bind,run:()=>({meta:statement().run(...args)}),
        first:()=>statement().get(...args),all:()=>({results:statement().all(...args)})}
    }
    return bind()
  }
  return {prepare,batch(queries){
    assert.ok(write,'A read-only window attempted to initialize the schema')
    if(!fts&&queries.some(q=>q.sql.includes('VIRTUAL TABLE')))throw Error('Opted out of FTS')
    return queries.map(q=>q.run())
  }}
}

function workload() {
  const byActor=new Map(actors.map(a=>[a,[]]))
  for(let n=seed;n>=1;n--)byActor.get(actor(n)).push(n)
  const cold=actors.slice().reverse().find(a=>byActor.get(a).length>=3)
  const specs=[['hot',actors[0]],['tail',cold],['dense',actors[0],cabinets[0]],
    ['sparse',actors[0],cabinets.at(-1)],['absent',actors[0],'id:super/absent']]
  return specs.map(([name,user,key])=>{
    const all=byActor.get(user)
    const calls=Array.from({length:128},(_,i)=>{
      const before=seed+1-Math.floor(mix(999+i)*seed*.5)
      const start=all.findIndex(n=>n<before)
      const rows=start<0?[]:all.slice(start,start+257)
      const hits=key?rows.slice(0,256).filter(n=>target(n)===key):rows
      const next=hits.length>25?hits[24]:key&&rows.length>256?rows[255]:null
      const params=new URLSearchParams({feed:'mine',before:String(before),limit:'25'})
      if(key)params.set('target',key)
      return {params,seq:hits.slice(0,25),next}
    })
    return {name,user,calls,actorEvents:all.length,
      matchingEvents:key?all.filter(n=>target(n)===key).length:all.length}
  })
}
function reader(path,mirror) {
  const db=new DatabaseSync(path,{readOnly:true,timeout:5000})
  db.exec('PRAGMA busy_timeout=5000; PRAGMA query_only=ON; PRAGMA cache_size=-16384')
  const range={first:1,last:seed}
  if(mirror)range.format='preview-v1'
  return {driver:adapter(db),range,db,name:mirror?'sealed':'primary'}
}
const labels=['baseline','candidate','covering']
const designs=[baseline,candidate,covering]
const orders=[[0,1,2],[1,2,0],[2,0,1],[2,1,0],[1,0,2],[0,2,1]]

function pairedCases(r,c,plans) {
  const key=r.name+'_'+c.name
  const calls=c.calls.map(({params,seq,next},i)=>{
    const live=feedQuery(params,c.user,r.range)
    const [viewer,first,last]=live.args
    const drivers=designs.map((design,k)=>{
      // Use one normalized request, one connection and the same hydration
      // path for all three. Only the parameterized SQL and its binds vary.
      const query=live.intersection?design(viewer,live.intersection,first,last,
        'DESC',live.limit,!!r.range.format):live
      if(i===0&&c.name==='sparse'){
        const steps=r.db.prepare('EXPLAIN QUERY PLAN '+query.sql).all(...query.args).map(v=>v.detail)
        assert.ok(steps.some(s=>s.includes('SEARCH')&&s.includes('event_actor')))
        if(k===2&&!steps.some(s=>s.includes('COVERING INDEX by_target')))console.error('Inspect covering plan',steps)
        plans[r.name+'_'+labels[k]]=steps
      }
      const bound=r.driver.prepare(query.sql).bind(...query.args)
      return {prepare:()=>({bind:()=>bound})}
    })
    return {params,seq,next,drivers}
  })
  return {key,calls,r,user:c.user}
}

async function runReader({path,archive,index,signal,fixed}) {
  const readers=[reader(path,false),reader(archive,true)]
  const times={},plans={}
  try {
    const specs=workload().filter(c=>c.name!=='tail')
    const pairs=specs.flatMap(c=>readers.map(r=>pairedCases(r,c,plans)))
    for(const pair of pairs)times[pair.key]=[[],[],[]]
    async function cycle(n,keep) {
      for(let j=0;j<pairs.length;j++){
        const {key,calls,r,user}=pairs[(j+n+index)%pairs.length]
        const {params,seq,next,drivers}=calls[(n+index*31)%calls.length]
        const order=orders[(n+index)%orders.length]
        for(let slot=0;slot<6;slot++) {
          const k=order[slot<3?slot:5-slot]
          const t=clock()
          const page=await readFeed(drivers[k],params,user,r.range)
          const ms=duration(t)
          if(keep)times[key][k].push(ms)
          assert.equal(page.next,next)
          assert.equal(page.items.length,seq.length)
          for(let i=0;i<seq.length;i++){
            const row=page.items[i],event=seq[i]
            assert.equal(row.seq,event)
            assert.equal(row.actor,user)
            assert.equal(row.target,target(event))
            assert.equal(row.text,text(event))
          }
        }
      }
    }
    for(let i=0;i<(small?2:24);i++)await cycle(i,false)
    parentPort.postMessage({ready:true})
    Atomics.wait(signal,0,0)
    const started=clock()
    let cycles=0
    do {await cycle(cycles++,true)}while(fixed?cycles<fixed:Atomics.load(signal,0)===1)
    return {times,elapsedMs:duration(started),cycles,plans}
  } finally {for(const r of readers)r.db.close()}
}

function launch(data) {
  const worker=new Worker(new URL(import.meta.url),{workerData:data,argv:process.argv.slice(2)})
  let ready,done
  const armed=new Promise(resolve=>{ready=resolve})
  const finished=new Promise(resolve=>{done=resolve})
  function fail(error){ready({error});done({error})}
  worker.on('message',m=>m.ready?ready(m):done(m))
  worker.on('error',fail)
  worker.on('exit',code=>fail(Error('Reader exited before reporting, exit '+code)))
  return {armed,finished,worker}
}

async function compare(path,archive,count,write) {
  const signal=new Int32Array(new SharedArrayBuffer(4))
  // Simultaneous first opens can race WAL recovery before SQLite has
  // processed its first cache pragma. Bootstrap in order, release together.
  const jobs=[]
  try {
    for(let index=0;index<count;index++) {
      const job=launch({path,archive,index,signal,fixed:write?0:small?8:600})
      jobs.push(job)
      const msg=await job.armed
      if(msg.error)throw msg.error
    }
    Atomics.store(signal,0,1)
    Atomics.notify(signal,0)
    if(write)await write()
    Atomics.store(signal,0,2)
    const results=await Promise.all(jobs.map(job=>job.finished))
    for(const msg of results)if(msg.error)throw msg.error
    return results
  } finally {await Promise.all(jobs.map(job=>job.worker.terminate()))}
}

// Moving across contiguous blocks preserves short CPU and checkpoint bursts.
// Resample paired calls together. Sort once per design and weight by block.
function compareTails(chunks,key,control,alerts) {
  const block=24 // two calls per design in each of 12 matched cycles
  const blocks=chunks.flatMap(chunk=>{
    const parts=[]
    for(let i=0;i<chunk[0].length;i+=block)parts.push(chunk.map(a=>a.slice(i,i+block)))
    return parts
  })
  const sorted=labels.map((_,k)=>blocks.flatMap((v,b)=>v[k].map(ms=>({ms,b}))).sort((a,b)=>a.ms-b.ms))
  const percentiles=sorted.map(rows=>describe(rows.map(r=>r.ms)))
  const trials=small?20:500
  const deltas=labels.map(()=>[[],[]])
  for(let t=0;t<trials;t++){
    const counts=new Uint32Array(blocks.length)
    let n=0
    for(let j=0;j<blocks.length;j++){
      const b=Math.floor(mix(t*blocks.length+j+99)*blocks.length)
      counts[b]++
      n+=blocks[b][0].length
    }
    const tails=sorted.map(rows=>{
      let seen=0,p95
      for(const {ms,b} of rows){
        seen+=counts[b]
        if(seen>=Math.ceil(.95*n))p95??=ms
        if(seen>=Math.ceil(.99*n))return [p95,ms]
      }
    })
    for(const k of [1,2])for(const q of [0,1])deltas[k][q].push(tails[k][q]-tails[0][q])
  }
  const result={baseline:percentiles[0]}
  for(const k of [1,2]){
    const report=result[labels[k]]=percentiles[k]
    for(const q of [0,1]){
      const metric=q?'p99Ms':'p95Ms'
      const ref=percentiles[0][metric],diff=report[metric]-ref
      const samples=deltas[k][q].sort((a,b)=>a-b)
      const lower=samples[Math.floor(.025*trials)]
      const upper=samples[Math.ceil(.975*trials)-1]
      report[metric+'Delta']={ms:diff,ratio:report[metric]/ref,lower,upper}
      if(diff<=0)continue
      const serious=diff>Math.max(q ? .10 : .02,ref*(q ? .20 : .10))
      const flag=control?'control':lower>0?'regression':serious?'recheck':'drift'
      alerts[labels[k]][flag].push(key+'.'+metric)
    }
  }
  return result
}
function summarize(runs) {
  const cases={},alerts={}
  for(const label of labels.slice(1))alerts[label]={control:[],drift:[],recheck:[],regression:[]}
  for(const key of Object.keys(runs[0].times))
    cases[key]=compareTails(runs.map(r=>r.times[key]),key,key.endsWith('_hot'),alerts)
  return {readers:runs.map(({cycles,elapsedMs})=>({cycles,elapsedMs})),cases,alerts}
}

async function publish(env,n) {
  const body=JSON.stringify({room:'links',text:text(n),target:target(n),
    nonce:'super-durable-'+n,verb:'app.super.play'})
  const request=new Request(origin+'/try/graph/api',{method:'POST',headers:{
    origin,'content-type':'application/json','content-length':String(Buffer.byteLength(body))
  },body})
  const response=await graphResponse(request,env,{id:actor(n)},()=>true)
  if(!response.ok)throw Error('POST '+n+' returned '+response.status+' '+await response.text())
  const receipt=await response.json()
  assert.match(receipt.id,/^content\/raw-blake3-256\.[0-9a-f]{64}$/)
  return receipt.id
}

function durable(db) {
  db.exec('PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA cache_size=-65536; PRAGMA busy_timeout=5000; PRAGMA wal_autocheckpoint='+checkpoint)
  assert.equal(db.prepare('PRAGMA journal_mode').get().journal_mode,'wal')
  assert.equal(db.prepare('PRAGMA synchronous').get().synchronous,2)
}
function count(db,n) {
  const counts={}
  const distinct=subjects(n)
  for(const [table,expected] of Object.entries({events:n,post_context:n,objects:4*n+distinct,
    blobs:2*n+distinct,publication_actions:n,publication_refs:2*n})) {
    counts[table]=db.prepare('SELECT count(*) AS n FROM '+table).get().n
    assert.equal(counts[table],expected,table)
  }
  return counts
}
async function seal(db,archive) {
  const dest=new DatabaseSync(archive)
  try {
    durable(dest)
    dest.exec('BEGIN IMMEDIATE')
    await snapshot(db,1,seed,sql=>dest.exec(sql))
    dest.exec('COMMIT')
    const ends=dest.prepare('SELECT * FROM sealed_window').get()
    assert.equal(ends.first_seq,1)
    assert.equal(ends.last_seq,seed)
  } finally {dest.close()}
}

async function main(dir) {
  const began=clock()
  const path=join(dir,'graph.db'),archive=join(dir,'history.db')
  const db=new DatabaseSync(path)
  const env={GRAPH:adapter(db,true),GRAPH_BLOBS:{}}
  const report={node:process.version,sqlite:db.prepare('SELECT sqlite_version() AS v').get().v,
    os:process.platform,arch:process.arch,parallelism:availableParallelism(),seed,fts,groupSize,
    population:workload().map(({name,actorEvents,matchingEvents})=>({name,actorEvents,matchingEvents})),
    scope:'Reverse readFeed calls with prebound alternative SQL for the same request. WAL FULL, synthetic viewer, no hosted D1 or HTTP.'}
  let total=0
  async function append(n) {
    const started=clock()
    for(let i=0;i<n;i+=groupSize){
      db.exec('BEGIN IMMEDIATE')
      try {
        for(let j=0;j<groupSize;j++)await publish(env,total+j+1)
        db.exec('COMMIT')
        total+=groupSize
      }catch(error){
        if(db.isTransaction)db.exec('ROLLBACK')
        throw error
      }
    }
    return {events:n,elapsedMs:duration(started)}
  }
  try {
    durable(db)
    report.load=await append(seed)
    const triggers=db.prepare("SELECT count(*) AS n FROM sqlite_schema WHERE type='trigger' AND name LIKE '%fts_ai'").get().n
    assert.equal(triggers,fts?3:0)
    report.seedCounts=count(db,seed)
    await seal(db,archive)
    console.error('Sealed',seed,'events at',Math.round(duration(began)),'ms')
    const isolated=await compare(path,archive,1)
    report.plans=isolated[0].plans
    console.error('Isolated pairs complete at',Math.round(duration(began)),'ms')
    const loaded=await compare(path,archive,2,async()=>{report.writer=await append(small?256:8192)})
    report.finalCounts=count(db,total)
    report.checkpoint=db.prepare('PRAGMA wal_checkpoint(TRUNCATE)').get()
    assert.equal(report.checkpoint.busy,0)
    console.error('Contention pairs complete at',Math.round(duration(began)),'ms')
    report.isolated=summarize(isolated)
    report.contended=summarize(loaded)
    report.gate={}
    for(const label of ['candidate','covering']){
      const flags=[report.isolated,report.contended].map(r=>r.alerts[label])
      const n=Math.min(...[report.isolated,report.contended].map(r=>r.cases.primary_sparse.baseline.n))
      report.gate[label]=small||n<500?'insufficient':flags.some(f=>f.regression.length)?'regression':
        flags.some(f=>f.recheck.length)?'recheck':'pass'
    }
    report.elapsedMs=duration(began)
    return report
  } finally {db.close()}
}

if(isMainThread) {
  if(values.guard!==undefined)assert.ok(['candidate','covering'].includes(values.guard))
  const dir=mkdtempSync(join(tmpdir(),'super-paired-'))
  try {
    const report=await main(dir)
    console.log(JSON.stringify(report))
    if(values.guard&&report.gate[values.guard]!=='pass')process.exitCode=1
  } finally {rmSync(dir,{force:true,recursive:true})}
} else parentPort.postMessage(await runReader(workerData))
