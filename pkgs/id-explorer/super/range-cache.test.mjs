import assert from 'node:assert/strict'
import test from 'node:test'
import {createHash} from 'node:crypto'
import {writeSegments} from './segments.mjs'
import {rangeCache} from './range-cache.mjs'

// Independent envelope for storage and cache invariants. measure-ranges.mjs
// exercises the repository's native pack codec with the same range API.
const digest=bytes=>'content/raw-blake3-256.'+createHash('sha256').update(bytes).digest('hex')
const graph={digest,descriptor:o=>digest(JSON.stringify(o)),
  pack:({objects,blobs})=>Buffer.from(JSON.stringify([Array.from(objects),Buffer.from(blobs.values().next().value).toString('base64')])),
  unpack:body=>{
    const [rows,data]=JSON.parse(Buffer.from(body).toString())
    const blob=Buffer.from(data,'base64')
    return {objects:new Map(rows),blobs:new Map([[digest(blob),blob]])}
  }}
async function fixture() {
  const blocks=new Map(), source=Uint8Array.from({length:6823},(_,i)=>(i*13+Math.floor(i/1024))%256)
  const root=await writeSegments([source],(k,b)=>blocks.set(k,b),{chunkBytes:1024,graph})
  const get=id=>blocks.get(id)
  const options={owner:'a',root,get,authorize:()=>true,graph,pageBytes:1024,maxBytes:2048}
  return {blocks,source,options}
}

test('Byte-array oracle • non-aligned reads, truncated final page, empty and random intervals',async()=>{
  const {options,source}=await fixture()
  const view=rangeCache(options)
  for(let i=0;i<150;i++){
    const start=(i*811)%source.length,end=Math.min(source.length,start+(i*419)%3400)
    assert.deepEqual(await view.read('a',start,end),source.slice(start,end))
    assert.ok(view.stats().bytes<=2048 && view.stats().pages<=2)
  }
  assert.deepEqual(await view.read('a',source.length,source.length),new Uint8Array())
  for(const [start,end] of [[-1,4],[1,0],[0,source.length+1],[0,Infinity],[1.5,3]])
    await assert.rejects(view.read('a',start,end),/Invalid range/)
  assert.throws(()=>rangeCache({...options,maxPages:0}))
  assert.throws(()=>rangeCache({...options,pageBytes:1800}))
  await assert.rejects(rangeCache({...options,maxReadBytes:2}).read('a',0,3),/Invalid range/)
})
test('LRU oracle • touching an old window promotes it, returned arrays and storage never alias the cache',async()=>{
  const {options,source,blocks}=await fixture()
  const view=rangeCache(options)
  const a=await view.read('a',0,30)
  a.fill(255)
  await view.read('a',1024,1025)
  assert.deepEqual(await view.read('a',0,30),source.slice(0,30))
  await view.read('a',2048,2049)
  assert.equal(view.stats().evictions,1)
  await view.read('a',0,1)
  assert.equal(view.stats().misses,3)
  await view.read('a',1024,1025)
  assert.equal(view.stats().misses,4)
  for(const b of blocks.values())b.fill(0)
  assert.deepEqual(await view.read('a',0,30),source.slice(0,30))
  view.clear()
  await assert.rejects(view.read('a',0,30))
  assert.equal(view.stats().pages,0)
})
test('Access oracle • no cross-owner hits, no inherited authority and no reads after revocation',async()=>{
  const {options}=await fixture()
  let allowed=true
  const view=rangeCache({...options,authorize:(actor,root)=>allowed && actor==='a' && root.id===options.root.id})
  await view.read('a',0,2)
  await assert.rejects(view.read('b',0,2),/Access denied/)
  allowed=false
  await assert.rejects(view.read('a',0,2),/Access denied/)
  assert.equal(view.stats().hits,0)
  const second=rangeCache({...options,owner:'b',get:()=>null})
  await assert.rejects(second.read('b',0,2))
  let checks=0
  const race=rangeCache({...options,authorize:()=>++checks===1})
  await assert.rejects(race.read('a',0,2),/Access denied/)
  view.close()
  assert.equal(view.stats().bytes,0)
  await assert.rejects(view.read('a',0,2),/revoked/)
})
test('Concurrency oracle • coalesced misses, isolated cancellation, no stale insertion after clear',async()=>{
  const {options,source}=await fixture()
  let release,started
  const gate=new Promise(resolve=>{release=resolve})
  const ready=new Promise(resolve=>{started=resolve})
  const view=rangeCache({...options,maxInflight:1,get:async id=>{started();await gate;return options.get(id)}})
  const signal=new AbortController()
  const a=view.read('a',0,2,{signal:signal.signal}), b=view.read('a',2,4)
  await ready
  await assert.rejects(view.read('a',1024,1025),/pending windows/)
  signal.abort()
  release()
  await assert.rejects(a)
  assert.deepEqual(await b,source.slice(2,4))
  assert.equal(view.stats().joins,1)
  const stale=rangeCache({...options,get:id=>{stale.clear();return options.get(id)}})
  await assert.rejects(stale.read('a',0,2))
  assert.equal(stale.stats().bytes,0)
})
test('Integrity oracle • failed manifest or leaf verification cannot poison the next read',async()=>{
  const {options,source}=await fixture()
  for(const root of [true,false]) {
    let corrupt=true
    const view=rangeCache({...options,get:id=>{
      const body=Uint8Array.from(options.get(id))
      if(corrupt && (id===options.root.id)===root)body[body.length-1]^=1
      return body
    }})
    await assert.rejects(view.read('a',11,24))
    assert.equal(view.stats().loading,0)
    assert.equal(view.stats().pages,0)
    corrupt=false
    assert.deepEqual(await view.read('a',11,24),source.slice(11,24))
  }
})
