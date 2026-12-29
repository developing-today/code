import {verifyRun} from './sdk.mjs'

function computeKda(kills,deaths,assists=0) {
  if (
    typeof kills!=='number'||!Number.isFinite(kills)||kills<0||
    typeof deaths!=='number'||!Number.isFinite(deaths)||deaths<0||
    typeof assists!=='number'||!Number.isFinite(assists)||assists<0
  ) {
    throw new RangeError('kills, deaths, and assists must be non-negative finite numbers.')
  }
  const value=(kills+assists)/Math.max(1,deaths)
  return value===0?0:value
}

function formatMetricValue(value,metricSpec=null) {
  if (typeof value!=='number'||!Number.isFinite(value)) return '—'
  const unit=metricSpec?.unit??'points'
  const rawPrecision=Number.isInteger(metricSpec?.precision)?metricSpec.precision:0
  const precision=Math.max(0,Math.min(6,rawPrecision))
  if (unit==='ms') {
    const absMs=Math.max(0,Math.round(value))
    if (absMs>=60000) {
      const mins=Math.floor(absMs/60000)
      const secs=Math.floor((absMs%60000)/1000)
      const rem=absMs%1000
      return `${mins}:${String(secs).padStart(2,'0')}.${String(rem).padStart(3,'0')}`
    }
    return `${(absMs/1000).toFixed(3)}s`
  }
  if (unit==='pct') return `${value.toFixed(precision||1)}%`
  if (unit==='ratio') return `${(value*100).toFixed(1)}%`
  if (unit==='kda') return value.toFixed(precision||2)
  if (unit==='elo') return String(Math.round(value))
  if (unit==='frames') return `${Math.round(value)}f`
  if (unit==='moves') return `${Math.round(value)} moves`
  if (unit==='points') {
    return precision>0
      ? value.toLocaleString('en-US',{minimumFractionDigits:precision,maximumFractionDigits:precision})
      : Math.round(value).toLocaleString('en-US')
  }
  return precision>0?value.toFixed(precision):String(Math.round(value))
}

// api.local and api.save are scoped by the host's active Launchpad profile.
// Never use the transient room connection ID as a durable account identity.
const enabledKey='records.enabled.v1', dataKey='records.personal.v1'
const POOL_IDS=new Set(['pool','super-backroom-pool','backroom-pool','super-pool','pool-table','backroom-pool-table','super-pool-table','super-backroom-pool-table'])
const POOL_IDS_FLAT=new Set([...POOL_IDS].map(id=>id.replace(/-/g,'')))
const POOL_FAST_STRIP_RE=/[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/g
const POOL_STRIP_RE=/[\p{M}\p{Cc}\p{Cf}\u00ad\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]+/gu
const POOL_SEP_RE=/[\s_./\\:\-+\p{Pd}\u2043\u2212\u3002\uff61]+/gu
const MAX_PERCENT_DECODE_ROUNDS=16
const stripPoolChars=v=>v.replace(POOL_FAST_STRIP_RE,'').replace(POOL_STRIP_RE,'')
const PROTO_KEYS=new Set(['__proto__','constructor','prototype'])
const RESERVED_GAME_KEYS=new Set(['__proto__','constructor','prototype','tostring','valueof','hasownproperty'])
const INVALID_NAME_RE=/[\p{Cc}\p{Cs}\p{Cf}\p{Bidi_Control}\p{Zl}\p{Zp}\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]/u
const VERIFIED_TRUST_VALUES=new Set([
  'audited','verified',
  'verified_roc','verified_replay','verified_ram_watch','verified_host_abi',
])
const TRUST_VALUES=new Set([...VERIFIED_TRUST_VALUES,'self_reported','offline'])
const PORTRAIT_LIMITS=[36,16,12,12,8,8,10,16]
function decodePoolCandidate(v) {
  if (typeof v!=='string') return {text:'',residualPercent:false}
  let s=stripPoolChars(v)
  for (let i=0;i<MAX_PERCENT_DECODE_ROUNDS && s.includes('%');i++) {
    try {
      const d=decodeURIComponent(s)
      if (d===s) break
      s=stripPoolChars(d)
    } catch { break }
  }
  return {text:s,residualPercent:s.includes('%')}
}
function normPoolToken(v) {
  if (typeof v!=='string') return {norm:'',residualPercent:false}
  const {text,residualPercent}=decodePoolCandidate(v)
  const s=text.replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
  const norm=stripPoolChars(stripPoolChars(s.normalize('NFD')).normalize('NFKC')).trim().toLowerCase().replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
  return {norm,residualPercent}
}
export const isPoolGame=v=>{
  if (typeof v!=='string') return false
  if (typeof v.isWellFormed==='function' && !v.isWellFormed()) return true
  const {text,residualPercent}=decodePoolCandidate(v)
  if (residualPercent) return true
  const {norm}=normPoolToken(text)
  if (POOL_IDS.has(norm)||POOL_IDS_FLAT.has(norm.replace(/-/g,''))) return true
  const canonical=stripPoolChars(stripPoolChars(text.normalize('NFD')).normalize('NFKC'))
  if (/[/:\\]/.test(canonical)) {
    const parts=canonical.split(/[/:\\]+/).filter(Boolean)
    for (const seg of parts) {
      const segNorm=stripPoolChars(stripPoolChars(seg.normalize('NFD')).normalize('NFKC')).trim().toLowerCase().replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
      if (POOL_IDS.has(segNorm)||POOL_IDS_FLAT.has(segNorm.replace(/-/g,''))) return true
    }
    if (parts.length>=2) {
      const joined=stripPoolChars(stripPoolChars(parts.slice(1).join('-').normalize('NFD')).normalize('NFKC')).trim().toLowerCase().replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
      if (POOL_IDS.has(joined)||POOL_IDS_FLAT.has(joined.replace(/-/g,''))) return true
    }
  }
  return false
}
const validPortraitCode=v=>typeof v==='string' && /^p2:[0-9a-z]{8}$/.test(v) &&
  PORTRAIT_LIMITS.every((max,i)=>parseInt(v[i+3],36)<max)
function hasProtoKey(value,depth=0,seen=new WeakSet()) {
  if (!value||typeof value!=='object') return false
  if (depth>32||seen.has(value)) return true
  seen.add(value)
  for (const k of Object.getOwnPropertyNames(value)) {
    if (PROTO_KEYS.has(k)) return true
  }
  if (Array.isArray(value)) return value.some(item=>hasProtoKey(item,depth+1,seen))
  return Object.values(value).some(item=>hasProtoKey(item,depth+1,seen))
}
const gameId=v=>typeof v==='string' && /^[a-z0-9_-]{1,48}$/.test(v) &&
  !RESERVED_GAME_KEYS.has(v.toLowerCase()) && !isPoolGame(v)
const label=v=>typeof v==='string' && /^[a-zA-Z0-9 _./:-]{1,64}$/.test(v)
const positive=n=>Number.isSafeInteger(n)&&n>0
const safeScore=n=>Number.isSafeInteger(n)&&Math.abs(n)<1e12
const maxGroups=24,top=10
const compare=(a,b)=>b.score-a.score || b.ticks-a.ticks || a.started-b.started || a.id.localeCompare(b.id)
const tuple=r=>JSON.stringify([r.game,r.build,r.version,r.mode,r.hz,r.offline,r.assisted,r.adjusted])
const enabled=api=>api.local(enabledKey,true)!==false
// The host can catch a quota error and show a toast behind the open dialog.
// Read back the scoped data before reporting a successful save or clear.
function stored(api,key,data) {
  try {
    api.save(key,data)
    return JSON.stringify(api.local(key,null))===JSON.stringify(data)
  } catch { return false }
}

function localRow(r) {
  if (!gameId(r?.game)||!label(r.build)||!positive(r.version)||!label(r.mode)||!label(r.id)||
      !positive(r.ticks)||!positive(r.hz)||r.hz>1000||!safeScore(r.score)||
      !Number.isSafeInteger(r.started)||r.started<0||r.started>8640000000000000||
      ![r.offline,r.assisted,r.adjusted].every(v=>typeof v==='boolean')) return null
  const {game,build,version,mode,id,started,ticks,hz,score,offline,assisted,adjusted}=r
  return {game,build,version,mode,id,started,ticks,hz,score,offline,assisted,adjusted,trust:'personal'}
}

// One immutable summary per run also serves as the durable outbox. A lost
// receipt is safe to retry: private saves accept the same bytes and base.
// Pin both the local namespace and cloud owner at boot, never at retry time.
export function resultArchive({storage, prefix, owner, room='hotel', current, ready, page}) {
  const remote='super/results/v1/'+room+'/'
  const keyFor=row=>row.game+'/'+encodeURIComponent(row.id)
  let active=true, sending=null, timer, wait=5000, generation=0
  const listeners=new Set()
  const notify=()=>{ for(const fn of listeners) fn() }
  const valid=()=>active&&current()===owner
  function entries() {
    if(!valid())return []
    const all=[]
    for(let i=0;i<storage.length;i++){
      const key=storage.key(i)
      if(!key?.startsWith(prefix))continue
      try {
        const raw=storage.getItem(key), data=JSON.parse(raw), row=localRow(data?.row)
        if(row&&prefix+keyFor(row)===key)all.push({key,raw,row,pending:data.pending===true})
      } catch { /* Ignore corrupted rows, never submit unchecked fields. */ }
    }
    return all
  }
  function persist(key,row,pending) {
    const raw=JSON.stringify({row,pending,backedUp:Boolean(page)&&!pending})
    storage.setItem(key,raw)
    if(storage.getItem(key)!==raw)throw Error('Check device storage')
  }
  function retry(){
    if(!valid()||!page||timer)return
    timer=setTimeout(()=>{timer=null;void sync()},wait)
    wait=Math.min(120000,wait*2)
  }
  function sync(){
    if(!valid()||!page)return
    if(!ready()){if(entries().some(item=>item.pending))retry();return}
    if(sending)return sending
    const start=generation
    sending=Promise.resolve().then(async()=>{
      for(const {key,raw,row,pending} of entries()){
        if(!valid()||!ready()||generation!==start)return
        if(!pending||storage.getItem(key)!==raw)continue
        const name=remote+keyFor(row)
        const receipt=await page(owner,{op:'write',base:null,name},new TextEncoder().encode(JSON.stringify(row)))
        if(!valid()||generation!==start)return
        if(receipt?.item?.name!==name||!receipt.item.rev)throw Error('Missing private receipt')
        if(storage.getItem(key)===raw)persist(key,row,false)
      }
      wait=5000
    }).catch(retry).finally(()=>{
      sending=null
      if(valid()){
        notify()
        if(entries().some(item=>item.pending))retry()
      }
    })
    return sending
  }
  async function restore(){
    if(!valid()||!page||!ready())throw Error('Connect to restore private results.')
    const start=generation
    const check=()=>{if(!valid()||!ready()||generation!==start)throw Error('Restore interrupted.')}
    let cursor=remote, count=0
    do {
      check()
      const batch=await page(owner,{op:'list',cursor})
      check()
      for(const item of batch.items){
        if(!item.name.startsWith(remote))return count
        if(item.deleted||item.size>2048)continue
        const key=prefix+item.name.slice(remote.length)
        if(storage.getItem(key)!==null)continue
        const bytes=await page(owner,{op:'read',name:item.name,rev:item.rev})
        check()
        let row
        try { row=localRow(JSON.parse(new TextDecoder().decode(bytes))) } catch { continue }
        if(!row||remote+keyFor(row)!==item.name||storage.getItem(key)!==null)continue
        persist(key,row,false)
        count++
      }
      if(!batch.cursor||batch.cursor<=cursor)break
      cursor=batch.cursor
    }while(cursor.startsWith(remote))
    return count
  }
  return {
    sync,restore:page?restore:null,
    receipt(game,id){
      if(!valid())return null
      try{
        const item=JSON.parse(storage.getItem(prefix+keyFor({game,id})))
        if(!item||item.row?.game!==game||item.row?.id!==id)return null
        return item.pending?'pending':item.backedUp?'private':'local'
      }catch{return null}
    },
    rows:()=>entries().map(e=>e.row).sort((a,b)=>b.started-a.started),
    status(){
      const all=entries(), pending=all.filter(e=>e.pending).length
      return !page?'Cached locally. Sign in to sync rounds to Cloudflare.':
        pending?pending+' queued (pending Cloudflare sync). Retrying automatically.':'Synced to Cloudflare.'
    },
    watch(fn){listeners.add(fn);return ()=>listeners.delete(fn)},
    add(row){
      if(!valid())throw Error('Account changed')
      const key=prefix+keyFor(row)
      if(storage.getItem(key)!==null)return {ok:true,duplicate:true}
      persist(key,row,Boolean(page))
      void sync()
      return {ok:true,archived:true,trust:'personal'}
    },
    clear(){
      generation++
      for(const {key} of entries())storage.removeItem(key)
      notify()
      return entries().length===0
    },
    stop(){active=false;clearTimeout(timer);listeners.clear()},
  }
}

export function personal(api) {
  const rows=api.local(dataKey,[])
  const archive=api.results?.rows()??[]
  const groups=new Map()
  for (const raw of [...archive,...(Array.isArray(rows)?rows.slice(0,maxGroups*(top+1)):[])]) {
    const row=localRow(raw)
    if (!row)continue
    const id=tuple(row)
    if (!groups.has(id) && groups.size<maxGroups) groups.set(id,[])
    const list=groups.get(id)
    if (list && !list.some(v=>v.id===row.id)) list.push(row)
  }
  return [...groups.values()].map(best)
}
function best(rows) {
  const list=rows.sort(compare).slice(0,top)
  // When several rounds tie for duration, prefer the highest score.
  const longest=rows.reduce((a,b)=>a.ticks>=b.ticks?a:b)
  if (!list.includes(longest)) list.push(longest)
  return list
}

export function record(api,game,transcript) {
  try {
    if (isPoolGame(game?.id)) return {ok:false,disabled:true,reason:'pool_has_no_score'}
    if (!enabled(api)) return {ok:false,reason:'Recording paused'}
    if (!gameId(game?.id))return {ok:false,reason:'No board for this game'}
    const result=verifyRun(game,transcript)
    if (!result.ok || !result.finished || !safeScore(result.score))
      return {ok:false,reason:'A completed, replayable round is required'}
    const {head,frames}=transcript
    const last=frames.at(-1)
    const mode=(game.boardMode?.(last.settings) ?? last.settings.mode ?? 'standard')+(game.id==='lanterns' && last.state?.seed===1?' mirror':'')
    const hz=game.tickHz ?? (game.id==='rally'?60:last.settings.hz)
    const row=localRow({game:game.id,build:game.build,version:game.version,
      id:head.id,started:head.started,ticks:last.tick,hz,mode,score:result.score,
      offline:result.offline,assisted:result.assisted,adjusted:result.adjusted})
    if(!row)return {ok:false,reason:'Game needs a supported clock and mode'}
    if(api.results)return api.results.add(row)
    const groups=personal(api)
    const same=groups.find(g=>tuple(g[0])===tuple(row))??[]
    if (same.some(r=>r.id===row.id)) return {ok:true,duplicate:true}
    const updated=best([row,...same])
    const remaining=groups.filter(g=>g!==same).slice(0,maxGroups-1)
    if (!stored(api,dataKey,[...updated,...remaining.flat()]))
      return {ok:false,reason:'Could not save this result. Check device storage.'}
    return {ok:true,retained:updated.includes(row),trust:'personal'}
  } catch {
    return {ok:false,reason:'Could not store this result'}
  }
}

// A host can supply one pinned read-only board. Sign exact UTF-8 bytes rather
// than a re-encoded JSON object. The body contains no trusted key or URL.
const reject=()=>{throw Error('Official results could not be verified')}
export async function signedStandings(source,envelope,now=Date.now()) {
  if (!source||typeof source!=='object')reject()
  const {key,game,build,mode,season}=source
  const body=envelope?.body, signature=envelope?.signature
  if (key?.type!=='public'||key.algorithm?.name!=='Ed25519'||!gameId(game)||
      ![build,mode,season].every(label)||typeof body!=='string'||
      !(signature instanceof Uint8Array)||signature.length!==64)reject()
  const enc=new TextEncoder()
  if (enc.encode(body).byteLength>65536)reject()
  const bytes=enc.encode('super-board/v1\n'+body)
  if (!await crypto.subtle.verify('Ed25519',key,signature,bytes))reject()
  const b=JSON.parse(body)
  if (!b||typeof b!=='object'||Array.isArray(b)||hasProtoKey(b))reject()
  if (b.game!==game||b.build!==build||b.mode!==mode||b.season!==season||
      !positive(b.issued)||!positive(b.expires)||b.issued>now||b.expires<=now||
      b.expires-b.issued>300000||!Array.isArray(b.rows)||b.rows.length>100)reject()
  const rawDir=b.direction??b.sortDirection
  if (rawDir!==undefined && rawDir!=='asc' && rawDir!=='desc') reject()
  const direction=rawDir==='asc'?'asc':'desc'
  if (b.metric!==undefined && !label(b.metric)) reject()
  const metric=b.metric??null
  const seen=new Set()
  let prev=direction==='asc'?-Infinity:Infinity,place=0
  const rows=b.rows.map((r,i)=>{
    const outOfOrder=direction==='asc' ? r.score<prev : r.score>prev
    if (!r||typeof r!=='object'||!label(r.id)||seen.has(r.id)||!safeScore(r.score)||Object.is(r.score,-0)||outOfOrder||
        typeof r.name!=='string'||r.name.length>40||!r.name.trim()||
        INVALID_NAME_RE.test(r.name))reject()
    if (Object.hasOwn(r,'avatarP2') && !validPortraitCode(r.avatarP2))reject()
    if (Object.hasOwn(r,'trust') && !TRUST_VALUES.has(r.trust))reject()
    if (Object.hasOwn(r,'verificationTier') && !TRUST_VALUES.has(r.verificationTier))reject()
    if (Object.hasOwn(r,'nextTickAssisted') && typeof r.nextTickAssisted!=='boolean')reject()
    if ((VERIFIED_TRUST_VALUES.has(r.trust)||VERIFIED_TRUST_VALUES.has(r.verificationTier)) && r.nextTickAssisted===true)reject()
    seen.add(r.id)
    if (r.score!==prev)place=i+1
    prev=r.score
    const out={place,id:r.id,name:r.name,score:r.score}
    if (Object.hasOwn(r,'avatarP2')) out.avatarP2=r.avatarP2
    if (Object.hasOwn(r,'trust')) out.trust=r.trust
    if (Object.hasOwn(r,'verificationTier')) out.verificationTier=r.verificationTier
    if (Object.hasOwn(r,'nextTickAssisted')) out.nextTickAssisted=r.nextTickAssisted
    if (Object.hasOwn(r,'metrics') && r.metrics && typeof r.metrics==='object' && !Array.isArray(r.metrics)) {
      const cleanMetrics={}
      for (const [k,v] of Object.entries(r.metrics)) {
        if (typeof v==='number' && Number.isFinite(v)) cleanMetrics[k]=v
        else if (typeof v==='string' && v.length<=64) cleanMetrics[k]=v
      }
      if (typeof cleanMetrics.kills==='number' && cleanMetrics.kills>=0 &&
          typeof cleanMetrics.deaths==='number' && cleanMetrics.deaths>=0) {
        const assists=typeof cleanMetrics.assists==='number' && cleanMetrics.assists>=0 ? cleanMetrics.assists : 0
        const kda=Math.round(computeKda(cleanMetrics.kills,cleanMetrics.deaths,assists)*100)/100
        cleanMetrics.kda=kda
        out.kda=kda
      }
      out.metrics=cleanMetrics
    }
    return out
  })
  return {game,build,mode,season,direction,...(metric?{metric}:{}),rows,expires:b.expires}
}

const MAX_BOARD_BODY_BYTES=65536
const MAX_BOARD_ENVELOPE_BYTES=MAX_BOARD_BODY_BYTES+16384
const BOARD_SIG_B64_RE=/^[A-Za-z0-9+/]{86}==$/
const BOARD_SIG_B64URL_RE=/^[A-Za-z0-9_-]{86}(?:==)?$/

async function cancelBody(response) {
  try { await response?.body?.cancel?.() } catch {}
}

function decodeBoardSignature(raw) {
  if (typeof raw!=='string') throw Error('Invalid board signature')
  let std
  if (BOARD_SIG_B64_RE.test(raw)) {
    std=raw
  } else if (BOARD_SIG_B64URL_RE.test(raw)) {
    const core=raw.endsWith('==')?raw.slice(0,-2):raw
    std=core.replaceAll('-','+').replaceAll('_','/')+'=='
  } else {
    throw Error('Invalid board signature')
  }
  const bin=atob(std)
  if (bin.length!==64||btoa(bin)!==std) throw Error('Invalid board signature')
  const out=new Uint8Array(64)
  for (let i=0;i<64;i++) out[i]=bin.charCodeAt(i)
  return out
}

async function readCappedBytes(response,maxBytes,abortSignal) {
  const rawLen=response.headers?.get?.('content-length')
  if (rawLen!=null&&rawLen!=='') {
    const trimmed=rawLen.trim()
    if (!/^\d+$/.test(trimmed)||Number(trimmed)>maxBytes) {
      await cancelBody(response)
      throw Error('Board response too large')
    }
  }
  if (response.body&&typeof response.body.getReader==='function') {
    const reader=response.body.getReader()
    const chunks=[]
    let total=0
    try {
      while (true) {
        if (abortSignal?.aborted) {
          await reader.cancel().catch(()=>{})
          throw abortSignal.reason??Error('Board request aborted')
        }
        const {done,value}=await reader.read()
        if (done) break
        const chunk=value instanceof Uint8Array?value:new Uint8Array(value)
        total+=chunk.byteLength
        if (total>maxBytes) {
          await reader.cancel().catch(()=>{})
          throw Error('Board response too large')
        }
        chunks.push(chunk)
      }
    } finally {
      reader.releaseLock?.()
    }
    const merged=new Uint8Array(total)
    let offset=0
    for (const chunk of chunks) {
      merged.set(chunk,offset)
      offset+=chunk.byteLength
    }
    return merged
  }
  const buf=new Uint8Array(await response.arrayBuffer())
  if (buf.byteLength>maxBytes) throw Error('Board response too large')
  return buf
}

function validateBoardUrl(raw,origin=globalThis.location?.origin) {
  if (typeof raw!=='string'||!raw||raw!==raw.trim()||raw.length>2048||/[\u0000-\u001f\u007f\\]/.test(raw))
    throw Error('Invalid board source URL')
  if (typeof origin!=='string'||!origin)
    throw Error('Invalid board source origin')
  let base
  try { base=new URL(origin) } catch { throw Error('Invalid board source origin') }
  if (base.protocol!=='https:'||base.origin==='null')
    throw Error('Board source requires an HTTPS origin')
  let parsed
  try { parsed=new URL(raw,base.origin) } catch { throw Error('Invalid board source URL') }
  if (parsed.protocol!=='https:'||parsed.origin!==base.origin||parsed.username||parsed.password||parsed.hash)
    throw Error('Board source URL must be same-origin HTTPS')
  return parsed.href
}

// Construct a validated, host-pinned read-only boardSource for signedStandings.
// Never accept keys or URLs from cabinet payloads, query strings, or local storage.
export function createBoardSource(config,{fetchImpl=globalThis.fetch,origin=globalThis.location?.origin,subtle=globalThis.crypto?.subtle}={}) {
  if (!config||typeof config!=='object'||Array.isArray(config)||hasProtoKey(config))
    throw Error('Invalid board source configuration')
  const {game,build,mode,season,key,url}=config
  if (isPoolGame(game)) throw Error('Pool has no score or leaderboard')
  if (!gameId(game)||![build,mode,season].every(label))
    throw Error('Invalid board source metadata')
  if (key?.type!=='public'||key.algorithm?.name!=='Ed25519'||
      (typeof CryptoKey==='function'&&!(key instanceof CryptoKey))||
      !Array.isArray(key.usages)||!key.usages.includes('verify'))
    throw Error('Invalid board source key')
  if (typeof fetchImpl!=='function') throw Error('Invalid board source fetch')
  if (typeof subtle?.verify!=='function') throw Error('Board signature verification unavailable')
  const href=validateBoardUrl(url,origin)
  const doFetch=fetchImpl===globalThis.fetch?fetchImpl.bind(globalThis):fetchImpl
  const enc=new TextEncoder()
  const load=async abortSignal=>{
    if (abortSignal!==undefined&&(typeof AbortSignal!=='function'||!(abortSignal instanceof AbortSignal)))
      throw Error('Invalid abort signal')
    if (abortSignal?.aborted) throw abortSignal.reason??Error('Board request aborted')
    const response=await doFetch(href,{
      method:'GET',
      credentials:'omit',
      cache:'no-store',
      redirect:'error',
      referrerPolicy:'no-referrer',
      signal:abortSignal,
      headers:{accept:'application/json'},
    })
    if (!response||response.status!==200||response.redirected||(response.url&&response.url!==href)) {
      await cancelBody(response)
      throw Error('Official results unavailable')
    }
    const headerSig=response.headers?.get?.('x-board-signature')
    const hasHeaderSig=response.headers?.has?.('x-board-signature')===true||(headerSig!=null&&headerSig!=='')
    if (hasHeaderSig) {
      let signature
      try { signature=decodeBoardSignature(headerSig) }
      catch (err) { await cancelBody(response); throw err }
      const bytes=await readCappedBytes(response,MAX_BOARD_BODY_BYTES,abortSignal)
      const body=new TextDecoder('utf-8',{fatal:true}).decode(bytes)
      return {body,signature}
    }
    const ct=(response.headers?.get?.('content-type')??'').split(';')[0].trim().toLowerCase()
    if (ct!=='application/json') {
      await cancelBody(response)
      throw Error('Unexpected board response content type')
    }
    const bytes=await readCappedBytes(response,MAX_BOARD_ENVELOPE_BYTES,abortSignal)
    const text=new TextDecoder('utf-8',{fatal:true}).decode(bytes)
    const parsed=JSON.parse(text)
    if (!parsed||typeof parsed!=='object'||Array.isArray(parsed)||
        Object.getPrototypeOf(parsed)!==Object.prototype||hasProtoKey(parsed))
      throw Error('Invalid board envelope')
    const keys=Object.keys(parsed)
    if (keys.length!==2||!Object.hasOwn(parsed,'body')||!Object.hasOwn(parsed,'signature')||
        typeof parsed.body!=='string'||enc.encode(parsed.body).byteLength>MAX_BOARD_BODY_BYTES)
      throw Error('Invalid board envelope')
    return {body:parsed.body,signature:decodeBoardSignature(parsed.signature)}
  }
  return Object.freeze({game,build,mode,season,key,url:href,load})
}

export function resolveBoardSource(gameIdValue,registry=globalThis.__SUPER_BOARD_SOURCES__,opts={}) {
  if (!registry||typeof registry!=='object'||Array.isArray(registry)) return undefined
  if (!gameId(gameIdValue)) return undefined
  if (!Object.hasOwn(registry,gameIdValue)) return undefined
  const entry=registry[gameIdValue]
  if (!entry||typeof entry!=='object'||Array.isArray(entry)||entry.game!==gameIdValue) return undefined
  try { return createBoardSource(entry,opts) }
  catch { return undefined }
}


const title=s=>s[0].toUpperCase()+s.slice(1)
const duration=r=>(r.ticks/r.hz).toFixed(2)+' s'
export function boards(api,game,transcript) {
  const panel=api.panel('Personal records')
  const add=(parent,tag,text='')=>{
    const el=document.createElement(tag)
    el.textContent=text
    parent.append(el)
    return el
  }
  function button(label,fn){
    const el=add(panel,'button',label)
    el.onclick=fn
    return el
  }
  add(panel,'style',`
    .br-records{display:flex;gap:8px;flex-wrap:wrap}
    .br-records button{margin:0;min-height:44px}
    .br-records .br-back{color:var(--mint,#7bf6d1)}
    .br-records .br-enable{background:#8be8cb;color:#151b27}
    .br-records .br-confirm{border-color:#f29277;color:#ffc3a4}
    .br-results summary{min-height:44px;cursor:pointer;padding:8px 0}
    .br-results table{border-collapse:collapse;table-layout:fixed}
    .br-results th,.br-results td{padding:8px 3px;border-bottom:1px solid #382f50}
    .br-results th:last-child,.br-results td:last-child{text-align:right}
    .br-results th:first-child,.br-results td:first-child{width:17%}
    .br-results tbody tr:first-child{color:#ffcc7e}
    @media(max-width:480px){
      .br-records button{flex:1 1 auto;font-size:14px;padding:8px 10px}
      .br-results table{font-size:13px}
    }
  `)
  const controls=add(panel,'div')
  controls.className='br-records'
  const poolGame=isPoolGame(game?.id)
  const info=add(panel,'p',poolGame?'Pool has no score or leaderboard.':enabled(api)?'Completed rounds save automatically. Only your best scores are ranked here.':'Recording paused.')
  info.setAttribute('role','status')
  if (['rally','lanterns'].includes(game?.id) && api.launch) {
    const back=add(controls,'button',game.id==='rally'?'← Rally':'← Lanterns')
    back.className='br-back'
    back.onclick=()=>api.launch(game)
  }
  if(!poolGame&&api.results){
    const backup=add(panel,'small')
    const update=()=>{backup.textContent=api.results.status()}
    update()
    api.onClose?.(api.results.watch(update))
  }
  if(api.results?.restore&&!poolGame){
    const restore=button('Restore private results',async()=>{
      restore.disabled=true
      try {
        const count=await api.results.restore()
        info.textContent=count?'Restored '+count+' private results.':'No missing results.'
      } catch { info.textContent='Restore interrupted. Check your connection and storage, then retry.' }
      finally { restore.disabled=false;render() }
    })
  }
  const toggle=button('',()=>{
    const wanted=!enabled(api)
    info.textContent=stored(api,enabledKey,wanted) ?
      (wanted ? 'Completed rounds save automatically.' : 'Saving paused. Existing records are unchanged.') :
      'Could not change recording preferences. Check device storage.'
    render()
  })
  const save=button('Add last round',()=>{
    const result=record(api,game,transcript)
    info.textContent=result.ok ?
      (result.duplicate?'Already recorded':result.retained||result.archived?'Personal result saved':'Outside your best results') : result.reason
    render()
  })
  const clear=button('Clear records',()=>{
    if(clear.textContent==='Clear records'){
      clear.textContent='Confirm clear'
      clear.className='br-confirm'
      cancel.hidden=false
      info.textContent='Clear local score cache and pending uploads? Existing Cloudflare records and replays will remain.'
      return
    }
    try {
      info.textContent=stored(api,dataKey,[]) && (!api.results||api.results.clear()) ?
        'Local score cache cleared. Cloud records and replays are unchanged.' : 'Could not clear personal scores.'
    } catch { info.textContent='Could not clear personal scores.' }
    render()
  })
  const cancel=button('Cancel',()=>{
    info.textContent='Personal records kept.'
    render()
  })
  controls.append(toggle,save,clear,cancel)
  const list=add(panel,'div')
  list.className='br-results'
  function render(){
    const groups=personal(api)
    cancel.hidden=true
    clear.className=''
    clear.textContent='Clear records'
    toggle.textContent=enabled(api)?'Pause recording':'Resume recording'
    toggle.className=enabled(api)?'':'br-enable'
    const recorded=row=>row.id===transcript?.head?.id&&row.game===game?.id
    save.hidden=Boolean(poolGame||!game||!transcript||!enabled(api)||groups.some(g=>g.some(recorded))||api.results?.rows().some(recorded))
    clear.hidden=!groups.length
    list.replaceChildren()
    if(!groups.length)add(list,'p',enabled(api)?'Finish a round to set your first personal best.':'Recording is paused.')
    const rounds=api.results?.rows()??[]
    if(rounds.length){
      const all=add(list,'details')
      add(all,'summary','All rounds · '+rounds.length)
      const more=add(all,'button','Show more')
      let index=0
      const next=()=>{
        for(const row of rounds.slice(index,index+25)){
          const line=add(all,'p',title(row.game)+' · '+row.mode+' · '+row.score+' pts · '+new Date(row.started).toLocaleString())
          if(row.offline)line.textContent+=' · Offline *'
        }
        index+=25
        more.hidden=index>=rounds.length
        all.append(more)
      }
      more.onclick=next
      next()
    }
    for(const group of groups){
      const r=group[0]
      const box=add(list,'details')
      box.open=group===groups[0]
      box.style.cssText='padding:12px;margin:12px 0;background:#16112a;border-radius:14px'
      const summary=add(box,'summary',title(r.game)+' · '+title(r.mode)+' · '+r.score+' pts'+(r.offline?' *':'')+(r.assisted?' · Single-step':''))
      summary.style.cssText='color:#7bf6d1;font-weight:bold;cursor:pointer'
      const badges=['Personal',r.offline?'Offline *':'Self-reported',r.assisted?'Single-step':'Continuous']
      if(r.adjusted)badges.push('Changed settings or restarted')
      add(box,'small',badges.join(' · ')+' · Build '+r.build)
      const longest=group.reduce((a,b)=>a.ticks>=b.ticks?a:b)
      add(box,'p','Longest run '+duration(longest)+' · '+longest.score+' pts')
      const table=add(box,'table')
      table.style.cssText='width:100%;font-variant-numeric:tabular-nums;text-align:left'
      const head=add(add(table,'thead'),'tr')
      for(const name of ['Rank','Points','Played','Date'])add(head,'th',name).scope='col'
      const body=add(table,'tbody')
      let place=0
      for(const [idx,row] of group.slice(0,top).entries()){
        const tr=add(body,'tr')
        if (group[idx-1]?.score!==row.score) place=idx+1
        add(tr,'td',String(place))
        add(tr,'td',String(row.score))
        add(tr,'td',duration(row))
        add(tr,'td',new Date(row.started).toLocaleDateString())
      }
    }
  }
  render()
  const source=api.boardSource
  if(poolGame||!source||isPoolGame(source.game)||(game?.id&&source.game!==game.id))return
  const official=add(panel,'section')
  const abort=new AbortController()
  let timer
  api.onClose(()=>{abort.abort();clearTimeout(timer)})
  button('View official scores',async()=>{
    official.textContent='Checking signatures…'
    try {
      const data=await signedStandings(source,await source.load(abort.signal))
      if(abort.signal.aborted || data.expires<=Date.now())return
      clearTimeout(timer)
      official.replaceChildren()
      add(official,'h3','Official · '+data.game+' · '+data.mode+' · '+data.season)
      const unitForMetric=m=>m==='timeMs'||m==='bestLapMs'?'ms':m==='kda'?'kda':m==='elo'?'elo':m==='completionPct'?'pct':m==='winRate'?'ratio':m==='moves'?'moves':'points'
      const fmtScore=row=>data.metric?formatMetricValue(row.score,{unit:unitForMetric(data.metric)}):String(row.score)
      for(const row of data.rows){
        const parts=[row.place+'. '+row.name+' · '+fmtScore(row)]
        const m=row.metrics
        if(m&&typeof m.kills==='number'&&Number.isFinite(m.kills)&&m.kills>=0&&typeof m.deaths==='number'&&Number.isFinite(m.deaths)&&m.deaths>=0&&(m.assists===undefined||(typeof m.assists==='number'&&Number.isFinite(m.assists)&&m.assists>=0))){
          const a=typeof m.assists==='number'?m.assists:0
          const kdaVal=typeof row.kda==='number'&&Number.isFinite(row.kda)&&row.kda>=0?row.kda:Math.round(computeKda(m.kills,m.deaths,a)*100)/100
          parts.push(`${m.kills}/${m.deaths}/${a} · KDA ${kdaVal.toFixed(2)}`)
        }
        const tierVal=row.verificationTier||row.trust
        if(tierVal)parts.push(tierVal==='offline'?'offline *':tierVal)
        if(row.nextTickAssisted===true)parts.push('step-assisted')
        const line=add(official,'p',parts.join(' · '))
        if(row.avatarP2)line.dataset.avatarP2=row.avatarP2
      }
      if(!data.rows.length)add(official,'p','No results yet.')
      timer=setTimeout(()=>{official.textContent='Results expired. Refresh to check again.'},data.expires-Date.now())
    } catch {
      if(!abort.signal.aborted)official.textContent='Official results unavailable.'
    }
  })
}
