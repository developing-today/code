import {verifyRun} from './sdk.mjs'

// api.local and api.save are scoped by the host's active Launchpad profile.
// Never use the transient room connection ID as a durable account identity.
const enabledKey='records.enabled.v1', dataKey='records.personal.v1'
const gameId=v=>typeof v==='string' && /^[a-z0-9_-]{1,48}$/.test(v) && v!=='pool'
const label=v=>typeof v==='string' && /^[a-zA-Z0-9 _./:-]{1,64}$/.test(v)
const positive=n=>Number.isSafeInteger(n)&&n>0
const safeScore=n=>Number.isSafeInteger(n)&&Math.abs(n)<1e12
const maxGroups=24,top=10
const compare=(a,b)=>b.score-a.score || b.ticks-a.ticks || a.started-b.started || a.id.localeCompare(b.id)
const tuple=r=>JSON.stringify([r.game,r.build,r.version,r.mode,r.hz,r.offline,r.assisted,r.adjusted])
const enabled=api=>api.local(enabledKey,false)===true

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
    if (!enabled(api)) return {ok:false,reason:'Opt in to save personal records'}
    if (!gameId(game?.id))return {ok:false,reason:'No board for this game'}
    const result=verifyRun(game,transcript)
    if (!result.ok || !result.finished || !safeScore(result.score))
      return {ok:false,reason:'A completed, replayable round is required'}
    const {head,frames}=transcript
    const last=frames.at(-1)
    const mode=game.boardMode?.(last.settings) ?? last.settings.mode ?? 'standard'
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
    api.save(dataKey,[...updated,...remaining.flat()])
    return {ok:true,retained:updated.includes(row),trust:'personal'}
  } catch {
    return {ok:false,reason:'Could not store this result'}
  }
}

// A host can supply one pinned read-only board. Sign exact UTF-8 bytes rather
// than a re-encoded JSON object. The body contains no trusted key or URL.
const reject=()=>{throw Error('Official results could not be verified')}
export async function signedStandings(source,envelope,now=Date.now()) {
  const {key,game,build,mode,season}=source
  const body=envelope?.body, signature=envelope?.signature
  if (key?.type!=='public'||key.algorithm?.name!=='Ed25519'||!gameId(game)||
      ![build,mode,season].every(label)||typeof body!=='string'||body.length>65536||
      !(signature instanceof Uint8Array)||signature.length!==64)reject()
  const bytes=new TextEncoder().encode('super-board/v1\n'+body)
  if (!await crypto.subtle.verify('Ed25519',key,signature,bytes))reject()
  const b=JSON.parse(body)
  if (b?.game!==game||b.build!==build||b.mode!==mode||b.season!==season||
      !positive(b.issued)||!positive(b.expires)||b.issued>now||b.expires<=now||
      b.expires-b.issued>300000||!Array.isArray(b.rows)||b.rows.length>100)reject()
  const seen=new Set()
  let prev=Infinity,place=0
  const rows=b.rows.map((r,i)=>{
    if (!label(r?.id)||seen.has(r.id)||!safeScore(r.score)||r.score>prev||
        typeof r.name!=='string'||r.name.length>40||!r.name.trim()||
        /[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/.test(r.name))reject()
    seen.add(r.id)
    if (r.score!==prev)place=i+1
    prev=r.score
    return {place,id:r.id,name:r.name,score:r.score}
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
  const info=add(panel,'p','Scores stay on this device. Only finished games count. Times use the simulation clock.')
  const toggle=button('',()=>{
    api.save(enabledKey,!enabled(api))
    render()
  })
  const save=button('Add last round',()=>{
    const result=record(api,game,transcript)
    info.textContent=result.ok ?
      (result.duplicate?'Already recorded':result.retained?'Personal result saved':'Outside your best results') : result.reason
    render()
  })
  const clear=button('Clear records',()=>{
    if(clear.textContent==='Clear records'){clear.textContent='Confirm clear';return}
    api.save(dataKey,[])
    clear.textContent='Clear records'
    info.textContent='Personal scores cleared. Replays are unchanged.'
    render()
  })
  const list=add(panel,'div')
  function render(){
    const groups=personal(api)
    toggle.textContent=enabled(api)?'Pause recording':'Save future results'
    save.hidden=!game||!transcript||!enabled(api)
    clear.hidden=!groups.length
    list.replaceChildren()
    if(!groups.length)add(list,'p','Finish a Rally round to set your first personal best.')
    for(const group of groups){
      const r=group[0]
      const box=add(list,'details')
      box.open=list.children.length===1
      box.style.cssText='padding:12px;margin:12px 0;background:#16112a;border-radius:14px'
      const summary=add(box,'summary',title(r.game)+' · '+title(r.mode)+' · '+r.score+' pts')
      summary.style.cssText='color:#7bf6d1;font-weight:bold;cursor:pointer'
      const badges=['Personal',r.offline?'Offline *':'Online',r.assisted?'Single-step':'Continuous']
      if(r.adjusted)badges.push('Changed settings or restarted')
      add(box,'small',badges.join(' · ')+' · Build '+r.build)
      const longest=group.reduce((a,b)=>a.ticks>=b.ticks?a:b)
      add(box,'p','Longest run '+duration(longest)+' · '+longest.score+' pts')
      const table=add(box,'table')
      table.style.cssText='width:100%;font-variant-numeric:tabular-nums;text-align:left'
      const head=add(table,'tr')
      for(const name of ['Points','Played','Date'])add(head,'th',name).style.textAlign='left'
      for(const row of group.slice(0,top)){
        const tr=add(table,'tr')
        add(tr,'td',String(row.score))
        add(tr,'td',duration(row))
        add(tr,'td',new Date(row.started).toLocaleDateString())
      }
    }
  }
  render()
  const source=api.boardSource
  if(!source)return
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
      for(const row of data.rows)add(official,'p',row.place+'. '+row.name+' · '+row.score)
      if(!data.rows.length)add(official,'p','No results yet.')
      timer=setTimeout(()=>{official.textContent='Results expired. Refresh to check again.'},data.expires-Date.now())
    } catch {
      if(!abort.signal.aborted)official.textContent='Official results unavailable.'
    }
  })
}
