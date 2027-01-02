import assert from 'node:assert/strict'
import test from 'node:test'
import {blake3Hex} from '../graph/blake3.mjs'
import {writeSegments} from './segments.mjs'
import {createNodeCache,rangeCache} from './range-cache.mjs'

// Independent envelope for storage and cache invariants. measure-ranges.mjs
// exercises the repository's native pack codec with the same range API.
const enc=new TextEncoder()
const digest=bytes=>'content/raw-blake3-256.'+blake3Hex(bytes instanceof Uint8Array?bytes:enc.encode(String(bytes)))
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
    assert.equal(view.stats().nodes,1)
  }
})

async function deepFixture(leafCount=40,chunkBytes=1024) {
  const blocks=new Map()
  const source=Uint8Array.from({length:leafCount*chunkBytes},(_,i)=>(i*31+Math.floor(i/chunkBytes))%256)
  const root=await writeSegments([source],(k,b)=>blocks.set(k,b),{chunkBytes,graph})
  assert.ok(root.level>=2,`expected tree depth >= 2, got level ${root.level}`)
  return {blocks,source,root}
}

test('Interior node cache oracle (#27692) • repeated cold leaf misses reuse verified manifests without re-fetching',async()=>{
  const {blocks,source,root}=await deepFixture(40,1024)
  const fetches=new Map()
  const get=id=>{
    fetches.set(id,(fetches.get(id)??0)+1)
    return blocks.get(id)
  }
  const view=rangeCache({owner:'a',root,get,authorize:()=>true,graph,pageBytes:1024,maxBytes:1024,maxPages:1,maxNodeBytes:32*1024})
  // Read 40 distinct cold leaves (each evicts previous leaf page).
  // Without interior cache, every leaf read would re-fetch root + level-1 manifest (3 pulls/leaf = 120 pulls).
  for(let i=0;i<40;i++){
    const start=i*1024
    assert.deepEqual(await view.read('a',start,start+40),source.slice(start,start+40))
  }
  const st=view.stats()
  // Root (1) + 2 level-1 manifests = 3 manifest fetches total, reused across all 40 cold leaf misses.
  assert.equal(fetches.get(root.id),1,`expected root fetched once, got ${fetches.get(root.id)}`)
  assert.equal(st.pulls,43,`expected 40 leaves + 3 manifests = 43 pulls, got ${st.pulls}`)
  assert.equal(st.nodeMisses,3)
  assert.ok(st.nodeHits>=77,`expected >=77 interior cache hits, got ${st.nodeHits}`)
  assert.ok(st.bytes<=1024 && st.pages<=1)
  assert.ok(st.nodeBytes<=32*1024 && st.nodes===3)
  // Mutating storage buffer after caching cannot affect subsequent cold leaf reads.
  blocks.get(root.id).fill(0)
  // Leaf 0 was evicted from page cache; cold re-read still uses verified cached manifest cleanly.
  assert.deepEqual(await view.read('a',0,40),source.slice(0,40))
  assert.equal(fetches.get(root.id),1)
})

test('Interior node cache isolation oracle (#27692) • owner, root, and epoch isolate shared cache keys; clear revokes owned keys',async()=>{
  const first=await deepFixture(40,1024)
  const second=await deepFixture(40,1024)
  // Ensure distinct root IDs by changing one byte in second source.
  const otherBlocks=new Map()
  const otherSource=Uint8Array.from(second.source)
  otherSource[0]^=1
  const otherRoot=await writeSegments([otherSource],(k,b)=>otherBlocks.set(k,b),{chunkBytes:1024,graph})
  const shared=createNodeCache({maxBytes:64*1024,maxNodes:64})
  const mk=(owner,root,blocks,epoch)=>rangeCache({
    owner,root,get:id=>blocks.get(id),authorize:()=>true,graph,
    pageBytes:1024,maxBytes:1024,maxPages:1,epoch,nodeCache:shared,
  })
  const a0=mk('owner-a',first.root,first.blocks,0)
  await a0.read('owner-a',0,40)
  assert.equal(a0.stats().nodeMisses,2) // root (level 2) + level-1[0]
  // Different owner -> must miss node cache.
  const b0=mk('owner-b',first.root,first.blocks,0)
  await b0.read('owner-b',0,40)
  assert.equal(b0.stats().nodeMisses,2)
  assert.equal(b0.stats().nodeHits,0)
  // Different root -> must miss node cache.
  const aOther=mk('owner-a',otherRoot,otherBlocks,0)
  await aOther.read('owner-a',0,40)
  assert.equal(aOther.stats().nodeMisses,2)
  assert.equal(aOther.stats().nodeHits,0)
  // Different epoch -> must miss node cache.
  const a1=mk('owner-a',first.root,first.blocks,1)
  await a1.read('owner-a',0,40)
  assert.equal(a1.stats().nodeMisses,2)
  assert.equal(a1.stats().nodeHits,0)
  // Clearing a0 removes only a0's keys; b0/aOther/a1 remain cached.
  const beforeClear=shared.stats().nodes
  assert.equal(beforeClear,8)
  a0.clear()
  assert.equal(shared.stats().nodes,6)
  // Re-reading on b0 still hits cached interior nodes for a different leaf.
  await b0.read('owner-b',1024,1064)
  assert.equal(b0.stats().nodeHits,2)
  // In-flight manifest fetch aborted by clear() never inserts stale node into cache.
  const stale=rangeCache({
    owner:'owner-stale',root:first.root,authorize:()=>true,graph,
    pageBytes:1024,maxBytes:1024,maxPages:1,epoch:9,nodeCache:shared,
    get:id=>{stale.clear();return first.blocks.get(id)},
  })
  await assert.rejects(stale.read('owner-stale',0,40),/revoked/)
  assert.equal(shared.stats().nodes,6)
})

test('Interior node cache integrity & bounds oracle (#27692) • corrupt manifests rejected & uncached; LRU bounds enforced',async()=>{
  const {blocks,source,root}=await deepFixture(40,1024)
  // 1) Corrupted manifest never gets cached; bad label/size/digest all rejected.
  let corruptMode='digest'
  const badView=rangeCache({
    owner:'a',root,authorize:()=>true,graph,pageBytes:1024,maxBytes:4096,maxNodeBytes:32*1024,
    get:id=>{
      const body=Uint8Array.from(blocks.get(id))
      if(id===root.id && corruptMode==='digest'){body[body.length-1]^=1;return body}
      if(id===root.id && corruptMode==='oversized')return new Uint8Array(16385)
      if(id===root.id && corruptMode==='null')return null
      return body
    },
  })
  for(const mode of ['digest','oversized','null']){
    corruptMode=mode
    await assert.rejects(badView.read('a',0,40))
    assert.equal(badView.stats().nodes,0)
    assert.equal(badView.stats().nodeBytes,0)
  }
  corruptMode='none'
  assert.deepEqual(await badView.read('a',0,40),source.slice(0,40))
  assert.equal(badView.stats().nodes,2)
  // 2) Strict maxNodes=1 forces eviction across tree levels and keeps bounds exact.
  const boundedCount=rangeCache({
    owner:'a',root,get:id=>blocks.get(id),authorize:()=>true,graph,
    pageBytes:1024,maxBytes:2048,maxPages:2,maxNodeBytes:32*1024,maxNodes:1,
  })
  assert.deepEqual(await boundedCount.read('a',0,40),source.slice(0,40))
  assert.ok(boundedCount.stats().nodes<=1)
  assert.ok(boundedCount.stats().nodeEvictions>=1)
  assert.ok(boundedCount.stats().bytes<=2048 && boundedCount.stats().pages<=2)
  // 3) maxNodes=0 disables node caching without breaking reads.
  const disabled=rangeCache({
    owner:'a',root,get:id=>blocks.get(id),authorize:()=>true,graph,
    pageBytes:1024,maxBytes:2048,maxPages:2,maxNodes:0,
  })
  assert.deepEqual(await disabled.read('a',35*1024,35*1024+40),source.slice(35*1024,35*1024+40))
  assert.equal(disabled.stats().nodes,0)
  assert.equal(disabled.stats().nodeBytes,0)
  // 4) Strict maxNodeBytes smaller than a manifest skips caching without failing reads.
  const tinyBytes=rangeCache({
    owner:'a',root,get:id=>blocks.get(id),authorize:()=>true,graph,
    pageBytes:1024,maxBytes:2048,maxPages:2,maxNodeBytes:100,
  })
  assert.deepEqual(await tinyBytes.read('a',0,40),source.slice(0,40))
  assert.equal(tinyBytes.stats().nodes,0)
  assert.ok(tinyBytes.stats().nodeBytes<=100)
  // Invalid limits fail fast.
  assert.throws(()=>createNodeCache({maxNodes:5000}))
  assert.throws(()=>rangeCache({owner:'a',root,get:id=>blocks.get(id),authorize:()=>true,graph,maxNodes:5000}))
})

test('Interior node cache type & stats isolation oracle (#27692) • numeric vs string epoch miss, stats stay per-view, negative/non-finite bytes rejected',async()=>{
  const {blocks,root}=await deepFixture(40,1024)
  const shared=createNodeCache({maxBytes:64*1024,maxNodes:64})
  const mk=(owner,epoch)=>rangeCache({
    owner,root,get:id=>blocks.get(id),authorize:()=>true,graph,
    pageBytes:1024,maxBytes:1024,maxPages:1,epoch,nodeCache:shared,
  })
  // 1) epoch: 0 (number) vs "0" (string) and 1 vs "1" never collide.
  const n0=mk('a',0), s0=mk('a','0'), n1=mk('a',1), s1=mk('a','1')
  await n0.read('a',0,40)
  await s0.read('a',0,40)
  assert.equal(s0.stats().nodeMisses,2)
  assert.equal(s0.stats().nodeHits,0)
  await n1.read('a',0,40)
  await s1.read('a',0,40)
  assert.equal(s1.stats().nodeMisses,2)
  assert.equal(s1.stats().nodeHits,0)
  // 2) Cross-owner stats() reports only the view's own entries, never global pool totals.
  const idleB=mk('b',0)
  assert.equal(idleB.stats().nodes,0)
  assert.equal(idleB.stats().nodeBytes,0)
  assert.ok(n0.stats().nodes===2 && n0.stats().nodeBytes>0)
  // Evicting n0's entries via shared.clear() prunes n0's owned tracking on stats().
  shared.clear()
  assert.equal(n0.stats().nodes,0)
  assert.equal(n0.stats().nodeBytes,0)
  // 3) Eviction caused by another owner on a bounded shared cache prunes the evicted owner's stats.
  const tinyShared=createNodeCache({maxBytes:64*1024,maxNodes:2})
  const va=rangeCache({owner:'a',root,get:id=>blocks.get(id),authorize:()=>true,graph,pageBytes:1024,maxBytes:1024,maxPages:1,nodeCache:tinyShared})
  const vb=rangeCache({owner:'b',root,get:id=>blocks.get(id),authorize:()=>true,graph,pageBytes:1024,maxBytes:1024,maxPages:1,nodeCache:tinyShared})
  await va.read('a',0,40)
  assert.equal(va.stats().nodes,2)
  await vb.read('b',0,40)
  assert.equal(va.stats().nodes,0)
  assert.equal(va.stats().nodeBytes,0)
  assert.equal(vb.stats().nodes,2)
  // 4) createNodeCache.set rejects negative, non-finite, fractional, or missing bytes.
  const guard=createNodeCache({maxBytes:1024,maxNodes:8})
  for(const bad of [-50,-1,NaN,Infinity,-Infinity,1.5,'10',undefined,null]){
    assert.deepEqual(guard.set('bad',{level:1,size:10,bytes:bad}),{stored:false,evicted:0})
  }
  assert.deepEqual(guard.set('missing',null),{stored:false,evicted:0})
  assert.equal(guard.stats().nodes,0)
  assert.equal(guard.stats().bytes,0)
})


