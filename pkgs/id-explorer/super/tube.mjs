// North freight floor. Grid Y grows north, world Y grows south.
export const WAREHOUSE_W = 2176, WAREHOUSE_H = 1792
export const WAREHOUSE_HALF_W = WAREHOUSE_W / 2, WAREHOUSE_HALF_H = WAREHOUSE_H / 2
export const ENTRY_IRIS_OFFSET = 112
const W = WAREHOUSE_W, H = WAREHOUSE_H, HALF_W = WAREHOUSE_HALF_W, HALF_H = WAREHOUSE_HALF_H
const BANK = 24, MAX = 2 ** 31 - 1, LEG_SEC = 5.1, LEG_MS = LEG_SEC * 1000
const MAP_SCALE = 0.15
const key = ({x,y}) => x + ',' + y
export const dot = ({x,y}) => x + '. ' + y + '.'
const dist = (a,b) => Math.hypot(a.x-b.x,a.y-b.y)
const clamp = t => Math.min(1,Math.max(0,t))
const smooth = t => clamp(t)**2 * (3-2*clamp(t))
const cell = (x,y) => ({x:Math.max(0,Math.round(x/W)),y:Math.max(0,Math.round(-y/H))})
const entry = p => !(p.x%4 || p.y%4)
const validPt = p => !!p && Number.isFinite(p.x) && Number.isFinite(p.y) && address(p.x,p.y)
// Word-boundary wrapping/truncation so cabinet marquees and map labels never chop mid-word.
export function fitLabel(text, maxChars = 12, maxLines = 1) {
  const clean = String(text ?? '').trim().replace(/\s+/g, ' ')
  if (!clean) return []
  const cap = Math.max(2, Math.floor(maxChars))
  const linesLimit = Math.max(1, Math.floor(maxLines))
  const trunc = word => word.length > cap ? word.slice(0, cap - 1) + '…' : word
  const words = clean.split(' ')
  const lines = []
  let current = ''
  for (let i = 0; i < words.length; i++) {
    const word = words[i]
    if (!current) {
      current = trunc(word)
    } else if (current.length + 1 + word.length <= cap) {
      current += ' ' + word
    } else if (lines.length + 1 < linesLimit) {
      lines.push(current)
      current = trunc(word)
    } else {
      // Last line full: keep whole word prefix with ellipsis if more words remain.
      lines.push(current.length < cap ? current + '…' : current.slice(0, cap - 1) + '…')
      return lines
    }
  }
  if (current) lines.push(current)
  return lines
}
// Pure case-insensitive search matcher for Warehouse kiosk entries.
export function matchesWarehouseQuery(entry, needle) {
  const q = String(needle ?? '').trim().toLowerCase()
  if (!q) return true
  if (!entry || typeof entry !== 'object') return false
  const fields = []
  const add = v => {
    if (typeof v === 'string') {
      if (v) fields.push(v)
    } else if (typeof v === 'number' && Number.isFinite(v)) {
      fields.push(String(v))
    }
  }
  add(entry.title)
  add(entry.id)
  if (typeof entry.address === 'string') add(entry.address)
  else if (validPt(entry.address)) add(dot(entry.address))
  add(entry.slot)
  add(entry.primaryGenre)
  if (Array.isArray(entry.genres)) {
    for (const g of entry.genres) add(g)
  }
  for (const f of fields) {
    if (f.toLowerCase().includes(q)) return true
  }
  return false
}
// Normalize registered walk-in collection (object map, array, Set) to unique valid entry coords.
function listWalkIns(registeredWalkIns) {
  const raw = Array.isArray(registeredWalkIns)
    ? registeredWalkIns
    : registeredWalkIns instanceof Set
      ? [...registeredWalkIns]
      : registeredWalkIns && typeof registeredWalkIns === 'object'
        ? Object.values(registeredWalkIns)
        : []
  const seen = new Set(), out = []
  for (const item of raw) {
    const p = validPt(item)
    if (!p || !entry(p)) continue
    const k = key(p)
    if (seen.has(k)) continue
    seen.add(k)
    out.push(p)
  }
  return out
}
// Closest discovered/registered walk-in routing: iris-to-iris trips always route
// underground to the closest known walk-in first, then lift out to the target iris.
export function routeTrip(fromIris, toDest, registeredWalkIns) {
  const from = validPt(fromIris), to = validPt(toDest)
  if (!from || !to) return []
  const fromIsIris = fromIris?.kind === 'iris' || !entry(from)
  const walkIns = listWalkIns(registeredWalkIns)
  const walkInSet = new Set(walkIns.map(key))
  const toIsRegisteredWalkIn = toDest?.kind !== 'iris' && entry(to) && walkInSet.has(key(to))
  if (!fromIsIris) {
    // Direct walk-in tube dispatch.
    if (key(from) === key(to) && toDest?.kind === 'tube') return []
    return [{from, to, fromKind:'tube', toKind:'iris', returning:false, underground:false}]
  }
  if (toIsRegisteredWalkIn) {
    // Direct underground return to a registered walk-in.
    return [{from, to, fromKind:'iris', toKind:'tube', returning:true, underground:true}]
  }
  // Iris-to-iris (or iris-to-unregistered): stop over at the closest registered walk-in.
  if (!walkIns.length) return []
  if (key(from) === key(to) && toDest?.kind !== 'tube') return []
  let via = walkIns[0], best = Math.hypot((via.x-from.x)*W,(via.y-from.y)*H)
  for (let i = 1; i < walkIns.length; i++) {
    const cand = walkIns[i]
    const d = Math.hypot((cand.x-from.x)*W,(cand.y-from.y)*H)
    if (d < best || (d === best && (cand.x < via.x || (cand.x === via.x && cand.y < via.y)))) {
      via = cand
      best = d
    }
  }
  return [
    {from, to:via, fromKind:'iris', toKind:'tube', returning:true, underground:true},
    {from:via, to, fromKind:'tube', toKind:'iris', returning:false, underground:false}
  ]
}
// Version 1 trip replay. An accepted start event contains the original feet
// (x,y) plus [serverMs,fromX,fromY,toX,toY,returnBit] (6 elements), or an optional
// stopover tuple [serverMs,fromX,fromY,viaX,viaY,toX,toY,returnBit] (8 elements)
// for iris -> walk-in -> iris trips. Sample at the desired clock in milliseconds
// until a finish, cancel, correction or leave supersedes it. No frame-by-frame
// coordinates or browser clocks enter the room log.
function approach(start,from,back) {
  const path=[]
  // Route around the map pedestal before entering the tube.
  if(!back && start.x>=from.x+79 && start.y>from.y+41) {
    const side=start.y>=from.y+73?116:26
    if(start.x>from.x+135)path.push({x:from.x+162,y:from.y+side})
    path.push({x:from.x+64,y:from.y+side})
  }
  path.push(from)
  return path
}
function flight(from,to,t,still) {
  if(still||t>=LEG_SEC) {
    const {x,y}=t<3.65?from:to
    return {x,y}
  }
  const across=smooth((t-1.17)/1.65),sign=Math.sign(to.x-from.x)||1
  return {
    x:from.x+(to.x-from.x)*across+sign*(90*smooth((t-.92)/.45)-180*across+90*smooth((t-3.38)/.48)),
    y:from.y+(to.y-from.y)*across-128*smooth((t-.36)/.88)+128*smooth((t-2.71)/.7)
  }
}
export function replayTrip(person,now,still=false) {
  if(!person||!Number.isFinite(person.x)||!Number.isFinite(person.y))
    return {x:Number.isFinite(person?.x)?person.x:0,y:Number.isFinite(person?.y)?person.y:0,moving:false,ride:null}
  if(!Number.isFinite(now)||!Array.isArray(person.trip))return person
  const len=person.trip.length
  if(len!==6&&len!==8)return person
  for(let i=0;i<len;i++)if(!Object.hasOwn(person.trip,i)||typeof person.trip[i]!=='number'||!Number.isFinite(person.trip[i]))return person
  const start=person.trip[0]
  if(now<start||now-start>120000)return person
  const fallback=()=>({x:person.x,y:person.y,moving:false,ride:null})
  const leg1From=len===6
    ? {x:person.trip[1],y:person.trip[2],kind:person.trip[5]?'iris':'tube'}
    : {x:person.trip[1],y:person.trip[2],kind:'iris'}
  const leg1To=len===6
    ? {x:person.trip[3],y:person.trip[4],kind:person.trip[5]?'tube':'iris'}
    : {x:person.trip[3],y:person.trip[4],kind:'tube'}
  const leg2=len===8
    ? {from:{x:person.trip[3],y:person.trip[4],kind:'tube'},to:{x:person.trip[5],y:person.trip[6],kind:'iris'}}
    : null
  if(!Number.isFinite(leg1To.x-leg1From.x)||!Number.isFinite(leg1To.y-leg1From.y))return fallback()
  if(leg2&&(!Number.isFinite(leg2.to.x-leg2.from.x)||!Number.isFinite(leg2.to.y-leg2.from.y)))return fallback()
  let left=(now-start)*.22,point=person
  for(const next of approach(person,leg1From,leg1From.kind==='iris')) {
    const d=dist(next,point)
    if(!Number.isFinite(d))return fallback()
    if(left<d){
      const ratio=left/d
      const nx=point.x+(next.x-point.x)*ratio,ny=point.y+(next.y-point.y)*ratio
      if(!Number.isFinite(nx)||!Number.isFinite(ny))return fallback()
      return {...person,x:nx,y:ny,moving:true}
    }
    left-=d
    point=next
  }
  const t=left/220
  if(!Number.isFinite(t))return fallback()
  if(t<LEG_SEC) {
    const pos=flight(leg1From,leg1To,t,still)
    if(!Number.isFinite(pos.x)||!Number.isFinite(pos.y))return fallback()
    return {...person,...pos,moving:false,ride:{from:leg1From,to:leg1To,t,still}}
  }
  if(leg2) {
    const t2=t-LEG_SEC
    const pos=flight(leg2.from,leg2.to,t2,still)
    if(!Number.isFinite(pos.x)||!Number.isFinite(pos.y))return fallback()
    return {...person,...pos,moving:false,ride:t2<LEG_SEC?{from:leg2.from,to:leg2.to,t:t2,still}:null}
  }
  return {...person,x:leg1To.x,y:leg1To.y,moving:false,ride:null}
}
// Mirror of avatars/sprites-25d.mjs SCALE_FACTORS; keep inline until build-starter.sh + sw.mjs stage it.
const SCALE_FACTORS = Object.freeze({ small: 0.82, medium: 1.0, large: 1.28 })
export function smooshScale(scaleClass='medium',squash=0) {
  const s=clamp(Number.isFinite(squash)?squash:0)
  const kind=typeof scaleClass==='string'&&Object.hasOwn(SCALE_FACTORS,scaleClass)?scaleClass:'medium'
  const factor=SCALE_FACTORS[kind]
  if(factor<=1||s===0)return {x:1,y:1}
  return {x:1+(1/factor-1)*s,y:1+(factor-1)*0.64*s}
}
export function rideStage(t) {
  if(!Number.isFinite(t))return 'done'
  if(t<0)return 'approach'
  if(t<0.36)return 'seal'
  if(t<0.96)return 'lift'
  if(t<1.17)return 'turn_in'
  if(t<2.62)return 'cruise'
  if(t<2.71)return 'turn_out'
  if(t<3.39)return 'plunge'
  if(t<3.6)return 'underground'
  if(t<3.86)return 'iris_open'
  if(t<4.1)return 'delay'
  if(t<LEG_SEC)return 'rise'
  return 'done'
}
export function address(x,y) {
  if (![x,y].every(n => /^-?\d+$/.test(n) && +n>=0 && +n<=MAX)) return null
  const nx=+x||0, ny=+y||0
  return nx%4===3 && ny%4===3 ? null : {x:nx,y:ny}
}
// Square shells over 4×4 districts preserve locality. No 2-D catalogue materialization.
export function directory(index) {
  const n = Math.floor(index/BANK), d = Math.floor(n/15), r = Math.floor(Math.sqrt(d))
  const a = d-r*r
  return {x:4*(a<=r?r:2*r-a)+(n%15)%4, y:4*Math.min(a,r)+Math.floor(n%15/4)}
}
function first({x,y}) {
  const a=Math.floor(x/4), b=Math.floor(y/4), r=Math.max(a,b)
  // Never compute a lossy index. These districts contain only secondary copies.
  if (r>100000) return Infinity
  return ((r*r+(a>=b?b:2*r-a))*15+y%4*4+x%4)*BANK
}
// A duplicate can carry a reproducible machine deal. Never rewrite the
// primary index, personal app URLs or an unreviewed game's launch parameters.
const fixedDeal=new Set(['asteroids','freecell','klondike','spider','minesweeper','backgammon','hearts','bridge'])
export function machine(game,p,slot) {
  const digit=(Math.imul(p.x,3571)^Math.imul(p.y,1031)^Math.imul(slot+1,65537))>>>0
  if(!(digit&2))return game
  const seed=digit%998+1
  if(game.id==='rally')return {...game,seed,title:'Rally · Serve '+seed}
  if(game.id==='lanterns')return {...game,mirror:true,title:'Lanterns · Mirror'}
  if(!fixedDeal.has(game.id)||!game.launch?.startsWith('/try/player/?'))return game
  const url=new URL(game.launch,'https://super.invalid')
  if(url.searchParams.get('app')!==game.id||url.searchParams.has('seed')||
     [...url.searchParams.keys()].some(k=>k!=='app')||url.hash)return game
  url.searchParams.set('seed',String(seed))
  return {...game,seed,launch:url.pathname+url.search,title:game.title+' · Deal '+seed}
}
// Layout and copies are independent of frame order, visits and the player.
// Mix both high and low bits so adjacent and very distant stations differ.
function stationSeed({x,y}) {
  let n=Math.imul(x,0x9e3779b1)^Math.imul(y,0x85ebca77)^0x243f6a88
  n=Math.imul(n^(n>>>16),0x7feb352d)
  n=Math.imul(n^(n>>>15),0x846ca68b)
  return (n^(n>>>16))>>>0
}

// Keep every canonical address and slot number. Interleave successive games
// across opposite aisles instead of lining up runs of adjacent catalog titles.
export function layoutForStation(p) {
  let seed=stationSeed(p)
  const next=n=>{
    seed=(Math.imul(seed,1664525)+1013904223)>>>0
    return Math.floor(seed/4294967296*n)
  }
  const layout=[]
  const bays=p.y?4:2, perBay=BANK/bays
  const ring=Math.min(6,Math.floor(Math.max(p.x,p.y)/4))
  for(let bay=0;bay<bays;bay++){
    const points=[]
    const right=bay%2===1, south=p.y!==0&&(bay===1||bay===2)
    // The front wall cuts off the southern half of row zero. Alternate
    // staggered shelves and two concentric islands there. Interior stations
    // have enough space for a looser crescent or a pair of trios per bay.
    const stagger=next(2), transpose=next(2), phase=next(360)*Math.PI/180
    for(let i=0;i<perBay;i++){
      let dx,dy
      if(stagger){
        const cols=p.y?3:4, rows=perBay/cols, row=Math.floor(i/cols)
        dx=(i%cols-(cols-1)/2)*(p.y?258:185)+(row%2?27:-27)
        dy=(row-(rows-1)/2)*(p.y?490:270)+(i%2?23:-23)
      }else{
        const radius=p.y?282:i<8?318:133
        const angle=phase+2*Math.PI*i/(p.y?6:i<8?8:4)+(i>=8?Math.PI/8:0)
        dx=radius*Math.cos(angle)
        dy=radius*Math.sin(angle)
      }
      if(transpose)[dx,dy]=[dy,dx]
      const x=482+Math.round(dx)+next(19)-9+(p.y?ring*6:0)
      const y=465+Math.round(dy)+next(19)-9+(p.y?ring*6:0)
      points.push([right?x:-x,south?y:-y])
    }
    for(let i=0;i<perBay;i++){
      const index=next(points.length)
      layout[i*bays+bay]=points.splice(index,1)[0]
    }
  }
  return layout
}

const districtSize=15*BANK
function districtOrigin(p){
  return {x:Math.floor(p.x/4)*4,y:Math.floor(p.y/4)*4}
}

// A district deals copies without replacement until its inventory is
// exhausted. A coprime stride visits each possible index once and does
// not require shuffling or reading a potentially million-title catalog.
function districtDeal(origin,length){
  const start=first(origin), pinned=Math.max(0,Math.min(districtSize,length-start))
  const pool=length-pinned || length
  const seed=stationSeed(origin)
  let step=1+((seed>>>8)%pool)
  while(true){
    let a=pool,b=step
    while(b)[a,b]=[b,a%b]
    if(a===1)break
    step++
  }
  return slot=>{
    if(slot<pinned)return start+slot
    // An undersized first district repeats only after all the primaries.
    if(pinned===length)return slot%length
    const index=(seed+(slot-pinned)*step)%pool
    return index<start?index:index+pinned
  }
}

// Resolve local copies using exactly the same physical deal as tile().
// The origin and any game absent from this district use the canonical stop.
export function walkInDirectory(walkIn,catalogue) {
  const len=catalogue?.length??0
  const out=new Map()
  if(!len)return out
  const origin=districtOrigin(validPt(walkIn)||{x:0,y:0})
  const local=new Map()
  if(origin.x||origin.y){
    const deal=districtDeal(origin,len)
    for(let i=0;i<districtSize;i++){
      const bank=Math.floor(i/BANK)
      const index=deal(i)
      if(!local.has(index))local.set(index,{x:origin.x+bank%4,y:origin.y+Math.floor(bank/4)})
    }
  }
  for(let i=0;i<len;i++){
    const id=catalogue[i]?.id
    if(id&&!out.has(id))out.set(id,local.get(i)??directory(i))
  }
  return out
}

// Pick a deterministic-or-random valid reachable cabinet station.
export function pickRandomCabinetStation(catalogue, rand = Math.random) {
  const len = catalogue?.length ?? 0
  if (len <= 0) return { station: { x: 0, y: 0 }, game: null }
  const idx = Math.min(len - 1, Math.max(0, Math.floor(rand() * len)))
  return { station: directory(idx), game: catalogue[idx] ?? null, index: idx }
}

function tile(p, catalog) {
  const X=p.x*W, Y=-p.y*H, items=[]
  function add(kind,label,x,y,w,h,extra={}) {
    items.push({kind,label,x:X+x,y:Y+y,w,h,station:p,solid:true,...extra})
  }
  if (entry(p)) {
    add('tube','Tube',0,0,64,46,{solid:false})
    add('terminal','Map',114,73,42,36)
  }
  if (address(p.x,p.y)) {
    add('iris',dot(p),entry(p)?-ENTRY_IRIS_OFFSET:0,0,60,40,{solid:false})
    const start=first(p)
    const deal=catalog.length&&districtDeal(districtOrigin(p),catalog.length)
    const bank=p.y%4*4+p.x%4
    const layout=layoutForStation(p)
    for (let i=0;i<BANK && catalog.length;i++) {
      const index=start+i, primary=index<catalog.length
      const base=catalog[primary?index:deal(bank*BANK+i)]
      const game=primary?base:machine(base,p,i)
      const [x,y]=layout[i]
      add('cabinet',game.title,x,y,50,48,{game,primary,slot:i})
    }
    // Perimeter freight shelves & crates spaced far from cabinets and floor stencils.
    add('shelf','',-970,-400,156,54)
    add('shelf','',-970,-240,156,54)
    add('shelf','',985,-410,144,54)
    add('crate','',-980,-30,66,58)
    add('crate','',-910,42,52,44)
    add('crate','',950,-30,66,58)
    add('crate','',1018,42,52,44)
    if (p.y) {
      add('shelf','',-970,380,156,54)
      add('shelf','',985,380,144,54)
    } else {
      add('crate','',-860,156,66,54)
      add('crate','',860,156,66,54)
    }
  } else {
    // Non-game service void tile: full 2.5D shelving & crate bays with wide central aisles.
    for(const dx of [-660,-350,350,660]) for(const dy of [-560,-300,300,560]) add('shelf','',dx,dy,240,60)
    for(const [dx,dy] of [[-780,-430],[780,-430],[-780,430],[780,430],[-480,-730],[480,-730],[-480,730],[480,730]]) {
      add('crate','',dx,dy,66,58)
    }
    add('shelf','',-920,0,156,54)
    add('crate','',880,-30,66,58)
    add('crate','',960,24,52,44)
  }
  return items
}
function box(c,x,y,w,h,color) {
  c.fillStyle=color
  c.fillRect(x,y,w,h)
}
function oval(c,x,y,w,h,color) {
  c.fillStyle=color
  c.beginPath()
  c.ellipse(x,y,w,h,0,0,Math.PI*2)
  c.fill()
}
function lettering(c,s,x,y,size,color,width=230) {
  c.textAlign='center'
  c.fillStyle=color
  c.font='bold '+size+'px monospace'
  c.fillText(s,x,y,width)
}
function drawItem(c,o,active,open,shut,time) {
  c.save()
  c.translate(o.x,o.y)
  const lamp='#7bf8c0', silver='#b4c6cc', iron='#53657a', dark='#101c2a'
  oval(c,4,11,o.w*.64,o.h*.54,'#0005')
  if (o.kind==='cabinet') {
    const accent='hsl('+((o.slot*51+o.station.x*93+o.station.y*7)%360)+' 88% 66%)'
    box(c,-26,-62,52,81,dark)
    box(c,-24,-60,48,78,'#30425a')
    box(c,-29,-62,58,21,dark)
    box(c,-27,-60,54,17,accent)
    const lines=fitLabel(o.label,11,2)
    if(lines.length<=1) lettering(c,lines[0]||'',0,-48,12,dark,52)
    else {
      lettering(c,lines[0],0,-53,9.5,dark,52)
      lettering(c,lines[1],0,-44,9.5,dark,52)
    }
    box(c,-19,-37,38,30,'#081327')
    box(c,-16,-34,32,23,active?accent:'#183148')
    for(let i=0;i<6;i++) box(c,-14+i*5,-17-(i+o.slot)%4*3,4,4,active?dark:accent)
    box(c,-26,-5,52,8,iron)
    box(c,-16,-8,2,7,silver)
    oval(c,-15,-9,3,3,'#f67867')
    for(let i=0;i<3;i++) oval(c,6+i*6,-2-i,2,2,lamp)
    box(c,-10,6,20,10,dark)
    box(c,4,8,2,6,accent)
    if(active) {
      const tip=fitLabel(o.label,18,1)[0]||o.label
      const pw=Math.min(180,Math.max(66,tip.length*9.5+18))
      box(c,-pw/2,-87,pw,20,'#081822e0')
      lettering(c,tip,0,-72,15,lamp,pw-10)
    }
  } else if(o.kind==='iris') {
    oval(c,0,0,38,25,iron)
    oval(c,0,0,34,22,dark)
    c.save()
    c.scale(1,.62)
    for (let i=0;i<10;i++) {
      c.rotate(Math.PI/5)
      c.beginPath()
      c.moveTo(open*22,0)
      c.lineTo(30,-1)
      c.lineTo(25,16)
      c.lineTo(open*18,open*12)
      c.fillStyle=i%2?'#6c8192':'#8795a3'
      c.fill()
      box(c,32,-1,4,3,lamp)
    }
    c.restore()
    const lw=Math.max(44,String(o.label).length*10+12)
    box(c,-lw/2,27,lw,18,'#0d1e2bcc')
    lettering(c,o.label,0,41,15,silver,lw-4)
  } else if(o.kind==='tube') {
    oval(c,0,0,42,24,iron)
    oval(c,0,-3,36,20,dark)
    oval(c,0,-4,30,16,'#285561')
    // Vertical glass riser extending continuously into the overhead ceiling header run.
    box(c,-34,-272,68,272,'#a7ffff22')
    box(c,-12,-272,10,272,'#e2ffff18')
    for(const s of [-1,1]) {
      box(c,s*33-2,-272,4,274,silver)
      box(c,s*23-2,-256,4,254,'#c3fcff58')
      box(c,s<0?-32:32-shut*32,-100,32*shut,105,'#90d3d5b0')
    }
    // Open collar flange rings (translucent glass center, never a closed cap on top).
    for(const y of [-205,-112]) {
      oval(c,0,y,39,11,iron)
      oval(c,0,y-4,38,10,silver)
      oval(c,0,y-5,32,7,'#a7ffff26')
    }
    for(let i=-2;i<=2;i++) box(c,i*9-3,-105,6,4,shut?'#ffc868':lamp)
    // Smooth corner bend elbow joining vertical riser seamlessly to ceiling header pipe.
    if(c.beginPath && c.arc && c.stroke) {
      c.save()
      c.lineCap='butt'
      c.strokeStyle='#a7ffff28'
      c.lineWidth=64
      c.beginPath()
      c.arc(62,-272,62,Math.PI,Math.PI*1.5,false)
      c.stroke()
      c.strokeStyle=silver
      c.lineWidth=4
      c.beginPath()
      c.arc(62,-272,94,Math.PI,Math.PI*1.5,false)
      c.stroke()
      c.beginPath()
      c.arc(62,-272,30,Math.PI,Math.PI*1.5,false)
      c.stroke()
      c.restore()
    } else {
      box(c,-34,-334,96,62,'#a7ffff28')
    }
    // Ceiling header run (soft faded outer sections, never an abrupt capped top).
    box(c,62,-366,188,64,'#a7ffff22')
    box(c,250,-366,76,64,'#a7ffff10')
    box(c,62,-368,240,4,silver)
    box(c,62,-304,240,4,silver)
    box(c,62,-356,220,3,'#e7ffff66')
    for(const hx of [118,218]) {
      box(c,hx,-384,6,18,iron)
      box(c,hx-4,-370,14,70,iron)
      box(c,hx-2,-368,10,66,'#7ea3b066')
    }
  } else if(o.kind==='terminal') {
    oval(c,0,4,26,12,iron)
    // Short floor pedestal connecting base strictly to bottom of display housing.
    box(c,-10,-22,20,26,iron)
    box(c,-7,-22,4,24,silver)
    box(c,-14,-2,28,6,dark)
    box(c,-26,-80,52,62,dark)
    box(c,-28,-82,52,62,silver)
    box(c,-23,-77,42,48,'#082922')
    for(let i=-12;i<=12;i+=8) {
      box(c,i,-73,1,40,'#29644c')
      box(c,-19,i-53,34,1,'#29644c')
    }
    box(c,-19,-75+time*20%42,34,1,lamp)
    lettering(c,'MAP',-2,-48,16,lamp,38)
    box(c,-18,-25,13,4,iron)
    box(c,10,-25,6,4,'#ef802e')
  } else {
    const count=o.kind==='crate'?1:Math.round(o.w/48), w=o.w/count
    for(let i=0;i<count;i++) {
      const x=i*w-o.w/2
      box(c,x,-36,w-2,55,'#714e3c')
      box(c,x,-36,w-2,14,'#cda067')
      box(c,x+3,-20,w-8,34,'#9d714b')
      box(c,x+w/2-4,-36,8,52,'#d2af7a')
      box(c,x+5,-16,13,9,'#eadbc2')
      if(count>1) box(c,x,-1,w,5,iron)
    }
  }
  c.restore()
}
export function drawWarehouseItem(c,o,opts={}) {
  const {active=false,open=0,shut=0,time=0}=opts
  drawItem(c,o,active,open,shut,time)
}

export function warehouse(api) {
  const player=api.player, catalogue=api.catalog, tiles=new Map()
  const blank=()=>({entries:{},marks:{},visited:{},warned:false})
  let prefs=api.local('transit.v1',blank())
  let lastStops=null
  function registered(remote=api.freight?.()) {
    if(!remote)return prefs.entries
    if(remote!==lastStops){
      // Existing v1 keys are already scoped to a Launchpad profile. Never
      // import unbound guest data after the visitor key was replaced.
      if(prefs.actor!==remote.actor){
        if(prefs.actor||!remote.legacy)prefs=blank()
        prefs.actor=remote.actor
        taps=0;last=0
      }
      lastStops=remote
      for(const p of remote.entries)prefs.entries[key(p)]=p
      prefs.warned||=remote.warned
      save()
    }
    const list=Object.fromEntries(remote.entries.map(p=>[key(p),p]))
    if(remote.rescue&&!remote.entries.length)list['0,0']={x:0,y:0}
    return list
  }
  const save=()=>api.save('transit.v1',prefs)
  let count=catalogue.length, taps=0, last=0, trip=null, time=0
  const get=p=>{
    if(count!==catalogue.length){tiles.clear(); count=catalogue.length}
    const k=key(p)
    if(!tiles.has(k)){
      if(tiles.size>=48) tiles.delete(tiles.keys().next().value)
      tiles.set(k,tile(p,catalogue))
    }
    return tiles.get(k)
  }
  function visible(x,y,w,h,visit) {
    const a=cell(x-w/2,y+h/2), b=cell(x+w/2,y-h/2)
    for(let i=a.x;i<=Math.min(MAX,b.x);i++)
      for(let j=a.y;j<=Math.min(MAX,b.y);j++) visit({x:i,y:j})
  }
  function objects(x,y) {
    const all=[]
    visible(x,y,312,312,p=>all.push(...get(p)))
    return all
  }
  const remote=()=>api.people().filter(u=>Number.isFinite(u.x)&&Number.isFinite(u.y)&&u.y<=220&&u.x>=-HALF_W)
  function activity(people) {
    const busy=new Map()
    for(const u of people) {
      if(!u.game)continue
      const id=u.game?.id??u.game
      if(!busy.has(id))busy.set(id,[])
      busy.get(id).push(u)
    }
    return o=>busy.get(o.game.id)?.some(u=>dist(u,o)<115)
  }
  function draw(c,x,y,w,h,opts={}) {
    const skipProps=!!opts?.skipProps
    const visitors=remote(),rides=visitors.filter(u=>u.ride).map(u=>u.ride)
    if(trip)rides.push(trip)
    const people=visitors.filter(u=>u.game && Math.abs(u.x-x)<w/2+200 && Math.abs(u.y-y)<h/2+200)
    const live=activity(people), queue=[]
    c.save()
    visible(x,y,w+320,h+760,p=>{
      const X=p.x*W,Y=-p.y*H
      const fh=p.y?H:HALF_H+220
      c.save()
      c.translate(X,Y)
      box(c,-HALF_W,-HALF_H,W,fh,'#203244')
      for(let i=-HALF_W;i<HALF_W;i+=68) box(c,i,-HALF_H,1,fh,'#293e51')
      for(let i=-HALF_H;i<(p.y?HALF_H:220);i+=64) box(c,-HALF_W,i,W,1,'#293e51')
      for(const side of [-1,1]) {
        for(let i=-HALF_W+14;i<HALF_W;i+=68) box(c,i,side*132,32,3,'#b99c59')
        box(c,side*210,-HALF_H,3,fh,'#4d6e7a')
        lettering(c,dot(p),side*560,14,42,'#657f94',260)
      }
      if(!p.x) box(c,-HALF_W,-HALF_H,16,fh,'#53657a')
      if(!p.y) {
        box(c,-HALF_W,208,p.x?W:HALF_W-60,12,'#53657a')
        if(!p.x) box(c,60,208,HALF_W-60,12,'#53657a')
      }
      c.restore()
      if(!skipProps) for(const o of get(p)) {
        if(Math.abs(o.x-x)<=w/2+240 && o.y-y<=h/2+420 && y-o.y<=h/2+185) queue.push(o)
      }
    })
    if(!skipProps) {
      // Put the painted floor underneath all racks, including pillars spanning tiles.
      for(const o of queue.sort((a,b)=>a.y-b.y)) {
        let a=0,b=0
        if(o.kind==='tube'||o.kind==='iris')for(const r of rides) {
          if(r.from.kind===o.kind&&dist(r.from,o)<1)a=Math.max(a,clamp(r.t*3)*clamp((1.5-r.t)*3))
          if(r.to.kind===o.kind&&dist(r.to,o)<1)b=Math.max(b,clamp((r.t-3.3)*3)*clamp((LEG_SEC-r.t)*3))
        }
        drawItem(c,o,o.game&&live(o),Math.max(a,b),Math.max(a,b),time)
      }
    }
    c.restore()
  }

  function signal(phase) {
    api.transit?.({phase,source:trip.from.station,target:trip.to.station,returning:trip.from.kind==='iris'})
  }
  function begin(o,target,history) {
    if(!api.online()) {api.say('Maintenance'); return}
    const returning=o.kind==='iris'
    let plan
    if(returning){
      let stops
      try{
        const current=api.freight?.()??null
        if(history&&current!==history.snapshot){api.say('Reopen the return map');return}
        stops=history?history.stops:registered(current)
      }catch{api.say('Maintenance');return}
      plan=routeTrip({...o.station,kind:'iris'},target,stops)
      if(!plan.length) return
    } else {
      plan=[{from:o.station,to:target,fromKind:'tube',toKind:'iris',returning:false,underground:false}]
    }
    const resolved=[]
    for(const leg of plan) {
      const from=get(leg.from).find(v=>v.kind===leg.fromKind)
      const to=get(leg.to).find(v=>v.kind===leg.toKind)
      if(!from||!to) return
      resolved.push({from,to})
    }
    api.close()
    const firstLeg=resolved[0], rest=resolved.slice(1)
    const start={x:player.x,y:player.y}, path=approach(start,firstLeg.from,firstLeg.from.kind==='iris')
    const still=globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches
    trip={from:firstLeg.from,to:firstLeg.to,legs:rest,start,path,still,t:-1,opposed:0,changes:0,prev:null}
    api.sound('click')
    signal('start')
  }

  function map(o,mode) {
    const s=o.station, k=key(s), back=mode==='return', full=mode==='map'
    if(full){taps=0;last=0}
    let recent,snapshot
    try{
      const current=api.freight?.()??null
      recent=registered(current)
      snapshot=back&&api.stationPage?current:null
    }catch{api.say('Maintenance');return true}
    let confirmed=recent,history=null
    let message='WELCOME'
    if(full&&!confirmed[k]&&!prefs.entries[k]){
      message=Object.keys(prefs.entries).length?'REGISTERED':'INITIALIZED'
      prefs.entries[k]=s
      save()
    }
    const panel=api.panel('FREIGHT  /  '+dot(s))
    if(full)api.contacts?.protect()
    panel.innerHTML=`
    <section class="freight">
    <div role="status" aria-live="polite"></div>
    <canvas width="620" height="508" aria-label="Cabinet and visitor positions"></canvas>
    <form><input aria-label="X" type="text" inputmode="text" autocomplete="off" spellcheck="false" required>.<input aria-label="Y" type="text" inputmode="text" autocomplete="off" spellcheck="false" required>.
    <button type="button" aria-label="Bookmark">☆</button><button type="button">Copy</button><button>Go</button></form>
    <aside hidden>Great distance. <button>OK</button><button>Cancel</button></aside>
    <div class="freight-tools"><button type="button" data-random-cabinet>Random cabinet</button></div>
    <input type="search" aria-label="Find" placeholder="Search">
    <nav></nav></section>`
    const q=sel=>panel.querySelector('.freight '+sel)
    const status=q('div'),screen=q('canvas'),form=q('form'),ask=q('aside'),search=q('[type=search]'),list=q('nav'),randBtn=q('[data-random-cabinet]')
    const [X,Y,mark,copy]=form.elements
    const c=screen.getContext('2d')
    screen.hidden=!full
    form.hidden=mode==='quick'
    if(randBtn){
      randBtn.hidden=!full
      randBtn.onclick=()=>{
        const pick=pickRandomCabinetStation(catalogue)
        choose(pick.station,pick.game?.title??dot(pick.station),pick.game?.id??'')
      }
    }
    const allowed=p=>p && (full || (back?confirmed[key(p)]:prefs.marks[key(p)]&&prefs.visited[key(p)]))
    let chosen=s, hits=[], focused='', pages=16
    function choose(p,text,focus='') {
      chosen=p
      focused=focus
      X.value=p.x
      Y.value=p.y
      status.textContent=text
      mark.textContent=prefs.marks[key(p)]?'★':'☆'
      ask.hidden=true
      paint()
    }
    function paint() {
      hits=[]
      box(c,0,0,620,508,'#042216')
      if(!full) return
      const seen=remote(), live=activity(seen)
      function point(o){return [310+(o.x-chosen.x*W)*MAP_SCALE,254+(o.y+chosen.y*H)*MAP_SCALE]}
      for(let i=-1;i<=1;i++) for(let j=-1;j<=1;j++) {
        const p={x:chosen.x+i,y:chosen.y+j}
        if(p.x<0||p.y<0||p.x>MAX||p.y>MAX) continue
        const x=310+i*W*MAP_SCALE,y=254-j*H*MAP_SCALE
        c.strokeStyle='#205736'
        c.strokeRect(x-HALF_W*MAP_SCALE,y-HALF_H*MAP_SCALE,W*MAP_SCALE,H*MAP_SCALE)
        for(const o of get(p)) {
          const [u,v]=point(o)
          if(o.kind==='iris'){
            oval(c,u,v,9,9,'#6dffad')
            oval(c,u,v,6,6,'#063d25')
            const lw=Math.max(52,String(o.label).length*13+14)
            box(c,x-lw/2,y+20,lw,24,'#021910d8')
            lettering(c,o.label,x,y+38,21,'#95ffbd',lw-6)
          } else if(o.game){
            const lit=live(o)||o.game.id===focused
            box(c,u-7,v-7,14,14,lit?'#ffca55':'#438960')
            if(lit) {
              const lines=fitLabel(o.label,14,2)
              const baseY=v+(o.slot%12<6?-20:28)
              for(let li=0;li<lines.length;li++) lettering(c,lines[li],u,baseY+li*18,18,'#ffe6a0',170)
            }
          } else if(o.kind==='tube') box(c,u-9,v-9,18,18,'#afffcc')
          else continue
          hits.push({u,v,p,title:o.label,focus:o.game?.id})
        }
      }
      for(const person of [...seen,{...player,name:player.name||'◆'}]){
        const [u,v]=point(person)
        if(u<0||u>620||v<0||v>508) continue
        if(api.avatar){
          c.save()
          c.translate(u,v+5)
          c.scale(.6,.6)
          api.avatar(c,{...person,x:0,y:0,moving:false,jump:0})
          c.restore()
        } else {
          const ink=person.color||'#b8ffd6'
          oval(c,u,v,10,7,ink)
          oval(c,u,v-12,8,8,ink)
          for(const dx of [-4,3]) box(c,u+dx,v-14,2,4,'#10291e')
        }
        lettering(c,api.contacts?.label(person,true)??person.name,u,v-34,19,'#cbffcd',140)
        hits.push({u,v,p:cell(person.x,person.y),title:api.contacts?.label(person)??person.name})
      }
      for(let y=0;y<508;y+=6) box(c,0,y,620,2,'#0002')
    }
    screen.onclick=e=>{
      if(!full)return
      const r=screen.getBoundingClientRect()
      const x=(e.clientX-r.left)*620/r.width,y=(e.clientY-r.top)*508/r.height
      const d=h=>Math.hypot(h.u-x,h.v-y)
      const hit=hits.sort((a,b)=>d(a)-d(b))[0]
      if(hit&&d(hit)<28) choose(hit.p,hit.title,hit.focus)
    }
    function button(title,fn) {
      const b=document.createElement('button')
      b.textContent=title
      b.onclick=fn
      list.append(b)
    }
    // Hold one private page at a time. Historical rows never become local
    // discoveries or entitlements, and the server rechecks the selected trip.
    let cursor=snapshot?.nextCursor,loading=false,closed=false
    if(snapshot)api.onClose(()=>{closed=true})
    async function older(){
      if(loading||closed)return
      loading=true
      status.textContent='Loading older stops…'
      try{
        const page=await api.stationPage(cursor)
        if(closed)return
        if(!snapshot||api.freight?.()!==snapshot||page?.actor!==snapshot.actor||
           !Array.isArray(page.entries)||page.entries.length>128||
           !page.entries.every(p=>validPt(p)&&entry(p))||
           (page.hasMore&&(!Number.isSafeInteger(page.nextCursor)||page.nextCursor<1||page.nextCursor>=cursor)))
          throw Error('Invalid station page')
        confirmed=Object.fromEntries(page.entries.map(p=>[key(p),p]))
        if(recent['0,0'])confirmed['0,0']=recent['0,0']
        history={snapshot,stops:confirmed}
        cursor=page.hasMore?page.nextCursor:null
        pages=16
        refresh()
        status.textContent='Older stops'
      }catch{if(!closed)status.textContent='Could not load stops. Reopen the map or retry.'}
      finally{loading=false}
    }
    function refresh() {
      list.replaceChildren()
      const needle=search.value
      let n=0
      function row(p,title,focus,meta) {
        if(!allowed(p))return
        const genre=typeof meta?.primaryGenre==='string'?meta.primaryGenre.trim():''
        const addr=dot(p)
        const label=(mode==='quick'?'Go  ':'')+title+(genre?' · '+genre:'')+'  '+addr
        const entry={
          title:label,
          id:meta?.id??focus,
          address:addr,
          slot:meta?.slot,
          primaryGenre:meta?.primaryGenre,
          genres:meta?.genres
        }
        if(matchesWarehouseQuery(entry,needle)&&n++<pages) button(label,()=>mode==='quick'?begin(o,p):choose(p,title,focus))
      }
      for(const p of Object.values(back?confirmed:prefs.marks)) row(p,back?'↩':'★')
      if(full){
        for(const u of remote()) {
          const here=cell(u.x,u.y)
          const visitor=api.contacts?.label(u)??u.name
          row(here,'● '+visitor)
          const id=u.game?.id??u.game
          if(!id) continue
          const machine=get(here).find(o=>o.game?.id===id&&dist(o,u)<115)
          if(machine)row(here,'▣ '+machine.label+' · '+visitor,id,machine.game)
        }
        const wx = Math.floor(s.x / 4) * 4, wy = Math.floor(s.y / 4) * 4
        const isOrigin = wx === 0 && wy === 0
        const seenIds = new Set()
        for(let i=0;i<catalogue.length&&n<=pages;i++){
          const g=catalogue[i]
          if(!g?.id || seenIds.has(g.id)) continue
          seenIds.add(g.id)
          let loc = directory(i)
          if(!isOrigin){
            const alt=((Math.imul(wx+1,193)+Math.imul(wy+1,311)+i*17)>>>0)%15
            const localPt={x:wx+(alt%4),y:wy+Math.floor(alt/4)}
            if(((i+wx+wy)&3)===0 && address(localPt.x,localPt.y)) loc=localPt
          }
          row(loc,g.title,g.id,g)
        }
      }
      if(n>pages) button('…',()=>{ pages+=16;refresh() })
      if(cursor)button('Older stops',older)
      if(history)button('Recent stops',()=>{
        if(loading)return
        history=null;confirmed=recent;cursor=snapshot.nextCursor;pages=16
        refresh()
        status.textContent='Recent stops'
      })
    }
    mark.hidden=!full
    mark.onclick=()=>{
      const p=address(X.value,Y.value)
      if(!p){status.textContent='NOT FOUND';return}
      if(prefs.marks[key(p)]) delete prefs.marks[key(p)]
      else prefs.marks[key(p)]=p
      save();choose(p,dot(p));refresh()
    }
    copy.onclick=async()=>{
      const p=address(X.value,Y.value)
      if(!p){status.textContent='NOT FOUND';return}
      try { await navigator.clipboard.writeText(key(p)); status.textContent='COPIED' }
      catch { status.textContent=key(p) }
    }
    form.oninput=()=>{ask.hidden=true}
    form.onsubmit=e=>{
      e.preventDefault()
      let regFailed=false
      try{registered()}catch{regFailed=true}
      const p=address(X.value,Y.value)
      if(!allowed(p)) {status.textContent='NOT FOUND';return}
      if(!api.online()||(back&&regFailed)){status.textContent='MAINTENANCE';return}
      if(full&&Math.max(p.x,p.y)>100){
        let remote=null,freightFailed=false
        try{remote=api.freight?.()??null}catch{freightFailed=true}
        if((regFailed||freightFailed)&&!prefs.warned){
          status.textContent='MAINTENANCE'
          return
        }
        if(remote&&!remote.warned){
          let ok
          try{ok=api.registerStation(s,p)}catch{ok=false}
          if(ok===false){
            status.textContent='MAINTENANCE'
            return
          }
        }
        if(!prefs.warned&&!remote?.warned) {
          prefs.warned=true;save();ask.hidden=false
          ask.children[0].onclick=()=>begin(o,p)
          ask.children[1].onclick=()=>{ask.hidden=true}
          return
        }
        if(remote?.warned&&!prefs.warned){prefs.warned=true;save()}
        api.say('Alrighty')
      }
      begin(o,p,history)
    }
    search.oninput=()=>{pages=16;refresh()}
    refresh()
    choose(s,message)
    if(full) {
      let hasFreight=false
      try{hasFreight=!!api.freight?.()}catch{hasFreight=false}
      if(hasFreight) {
        let closed=false
        api.onClose(()=>{closed=true})
        const receive=receipt=>{
          if(closed)return
          try{registered()}catch{status.textContent='MAINTENANCE';return}
          if(receipt?.error){status.textContent=receipt.error;return}
          if(status.textContent===message)status.textContent=receipt?.greeting||'MAINTENANCE'
        }
        // The socket can close between reading the registry and sending.
        // Keep the map usable, without implying that the host recorded it.
        try{
          if(api.registerStation(s,undefined,receive)===false)status.textContent='MAINTENANCE'
        }catch{status.textContent='MAINTENANCE'}
      }
      const timer=setInterval(paint,500)
      api.onClose(()=>clearInterval(timer))
    }
  }
  function act(o) {
    if(trip||!o?.station)return false
    if(o.kind==='cabinet'){api.launch(o.game);return true}
    if(o.kind==='terminal'){map(o,'map');return true}
    if(!['tube','iris'].includes(o.kind))return false
    if(!api.online()){api.say('Maintenance');return true}
    let confirmed
    try{confirmed=registered()}catch{api.say('Maintenance');return true}
    if(o.kind==='iris') {
      if(dist(o,player)>34){api.say('Stand on the circle');return true}
      if(Object.keys(confirmed).length) map(o,'return')
      return true
    }
    if(Object.keys(prefs.entries).length){
      const quick=Object.keys(confirmed).length&&Object.values(prefs.marks).some(p=>prefs.visited[key(p)])
      map(o,quick?'quick':'map')
    } else {
      const now=performance.now()
      taps=now-last<650?taps+1:1
      last=now
      if(taps>=3){taps=0;map(o,'map')}
    }
    return true
  }
  function cancel(reset=true) {
    if(!trip)return
    if(reset) Object.assign(player,trip.start)
    signal('cancel')
    trip=null
  }
  function visit(p){
    if(!prefs.visited[key(p)]) {prefs.visited[key(p)]=true;save()}
  }
  function step(dt,input={}) {
    const safeDt=Number.isFinite(dt)&&dt>0?Math.min(0.1,dt):0
    time+=safeDt
    const r=trip
    if(!r){
      if(player.y<=220) {
        const p=cell(player.x,player.y)
        if(!prefs.visited[key(p)]&&Math.hypot(player.x-p.x*W+(entry(p)?ENTRY_IRIS_OFFSET:0),player.y+p.y*H)<34 && address(p.x,p.y)) visit(p)
      }
      return false
    }
    if(!api.online()){cancel();api.say('Maintenance');return true}
    if(!r.from||!r.to||!Number.isFinite(r.t)){
      if(r.to){player.x=r.to.x;player.y=r.to.y}
      signal('finish')
      trip=null
      return false
    }
    if(r.path.length) {
      const a=r.path[0],d=dist(a,player),scale=Math.min(1,safeDt*220/Math.max(.01,d))
      const dx=a.x-player.x,dy=a.y-player.y,ix=input.x||0,iy=input.y||0
      if(Math.hypot(ix,iy)>.3){
        r.opposed=(dx*ix+dy*iy<d*.35)?r.opposed+safeDt:0
        if(r.prev&&r.prev.x*ix+r.prev.y*iy<-.12) r.changes++
        r.prev={x:ix,y:iy}
        if(r.opposed>=.16 || r.changes>=2){cancel(false);return false}
      } else r.opposed=0
      player.x+=dx*scale
      player.y+=dy*scale
      if(d<=safeDt*220+.01) r.path.shift()
      if(!r.path.length){r.t=0;api.sound('tube')}
      return true
    }
    const before=r.t, t=r.t+=safeDt, {from,to}=r
    const pos=flight(from,to,t,r.still)
    if(!Number.isFinite(t)||!Number.isFinite(pos.x)||!Number.isFinite(pos.y)) {
      player.x=to.x;player.y=to.y
      signal('finish')
      trip=null
      return false
    }
    Object.assign(player,pos)
    if(t>=3.6&&before<3.6) api.sound('click')
    if(t>=LEG_SEC) {
      player.x=to.x;player.y=to.y
      if(to.kind==='iris')visit(to.station)
      signal('finish')
      if(Array.isArray(r.legs)&&r.legs.length) {
        const next=r.legs.shift()
        trip={from:next.from,to:next.to,legs:r.legs,start:{x:player.x,y:player.y},path:[],still:r.still,t:0,opposed:0,changes:0,prev:null}
        api.sound('tube')
        signal('start')
      } else {
        trip=null
      }
    }
    return true
  }
  function drawRide(c,drawPlayer,ride=trip,subject=player) {
    if(!ride||!Number.isFinite(ride.t)||!ride.from||!ride.to)return
    if(!Number.isFinite(subject?.x)||!Number.isFinite(subject?.y))return
    const {t,from,to}=ride
    if(ride.still||t>=LEG_SEC) {
      drawPlayer(c,subject.x,subject.y)
      return
    }
    const direction=Math.sign(to.x-from.x)||1
    const returning=from.kind==='iris'
    c.save()
    c.translate(subject.x,subject.y)
    if(!returning&&t>1.15&&t<2.85) {
      // Compact ceiling-elevated transparent run with soft faded ends (no bar slicing cabinets).
      const edge=clamp(Math.min((t-1.15)/.25,(2.85-t)/.25))
      const top=-74, h=52
      const grad=typeof c.createLinearGradient==='function'?c.createLinearGradient(-190,0,190,0):null
      if(grad&&typeof grad.addColorStop==='function') {
        grad.addColorStop(0,'#7dcbe200')
        grad.addColorStop(0.2,'#7dcbe22c')
        grad.addColorStop(0.8,'#7dcbe22c')
        grad.addColorStop(1,'#7dcbe200')
        c.fillStyle=grad
        c.fillRect(-190,top,380,h)
      } else {
        c.fillStyle='#7dcbe216'
        c.fillRect(-190,top,380,h)
        c.fillStyle='#7dcbe228'
        c.fillRect(-125,top,250,h)
      }
      c.save()
      if('globalAlpha' in c) c.globalAlpha=edge
      for(const ry of [top,top+h-3]) {
        box(c,-170,ry,340,2,'#bbdaea66')
        box(c,-115,ry,230,3,'#e2f7ffaa')
      }
      for(let i=-1;i<=1;i++){
        const x=i*110-direction*(t*520%110)
        if(x>-155&&x<150) {
          box(c,x,top,4,h,'#5b798866')
          box(c,x+5,top+6,48,2,'#e7fffe88')
        }
      }
      c.restore()
    }
    if(t>3.39&&t<3.86){
      // Strictly subterranean window: compact circular iris indicator only (no wide dark slab).
      const progress=clamp((t-3.39)/0.47)
      oval(c,0,-2,28+progress*10,16+progress*6,'#08242b99')
      oval(c,0,-2,18+progress*14,11+progress*8,'#94ffd633')
      oval(c,0,-2,8+progress*11,5+progress*6,'#94ffdacc')
      oval(c,-direction*36*(1-progress),-2,6,3.5,'#7bf8c0cc')
    } else {
      const squash=smooth(t/.28)*(1-smooth((t-.55)/.55))
      const rise=smooth((t-3.86)/1.09)
      if(t>3.05){
        c.beginPath()
        c.rect(-64,-126,128,133)
        c.clip()
        c.translate(0,(1-rise)*62)
      }
      c.translate(0,-24)
      c.rotate(direction*Math.PI/2*(smooth((t-.96)/.45)+smooth((t-2.62)/.45))*(t<3.4?1:0))
      const scale=smooshScale(subject?.scaleClass,squash)
      c.scale(scale.x,scale.y)
      drawPlayer(c,0,24)
    }
    c.restore()
  }
  function drawRemote(c,subject,avatar) {
    drawRide(c,(ctx,x,y)=>avatar(ctx,{...subject,x,y}),subject.ride,subject)
  }
  return {objects,draw,paint:(c,o,opts)=>drawWarehouseItem(c,o,opts),act,step,riding:()=>!!trip,drawRide,drawRemote,cancel}
}
