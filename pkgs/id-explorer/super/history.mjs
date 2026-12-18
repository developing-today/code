// Personal route journal. Public chat and authenticated world decisions have
// their own logs. Never pass arbitrary UI text to the private save endpoint.
const prefix = 'super/route/v1/'
const maxEvents = 128, maxPages = 256, maxBytes = 512 * 1024
const encoder = new TextEncoder()
const asBytes = value => encoder.encode(JSON.stringify(value))
const account = id => typeof id === 'string' && /^u-[0-9a-f]{64}$/.test(id)
const token = s => typeof s === 'string' && /^[a-zA-Z0-9_ .:/-]{1,64}$/.test(s)
const numbers = ['x','y','tick','ms','dx','dy','jump','drunk','seed','score','volume','speed','angle','power','n']
const flags = ['run','fast','down','held','pressed','jump','muted','reducedMotion','paused','enabled','sound']
const labels = ['game','action','room','phase','emote','kind','direction','theme','mode','button','difficulty','control','version']
export function sample(type, data, player, seq, at, online) {
  const e = {seq,at,type:token(type) ? type : 'event',offline:!online}
  if (!data || typeof data !== 'object') data = {}
  if(e.type==='input' && data.action==='stick')data={action:'stick',dx:data.x,dy:data.y}
  for (const k of numbers) {
    const v = data[k] ?? (k === 'x' || k === 'y' ? player[k] : undefined)
    if (Number.isFinite(v)) e[k] = v
  }
  if (e.type === 'chat') return e
  if(e.type==='input' && ['down','up'].includes(data.phase) && ['w','a','s','d','x',' ','shift','enter','escape'].includes(data.key))
    e.control=data.key===' '?'space':data.key
  if(e.type==='settings' && ['audio','reducedMotion','hide'].includes(data.key) && typeof data.value==='boolean') {
    e.kind=data.key
    e.enabled=data.value
  }
  if ((e.type==='fixture' || data.action==='interact') && token(data.key)) e.kind=data.key
  if (data.action==='gesture' && ['wave','dance','♥','★','☕','♫','trophy'].includes(data.value)) e.emote=data.value
  for (const k of flags) if (typeof data[k] === 'boolean') e[k] = data[k]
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

export function decodePage(bytes, name, graph) {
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
  return data.events
}

const options = {method:'POST',mode:'same-origin',redirect:'error',cache:'no-store',credentials:'same-origin',referrerPolicy:'origin'}
export async function owner() {
  // Never fall back to the public host when a different destination was requested.
  if (location.search || window.parent !== window) return 'guest'
  try {
    const res = await fetch('/try/store/save-session',{...options,headers:{'content-type':'application/json'},
      signal:AbortSignal.timeout(5000),body:'{"op":"status"}'})
    const id = res.ok && (await res.json()).account
    if (account(id)) return id
  } catch { /* Start a local journal when offline. */ }
  return 'guest'
}

export async function privatePage(id, command, body, send=fetch) {
  if (!account(id)) throw Error('Sign in for private backups')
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
export function memoryPages(limit=maxPages) {
  let rows = [], next = 0
  return {
    volatile:true,
    add(row) { rows.push({...row,key:++next}); if(rows.length>limit) return rows.shift().pending },
    read(before=Infinity) { return rows.filter(r=>r.key<before).at(-1) },
    pending() { return rows.find(r=>r.pending) },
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
  return {
    add(row) {
      return use(true,s=>{
        const oldest = {}
        const add = s.add(row)
        add.onsuccess = () => {
          if (add.result<=maxPages) return
          const get = s.get(add.result-maxPages)
          get.onsuccess = () => {
            oldest.result = get.result?.pending
            s.delete(add.result-maxPages)
          }
        }
        return oldest
      })
    },
    async read(before) {
      return (await use(false,s=>s.openCursor(before ? IDBKeyRange.upperBound(before,true) : null,'prev')))?.value
    },
    pending:()=>use(false,s=>s.index('pending').get(1)),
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
  const run = crypto.randomUUID()
  let seq=0, events=[], status='', busy=false, closed=false, generation=0
  const ready = (async()=>{
    const id = await owner()
    const db = await database(id).catch(()=>memoryPages())
    const codec = await import('../graph/pack.mjs').catch(()=>null)
    return {id,db,codec}
  })()
  const enabled = id => account(id) && api.local('history-cloud-'+id,false) === true
  async function sync() {
    if (busy || !api.online()) return
    busy = true
    try {
      const {db,id} = await ready
      const start = generation
      for (let i=0;i<4 && enabled(id) && start===generation && api.online();i++) {
        if (!await uploadOne(db,id)) break
        status = 'Saved privately'
      }
    } catch (err) { status = err.message+' · upload pending' }
    finally { busy=false }
  }
  let writing = Promise.resolve()
  function flush() {
    if (events.length) {
      const batch = events
      events = []
      writing = writing.then(async()=>{
        const {id,db,codec} = await ready
        const bytes = encodePage({run,events:batch},codec)
        if (bytes.length>maxBytes) throw Error('Page too large')
        const evicted = await db.add({name:pageName(run,batch),bytes,pending:Number(enabled(id))})
        if (evicted) api.say('Oldest unsent page expired from this device')
      }).catch(err=>{status=err.message;api.say('Could not cache this route')})
    }
    return writing
  }
  function log(type,data) {
    if (closed) return
    events.push(sample(type,data,api.player,++seq,Date.now(),api.online()))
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
    let cancel=false, tick, revision=0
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
    function play(rows) {
      clearTimeout(tick)
      view.replaceChildren()
      const canvas=node(view,'canvas')
      canvas.width=640;canvas.height=240
      canvas.style.cssText='width:100%;max-height:35vh;object-fit:contain;background:#092031;border-radius:12px'
      const ctx=canvas.getContext('2d')
      const info=node(view,'div')
      const slider=node(view,'input')
      slider.type='range';slider.min='0';slider.max=String(rows.length-1);slider.style.width='100%'
      slider.setAttribute('aria-label','Event number')
      const points=rows.filter(e=>Number.isFinite(e.x)&&Number.isFinite(e.y))
      const xs=points.map(e=>e.x),ys=points.map(e=>e.y)
      const left=Math.min(...xs), top=Math.min(...ys)
      const width=Math.max(...xs)-left,height=Math.max(...ys)-top
      const scale=Math.min(580/Math.max(1,width),180/Math.max(1,height))
      let i=0, playing=false, rally
      function draw() {
        const e=rows[i]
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
      }
      function pause(){clearTimeout(tick);playing=false;toggle.textContent='Play'}
      function advance(){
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
      const {db,id,codec}=await ready
      if(saveCurrent)await flush()
      const row=await db.read(before)
      if(cancel||revision!==v)return
      clearTimeout(tick)
      view.replaceChildren();nav.replaceChildren()
      note.textContent=(db.volatile?'Memory only · ':'')+(row?'* Offline · movement and actions. ':'No more local pages. ')+status
      if(row) {
        play(decodePage(row.bytes,row.name,codec))
        if(await db.read(row.key)) button(nav,'Older',()=>localPage(row.key))
      }
      if(before)button(nav,'Latest',()=>localPage())
      if (account(id)) button(nav,'Private archive',()=>cloudPage(prefix))
    }
    async function cloudPage(cursor) {
      const v=++revision
      const {id,codec}=await ready
      const {items,cursor:next}=await privatePage(id,{op:'list',cursor})
      if(cancel||revision!==v)return
      clearTimeout(tick)
      view.replaceChildren();nav.replaceChildren()
      note.textContent='Private archive · select a route'
      for(const item of items) {
        if(item.deleted || !item.name.startsWith(prefix) || item.size>maxBytes) continue
        const {name,rev}=item
        const line=node(view,'div')
        button(line,new Date(item.updated).toLocaleString(),async()=>{
          const bytes=await privatePage(id,{op:'read',name,rev})
          if(cancel||revision!==v)return
          play(decodePage(bytes,name,codec))
          button(nav,'Back to archive',()=>cloudPage(cursor))
        })
        button(line,'Delete',async b=>{
          if(b.textContent!=='Confirm delete') {b.textContent='Confirm delete';return}
          await privatePage(id,{op:'remove',name,base:rev})
          line.remove()
        })
      }
      if(!view.childElementCount)node(view,'p','No recordings here.')
      if(next?.startsWith(prefix))button(nav,'Older',()=>cloudPage(next))
      button(nav,'This device',()=>localPage())
    }
    ready.then(async({id,db})=>{
      if(cancel)return
      if(account(id)) {
        const label=()=>enabled(id)?'Pause private backup':'Back up new routes privately'
        button(tools,label(),async b=>{
          await flush()
          api.save('history-cloud-'+id,!enabled(id))
          b.textContent=label()
          if(enabled(id))void sync()
        })
      } else node(tools,'small','Guest journal on this browser. Open Super signed in for private backups.')
      button(tools,'Clear local journal',async b=>{
        if(b.textContent!=='Confirm local clear'){b.textContent='Confirm local clear';return}
        generation++
        events=[]
        await writing
        await db.clear()
        b.textContent='Clear local journal'
        status='Private archive unchanged.'
        await localPage(undefined,false)
      })
      await localPage()
    }).catch(err=>{note.textContent=err.message})
  }
  return {log,show,flush,stop}
}
