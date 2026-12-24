// Storage-neutral, streaming ID file tree. Keep the final root in a trusted
// namespace and check access in each storage callback. References are data.
const maxChunk = 1024 * 1024
const fanout = 32
const id = /^content\/raw-blake3-256\.[0-9a-f]{64}$/
const encode = value => new TextEncoder().encode(JSON.stringify(value))
const valid = n => Number.isSafeInteger(n) && n>=0
function check(value) {
  if (!value) throw Error('Invalid file segment')
}
function ref(r) {
  check(r && typeof r.id==='string' && id.test(r.id) && valid(r.size) &&
    valid(r.level) && r.level<=12 && (r.level>0 || r.size<=maxChunk))
  return {id:r.id,size:r.size,level:r.level}
}

async function* chunks(source, size, signal) {
  let bytes = new Uint8Array(size), used=0
  for await (const part of source) {
    signal?.throwIfAborted()
    check(part instanceof Uint8Array)
    for(let offset=0;offset<part.length;) {
      const n=Math.min(size-used,part.length-offset)
      bytes.set(part.subarray(offset,offset+n),used)
      offset+=n
      used+=n
      if(used===size) {
        yield bytes
        used=0
        bytes=new Uint8Array(size)
      }
    }
  }
  if(used) yield bytes.subarray(0,used)
}

// Every node is a stand-alone native pack. Never send an unbounded source
// buffer to the codec. A retry of immutable put(id, bytes) must be harmless.
export async function writeSegments(source, put, {chunkBytes=256*1024,signal,graph}={}) {
  check(valid(chunkBytes) && chunkBytes>=1024 && chunkBytes<=maxChunk)
  const {digest,descriptor,pack}=graph ?? await import('../graph/pack.mjs')
  const levels = []
  async function store(level,bytes,size) {
    signal?.throwIfAborted()
    check(valid(size))
    const hash=digest(bytes)
    const file={kind:'file',format:level?'json':'bytes',label:level?'id.file-tree/v1':'id.file-slice/v1',
      hash,size:bytes.length,sources:[]}
    const body=pack({objects:new Map([[descriptor(file),file]]),blobs:new Map([[hash,bytes]])},true)
    const key=digest(body)
    await put(key,body)
    return {level,size,id:key}
  }
  function parent(children) {
    return store(children[0].level+1,encode(children),children.reduce((sum,r)=>sum+r.size,0))
  }
  async function add(item) {
    const rows=levels[item.level] ??= []
    rows.push(item)
    if (rows.length===fanout) await add(await parent(rows.splice(0)))
  }
  let seen=false
  for await(const bytes of chunks(source,chunkBytes,signal)){
    seen=true
    await add(await store(0,bytes,bytes.length))
  }
  if(!seen) await add(await store(0,new Uint8Array(),0))
  for(let i=0;i<levels.length;i++){
    const rows=levels[i]
    if(!rows.length)continue
    if(rows.length===1 && i===levels.length-1) {
      signal?.throwIfAborted()
      return ref(rows[0])
    }
    await add(await parent(rows.splice(0)))
  }
  throw Error('Missing file root')
}

// Reads are lazy. Breaking the loop stops subsequent storage requests.
export async function* readSegments(root,get,{start=0,end=root?.size,signal,graph}={}) {
  root=ref(root)
  check(valid(start)&&valid(end)&&start<=end&&end<=root.size)
  if(start===end && root.size>0) return
  const {digest,unpack}=graph ?? await import('../graph/pack.mjs')
  async function* visit(node,offset) {
    signal?.throwIfAborted()
    const body=await get(node.id)
    signal?.throwIfAborted()
    check(body instanceof Uint8Array && body.length <= (node.level?16384:maxChunk+4096) && digest(body)===node.id)
    const {objects,blobs}=unpack(body)
    check(objects.size===1 && blobs.size===1)
    const file=objects.values().next().value
    check(file.kind==='file' && file.sources.length===0)
    const bytes=blobs.get(file.hash)
    if(!node.level) {
      check(file.format==='bytes' && file.label==='id.file-slice/v1' && bytes.length===node.size)
      if(bytes.length) yield bytes.subarray(Math.max(0,start-offset),Math.min(bytes.length,end-offset))
      return
    }
    check(file.label==='id.file-tree/v1' && file.format==='json')
    const rows=JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(bytes))
    check(Array.isArray(rows)&&rows.length>0&&rows.length<=fanout)
    const children=rows.map(ref)
    let size=0
    for(const child of children) {
      check(child.level===node.level-1 && child.size>0)
      size+=child.size
    }
    check(valid(size)&&size===node.size)
    for(const child of children) {
      if(offset>=end)break
      if(offset+child.size>start) yield* visit(child,offset)
      offset+=child.size
    }
  }
  yield* visit(root,0)
}
