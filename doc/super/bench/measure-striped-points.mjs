// Fleet Node 24. One local coordinator. No production data or bindings.
import assert from 'node:assert/strict'
import {DatabaseSync} from 'node:sqlite'
import {once} from 'node:events'
import {mkdtempSync,rmSync,statfsSync,statSync} from 'node:fs'
import {availableParallelism,tmpdir} from 'node:os'
import {join} from 'node:path'
import {parseArgs} from 'node:util'
import {isMainThread,parentPort,Worker,workerData} from 'node:worker_threads'
import {digest} from '../../../pkgs/id-explorer/graph/pack.mjs'
import {block,cabinetIds,prefix} from './compact-points.mjs'
import {loader,openStripes,names,ceiling,stride} from './striped-points.mjs'

const now=()=>performance.now(),ms=t=>now()-t
const MiB=1024*1024
function guard(dir,required) {
  const fs=statfsSync(dir),free=fs.bavail*fs.bsize
  if(free<required)throw Error('Need '+required+' free bytes. Available '+free)
  return free
}
function options() {
  const {values:v}=parseArgs({options:{smoke:{type:'boolean'},rows:{type:'string'},workers:{type:'string'},
    samples:{type:'string'},'allow-100m':{type:'boolean'},source:{type:'string'}}})
  if(v.smoke&&v.rows||v.rows&&!['1000000','10000000','100000000'].includes(v.rows)||
    v.rows==='100000000'&&!v['allow-100m'])throw Error('Use --smoke or --rows 1000000|10000000|100000000. 100M requires --allow-100m.')
  if(v.workers!==undefined&&!/^[1-8]$/.test(v.workers))throw Error('Use --workers 1..8')
  if(v.samples!==undefined&&!/^(?:[1-9][0-9]{2,3}|10000)$/.test(v.samples))throw Error('Use --samples 100..10000')
  return {rows:v.smoke?32768:Number(v.rows??10000000),source:v.source,
    workers:Number(v.workers??Math.max(1,Math.min(4,availableParallelism()-1))),samples:Number(v.samples??(v.smoke?100:500))}
}

function describe(times) {
  const s=times.toSorted((a,b)=>a-b)
  const p=q=>s[Math.ceil(s.length*q/100)-1]
  return {n:s.length,p50Ms:p(50),p95Ms:p(95),p99Ms:p(99),maxMs:s.at(-1)}
}

async function generate(dest,total,threads,put) {
  const workers=[],pending=[]
  let next=1
  function schedule(worker){
    if(next>total)return
    const first=next,count=Math.min(32768,total-first+1)
    next+=count
    const response=once(worker,'message').then(([data])=>data,error=>({error}))
    pending.push({worker,first,count,response})
    worker.postMessage({first,count})
  }
  try{
    for(let i=0;i<threads&&next<=total;i++){
      const worker=new Worker(new URL(import.meta.url),{workerData:dest.ids})
      workers.push(worker)
      schedule(worker)
    }
    while(pending.length){
      const {worker,response,first,count}=pending.shift()
      const result=await response
      if(result.error)throw result.error
      assert.equal(result.first,first)
      assert.equal(result.bytes.length,count*32)
      schedule(worker)
      put(first,result.bytes)
    }
  } finally {await Promise.all(workers.map(w=>w.terminate()))}
}

// Optional import from an operator-retained, trusted compact fixture only.
// The previous run's JSON cannot stand in for an actual SQLite database.
function reuse(dest,total,path,put) {
  const db=new DatabaseSync(path,{readOnly:true})
  try{
    db.exec('PRAGMA query_only=ON; BEGIN')
    const ids=cabinetIds(db.prepare('SELECT contents FROM courts WHERE version=1').get().contents)
    assert.deepEqual(ids,dest.ids)
    let first=1,n=0
    const buf=Buffer.allocUnsafeSlow(32768*32)
    for(const row of db.prepare('SELECT seq,board,score,id FROM points WHERE seq<=? ORDER BY seq').iterate(total)){
      assert.equal(row.seq,first+n)
      assert.equal(row.board,(row.seq-1)%256)
      assert.equal(row.score,(Math.floor((row.seq-1)/256)*127+57)%251)
      assert.equal(row.id?.length,32)
      buf.set(row.id,n*32)
      n++
      if(n===32768){put(first,buf);first+=n;n=0}
    }
    assert.equal(first+n-1,total)
    if(n)put(first,buf.subarray(0,n*32))
    db.exec('ROLLBACK')
  } finally {db.close()}
}

const utf8=new TextEncoder()
function raw(ids,seq) {
  const i=Math.floor((seq-1)/256)
  const json=JSON.stringify({key:'round/'+seq,kind:'property',subject:ids[(seq-1)%256],value:(i*127+57)%251})
  return Buffer.from(digest(utf8.encode(json)).slice(prefix.length),'hex')
}
// Sort rounds in memory. Each complete round is 256 adjacent keys and
// descending sequence breaks every tie, including a truncated final round.
function oracle(n) {
  const count=Math.ceil(n/256)
  const score=i=>(127*i+57)%251
  const order=Array.from({length:count},(_,i)=>i).sort((a,b)=>score(b)-score(a)||b-a)
  const partial=order.indexOf(count-1)*256
  const last=n-256*(count-1)
  return i=>{
    assert.ok(i>=0&&i<n)
    const j=i>=partial?i+256-last:i
    const round=order[Math.floor(j/256)]
    const seq=round*256+256-j%256
    return {seq,score:score(round),rank:score(round)*stride+seq}
  }
}

function sample(store,n,samples,board,dst) {
  const epoch={...store.head()}
  assert.equal(epoch.through,n)
  const ref=oracle(n),plans=store.plans()
  assert.ok(plans.point.some(s=>s.includes('SEARCH')&&s.includes('object_id')))
  assert.ok(plans.ranking.some(s=>s.includes('SEARCH')&&s.includes('ranked')))
  assert.ok(plans.ranking.every(s=>!s.includes('TEMP B-TREE')))
  const times={point:[],miss:[],top:[],deep:[]}
  let checkedRows=0
  for(let i=0;i<samples;i++){
    const seq=i===0?n:i===1?1:1+(i*104729)%n
    const id=raw(store.ids,seq),absent=raw(store.ids,n+seq)
    const a=now()
    const hit=store.point(id)
    times.point.push(ms(a))
    const owner=(seq-1)%256
    assert.equal(hit.seq,seq)
    assert.equal(hit.shard,owner===board?dst:owner%10)
    const b=now()
    const missing=store.point(absent)
    times.miss.push(ms(b))
    assert.equal(missing,null)
    const position=i%31===0?n:i%31===1?n-7:Math.floor(n/2)+(i*7919)%Math.floor(n/3)
    for(const offset of [0,position]){
      const cursor=offset?{...epoch,before:ref(offset-1).rank}:null
      const t=now()
      const page=store.globalPage(cursor)
      times[offset?'deep':'top'].push(ms(t))
      assert.ok(page.candidates<=260)
      assert.deepEqual(page.epoch,epoch)
      assert.equal(page.items.length,Math.min(25,n-offset))
      for(const [j,item] of page.items.entries()){
        const key=ref(offset+j)
        assert.equal(item.seq,key.seq)
        assert.equal(item.score,key.score)
        assert.equal(item.rankKey,key.rank)
        assert.equal(item.shard,item.board===board?dst:item.board%10)
        assert.ok(raw(store.ids,key.seq).equals(item.id))
        checkedRows++
      }
      assert.deepEqual(page.next,n-offset>25?{...epoch,before:ref(offset+24).rank}:null)
    }
  }
  return {epoch,plans,checkedRows,queries:Object.fromEntries(Object.entries(times).map(([k,v])=>[k,describe(v)]))}
}

async function main() {
  const opts=options(),n=opts.rows,start=now()
  const dir=mkdtempSync(join(tmpdir(),'super-stripes-'))
  let dest,store
  try {
    process.env.SQLITE_TMPDIR=dir
    const report={node:process.version,sqlite:process.versions.sqlite,rows:n,samples:opts.samples,
      source:opts.source?'retained compact file':'ID descriptor workers',workers:opts.source?0:opts.workers,
      scope:'Local ten-file SQLite placement, one catalog, one exclusive coordinator and real ID properties.',
      freeAtStart:guard(dir,n*288+1024*MiB)}
    dest=loader(dir)
    let progress=0
    const put=(first,bytes)=>{
      dest.put(first,bytes)
      guard(dir,512*MiB)
      const mark=Math.floor((first-1+bytes.length/32)/1000000)
      if(mark>progress)console.error('Striped millions',progress=mark)
    }
    if(opts.source)reuse(dest,n-1,opts.source,put)
    else await generate(dest,n-1,opts.workers,put)
    report.loadMs=ms(start)
    console.error('Building directory and shard indexes')
    const build=now()
    dest.seal(directory=>guard(dir,(directory?128:16)*n+512*MiB))
    dest.close()
    dest=null
    report.indexMs=ms(build)
    const reopen=()=>{store?.close();store=openStripes(dir)}
    reopen()
    const generation=store.head().generation
    const board=(n-1)%256,src=board%10,dst=(src+1)%10
    const id=raw(store.ids,board+1)
    const first=store.globalPage()
    const pinned=store.globalPage(first.next)
    assert.equal(store.point(id).shard,src)
    const migration=report.migration={board,src,dst,retained:Math.floor((n-2-board)/256)+1}
    const freeze=now()
    const ticket=store.freeze(board,dst,generation)
    migration.freezeMs=ms(freeze)
    for(const phase of ['copied','verified','published']){
      reopen()
      assert.throws(()=>store.append(generation),/writes_frozen/)
      const t=now()
      assert.equal(store.advance(ticket),phase)
      migration[phase+'Ms']=ms(t)
      assert.deepEqual(store.globalPage(first.next),pinned)
    }
    reopen()
    assert.equal(store.pending(),undefined)
    assert.equal(store.point(id).shard,dst)
    assert.equal(store.point(id,first.epoch).shard,src)
    assert.throws(()=>store.append(generation),/placement_stale/)
    const added=store.append(store.head().generation)
    assert.equal(added.shard,dst)
    assert.equal(added.seq,n)
    reopen()
    assert.deepEqual(store.globalPage(first.next),pinned)
    assert.equal(store.point(added.id,first.epoch),null)
    assert.equal(store.point(added.id).seq,n)
    migration.pinnedAcrossRestart=true
    report.reads=sample(store,n,opts.samples,board,dst)
    assert.equal(store.db.prepare('SELECT count(*) n FROM lookup').get().n,n)
    let copies=0
    report.shards=names.map(s=>{
      const rows=store.db.prepare('SELECT count(*) n FROM '+s+'.points').get().n
      copies+=rows
      return {shard:s,rows,bytes:statSync(join(dir,s+'.sqlite')).size}
    })
    assert.equal(copies,n+migration.retained)
    report.directoryBytes=statSync(join(dir,'directory.sqlite')).size
    report.totalBytes=report.shards.reduce((sum,r)=>sum+r.bytes,report.directoryBytes)
    report.bytesPerObject=report.totalBytes/n
    report.elapsedMs=ms(start)
    report.peakRssKiB=process.resourceUsage().maxRSS
    console.log(JSON.stringify(report))
  } finally {
    store?.close()
    dest?.close()
    rmSync(dir,{recursive:true,force:true})
  }
}

if(isMainThread)await main()
else parentPort.on('message',({first,count})=>{
  const bytes=block(workerData,first,count)
  parentPort.postMessage({first,bytes},[bytes.buffer])
})
