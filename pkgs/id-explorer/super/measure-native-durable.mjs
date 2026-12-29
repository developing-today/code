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

const {values}=parseArgs({options:{smoke:{type:'boolean'},'no-fts':{type:'boolean'}}})
const small=!!values.smoke,fts=!values['no-fts']
const seed=small?2048:32768,singles=small?4:512,groups=small?2:192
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
async function runReader({path,archive,index,signal,fixed}) {
  const readers=[reader(path,false),reader(archive,true)]
  const cases=workload(), times={}
  const plans={}
  try {
    for(const r of readers)for(const c of cases) {
      const {sql,args}=feedQuery(c.calls[0].params,c.user,r.range)
      const plan=r.db.prepare('EXPLAIN QUERY PLAN '+sql).all(...args).map(row=>row.detail)
      assert.ok(plan.some(line=>line.includes('SEARCH')&&line.includes('event_actor')))
      if(['hot','sparse'].includes(c.name))plans[r.name+'_'+c.name]=plan
    }
    parentPort.postMessage({ready:true})
    Atomics.wait(signal,0,0)
    let cycle=0
    const started=clock()
    do {
      for(const c of cases) {
        const {params,seq,next}=c.calls[(cycle+index*31)%c.calls.length]
        for(let j=0;j<2;j++) {
          const r=readers[(cycle+index+j)%2]
          const t=clock()
          const page=await readFeed(r.driver,params,c.user,r.range)
          const ms=duration(t)
          assert.equal(page.next,next)
          assert.equal(page.items.length,seq.length)
          for(let i=0;i<seq.length;i++) {
            const row=page.items[i],n=seq[i]
            assert.equal(row.seq,n)
            assert.equal(row.actor,c.user)
            assert.equal(row.target,target(n))
            assert.equal(row.text,text(n))
          }
          ;(times[r.name+'_'+c.name]??=[]).push(ms)
        }
      }
      cycle++
    } while(fixed?cycle<fixed:Atomics.load(signal,0)===1)
    return {times,elapsedMs:duration(started),cycles:cycle,plans}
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
      const job=launch({path,archive,index,signal,fixed:write?0:small?8:1024})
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

function readStats(runs) {
  const times={}
  for(const run of runs)for(const [k,values] of Object.entries(run.times))
    times[k]=(times[k]??[]).concat(values)
  const reads=Object.fromEntries(Object.entries(times).map(([k,v])=>[k,describe(v)]))
  const ratios={}
  for(const key of Object.keys(reads).filter(k=>k.startsWith('primary_'))) {
    const name=key.slice(8)
    ratios[name]=reads[key].p95Ms/reads['sealed_'+name].p95Ms
  }
  return {threads:runs.map(r=>({cycles:r.cycles,elapsedMs:r.elapsedMs})),reads,primaryOverSealedP95:ratios}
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
  const report={node:process.version,sqlite:db.prepare('SELECT sqlite_version() AS v').get().v,
    os:process.platform,arch:process.arch,parallelism:availableParallelism(),
    workload:{seed,singles,groups,groupSize,rounds:4,fts,walAutoCheckpoint:checkpoint,
      journal:'WAL',synchronous:'FULL',readers:2,limit:25,
      scope:'Local graphResponse, synthetic admission, live indexes, bounded reverse reads against a fixed seed. No network or hosted D1.'},
    population:workload().map(({name,actorEvents,matchingEvents})=>({name,actorEvents,matchingEvents}))}
  let total=0,firstID
  const env={GRAPH:adapter(db,true),GRAPH_BLOBS:{}}
  const series={}
  async function phase(name,batches,width) {
    const stats=series[name]??={groups:[],commits:[],events:0,elapsedMs:0}
    const start=clock()
    for(let i=0;i<batches;i++) {
      const t=clock()
      db.exec('BEGIN IMMEDIATE')
      try {
        for(let j=0;j<width;j++) {
          const id=await publish(env,total+j+1)
          if(total+j===0)firstID=id
        }
        const commit=clock()
        db.exec('COMMIT')
        stats.commits.push(duration(commit))
      } catch(error){
        if(db.isTransaction)db.exec('ROLLBACK')
        throw error
      }
      stats.groups.push(duration(t))
      total+=width
      stats.events+=width
    }
    const ms=duration(start)
    stats.elapsedMs+=ms
    console.error(name,'through',total,'in',Math.round(ms),'ms')
    return {name,events:batches*width,elapsedMs:ms,eventsPerSecond:batches*width*1000/ms,
      walFileBytes:size(path+'-wal')}
  }
  try {
    durable(db)
    await phase('seed',seed/groupSize,groupSize)
    const triggers=db.prepare("SELECT name FROM sqlite_schema WHERE type='trigger' AND name LIKE '%fts_ai' ORDER BY name").all().map(r=>r.name)
    assert.deepEqual(triggers,fts?['blobs_fts_ai','objects_fts_ai','post_context_fts_ai']:[])
    report.workload.triggers=triggers
    db.exec('BEGIN IMMEDIATE')
    assert.equal(await publish(env,1),firstID)
    db.exec('COMMIT')
    report.seedCounts=count(db,seed)
    const start=clock()
    await seal(db,archive)
    report.seal={elapsedMs:duration(start),bytes:size(archive)}
    const alone=await compare(path,archive,1)
    report.plans=alone[0].plans
    report.isolated=readStats(alone)
    const loaded=[]
    report.rounds=[]
    for(let round=0;round<4;round++) {
      const concurrent=round===1||round===2
      const label=concurrent?'loaded':'solo'
      const phases=[]
      const write=async()=>{
        const modes=[['single',singles,1],['group',groups,groupSize]]
        if(round>=2)modes.reverse()
        for(const [mode,batches,width] of modes)phases.push(await phase(label+'_'+mode,batches,width))
      }
      if(concurrent)loaded.push(...await compare(path,archive,2,write))
      else await write()
      report.rounds.push({readers:concurrent?2:0,phases})
    }
    report.contended=readStats(loaded)
    report.writes=Object.fromEntries(Object.entries(series).map(([k,v])=>[k,{
      events:v.events,elapsedMs:v.elapsedMs,eventsPerSecond:v.events*1000/v.elapsedMs,
      completeGroup:describe(v.groups),commit:describe(v.commits)
    }]))
    report.writesRatios={}
    for(const mode of ['single','group']){
      const solo=report.writes['solo_'+mode],loaded=report.writes['loaded_'+mode]
      report.writesRatios[mode]={loadedOverSoloRate:loaded.eventsPerSecond/solo.eventsPerSecond,
        loadedOverSoloP99:loaded.completeGroup.p99Ms/solo.completeGroup.p99Ms}
    }
    assert.equal(total,seed+4*(singles+groupSize*groups))
    report.checkpoint=db.prepare('PRAGMA wal_checkpoint(TRUNCATE)').get()
    assert.equal(report.checkpoint.busy,0)
  } finally {db.close()}
  const opened=new DatabaseSync(path,{readOnly:true,timeout:5000})
  try {
    report.counts=count(opened,total)
    const latest=await readFeed(adapter(opened),new URLSearchParams({feed:'mine',limit:'1'}),
      actor(total),{first:1,last:total})
    assert.equal(latest.items[0].seq,total)
    assert.equal(latest.items[0].text,text(total))
    const check=opened.prepare('PRAGMA quick_check').all()
    assert.equal(check.length,1)
    assert.equal(check[0].quick_check,'ok')
    report.reopen={quickCheck:'ok',latest:total,bytes:size(path)}
  } finally {opened.close()}
  report.elapsedMs=duration(began)
  report.peakRssKiB=process.resourceUsage().maxRSS
  return report
}

if(isMainThread) {
  const dir=mkdtempSync(join(tmpdir(),'super-durable-'))
  try {console.log(JSON.stringify(await main(dir)))}
  finally {rmSync(dir,{force:true,recursive:true})}
} else parentPort.postMessage(await runReader(workerData))
