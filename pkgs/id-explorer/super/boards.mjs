import {verifyRun} from './sdk.mjs'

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
const TRUST_VALUES=new Set(['audited','verified','self_reported','offline'])
const PORTRAIT_LIMITS=[36,16,12,12,8,8,10,16]
function normPoolToken(v) {
  if (typeof v!=='string') return {norm:'',residualPercent:false}
  let s=stripPoolChars(v)
  for (let i=0;i<MAX_PERCENT_DECODE_ROUNDS && s.includes('%');i++) {
    try {
      const d=decodeURIComponent(s)
      if (d===s) break
      s=stripPoolChars(d)
    } catch { break }
  }
  const residualPercent=s.includes('%')
  s=s.replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
  const norm=stripPoolChars(stripPoolChars(s.normalize('NFD')).normalize('NFKC')).trim().toLowerCase().replace(POOL_SEP_RE,'-').replace(/^-+|-+$/g,'')
  return {norm,residualPercent}
}
export const isPoolGame=v=>{
  if (typeof v!=='string') return false
  if (typeof v.isWellFormed==='function' && !v.isWellFormed()) return true
  const {norm,residualPercent}=normPoolToken(v)
  if (residualPercent) return true
  return POOL_IDS.has(norm)||POOL_IDS_FLAT.has(norm.replace(/-/g,''))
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
const enabled=api=>api.local(enabledKey,false)===true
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

export function personal(api) {
  const rows=api.local(dataKey,[])
  if (!Array.isArray(rows)) return []
  const groups=new Map()
  for (const raw of rows.slice(0,maxGroups*(top+1))) {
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
  const longest=rows.reduce((a,b)=>a.ticks>=b.ticks?a:b)
  const list=rows.sort(compare).slice(0,top)
  if (!list.includes(longest)) list.push(longest)
  return list
}

export function record(api,game,transcript) {
  try {
    if (isPoolGame(game?.id)) return {ok:false,disabled:true,reason:'pool_has_no_score'}
    if (!enabled(api)) return {ok:false,reason:'Opt in to save personal records'}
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
  const seen=new Set()
  let prev=Infinity,place=0
  const rows=b.rows.map((r,i)=>{
    if (!r||typeof r!=='object'||!label(r.id)||seen.has(r.id)||!safeScore(r.score)||Object.is(r.score,-0)||r.score>prev||
        typeof r.name!=='string'||r.name.length>40||!r.name.trim()||
        INVALID_NAME_RE.test(r.name))reject()
    if (Object.hasOwn(r,'avatarP2') && !validPortraitCode(r.avatarP2))reject()
    if (Object.hasOwn(r,'trust') && !TRUST_VALUES.has(r.trust))reject()
    if (Object.hasOwn(r,'nextTickAssisted') && typeof r.nextTickAssisted!=='boolean')reject()
    if ((r.trust==='verified'||r.trust==='audited') && r.nextTickAssisted===true)reject()
    seen.add(r.id)
    if (r.score!==prev)place=i+1
    prev=r.score
    const out={place,id:r.id,name:r.name,score:r.score}
    if (Object.hasOwn(r,'avatarP2')) out.avatarP2=r.avatarP2
    if (Object.hasOwn(r,'trust')) out.trust=r.trust
    if (Object.hasOwn(r,'nextTickAssisted')) out.nextTickAssisted=r.nextTickAssisted
    return out
  })
  return {game,build,mode,season,rows,expires:b.expires}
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
  const info=add(panel,'p',poolGame?'Pool has no score or leaderboard.':'Only completed rounds count. Times use the game clock.')
  info.setAttribute('role','status')
  if (['rally','lanterns'].includes(game?.id) && api.launch) {
    const back=add(controls,'button',game.id==='rally'?'← Rally':'← Lanterns')
    back.className='br-back'
    back.onclick=()=>api.launch(game)
  }
  const toggle=button('',()=>{
    const wanted=!enabled(api)
    info.textContent=stored(api,enabledKey,wanted) ?
      (wanted ? 'Future results will be saved on this device.' : 'Saving paused. Existing records are unchanged.') :
      'Could not change recording preferences. Check device storage.'
    render()
  })
  const save=button('Add last round',()=>{
    const result=record(api,game,transcript)
    info.textContent=result.ok ?
      (result.duplicate?'Already recorded':result.retained?'Personal result saved':'Outside your best results') : result.reason
    render()
  })
  const clear=button('Clear records',()=>{
    if(clear.textContent==='Clear records'){
      clear.textContent='Confirm clear'
      clear.className='br-confirm'
      cancel.hidden=false
      info.textContent='Clear all personal scores on this device? Replays will remain.'
      return
    }
    info.textContent=stored(api,dataKey,[]) ? 'Personal scores cleared. Replays are unchanged.' : 'Could not clear personal scores.'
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
    toggle.textContent=enabled(api)?'Pause recording':'Save future results'
    toggle.className=enabled(api)?'':'br-enable'
    save.hidden=poolGame||!game||!transcript||!enabled(api)
    clear.hidden=!groups.length
    list.replaceChildren()
    if(!groups.length)add(list,'p',enabled(api)?'Finish a round to set your first personal best.':'Turn on saving to keep your best scores on this device.')
    for(const group of groups){
      const r=group[0]
      const box=add(list,'details')
      box.open=list.children.length===1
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
      for(const row of data.rows){
        const parts=[row.place+'. '+row.name+' · '+row.score]
        if(row.trust)parts.push(row.trust==='offline'?'offline *':row.trust)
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
