// One authenticated file view. The host must bind owner and the entire trusted
// root to the current session before returning true from authorize(owner, root).
// A grant covers the whole file, including aligned bytes outside the request.
// Revoke this view on logout or policy changes. No page survives close().
import {readSegments} from './segments.mjs'

const MiB=1024*1024
const FANOUT=32, MAX_MANIFEST_BYTES=16384
const DEFAULT_NODE_CACHE_BYTES=512*1024, DEFAULT_NODE_CACHE_COUNT=128
const REF_RE=/^content\/raw-blake3-256\.[0-9a-f]{64}$/
const utf8=new TextDecoder('utf-8',{fatal:true})
const uint=n=>Number.isSafeInteger(n) && n>=0
const bounded=(n,min,max)=>uint(n)&&n>=min&&n<=max
const validRef=r=>r && typeof r.id==='string' && REF_RE.test(r.id) &&
  uint(r.size) && bounded(r.level,0,12) && (r.level>0 || r.size<=MiB)
function requireValue(condition,message) {
  if(!condition)throw Error(message)
}

export function createNodeCache({maxBytes=DEFAULT_NODE_CACHE_BYTES,maxNodes=DEFAULT_NODE_CACHE_COUNT}={}) {
  requireValue(bounded(maxBytes,0,8*MiB) && bounded(maxNodes,0,4096),'Invalid node cache limits')
  const entries=new Map()
  let bytes=0, hits=0, misses=0, evictions=0
  return {
    get(key,level,size) {
      const entry=entries.get(key)
      if(!entry || entry.level!==level || entry.size!==size){misses++;return null}
      hits++
      entries.delete(key)
      entries.set(key,entry)
      return entry
    },
    set(key,entry) {
      if(!entry || !uint(entry.bytes))return {stored:false,evicted:0}
      if(maxNodes===0 || entry.bytes>maxBytes)return {stored:false,evicted:0}
      const prev=entries.get(key)
      if(prev){bytes-=prev.bytes;entries.delete(key)}
      let evicted=0
      while(bytes+entry.bytes>maxBytes || entries.size>=maxNodes) {
        const oldest=entries.keys().next().value
        bytes-=entries.get(oldest).bytes
        entries.delete(oldest)
        evictions++
        evicted++
      }
      entries.set(key,entry)
      bytes+=entry.bytes
      return {stored:true,evicted}
    },
    has(key) {return entries.has(key)},
    delete(key) {
      const prev=entries.get(key)
      if(!prev)return false
      bytes-=prev.bytes
      entries.delete(key)
      return true
    },
    clear() {entries.clear();bytes=0},
    stats:()=>({hits,misses,evictions,bytes,nodes:entries.size,maxBytes,maxNodes}),
  }
}

export function rangeCache({owner,root,get,authorize,graph,pageBytes=256*1024,
    maxBytes=8*MiB,maxPages=256,maxInflight=4,maxReadBytes=MiB,
    maxNodeBytes=Math.min(maxBytes,DEFAULT_NODE_CACHE_BYTES),maxNodes=DEFAULT_NODE_CACHE_COUNT,
    epoch:cacheEpoch=0,nodeCache=null}) {
  requireValue(typeof owner==='string' && owner.trim() && owner.length<=256 &&
    typeof authorize==='function' && typeof get==='function','Missing access policy')
  const file=Object.freeze({id:root?.id,size:root?.size,level:root?.level})
  requireValue(validRef(file),'Invalid root')
  requireValue(bounded(pageBytes,1024,MiB) && !(pageBytes&(pageBytes-1)) &&
    bounded(maxBytes,pageBytes,64*MiB) && bounded(maxPages,1,1024) &&
    bounded(maxInflight,1,32) && bounded(maxReadBytes,1,8*MiB),'Invalid cache limits')
  requireValue(bounded(maxNodeBytes,0,8*MiB) && bounded(maxNodes,0,4096),'Invalid node cache limits')
  requireValue(uint(cacheEpoch) || (typeof cacheEpoch==='string' && cacheEpoch.length<=128),'Invalid epoch')
  const nodes=nodeCache??createNodeCache({maxBytes:maxNodeBytes,maxNodes})
  requireValue(nodes && typeof nodes.get==='function' && typeof nodes.set==='function' &&
    typeof nodes.delete==='function' && typeof nodes.clear==='function' &&
    typeof nodes.stats==='function','Invalid node cache')
  const ownedNodeKeys=new Map()
  const pages=new Map(), loading=new Map()
  let bytes=0, active=0, hits=0, misses=0, joins=0, evictions=0, pulls=0
  let nodeHits=0, nodeMisses=0, nodeEvictions=0, ownedNodeBytes=0
  let closed=false, generation=new AbortController(), loadedGraph=graph??null
  const nodeKey=id=>JSON.stringify([owner,file.id,file.size,file.level,typeof cacheEpoch,cacheEpoch,id])
  function trackOwned(key,entryBytes) {
    const prev=ownedNodeKeys.get(key)
    if(prev!==undefined)ownedNodeBytes-=prev
    ownedNodeKeys.set(key,entryBytes)
    ownedNodeBytes+=entryBytes
  }
  function untrackOwned(key) {
    const prev=ownedNodeKeys.get(key)
    if(prev!==undefined){ownedNodeKeys.delete(key);ownedNodeBytes-=prev}
  }
  function pruneOwned() {
    if(typeof nodes.has!=='function')return
    for(const [key,entryBytes] of ownedNodeKeys) {
      if(!nodes.has(key)){ownedNodeKeys.delete(key);ownedNodeBytes-=entryBytes}
    }
  }

  function check(epoch,signal) {
    signal?.throwIfAborted()
    requireValue(!closed && epoch===generation,'File view revoked')
  }
  function put(start,data) {
    if(data.length>maxBytes)return
    const prev=pages.get(start)
    if(prev){bytes-=prev.length;pages.delete(start)}
    while (pages.size>0 && (bytes+data.length>maxBytes || pages.size>=maxPages)) {
      const oldest=pages.keys().next().value
      bytes-=pages.get(oldest).length
      pages.delete(oldest)
      evictions++
    }
    pages.set(start,data)
    bytes+=data.length
  }
  function verifyManifest(node,body,codec) {
    requireValue(body instanceof Uint8Array && body.length<=MAX_MANIFEST_BYTES &&
      codec.digest(body)===node.id,'Invalid file segment')
    const {objects,blobs}=codec.unpack(body)
    requireValue(objects.size===1 && blobs.size===1,'Invalid file segment')
    const meta=objects.values().next().value
    requireValue(meta && meta.kind==='file' && Array.isArray(meta.sources) &&
      meta.sources.length===0 && meta.label==='id.file-tree/v1' &&
      meta.format==='json','Invalid file segment')
    const raw=blobs.get(meta.hash)
    requireValue(raw instanceof Uint8Array,'Invalid file segment')
    const rows=JSON.parse(utf8.decode(raw))
    requireValue(Array.isArray(rows) && rows.length>0 && rows.length<=FANOUT,'Invalid file segment')
    let size=0
    const children=[]
    for(const row of rows) {
      requireValue(validRef(row) && row.level===node.level-1 && row.size>0,'Invalid file segment')
      size+=row.size
      children.push(Object.freeze({id:row.id,size:row.size,level:row.level}))
    }
    requireValue(uint(size) && size===node.size,'Invalid file segment')
    return Object.freeze({id:node.id,level:node.level,size:node.size,
      children:Object.freeze(children),bytes:body.length})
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
    const codec=loadedGraph ??= await import('../graph/pack.mjs')
    check(epoch)
    async function visit(node,offset) {
      check(epoch)
      if(!node.level) {
        const localStart=Math.max(0,start-offset)
        const localEnd=Math.min(node.size,end-offset)
        // Reuse the full segment verifier on every leaf miss. Never retain a
        // leaf subarray, a storage-owned buffer or a partially received window.
        for await(const chunk of readSegments(node,fetchNode,{start:localStart,end:localEnd,graph:codec,signal:epoch.signal})) {
          data.set(chunk,pos)
          pos+=chunk.length
        }
        return
      }
      const key=nodeKey(node.id)
      let manifest=nodes.get(key,node.level,node.size)
      if(manifest) {
        nodeHits++
      } else {
        nodeMisses++
        untrackOwned(key)
        const body=await fetchNode(node.id)
        manifest=verifyManifest(node,body,codec)
        check(epoch)
        const res=nodes.set(key,manifest)
        if(res.stored)trackOwned(key,manifest.bytes)
        if(res.evicted>0)pruneOwned()
        nodeEvictions+=res.evicted
      }
      for(const child of manifest.children) {
        if(offset>=end)break
        if(offset+child.size>start)await visit(child,offset)
        offset+=child.size
      }
    }
    await visit(file,0)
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
    if(nodeCache) {
      for(const key of ownedNodeKeys.keys())nodes.delete(key)
    } else {
      nodes.clear()
    }
    ownedNodeKeys.clear()
    ownedNodeBytes=0
    bytes=0
    old.abort()
  }
  function close(){closed=true;clear()}
  const stats=()=>{
    pruneOwned()
    return {hits,misses,joins,evictions,pulls,bytes,pages:pages.size,loading:loading.size,active,closed,
      nodeHits,nodeMisses,nodeEvictions,nodeBytes:ownedNodeBytes,nodes:ownedNodeKeys.size}
  }
  return {read,clear,close,stats}
}
