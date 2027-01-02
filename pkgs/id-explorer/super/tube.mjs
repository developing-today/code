// North freight floor. Grid Y grows north, world Y grows south.
import {generateSparseBlockProps,getFamilyAccentColor,worldToStation} from './warehouse-placement.mjs'
import {createCabinetMediaLoader,drawCabinetScreen as defaultDrawCabinetScreen} from './art.mjs'
export const WAREHOUSE_W = 2176, WAREHOUSE_H = 1792
export const WAREHOUSE_HALF_W = WAREHOUSE_W / 2, WAREHOUSE_HALF_H = WAREHOUSE_H / 2
export const ENTRY_IRIS_OFFSET = 112
export const INTERSECTION_DROP_DX = 176
export const INTERSECTION_DROP_DY = -76
export const PIPE_HEADER_OFFSET = 310
export const PIPE_GLASS_W = 62
export const PIPE_RAIL_OFFSET = 31
export const PIPE_RAIL_W = 4
export const PIPE_ELBOW_R = 62
export const PIPE_ELBOW_OUTER_R = PIPE_ELBOW_R + PIPE_RAIL_OFFSET
export const PIPE_ELBOW_INNER_R = PIPE_ELBOW_R - PIPE_RAIL_OFFSET
const W = WAREHOUSE_W, H = WAREHOUSE_H, HALF_W = WAREHOUSE_HALF_W, HALF_H = WAREHOUSE_HALF_H
const BANK = 24, MAX = 2 ** 31 - 1, LEG_SEC = 5.1, LEG_MS = LEG_SEC * 1000
const MAP_SCALE = 0.15
export function intersectionDrop(iris) {
  const gx = Math.max(0, Math.round((iris?.x ?? 0) / W))
  const gy = Math.max(0, Math.round(-(iris?.y ?? 0) / H))
  const tileX = gx * W, tileY = -gy * H
  return { x: tileX + INTERSECTION_DROP_DX, y: tileY + INTERSECTION_DROP_DY, tileX, tileY }
}
// The suffixes are outlet numbers, never decimal fractions.
const outlets=[
  {port:1,a:1,b:17,dx:-744,dy:0},
  {port:2,a:2,b:17,dx:744,dy:0},
  {port:3,a:3,b:18,dx:0,dy:-610},
  {port:4,a:3,b:16,dx:0,dy:610}
]
const outlet=p=>outlets.find(v=>v.port===p.port&&(p.y||v.dy<=0))
const fields=p=>{
  const v=outlet(p)
  return v?[p.x+'.'+v.a,p.y+'.'+v.b]:[p.x,p.y]
}
const key=p=>fields(p).join(',')
export const dot=p=>p.port?fields(p).join(', '):p.x+'. '+p.y+'.'
export function readStop(x,y){
  const regular=address(x,y)
  if(regular)return regular
  const a=/^(\d+)\.(\d*)$/.exec(x),b=/^(\d+)\.(\d*)$/.exec(y)
  if(!a||!b)return null
  const p=address(a[1],b[1])
  if(!p)return null
  if(!a[2]&&!b[2])return p
  const v=outlets.find(v=>String(v.a)===a[2]&&String(v.b)===b[2]&&(p.y||v.dy<=0))
  return v?{...p,port:v.port}:null
}
export function stationPoint(p,walk=false){
  if(!p||!Number.isInteger(p.x)||!Number.isInteger(p.y)||!address(p.x,p.y))return null
  const v=outlet(p)
  if(p.port!==undefined&&(!v||walk))return null
  if(walk&&!entry(p))return null
  return {x:p.x*W+(v?v.dx:!walk&&entry(p)?-ENTRY_IRIS_OFFSET:0),y:v?.dy?-p.y*H+v.dy:-p.y*H}
}
export function nearestOutlet(p,point){
  let best={x:p.x,y:p.y}, d=dist(stationPoint(best),point)
  for(const {port} of outlets){
    const stop={x:p.x,y:p.y,port}, spot=stationPoint(stop)
    if(spot&&dist(spot,point)<d){best=stop;d=dist(spot,point)}
  }
  return best
}
const dist = (a,b) => Math.hypot(a.x-b.x,a.y-b.y)
const clamp = t => Math.min(1,Math.max(0,t))
const smooth = t => clamp(t)**2 * (3-2*clamp(t))
const cell = (x,y) => ({x:Math.max(0,Math.round(x/W)),y:Math.max(0,Math.round(-y/H))})
const entry = p => !p.port && !(p.x%4 || p.y%4)
const validPt = p => stationPoint(p)?{x:p.x,y:p.y,...(p.port?{port:p.port}:{})}:null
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
// Use the actual disc, including its numbered outlet's displacement.
// A grid-only tie can otherwise send an eastbound rider back west.
function closestWalkIn(from,walkIns) {
  const disc=stationPoint(from)
  let best=null,distance=Infinity
  for(const candidate of walkIns) {
    const d=dist(disc,stationPoint(candidate,true))
    if(d<distance || (d===distance && (candidate.x<best.x ||
      (candidate.x===best.x && candidate.y<best.y)))) {
      best=candidate
      distance=d
    }
  }
  return best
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
  // An explicit return can never silently turn into a disc transfer.
  if (toDest?.kind==='tube' && (!fromIsIris || !toIsRegisteredWalkIn)) return []
  if (!fromIsIris) {
    // Direct walk-in tube dispatch.
    return [{from, to, fromKind:'tube', toKind:'iris', returning:false, underground:false}]
  }
  if (toIsRegisteredWalkIn) {
    // Direct underground return to a registered walk-in.
    return [{from, to, fromKind:'iris', toKind:'tube', returning:true, underground:true}]
  }
  // Iris-to-iris (or iris-to-unregistered): stop over at the closest registered walk-in.
  if (!walkIns.length) return []
  if (key(from) === key(to) && toDest?.kind !== 'tube') return []
  const via=closestWalkIn(from,walkIns)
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
// A fixed centerline in world space. At most four bends, independent of
// address magnitude. The pivot of a standing sprite is 24 px above its feet.
const tracks=new Map()
function track(walk,iris){
  const id=[walk.x,walk.y,iris.x,iris.y].join('/')
  if(tracks.has(id))return tracks.get(id)
  const dropPt=intersectionDrop(iris)
  const top=walk.y-310, row=dropPt.tileY-310, spine=walk.x+360
  const drop=dropPt.x, east=drop>spine
  const points=[[walk.x,walk.y],[walk.x,top]]
  // Every entrance feeds the eastbound ceiling header. For a same-row
  // westbound trip switch onto its parallel rail before turning back.
  const line=!east&&row===top?row-192:row
  if(line!==top)points.push([spine,top],[spine,line])
  points.push([drop,line],[drop,dropPt.y])
  const pieces=[]
  let x=walk.x,y=walk.y
  function straight(u,v){
    pieces.push({x,y,u,v,length:Math.hypot(u-x,v-y),angle:Math.atan2(v-y,u-x)})
    x=u;y=v
  }
  for(let i=1;i<points.length-1;i++){
    const [cx,cy]=points[i], [ax,ay]=points[i-1], [bx,by]=points[i+1]
    const dx=Math.sign(cx-ax),dy=Math.sign(cy-ay),ex=Math.sign(bx-cx),ey=Math.sign(by-cy)
    straight(cx-dx*62,cy-dy*62)
    const u=cx+ex*62,v=cy+ey*62
    const turn=(dx*ey-dy*ex)*Math.PI/2
    pieces.push({x,y,u,v,turn,angle:Math.atan2(dy,dx),cx:x+ex*62,cy:y+ey*62})
    x=u;y=v
  }
  straight(drop,dropPt.y)
  // Reserve time for every junction, even on an express run.
  const last=pieces.length-1
  const weight=p=>p.turn ? .48 : Math.min(4,Math.sqrt(p.length/220))
  const total=pieces.slice(2,-2).reduce((n,p)=>n+weight(p),0)
  let elapsed=1.17
  for(let i=2;i<last-1;i++){
    const p=pieces[i]
    p.start=elapsed
    elapsed+=1.45*weight(p)/total
    p.end=elapsed
  }
  for(const [i,start,end] of [[0,.36,.96],[1,.96,1.17],[last-1,2.62,2.71],[last,2.71,3.39]])
    Object.assign(pieces[i],{start,end})
  if(tracks.size>=64)tracks.delete(tracks.keys().next().value)
  tracks.set(id,pieces)
  return pieces
}
function samplePiece(p,f){
  if(f<=0)return {x:p.x,y:p.y,angle:p.angle}
  if(f>=1)return {x:p.u,y:p.v,angle:p.angle+(p.turn||0)}
  if(!p.turn)return {x:p.x+(p.u-p.x)*f,y:p.y+(p.v-p.y)*f,angle:p.angle}
  const a=p.turn*f,dx=p.x-p.cx,dy=p.y-p.cy
  return {x:p.cx+dx*Math.cos(a)-dy*Math.sin(a),y:p.cy+dy*Math.cos(a)+dx*Math.sin(a),angle:p.angle+a}
}
export function tubeFrame(from,to,t){
  const back=from.kind==='iris',walk=back?to:from,iris=back?from:to
  const clock=back?LEG_SEC-t:t
  const pieces=track(walk,iris)
  if(clock>=3.6)return {x:iris.x,y:iris.y,angle:-Math.PI/2,clock}
  if(clock>=3.39){
    // Travel orthogonally underground from the central-intersection shaft
    // to the target iris circle, reversing symmetrically on return legs.
    const end=pieces.at(-1), along=smooth((clock-3.39)/.12), rise=smooth((clock-3.51)/.09)
    return {x:end.u+(iris.x-end.u)*along,y:end.v+(iris.y-end.v)*rise,angle:-Math.PI/2,clock}
  }
  const p=pieces.find(p=>clock<=p.end)||pieces.at(-1)
  const u=clamp((clock-p.start)/(p.end-p.start))
  const f=p.turn?u:p===pieces[0]?u*u:p===pieces.at(-1)?u:smooth(u)
  return {...samplePiece(p,f),clock}
}
function flight(from,to,t,still) {
  if(still||t>=LEG_SEC) {
    const back=from.kind==='iris'
    const beforeIris=(back?LEG_SEC-t:t)<3.65
    const {x,y}=beforeIris!==back?from:to
    return {x,y}
  }
  const {x,y}=tubeFrame(from,to,t)
  return {x,y}
}

// Clamp coordinates before drawing on distant runs. Glass and collars
// are anchored to the world, so they pass the rider as the camera pans.
function drawTrack(c,walk,iris,subject,clock) {
  if(clock<.72||clock>3.39)return
  c.save()
  c.globalAlpha=clamp((clock-.72)/.3)*clamp((3.39-clock)/.32)
  c.lineCap='butt'
  c.lineJoin='round'
  const span=1600, joints=[]
  const near=n=>Math.max(-span,Math.min(span,n))
  c.beginPath()
  for(const p of track(walk,iris).slice(2)){
    const x=p.x-subject.x,y=p.y-subject.y
    const u=p.u-subject.x,v=p.v-subject.y
    if(Math.min(x,u)>span||Math.max(x,u)<-span||Math.min(y,v)>span||Math.max(y,v)<-span)continue
    if(p.turn){
      c.moveTo(x,y)
      for(let i=1;i<=12;i++){
        const q=samplePiece(p,i/12)
        c.lineTo(q.x-subject.x,q.y-subject.y)
      }
      continue
    }
    const horizontal=p.y===p.v
    c.moveTo(near(x),near(y))
    c.lineTo(near(u),near(v))
    const a=horizontal?x:y,b=horizontal?u:v
    const lo=Math.max(-span,Math.min(a,b)),hi=Math.min(span,Math.max(a,b))
    for(let d=lo+((a-lo)%142+142)%142;d<=hi;d+=142)
      joints.push(horizontal?[d,y,0]:[x,d,Math.PI/2])
  }
  for(const [width,ink] of [[68,'#132f43cc'],[62,'#78bacbda'],[55,'#204c66'],[49,'#316677'],[43,'#193d52']]){
    c.lineWidth=width;c.strokeStyle=ink;c.stroke()
  }
  for(const [x,y,r] of joints){
    c.save();c.translate(x,y);c.rotate(r)
    c.beginPath()
    for(const side of [-1,1]){
      c.moveTo(0,side*35);c.lineTo(0,side*24)
      c.moveTo(6,side*27);c.lineTo(28,side*27)
    }
    c.strokeStyle='#9cf5eb';c.lineWidth=4;c.stroke()
    c.restore()
  }
  c.restore()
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
  const safeIdx = Number.isFinite(index) ? Math.max(0, Math.floor(index)) : 0
  const n = Math.floor(safeIdx/BANK), d = Math.floor(n/15), r = Math.floor(Math.sqrt(d))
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
  const bays=p.y?4:2
  // Redistribute one side of some interior stations. Keep the 24 canonical
  // slots, alternating west/east hands and leaving a broad open quadrant.
  const sparse=p.y && (seed&4) ? seed%4 : -1
  const ring=Math.min(6,Math.floor(Math.max(p.x,p.y)/4))
  for(let bay=0;bay<bays;bay++){
    const points=[]
    const dense=sparse>=0&&(bay+2)%4===sparse
    const perBay=bay===sparse?3:dense?9:BANK/bays
    const right=bay%2===1, south=p.y!==0&&(bay===1||bay===2)
    // The front wall cuts off the southern half of row zero. Alternate
    // staggered shelves and two concentric islands there. Interior stations
    // have enough space for a looser crescent or a pair of trios per bay.
    const stagger=next(2), transpose=next(2), phase=next(360)*Math.PI/180
    for(let i=0;i<perBay;i++){
      let dx,dy
      if(bay===sparse){
        const angle=phase+2*Math.PI*i/3
        dx=286*Math.cos(angle)
        dy=286*Math.sin(angle)
      }else if(dense){
        dx=(i%3-1)*260+(Math.floor(i/3)%2?22:-22)
        dy=(Math.floor(i/3)-1)*267
      }else if(stagger){
        const cols=p.y?3:4, rows=perBay/cols, row=Math.floor(i/cols)
        dx=(i%cols-(cols-1)/2)*(p.y?258:185)+(row%2?27:-27)
        dy=(row-(rows-1)/2)*(p.y?490:266)+(i%2?(p.y?23:16):(p.y?-23:-16))
      }else{
        const radius=p.y?282:i<8?307:130
        const angle=phase+2*Math.PI*i/(p.y?6:i<8?8:4)+(i>=8?Math.PI/8:0)
        dx=radius*Math.cos(angle)
        dy=radius*Math.sin(angle)
      }
      if(transpose)[dx,dy]=[dy,dx]
      const jitter=p.y?19:15, halfJitter=jitter>>1
      const x=482+Math.round(dx)+next(jitter)-halfJitter+(p.y?ring*6:0)
      const y=(p.y?465:500)+Math.round(dy)+next(jitter)-halfJitter+(p.y?ring*6:0)
      points.push([right?x:-x,south?y:-y])
    }
    for(let i=0;i<perBay;i++){
      const index=next(points.length)
      // Fill the three vacant slots on the same side from the larger bay.
      const slot=i>=6&&dense?(i-3)*bays+sparse:i*bays+bay
      layout[slot]=points.splice(index,1)[0]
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

// Resolve canonical stops for each unique catalog entry (zero duplicate copies).
export function walkInDirectory(walkIn,catalogue) {
  const len=catalogue?.length??0
  const out=new Map()
  if(!len)return out
  for(let i=0;i<len;i++){
    const id=catalogue[i]?.id
    if(id&&!out.has(id))out.set(id,directory(i))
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

function normalizePlacementList(raw) {
  if(!raw)return []
  if(Array.isArray(raw))return raw.filter(p=>p&&typeof p.id==='string')
  if(raw instanceof Map)return [...raw.values()].filter(p=>p&&typeof p.id==='string')
  if(typeof raw==='object'){
    if(raw.placements&&typeof raw.placements==='object')return Object.values(raw.placements).filter(p=>p&&typeof p.id==='string')
    return Object.values(raw).filter(p=>p&&typeof p.id==='string')
  }
  return []
}

function buildPlacementIndex(rawPlacements, carriedIds = null, catalog = null) {
  const list=normalizePlacementList(rawPlacements)
  if(!list.length)return null
  const dedupMap=new Map()
  const occupiedSlots=new Set()
  for(const pl of list){
    dedupMap.set(pl.id,pl)
    if(pl.slot&&Number.isInteger(pl.slot.x)&&Number.isInteger(pl.slot.y)&&Number.isInteger(pl.slot.slotIndex)){
      occupiedSlots.add(`${pl.slot.x},${pl.slot.y},${pl.slot.slotIndex}`)
    }
  }
  const catalogById=new Map()
  if(Array.isArray(catalog)){
    let slotCursor=0
    for(let i=0;i<catalog.length;i++){
      const g=catalog[i]
      if(!g||typeof g.id!=='string')continue
      if(!catalogById.has(g.id))catalogById.set(g.id,g)
      if(!dedupMap.has(g.id)){
        let st=null,slotIdx=0,sk=''
        while(true){
          st=directory(slotCursor)
          slotIdx=slotCursor%BANK
          sk=`${st.x},${st.y},${slotIdx}`
          slotCursor++
          if(!occupiedSlots.has(sk))break
        }
        occupiedSlots.add(sk)
        const layout=layoutForStation(st)
        const [dx,dy]=layout[slotIdx]
        const wx=st.x*W+dx
        const wy=-st.y*H+dy
        dedupMap.set(g.id,{
          id:g.id,
          title:g.title||g.name||g.id,
          kind:g.kind||'roc',
          vmFamily:g.vmFamily||g.systemId||null,
          origin:g.origin||'repo',
          isVmHost:Boolean(g.isVmHost),
          slot:{x:st.x,y:st.y,slotIndex:slotIdx},
          worldPos:{x:wx,y:wy},
          slotOffset:{dx:0,dy:0},
          familyAccent:getFamilyAccentColor(g),
          ephemeral:true,
        })
      }
    }
  }
  const deduped=[...dedupMap.values()]
  const byStation=new Map()
  const byId=new Map()
  for(const pl of deduped){
    const wx=Number.isFinite(pl.worldPos?.x)?pl.worldPos.x:(pl.slot?pl.slot.x*W:0)
    const wy=Number.isFinite(pl.worldPos?.y)?pl.worldPos.y:(pl.slot?-pl.slot.y*H:0)
    const st=worldToStation(wx,wy)
    const sk=st.x+','+st.y
    if(!byStation.has(sk))byStation.set(sk,[])
    byStation.get(sk).push(pl)
    byId.set(pl.id,{placement:pl,station:st})
  }
  return {byStation,byId,catalogById,carriedIds:carriedIds instanceof Set?carriedIds:new Set(),size:deduped.length}
}

function overlapsAny(x,y,w,h,boxes,pad=24){
  for(const b of boxes){
    if(Math.abs(x-b.x)<(w+b.w)/2+pad && Math.abs(y-b.y)<(h+b.h)/2+pad)return true
  }
  return false
}

function tile(p, catalog, placementState = null) {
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
    add('drop','',INTERSECTION_DROP_DX,INTERSECTION_DROP_DY,64,40,{solid:false})
    for(const v of outlets){
      const station={...p,port:v.port}
      if(outlet(station))add('iris',dot(station),v.dx,v.dy,60,40,{solid:false,station})
    }
    if (placementState && placementState.size > 0) {
      const stationList=placementState.byStation.get(p.x+','+p.y)??[]
      const occupiedSlots=[]
      const cabBoxes=[]
      for(const pl of stationList){
        if(placementState.carriedIds.has(pl.id))continue
        const baseGame=placementState.catalogById.get(pl.id)
        const game=baseGame
          ? {...baseGame,kind:baseGame.kind??pl.kind,vmFamily:baseGame.vmFamily??pl.vmFamily,origin:baseGame.origin??pl.origin,isVmHost:baseGame.isVmHost??pl.isVmHost}
          : {id:pl.id,title:pl.title||pl.id,kind:pl.kind,vmFamily:pl.vmFamily,origin:pl.origin,isVmHost:pl.isVmHost}
        const wx=Number.isFinite(pl.worldPos?.x)?pl.worldPos.x:X
        const wy=Number.isFinite(pl.worldPos?.y)?pl.worldPos.y:Y
        const slotIdx=Number.isInteger(pl.slot?.slotIndex)?pl.slot.slotIndex:0
        const familyAccent=pl.familyAccent||getFamilyAccentColor(pl)
        add('cabinet',game.title||pl.title||pl.id,wx-X,wy-Y,50,48,{
          game,
          primary:true,
          slot:slotIdx,
          registeredSlot:pl.slot,
          worldPos:{x:wx,y:wy},
          slotOffset:pl.slotOffset??{dx:0,dy:0},
          familyAccent,
          placement:pl,
        })
        cabBoxes.push({x:wx,y:wy,w:50,h:48})
        if(pl.slot&&pl.slot.x===p.x&&pl.slot.y===p.y&&Number.isInteger(pl.slot.slotIndex)){
          occupiedSlots.push(pl.slot.slotIndex)
        }
      }
      const sparseProps=generateSparseBlockProps(p,occupiedSlots)
      for(const prop of sparseProps){
        if(!overlapsAny(X+prop.dx,Y+prop.dy,prop.w,prop.h,cabBoxes,20)){
          add(prop.kind,'',prop.dx,prop.dy,prop.w,prop.h)
        }
      }
      const perim=[
        ['shelf',-970,-400,156,54],['shelf',-970,-240,156,54],['shelf',985,-410,144,54],
        ['crate',-980,-30,66,58],['crate',-910,42,52,44],['crate',950,-30,66,58],['crate',1018,42,52,44],
        ...(p.y?[['shelf',-970,380,156,54],['shelf',985,380,144,54]]:[['crate',-860,156,66,54],['crate',860,156,66,54]]),
      ]
      for(const [kind,dx,dy,w,h] of perim){
        if(!overlapsAny(X+dx,Y+dy,w,h,cabBoxes,16))add(kind,'',dx,dy,w,h)
      }
    } else {
      const start=first(p)
      const layout=layoutForStation(p)
      for (let i=0;i<BANK && start+i<catalog.length;i++) {
        const index=start+i
        const game=catalog[index]
        if(!game)continue
        const [x,y]=layout[i]
        add('cabinet',game.title,x,y,50,48,{game,primary:true,slot:i,familyAccent:getFamilyAccentColor(game)})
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
function drawItem(c,o,active,open,shut,time,showOverhead=true,renderScreen=defaultDrawCabinetScreen) {
  c.save()
  c.translate(o.x,o.y)
  const lamp='#7bf8c0', silver='#b4c6cc', iron='#53657a', dark='#101c2a'
  oval(c,4,11,o.w*.64,o.h*.54,'#0005')
  if (o.kind==='cabinet') {
    const accent=o.familyAccent||o.placement?.familyAccent||(o.game?getFamilyAccentColor(o.game):null)||
      'hsl('+(((o.slot??0)*51+(o.station?.x??0)*93+(o.station?.y??0)*7)%360)+' 88% 66%)'
    box(c,-26,-62,52,81,dark)
    box(c,-24,-60,48,78,'#30425a')
    // Family accent side rails distinguish Roc, custom-WASM, web-published, and VM cartridge families.
    box(c,-25,-38,3,32,accent)
    box(c,22,-38,3,32,accent)
    box(c,-29,-62,58,21,dark)
    box(c,-27,-60,54,17,accent)
    const lines=fitLabel(o.label,11,2)
    if(lines.length<=1) lettering(c,lines[0]||'',0,-48,12,dark,52)
    else {
      lettering(c,lines[0],0,-53,9.5,dark,52)
      lettering(c,lines[1],0,-44,9.5,dark,52)
    }
    box(c,-19,-37,38,30,'#081327')
    c.save()
    c.translate(-16,-34)
    if(typeof c.rect==='function'&&typeof c.clip==='function'){
      c.beginPath?.()
      c.rect(0,0,32,23)
      c.clip()
    }
    const cabinetGame=o.game||{id:o.id||o.label,title:o.label}
    const drewMedia=typeof renderScreen==='function'&&renderScreen(c,cabinetGame,32,23,{desiredPx:o?.desiredPx})
    if(!drewMedia){
      box(c,0,0,32,23,active?accent:'#183148')
      for(let i=0;i<6;i++) box(c,2+i*5,17-(i+(o.slot??0))%4*3,4,4,active?dark:accent)
    }
    for(let y=1;y<23;y+=3) box(c,0,y,32,1,'#120c292c')
    box(c,1,1,14,1,'#ffffff66')
    c.restore()
    box(c,-26,-5,52,8,iron)
    box(c,-16,-8,2,7,silver)
    oval(c,-15,-9,3,3,'#f67867')
    for(let i=0;i<3;i++) oval(c,6+i*6,-2-i,2,2,lamp)
    box(c,-10,6,20,10,dark)
    box(c,4,8,2,6,accent)
    if(o.slotOffset&&(Math.abs(o.slotOffset.dx)>1||Math.abs(o.slotOffset.dy)>1)) {
      box(c,-24,15,8,4,'#ffbe55')
    }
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
  } else if(o.kind==='drop') {
    const headerTop=(Number.isFinite(o.station?.y)?(-o.station.y*H):(o.y-INTERSECTION_DROP_DY))-PIPE_HEADER_OFFSET-o.y
    const shaftTop=headerTop+PIPE_ELBOW_R
    const collarY=Math.round(shaftTop*0.5)
    const dir=o.dir===-1?-1:1
    oval(c,0,0,36,20,iron)
    oval(c,0,-2,30,16,dark)
    oval(c,0,-3,24,12,'#19404f')
    box(c,-(PIPE_GLASS_W+6)/2,shaftTop,PIPE_GLASS_W+6,-shaftTop,'#132f4399')
    box(c,-PIPE_GLASS_W/2,shaftTop,PIPE_GLASS_W,-shaftTop,'#a7ffff18')
    box(c,-10,shaftTop,8,-shaftTop,'#e2ffff14')
    for(const s of [-1,1]) {
      box(c,s*PIPE_RAIL_OFFSET-PIPE_RAIL_W/2,shaftTop,PIPE_RAIL_W,-shaftTop,silver)
      box(c,s*20-2,shaftTop+6,3,-shaftTop-8,'#c3fcff44')
    }
    oval(c,0,collarY,33,9,iron)
    oval(c,0,collarY-4,32,8,silver)
    oval(c,0,collarY-5,26,6,'#a7ffff22')
    if(showOverhead) {
      if(c.beginPath && c.arc && c.stroke) {
        const cx=dir*PIPE_ELBOW_R
        const a0=dir<0?0:Math.PI
        const a1=Math.PI*1.5
        const ccw=dir<0
        c.save()
        c.lineCap='butt'
        c.strokeStyle='#a7ffff24'
        c.lineWidth=PIPE_GLASS_W
        c.beginPath()
        c.arc(cx,shaftTop,PIPE_ELBOW_R,a0,a1,ccw)
        c.stroke()
        c.strokeStyle=silver
        c.lineWidth=PIPE_RAIL_W
        c.beginPath()
        c.arc(cx,shaftTop,PIPE_ELBOW_OUTER_R,a0,a1,ccw)
        c.stroke()
        c.beginPath()
        c.arc(cx,shaftTop,PIPE_ELBOW_INNER_R,a0,a1,ccw)
        c.stroke()
        c.restore()
      } else {
        box(c,dir<0?-PIPE_ELBOW_R-PIPE_GLASS_W/2:-PIPE_GLASS_W/2,headerTop,PIPE_ELBOW_R+PIPE_GLASS_W/2,PIPE_GLASS_W,'#a7ffff24')
      }
    } else {
      oval(c,0,shaftTop,34,9,iron)
      oval(c,0,shaftTop-3,32,8,silver)
      oval(c,0,shaftTop-4,26,6,'#a7ffff22')
    }
  } else if(o.kind==='tube') {
    const shaftTop=-PIPE_HEADER_OFFSET+PIPE_ELBOW_R
    oval(c,0,0,42,24,iron)
    oval(c,0,-3,36,20,dark)
    oval(c,0,-4,30,16,'#285561')
    // Vertical glass riser extending continuously into the overhead ceiling header run (-310 centerline).
    box(c,-(PIPE_GLASS_W+6)/2,shaftTop,PIPE_GLASS_W+6,-shaftTop,'#132f4399')
    box(c,-PIPE_GLASS_W/2,shaftTop,PIPE_GLASS_W,-shaftTop,'#a7ffff22')
    box(c,-12,shaftTop,10,-shaftTop,'#e2ffff18')
    for(const s of [-1,1]) {
      box(c,s*PIPE_RAIL_OFFSET-PIPE_RAIL_W/2,shaftTop,PIPE_RAIL_W,-shaftTop+2,silver)
      box(c,s*21-2,shaftTop+16,4,-shaftTop-18,'#c3fcff58')
      box(c,s<0?-31:31-shut*31,-100,31*shut,105,'#90d3d5b0')
    }
    // Open collar flange rings (translucent glass center, never a closed cap on top).
    for(const y of [shaftTop+43,Math.round(shaftTop*0.45)]) {
      oval(c,0,y,38,11,iron)
      oval(c,0,y-4,37,10,silver)
      oval(c,0,y-5,31,7,'#a7ffff26')
    }
    for(let i=-2;i<=2;i++) box(c,i*9-3,-105,6,4,shut?'#ffc868':lamp)
    // Smooth corner bend elbow joining vertical riser seamlessly to ceiling header pipe when riding.
    if(showOverhead) {
      if(c.beginPath && c.arc && c.stroke) {
        c.save()
        c.lineCap='butt'
        c.strokeStyle='#a7ffff28'
        c.lineWidth=PIPE_GLASS_W
        c.beginPath()
        c.arc(PIPE_ELBOW_R,shaftTop,PIPE_ELBOW_R,Math.PI,Math.PI*1.5,false)
        c.stroke()
        c.strokeStyle=silver
        c.lineWidth=PIPE_RAIL_W
        c.beginPath()
        c.arc(PIPE_ELBOW_R,shaftTop,PIPE_ELBOW_OUTER_R,Math.PI,Math.PI*1.5,false)
        c.stroke()
        c.beginPath()
        c.arc(PIPE_ELBOW_R,shaftTop,PIPE_ELBOW_INNER_R,Math.PI,Math.PI*1.5,false)
        c.stroke()
        c.restore()
      } else {
        box(c,-PIPE_GLASS_W/2,-PIPE_HEADER_OFFSET,PIPE_ELBOW_R+PIPE_GLASS_W/2,PIPE_GLASS_W,'#a7ffff28')
      }
    } else {
      oval(c,0,shaftTop,38,11,iron)
      oval(c,0,shaftTop-4,37,10,silver)
      oval(c,0,shaftTop-5,31,7,'#a7ffff26')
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
  const {active=false,open=0,shut=0,time=0,showOverhead=true,drawCabinetScreen=defaultDrawCabinetScreen}=opts
  drawItem(c,o,active,open,shut,time,showOverhead,drawCabinetScreen)
}

export function warehouse(api) {
  const player=api.player, catalogue=api.catalog, tiles=new Map()
  const cabinetMedia=createCabinetMediaLoader({wake:()=>api.wake?.(),reduced:()=>Boolean(api.stage?.()?.still)})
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
  function placementFingerprint(raw){
    if(!raw)return ''
    const list=normalizePlacementList(raw)
    if(!list.length)return '0'
    let h=0x811c9dc5
    for(let i=0;i<list.length;i++){
      const pl=list[i]
      const wx=Number.isFinite(pl.worldPos?.x)?pl.worldPos.x:(pl.slot?pl.slot.x*W:0)
      const wy=Number.isFinite(pl.worldPos?.y)?pl.worldPos.y:(pl.slot?-pl.slot.y*H:0)
      const sig=`${pl.id}|${wx}|${wy}|${pl.slot?.x??''}|${pl.slot?.y??''}|${pl.slot?.slotIndex??''}|${pl.familyAccent??''}`
      for(let j=0;j<sig.length;j++){
        h^=sig.charCodeAt(j)
        h=Math.imul(h,0x01000193)
      }
    }
    return list.length+':'+(h>>>0)
  }
  const hasPlacementsGetter=typeof api.placements==='function'
  let manualPlacementsOverride=false
  let rawPlacements=hasPlacementsGetter?(api.placements()??null):(api.placements??api.cabinetPlacements??null)
  let lastPlacementFp=placementFingerprint(rawPlacements)
  let carriedIds=new Set()
  if(api.carriedCabinets instanceof Map){
    for(const cid of api.carriedCabinets.values()) if(typeof cid==='string'&&cid)carriedIds.add(cid)
  }else if(Array.isArray(api.carriedCabinets)){
    for(const entry of api.carriedCabinets){
      const cid=typeof entry==='string'?entry:entry?.cabinetId
      if(typeof cid==='string'&&cid)carriedIds.add(cid)
    }
  }
  let placementState=buildPlacementIndex(rawPlacements,carriedIds,catalogue)
  function refreshPlacements(){
    const nextRaw=!manualPlacementsOverride&&hasPlacementsGetter?(api.placements()??null):rawPlacements
    const nextFp=placementFingerprint(nextRaw)
    if(nextRaw!==rawPlacements||nextFp!==lastPlacementFp){
      rawPlacements=nextRaw
      lastPlacementFp=nextFp
      placementState=buildPlacementIndex(rawPlacements,carriedIds,catalogue)
      tiles.clear()
    }
  }
  function invalidateTiles(){
    tiles.clear()
  }
  function setPlacements(next){
    manualPlacementsOverride=true
    rawPlacements=next??null
    lastPlacementFp=placementFingerprint(rawPlacements)
    placementState=buildPlacementIndex(rawPlacements,carriedIds,catalogue)
    tiles.clear()
  }
  function setCarried(next){
    carriedIds=new Set()
    if(next instanceof Set){
      for(const cid of next) if(typeof cid==='string'&&cid)carriedIds.add(cid)
    }else if(next instanceof Map){
      for(const cid of next.values()) if(typeof cid==='string'&&cid)carriedIds.add(cid)
    }else if(Array.isArray(next)){
      for(const entry of next){
        const cid=typeof entry==='string'?entry:entry?.cabinetId
        if(typeof cid==='string'&&cid)carriedIds.add(cid)
      }
    }else if(next&&typeof next==='object'){
      for(const val of Object.values(next)){
        const cid=typeof val==='string'?val:val?.cabinetId
        if(typeof cid==='string'&&cid)carriedIds.add(cid)
      }
    }
    placementState=buildPlacementIndex(rawPlacements,carriedIds,catalogue)
    tiles.clear()
  }
  function getPlacement(id){
    refreshPlacements()
    return placementState?.byId?.get(id)?.placement??null
  }
  const get=p=>{
    refreshPlacements()
    if(count!==catalogue.length){
      tiles.clear()
      count=catalogue.length
      if(rawPlacements)placementState=buildPlacementIndex(rawPlacements,carriedIds,catalogue)
    }
    const k=p.x+','+p.y
    if(!tiles.has(k)){
      p={x:p.x,y:p.y}
      if(tiles.size>=48) tiles.delete(tiles.keys().next().value)
      tiles.set(k,tile(p,catalogue,placementState))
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
  let rides=[],live=()=>false
  function paintFixture(c,o,options={}){
    let open=0,shut=0
    if(o.kind==='tube'||o.kind==='iris')for(const r of rides){
      if(r.t<0||r.still)continue
      const back=r.from.kind==='iris', clock=back?LEG_SEC-r.t:r.t
      if(o.kind==='iris'&&dist(o,back?r.from:r.to)<1)
        open=Math.max(open,smooth((clock-3.6)/.26)*smooth((LEG_SEC-clock)/.19))
      if(o.kind==='tube'&&dist(o,back?r.to:r.from)<1)
        shut=Math.max(shut,smooth(clock/.36)*smooth((1.5-clock)/.3))
    }
    const showOverhead=options.showOverhead ?? (options.riding !== undefined ? Boolean(options.riding) : true)
    const renderScreen=options.drawCabinetScreen ?? api.drawCabinetScreen ?? cabinetMedia.drawCabinetScreen
    drawWarehouseItem(c,o,{...options,active:o.game&&live(o),open,shut,showOverhead,drawCabinetScreen:renderScreen})
  }
  function draw(c,x,y,w,h,opts={}) {
    const skipProps=!!opts?.skipProps
    const visitors=remote()
    rides=visitors.filter(u=>u.ride).map(u=>u.ride)
    if(trip)rides.push(trip)
    const people=visitors.filter(u=>u.game && Math.abs(u.x-x)<w/2+200 && Math.abs(u.y-y)<h/2+200)
    live=activity(people)
    const queue=[]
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
      const showOverhead=Boolean(opts?.riding ?? !!trip)
      for(const o of queue.sort((a,b)=>a.y-b.y)) {
        paintFixture(c,o,{time,showOverhead})
      }
      if(showOverhead) drawOverhead(c,x,y,w,h)
    }
    c.restore()
  }
  function drawOverhead(c,x,y,w,h) {
    if(!c?.beginPath||!c?.stroke)return
    const silver='#b4c6cc',iron='#53657a'
    const drawPipe=(x1,y1,x2,y2)=>{
      const horiz=y1===y2
      c.beginPath()
      c.moveTo(x1,y1)
      c.lineTo(x2,y2)
      for(const [width,col] of [[PIPE_GLASS_W+6,'#132f4399'],[PIPE_GLASS_W,'#78bacb88'],[PIPE_GLASS_W-7,'#204c6688'],[PIPE_GLASS_W-13,'#31667788'],[PIPE_GLASS_W-19,'#193d5288']]){
        c.lineWidth=width;c.strokeStyle=col;c.stroke()
      }
      c.lineWidth=PIPE_RAIL_W;c.strokeStyle=silver
      c.beginPath()
      if(horiz){
        c.moveTo(x1,y1-PIPE_RAIL_OFFSET);c.lineTo(x2,y2-PIPE_RAIL_OFFSET)
        c.moveTo(x1,y1+PIPE_RAIL_OFFSET);c.lineTo(x2,y2+PIPE_RAIL_OFFSET)
      }else{
        c.moveTo(x1-PIPE_RAIL_OFFSET,y1);c.lineTo(x2-PIPE_RAIL_OFFSET,y2)
        c.moveTo(x1+PIPE_RAIL_OFFSET,y1);c.lineTo(x2+PIPE_RAIL_OFFSET,y2)
      }
      c.stroke()
      const lo=horiz?Math.min(x1,x2):Math.min(y1,y2)
      const hi=horiz?Math.max(x1,x2):Math.max(y1,y2)
      c.strokeStyle='#9cf5eb88';c.lineWidth=4
      const flange=PIPE_RAIL_OFFSET+3
      for(let d=lo+71;d<hi;d+=142){
        c.beginPath()
        if(horiz){c.moveTo(d,y1-flange);c.lineTo(d,y1+flange)}
        else{c.moveTo(x1-flange,d);c.lineTo(x1+flange,d)}
        c.stroke()
      }
    }
    c.save()
    c.lineCap='butt'
    c.lineJoin='round'
    visible(x,y,w+400,h+1020,p=>{
      const X=p.x*W,Y=-p.y*H
      const left=p.x===0?X+PIPE_ELBOW_R:X-HALF_W
      const right=X+HALF_W
      const headerY=Y-PIPE_HEADER_OFFSET
      // Persistent east-west ceiling header at y = Y - PIPE_HEADER_OFFSET.
      if(Math.abs(headerY-y)<=h/2+120) drawPipe(left,headerY,right,headerY)
      // Persistent parallel westbound return header on walk-in rows.
      if(p.y%4===0&&Math.abs(Y-502-y)<=h/2+120) drawPipe(left,Y-502,right,Y-502)
      // Persistent north-south distribution spine on walk-in columns.
      if(p.x%4===0&&Math.abs(X+360-x)<=w/2+120){
        const bottom=p.y===0?headerY:Y+HALF_H
        drawPipe(X+360,Y-HALF_H,X+360,bottom)
        for(const jy of (p.y%4===0?[headerY,Y-502]:[headerY])){
          c.fillStyle=iron
          c.beginPath()
          c.ellipse(X+360,jy,38,38,0,0,Math.PI*2)
          c.fill()
          c.fillStyle='#a7ffff22'
          c.beginPath()
          c.ellipse(X+360,jy,30,30,0,0,Math.PI*2)
          c.fill()
        }
      }
    })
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
      if(!plan.length){api.say('NOT FOUND');return}
    } else {
      plan=[{from:o.station,to:target,fromKind:'tube',toKind:'iris',returning:false,underground:false}]
    }
    const resolved=[]
    for(const leg of plan) {
      const from=get(leg.from).find(v=>v.kind===leg.fromKind&&v.station.port===leg.from.port)
      const to=get(leg.to).find(v=>v.kind===leg.toKind&&v.station.port===leg.to.port)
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
    let displayed=recent,confirmed=recent,history=null
    let message='WELCOME'
    if((full||mode==='activate')&&!confirmed[k]&&!prefs.entries[k]){
      message=Object.keys(prefs.entries).length?'REGISTERED':'INITIALIZED'
      prefs.entries[k]=s
      save()
    }
    const quick=mode==='quick', init=mode==='activate'
    const panel=api.panel((full?'MAP':back?'RETURN':'TUBE')+'  /  '+(back?dot(s):key(s)))
    const index=full?walkInDirectory(s,catalogue):null
    if(full&&placementState&&placementState.size>0){
      for(const [id,rec] of placementState.byId){
        if(rec?.station)index.set(id,rec.station)
      }
    }
    if(full)api.contacts?.protect()
    panel.innerHTML=`
    <section class="freight">
    <div role="status" aria-live="polite"></div>
    ${full?'<canvas width="620" height="508" aria-label="Cabinet and visitor positions"></canvas>':''}
    <form><input aria-label="X" type="text" inputmode="text" autocomplete="off" spellcheck="false" required>,<input aria-label="Y" type="text" inputmode="text" autocomplete="off" spellcheck="false" required>
    <button type="button" aria-label="Bookmark">☆</button><button type="button">Copy</button><button>Go</button></form>
    <aside hidden>Great distance. <button>OK</button><button>Cancel</button></aside>
    ${full?'<div class="freight-tools"><button type="button" data-random-cabinet>Random cabinet</button></div>':''}
    <input type="search" aria-label="Find" placeholder="Search">
    <nav></nav></section>`
    const q=sel=>panel.querySelector('.freight '+sel)
    const status=q('div'),screen=q('canvas'),form=q('form'),ask=q('aside'),search=q('[type=search]'),list=q('nav'),randBtn=q('[data-random-cabinet]')
    const [X,Y,mark,copy]=form.elements
    search.hidden=!full&&!back
    const c=full?screen.getContext('2d'):null
    if(screen)screen.hidden=!full
    form.hidden=false
    if(randBtn){
      randBtn.hidden=!full
      randBtn.onclick=()=>{
        const pick=pickRandomCabinetStation(catalogue)
        const loc=index.get(pick.game?.id)??pick.station
        const machine=get(loc).find(o=>o.game?.id===pick.game?.id)
        choose(machine?nearestOutlet(loc,machine):loc,pick.game?.title??dot(loc),pick.game?.id??'')
      }
    }
    const allowed=p=>p && (!back || confirmed[key(p)] ||
      (Object.keys(confirmed).length && (p.port||!entry(p)||String(X.value).endsWith('.'))&&key(p)!==k))
    let chosen=s, hits=[], focused='', pages=16
    function remember(p){
      if(!full||!p)return
      // Keep the legacy last choice for old clients. A different walk-in
      // must not overwrite this entrance's preselected outlet.
      const saved=Array.isArray(prefs.selections)?prefs.selections:[prefs.selection]
      prefs.selection={walkIn:k,...p}
      prefs.selections=[prefs.selection,...saved.filter(v=>v?.walkIn&&v.walkIn!==k).slice(0,31)]
      save()
    }
    function choose(p,text,focus='',selected=true) {
      if(selected)remember(p)
      chosen=p
      focused=focus
      const [x,y]=fields(p)
      X.value=x
      Y.value=y
      X.scrollLeft=X.scrollWidth||0
      Y.scrollLeft=Y.scrollWidth||0
      status.textContent=text
      mark.textContent=prefs.marks[key(p)]?'★':'☆'
      ask.hidden=true
      paint()
    }
    function paint() {
      hits=[]
      if(!full)return
      box(c,0,0,620,508,'#042216')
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
            box(c,u-lw/2,v+20,lw,24,'#021910d8')
            lettering(c,o.label,u,v+38,21,'#95ffbd',lw-6)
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
          hits.push({u,v,p:o.game?nearestOutlet(p,o):o.station,title:o.label,focus:o.game?.id})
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
        const at=cell(person.x,person.y)
        if(address(at.x,at.y))hits.push({u,v,p:nearestOutlet(at,person),title:api.contacts?.label(person)??person.name})
      }
      for(let y=0;y<508;y+=6) box(c,0,y,620,2,'#0002')
    }
    if(full)screen.onclick=e=>{
      if(!full)return
      const r=screen.getBoundingClientRect()
      const x=(e.clientX-r.left)*620/r.width,y=(e.clientY-r.top)*508/r.height
      const d=h=>Math.hypot(h.u-x,h.v-y)
      const hit=hits.sort((a,b)=>d(a)-d(b))[0]
      if(hit&&d(hit)<28) choose(hit.p,hit.title,hit.focus)
    }
    function button(title,fn) {
      const b=document.createElement('button')
      b.type='button'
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
        displayed=Object.fromEntries(page.entries.map(p=>[key(p),p]))
        if(recent['0,0'])displayed['0,0']=recent['0,0']
        // Paging changes the rows on screen, not the validity of the
        // prefilled return address or the nearest transfer in the welcome.
        confirmed={...recent,...displayed}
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
        const addr=back?key(p):dot(p)
        const label=(mode==='quick'?'Go  ':'')+title+(genre?' · '+genre:'')+'  '+addr
        const entry={
          title:label,
          id:meta?.id??focus,
          address:addr,
          slot:meta?.slot,
          primaryGenre:meta?.primaryGenre,
          genres:meta?.genres
        }
        if(matchesWarehouseQuery(entry,needle)&&n++<pages) button(label,()=>{
          choose(p,title,focus)
          if(quick)form.onsubmit({preventDefault(){}})
        })
      }
      for(const p of Object.values(back?displayed:prefs.marks)){
        if(quick&&!prefs.visited[key(p)])continue
        row(p,back?'↩':'★')
      }
      if(back)for(const p of Object.values(prefs.marks)){
        if(!prefs.visited[key(p)]||key(p)===k||!matchesWarehouseQuery({title:dot(p),address:dot(p)},needle))continue
        if(n++<pages)button('↩  ★ '+dot(p),()=>begin(o,{...p,kind:'iris'},history))
      }
      if(full){
        for(const u of remote()) {
          const here=cell(u.x,u.y)
          const visitor=api.contacts?.label(u)??u.name
          if(!address(here.x,here.y))continue
          row(nearestOutlet(here,u),'● '+visitor)
          const id=u.game?.id??u.game
          if(!id) continue
          const machine=get(here).find(o=>o.game?.id===id&&dist(o,u)<115)
          if(machine)row(nearestOutlet(here,machine),'▣ '+machine.label+' · '+visitor,id,machine.game)
        }
        const seenIds = new Set()
        for(let i=0;i<catalogue.length&&n<=pages;i++){
          const g=catalogue[i]
          if(!g?.id || seenIds.has(g.id)) continue
          seenIds.add(g.id)
          const loc=index.get(g.id)
          const machine=get(loc).find(o=>o.game?.id===g.id)
          if(machine)row(nearestOutlet(loc,machine),g.title,g.id,g)
        }
      }
      if(n>pages) button('…',()=>{ pages+=16;refresh() })
      if(cursor)button('Older stops',older)
      if(history)button('Recent stops',()=>{
        if(loading)return
        history=null;displayed=confirmed=recent;cursor=snapshot.nextCursor;pages=16
        refresh()
        status.textContent='Recent stops'
      })
    }
    mark.hidden=!full
    mark.onclick=()=>{
      const p=readStop(X.value,Y.value)
      if(!p){status.textContent='NOT FOUND';return}
      if(prefs.marks[key(p)]) delete prefs.marks[key(p)]
      else prefs.marks[key(p)]=p
      save();choose(p,dot(p));refresh()
    }
    copy.onclick=async()=>{
      const p=readStop(X.value,Y.value)
      if(!p){status.textContent='NOT FOUND';return}
      try { await navigator.clipboard.writeText(key(p)); status.textContent='COPIED' }
      catch { status.textContent=key(p) }
    }
    form.oninput=()=>{
      ask.hidden=true
      const p=readStop(X.value,Y.value)
      if(p){remember(p);status.textContent=back&&confirmed[key(p)]?key(p):dot(p)}
    }
    form.onsubmit=e=>{
      e.preventDefault()
      let regFailed=false
      try{registered()}catch{regFailed=true}
      const p=readStop(X.value,Y.value)
      if(!allowed(p)) {status.textContent='NOT FOUND';return}
      if(!api.online()||(back&&regFailed)){status.textContent='MAINTENANCE';return}
      if(!back&&Math.max(p.x,p.y)>100){
        let remote=null,freightFailed=false
        try{remote=api.freight?.()??null}catch{freightFailed=true}
        if((regFailed||freightFailed)&&!prefs.warned){
          status.textContent='MAINTENANCE'
          return
        }
        if(remote&&!remote.warned){
          let ok
          try{ok=api.registerStation(s,{x:p.x,y:p.y})}catch{ok=false}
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
      const disc=back&&(p.port||!entry(p)||String(X.value).endsWith('.'))
      begin(o,back?{...p,kind:disc?'iris':'tube'}:p,history)
    }
    search.oninput=()=>{pages=16;refresh()}
    refresh()
    const preset=prefs.selection?.walkIn===k?prefs.selection:
      Array.isArray(prefs.selections)?prefs.selections.find(v=>v?.walkIn===k):null
    const nearest=back?closestWalkIn(s,listWalkIns(confirmed)):null
    const initial=back?nearest:(quick||full)?validPt(preset):null
    choose(initial||s,initial&&quick?dot(initial):message,'',false)
    if(full||init) {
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
      if(!full)return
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
      map(o,'quick')
    } else {
      const now=performance.now()
      taps=now-last<650?taps+1:1
      last=now
      if(taps>=3){taps=0;map(o,'activate')}
    }
    return true
  }
  function cancel(reset=true) {
    if(!trip)return
    if(reset) Object.assign(player,trip.start)
    signal('cancel')
    trip=null
  }
  function abort() {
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
        if(address(p.x,p.y))for(const o of get(p)){
          if(o.kind==='iris'&&dist(o,player)<34){visit(o.station);break}
        }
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
    const clickAt=from.kind==='iris'?LEG_SEC-3.6:3.6
    if(t>=clickAt&&before<clickAt) api.sound('click')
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
    if(t<0){drawPlayer(c,subject.x,subject.y);return}
    const returning=from.kind==='iris'
    const {clock,angle}=tubeFrame(from,to,t)
    c.save()
    c.translate(subject.x,subject.y)
    if(clock>=3.39&&clock<3.86){
      if(clock<3.6){
        // Keep the buried spur fixed in world space as the indicator travels.
        // An iris is a floor opening, with no vertical intake of its own.
        const walk=returning?to:from,iris=returning?from:to
        const end=track(walk,iris).at(-1)
        c.beginPath()
        c.moveTo(end.u-subject.x,end.v-subject.y)
        c.lineTo(iris.x-subject.x,end.v-subject.y)
        c.lineTo(iris.x-subject.x,iris.y-subject.y)
        c.lineJoin='round'
        c.strokeStyle='#072536aa';c.lineWidth=14;c.stroke()
        c.strokeStyle='#7bf8c099';c.lineWidth=3;c.stroke()
      }
      const progress=clamp((clock-3.39)/.47)
      oval(c,0,-2,28+progress*10,16+progress*6,'#08242b99')
      oval(c,0,-2,18+progress*14,11+progress*8,'#94ffd633')
      oval(c,0,-2,8+progress*11,5+progress*6,'#94ffdacc')
      oval(c,0,-2,6,3.5,'#7bf8c0cc')
    } else {
      if(clock>=3.86){
        // A short empty aperture before the head clears the floor.
        c.beginPath()
        c.rect(-64,-126,128,129)
        c.clip()
        c.translate(0,(1-smooth((clock-4.1)/.9))*78)
      }
      c.translate(0,-24)
      drawTrack(c,returning?to:from,returning?from:to,subject,clock)
      c.rotate(angle+Math.PI/2)
      const squash=smooth(clock/.28)*(1-smooth((clock-3.24)/.15))
      const scale=smooshScale(subject?.scaleClass,squash)
      c.scale(scale.x,scale.y)
      drawPlayer(c,0,24)
    }
    c.restore()
  }
  function drawRemote(c,subject,avatar) {
    drawRide(c,(ctx,x,y)=>avatar(ctx,{...subject,x,y}),subject.ride,subject)
  }
  return {objects,draw,drawOverhead,paint:paintFixture,act,step,riding:()=>!!trip,drawRide,drawRemote,cancel,abort,setPlacements,setCarried,invalidateTiles,getPlacement}
}
