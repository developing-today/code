// Usage: node super/measure-segments.mjs --rows N --samples N
// Rows must be 1M, 10M or 100M. Samples must be 100 to 10000.
// No database, filesystem mutation or benchmark starts before validation.
import assert from 'node:assert/strict'
import {parseArgs} from 'node:util'
import {performance} from 'node:perf_hooks'
import {mkdtempSync, rmSync, statSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {readSegments,writeSegments} from './segments.mjs'

const {values}=parseArgs({options:{rows:{type:'string',multiple:true},samples:{type:'string',multiple:true}},strict:true,allowPositionals:false})
if(values.rows?.length!==1 || values.samples?.length!==1 || !/^10{6,8}$/.test(values.rows[0]) ||
    !/^(?:[1-9][0-9]{2,3}|10000)$/.test(values.samples[0]))
  throw Error('Expected --rows 1000000|10000000|100000000 --samples 100..10000')
const rows=Number(values.rows[0]),samples=Number(values.samples[0])
const {DatabaseSync}=await import('node:sqlite')
const graph=await import('../graph/pack.mjs')
const elapsed=start=>performance.now()-start
function percentiles(times) {
  const sorted=times.toSorted((a,b)=>a-b)
  return Object.fromEntries([50,95,99].map(q=>['p'+q,sorted[Math.ceil(sorted.length*q/100)-1]]))
}
const report={node:process.version,rows,samples,scope:'Single-process synthetic temp SQLite + native ID pack in memory. No network or hosted traffic.'}
const temp=mkdtempSync(join(tmpdir(),'super-graph-'))
const path=join(temp,'edges.sqlite')
try {
  const db=new DatabaseSync(path)
  try {
    // One SQLite file per run. No attached databases, no remote persistence.
    const sources=Math.floor(rows/128)
    const start=performance.now()
    db.exec(`PRAGMA cache_size=-65536;
      CREATE TABLE edge(seq INTEGER PRIMARY KEY,src INTEGER NOT NULL,dst INTEGER NOT NULL);`)
    const insert=db.prepare(`WITH RECURSIVE batch(n) AS
      (VALUES(?) UNION ALL SELECT n+1 FROM batch WHERE n<?)
      INSERT INTO edge SELECT n,n%${sources},(n*17+5)%${sources} FROM batch`)
    for(let offset=0;offset<rows;offset+=100000) insert.run(offset,Math.min(rows,offset+100000)-1)
    report.loadMs=elapsed(start)
    db.exec('CREATE INDEX forward ON edge(src,seq,dst)')
    report.buildMs=elapsed(start)
    report.insertRowsPerSecond=rows*1000/report.buildMs
    report.fileBytes=statSync(path).size
    assert.equal(db.prepare('SELECT count(*) AS n FROM edge').get().n,rows)
    const sql='SELECT seq,dst FROM edge WHERE src=? AND seq<? ORDER BY seq DESC LIMIT 25'
    const plan=db.prepare('EXPLAIN QUERY PLAN '+sql).all(0,rows).map(r=>r.detail).join(' ')
    assert.match(plan,/COVERING INDEX forward/)
    const read=db.prepare(sql)
    const times=[]
    for(let i=0;i<samples;i++) {
      const src=(i*7919)%sources
      const before=rows-i%89*sources
      const begin=performance.now()
      const page=read.all(src,before)
      times.push(elapsed(begin))
      assert.equal(page.length,25)
      // Arithmetic oracle for the exclusive cursor and every returned edge.
      for(let j=0;j<page.length;j++) {
        const seq=src+(Math.floor((before-1-src)/sources)-j)*sources
        assert.equal(page[j].seq,seq)
        assert.equal(page[j].dst,(seq*17+5)%sources)
      }
    }
    report.page={plan,limit:25,milliseconds:percentiles(times),pagesPerSecond:samples*1000/times.reduce((a,b)=>a+b,0)}
    const twoHop=db.prepare(`SELECT a.seq first,b.seq second,b.dst destination
      FROM edge a JOIN edge b ON b.src=a.dst
      WHERE a.src=? AND a.seq<? AND b.seq<a.seq
      ORDER BY a.seq DESC,b.seq DESC LIMIT 25`)
    const joins=[]
    for(let i=0;i<samples;i++) {
      const src=i*7927%sources,before=rows-i%89*sources
      const begin=performance.now()
      const page=twoHop.all(src,before)
      joins.push(elapsed(begin))
      const first=src+Math.floor((before-1-src)/sources)*sources,via=(first*17+5)%sources
      assert.equal(page.length,25)
      for(let j=0;j<page.length;j++) {
        const second=via+(Math.floor((first-1-via)/sources)-j)*sources
        assert.equal(page[j].first,first)
        assert.equal(page[j].second,second)
        assert.equal(page[j].destination,(second*17+5)%sources)
      }
    }
    report.twoHop={limit:25,milliseconds:percentiles(joins)}
  } finally {db.close()}
} finally {rmSync(temp,{recursive:true,force:true})}

const blocks=new Map()
function* content(){
  for(let i=0;i<256;i++)yield new Uint8Array(256*1024).fill(i)
}
const beforeWrite=performance.now()
const root=await writeSegments(content(),(key,value)=>blocks.set(key,value),{graph})
const writeMs=elapsed(beforeWrite)
assert.equal(root.size,64*1024*1024)
let count=0
const beforeRead=performance.now()
for await(const bytes of readSegments(root,key=>blocks.get(key),{graph})){
  assert.equal(bytes.length,256*1024)
  assert.equal(bytes[0],count)
  assert.equal(bytes.at(-1),count++)
}
assert.equal(count,256)
const readMs=elapsed(beforeRead)
const ranges=[]
for(let i=0;i<Math.min(samples,256);i++) {
  const start=(i*65537)%(root.size-40)
  const begin=performance.now()
  let pos=start
  for await(const bytes of readSegments(root,key=>blocks.get(key),{start,end:start+40,graph})) {
    for(const n of bytes)assert.equal(n,Math.floor(pos++/(256*1024)))
  }
  assert.equal(pos,start+40)
  ranges.push(elapsed(begin))
}
report.packs={logicalBytes:root.size,blocks:blocks.size,root,writeMs,readMs,
  writeBytesPerSecond:root.size*1000/writeMs,readBytesPerSecond:root.size*1000/readMs,
  rangeSamples:ranges.length,rangeMs:percentiles(ranges)}
report.maxRssKiB=process.resourceUsage().maxRSS
console.log(JSON.stringify(report))
