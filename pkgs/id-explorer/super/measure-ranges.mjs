// Usage: node super/measure-ranges.mjs (no arguments, Node 24).
// Local synthetic measurements only. Use on Fleet with the normal ID deps.
import assert from 'node:assert/strict'
import {performance} from 'node:perf_hooks'
import {writeSegments,readSegments} from './segments.mjs'
import {rangeCache} from './range-cache.mjs'
if(process.argv.length!==2)throw Error('Usage: node super/measure-ranges.mjs')
const graph=await import('../graph/pack.mjs')
const owner='benchmark', unit=256*1024, samples=256
const starts=Array.from({length:samples},(_,i)=>i*65537)
const shifted=starts.map(x=>x+512)
function* content(){
  for(let i=0;i<256;i++)yield new Uint8Array(unit).fill(i)
}
async function build(chunkBytes){
  const blocks=new Map()
  const t=performance.now()
  const root=await writeSegments(content(),(k,v)=>blocks.set(k,v),{chunkBytes,graph})
  assert.equal(root.size,64*1024*1024)
  return {root,get:k=>blocks.get(k),graph,owner,authorize:(actor,file)=>actor===owner&&file.id===root.id,
    buildMs:performance.now()-t,uniquePacks:blocks.size}
}
async function scan(positions,read) {
  const times=[]
  for(const start of positions) {
    const begin=performance.now()
    const value=await read(start,start+40)
    assert.equal(value.length,40)
    for(let i=0;i<40;i++)assert.equal(value[i],Math.floor((start+i)/unit))
    times.push(performance.now()-begin)
  }
  const sorted=times.toSorted((a,b)=>a-b)
  const p=q=>sorted[Math.ceil(sorted.length*q/100)-1]
  return {samples:times.length,p50:p(50),p95:p(95),p99:p(99),total:times.reduce((a,b)=>a+b,0)}
}
function direct({root,get}){
  return async(start,end)=>{
    const bytes=new Uint8Array(end-start)
    let at=0
    for await(const part of readSegments(root,get,{start,end,graph})){
      bytes.set(part,at)
      at+=part.length
    }
    assert.equal(at,bytes.length)
    return bytes
  }
}
async function exercise(pageBytes) {
  const storage=await build(pageBytes)
  const {root,uniquePacks,buildMs}=storage
  const baseline=await scan(starts,direct(storage))
  const cold=rangeCache({...storage,pageBytes,maxBytes:16*1024*1024,maxPages:256})
  const firstPass=await scan(starts,(s,e)=>cold.read(owner,s,e))
  const afterFirst=cold.stats()
  // The same file windows, different byte offsets. Verify every output,
  // including both sides of each 256 KiB boundary in a separate sweep.
  const warm=await scan(shifted,(s,e)=>cold.read(owner,s,e))
  const afterWarm=cold.stats()
  assert.equal(afterWarm.pulls,afterFirst.pulls)
  assert.equal(afterWarm.hits-afterFirst.hits,samples)
  assert.ok(afterWarm.bytes<=16*1024*1024)
  const warmSpeedup=baseline.p95/warm.p95
  cold.close()
  assert.equal(cold.stats().bytes,0)
  const small=rangeCache({...storage,pageBytes,maxBytes:pageBytes*4,maxPages:4})
  const churn=await scan(Array.from({length:128},(_,i)=>((i*73)%255+1)*unit-20),(s,e)=>small.read(owner,s,e))
  const afterChurn=small.stats()
  assert.ok(afterChurn.evictions>0)
  assert.ok(afterChurn.bytes<=pageBytes*4)
  small.close()
  return {pageBytes,root,uniquePacks,buildMs,baseline,firstPass,afterFirst,warm,afterWarm,warmSpeedup,churn,afterChurn}
}
const large=await exercise(unit)
console.log(JSON.stringify({profile:'256 KiB leaves',unit:'ms',large}))
const sparse=await exercise(8192)
console.log(JSON.stringify({profile:'8 KiB leaves',unit:'ms',sparse}))
console.log(JSON.stringify({node:process.version,scope:'Native ID packs in memory, no network. Authorization is a local owner and root check.',
  priorFleetP95ms:11.987,baselineMs:large.baseline.p95,largeWarmMs:large.warm.p95,
  sparseColdMs:sparse.firstPass.p95,sparseWarmMs:sparse.warm.p95,
  largeWarmSpeedup:large.warmSpeedup,sparseColdSpeedup:large.baseline.p95/sparse.firstPass.p95,
  sparseWarmSpeedup:large.baseline.p95/sparse.warm.p95,maxRssKiB:process.resourceUsage().maxRSS}))
