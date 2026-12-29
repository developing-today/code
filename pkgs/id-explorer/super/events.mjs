import {appendJump,appendSave,appendUndo,canUndo,createThemeDag,listThemeHistory,resolveThemeNode} from './theme-dag.mjs'
import {renderCardTable} from './cards.mjs'

// Only the decoration changes. Seats, tables, collision and interactions come
// from the permanent hotel plan. These integer slots are part of the wire format.
const regular=[0,0,0,0],house=[0,0,0]
const tableOptions=[
  ['Seats','House','Wine','Jade','Plum','Gold'],
  ['Table linen','House','Wine','Jade','Plum','Gold'],
  ['Centerpiece','House','Tea','Flowers','Lantern','Clear'],
  ['Rug','House','Wine','Jade','Plum','Gold']
]
const festivalOptions=[
  ['Floor plan','House','Dance square','Lantern promenade','Observatory'],
  ['Accent','Wine','Jade','Plum','Gold'],
  ['Hall tables','Follow plan','Tea','Flowers','Lantern']
]
export const isDecor=k=>typeof k==='string'&&(k==='festival'||/^booth[0-8]$/.test(k))
export function validDecor(k,v) {
  if(!isDecor(k)||!Array.isArray(v))return false
  const options=k==='festival'?festivalOptions:tableOptions
  return v.length===options.length && Object.keys(v).length===options.length &&
    options.every((row,i)=>Number.isInteger(v[i]) && v[i]>=0 && v[i]<row.length-1)
}
const hall=k=>typeof k==='string'&&/^booth[6-8]$/.test(k)
export const isHallBooth=hall
export function decorOptionCount(key) {
  if(!isDecor(key))return 0
  return key==='festival'?festivalOptions.length:tableOptions.length
}
export function defaultDecor(key) {
  if(!isDecor(key))return null
  return [...(key==='festival'?house:regular)]
}
export function normalizeDecor(key,value) {
  if(!isDecor(key))return null
  return validDecor(key,value)?[...value]:defaultDecor(key)
}
export function serves(o,key) {
  if(!o||typeof o!=='object')return false
  return (o.kind==='cards'||o.kind==='table')&&isDecor(key)&&
    (key==='festival'?hall(o.booth):o.booth===key)
}

// Device preferences are independent of the revisioned public fixture cache.
// Never touch localStorage from the animation loop after the first read.
const viewers=new WeakMap()
function preferences(api) {
  if(!viewers.has(api)){
    const saved=api.local?.('events.v1',{})||{}
    const local=new Map(),preview=new Map(),dags=new Map()
    for(const k of ['festival',...Array.from({length:9},(_,i)=>'booth'+i)])
      if(validDecor(k,saved[k]))local.set(k,saved[k])
    viewers.set(api,{local,preview,dags})
  }
  return viewers.get(api)
}
function getDag(view,api,key){
  if(!view.dags.has(key)){
    view.dags.set(key,createThemeDag({payload:[...design(api,key)],actor:'initial',at:0}))
  }
  return view.dags.get(key)
}
export function themeHistory(api,key){
  const view=preferences(api)
  return listThemeHistory(getDag(view,api,key))
}
export function barThemeDag(api,key){
  const view=preferences(api)
  return getDag(view,api,key)
}
export {renderCardTable}
const fallback=k=>k==='festival'?house:regular
function shared(api,k){
  const v=api.read(k,null)
  return validDecor(k,v)?v:fallback(k)
}
export function design(api,key){
  const {local,preview}=preferences(api)
  return preview.get(key)??local.get(key)??shared(api,key)
}
export function keep(api,key,value){
  if(!isDecor(key)||value!==null&&!validDecor(key,value))return false
  let view,local
  try{
    view=preferences(api)
    local=new Map(view.local)
    if(value===null)local.delete(key)
    else local.set(key,[...value])
    const data=Object.fromEntries(local)
    if(api.save('events.v1',data)===false)return false
    if(JSON.stringify(api.local('events.v1',null))!==JSON.stringify(data))return false
  }catch{return false}
  view.local=local
  view.preview.delete(key)
  return true
}
const colors=['','wine','teal','plum','gold']
function theme(api,key){
  const own=design(api,key)
  if(!hall(key)||own.some(Boolean))return own
  const [layout,accent,center]=design(api,'festival')
  if(!layout&&!center)return own
  const ink=accent+1
  return [ink,ink,center||[0,1,3,2][layout],ink]
}
export function boothTone(api,o,slot,fallbackTone) {
  if(!o||!o.booth)return fallbackTone
  return colors[theme(api,o.booth)[slot]]||fallbackTone
}

// Paint only within the existing top of a table. The card deck is drawn last.
export function setting(api,p,o,rect) {
  if(!o||!o.booth)return false
  const [,cloth,center]=theme(api,o.booth)
  if(!cloth&&!center)return false
  const color=p[colors[cloth]]||p.maple
  if(cloth){
    rect(-54,-49,108,46,color)
    rect(-54,-49,108,3,p.ivory)
    for(const u of [-48,44]){
      rect(u,-49,4,46,p.ivory)
      for(let i=0;i<5;i++)rect(u,-44+i*8,4,4,p.honey)
    }
  }
  // Card booths use the sides of the table so the deck stays usable and visible.
  const sites=o.kind==='cards'?[-43,43]:[0]
  for(const x of sites) {
    if(center===1) {
      rect(x-8,-26,16,6,p.wood)
      rect(x-7,-31,14,8,p.ivory)
      rect(x-5,-30,10,3,p.maple)
      rect(x+7,-30,3,5,p.ivory)
      rect(x-4,-37,2,4,p.mint)
    }else if(center===2){
      rect(x-5,-28,10,12,p.pine)
      rect(x-7,-28,14,4,p.mint)
      for(let j=-1;j<=1;j++){
        rect(x+j*4,-39,2,11,p.lime)
        const y=j?-36:-42
        rect(x+j*6-3,y,8,6,j?p.rose:p.ivory)
        rect(x+j*6,y+1,3,3,p.gold)
      }
    }else if(center===3){
      rect(x-8,-39,16,23,p.ink)
      rect(x-6,-36,12,16,p.peach)
      rect(x-3,-36,6,16,p.gold)
      rect(x-6,-31,12,2,p.ivory)
      rect(x-3,-43,6,4,p.ink)
    }
  }
  // For a plain clothed table the existing book and cup are still visible.
  return center!==0
}

// Fixed floor art, underneath all furniture, balls and avatars. A motion-free
// layout remains readable in a reduced-motion session and on a low-power phone.
export function hallFloor(c,p,layout,visible) {
  const [plan,accent]=layout
  if(!plan||!visible(1880,3900,1120,1770))return
  const color=p[colors[accent+1]]
  const trim=[p.rose,p.mint,p.violet,p.honey][accent]
  c.save()
  c.translate(1880,3900)
  const rect=(x,y,w,h,col)=>{c.fillStyle=col;c.fillRect(x,y,w,h)}
  const star=(x,y,r)=>{
    rect(x-r,y-2,2*r,4,trim)
    rect(x-2,y-r,4,2*r,p.ivory)
    rect(x-4,y-4,8,8,p.gold)
  }
  if(plan===1) {
    rect(-330,-292,660,584,p.ink)
    rect(-323,-285,646,570,trim)
    rect(-317,-279,634,558,p.dark)
    for(let x=-6;x<6;x++)for(let y=-5;y<5;y++){
      rect(x*52+2,y*54+2,48,50,[color,p.stone,p.plum,p.teal][(x+y+12)%4])
      if((x-y)%3===0)star(x*52+26,y*54+27,8)
    }
  } else if(plan===2) {
    for(const [width,col] of [[318,p.ink],[308,p.honey],[298,color],[276,trim],[268,color]])rect(-width/2,-816,width,1632,col)
    for(let i=-6;i<=6;i++) {
      c.save()
      c.translate(0,i*125)
      c.rotate(Math.PI/4)
      rect(-38,-38,76,76,trim)
      rect(-32,-32,64,64,p.dark)
      star(0,0,25)
      c.restore()
      for(const x of [-114,114]) {
        rect(x-10,i*125-16,20,32,p.ink)
        rect(x-8,i*125-12,16,24,p.peach)
        rect(x-3,i*125-12,6,24,p.gold)
      }
    }
  } else {
    c.scale(1,.84)
    c.fillStyle=p.dark
    for(const r of [420,404,308,196,80]) {
      c.beginPath();c.arc(0,0,r,0,Math.PI*2)
      if(r===420)c.fill()
      c.lineWidth=r===420?8:3
      c.strokeStyle=r===420?color:trim
      c.stroke()
    }
    for(let j=0;j<24;j++){
      c.rotate(Math.PI/12)
      star(0,404,j%3?6:13)
      star(0,[244,130,351,328][j%4],j%3?4:11)
    }
    star(0,0,46)
  }
  c.restore()
}

const same=(a,b)=>a.length===b.length&&a.every((n,i)=>n===b[i])
function node(parent,tag,text='') {
  const el=document.createElement(tag)
  el.textContent=text
  parent.append(el)
  return el
}
// Use the actual floor renderer for the swatch. Draw only the selected tables.
function sample(canvas,hotel,table,festival) {
  const c=canvas.getContext('2d')
  if(!c)return
  const [x,y,w,h]=festival?[1900,3900,2240,1960]:[table.x,table.y-12,394,286]
  const scale=Math.min(canvas.width/w,canvas.height/h)
  c.setTransform(scale,0,0,scale,canvas.width/2-x*scale,canvas.height/2-y*scale)
  c.imageSmoothingEnabled=false
  hotel.draw(c,x,y,canvas.width/scale,canvas.height/scale)
  const seats=hotel.objects.filter(o=>festival?hall(o.booth):o.booth===table.booth)
  for(const o of seats.sort((a,b)=>a.y-b.y))hotel.paint(c,o)
}
export function decorate(api,table,hotel,festival=false) {
  const key=festival?'festival':table.booth
  if(!serves(table,key))return
  const view=preferences(api)
  const panel=api.panel(festival?'Festival hall':hall(key)?'Hall table':'South bar booth')
  const status=node(panel,'p',view.local.has(key)?'You have a personal look here.':'You are seeing the shared look.')
  status.setAttribute('role','status')
  let draft=[...design(api,key)],submitting=false,timer
  const base=shared(api,key)
  const swatch=node(panel,'canvas')
  swatch.width=festival?640:394
  swatch.height=festival?560:286
  swatch.style.cssText='display:block;max-width:100%;height:auto;max-height:24dvh;object-fit:contain;margin:6px auto'
  swatch.setAttribute('role','img')
  function preview(){
    swatch.setAttribute('aria-label',options.map((row,i)=>row[0]+' · '+row[1+draft[i]]).join(', '))
    sample(swatch,hotel,table,festival)
  }
  const options=festival?festivalOptions:tableOptions
  const group=node(panel,'div')
  group.style.cssText='display:grid;grid-template-columns:repeat(auto-fit,minmax(min(160px,100%),1fr));gap:12px'
  const inputs=options.map(([title,...labels],index)=>{
    const label=node(group,'label',title)
    const select=node(label,'select')
    select.style.cssText='display:block;width:100%;margin-top:5px;min-height:44px'
    labels.forEach((s,i)=>{node(select,'option',s).value=String(i)})
    select.value=String(draft[index])
    select.onchange=()=>{
      const raw=select.value
      if(typeof raw!=='string'||!/^\d+$/.test(raw)){
        select.value=String(draft[index])
        return
      }
      const next=[...draft]
      next[index]=Number(raw)
      if(!validDecor(key,next)){
        select.value=String(draft[index])
        return
      }
      draft=next
      view.preview.set(key,[...draft])
      preview()
      status.textContent='Preview only. Close to discard.'
    }
    return select
  })
  preview()
  const btn=(text,fn)=>{
    const b=node(panel,'button',text)
    b.type='button'
    b.onclick=fn
    return b
  }
  node(panel,'small',festival?'The floor design and default hall tables change together. Custom tables keep their look.':'House settings follow the room. No furniture moves.')
  function reset(value) {
    draft=[...value]
    inputs.forEach((select,i)=>{select.value=String(value[i])})
    view.preview.set(key,draft)
    preview()
  }
  function recordSave(value,actor){
    const cur=getDag(view,api,key)
    const resolved=resolveThemeNode(cur)
    if(resolved.ok&&same(resolved.payload,value))return cur
    const next=appendSave(cur,{payload:[...value],actor,at:Date.now()})
    view.dags.set(key,next)
    return next
  }
  const historyBox=node(panel,'div')
  historyBox.setAttribute('aria-label','Theme history timeline')
  historyBox.style.cssText='display:flex;flex-wrap:wrap;gap:6px;margin:8px 0'
  let undoBtn
  function applyLook(value,message){
    draft=[...value]
    inputs.forEach((select,i)=>{select.value=String(value[i])})
    view.preview.set(key,draft)
    preview()
    status.textContent=message
    renderHistory()
  }
  function renderHistory(){
    const dag=getDag(view,api,key)
    if(undoBtn)undoBtn.disabled=submitting||!canUndo(dag)
    historyBox.replaceChildren?.()
    const entries=listThemeHistory(dag)
    if(entries.length<2)return
    for(const entry of entries.slice(0,8)){
      const label=(entry.isHead?'● ':'')+entry.kind+' '+entry.id.slice(-5)+
        (entry.payload?' ['+entry.payload.join(',')+']':'')
      const jump=node(historyBox,'button',label)
      jump.type='button'
      jump.disabled=submitting||entry.isHead
      jump.setAttribute('aria-pressed',String(entry.isHead))
      jump.onclick=()=>{
        const nextDag=appendJump(getDag(view,api,key),{targetId:entry.id,actor:'device',at:Date.now()})
        view.dags.set(key,nextDag)
        const res=resolveThemeNode(nextDag)
        if(res.ok)applyLook(res.payload,'Jumped to '+entry.kind+' '+entry.id.slice(-5)+'. Save or share to apply.')
      }
    }
  }
  btn('Preview house',()=>{reset(fallback(key));status.textContent='House preview. Save or share to apply.'})
  undoBtn=btn('Undo',()=>{
    const cur=getDag(view,api,key)
    if(!canUndo(cur))return
    const nextDag=appendUndo(cur,{actor:'device',at:Date.now()})
    view.dags.set(key,nextDag)
    const res=resolveThemeNode(nextDag)
    if(res.ok)applyLook(res.payload,'Undid to '+res.nodeId.slice(-5)+'. Save or share to apply.')
  })
  btn('Keep on device',()=>{
    if(!keep(api,key,draft)){
      status.textContent='Could not save on this device. Check browser storage.'
      return
    }
    recordSave(draft,'device')
    api.close()
    api.say('Personal look saved')
  })
  btn('Show shared',()=>{
    if(keep(api,key,null))api.close()
    else status.textContent='Could not save on this device. Check browser storage.'
  })
  function lock(active) {
    clearTimeout(timer)
    submitting=active
    for(const input of group.querySelectorAll('select'))input.disabled=active
    for(const b of panel.querySelectorAll('button'))b.disabled=active
    publish.disabled=active||!api.writable(key)||!same(base,shared(api,key))
    if(undoBtn)undoBtn.disabled=active||!canUndo(getDag(view,api,key))
  }
  const publish=btn('Share with room',()=>{
    if(!api.writable(key))return
    if(!same(base,shared(api,key))){
      status.textContent='Someone changed this look. Choose Show shared to review.'
      return
    }
    lock(true)
    if(!api.write(key,[...draft])){
      lock(false)
      status.textContent='Could not submit. Keep your look on this device.'
      return
    }
    if(submitting){
      status.textContent='Waiting for the room…'
      timer=setTimeout(()=>{
        lock(false)
        status.textContent='Update unconfirmed. Check the room or keep this look on your device.'
      },10000)
    }
  })
  renderHistory()
  lock(false)
  if(!api.online())node(panel,'small','Offline · Keep on device remains available.')
  if(hall(table.booth))btn(festival?'Dress this table':'Festival hall',()=>decorate(api,table,hotel,!festival))
  if(table.kind==='cards')btn('Bar cards',()=>renderCardTable(api,table))
  api.watch(key,value=>{
    const writable=api.writable(key),online=api.online()
    if(submitting) {
      if(!writable&&online)return
      lock(false)
      if(!online){
        status.textContent='Connection lost. Keep this look on your device or retry when online.'
        return
      }
      if(validDecor(key,value)&&same(value,draft)){
        recordSave(value,'room')
        if(view.local.has(key)&&!keep(api,key,null)){
          status.textContent='Shared look updated. Could not remove the personal override.'
          return
        }
        api.close()
        api.say('Shared look updated')
      }else status.textContent='The room changed. Show shared to review.'
    }else{
      publish.disabled=!writable||!same(base,shared(api,key))
      if(!online)status.textContent='Offline · Keep on device remains available.'
      else if(!same(base,shared(api,key)))status.textContent='The room changed. Show shared to review.'
      else if(!writable)status.textContent='Cannot share right now. Keep on device remains available.'
      else status.textContent=view.preview.has(key)?'Preview only. Close to discard.':view.local.has(key)?'You have a personal look here.':'You are seeing the shared look.'
    }
  })
  api.onClose(()=>{clearTimeout(timer);view.preview.delete(key)})
}
