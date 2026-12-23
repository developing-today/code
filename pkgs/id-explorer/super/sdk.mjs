// Super games. Import only trusted game code. Network input must be bounded
// before parsing. Replay proves state consistency, never who played or when.
const enc=new TextEncoder()
const limit=16*1024*1024, maxFrames=32768
const check=(ok,reason)=>{if(!ok) throw Error(reason)}
const uint=n=>Number.isSafeInteger(n)&&n>=0
const key=n=>typeof n==='string'&&n.length>0&&n.length<=128
const POOL_IDS=new Set(['pool','super-backroom-pool','backroom-pool','super-pool','pool-table','backroom-pool-table','super-pool-table','super-backroom-pool-table'])
const POOL_IDS_FLAT=new Set([...POOL_IDS].map(id=>id.replace(/-/g,'')))
const POOL_FAST_STRIP_RE=/[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/g
const POOL_STRIP_RE=/[\p{M}\p{Cc}\p{Cf}\u00ad\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]+/gu
const POOL_SEP_RE=/[\s_./\\:\-+\p{Pd}\u2043\u2212\u3002\uff61]+/gu
const MAX_PERCENT_DECODE_ROUNDS=16
const stripPoolChars=v=>v.replace(POOL_FAST_STRIP_RE,'').replace(POOL_STRIP_RE,'')
function isExcludedPool(v) {
  if (typeof v!=='string') return false
  if (typeof v.isWellFormed==='function' && !v.isWellFormed()) return true
  let s=stripPoolChars(v)
  for (let i=0;i<MAX_PERCENT_DECODE_ROUNDS && s.includes('%');i++) {
    try {
      const d=decodeURIComponent(s)
      if (d===s) break
      s=stripPoolChars(d)
    } catch { break }
  }
  if (s.includes('%')) return true
  s=s.replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
  const norm=stripPoolChars(stripPoolChars(s.normalize('NFD')).normalize('NFKC')).trim().toLowerCase().replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
  return POOL_IDS.has(norm)||POOL_IDS_FLAT.has(norm.replace(/-/g,''))
}
function json(value) {
  let budget=500000
  function visit(v,depth) {
    check(depth<32&&--budget>0,'Too complex')
    if(v===null||typeof v==='boolean'||Number.isFinite(v))return v
    if(typeof v==='string'){check(v.length<=262144,'String too large');return v}
    if(Array.isArray(v)){
      check(v.length<=budget,'Array too large')
      return Array.from(v,x=>visit(x,depth+1))
    }
    check(v&&typeof v==='object'&&[Object.prototype,null].includes(Object.getPrototypeOf(v)),'Expected JSON data')
    const out=Object.create(null)
    for(const k of Object.keys(v).sort())out[k]=visit(v[k],depth+1)
    return out
  }
  return JSON.stringify(visit(value,0))
}
const copy=x=>JSON.parse(json(x))
const plain=x=>x&&typeof x==='object'&&!Array.isArray(x)
const clone=x=>JSON.parse(JSON.stringify(x))
function channel(current,report) {
  const listeners=new Set()
  function send(fn,frame) {
    try {fn(clone(frame))} catch(error) {listeners.delete(fn);report(error)}
  }
  return {
    watch(fn) {
      listeners.add(fn)
      send(fn,current())
      return ()=>listeners.delete(fn)
    },
    publish(frame) {for(const fn of [...listeners])send(fn,frame)},
    clear(){listeners.clear()}
  }
}

function header(game,id,seed,settings,started) {
  check(key(game.id)&&key(game.build)&&uint(game.version)&&game.version>0,'Invalid build')
  check(key(id)&&uint(seed)&&uint(started)&&plain(settings),'Invalid run')
  if(game.validSettings)check(game.validSettings(copy(settings))===true,'Invalid settings')
  return copy({protocol:1,game:game.id,build:game.build,version:game.version,id,seed,settings,started})
}

// The reducer receives a fresh copy, so rejected or throwing events never
// mutate the preceding checkpoint. Each frame contains all resume state.
function transition(game,head,prev,type,data,at,offline) {
  check(uint(at)&&at>=(prev?.at??0)&&typeof offline==='boolean','Invalid frame time or origin')
  const f={seq:prev?prev.seq+1:0,type,at,offline,data,
    round:prev?.round??0,tick:prev?.tick??0,rev:prev?.rev??0,
    seed:prev?.seed??head.seed,mode:prev?.mode??'playing',
    settings:prev?.settings??head.settings,input:prev?.input??{},state:prev?.state??null}
  check(prev?type!=='start'&&prev.mode!=='ended':type==='start','Invalid lifecycle')
  if(!['restart','settings','input'].includes(type))check(data===null,'Unexpected event data')
  switch(type) {
    case 'start':
      check(at===0,'Invalid start')
      f.state=game.init(f.seed,clone(f.settings))
      break
    case 'restart':
      check(uint(data),'Invalid seed')
      f.seed=data
      f.round++
      f.tick=0
      f.mode='playing'
      f.input={}
      f.state=game.init(data,clone(f.settings))
      break
    case 'settings':
      check(plain(data),'Invalid settings')
      if(game.validSettings)check(game.validSettings(clone(data))===true,'Invalid settings')
      f.rev++
      f.settings=data
      if(game.configure)f.state=game.configure(clone(f.state),clone(data))
      break
    case 'input':
      check(plain(data),'Invalid control')
      if(game.validInput)check(game.validInput(clone(data))===true,'Invalid control')
      f.input=data
      break
    case 'pause':
      check(f.mode==='playing','Already paused')
      f.mode='paused'
      break
    case 'resume':
      check(f.mode==='paused','Not paused')
      f.mode='playing'
      break
    case 'tick':
    case 'nextTick':
      check(f.mode===(type==='tick'?'playing':'paused'),'Wrong tick mode')
      check(!game.finished?.(clone(f.state)),'Game finished')
      f.state=game.step(clone(f.state),clone(f.input),clone(f.settings))
      f.tick++
      break
    case 'end': f.mode='ended';break
    default: throw Error('Unknown event')
  }
  return f
}

export function createRun(game,options={}) {
  const {id=globalThis.crypto.randomUUID(),seed=0,settings={},online=()=>false,clock=Date.now,onFrame,onError=console.error}=options
  const head=header(game,id,seed,settings,clock())
  const frames=[]
  const last=()=>frames.at(-1)
  const stream=channel(last,onError)
  let bytes=enc.encode(json(head)).length, busy=false
  function record(type,payload=null) {
    check(!busy,'Recursive update')
    check(frames.length<maxFrames,'Run frame limit')
    busy=true
    try {
      const at=last()?Math.max(last().at,clock()-head.started):0
      const next=transition(game,head,last(),type,copy(payload),at,online()!==true)
      const text=json(next), size=enc.encode(text).length
      check(size<=1024*1024&&bytes+size<=limit,'Run byte limit')
      const frame=JSON.parse(text)
      frames.push(frame)
      bytes+=size
      stream.publish(frame)
      return clone(frame.state)
    } finally {busy=false}
  }
  record('start')
  if(onFrame)stream.watch(onFrame)
  return {
    id,
    get state(){return clone(last().state)},
    get frame(){return clone(last())},
    get mode(){return last().mode},
    input:data=>record('input',data),
    settings:data=>record('settings',data),
    pause:()=>record('pause'),
    resume:()=>record('resume'),
    tick:()=>record('tick'),
    nextTick:()=>record('nextTick'),
    restart:(nextSeed=last().seed)=>record('restart',nextSeed),
    end:()=>record('end'),
    watch:stream.watch,
    export:()=>clone({head,frames})
  }
}

export function verifyRun(game,record) {
  let seq=0
  try {
    check(plain(record)&&Object.keys(record).sort().join(',')==='frames,head','Invalid record')
    const {head:h,frames}=record
    check(Array.isArray(frames)&&frames.length&&frames.length<=maxFrames,'Invalid frame count')
    const head=header(game,h.id,h.seed,h.settings,h.started)
    check(json(head)===json(h),'Build or metadata mismatch')
    let bytes=enc.encode(json(head)).length
    let prev=null, assisted=false, offline=false, adjusted=false
    for(const f of frames) {
      const actual=json(f),size=enc.encode(actual).length
      bytes+=size
      check(size<=1024*1024&&bytes<=limit,'Run byte limit')
      const expected=transition(game,head,prev,f.type,f.data,f.at,f.offline)
      check(json(expected)===actual,'Frame mismatch')
      prev=JSON.parse(actual)
      assisted ||= f.type==='nextTick'
      adjusted ||= f.type==='settings'||f.type==='restart'
      offline ||= f.offline
      seq++
    }
    const finished=prev.mode==='ended'&&game.finished?.(clone(prev.state))===true
    const score=game.score?game.score(clone(prev.state)):null
    check(score===null||Number.isFinite(score),'Invalid score')
    const poolExcluded=isExcludedPool(game.id)
    const candidate=!poolExcluded&&finished&&prev.tick>0&&score!==null&&!assisted&&!offline&&!adjusted&&game.ranked===true
    const out={ok:true,frames:seq,finished,score,offline,assisted,adjusted,candidate,eligible:false}
    if(poolExcluded)out.leaderboard={disabled:true,reason:'pool_has_no_score'}
    return out
  } catch(error) {
    return {ok:false,seq,error:error.message,candidate:false,eligible:false}
  }
}

// Use only at a trusted scoring boundary. The authority must bind the complete
// transcript to an admitted session, ruleset, server clock and single-use nonce.
export async function assessScore(game,record,authorize) {
  const checked=verifyRun(game,record)
  if(!checked.candidate||typeof authorize!=='function')return checked
  const eligible=await authorize(clone(record),checked.score)===true
  return {...checked,eligible}
}

export function replay(game,record,{onError=console.error}={}) {
  const checked=verifyRun(game,record)
  check(checked.ok,'Invalid replay at frame '+checked.seq+': '+checked.error)
  const frames=clone(record.frames)
  let cursor=0,timer=null,running=false,epoch=0
  const current=()=>frames[cursor]
  const stream=channel(current,onError)
  function pause(){clearTimeout(timer);running=false}
  function seek(index) {
    check(uint(index)&&index<frames.length,'Invalid replay position')
    pause()
    cursor=index
    stream.publish(current())
    return clone(current())
  }
  function schedule() {
    if(!running||cursor===frames.length-1)return pause()
    const delay=Math.max(0,Math.min(2147483647,epoch+frames[cursor+1].at-performance.now()))
    timer=setTimeout(()=>{
      while(running&&cursor+1<frames.length&&frames[cursor+1].at<=performance.now()-epoch){
        cursor++
        stream.publish(current())
      }
      if(running)schedule()
    },delay)
  }
  return {
    get frame(){return clone(current())},
    get playing(){return running},
    length:frames.length,
    watch:stream.watch,seek,pause,
    next:()=>seek(Math.min(cursor+1,frames.length-1)),
    play(){if(!running){epoch=performance.now()-current().at;running=true;schedule()}},
    close(){pause();stream.clear()}
  }
}

// Each archive instance is bound to exactly one owner. The caller decides
// whether to send a record. Construction and local play never upload anything.
export async function replayArchive() {
  const {owner,privatePage}=await import('./history.mjs')
  const id=await owner()
  if(id==='guest')return null
  return archiveStore(id,await import('../graph/pack.mjs'),privatePage)
}

export function archiveStore(owner,graph,transport) {
  check(/^u-[0-9a-f]{64}$/.test(owner),'Account required')
  const send=(command,body)=>transport(owner,command,body)
  const decode=bytes=>JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(bytes))
  const prefix=game=>{
    check(/^[a-z0-9_-]{1,24}$/.test(game.id),'Unsupported archive game ID')
    return 'super/r1/'+game.id+'/'
  }
  const part=(name,n)=>'super/c1/'+name.slice(9)+'/'+n
  const pack=(label,bytes)=>{
    const hash=graph.digest(bytes)
    const file={kind:'file',label,format:'json',hash,size:bytes.length,sources:[]}
    return graph.pack({objects:new Map([[graph.descriptor(file),file]]),blobs:new Map([[hash,bytes]])},true)
  }
  const write=async(name,bytes,base=null)=>{
    check(bytes.length<=512*1024,'Pack exceeds private page limit')
    const {item}=await send({op:'write',base,name},bytes)
    check(item?.name===name&&key(item.rev)&&!item.deleted,'No private save receipt')
    return item
  }
  const deletionSlot=game=>'super/d1/'+game.id+'/pending'
  const active=item=>item&&!item.deleted
  const isHead=(start,name)=>name.startsWith(start)&&/^\d{13}\/[a-f0-9]{20}$/.test(name.slice(start.length))
  async function* list(start,withTime=false) {
    let cursor=start
    for(let page=0;page<32;page++) {
      const result=await send({op:'list',cursor,...(withTime?{includeServerTime:true}:{})})
      for(const item of result.items)if(item.name.startsWith(start))
        yield withTime?{...item,serverTime:result.serverTime}:item
      if(!result.cursor?.startsWith(start))return
      check(result.cursor>cursor,'Repeated page')
      cursor=result.cursor
    }
    throw Error('Archive index requires compaction')
  }
  // List is exclusive and includes tombstones. A deleted name can only be
  // reused by presenting its tombstone revision, never by writing base:null.
  async function lookup(name){
    for await(const item of list(name.slice(0,-1)))if(item.name===name)return item
    return null
  }
  async function remove({name,rev}){
    check(key(rev),'Missing private revision')
    try {
      const receipt=await send({op:'remove',name,base:rev})
      check(receipt?.item?.name===name&&receipt.item.deleted===true,'Missing private deletion receipt')
    }
    catch(error){
      // Lost receipt. A different live revision must never be deleted.
      const current=await lookup(name)
      if(active(current))throw error
    }
  }
  async function children(name){
    const start=part(name,'')
    const pages=new Map()
    for await(const item of list(start)){
      const i=item.name.slice(start.length)
      if(/^(?:[0-9]|[1-8][0-9]|9[0-5])$/.test(i))pages.set(+i,item)
    }
    return pages
  }
  // Fixed-width JSON keeps abort quota-neutral, and lets list skip unrelated
  // packs without reading them. Keep only the digests, never all the bodies.
  const marker=(nonce,phase,ids)=>pack('super.replay-stage/v1',
    enc.encode(JSON.stringify({nonce,phase,ids}).padEnd(7168)))
  const markerSize=marker('0'.repeat(36),'stage',[]).length
  // The upload receipt lives at its final name. Only a compare-and-swap on
  // that exact revision can publish a replay or fence publication for cleanup.
  async function rollback(item,stage,inFlight){
    if(stage.phase==='stage')item=await write(item.name,marker(stage.nonce,'abort',stage.ids),item.rev)
    const rows=await children(item.name)
    const fence=pack('super.replay-fence/v1',enc.encode(JSON.stringify(stage.nonce)))
    for(const [i,page] of rows){
      if(!active(page))continue
      const body=await send({op:'read',name:page.name,rev:page.rev})
      const hash=graph.digest(body)
      check(hash==='content/raw-blake3-256.'+stage.ids[i]||hash===graph.digest(fence),'Conflicting replay segment')
      await remove(page)
    }
    // Timeout before the service committed a child. Move the missing slot
    // to a fresh revision so a delayed request cannot create a late orphan.
    if(inFlight!==undefined&&!active(rows.get(inFlight))){
      const slot=part(item.name,inFlight)
      await remove(await write(slot,fence,rows.get(inFlight)?.rev??null))
    }
    await remove(item)
  }
  async function recover(game){
    let count=0
    for await(const item of list(prefix(game),true)){
      if(!active(item)||!isHead(prefix(game),item.name)||item.size!==markerSize)continue
      const {stage}=await readHead(item)
      if(!stage)continue
      // A fast device must never collect another device's active upload.
      // Old services without a clock can still recover explicit aborts.
      if(stage.phase==='stage'&&(
        !Number.isSafeInteger(item.serverTime)||!Number.isSafeInteger(item.updated)||
        item.updated<0||item.serverTime-item.updated<=30*60*1000
      ))continue
      await rollback(item,stage)
      if(++count===4)break
    }
    return count
  }
  async function save(game,record) {
    const result=verifyRun(game,record)
    check(result.ok&&record.frames.at(-1).mode==='ended','Invalid or unfinished recording')
    const data=enc.encode(JSON.stringify(record))
    const stamp=9999999999999-record.head.started
    check(stamp>=0,'Invalid start time')
    const name=prefix(game)+String(stamp).padStart(13,'0')+'/'+graph.digest(data).slice(-20)
    const deletion=await lookup(deletionSlot(game))
    if(active(deletion)){
      const {deletion:target}=await readHead(deletion)
      check(target&&target.name!==name,'Finish deleting this backup first')
    }
    await recover(game)
    const old=await lookup(name)
    if(active(old)){
      const prior=await readHead(old)
      check(prior.parts,'Backup already in progress')
      return old
    }
    const base=old?.rev??null
    if(data.length<480*1024)return write(name,pack('super.replay/v1',data),base)
    const {writeSegments}=await import('./segments.mjs')
    const previous=await children(name)
    const nonce=crypto.randomUUID(),parts=[],ids=[]
    await writeSegments([data],id=>ids.push(id.slice(-64)),{graph})
    check(ids.length<=96,'Replay has too many parts')
    const deadline=performance.now()+25*60*1000
    let pending,inFlight
    try {
      pending=await write(name,marker(nonce,'stage',ids),base)
      const root=await writeSegments([data],async(id,bytes)=>{
        const n=parts.length,old=previous.get(n)
        check(performance.now()<deadline&&id.endsWith(ids[n]),'Backup expired or segment changed')
        // Uncommitted pages left by pre-journal clients may be reused only
        // if the bytes match. Do not overwrite another private revision.
        if(active(old)){
          const body=await send({op:'read',name:old.name,rev:old.rev})
          check(graph.digest(body)===id,'Conflicting replay segment')
          parts.push({id,rev:old.rev})
          return
        }
        // A sleeping tab must not resume after recovery has fenced it.
        check((await lookup(name))?.rev===pending.rev,'Staging receipt changed')
        inFlight=n
        const {rev}=await write(part(name,n),bytes,old?.rev??null)
        inFlight=undefined
        parts.push({id,rev})
      },{graph})
      return await write(name,pack('super.replay-parts/v1',enc.encode(JSON.stringify({root,parts}))),pending.rev)
    } catch(error){
      if(!pending)throw error
      // A lost publish acknowledgement is success, not authority to erase.
      const current=await lookup(name)
      if(active(current)&&current.rev===pending.rev){
        await rollback(current,{nonce,phase:'stage',ids},inFlight)
      } else if(active(current)){
        const head=await readHead(current)
        if(head.parts?.length===parts.length&&parts.every((p,i)=>head.parts[i].rev===p.rev&&head.parts[i].id===p.id))return current
      }
      throw error
    }
  }
  async function find(game) {
    const start=prefix(game)
    for await(const item of list(start)){
      if(!active(item)||!isHead(start,item.name))continue
      const head=await readHead(item)
      if(!head.stage){
        check(head.parts,'Unexpected replay head')
        return {item,head}
      }
    }
    return null
  }
  async function readHead({name,rev}) {
    const body=await send({op:'read',name,rev})
    check(body.length<=512*1024,'Invalid private page')
    const {objects,blobs}=graph.unpack(body)
    check(objects.size===1&&blobs.size===1,'Invalid replay manifest')
    const file=objects.values().next().value
    const bytes=blobs.get(file.hash)
    check(file.kind==='file'&&file.format==='json'&&bytes?.length===file.size&&graph.digest(bytes)===file.hash,'Bad replay file')
    if(file.label==='super.replay-delete/v1')return {deletion:decode(bytes)}
    if(file.label==='super.replay-stage/v1'){
      const stage=decode(bytes)
      check(['stage','abort'].includes(stage.phase)&&/^[0-9a-f-]{36}$/.test(stage.nonce)&&
        Array.isArray(stage.ids)&&stage.ids.length>0&&stage.ids.length<=96&&
        stage.ids.every(d=>/^[a-f0-9]{64}$/.test(d)),'Invalid staging receipt')
      return {stage}
    }
    if(file.label==='super.replay/v1')return {bytes,parts:[]}
    check(file.label==='super.replay-parts/v1','Unexpected replay file')
    const {root,parts}=decode(bytes)
    check(Array.isArray(parts)&&parts.length>0&&parts.length<=96&&
      parts.every(p=>key(p.rev)&&/^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(p.id))&&
      uint(root.size)&&root.size<=limit+65536&&uint(root.level)&&root.level<=2,'Invalid replay tree')
    return {root,parts}
  }
  async function latest(game) {
    const found=await find(game)
    if(!found)return null
    const {item,head:data}=found
    const deletion=await lookup(deletionSlot(game))
    if(active(deletion)){
      const {deletion:target}=await readHead(deletion)
      check(target&&target.name!==item.name,'Backup deletion pending. Retry Delete latest.')
    }
    let bytes=data.bytes
    if(!bytes) {
      const {readSegments}=await import('./segments.mjs')
      bytes=new Uint8Array(data.root.size)
      let offset=0,calls=0
      const get=id=>{
        const i=data.parts.findIndex(p=>p.id===id)
        check(i>=0&&++calls<=96,'Missing segment or excessive fanout')
        return send({op:'read',name:part(item.name,i),rev:data.parts[i].rev})
      }
      for await(const chunk of readSegments(data.root,get,{graph})) {
        bytes.set(chunk,offset)
        offset+=chunk.length
      }
      check(offset===bytes.length,'Truncated recording')
    }
    check(item.name.endsWith('/'+graph.digest(bytes).slice(-20)),'Recording digest mismatch')
    const record=decode(bytes)
    check(verifyRun(game,record).ok&&record.frames.at(-1).mode==='ended','Recording failed replay')
    return record
  }
  // A retry, including after a reload, must finish the pinned request before
  // looking for a different latest recording. Keep the original manifest
  // through all child removals. Both an absent child and a tombstone are done.
  async function removeLatest(game){
    const start=prefix(game),slot=deletionSlot(game)
    const previous=await lookup(slot)
    let intent=previous, target, head
    if(active(previous)){
      const {deletion}=await readHead(previous)
      check(deletion&&isHead(start,deletion.name)&&key(deletion.rev),'Invalid deletion intent')
      target=deletion
      const current=await lookup(target.name)
      if(!active(current)){
        try {await remove(intent)} catch { /* already gone, keep a surviving pin */ }
        return true
      }
      check(current.rev===target.rev,'Backup changed during deletion')
      head=await readHead(current)
    } else {
      const found=await find(game)
      if(!found)return false
      const {name,rev}=found.item
      target={name,rev}
      head=found.head
      intent=await write(slot,pack('super.replay-delete/v1',enc.encode(JSON.stringify(target))),previous?.rev??null)
    }
    check(Array.isArray(head.parts),'Invalid deletion target')
    if(head.parts.length){
      const rows=await children(target.name)
      for(const [i,p] of head.parts.entries()){
        const row=rows.get(i)
        if(!active(row))continue
        check(row.rev===p.rev,'Backup segment changed during deletion')
        await remove(row)
      }
    }
    await remove(target)
    // The content is confirmed gone. An uncertain acknowledgement of the
    // final bookkeeping write must never invite a second destructive retry.
    try {await remove(intent)} catch { /* a surviving pin resumes above */ }
    return true
  }
  return {owner,save,latest,removeLatest,recover}
}
