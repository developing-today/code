// Personal route journal. Public chat and authenticated world decisions have
// their own logs. Never pass arbitrary UI text to the private save endpoint.
import {gestures,stickers} from './expressions.mjs'
const prefix = 'super/route/v1/'
const maxEvents = 128, maxPages = 256, maxBytes = 512 * 1024
const encoder = new TextEncoder()
const asBytes = value => encoder.encode(JSON.stringify(value))
const account = id => typeof id === 'string' && /^u-[0-9a-f]{64}$/.test(id)
const token = s => typeof s === 'string' && /^[a-zA-Z0-9_ .:/-]{1,64}$/.test(s)
const numbers = ['x','y','tick','ms','dx','dy','jump','drunk','seed','score','volume','speed','angle','power','n']
const flags = ['run','fast','down','held','pressed','jump','muted','reducedMotion','paused','enabled','sound']
const labels = ['game','action','room','phase','emote','kind','direction','theme','mode','button','difficulty','control','version']
// Locally captured preferences and restored pages cross the same allowlist.
// Partial legacy events must not invent defaults, especially for reverse seeks.
function controls(data) {
  const values={}
  for(const k of ['fullScreen','tapWalk','leftHanded','dragWalk'])if(typeof data?.[k]==='boolean')values[k]=data[k]
  if([.8,1,1.25].includes(data?.cameraZoom))values.cameraZoom=data.cameraZoom
  if(['compact','normal','large'].includes(data?.controlSize))values.controlSize=data.controlSize
  if(['hold','toggle','edge'].includes(data?.runMode))values.runMode=data.runMode
  if(['auto','off','on'].includes(data?.showPad))values.showPad=data.showPad
  if([.1,.15,.2,.25,.35].includes(data?.gamepadDeadzone))values.gamepadDeadzone=data.gamepadDeadzone
  if([.75,1,1.25,1.5].includes(data?.gamepadSensitivity))values.gamepadSensitivity=data.gamepadSensitivity
  for(const k of ['gamepadAction','gamepadJump','gamepadRun'])if(Number.isInteger(data?.[k])&&data[k]>=0&&data[k]<=7)values[k]=data[k]
  return values
}
function describeControls(c){
  const text=[]
  if(c.cameraZoom!==undefined)text.push('Camera '+({'0.8':'Wide',1:'Auto','1.25':'Close'})[c.cameraZoom])
  if(c.tapWalk!==undefined)text.push(c.tapWalk?'Tap walking on':'Tap walking off')
  if(c.dragWalk!==undefined)text.push(c.dragWalk?'Drag walking on':'Drag walking off')
  if(c.leftHanded!==undefined)text.push(c.leftHanded?'Move with right hand':'Move with left hand')
  if(c.controlSize)text.push(c.controlSize+' buttons')
  if(c.showPad)text.push('Pad '+c.showPad)
  if(c.runMode)text.push('Run '+c.runMode)
  if(c.fullScreen!==undefined)text.push(c.fullScreen?'Full screen requested':'Keep browser bars')
  if(c.gamepadDeadzone!==undefined)text.push('Gamepad deadzone '+Math.round(c.gamepadDeadzone*100)+'%')
  if(c.gamepadSensitivity!==undefined)text.push('Gamepad sensitivity '+c.gamepadSensitivity+'×')
  if(c.gamepadAction!==undefined)text.push('Gamepad action '+c.gamepadAction)
  if(c.gamepadJump!==undefined)text.push('Gamepad jump '+c.gamepadJump)
  if(c.gamepadRun!==undefined)text.push('Gamepad run '+c.gamepadRun)
  return text.join(' · ')
}
// A seat is a visual offset from the authenticated walking position. Never
// use the chair location to extend the route, grant a lease or change play.
function cushion(anchor,x,y){
  return [anchor?.x,anchor?.y,x,y].every(Number.isFinite)&&
    Math.abs(x)<1e14&&Math.abs(y)<1e14&&Math.hypot(anchor.x-x,anchor.y-y)<=160 ? {x,y} : null
}
function nextState(state,event){
  if(event.type==='settings')return {...state,controls:{...state.controls,...controls(event)}}
  if(event.type==='pose')return {...state,seat:event.emote==='sit'?cushion(event,event.seatX,event.seatY):null}
  return state
}

export function sample(type, data, player, seq, at, online) {
  const e = {seq,at,type:token(type) ? type : 'event',offline:!online}
  if (!data || typeof data !== 'object') data = {}
  if(e.type==='input' && data.action==='stick')data={action:'stick',dx:data.x,dy:data.y}
  for (const k of e.type==='chat'?['x','y']:numbers) {
    const v = data[k] ?? (k === 'x' || k === 'y' ? player[k] : undefined)
    if (Number.isFinite(v)) e[k] = v
  }
  if (e.type === 'chat') return e
  if(e.type==='settings')Object.assign(e,controls(data))
  if(e.type==='pose'&&data.emote==='sit'&&cushion(e,data.seat?.x,data.seat?.y)){
    e.seatX=data.seat.x
    e.seatY=data.seat.y
  }
  if(e.type==='input' && ['down','up'].includes(data.phase) && ['w','a','s','d','x',' ','shift','enter','escape'].includes(data.key))
    e.control=data.key===' '?'space':data.key
  if(e.type==='settings' && ['audio','reducedMotion','hide'].includes(data.key) && typeof data.value==='boolean') {
    e.kind=data.key
    e.enabled=data.value
  }
  if(e.type==='settings' && data.key==='retention' && Number.isFinite(data.value)) {
    e.kind='retention'
    e.ms=Math.max(0,Math.round(data.value))
  }
  for (const k of flags) if (typeof data[k] === 'boolean') e[k] = data[k]
  if(e.type==='settings')return e
  if ((e.type==='fixture' || data.action==='interact') && token(data.key)) e.kind=data.key
  if (data.action==='gesture' && (gestures.includes(data.value)||stickers.includes(data.value)||data.value==='trophy')) e.emote=data.value
  for (const k of labels) if (token(data[k])) e[k] = data[k]
  return e
}

export function pageName(run, events) {
  const first = events[0]
  // The saves list walks names in ascending order, so put the newest first.
  return prefix + String(9999999999999 - first.at).padStart(13,'0') + '/' + run + '/' + first.seq
}

export function encodePage(data, graph) {
  if (!graph) return asBytes(data)
  const {pack, digest, descriptor} = graph
  const state = {objects:new Map(), blobs:new Map()}
  const put = obj => {
    const id = descriptor(obj)
    state.objects.set(id,obj)
    return id
  }
  const file = (label,value) => {
    const bytes = asBytes(value), hash = digest(bytes)
    state.blobs.set(hash,bytes)
    return put({kind:'file',format:'json',label,size:bytes.length,hash,sources:[]})
  }
  const from = file('super-run',{run:data.run,version:1})
  const to = file('super-page',data)
  const subject = put({kind:'link',from,to,relation:'route',note:''})
  put({kind:'property',subject,key:'first',value:data.events[0].seq})
  put({kind:'property',subject,key:'offline',value:data.events.some(e=>e.offline)})
  return pack(state,true)
}

function readPage(bytes, name, graph) {
  if (bytes.byteLength > maxBytes) throw Error('Page too large')
  const parse = b => JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(b))
  let data
  if (bytes[0] === 123) data = parse(bytes)
  else {
    if (!graph) throw Error('ID graph codec unavailable')
    const {objects,blobs} = graph.unpack(bytes)
    const link = [...objects.values()].find(o=>o.kind==='link' && o.relation==='route')
    const file = objects.get(link?.to)
    if (file?.label!=='super-page') throw Error('Invalid route')
    data = parse(blobs.get(file.hash))
  }
  if (!token(data?.run) || !Array.isArray(data.events) || !data.events.length ||
      data.events.length > maxEvents || !data.events.every((e,i) =>
        token(e?.type) && Number.isSafeInteger(e.at) && e.at >= 0 && Number.isSafeInteger(e.seq) &&
        e.seq === data.events[0].seq+i && typeof e.offline === 'boolean' &&
        [e.x,e.y].every(n=>n === undefined || (Number.isFinite(n) && Math.abs(n)<1e14))) ||
      name !== pageName(data.run,data.events)) throw Error('Invalid journal page')
  return data
}

export function decodePage(bytes,name,graph) {
  return readPage(bytes,name,graph).events
}

// Independent pages remain playable after the preceding page expires. The
// context is optional in v1 and is never restored into the live world.
export function decodeReplay(bytes,name,graph) {
  const {events,initial}=readPage(bytes,name,graph)
  let state={controls:controls(initial?.controls),seat:cushion(events[0],initial?.seat?.x,initial?.seat?.y)}
  const frames=events.map(e=>{
    state=nextState(state,e)
    return state
  })
  return {events,frames}
}

const options = {method:'POST',mode:'same-origin',redirect:'error',cache:'no-store',credentials:'same-origin',referrerPolicy:'origin'}
function sameOriginParent() {
  if (window.parent === window) return true
  try {
    return Boolean(window.parent?.location?.origin) && window.parent.location.origin === location.origin
  } catch {
    return false
  }
}
export async function owner() {
  // Never fall back to the public host when a different destination was requested.
  if (location.search || !sameOriginParent()) return 'guest'
  try {
    const res = await fetch('/try/store/save-session',{...options,headers:{'content-type':'application/json'},
      signal:AbortSignal.timeout(5000),body:'{"op":"status"}'})
    const id = res.ok && (await res.json()).account
    if (account(id)) return id
  } catch { /* Start a local journal when offline. */ }
  return 'guest'
}

export async function privatePage(id, command, body, send=fetch) {
  if (!account(id)) throw Error('Sign in to sync with Cloudflare')
  const header = encodeURIComponent(JSON.stringify({...command,owner:id,kind:'app'}))
  const res = await send('/try/store/saves',{...options,signal:AbortSignal.timeout(12000),
    headers:{'content-type':'application/octet-stream','x-id-save':header},body})
  if (!res.ok) throw Error(({401:'Sign in again',403:'ID changed. Reload Super',409:'Revision changed',413:'Private storage full'})[res.status] || 'Private saves unavailable')
  if (command.op==='read') {
    const bytes = new Uint8Array(await res.arrayBuffer())
    if (bytes.length>maxBytes) throw Error('Page too large')
    return bytes
  }
  const result = await res.json()
  if (command.op==='write' && (result.item?.name!==command.name || !result.item.rev))
    throw Error('Missing receipt')
  return result
}

// Each database contains one owner's records. Page keys are assigned in
// transaction order even if two tabs or two clocks produce the same timestamp.
export function memoryPages(limit=maxPages,retentionDays=30) {
  const clampCap = v => Number.isFinite(v) ? Math.max(1, Math.min(2048, Math.round(v))) : maxPages
  const clampAgeMs = d => (Number.isFinite(d) ? Math.max(0, Math.min(365, Math.round(d))) : 30) * 86400000
  let rows = [], next = 0, cap = clampCap(limit), maxAgeMs = clampAgeMs(retentionDays)
  function prune(now=Date.now()) {
    let evicted = 0
    if (maxAgeMs > 0) {
      const keep = []
      for (const r of rows) {
        if (Number.isFinite(r.at) && now - r.at > maxAgeMs) {
          evicted += r.pending ? 1 : 0
        } else {
          keep.push(r)
        }
      }
      rows = keep
    }
    while (rows.length > cap) {
      evicted += rows.shift().pending ? 1 : 0
    }
    return evicted
  }
  return {
    volatile:true,
    configure(nextLimit=cap,nextDays=retentionDays) {
      if(Number.isFinite(nextLimit))cap = Math.max(1,Math.min(2048,Math.round(nextLimit)))
      if(Number.isFinite(nextDays))maxAgeMs = Math.max(0,Math.min(365,Math.round(nextDays))) * 86400000
      return prune()
    },
    add(row) {
      if (!row || typeof row !== 'object') return undefined
      const ts = Number.isFinite(row.at) ? row.at : Date.now()
      rows.push({...row,at:ts,key:++next})
      return prune(ts) || undefined
    },
    read(before=Infinity) { return rows.filter(r=>r.key<before).at(-1) },
    pending() { return rows.find(r=>r.pending) },
    stats() {
      return {
        count:rows.length,
        bytes:rows.reduce((n,r)=>n+(r.bytes?.byteLength??0),0),
        pendingCount:rows.filter(r=>r.pending).length,
      }
    },
    ack(key) { const r=rows.find(r=>r.key===key); if(r) r.pending=0 },
    clear() { rows=[] },
  }
}
async function database(id) {
  const db = await new Promise((resolve,reject)=>{
    const req = indexedDB.open('id-super-history-v1/'+id,1)
    req.onupgradeneeded = () => req.result.createObjectStore('pages',{keyPath:'key',autoIncrement:true}).createIndex('pending','pending')
    req.onsuccess = () => resolve(req.result)
    req.onerror = req.onblocked = () => reject(Error('No browser storage'))
  })
  db.onversionchange = () => db.close()
  function use(write, fn) {
    return new Promise((resolve,reject)=>{
      const tx = db.transaction('pages',write?'readwrite':'readonly')
      const request = fn(tx.objectStore('pages'))
      tx.oncomplete = () => resolve(request?.result)
      tx.onabort = () => reject(Error('Browser storage full'))
    })
  }
  function prune(cap=maxPages,retentionDays=30,now=Date.now()) {
    const cutoff = retentionDays > 0 ? now - retentionDays * 86400000 : -Infinity
    return use(true, s => {
      const outcome = { result: 0 }
      const keys = s.getAll()
      keys.onsuccess = () => {
        const all = (keys.result ?? []).sort((a,b)=>a.key-b.key)
        const aged = all.filter(r => Number.isFinite(r.at) && r.at < cutoff)
        for (const r of aged) {
          if (r.pending) outcome.result++
          s.delete(r.key)
        }
        const remaining = all.filter(r => !(Number.isFinite(r.at) && r.at < cutoff))
        while (remaining.length > cap) {
          const drop = remaining.shift()
          if (drop.pending) outcome.result++
          s.delete(drop.key)
        }
      }
      return outcome
    })
  }
  return {
    configure:(cap=maxPages,days=30)=>prune(
      Number.isFinite(cap)?Math.max(1,Math.min(2048,Math.round(cap))):maxPages,
      Number.isFinite(days)?Math.max(0,Math.min(365,Math.round(days))):30
    ),
    async add(row,cap=maxPages,days=30) {
      const stamped = {...row,at:row.at??Date.now()}
      await use(true, s => s.add(stamped))
      return (await prune(cap,days,stamped.at)) || undefined
    },
    async read(before) {
      return (await use(false,s=>s.openCursor(before ? IDBKeyRange.upperBound(before,true) : null,'prev')))?.value
    },
    pending:()=>use(false,s=>s.index('pending').get(1)),
    stats:()=>use(false,s=>{
      const out={result:{count:0,bytes:0,pendingCount:0}}
      const req=s.getAll()
      req.onsuccess=()=>{
        const rows=req.result??[]
        out.result={
          count:rows.length,
          bytes:rows.reduce((n,r)=>n+(r.bytes?.byteLength??0),0),
          pendingCount:rows.filter(r=>r.pending).length,
        }
      }
      return out
    }),
    ack:key=>use(true,s=>{
      const get = s.get(key)
      get.onsuccess = () => { if (get.result) s.put({...get.result,pending:0}) }
    }),
    clear:()=>use(true,s=>s.clear()),
  }
}

export async function uploadOne(db,id,send=fetch) {
  const row = await db.pending()
  if (!row) return false
  await privatePage(id,{op:'write',base:null,name:row.name},row.bytes,send)
  await db.ack(row.key)
  return true
}

export function history(api) {
  const scenes=recentScene({windowMs:REVIEW_WINDOW_MS})
  const run = crypto.randomUUID()
  let seq=0, events=[], status='', busy=false, closed=false, generation=0
  let state={controls:{},seat:null},initial=state
  const bootOwner = api.owner?.() ?? null
  const retentionOf = id => {
    const raw = api.local?.('history-retention-'+id, null)
    return {
      maxPages: Number.isInteger(raw?.maxPages) ? Math.max(1, Math.min(2048, raw.maxPages)) : maxPages,
      retentionDays: Number.isInteger(raw?.retentionDays) ? Math.max(0, Math.min(365, raw.retentionDays)) : 30,
    }
  }
  const sameOwner = () => (api.owner?.() ?? null) === bootOwner
  const ready = (async()=>{
    // Named rooms have separate local journals. Their namespace cannot
    // pass the save-account check used for official hotel backups.
    const id = api.place?'place/'+api.owner()+'/'+api.place:await owner()
    // A session can change between the store profile and this second request.
    // Do not open either the new profile's database or the shared guest cache.
    if(!sameOwner()||(!api.place&&bootOwner!==null&&bootOwner!==id))
      return {id:'unverified',db:memoryPages(),codec:null}
    const db = await database(id).catch(()=>memoryPages())
    const codec = await import('../graph/pack.mjs').catch(()=>null)
    return {id,db,codec}
  })()
  const enabled = id => sameOwner() && account(id) && api.local('history-cloud-'+id,true) !== false
  async function sync() {
    if (busy || !api.online() || !sameOwner()) return
    busy = true
    try {
      const {db,id} = await ready
      const start = generation
      for (let i=0;i<4 && enabled(id) && start===generation && api.online() && sameOwner();i++) {
        if (!await uploadOne(db,id)) break
        status = 'Synced to Cloudflare'
      }
    } catch (err) { status = err.message+' · upload pending' }
    finally { busy=false }
  }
  let writing = Promise.resolve()
  function flush() {
    if (events.length) {
      const batch = events,context=initial
      events = []
      initial=state
      writing = writing.then(async()=>{
        if (!sameOwner()) return
        const {id,db,codec} = await ready
        const ret = retentionOf(id)
        if(!sameOwner())return
        const bytes = encodePage({run,events:batch,initial:context},codec)
        if (bytes.length>maxBytes) throw Error('Page too large')
        const evicted = await db.add({name:pageName(run,batch),bytes,at:Date.now(),pending:Number(enabled(id))},ret.maxPages,ret.retentionDays)
        if (evicted) api.say('Oldest unsent page expired from this device')
      }).catch(err=>{status=err.message;api.say('Could not cache this route')})
    }
    return writing
  }
  function log(type,data) {
    if (closed||!sameOwner()) return
    const e=sample(type,data,api.player,++seq,Date.now(),api.online())
    state=nextState(state,e)
    events.push(e)
    if (events.length===maxEvents) void flush()
  }
  const timer = setInterval(()=>{ void flush().then(sync) },15000)
  function hide() { if (document.hidden) void flush().then(sync) }
  document.addEventListener('visibilitychange',hide)
  function stop() {
    closed=true
    clearInterval(timer)
    document.removeEventListener('visibilitychange',hide)
    return flush()
  }
  function show() {
    const panel=api.panel('Route journal')
    if(!sameOwner()){
      const msg=document.createElement('p')
      msg.textContent='Account changed · reload Super to open your route journal.'
      panel.append(msg)
      return
    }
    let cancel=false, tick, revision=0
    const fenceLost=()=>{
      if(sameOwner())return false
      clearTimeout(tick);view.replaceChildren();nav.replaceChildren()
      note.textContent='Account changed · reload Super.'
      return true
    }
    api.onClose(()=>{cancel=true;clearTimeout(tick)})
    const node=(parent,tag,label='')=>{
      const el=document.createElement(tag)
      el.textContent=label
      parent.append(el)
      return el
    }
    const note=node(panel,'p','Opening…')
    const tools=node(panel,'div'), view=node(panel,'div'), nav=node(panel,'div')
    for (const bar of [tools,nav]) bar.style.cssText='display:flex;gap:.4rem;flex-wrap:wrap;margin:.5rem 0'
    function button(bar,label,fn) {
      const b=node(bar,'button',label)
      b.onclick=async()=>{
        b.disabled=true
        try {await fn(b)} catch(err){note.textContent=err.message}
        finally {b.disabled=false}
      }
      return b
    }
    function play({events:rows,frames}) {
      clearTimeout(tick)
      view.replaceChildren()
      const canvas=node(view,'canvas')
      canvas.width=640;canvas.height=240
      canvas.style.cssText='width:100%;max-height:35vh;object-fit:contain;background:#092031;border-radius:12px'
      const ctx=canvas.getContext('2d')
      const info=node(view,'div')
      const prefs=node(view,'small')
      const slider=node(view,'input')
      slider.type='range';slider.min='0';slider.max=String(rows.length-1);slider.style.width='100%'
      slider.setAttribute('aria-label','Event number')
      const points=rows.filter(e=>Number.isFinite(e.x)&&Number.isFinite(e.y))
      const anchors=points.concat(frames.map(f=>f.seat).filter(Boolean))
      const xs=anchors.map(e=>e.x),ys=anchors.map(e=>e.y)
      const left=Math.min(...xs), top=Math.min(...ys)
      const width=Math.max(...xs)-left,height=Math.max(...ys)-top
      const scale=Math.min(580/Math.max(1,width),180/Math.max(1,height))
      let i=0, playing=false, rally
      function draw() {
        if(cancel||fenceLost())return
        const e=rows[i]
        const frame=frames[i]
        prefs.textContent=describeControls(frame.controls)
        slider.value=String(i)
        info.textContent=new Date(e.at).toLocaleTimeString()+' · '+e.type+(e.offline?' *':'')+
          ' · '+(e.emote||e.action||e.game||e.room||e.control||e.kind||e.phase||'')+' #'+e.seq+' ('+(i+1)+'/'+rows.length+')'
        if(e.game==='rally' && rally?.(canvas,rows.slice(0,i+1)))return
        if(canvas.width!==640) {canvas.width=640;canvas.height=240}
        ctx.clearRect(0,0,640,240)
        ctx.lineWidth=5;ctx.lineCap='round'
        let last
        for (const p of points) {
          const x=320+(p.x-left-width/2)*scale,y=120+(p.y-top-height/2)*scale
          if (last) {
            ctx.strokeStyle=p.seq>e.seq?'#365164':p.offline?'#fcaf58':'#84e6d0'
            ctx.beginPath();ctx.moveTo(...last);ctx.lineTo(x,y);ctx.stroke()
          }
          if (p.seq===e.seq) {
            ctx.fillStyle='#ffefc7';ctx.beginPath();ctx.arc(x,y,10,0,Math.PI*2);ctx.fill()
          }
          last=[x,y]
        }
        if(frame.seat){
          const {x,y}=frame.seat
          ctx.strokeStyle='#ffad86';ctx.lineWidth=4
          ctx.strokeRect(320+(x-left-width/2)*scale-10,120+(y-top-height/2)*scale-10,20,20)
          info.textContent+=' · Seated · square marks cushion, dot marks feet'
        }
      }
      function pause(){clearTimeout(tick);playing=false;toggle.textContent='Play'}
      function advance(){
        if(cancel||fenceLost())return pause()
        draw()
        if (i===rows.length-1) return pause()
        tick=setTimeout(()=>{i++;advance()},Math.min(1000,Math.max(50,rows[i+1].at-rows[i].at)))
      }
      const toggle=button(view,'Play',()=>{
        if (playing) return pause()
        if (i===rows.length-1) i=0
        playing=true;toggle.textContent='Pause';advance()
      })
      slider.oninput=()=>{pause();i=Number(slider.value);draw()}
      button(view,'Next event',()=>{pause();i=Math.min(i+1,rows.length-1);draw()})
      draw()
      if(rows.some(e=>e.game==='rally')) {
        import('./rally.mjs').then(({drawRallyReplay})=>{
          if(cancel || !canvas.isConnected)return
          rally=drawRallyReplay
          draw()
        }).catch(()=>{note.textContent='Rally view unavailable. Showing movement instead.'})
      }
    }
    async function localPage(before,saveCurrent=true) {
      const v=++revision
      if(!sameOwner()){
        clearTimeout(tick);view.replaceChildren();nav.replaceChildren()
        note.textContent='Account changed · reload Super.'
        return
      }
      const {db,id,codec}=await ready
      if(saveCurrent)await flush()
      const row=await db.read(before)
      if(cancel||revision!==v)return
      if(!sameOwner()){
        clearTimeout(tick);view.replaceChildren();nav.replaceChildren()
        note.textContent='Account changed · reload Super.'
        return
      }
      clearTimeout(tick)
      view.replaceChildren();nav.replaceChildren()
      note.textContent=(db.volatile?'Memory only · ':'')+(row?'* Offline · movement and actions. ':'No more cached pages. ')+status
      if(row) {
        try {
          play(decodeReplay(row.bytes,row.name,codec))
        } catch {
          node(view,'p','Skipped a corrupted local page.')
        }
        if(await db.read(row.key)) {
          if(cancel||revision!==v||fenceLost())return
          button(nav,'Older',()=>localPage(row.key))
        }
      }
      if(cancel||revision!==v||fenceLost())return
      if(before)button(nav,'Latest',()=>localPage())
      if (account(id)) button(nav,'Cloud archive',()=>cloudPage(prefix))
    }
    async function cloudPage(cursor) {
      const v=++revision
      if(!sameOwner()){
        clearTimeout(tick);view.replaceChildren();nav.replaceChildren()
        note.textContent='Account changed · reload Super.'
        return
      }
      const {id,codec}=await ready
      const {items,cursor:next}=await privatePage(id,{op:'list',cursor})
      if(cancel||revision!==v||!sameOwner())return
      clearTimeout(tick)
      view.replaceChildren();nav.replaceChildren()
      note.textContent='Cloud archive · select a route'
      for(const item of items) {
        if(item.deleted || !item.name.startsWith(prefix) || item.size>maxBytes) continue
        const {name,rev}=item
        const line=node(view,'div')
        button(line,new Date(item.updated).toLocaleString(),async()=>{
          if(fenceLost())return
          const bytes=await privatePage(id,{op:'read',name,rev})
          if(cancel||revision!==v||fenceLost())return
          play(decodeReplay(bytes,name,codec))
          button(nav,'Back to archive',()=>cloudPage(cursor))
        })
        button(line,'Delete',async b=>{
          if(fenceLost())return
          if(b.textContent!=='Confirm delete') {b.textContent='Confirm delete';return}
          await privatePage(id,{op:'remove',name,base:rev})
          if(cancel||fenceLost())return
          line.remove()
        })
      }
      if(!view.childElementCount)node(view,'p','No recordings here.')
      if(next?.startsWith(prefix))button(nav,'Older',()=>cloudPage(next))
      button(nav,'Cached locally',()=>localPage())
    }
    ready.then(async({id,db})=>{
      if(cancel||!sameOwner()){
        if(!cancel){view.replaceChildren();nav.replaceChildren();note.textContent='Account changed · reload Super.'}
        return
      }
      if(account(id)) {
        const label=()=>enabled(id)?'Pause Cloudflare sync':'Auto-sync routes to Cloudflare'
        button(tools,label(),async b=>{
          if(fenceLost())return
          await flush()
          if(cancel||fenceLost())return
          api.save('history-cloud-'+id,!enabled(id))
          b.textContent=label()
          if(enabled(id))void sync()
        })
      } else node(tools,'small',id==='unverified'?'Could not confirm this profile. Journal stays in memory until reload.':
        api.place?'This room has a separate cached journal in this browser.':'Guest cache on this browser. Sign in to sync routes to Cloudflare.')
      button(tools,"Around me",()=>{if(fenceLost())return;reviewScene(api,scenes.read(performance.now()),show,sameOwner)})
      const stats=await db.stats?.()??{count:0,bytes:0,pendingCount:0}
      if(cancel||fenceLost())return
      const usage=node(tools,'small',stats.count+' pages · '+Math.ceil(stats.bytes/1024)+' KB local · '+stats.pendingCount+' pending')
      const ret=retentionOf(id)
      const retDays=node(tools,'input')
      retDays.type='number';retDays.min='0';retDays.max='365';retDays.value=String(ret.retentionDays)
      retDays.setAttribute('aria-label','Retention days')
      const retPages=node(tools,'input')
      retPages.type='number';retPages.min='1';retPages.max='2048';retPages.value=String(ret.maxPages)
      retPages.setAttribute('aria-label','Maximum local pages')
      button(tools,'Save retention',async()=>{
        if(fenceLost())return
        const pagesStr=String(retPages.value??'').trim()
        const daysStr=String(retDays.value??'').trim()
        const rawPages=Number(pagesStr)
        const rawDays=Number(daysStr)
        const next={
          maxPages:pagesStr!==''&&Number.isFinite(rawPages)?Math.max(1,Math.min(2048,Math.round(rawPages))):maxPages,
          retentionDays:daysStr!==''&&Number.isFinite(rawDays)?Math.max(0,Math.min(365,Math.round(rawDays))):30,
        }
        retPages.value=String(next.maxPages)
        retDays.value=String(next.retentionDays)
        api.save('history-retention-'+id,next)
        log('settings',{key:'retention',value:next.retentionDays})
        await db.configure?.(next.maxPages,next.retentionDays)
        const fresh=await db.stats?.()??stats
        if(cancel||fenceLost())return
        usage.textContent=fresh.count+' pages · '+Math.ceil(fresh.bytes/1024)+' KB local · '+fresh.pendingCount+' pending'
        status='Retention saved ('+next.maxPages+' pages, '+next.retentionDays+'d).'
        await localPage(undefined,false)
      })
      button(tools,'Clear local journal',async b=>{
        if(fenceLost())return
        if(b.textContent!=='Confirm local clear'){b.textContent='Confirm local clear';return}
        generation++
        scenes.clear()
        events=[]
        initial=state
        await writing
        if(fenceLost())return
        await db.clear()
        if(cancel||fenceLost())return
        b.textContent='Clear local journal'
        status='Private archive, contacts and blocks unchanged.'
        await localPage(undefined,false)
      })
      button(tools,'Clear local cache & journal',async b=>{
        if(fenceLost())return
        if(b.textContent!=='Confirm cache & journal clear (pauses backup)'){b.textContent='Confirm cache & journal clear (pauses backup)';return}
        generation++
        scenes.clear()
        events=[]
        initial=state
        await writing
        if(fenceLost())return
        await db.clear()
        if(fenceLost())return
        api.save?.('room.v1',null)
        api.save?.('history-cloud-'+id,false)
        if(cancel||fenceLost())return
        b.textContent='Clear local cache & journal'
        status='Local cache & journal cleared; automatic Cloudflare sync paused. Cloud archive, contacts and blocks unchanged.'
        await localPage(undefined,false)
      })
      await localPage()
    }).catch(err=>{note.textContent=err.message})
  }
  function capture(at,me,others,online){
    if(!closed&&sameOwner())scenes.capture(at,me,others,online,state.controls)
  }
  return {log,show,flush,stop,capture}
}

// A short, volatile movement review. No participant identifier, name, chat,
// typed text, profile, shared state or replay packet enters a route page.
//
// Frames are kept as relative deltas against the previous frame, with a full
// checkpoint every `checkpointEvery` frames and always at the front of the
// window, so a still crowd costs almost nothing per frame and a ten-minute
// window costs far less than ten one-minute rings (#27765). `read` decodes
// the same full frames the review has always drawn.
export const REVIEW_WINDOW_MS = 600000
const CAPTURE_INTERVAL_MS = 200
const REVIEW_ACTORS = 96
const actorKeys = ['x','y','face','seat','jump','color','emote','playing']
const sameSeat = (a,b)=>a===b || (!!a && !!b && a.x===b.x && a.y===b.y)
function actorDelta(prev,next){
  let delta=null
  for(const k of actorKeys){
    const same=k==='seat'?sameSeat(prev[k],next[k]):prev[k]===next[k]
    if(same)continue
    delta??={}
    delta[k]=k==='seat'&&next.seat===undefined?null:next[k]
  }
  return delta
}
function applyDelta(actor,delta){
  const out={...actor,...delta}
  if(delta.seat===null)delete out.seat
  return out
}
function frameOf(entry,actors){
  return {at:entry.at,actors,offline:entry.offline,...(entry.controls?{controls:entry.controls}:{})}
}
export function recentScene({windowMs=60000,checkpointEvery=25}={}) {
  const winMs = Number.isFinite(windowMs) && windowMs >= 0 ? windowMs : 60000
  const every = Number.isInteger(checkpointEvery) && checkpointEvery >= 1 ? checkpointEvery : 25
  const ring=[]
  let last=-Infinity,prev=[],sinceCheckpoint=0
  // ring[0] is always a checkpoint, so the window can be decoded from its front.
  function decodeNext(actors,entry){
    if(entry.actors)return entry.actors
    const out=actors.slice(0,entry.n)
    for(const [i,delta] of entry.set)out[i]=i<actors.length&&i<out.length?applyDelta(out[i],delta):applyDelta({},delta)
    return out
  }
  function expire(at) {
    while(ring.length && at-ring[0].at>winMs){
      if(ring.length>1 && !ring[1].actors){
        const next=ring[1]
        ring[1]={at:next.at,offline:next.offline,...(next.controls?{controls:next.controls}:{}),actors:decodeNext(ring[0].actors,next)}
      }
      ring.shift()
    }
    if(!ring.length){prev=[];sinceCheckpoint=0}
  }
  function capture(at,me,others,online,preferences) {
    if(!Number.isFinite(at))return
    if(Number.isFinite(last)&&at>=last&&at<last+CAPTURE_INTERVAL_MS)return
    last=at
    expire(at)
    const actors=[]
    for(const p of [me,...(online?others:[])]) {
      if(actors.length===REVIEW_ACTORS)break
      if(Math.abs(p.x-me.x)>480||Math.abs(p.y-me.y)>270)continue
      const seat=p.emote==='sit'&&!p.ride&&cushion(p,p.seat?.x,p.seat?.y)
      actors.push({x:Math.round(p.x),y:Math.round(p.y),face:p.face===-1?-1:1,
        ...(seat?{seat}:{}),
        jump:Math.round(p.jump||0),color:/^#[0-9a-f]{6}$/i.test(p.color)?p.color:'#f5ba74',
        emote:(gestures.includes(p.emote)||stickers.includes(p.emote)||['fall','sit'].includes(p.emote))?p.emote:'',
        playing:!!p.game})
    }
    const head={at,offline:!online,...(preferences?{controls:controls(preferences)}:{})}
    if(!ring.length || sinceCheckpoint+1>=every){
      ring.push({...head,actors})
      sinceCheckpoint=0
    }else{
      const set=[]
      for(let i=0;i<actors.length;i++){
        const delta=i<prev.length?actorDelta(prev[i],actors[i]):{...actors[i]}
        if(delta)set.push([i,delta])
      }
      ring.push({...head,n:actors.length,set})
      sinceCheckpoint++
    }
    prev=actors
  }
  function read(at){
    if(Number.isFinite(at))expire(at)
    const frames=[]
    let actors=[]
    for(const entry of ring){
      actors=decodeNext(actors,entry)
      frames.push(frameOf(entry,actors))
    }
    return frames
  }
  // The stored size in JSON characters, for capacity checks.
  const size=()=>JSON.stringify(ring).length
  return {capture,read,size,clear(){ring.length=0;last=-Infinity;prev=[];sinceCheckpoint=0}}
}

function reviewScene(api,frames,back,sameOwner) {
  const root=api.panel('Around me')
  function append(tag,text='') {
    const el=document.createElement(tag)
    el.textContent=text
    root.append(el)
    return el
  }
  append('small','The last ten minutes of nearby movement in this tab. Names and chat are omitted. The room itself is still live.')
  if(!frames.length) {append('p','Walk around to start a new clip.');return}
  const canvas=append('canvas'),c=canvas.getContext('2d')
  canvas.width=960;canvas.height=540
  canvas.style.cssText='width:100%;max-height:45vh;object-fit:contain;border-radius:12px;margin-top:10px'
  const info=append('p')
  const prefs=append('small')
  const seek=append('input')
  seek.type='range';seek.min='0';seek.max=String(frames.length-1);seek.value='0'
  seek.setAttribute('aria-label','Room frame');seek.style.width='100%'
  const play=append('button','Play'),step=append('button','Next frame')
  let timer,i=0
  function draw() {
    if(!sameOwner()){
      pause()
      root.replaceChildren()
      append('p','Account changed · reload Super.')
      return false
    }
    const {at,actors,offline,controls}=frames[i],me=actors[0]
    prefs.textContent=describeControls(controls??{})
    seek.value=String(i)
    info.textContent=api.room(me.x,me.y)+(offline?' *':'')+' · '+((at-frames[0].at)/1000).toFixed(1)+' s · '+(actors.length-1)+' nearby'
    c.fillStyle='#0d1d28';c.fillRect(0,0,960,540)
    c.save()
    c.translate(480-me.x,290-me.y)
    c.fillStyle='#153740'
    for(let x=me.x-480-me.x%64;x<me.x+544;x+=64)for(let y=me.y-320-me.y%64;y<me.y+320;y+=64)c.fillRect(x,y,61,61)
    c.fillStyle='#295160'
    if(me.y>=0)for(const o of api.objects) {
      if(Math.abs(o.x-me.x)>480+o.w/2||Math.abs(o.y-me.y)>300+o.h/2)continue
      c.fillRect(o.x-o.w/2,o.y-o.h/2,o.w,o.h)
    }
    for(let j=Math.max(0,i-18);j<i;j++) {
      const q=frames[j].actors[0]
      c.fillStyle='#79cbba';c.fillRect(q.x-3,q.y-3,6,6)
    }
    for(const actor of [...actors].sort((a,b)=>(a.seat?.y??a.y)-(b.seat?.y??b.y))) {
      const p=actor.seat?{...actor,...actor.seat,jump:0}:actor
      c.save()
      if(actor===me){
        c.strokeStyle='#ffdb91';c.lineWidth=3
        c.beginPath();c.ellipse(p.x,p.y,25,10,0,0,Math.PI*2);c.stroke()
      }
      api.avatar(c,{...p,id:actor===me?'self':'neighbor'})
      const label=p.playing?'Playing':p.emote|| (actor===me?'You':'')
      if(label){c.font='bold 20px system-ui';c.textAlign='center';c.fillStyle='#fff2bc';c.fillText(label,p.x,p.y-p.jump-68)}
      c.restore()
    }
    c.restore()
    return true
  }
  function pause(){clearTimeout(timer);play.textContent='Play'}
  function advance() {
    if(!draw())return
    if(i===frames.length-1)return pause()
    timer=setTimeout(()=>{i++;advance()},Math.min(1000,frames[i+1].at-frames[i].at))
  }
  play.onclick=()=>{
    if(play.textContent==='Pause')return pause()
    if(i===frames.length-1)i=0
    play.textContent='Pause';advance()
  }
  step.onclick=()=>{pause();i=Math.min(frames.length-1,i+1);draw()}
  seek.oninput=()=>{pause();i=Number(seek.value);draw()}
  append('button','Back to journal').onclick=back
  api.onClose(pause)
  draw()
}

const zeroScope = 'u-' + '0'.repeat(64)
const validAccountScope = id => typeof id === 'string' && id !== zeroScope && /^u-[0-9a-f]{3,64}$/.test(id)
const IDENTITY_STORAGE_KEY_RE = /(?:^|[._-])(?:auth[-_]?changed|session|account|identity)(?:[._-]|$)/i

export function isIdentityStorageKey(key) {
  if (key === null) return true
  if (typeof key !== 'string' || !key) return false
  if (key === 'id.launchpad.auth-changed') return true
  return IDENTITY_STORAGE_KEY_RE.test(key)
}

function normalizeIdentityScope(value) {
  if (value === 'guest' || value === null) return 'guest'
  if (validAccountScope(value)) return value
  return null
}

function parseIdentityProbe(result) {
  if (result === null || result === 'guest') return { ok: true, scope: 'guest' }
  if (typeof result === 'string') {
    const scope = normalizeIdentityScope(result)
    return scope ? { ok: true, scope } : { ok: false, error: Error('Invalid identity scope') }
  }
  if (!result || typeof result !== 'object') {
    return { ok: false, error: Error('Malformed identity response') }
  }
  if (result.transient === true || result.error) {
    return {
      ok: false,
      error: result.error instanceof Error ? result.error : Error(String(result.error || 'Transient identity check failure')),
    }
  }
  if (typeof result.status === 'number' && (result.status === 0 || result.status === 408 || result.status === 429 || result.status >= 500)) {
    return { ok: false, error: Error('Identity check failed with HTTP ' + result.status) }
  }
  if (result.ok === false) {
    return { ok: false, error: Error('Identity check returned not-ok') }
  }
  if (result.guest === true) return { ok: true, scope: 'guest' }
  for (const field of ['scope', 'account', 'id']) {
    if (Object.hasOwn(result, field)) {
      const normalized = normalizeIdentityScope(result[field])
      if (normalized) return { ok: true, scope: normalized }
      return { ok: false, error: Error('Invalid identity ' + field) }
    }
  }
  return { ok: false, error: Error('Missing identity field') }
}

// Bounded session-change identity recheck controller (#27781).
// Serializes probes behind a single in-flight promise lock and enforces a
// minIntervalMs cooldown on ambient triggers (visibility/focus/online).
// Explicit force:true bypasses the cooldown only for real scope-signal events
// (such as cross-tab storage broadcasts) and still serializes behind the lock.
export function createIdentityWatcher({
  initialScope = 'guest',
  probe,
  minIntervalMs = 5000,
  now = () => Date.now(),
  onScopeChange,
  onTransientError,
  onStateChange,
} = {}) {
  if (typeof probe !== 'function') throw TypeError('probe must be a function')
  const intervalMs = Number.isFinite(minIntervalMs) && minIntervalMs >= 0 ? minIntervalMs : 5000
  let currentScope = normalizeIdentityScope(initialScope) ?? 'guest'
  let status = 'idle'
  let privateControlsLocked = false
  let consecutiveFailures = 0
  let lastReason = null
  let lastProbeAt = null
  let disposed = false
  let inFlight = null
  let pendingForceReason = null
  let pendingFollowUp = null
  let probes = 0
  let coalesced = 0
  let transientErrors = 0
  let scopeChanges = 0

  function metrics() {
    return { probes, coalesced, transientErrors, scopeChanges, lastProbeAt }
  }
  function state() {
    return {
      scope: currentScope,
      status,
      privateControlsLocked,
      consecutiveFailures,
      lastReason,
      lastProbeAt,
      disposed,
      inFlight: Boolean(inFlight),
    }
  }
  function emitState() {
    try { onStateChange?.(state()) } catch { /* Listener errors must not stall the lock. */ }
  }
  function disposedResult() {
    return {
      scope: currentScope,
      status: 'disposed',
      changed: false,
      coalesced: false,
      transient: false,
      locked: privateControlsLocked,
      skipped: true,
      disposed: true,
    }
  }

  function executeProbe(safeReason, force) {
    if (disposed) return Promise.resolve(disposedResult())
    lastProbeAt = now()
    lastReason = safeReason
    probes += 1
    if (force) privateControlsLocked = true
    status = 'checking'
    emitState()

    const run = (async () => {
      let raw
      try {
        raw = await probe(safeReason)
      } catch (err) {
        if (disposed) return disposedResult()
        transientErrors += 1
        consecutiveFailures += 1
        status = 'transient'
        privateControlsLocked = true
        emitState()
        onTransientError?.({ error: err, reason: safeReason, consecutiveFailures, scope: currentScope })
        return {
          scope: currentScope,
          status: 'transient',
          changed: false,
          coalesced: false,
          transient: true,
          locked: true,
          error: err,
          skipped: false,
          disposed: false,
        }
      }
      if (disposed) return disposedResult()
      const parsed = parseIdentityProbe(raw)
      if (!parsed.ok) {
        transientErrors += 1
        consecutiveFailures += 1
        status = 'transient'
        privateControlsLocked = true
        emitState()
        onTransientError?.({ error: parsed.error, reason: safeReason, consecutiveFailures, scope: currentScope })
        return {
          scope: currentScope,
          status: 'transient',
          changed: false,
          coalesced: false,
          transient: true,
          locked: true,
          error: parsed.error,
          skipped: false,
          disposed: false,
        }
      }
      const nextScope = parsed.scope
      if (nextScope !== currentScope) {
        const from = currentScope
        currentScope = nextScope
        scopeChanges += 1
        consecutiveFailures = 0
        status = 'changed'
        privateControlsLocked = true
        emitState()
        onScopeChange?.({ from, to: nextScope, reason: safeReason })
        return {
          scope: currentScope,
          from,
          to: nextScope,
          status: 'changed',
          changed: true,
          coalesced: false,
          transient: false,
          locked: true,
          skipped: false,
          disposed: false,
        }
      }
      consecutiveFailures = 0
      if (scopeChanges === 0) {
        privateControlsLocked = false
        status = 'ok'
      } else {
        privateControlsLocked = true
        status = 'changed'
      }
      emitState()
      return {
        scope: currentScope,
        status,
        changed: false,
        coalesced: false,
        transient: false,
        locked: privateControlsLocked,
        skipped: false,
        disposed: false,
      }
    })()

    inFlight = run
    run.finally(() => {
      if (inFlight === run) inFlight = null
    })
    return run
  }

  function check(reason = 'check', opts = {}) {
    if (disposed) return Promise.resolve(disposedResult())
    const safeReason = typeof reason === 'string' && reason ? reason : 'check'
    const force = opts?.force === true

    if (pendingFollowUp) {
      coalesced += 1
      if (force) {
        privateControlsLocked = true
        lastReason = safeReason
        pendingForceReason = safeReason
        emitState()
      }
      return pendingFollowUp
    }

    if (inFlight) {
      if (force) {
        privateControlsLocked = true
        lastReason = safeReason
        pendingForceReason = safeReason
        emitState()
        pendingFollowUp = inFlight.then(() => {
          const nextReason = pendingForceReason
          pendingForceReason = null
          pendingFollowUp = null
          if (disposed || !nextReason) {
            coalesced += 1
            return disposed ? disposedResult() : {
              scope: currentScope,
              status,
              changed: false,
              coalesced: true,
              transient: status === 'transient',
              locked: privateControlsLocked,
              skipped: true,
              disposed: false,
            }
          }
          return executeProbe(nextReason, true)
        })
        return pendingFollowUp
      }
      // If connectivity returns during a failing focus/visibility probe,
      // wait for its result. Count the trigger only once, when we know
      // whether it reused this result or needs a fresh check.
      if (safeReason === 'online' && lastReason !== 'online') {
        return inFlight.then(result => {
          if (result.transient) return check('online')
          coalesced += 1
          return result
        })
      }
      coalesced += 1
      return inFlight
    }

    const elapsed = lastProbeAt === null ? Infinity : now() - lastProbeAt
    // A brief offline foreground visit can lock the private controls. One
    // reconnect probe can recover before cooldown, but repeated online events
    // after a failed reconnect must still be throttled.
    const reconnect = safeReason === 'online' && status === 'transient' && lastReason !== 'online'
    if (!force && !reconnect && elapsed >= 0 && elapsed < intervalMs) {
      coalesced += 1
      return Promise.resolve({
        scope: currentScope,
        status,
        changed: false,
        coalesced: true,
        transient: status === 'transient',
        locked: privateControlsLocked,
        skipped: true,
        disposed: false,
      })
    }

    return executeProbe(safeReason, force)
  }

  function notifyStorage(key) {
    if (disposed) return Promise.resolve(disposedResult())
    if (!isIdentityStorageKey(key)) {
      return Promise.resolve({
        scope: currentScope,
        status,
        changed: false,
        coalesced: false,
        transient: status === 'transient',
        locked: privateControlsLocked,
        skipped: true,
        disposed: false,
        ignored: true,
      })
    }
    const label = key === null ? 'storage:clear' : 'storage:' + key
    return check(label, { force: true })
  }

  function dispose() {
    if (disposed) return
    disposed = true
    pendingForceReason = null
    pendingFollowUp = null
    status = 'disposed'
    emitState()
  }

  return { check, notifyStorage, state, metrics, dispose }
}
