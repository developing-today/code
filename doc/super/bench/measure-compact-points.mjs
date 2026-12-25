// Node 24, doc/super/bench. See compact-points.md for sizing and interpretation.
import assert from 'node:assert/strict'
import {mkdtempSync,rmSync,statfsSync,statSync} from 'node:fs'
import {availableParallelism,tmpdir} from 'node:os'
import {join} from 'node:path'
import {parseArgs} from 'node:util'
import {isMainThread,parentPort,Worker,workerData} from 'node:worker_threads'
import {once} from 'node:events'
import {digest,pack,unpack} from '../../../pkgs/id-explorer/graph/pack.mjs'
import {block,cabinetIds,cabinetPack,direct,hit,inserter,leader,page,prefix,schema,top,verified} from './compact-points.mjs'

const now=()=>performance.now()
const ms=t=>now()-t
const MiB=1024*1024
const available=dir=>{
  const fs=statfsSync(dir)
  return fs.bavail*fs.bsize
}
function guard(dir,required) {
  const free=available(dir)
  if(free<required)throw Error('Need '+required+' free bytes on the scratch filesystem, found '+free)
  return free
}

function options() {
  const {values:v}=parseArgs({strict:true,allowPositionals:false,options:{
    smoke:{type:'boolean'},through:{type:'string'},samples:{type:'string'},
    workers:{type:'string'},'allow-100m':{type:'boolean'}
  }})
  const tiers=[1000000,5000000,10000000,100000000]
  const through=v.through??'10000000'
  if(!tiers.map(String).includes(through)||v.smoke&&v.through!==undefined||
     through==='100000000'&&!v['allow-100m'])throw Error('Expected --through 1000000|5000000|10000000|100000000. Last requires --allow-100m. Use --smoke alone.')
  if(v.samples!==undefined&&!/^(?:[1-9][0-9]{2,3}|10000)$/.test(v.samples))throw Error('Expected --samples 100..10000')
  if(v.workers!==undefined&&!/^[1-8]$/.test(v.workers))throw Error('Expected --workers 1..8')
  return {stages:v.smoke?[32768]:tiers.filter(n=>n<=Number(through)),
    workers:Number(v.workers??Math.min(4,Math.max(1,availableParallelism()-1))),
    samples:Number(v.samples??(v.smoke?100:2000))}
}

function summary(times) {
  const a=times.toSorted((x,y)=>x-y)
  const q=n=>a[Math.ceil(a.length*n/100)-1]
  return {n:a.length,firstMs:times[0],p50Ms:q(50),p95Ms:q(95),p99Ms:q(99),maxMs:a.at(-1),
    perSecond:times.length*1000/times.reduce((sum,v)=>sum+v,0)}
}

// Bounded parallel hashing. Only the main thread writes, in ascending key
// order, with at most one pending block per worker plus the current block.
async function populate(db,workers,from,to,dir) {
  const start=now(),pending=[],append=inserter(db)
  let next=from+1,insertMs=0,done=from
  function schedule(worker) {
    if(next>to)return
    const first=next,count=Math.min(32768,to-first+1)
    next+=count
    const response=once(worker,'message').then(([msg])=>msg,error=>({error}))
    pending.push({worker,first,count,response})
    worker.postMessage({first,count})
  }
  for(const w of workers)schedule(w)
  let progress=Math.floor(from/1000000)
  while(pending.length){
    const {worker,first,count,response}=pending.shift()
    const result=await response
    if(result.error)throw result.error
    assert.equal(result.first,first)
    assert.equal(first,done+1)
    assert.equal(result.bytes.byteLength,32*count)
    schedule(worker)
    const started=now()
    append(first,result.bytes)
    insertMs+=ms(started)
    done+=count
    guard(dir,512*MiB)
    if(Math.floor(done/1000000)>progress){
      progress=Math.floor(done/1000000)
      console.error('Properties inserted',done,'of',to)
    }
  }
  assert.equal(done,to)
  const elapsedMs=ms(start)
  return {added:to-from,elapsedMs,insertMs,rowsPerSecond:(to-from)*1000/elapsedMs}
}

// Independent encoding oracle. Build canonical JSON in ID field order
// directly instead of calling the descriptor builder used during ingestion.
const encoder=new TextEncoder()
function expected(ids,seq) {
  const ordinal=Math.floor((seq-1)/256)
  const board=(seq-1)%256,score=(57+127*ordinal)%251
  const obj={key:'round/'+seq,kind:'property',subject:ids[board],value:score}
  const id=digest(encoder.encode(JSON.stringify(obj)))
  return {id,raw:Buffer.from(id.slice(prefix.length),'hex'),board,score,seq,obj}
}
function ranking(rows) {
  // Boards differ in length by at most one round. Sort only these two
  // possible domains, without looking at the scores or IDs in SQLite.
  const lists=new Map()
  return board=>{
    const n=Math.floor((rows-1-board)/256)+1
    if(!lists.has(n)){
      const score=i=>(57+127*i)%251
      const ranks=Array.from({length:n},(_,i)=>i).sort((a,b)=>score(b)-score(a)||b-a)
      lists.set(n,ranks)
    }
    const ranks=lists.get(n)
    return {n,seq:i=>1+board+256*ranks[i]}
  }
}

function inspect(db,n,samples) {
  const stored=db.prepare('SELECT contents FROM courts WHERE version=1').get().contents
  const ids=cabinetIds(stored)
  const packState=unpack(stored)
  const model=ranking(n)
  const lookup=db.prepare(hit),front=db.prepare(top),later=db.prepare(page)
  const plan=(sql,...args)=>db.prepare('EXPLAIN QUERY PLAN '+sql).all(...args).map(r=>r.detail)
  const plans={point:plan(hit,expected(ids,1).raw),top:plan(top,1),page:plan(page,1,100,100)}
  for(const [query,index] of [['point','point_id'],['top','board_top'],['page','board_top']]){
    assert.ok(plans[query].some(s=>s.includes('SEARCH')&&s.includes(index)))
    assert.ok(plans[query].every(s=>!s.includes('TEMP B-TREE')))
  }
  const times={hit:[],verifiedHit:[],miss:[],top:[],deep:[]}
  let checkedRows=0
  for(let i=0;i<samples;i++){
    const seq=i===0?n:i===1?1:1+(i*104729)%n
    const want=expected(ids,seq)
    const absent=expected(ids,n+seq)
    const start=now()
    const row=lookup.get(want.raw)
    times.hit.push(ms(start))
    const obj=verified(ids,row,want.id)
    times.verifiedHit.push(ms(start))
    assert.equal(row.seq,seq)
    assert.equal(row.board,want.board)
    assert.equal(row.score,want.score)
    assert.deepEqual(obj,want.obj)
    if(i<64)packState.objects.set(want.id,obj)
    const missing=now()
    const result=lookup.get(absent.raw)
    times.miss.push(ms(missing))
    assert.equal(result,undefined)
    const board=i*137%256
    const reference=model(board)
    // Include final partial pages and an exactly exhausted cursor.
    const position=i%31===0?reference.n-1:i%31===1?reference.n-5:
      Math.floor(reference.n/2)+(i*7919)%Math.floor(reference.n/3)
    const cursor=expected(ids,reference.seq(position))
    for(const deep of [false,true]){
      const t=now()
      const rows=deep?later.all(board,cursor.score,cursor.seq):front.all(board)
      times[deep?'deep':'top'].push(ms(t))
      const offset=deep?position+1:0
      assert.equal(rows.length,Math.min(26,reference.n-offset))
      for(let j=0;j<rows.length;j++){
        const r=rows[j],ref=expected(ids,reference.seq(offset+j))
        assert.equal(r.seq,ref.seq)
        assert.equal(r.board,board)
        assert.equal(r.score,ref.score)
        assert.ok(ref.raw.equals(r.id))
        checkedRows++
      }
      const next=rows.length===26?rows[24].seq:null
      assert.equal(next,reference.n-offset>25?reference.seq(offset+24):null)
    }
  }
  const exported=pack(packState,true)
  const decoded=unpack(exported)
  assert.equal(decoded.objects.size,packState.objects.size)
  assert.equal(decoded.blobs.size,256)
  for(const [key,obj] of packState.objects)assert.deepEqual(decoded.objects.get(key),obj)
  const counts=db.prepare('SELECT count(*) AS n,min(seq) AS lo,max(seq) AS hi,min(length(id)) AS shortest,max(length(id)) AS longest FROM points').get()
  assert.deepEqual({...counts},{n,lo:1,hi:n,shortest:32,longest:32})
  const checks=db.prepare('PRAGMA quick_check').all()
  assert.equal(checks.length,1)
  assert.equal(checks[0].quick_check,'ok')
  return {plans,counts,checkedRows,quickCheck:'ok',packBytes:exported.length,packObjects:decoded.objects.size,
    queries:Object.fromEntries(Object.entries(times).map(([key,ts])=>[key,summary(ts)]))}
}

async function main() {
  const opts=options(),began=now()
  const dir=mkdtempSync(join(tmpdir(),'super-compact-'))
  const path=join(dir,'points.sqlite'),workers=[]
  let db
  try {
    process.env.SQLITE_TMPDIR=dir
    const {DatabaseSync}=await import('node:sqlite')
    const report={node:process.version,sqlite:process.versions.sqlite,parallelism:availableParallelism(),
      scope:'One disposable local SQLite file, real ID property digests, sorted offline rebuilds, no hosted traffic.',
      ...opts,freeAtStart:guard(dir,opts.stages.at(-1)*256+1024*MiB),results:[]}
    const courts=cabinetPack(),ids=cabinetIds(courts)
    for(let i=0;i<opts.workers;i++)workers.push(new Worker(new URL(import.meta.url),{workerData:ids}))
    const bytes=()=>db.prepare('PRAGMA page_count').get().page_count*report.pageSize
    const free=()=>db.prepare('PRAGMA freelist_count').get().freelist_count*report.pageSize
    const used=()=>bytes()-free()
    let previous=0,courtsBytes=0
    for(const rows of opts.stages){
      const phase=now()
      db=new DatabaseSync(path)
      db.exec('PRAGMA page_size=4096; PRAGMA cache_size=-131072; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA temp_store=FILE')
      if(!previous){
        db.exec(schema)
        report.pageSize=db.prepare('PRAGMA page_size').get().page_size
        const base=used()
        assert.equal(base,3*report.pageSize)
        db.prepare('INSERT INTO courts VALUES(1,?)').run(courts)
        courtsBytes=used()-base+report.pageSize
      }else db.exec('DROP INDEX board_top; DROP INDEX point_id')
      const ingestion=await populate(db,workers,previous,rows,dir)
      const table=used(),tableBytes=table-courtsBytes-report.pageSize
      guard(dir,rows*128+512*MiB)
      console.error('Building unique digest index for',rows)
      const start=now()
      db.exec(direct)
      const pointBuildMs=ms(start),pointIndexBytes=used()-table
      guard(dir,rows*64+512*MiB)
      const second=now()
      db.exec(leader)
      const rankBuildMs=ms(second),rankIndexBytes=used()-table-pointIndexBytes
      const fileBytes=statSync(path).size
      assert.equal(bytes(),fileBytes)
      assert.equal(report.pageSize+courtsBytes+tableBytes+pointIndexBytes+rankIndexBytes+free(),fileBytes)
      const size={fileBytes,bytesPerProperty:fileBytes/rows,schemaBytes:report.pageSize,
        courtsBytes,tableBytes,pointIndexBytes,rankIndexBytes,indexBytes:pointIndexBytes+rankIndexBytes,
        unusedBytes:free(),cabinetPackBytes:courts.length}
      if(rows===10000000)assert.ok(fileBytes<10000000000,'10 GB budget exceeded')
      db.close()
      db=new DatabaseSync(path,{readOnly:true})
      db.exec('PRAGMA query_only=ON; PRAGMA cache_size=-65536')
      const evidence=inspect(db,rows,opts.samples)
      db.close()
      db=null
      const result={rows,ingestion,pointBuildMs,rankBuildMs,size,...evidence,
        elapsedMs:ms(phase),peakRssKiB:process.resourceUsage().maxRSS}
      report.results.push(result)
      console.error('Verified',rows,'properties, bytes',fileBytes,'p99 hit ms',result.queries.hit.p99Ms)
      previous=rows
    }
    report.elapsedMs=ms(began)
    console.log(JSON.stringify(report))
  } finally {
    await Promise.all(workers.map(w=>w.terminate()))
    db?.close()
    rmSync(dir,{recursive:true,force:true})
  }
}

if(isMainThread)await main()
else parentPort.on('message',({first,count})=>{
  const bytes=block(workerData,first,count)
  parentPort.postMessage({first,bytes},[bytes.buffer])
})
