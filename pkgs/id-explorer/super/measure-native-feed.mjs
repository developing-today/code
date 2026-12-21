// Usage: node super/measure-native-feed.mjs --events N --samples N
// Node 24. One fresh temporary database. No network or existing data.
import assert from 'node:assert/strict'
import {parseArgs} from 'node:util'
import {mkdtempSync,statSync,statfsSync,rmSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {performance} from 'node:perf_hooks'
import {indexActorTargets,intersectionPage,intersectionQuery} from './feed-index.mjs'

const {values}=parseArgs({options:{events:{type:'string',multiple:true},samples:{type:'string',multiple:true}},
  strict:true,allowPositionals:false})
function count(xs,min,max) {
  if(xs?.length!==1||!/^[1-9][0-9]*$/.test(xs[0])||Number(xs[0])<min||Number(xs[0])>max)
    throw Error('Expected --events 1000..25000000 --samples 10..2000')
  return Number(xs[0])
}
const total=count(values.events,1000,25000000),samples=count(values.samples,10,2000)
// A bench limit is not a capacity claim. Keep scratch headroom for the
// deferred indexes. Check before allocation and again during long imports.
function scratchFree(){
  const {bsize,bavail}=statfsSync(tmpdir())
  return bsize*bavail
}
const free=scratchFree(),reserve=3*1024**3
if(total>1000000&&free<reserve+total*7600)
  throw Error('Insufficient scratch space for '+total+' events: '+free+' bytes available')
const {DatabaseSync}=await import('node:sqlite')
const {readFeed,feedQuery,adjacencyQuery}=await import('../src/graph.mjs')
const {descriptor,digest,pack,unpack}=await import('../graph/pack.mjs')
const {activity,relations,targets,subjectOf}=await import('../community/action-record.mjs')
const utf8=new TextEncoder()
const actors=61,cabinets=31,epoch=1790000000000
const actor=n=>'u-'+String(1+n%actors).padStart(64,'0')
const target=n=>'id:super/cabinet/'+n%cabinets
const text=n=>'Rally '+n+' scored '+(n*47%113)
const edge=n=>cabinets+4*n-1
const elapsed=t=>performance.now()-t
const report={initialFreeBytes:free,node:process.version,events:total,samples,actors,cabinets,
  scope:'Disposable SQLite, native ID descriptors, Worker feed and adjacency SQL. FTS, network, auth and hosted writes excluded.'}
function percentiles(values) {
  const sorted=values.toSorted((a,b)=>a-b)
  const p=q=>sorted[Math.ceil(sorted.length*q/100)-1]
  return {samples:values.length,firstMs:values[0],p50Ms:p(50),p95Ms:p(95),p99Ms:p(99),
    perSecond:1000*values.length/values.reduce((a,b)=>a+b,0)}
}

function file(label,content,sources=[]) {
  const bytes=utf8.encode(content)
  const object={kind:'file',format:'text',label,hash:digest(bytes),size:bytes.length,sources}
  return {id:descriptor(object),object,bytes}
}
function storage(db) {
  return {
    prepare:sql=>({sql,bind:(...args)=>({all:()=>({results:db.prepare(sql).all(...args)})})}),
    batch:queries=>{
      if(queries.some(q=>q.sql.includes('VIRTUAL TABLE')))throw Error('FTS excluded')
      db.exec(queries.map(q=>q.sql).join(';'))
    },
  }
}

async function populate(db,adapter) {
  // Dedicated throwaway file. Match the repository's bulk-load benchmark.
  db.exec('PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA temp_store=FILE; PRAGMA cache_size=-262144')
  await readFeed(adapter,new URLSearchParams('feed=recent'))
  const indexes=db.prepare("SELECT name,sql FROM sqlite_schema WHERE type='index' AND sql IS NOT NULL").all()
  assert.ok(indexes.some(i=>i.name==='incoming'))
  for(const {name} of indexes){
    assert.match(name,/^[a-z0-9_]+$/i)
    db.exec('DROP INDEX "'+name+'"')
  }
  const object=db.prepare('INSERT INTO objects(id,body,hash,src,dst,symmetric,subject,actor,created) VALUES(?,?,?,?,?,0,?,?,?)')
  const blob=db.prepare('INSERT INTO blobs(hash,size,data) VALUES(?,?,?)')
  const event=db.prepare("INSERT INTO events(seq,room,id,actor,created) VALUES(?,'links',?,?,?)")
  const context=db.prepare('INSERT INTO post_context(seq,target) VALUES(?,?)')
  const publication=db.prepare('INSERT INTO publication_actions(seq,id,verb,body,edge) VALUES(?,?,?,?,?)')
  const ref=db.prepare('INSERT INTO publication_refs(ref,seq) VALUES(?,?)')
  function store({id,object:o,bytes},user,created) {
    object.run(id,JSON.stringify(o),o.hash??null,o.from??null,o.to??null,o.subject??null,user,created)
    if(bytes)blob.run(o.hash,bytes.length,bytes)
  }
  const start=performance.now()
  db.exec('BEGIN')
  const subjects=Array.from({length:cabinets},(_,i)=>{
    const entry=file('Discussion target',target(i))
    assert.equal(entry.id,subjectOf(target(i)))
    store(entry,actor(i),epoch)
    return entry
  })
  let packs=0
  for(let n=1;n<=total;n++){
    const user=actor(n),now=epoch+n,subject=subjects[n%cabinets]
    const root=file('links / '+n,text(n),['id:public/'+user+'/links/'+n])
    const action=activity({actor:user,verb:'app.super.play',room:'links',object:root.id,target:target(n),subject:subject.id})
    const edges=relations(root.id,action.value,action.id)
    const entries=[root,action,...edges]
    for(const entry of entries)store(entry,user,now)
    event.run(n,root.id,user,now)
    context.run(n,target(n))
    publication.run(n,action.id,action.value.verb,JSON.stringify(action.value),edges.at(-1).id)
    for(const key of targets(action.value))ref.run(key,n)
    if(n===1||n%10000===0||n===total) {
      const bundle=[...entries,subject]
      const bytes=pack({objects:new Map(bundle.map(v=>[v.id,v.object])),
        blobs:new Map(bundle.filter(v=>v.bytes).map(v=>[v.object.hash,v.bytes]))},true)
      const restored=unpack(bytes)
      assert.equal(restored.objects.size,5)
      assert.equal(restored.blobs.size,3)
      assert.equal(restored.objects.get(edges[0].id).to,subject.id)
      packs++
    }
    if(n%10000===0)db.exec('COMMIT; BEGIN')
    if(n%50000===0&&total>1000000&&scratchFree()<reserve)throw Error('Scratch reserve reached')
    if(n%50000===0)console.error('Native events loaded',n,'of',total)
  }
  db.exec('COMMIT')
  report.loadMs=elapsed(start)
  report.objectRowsPerSecond=(total*4+cabinets)*1000/report.loadMs
  report.sampledPacks=packs
  const build=performance.now()
  for(const {sql} of indexes)db.exec(sql)
  report.indexMs=elapsed(build)
  report.counts={}
  for(const [table,expected] of Object.entries({objects:4*total+cabinets,blobs:2*total+cabinets,
    events:total,post_context:total,publication_actions:total,publication_refs:2*total})) {
    const {n}=db.prepare('SELECT count(*) n FROM '+table).get()
    assert.equal(n,expected)
    report.counts[table]=n
  }
  return subjects
}

// Convert only parameter notation. The actual SQL is the Worker's.
function adjacent(subject,before) {
  const params=[null,subject,before,26], args=[]
  const sql=adjacencyQuery('in').replace(/\?([123])/g,(_,n)=>{args.push(params[n]);return '?'})
  return {sql,args}
}
function expected(anchor,stride,cursor,forward) {
  const dir=forward?1:-1
  let n=anchor+stride*(forward?Math.floor((cursor-anchor)/stride)+1:Math.ceil((cursor-anchor)/stride)-1)
  const rows=[]
  while(n>=1&&n<=total&&rows.length<26){rows.push(n);n+=stride*dir}
  return rows
}
async function measure(db,adapter,subjects) {
  const timings={}
  const time=(key,t)=>(timings[key]??=[]).push(elapsed(t))
  const plan=({sql,args})=>db.prepare('EXPLAIN QUERY PLAN '+sql).all(...args).map(r=>r.detail)
  const q={actor:actor(1),target:target(1),through:total}
  report.plans={
    target:plan(feedQuery(new URLSearchParams({feed:'target',target:target(1),limit:'25'}))),
    adjacent:plan(adjacent(subjects[1].id,edge(total)+1)),
    baseline:plan(intersectionQuery(q,false)),projection:plan(intersectionQuery(q,true))
  }
  for(const [key,needle] of Object.entries({target:'by_target',adjacent:'incoming',baseline:'event_actor',projection:'PRIMARY KEY'}))
    assert.ok(report.plans[key].some(line=>line.includes(needle)),key)
  for(let i=0;i<samples;i++) {
    const anchor=1+(i*7919)%total
    const forward=Boolean(i%2)
    const cursor=forward?Math.max(1,Math.floor(anchor/3)):total-Math.floor(anchor/3)+1
    const direction=forward?'after':'before'
    for(const [feed,stride] of [['recent',1],['mine',actors],['target',cabinets]]) {
      const p=new URLSearchParams({feed,limit:'25',[direction]:String(cursor)})
      if(feed==='target')p.set('target',target(anchor))
      const start=performance.now()
      const result=await readFeed(adapter,p,actor(anchor))
      time(feed+'_'+direction,start)
      const oracle=expected(anchor,stride,cursor,forward)
      assert.deepEqual(result.items.map(v=>v.seq),oracle.slice(0,25))
      assert.equal(result.next,oracle.length>25?oracle[24]:null)
      for(const item of result.items)assert.equal(item.text,text(item.seq))
    }
    const before=total-Math.floor(anchor/3)+1
    const {sql,args}=adjacent(subjects[anchor%cabinets].id,edge(before))
    const start=performance.now()
    const links=db.prepare(sql).all(...args)
    time('incoming',start)
    assert.deepEqual(links.map(v=>v.seq),expected(anchor,cabinets,before,false).map(edge))
    for(const link of links)assert.equal(descriptor(JSON.parse(link.body)),link.id)
    const query={actor:actor(anchor),target:target(anchor),through:total,[direction]:cursor}
    const oracle=expected(anchor,cabinets*actors,cursor,forward)
    for(const indexed of [Boolean(i%2),!Boolean(i%2)]){
      const t=performance.now()
      const page=intersectionPage(db,query,indexed)
      time(indexed?'projected':'intersection',t)
      assert.deepEqual(page.items.map(r=>r.seq),oracle.slice(0,25))
      assert.equal(page.cursor?.[direction]??null,oracle.length>25?oracle[24]:null)
      for(const r of page.items)assert.ok(r.actor===query.actor&&r.target===query.target)
    }
  }
  report.queries=Object.fromEntries(Object.entries(timings).map(([name,times])=>[name,percentiles(times)]))
  report.intersectionSpeedupP95=report.queries.intersection.p95Ms/report.queries.projected.p95Ms
}
const dir=mkdtempSync(join(tmpdir(),'super-native-feed-'))
try {
  const path=join(dir,'native.sqlite')
  const db=new DatabaseSync(path)
  try {
    const adapter=storage(db)
    const subjects=await populate(db,adapter)
    report.beforeProjectionBytes=statSync(path).size
    const start=performance.now()
    indexActorTargets(db)
    report.projectionBuildMs=elapsed(start)
    report.afterProjectionBytes=statSync(path).size
    report.projectionBytes=report.afterProjectionBytes-report.beforeProjectionBytes
    await measure(db,adapter,subjects)
    report.peakRssKiB=process.resourceUsage().maxRSS
    console.log(JSON.stringify(report))
  } finally {db.close()}
} finally {rmSync(dir,{recursive:true,force:true})}
