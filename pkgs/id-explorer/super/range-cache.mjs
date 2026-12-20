// One authenticated file view. The host must bind owner and the entire trusted
// root to the current session before returning true from authorize(owner, root).
// A grant covers the whole file, including aligned bytes outside the request.
// Revoke this view on logout or policy changes. No page survives close().
import {readSegments} from './segments.mjs'

const MiB=1024*1024
const uint=n=>Number.isSafeInteger(n) && n>=0
const bounded=(n,min,max)=>uint(n)&&n>=min&&n<=max
function requireValue(condition,message) {
  if(!condition)throw Error(message)
}

export function rangeCache({owner,root,get,authorize,graph,pageBytes=256*1024,
    maxBytes=8*MiB,maxPages=256,maxInflight=4,maxReadBytes=MiB}) {
  requireValue(typeof owner==='string' && owner.trim() && owner.length<=256 &&
    typeof authorize==='function' && typeof get==='function','Missing access policy')
  const file=Object.freeze({id:root?.id,size:root?.size,level:root?.level})
  requireValue(typeof file.id==='string' && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(file.id) &&
    uint(file.size) && bounded(file.level,0,12) && (file.level>0 || file.size<=MiB),'Invalid root')
  requireValue(bounded(pageBytes,1024,MiB) && !(pageBytes&(pageBytes-1)) &&
    bounded(maxBytes,pageBytes,64*MiB) && bounded(maxPages,1,1024) &&
    bounded(maxInflight,1,32) && bounded(maxReadBytes,1,8*MiB),'Invalid cache limits')
  const pages=new Map(), loading=new Map()
  let bytes=0, active=0, hits=0, misses=0, joins=0, evictions=0, pulls=0
  let closed=false, generation=new AbortController()

  function check(epoch,signal) {
    signal?.throwIfAborted()
    requireValue(!closed && epoch===generation,'File view revoked')
  }
  function put(start,data) {
    while (bytes+data.length>maxBytes || pages.size>=maxPages) {
      const oldest=pages.keys().next().value
      bytes-=pages.get(oldest).length
      pages.delete(oldest)
      evictions++
    }
    pages.set(start,data)
    bytes+=data.length
  }
  async function fill(start,epoch) {
    const end=start+Math.min(pageBytes,file.size-start)
    const data=new Uint8Array(end-start)
    let pos=0,requests=0
    async function fetchNode(id) {
      check(epoch)
      requireValue(++requests<=4096,'Segment traversal budget exhausted')
      pulls++
      const body=await get(id,{owner,root:file,signal:epoch.signal})
      check(epoch)
      return body
    }
    // Reuse the full segment verifier on every miss. Never retain a leaf
    // subarray, a storage-owned buffer or a partially received window.
    for await(const chunk of readSegments(file,fetchNode,{start,end,graph,signal:epoch.signal})) {
      data.set(chunk,pos)
      pos+=chunk.length
    }
    requireValue(pos===data.length,'Incomplete verified range')
    check(epoch)
    put(start,data)
    return data
  }
  function page(start,epoch) {
    const value=pages.get(start)
    if(value) {
      hits++
      pages.delete(start)
      pages.set(start,value)
      return value
    }
    const existing=loading.get(start)
    if(existing){joins++;return existing}
    requireValue(loading.size<maxInflight,'Too many pending windows')
    misses++
    const promise=fill(start,epoch).finally(()=>{
      if(loading.get(start)===promise)loading.delete(start)
    })
    loading.set(start,promise)
    return promise
  }
  async function read(actor,start,end,{signal}={}) {
    const epoch=generation
    check(epoch,signal)
    requireValue(actor===owner,'Access denied')
    requireValue(uint(start)&&uint(end)&&start<=end&&end<=file.size&&end-start<=maxReadBytes,'Invalid range')
    requireValue(active<maxInflight*4,'Too many pending reads')
    active++
    try {
      requireValue(await authorize(actor,file)===true,'Access denied')
      check(epoch,signal)
      const result=new Uint8Array(end-start)
      for(let offset=start;offset<end;) {
        const base=offset-offset%pageBytes
        const data=await page(base,epoch)
        check(epoch,signal)
        const n=Math.min(end-offset,data.length-(offset-base))
        requireValue(n>0,'Invalid window')
        result.set(data.subarray(offset-base,offset-base+n),offset-start)
        offset+=n
      }
      // A session can change while this request is awaiting I/O. Neither a
      // successful fetch nor a hit is itself authorization to return bytes.
      requireValue(await authorize(actor,file)===true,'Access denied')
      check(epoch,signal)
      return result
    } finally {active--}
  }
  function clear() {
    const old=generation
    generation=new AbortController()
    pages.clear()
    loading.clear()
    bytes=0
    old.abort()
  }
  function close(){closed=true;clear()}
  const stats=()=>({hits,misses,joins,evictions,pulls,bytes,pages:pages.size,loading:loading.size,active,closed})
  return {read,clear,close,stats}
}
