import test from 'node:test'
import assert from 'node:assert/strict'
import {blake3Hex} from '../graph/blake3.mjs'
import {readSegments, writeSegments} from './segments.mjs'

// This transport oracle uses a deterministic byte envelope. The Fleet harness
// separately exercises the real ID graph codec with native BLAKE3 descriptors.
const enc=new TextEncoder()
const digest=b=>'content/raw-blake3-256.'+blake3Hex(b instanceof Uint8Array?b:enc.encode(String(b)))
const graph={digest,descriptor:o=>digest(JSON.stringify(o)),
  pack:({objects,blobs},full)=>{
    assert.equal(full,true)
    return Buffer.from(JSON.stringify([Array.from(objects),Buffer.from(blobs.values().next().value).toString('base64')]))
  },
  unpack:b=>{
    const [entries,data]=JSON.parse(b.toString())
    const bytes=Buffer.from(data,'base64')
    return {objects:new Map(entries),blobs:new Map([[digest(bytes),bytes]])}
  }}
const collect=async stream=>{
  const rows=[]
  for await(const bytes of stream) rows.push(bytes)
  return Buffer.concat(rows)
}
const save=(parts,store)=>writeSegments(parts,(k,v)=>store.set(k,v),{graph,chunkBytes:1024})
test('Flat byte-array oracle • identical roots across fragmentation, carry boundaries and sliced reads',async()=>{
  for(const size of [0,1,1023,1024,1025,31*1024,32*1024,32*1024+1,1024*1024+17]) {
    const bytes=Buffer.alloc(size)
    for(let i=0;i<size;i++)bytes[i]=(i*37+(i>>10))&255
    const store=new Map()
    const root=await save([bytes],store)
    assert.equal(root.size,size)
    assert.deepEqual(root,await save([bytes.subarray(0,13),bytes.subarray(13,1201),bytes.subarray(1201)],store))
    for(const [start,end] of [[0,size],[size,size],[Math.min(size,1022),Math.min(size,1029)],[Math.floor(size/2),size]]) {
      const actual=await collect(readSegments(root,k=>store.get(k),{graph,start,end}))
      assert.deepEqual(actual,bytes.subarray(start,end))
    }
    let visits=0
    await collect(readSegments(root,k=>{visits++;return store.get(k)},{graph,start:0,end:Math.min(1,size)}))
    assert.equal(visits,root.level+1)
  }
})
test('Failure oracle • corrupted root, wrong length, missing leaf, invalid range and cancellation fail closed',async()=>{
  const store=new Map(), root=await save([Buffer.alloc(4096)],store)
  const get=k=>store.get(k)
  await assert.rejects(collect(readSegments(root,()=>new Uint8Array(),{graph})))
  await assert.rejects(collect(readSegments({...root,size:1},get,{graph})))
  await assert.rejects(collect(readSegments(root,k=>k===root.id?get(k):null,{graph})))
  await assert.rejects(collect(readSegments(root,get,{graph,start:5,end:4})))
  await assert.rejects(writeSegments([Buffer.alloc(8)],()=>{throw Error('quota')},{graph}),/quota/)
  const signal=AbortSignal.abort()
  await assert.rejects(collect(readSegments(root,get,{graph,signal})))
  await assert.rejects(writeSegments([],()=>{}, {graph,signal}))
  assert.equal(store.size,2)
})
