// Super • Hotel time, environmental audio and free play
import { pitches } from './floor.mjs'
import { WAREHOUSE_HALF_W } from './tube.mjs'

export const MAX_BALL_SPEED = 800
export const MAX_SUBSTEPS = 256
const BARRIER_CELL = 512
const clamp = (x, min=0, max=1) => Math.max(min, Math.min(max, x))
const distance = (p, q) => Math.hypot(p.x-q.x, p.y-q.y)
const inside = (p, o, r=0) => Math.abs(p.x-o.x)<o.w/2+r && Math.abs(p.y-o.y)<o.h/2+r
const tau = 2*Math.PI, tick = 1/120, radius = 9
const day = 86400000
const random = n => ((Math.imul(n ^ n>>>16, 2654435761) >>> 0) / 4294967296)

export function reducedMotionIndicator(drunkDegree=0, prefersReducedMotion=false) {
  if(!prefersReducedMotion) return null
  const d = Number.isFinite(drunkDegree) ? clamp(drunkDegree, 0, 1) : 0
  if(d <= 0.01) return null
  const tellLevel = d >= 0.7 ? 3 : d >= 0.35 ? 2 : d >= 0.08 ? 1 : 0
  const label = d >= 0.65 ? 'heavy_intoxication' : d >= 0.25 ? 'tipsy' : 'mild'
  return { level: Number(d.toFixed(2)), label, tellLevel }
}

export const AUTO_CLOSE_MS = 1000
export const AUTO_CLOSE_GATES = Object.freeze(['gate1w','gate1s','gate1e','gate2w','gate2s','gate2e'])
const ROOM_RECTS = Object.freeze({
  arcade: Object.freeze({ name:'Arcade', x:-1460, y:220, w:1388, h:1620 }),
  den: Object.freeze({ name:'Den', x:840, y:220, w:2232, h:1080 }),
})

export const CHAT_CHANNELS = Object.freeze({
  global:  Object.freeze({ id:'global',  prefix:'/g', label:'Global',  radius:Infinity, coneHalfRad:Math.PI,      closeRadius:Infinity, bubble:true }),
  room:    Object.freeze({ id:'room',    prefix:'/r', label:'Room',    radius:Infinity, coneHalfRad:Math.PI,      closeRadius:Infinity, bubble:true }),
  say:     Object.freeze({ id:'say',     prefix:'/s', label:'Say',     radius:420,      coneHalfRad:Math.PI*0.65, closeRadius:96,       bubble:true }),
  yell:    Object.freeze({ id:'yell',    prefix:'/y', label:'Yell',    radius:960,      coneHalfRad:Math.PI*0.78, closeRadius:140,      bubble:true }),
  whisper: Object.freeze({ id:'whisper', prefix:'/w', label:'Whisper', radius:140,      coneHalfRad:Math.PI*0.55, closeRadius:48,       bubble:false }),
  cabinet: Object.freeze({ id:'cabinet', prefix:'/c', label:'Cabinet', radius:Infinity, coneHalfRad:Math.PI,      closeRadius:Infinity, bubble:true }),
})
const CHANNEL_ALIASES = new Map([
  ['g','global'],['global','global'],
  ['r','room'],['room','room'],
  ['s','say'],['say','say'],
  ['y','yell'],['yell','yell'],
  ['w','whisper'],['whisper','whisper'],
  ['c','cabinet'],['cabinet','cabinet'],
])
const CHAT_PREFIX_RE = /^\/(global|room|say|yell|whisper|cabinet|g|r|s|y|w|c)(?:\s+([\s\S]*))?$/i

export function parseChatChannel(rawText, explicitChannel='') {
  const input = typeof rawText === 'string' ? rawText : ''
  const trimmed = input.trim()
  const match = CHAT_PREFIX_RE.exec(trimmed)
  if (match) {
    const channel = CHANNEL_ALIASES.get(match[1].toLowerCase()) ?? 'say'
    const text = (match[2] ?? '').trim()
    return { channel, text, explicit:true, prefixed:true }
  }
  const normalized = typeof explicitChannel === 'string' ? CHANNEL_ALIASES.get(explicitChannel.toLowerCase()) : undefined
  if (normalized) return { channel:normalized, text:trimmed, explicit:true, prefixed:false }
  return { channel:'say', text:trimmed, explicit:false, prefixed:false }
}

function facingVector(actor) {
  const dir = actor?.facing ?? actor?.seat?.facing
  if (dir === 'n' || dir === 'north') return [0, -1]
  if (dir === 's' || dir === 'south') return [0, 1]
  if (dir === 'w' || dir === 'west') return [-1, 0]
  if (dir === 'e' || dir === 'east') return [1, 0]
  return [actor?.face === -1 ? -1 : 1, 0]
}

export function canHearMessage(speaker, listener, channel='say', opts={}) {
  if (!speaker || !listener) return false
  if (speaker === listener || (speaker.id && listener.id && speaker.id === listener.id)) return true
  const ch = CHANNEL_ALIASES.get(String(channel ?? 'say').toLowerCase()) ?? 'say'
  const spec = CHAT_CHANNELS[ch]
  if (ch === 'global') return true
  if (ch === 'cabinet') return typeof speaker.game === 'string' && speaker.game !== '' && speaker.game === listener.game
  if (ch === 'room') {
    const roomFn = typeof opts?.room === 'function' ? opts.room : null
    if (roomFn && Number.isFinite(speaker.x) && Number.isFinite(speaker.y) && Number.isFinite(listener.x) && Number.isFinite(listener.y)) {
      return roomFn(speaker.x, speaker.y) === roomFn(listener.x, listener.y)
    }
    if (typeof speaker.room === 'string' && typeof listener.room === 'string') return speaker.room === listener.room
    return true
  }
  if (!Number.isFinite(speaker.x) || !Number.isFinite(speaker.y) || !Number.isFinite(listener.x) || !Number.isFinite(listener.y)) {
    return false
  }
  const dx = listener.x - speaker.x
  const dy = listener.y - speaker.y
  const d = Math.hypot(dx, dy)
  if (!Number.isFinite(d) || d > spec.radius) return false
  if (d <= spec.closeRadius) return true
  const [fx, fy] = facingVector(speaker)
  const dot = (dx * fx + dy * fy) / d
  return dot >= Math.cos(spec.coneHalfRad) - 1e-9
}

export function alcoholStage(drunkDegree=0, prefersReducedMotion=false) {
  const d = Number.isFinite(drunkDegree) ? clamp(drunkDegree, 0, 1) : 0
  if (d < 0.15) {
    return { level:d, tier:'sober', saturate:1, brightness:1, blurPx:0, swayX:0, swayY:0, badge:'' }
  }
  if (prefersReducedMotion) {
    return {
      level:d,
      tier:d >= 0.65 ? 'heavy' : 'moderate',
      saturate:1, brightness:1, blurPx:0, swayX:0, swayY:0,
      badge:d >= 0.65 ? 'Steady view · heavy buzz' : 'Steady view · warm buzz',
    }
  }
  if (d < 0.65) {
    const k = (d - 0.15) / 0.5
    return {
      level:d,
      tier:'moderate',
      saturate:Number((1.18 + k * 0.22).toFixed(3)),
      brightness:Number((1.04 + k * 0.08).toFixed(3)),
      blurPx:0, swayX:0, swayY:0, badge:'',
    }
  }
  const k = clamp((d - 0.65) / 0.35, 0, 1)
  return {
    level:d,
    tier:'heavy',
    saturate:Number((1.4 + k * 0.15).toFixed(3)),
    brightness:Number((1.12 + k * 0.05).toFixed(3)),
    blurPx:Number((0.6 + k * 1.6).toFixed(2)),
    swayX:Number((3 + k * 6).toFixed(2)),
    swayY:Number((2 + k * 4).toFixed(2)),
    badge:'',
  }
}

export function sky(ms) {
  const hour = ((ms/day - .25)%1+1)%1*24 // hotel clock UTC−6
  const sun = (hour-6)*Math.PI/12, forecast = Math.floor(ms/540000)
  // Interpolate the light level so the whole hotel never changes brightness
  // abruptly at a forecast boundary. Thunder only follows a settled storm.
  const phase=clamp((ms-forecast*540000)/45000)
  const cloud = random(forecast-1)+(random(forecast)-random(forecast-1))*phase*phase*(3-2*phase)
  const storm = cloud>.84
  return {
    night: hour<6 || hour>=19,
    sun, cloud, storm, rain:clamp((cloud-.65)/.25),
    light: clamp(.5+Math.sin(sun)*1.7)*(1-.55*cloud),
  }
}

export function strength(expiry, ms) {
  return Number.isFinite(expiry) ? clamp((expiry-ms)/120000) : 0
}

function collide(b, o) {
  if (b.z>(o.height??(o.kind==='rail'||o.kind==='gate'?28:100)) || !inside(b,o,radius)) return
  const dx = o.w/2+radius-Math.abs(b.x-o.x), dy = o.h/2+radius-Math.abs(b.y-o.y)
  const damp = o.kind==='net' ? .27 : .78
  if (dx<dy) {
    const s=Math.sign(b.x-o.x)||1
    b.x+=s*dx
    if(b.vx*s<0) b.vx*=-damp
  } else {
    const s=Math.sign(b.y-o.y)||1
    b.y+=s*dy
    if(b.vy*s<0) b.vy*=-damp
  }
}

// Keep collision work independent of distant furniture. Include rear and sides
// of the nets, never an invisible barrier on an unrailed touchline.
const dynamicKeys=['arcade','den','rails1','gate1w','gate1s','gate1e','rails2','gate2w','gate2s','gate2e','breakroom']
function solidAtKick(o,mask) {
  if(!Number.isInteger(mask)||!dynamicKeys.includes(o.key)||o.kind==='button') return o.solid
  const closed=k=>(mask&(1<<dynamicKeys.indexOf(k)))!==0
  return closed(o.key) && (!o.gateKey || closed(o.gateKey))
}
function sanitizeBall(raw) {
  const src = raw && typeof raw === 'object' ? raw : {}
  const b = {
    x: Number.isFinite(src.x) ? src.x : 0,
    y: Number.isFinite(src.y) ? src.y : 0,
    z: Number.isFinite(src.z) ? Math.max(0, src.z) : 0,
    vx: Number.isFinite(src.vx) ? src.vx : 0,
    vy: Number.isFinite(src.vy) ? src.vy : 0,
    vz: clamp(Number.isFinite(src.vz) ? src.vz : 0, -MAX_BALL_SPEED, MAX_BALL_SPEED),
  }
  if (Number.isInteger(src.mask)) b.mask = src.mask
  if (Number.isFinite(src.t)) b.t = src.t
  const speed = Math.hypot(b.vx, b.vy)
  if (!Number.isFinite(speed)) {
    b.vx = 0
    b.vy = 0
  } else if (speed > MAX_BALL_SPEED) {
    const scale = MAX_BALL_SPEED / speed
    b.vx *= scale
    b.vy *= scale
  }
  return b
}
function nearby(start, objects) {
  const solids=[]
  if(!Array.isArray(objects)) return solids
  for(const o of objects) {
    if(!o || !Number.isFinite(o.x) || !Number.isFinite(o.y) || !Number.isFinite(o.w) || !Number.isFinite(o.h)) continue
    if(!inside(start,o,1750)) continue
    if(o.kind==='net') {
      const field=pitches.find(p=>inside(o,p,55))
      if(!field) continue
      solids.push({...o,x:o.x+Math.sign(o.x-field.x)*o.w/2,w:4,height:58})
      for(const side of [-1,1]) solids.push({...o,y:o.y+side*o.h/2,h:4,height:58})
    } else if(o.kind!=='net_panel'&&solidAtKick(o,start.mask)) solids.push(o)
  }
  return solids
}

export function trajectory(start, objects) {
  const b=sanitizeBall(start)
  const obstacles=nearby(b,objects)
  const frames=[{...b}]
  let goal=-1
  for(let i=1;i<=720;i++) {
    const previous=b.x
    const stepDist=Math.hypot(b.vx*tick,b.vy*tick)
    // MAX_BALL_SPEED=800 at tick=1/120 yields <=6.67px/step (<7.5), keeping substeps=1
    // (collide() before drag differs by at most 1 ULP ~2.8e-14 vs aaac1bfa on bounce frames;
    // world.mjs:197 shares this exact trajectory() implementation).
    const substeps=Number.isFinite(stepDist)?Math.min(MAX_SUBSTEPS,Math.max(1,Math.ceil(stepDist/7.5))):1
    const subDt=tick/substeps
    for(let s=0;s<substeps;s++) {
      const prevX=b.x
      b.x+=b.vx*subDt
      b.y+=b.vy*subDt
      b.z+=b.vz*subDt
      b.vz-=860*subDt
      if(b.z<=0) {
        b.z=0
        b.vz=b.vz< -45 ? -b.vz*.48 : 0
      }
      for (const o of obstacles) collide(b,o)
      // Match server Warehouse western boundary (world.mjs bounds: x >= -WAREHOUSE_HALF_W for y < 220, #27723).
      // Only clamp when entering from the Warehouse side so airborne Arcade balls don't teleport east.
      if(prevX>=-WAREHOUSE_HALF_W&&b.y<220&&b.x<-WAREHOUSE_HALF_W&&b.z<=100){
        b.x=-WAREHOUSE_HALF_W
        if(b.vx<0)b.vx*=-.78
      }
    }
    const drag=b.z>0?.996:.989
    b.vx*=drag
    b.vy*=drag
    if(goal<0 && b.z<58) {
      for(const p of pitches) {
        if(Math.abs(previous-p.x)<p.w/2 && Math.abs(b.x-p.x)>=p.w/2 && Math.abs(b.y-p.y)<68-radius) goal=i
      }
    }
    frames.push({...b})
    if(!b.z && !b.vz && Math.hypot(b.vx,b.vy)<3) break
  }
  const last=frames.at(-1)
  last.vx=last.vy=last.vz=last.z=0
  return {frames,goal}
}

export function blocked(o, objects, people, room) {
  const target=o.key==='arcade'?'Arcade':o.key==='den'?'Den':null
  return people.some(p=> (target && room(p.x,p.y)===target) ||
    (o.kind==='button' ? objects.some(r=> (r.gateKey===o.key || (r.kind==='shutter' && r.key===o.key)) && inside(p,r,12)) : inside(p,o,12)))
}

const defaults = [
  {name:'Night ferry', notes:'1358.53.2469.642', bass:'1...4...2...5...', beat:96},
  {name:'Cherry soda', notes:'8.68.535.653243.', bass:'1.1.6.6.4.4.5.5.', beat:124},
  {name:'Green room', notes:'3.5..81.2.4.6.9.', bass:'1.......4.......', beat:72},
  {name:'Glass elevator', notes:'8.8.658.9.9.756.', bass:'1616414126265353', beat:138},
  {name:'Garden tape', notes:'1.3.5.8.6.5.3.2.', bass:'1.......5.......', beat:106},
]
const scale=[0,0,2,3,5,7,8,10,12,14]
const defaultCues={kick:[85,34],goal:[523,659,784],gate:[196,247],tube:[392,784],pool:[330,180],chess:[311,294],fridge:[135,85],glass:[1175,1568],click:[520,660],key:[740]}
const validTune=t=>typeof t==='string' && /^[.1-9]{16}$/.test(t)
function songbook(skin) {
  return defaults.map((record,i)=>{
    const alt=skin?.records?.[i]
    return (typeof alt?.name==='string' && validTune(alt.notes) && validTune(alt.bass) &&
      Number.isFinite(alt.beat) && alt.beat>=50 && alt.beat<=180) ? alt : record
  })
}

// Ray vs rectangle in normalized segment time, including parallel paths.
export function crosses(a,b,o) {
  let lo=0,hi=1
  for(const [k,r] of [['x',o.w/2],['y',o.h/2]]) {
    const d=b[k]-a[k],offset=o[k]-a[k]
    if(!d) {if(Math.abs(offset)>r) return false}
    else {
      const n=offset/d,span=r/Math.abs(d)
      lo=Math.max(lo,n-span)
      hi=Math.min(hi,n+span)
    }
  }
  return hi>=lo
}

const defaultMix={music:.76,ambience:.68,actions:.88,gentle:false}
export function mixSettings(saved) {
  const prefs={...defaultMix}
  for(const k of ['music','ambience','actions']) if(Number.isFinite(saved?.[k]))prefs[k]=clamp(saved[k])
  prefs.gentle=saved?.gentle===true
  return prefs
}
// Relative pressure after the direct path crosses common hotel furnishings.
// A solid wall remains much heavier than a low table or an upholstered seat.
const absorption=new Map([
  ['cabinet',.71],['shelf',.74],['fridge',.68],['bar',.82],['desk',.82],
  ['chair',.94],['table',.91],['cards',.91],['pool',.87],['rail',.94]
])
const MAX_CACHE_SPAN = 256
const barrierInternals = new WeakMap()
export function createBarrierCache(objects=[], cellSize=BARRIER_CELL) {
  const size = Number.isFinite(cellSize) && cellSize > 0 ? cellSize : BARRIER_CELL
  let ref = objects
  let stateVersion = 0
  let lastLen = 0
  let lastItems = []
  let allKinds = []
  let snapX = [], snapY = [], snapW = [], snapH = [], snapSolid = [], snapKind = []
  let grid = new Map()
  let all = []
  let solids = []
  let oversized = []
  function sameNum(a, b) { return a === b || (a !== a && b !== b) }
  function isBarrierKind(kind) { return absorption.has(kind) || kind === 'wall' || kind === 'shutter' || kind === 'gate' || kind === 'rail' }
  function rebuild(list) {
    ref = list
    const safe = Array.isArray(list) ? list : []
    lastLen = safe.length
    lastItems = safe.slice()
    allKinds = safe.map(o => o?.kind)
    all = safe.filter(o => o && isBarrierKind(o.kind))
    solids = []
    oversized = []
    snapX = new Array(all.length)
    snapY = new Array(all.length)
    snapW = new Array(all.length)
    snapH = new Array(all.length)
    snapSolid = new Array(all.length)
    snapKind = new Array(all.length)
    grid = new Map()
    for (let i = 0; i < all.length; i++) {
      const o = all[i]
      const sol = Boolean(o.solid)
      snapX[i] = o.x
      snapY[i] = o.y
      snapW[i] = o.w
      snapH[i] = o.h
      snapSolid[i] = sol
      snapKind[i] = o.kind
      if (!sol) continue
      solids.push(o)
      const w = Number.isFinite(o.w) ? Math.max(0, o.w) : 0
      const h = Number.isFinite(o.h) ? Math.max(0, o.h) : 0
      if (!Number.isFinite(o.x) || !Number.isFinite(o.y)) continue
      const x0 = Math.floor((o.x - w / 2) / size)
      const x1 = Math.floor((o.x + w / 2) / size)
      const y0 = Math.floor((o.y - h / 2) / size)
      const y1 = Math.floor((o.y + h / 2) / size)
      const nx = x1 - x0 + 1, ny = y1 - y0 + 1
      if (!Number.isFinite(nx) || !Number.isFinite(ny) || nx <= 0 || ny <= 0 || nx > MAX_CACHE_SPAN || ny > MAX_CACHE_SPAN || nx * ny > MAX_CACHE_SPAN) {
        oversized.push(o)
        continue
      }
      for (let gx = x0; gx <= x1; gx++) {
        for (let gy = y0; gy <= y1; gy++) {
          const k = gx + ',' + gy
          let bucket = grid.get(k)
          if (!bucket) { bucket = []; grid.set(k, bucket) }
          bucket.push(o)
        }
      }
    }
    stateVersion += 1
  }
  function isStale(target) {
    if (target !== ref) return true
    const safe = Array.isArray(target) ? target : []
    if (safe.length !== lastLen) return true
    for (let i = 0; i < lastLen; i++) {
      if (safe[i] !== lastItems[i] || safe[i]?.kind !== allKinds[i]) return true
    }
    for (let i = 0; i < all.length; i++) {
      const o = all[i]
      if (!sameNum(o.x, snapX[i]) || !sameNum(o.y, snapY[i]) || !sameNum(o.w, snapW[i]) || !sameNum(o.h, snapH[i]) || Boolean(o.solid) !== snapSolid[i] || o.kind !== snapKind[i]) {
        return true
      }
    }
    return false
  }
  function sync(nextObjects) {
    const target = nextObjects !== undefined ? nextObjects : ref
    if (isStale(target)) rebuild(target)
  }
  rebuild(objects)
  const pairCache = new Map()
  let cachedVersion = stateVersion
  function lookup(listener, source, copy) {
    if (cachedVersion !== stateVersion) {
      pairCache.clear()
      cachedVersion = stateVersion
    }
    if (!Number.isFinite(listener?.x) || !Number.isFinite(listener?.y) ||
        !Number.isFinite(source?.x) || !Number.isFinite(source?.y)) {
      return []
    }
    const x0 = Math.floor(Math.min(listener.x, source.x) / size)
    const x1 = Math.floor(Math.max(listener.x, source.x) / size)
    const y0 = Math.floor(Math.min(listener.y, source.y) / size)
    const y1 = Math.floor(Math.max(listener.y, source.y) / size)
    const nx = x1 - x0 + 1, ny = y1 - y0 + 1
    if (!Number.isFinite(nx) || !Number.isFinite(ny) || nx <= 0 || ny <= 0 || nx > MAX_CACHE_SPAN || ny > MAX_CACHE_SPAN || nx * ny > MAX_CACHE_SPAN) {
      return copy ? solids.slice() : solids
    }
    if (x0 === x1 && y0 === y1) {
      const bucket = grid.get(x0 + ',' + y0)
      if (!oversized.length) return bucket ? (copy ? bucket.slice() : bucket) : []
      const seen = new Set(bucket ?? [])
      const out = bucket ? bucket.slice() : []
      for (const o of oversized) if (!seen.has(o)) { seen.add(o); out.push(o) }
      return out
    }
    const spanKey = x0 + ',' + y0 + ':' + x1 + ',' + y1
    let cached = pairCache.get(spanKey)
    if (cached) return copy ? cached.slice() : cached
    const seen = new Set()
    cached = []
    for (let gx = x0; gx <= x1; gx++) {
      for (let gy = y0; gy <= y1; gy++) {
        const bucket = grid.get(gx + ',' + gy)
        if (!bucket) continue
        for (const o of bucket) {
          if (!seen.has(o)) { seen.add(o); cached.push(o) }
        }
      }
    }
    for (const o of oversized) {
      if (!seen.has(o)) { seen.add(o); cached.push(o) }
    }
    if (pairCache.size >= 512) pairCache.delete(pairCache.keys().next().value)
    pairCache.set(spanKey, cached)
    return copy ? cached.slice() : cached
  }
  function candidates(listener, source, nextObjects) {
    sync(nextObjects)
    return lookup(listener, source, true)
  }
  const api = {
    candidates,
    invalidate(nextObjects) { rebuild(nextObjects !== undefined ? nextObjects : ref); pairCache.clear(); cachedVersion = stateVersion },
    version: () => { sync(); return stateVersion },
    all: () => { sync(); return all.slice() },
  }
  barrierInternals.set(api, { sync, lookup })
  return api
}

function audibleWithList(listener,source,list) {
  if(!Number.isFinite(listener?.x)||!Number.isFinite(listener?.y)||
     !Number.isFinite(source?.x)||!Number.isFinite(source?.y))return 0
  const d=distance(listener,source)
  if(!Number.isFinite(d)||d>=1750)return 0
  let level=clamp((1750-d)/300)/(1+(d/390)**2)
  if(!Array.isArray(list))return level
  for(const o of list) {
    if(!o||o===source||!crosses(listener,source,o)||!o.solid)continue
    level*=absorption.get(o.kind)??.34
  }
  return level
}

export function audible(listener,source,barriers) {
  if(!Number.isFinite(listener?.x)||!Number.isFinite(listener?.y)||
     !Number.isFinite(source?.x)||!Number.isFinite(source?.y))return 0
  const d=distance(listener,source)
  if(!Number.isFinite(d)||d>=1750)return 0
  const internal=barriers&&barrierInternals.get(barriers)
  let list
  if(internal){internal.sync();list=internal.lookup(listener,source,false)}
  else list=barriers&&typeof barriers.candidates==='function'?barriers.candidates(listener,source):barriers
  return audibleWithList(listener,source,list)
}

// Duck quieter sources in a crowded sound field. Direct actions and local
// previews use dedicated gains and never participate in room masking.
export function soundField(listener,sources,barriers,gain=()=>1) {
  const audibleSources=new Map()
  if(!Number.isFinite(listener?.x)||!Number.isFinite(listener?.y)||!Array.isArray(sources))return audibleSources
  const internal=barriers&&barrierInternals.get(barriers)
  if(internal)internal.sync()
  let power=0
  const gains=new Map()
  for(const source of sources){
    const direct=internal
      ? audibleWithList(listener,source,internal.lookup(listener,source,false))
      : audible(listener,source,barriers)
    if(direct<.006)continue
    const rawG=gain(source)
    const g=Number.isFinite(rawG)?Math.max(0,Math.min(1e6,rawG)):0
    gains.set(source,g)
    power+=(direct*g)**2
    audibleSources.set(source,direct)
  }
  if(!Number.isFinite(power))power=0
  for(const [source,direct] of audibleSources){
    const g=gains.get(source)??0
    const weighted=(direct*g)**2
    const others=Number.isFinite(weighted)?Math.max(0,power-weighted):0
    audibleSources.set(source,direct/Math.sqrt(1+others*(1.7-direct)))
  }
  return audibleSources
}

const styles=['club','half-time','pop','rock']
export function denTime(ms,bpm,night,still) {
  // The floor advances on quarter notes and the synthesizer on sixteenths.
  const step=Math.floor(ms*bpm/15000)
  return {step,still,style:night?styles[Math.floor(step/128)%4]:'lounge',
    tile:still||!night?0:Math.floor(step/4)%8}
}
function denBand(local,style,beat,note,bass,volume) {
  const hz=n=>293.66*2**(scale[n]/12)
  const i=beat%16
  if(style==='lounge'){
    if(note!=='.'){
      local(hz(note),1.35,volume*.72)
      local(hz(note)*1.5,1.1,volume*.16,'sine',.035)
    }
    if(bass!=='.')local(hz(bass)/4,2,volume*.82)
    return
  }
  const rock=style==='rock',slow=style==='half-time',pop=style==='pop'
  const kick=rock||pop?i===0||i===6||i===10:slow?i===0||i===11:i%4===0
  if(kick)local(148,.21,volume*1.55,'sine',0,.24)
  if(slow?i===8:i%8===4) {
    local(240,.095,volume*.62,'triangle',0,.62)
    local(1040,.075,volume*.16,'square',.008,.63)
  }
  if(i%4===2||rock&&i%4===0)local(4810,.05,volume*.17,'triangle',0,.56)
  if(note!=='.'&&(!slow||i%2===0)){
    local(hz(note),pop ? .53 : .27,volume*(rock ? .31 : .6),rock?'square':'triangle')
    if(rock)local(hz(note)*.75,.24,volume*.28,'sawtooth')
    if(pop)local(hz(note)*1.5,.54,volume*.29,'sine',.05)
  }
  if(bass!=='.'&&(!slow||i%2===0)){
    local(hz(bass)/4,slow ? .53 : .27,volume*1.03,slow?'triangle':'sine',0,slow&&i%4===2 ? .68 : 1)
  }
}

const garden=[
  {kind:'songbird',x:-916,y:2316},{kind:'songbird',x:-492,y:2384},
  {kind:'songbird',x:192,y:2265}
]
export function birdPose(o,ms,weather,still=false){
  const window=o.kind==='window'
  if(weather.night || window&&(weather.rain>.35||random((still?0:Math.floor(ms/31000))+o.x)>=.42))return null
  const t=still?0:ms/1000,offset=random(o.x)*11
  const cycle=(t+offset)%9
  const a=clamp((cycle-2)/1.4), b=clamp((cycle-6)/1.4)
  const travel=window?0:a-b
  const hop=Math.abs(Math.sin(travel*Math.PI*4))
  return {
    x:Math.round(o.x+(window?30:travel*56)),y:Math.round(o.y-(window?13:hop*7)),
    face:cycle<5?1:-1,peck:!still&&cycle>7.7&&cycle<8,
  }
}

const ANDROID_AUDIO_PROTOCOL='id.audio/v1'
const ANDROID_AUDIO_MAX_CHARS=4096

function clampUnit(value,fallback=1){
  if(typeof value!=='number'&&typeof value!=='string') return fallback
  if(typeof value==='string'&&value.trim()==='') return fallback
  const n=Number(value)
  return Number.isFinite(n)?clamp(n,0,1):fallback
}

function audio(api) {
  const prefs=mixSettings(api.local('sound-light',null))
  const motion=globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')
  const gentle=()=>prefs.gentle||!!motion?.matches
  let records=songbook(api.skin)
  let cues={...defaultCues,...api.skin?.cues}
  function setSkin(nextSkin){
    records=songbook(nextSkin)
    cues={...defaultCues,...nextSkin?.cues}
  }
  let context, gain, muted=!!api.local('muted',false),failed=false
  let duckCount=0
  let savedAndroidMute=null
  const levels={}
  const android={
    port:null,
    stringMode:false,
    handlesSfx:false,
    handlesMusic:false,
    sfx:true,
    music:true,
    sfxVolume:1,
    musicVolume:1,
    haptics:true,
    captions:false,
    reducedMotion:false,
  }
  const channelGain=key=>{
    const base=clampUnit(prefs[key],0)
    if(!android.port) return base
    if(key==='music') return android.music ? base*android.musicVolume : 0
    return android.sfx ? base*android.sfxVolume : 0
  }
  const syncGains=()=>{
    if(!context||failed) return
    const target=muted||duckCount>0?0:.6
    if(gain){
      if(typeof gain.gain?.setTargetAtTime==='function') gain.gain.setTargetAtTime(target,context.currentTime,.015)
      else if(gain.gain) gain.gain.value=target
    }
    for(const key of ['music','ambience','actions']){
      if(!levels[key]) continue
      const v=channelGain(key)
      if(typeof levels[key].gain?.setTargetAtTime==='function') levels[key].gain.setTargetAtTime(v,context.currentTime,.025)
      else if(levels[key].gain) levels[key].gain.value=v
    }
  }
  const toAndroidPrefs=()=>({
    sfx:!muted && duckCount===0 && android.sfx && (prefs.actions>0 || prefs.ambience>0),
    music:!muted && duckCount===0 && android.music && prefs.music>0,
    sfxVolume:Math.round(clampUnit(Math.max(prefs.actions,prefs.ambience),0)*100)/100,
    musicVolume:Math.round(clampUnit(prefs.music,0)*100)/100,
    haptics:android.haptics,
    captions:android.captions,
    reducedMotion:Boolean(prefs.gentle || android.reducedMotion),
  })
  const postAndroid=payload=>{
    if(!android.port) return false
    try {
      const encoded=android.stringMode?JSON.stringify(payload):payload
      if(typeof encoded==='string' && encoded.length>ANDROID_AUDIO_MAX_CHARS) return false
      android.port.postMessage(encoded)
      return true
    } catch {
      detachAndroidPort()
      return false
    }
  }
  const handleAndroidMessage=raw=>{
    let msg=raw
    if(typeof raw==='string'){
      if(!raw||raw.length>ANDROID_AUDIO_MAX_CHARS) return
      try { msg=JSON.parse(raw) } catch { return }
      if(msg&&typeof msg==='object'&&!Array.isArray(msg)&&typeof msg.type==='string') android.stringMode=true
    }
    if(!msg||typeof msg!=='object') return
    if(msg.type==='hello'){
      android.handlesSfx=Boolean(msg.handlesSfx)
      android.handlesMusic=Boolean(msg.handlesMusic)
      return
    }
    if(msg.type==='mute'){
      muted=true
      savedAndroidMute=null
      android.sfx=false
      android.music=false
      api.save('muted',true)
      syncGains()
      return
    }
    if(msg.type==='setPrefs' && msg.prefs && typeof msg.prefs==='object'){
      const p=msg.prefs
      if(typeof p.sfx==='boolean') android.sfx=p.sfx
      if(typeof p.music==='boolean') android.music=p.music
      if(p.sfxVolume!==undefined) android.sfxVolume=clampUnit(p.sfxVolume,android.sfxVolume)
      if(p.musicVolume!==undefined) android.musicVolume=clampUnit(p.musicVolume,android.musicVolume)
      if(typeof p.haptics==='boolean') android.haptics=p.haptics
      if(typeof p.captions==='boolean') android.captions=p.captions
      if(typeof p.reducedMotion==='boolean') android.reducedMotion=p.reducedMotion
      muted=!(android.sfx||android.music)
      if(!muted) savedAndroidMute=null
      else if(savedAndroidMute){
        if(typeof p.sfx==='boolean') savedAndroidMute.sfx=p.sfx
        if(typeof p.music==='boolean') savedAndroidMute.music=p.music
      }
      api.save('muted',muted)
      syncGains()
      return
    }
    if(msg.type==='haptic'){
      // Ack / no-op from host.
    }
  }
  let boundPortHandler=null
  function detachAndroidPort(){
    const old=android.port
    if(old && boundPortHandler){
      if(typeof old.removeEventListener==='function'){
        try { old.removeEventListener('message',boundPortHandler) } catch {}
      }
      if('onmessage' in old && old.onmessage===boundPortHandler){
        try { old.onmessage=null } catch {}
      }
    }
    boundPortHandler=null
    savedAndroidMute=null
    android.port=null
    android.stringMode=false
    android.handlesSfx=false
    android.handlesMusic=false
    android.sfx=true
    android.music=true
    android.sfxVolume=1
    android.musicVolume=1
    android.haptics=true
    android.captions=false
    android.reducedMotion=false
    syncGains()
  }
  function attachAndroidPort(port,options={}){
    if(!port||typeof port.postMessage!=='function') return null
    if(android.port===port) return port
    if(android.port) detachAndroidPort()
    android.port=port
    android.stringMode=Boolean(options?.stringMode)
    boundPortHandler=event=>{
      if(android.port!==port) return
      handleAndroidMessage(event?.data)
    }
    if(typeof port.addEventListener==='function') port.addEventListener('message',boundPortHandler)
    else if('onmessage' in port) port.onmessage=boundPortHandler
    try { port.start?.() } catch {}
    postAndroid({type:'prefs',prefs:toAndroidPrefs()})
    syncGains()
    return port
  }
  const onWindowMessage=event=>{
    const port=event?.ports?.[0]
    if(!port) return
    let data=event.data
    let stringMode=false
    if(typeof data==='string'){
      if(!data||data.length>ANDROID_AUDIO_MAX_CHARS) return
      stringMode=true
      if(data!==ANDROID_AUDIO_PROTOCOL){
        try { data=JSON.parse(data) } catch { return }
      }
    }
    const ch=typeof data==='string'?data:data?.channel
    if(ch!==ANDROID_AUDIO_PROTOCOL) return
    attachAndroidPort(port,{stringMode})
  }
  function change(key,value) {
    prefs[key]=value
    if(android.port){
      if(key==='music') android.music=value>0
      if(key==='actions'||key==='ambience') android.sfx=(prefs.actions>0||prefs.ambience>0)
    }
    if(levels[key]){
      const v=channelGain(key)
      if(typeof levels[key].gain?.setTargetAtTime==='function') levels[key].gain.setTargetAtTime(v,context.currentTime,.025)
      else if(levels[key].gain) levels[key].gain.value=v
    }
    api.save('sound-light',prefs)
    api.log?.('settings',{key,value})
    if(android.port) postAndroid({type:'prefs',prefs:toAndroidPrefs(),userInitiated:true})
  }
  const unlock=()=>{
    if(android.port) postAndroid({type:'unlock'})
    if(muted || failed || !globalThis.AudioContext) return
    try {
      if(!context) {
        context=new AudioContext()
        gain=context.createGain()
        gain.gain.value=duckCount>0?0:.6
        gain.connect(context.destination)
        for(const key of ['music','ambience','actions']){
          const channel=context.createGain()
          channel.gain.value=channelGain(key)
          channel.connect(gain)
          levels[key]=channel
        }
      }
      if(context.state==='suspended') context.resume().catch(()=>{})
    } catch {failed=true}
  }
  if(typeof window!=='undefined') {
    window.addEventListener('pointerdown',unlock)
    window.addEventListener('keydown',unlock)
    window.addEventListener?.('message',onWindowMessage)
  }
  if(globalThis.__idAudioPort){
    attachAndroidPort(globalThis.__idAudioPort,{stringMode:Boolean(globalThis.__idAudioPortStringMode)})
  }
  const dispose=()=>{
    if(typeof window!=='undefined') {
      window.removeEventListener('pointerdown',unlock)
      window.removeEventListener('keydown',unlock)
      window.removeEventListener?.('message',onWindowMessage)
    }
    detachAndroidPort()
  }
  const voice=(hz,duration,volume,wave='sine',delay=0,slide=1,channel='actions',pan=0)=>{
    if(!context || failed || muted || duckCount>0 || context.state!=='running' || volume<.0006 || !Number.isFinite(hz) || hz<20 || hz>12000) return
    const t=context.currentTime+delay, osc=context.createOscillator(), env=context.createGain()
    osc.type=wave
    osc.frequency.setValueAtTime(hz,t)
    osc.frequency.exponentialRampToValueAtTime(hz*slide,t+duration)
    env.gain.setValueAtTime(.0001,t)
    env.gain.exponentialRampToValueAtTime(volume,t+.012)
    env.gain.exponentialRampToValueAtTime(.0001,t+duration)
    osc.connect(env)
    if(pan && context.createStereoPanner){
      const stereo=context.createStereoPanner()
      stereo.pan.value=pan
      env.connect(stereo)
      stereo.connect(levels[channel])
    }else env.connect(levels[channel])
    osc.start(t)
    osc.stop(t+duration+.01)
    return ()=>{try{osc.stop()}catch{ /* voice already finished */ }}
  }
  const sound=(name,vol=1)=>{
    if(android.port){
      if(muted || duckCount>0 || !android.sfx) return
      postAndroid({type:'cue',name:String(name||'click'),gain:clampUnit(vol*prefs.actions,1)})
      if(android.haptics && !gentle() && (name==='goal'||name==='kick'||name==='gate')){
        postAndroid({type:'haptic',style:name==='goal'?'medium':'light'})
      }
      if(android.handlesSfx) return
    }
    ;(Array.isArray(cues[name])?cues[name].slice(0,8):[392]).forEach((f,i)=>voice(f,.18,vol*.12,'triangle',i*.068))
  }
  const sources=api.objects.filter(o=>['music','jukebox','fire','desk','fridge','window'].includes(o.kind))
  sources.push(...garden,{kind:'den',x:2480,y:770},{kind:'arcade',x:-764,y:1390})
  const barrierCache=createBarrierCache(api.objects)
  const beats=new Map()
  let field=new Map(),lastMix=-Infinity,lastBarrierVersion=barrierCache.version()
  function channel(o){return ['music','den','jukebox'].includes(o.kind)?'music':'ambience'}
  function play(ms,s,stage) {
    if(!context || failed || muted || duckCount>0 || context.state!=='running') return
    const currentVersion=barrierCache.version()
    if(ms<lastMix||ms-lastMix>=80||currentVersion!==lastBarrierVersion){
      const playing=sources.filter(o=>{
        if(!prefs[channel(o)]||distance(api.player,o)>1750)return false
        if(o.kind==='music')return !!api.read('tune',null)
        if(o.kind==='songbird'||o.kind==='window')return !!birdPose(o,ms,s,stage.still)||o.kind==='window'&&s.rain>0
        return true
      })
      field=soundField(api.player,playing,barrierCache,o=>prefs[channel(o)])
      lastMix=ms
      lastBarrierVersion=currentVersion
    }
    for(const [o,level] of field) {
      const bus=channel(o)
      if(!prefs[bus])continue
      if(android.port && (bus==='music' ? (!android.music || android.handlesMusic) : !android.sfx)) continue
      const id=o.kind==='den'?(s.night?3:2):o.kind==='music'?4:o.kind==='jukebox'?api.read('music',0):0
      const rec=records[Number.isInteger(id)?id:0]??records[0]
      const beat=o.kind==='den'?stage.step:Math.floor(ms*rec.beat/15000)
      if(beats.get(o)===beat) continue
      beats.set(o,beat)
      let volume=.095*level
      if(volume<.0006)continue
      const pan=clamp((o.x-api.player.x)/660,-.78,.78)
      const local=(f,d,v,w,delay,slide)=>voice(f,d,v,w,delay,slide,bus,pan)
      const i=beat%16
      if(o.kind==='desk' || o.kind==='fridge' || o.kind==='arcade') {
        if(o.kind==='desk' && i===0) {
          local(s.night?246.94:293.66,1.34,volume*.31)
          local(s.night?369.99:440,.92,volume*.22,'sine',.25)
        }
        if(o.kind==='fridge' && i%8===0) local(60,1.9,volume*.54)
        if(o.kind==='arcade' && random(beat)<.1) {
          local(880,.13,volume*.16,'square')
          local(1318,.18,volume*.14,'square',.075)
        }
        continue
      }
      if(o.kind==='fire') {
        if(random(beat)<.28) local(110+random(beat+32)*230,.09,volume*.44,'triangle',0,.22)
        continue
      }
      if(o.kind==='window'||o.kind==='songbird'){
        if(o.kind==='window'&&s.rain>0&&random(beat+o.x)<s.rain*.31){
          local(650+random(beat-o.x)*1100,.084,volume*.19,'triangle',0,.51)
        }
        if(birdPose(o,ms,s,stage.still) && (beat+Math.abs(o.x))%37===0){
          const pitch=1100+random(o.x)*700
          local(pitch,.17,volume*.27,'sine',0,1.47)
          local(pitch*1.24,.22,volume*.19,'sine',.19,.82)
        }
        continue
      }
      if(o.kind==='music')volume*=.75
      const tune=id===4?api.read('tune',null):null
      const note=validTune(tune)?tune[i]:rec.notes[i]
      if(o.kind==='den'){
        denBand(local,stage.style,beat,note,rec.bass[i],volume)
        continue
      }
      if(note!=='.') local(293.66*2**(scale[note]/12),.47,volume,'triangle')
      if(rec.bass[i]!=='.') local(73.42*2**(scale[rec.bass[i]]/12),.63,volume*1.4)
      if(rec.beat>100 && i%4===0) local(140,.19,volume*1.8,'sine',0,.25)
      if(rec.beat>115 && i%4===2) local(5400,.04,volume*.22,'triangle',0,.56)
    }
  }
  function thunder(){
    if(!prefs.ambience || muted || duckCount>0 || !context)return
    const openings=[...sources.filter(o=>o.kind==='window'),...skylights.map(([x,y])=>({x,y}))]
    let best=0,pan=0
    for(const o of openings){
      const direct=audible(api.player,o,barrierCache)
      if(direct>best){
        best=direct
        pan=clamp((o.x-api.player.x)/950,-.5,.5)
      }
    }
    const v=(gentle() ? .028 : .075)*(.15+.85*best)
    voice(67,2,v,'triangle',.35,.42,'ambience',pan)
    voice(104,1.2,v*.5,'sine',.62,.46,'ambience',-pan)
  }
  const androidStatus=()=>({
    attached:Boolean(android.port),
    stringMode:android.stringMode,
    handlesSfx:android.handlesSfx,
    handlesMusic:android.handlesMusic,
    sfx:android.sfx,
    music:android.music,
    sfxVolume:android.sfxVolume,
    musicVolume:android.musicVolume,
    haptics:android.haptics,
    captions:android.captions,
    reducedMotion:android.reducedMotion,
  })
  function setDucked(on){
    if(Boolean(on)) duckCount+=1
    else duckCount=Math.max(0,duckCount-1)
    syncGains()
    if(android.port) postAndroid({type:'prefs',prefs:toAndroidPrefs()})
    return duckCount>0
  }
  return {play,sound,voice,get records(){return records},setSkin,prefs,gentle,change,thunder,barrierCache,dispose,attachAndroidPort,detachAndroidPort,androidStatus,setDucked,ducked:()=>duckCount>0,unavailable:()=>failed||!globalThis.AudioContext,muted:()=>muted,mute(){
    muted=!muted
    api.save('muted',muted)
    if(android.port){
      if(muted){
        savedAndroidMute={sfx:android.sfx,music:android.music}
        android.sfx=false
        android.music=false
      }else if(savedAndroidMute){
        android.sfx=savedAndroidMute.sfx && (prefs.actions>0||prefs.ambience>0)
        android.music=savedAndroidMute.music && prefs.music>0
        savedAndroidMute=null
      }else{
        android.sfx=prefs.actions>0||prefs.ambience>0
        android.music=prefs.music>0
      }
      postAndroid({type:'prefs',prefs:toAndroidPrefs(),userInitiated:true})
    }
    unlock()
    syncGains()
  }}
}

function button(parent,label,fn) {
  const el=document.createElement('button')
  el.type='button'
  el.textContent=label
  el.style.minHeight='44px'
  el.onclick=fn
  parent.append(el)
  return el
}

function controls(panel,a) {
  const section=document.createElement('details')
  const summary=document.createElement('summary')
  summary.textContent='Sound & light'
  summary.style.cssText='cursor:pointer;padding:12px 0;color:var(--mint)'
  section.append(summary)
  panel.append(section)
  for(const [k,label] of [['music','Music'],['ambience','Room ambience'],['actions','Action sounds']]) {
    const group=document.createElement('label'), value=document.createElement('span'), slider=document.createElement('input')
    group.style.cssText='display:grid;grid-template-columns:1fr auto;align-items:center;margin:4px 0'
    slider.style.cssText='width:100%;height:44px;padding:0;grid-column:1/-1;accent-color:var(--mint)'
    slider.type='range'
    slider.min=0
    slider.max=100
    slider.value=Math.round(100*a.prefs[k])
    slider.setAttribute('aria-label',label)
    function reflect(){
      value.textContent=slider.value+'%'
      slider.setAttribute('aria-valuetext',value.textContent)
    }
    reflect()
    slider.oninput=reflect
    slider.onchange=()=>a.change(k,Number(slider.value)/100)
    group.append(label,value,slider)
    section.append(group)
  }
  const toggle=document.createElement('input'),opt=document.createElement('label')
  opt.style.cssText='display:flex;align-items:center;gap:10px;min-height:44px'
  toggle.type='checkbox'
  toggle.style.cssText='width:22px;height:22px'
  toggle.checked=a.prefs.gentle
  toggle.onchange=()=>a.change('gentle',toggle.checked)
  opt.append(toggle,'Still lighting and weather')
  section.append(opt)
  const note=document.createElement('small')
  note.textContent='Device motion preferences also apply. These settings stay on this device.'
  section.append(note)
  if(a.unavailable()){
    const warning=document.createElement('p')
    warning.textContent='Sound is unavailable in this browser.'
    section.append(warning)
  }
  return section
}

function studio(api,a,kind) {
  const {records}=a
  const jukebox=kind==='jukebox'
  const panel=api.panel(jukebox?'South bar • Jukebox':'Garden • 16 steps')
  const status=document.createElement('p')
  status.setAttribute('role','status')
  status.textContent=jukebox?'Choose a record for everyone at the bar.':'Pick a step, then a note. Preview here before playing it in the garden.'
  panel.append(status)
  const row=document.createElement('div')
  row.style.cssText='display:grid;gap:6px;grid-template-columns:1fr'
  panel.append(row)
  if(jukebox) {
    const buttons=records.map(({name,beat},i)=>button(row,name+' · '+beat+' bpm',()=>{
      if(api.write('music',i)!==false)update(i)
    }))
    const update=id=>buttons.forEach((b,i)=>{
      b.setAttribute('aria-pressed',String(i===id))
      b.style.borderColor=i===id?'#85ebbf':''
      b.textContent=(i===id?'▶ ':'')+records[i].name+' · '+records[i].beat+' bpm'
    })
    update(api.read('music',0))
    api.watch('music',update)
  } else {
    row.style.gridTemplateColumns='repeat(4,minmax(0,1fr))'
    const saved=api.read('tune',null)
    let draft=[...(validTune(saved)?saved:records[4].notes)],step=0
    const cells=draft.map((_,i)=>button(row,'',()=>{step=i;refresh()}))
    const names=['·','D','E','F','G','A','B♭','C','D⁺','E⁺']
    function refresh() {
      cells.forEach((b,i)=>{
        b.textContent=(i+1)+' · '+names[+draft[i]||0]
        b.style.cssText='min-height:44px;padding:0;border:1px solid '+(i===step?'#85ebbf':'#567')+';background:'+(i===step?'#156757':'#18253c')+';color:#fff'
        b.setAttribute('aria-label','Step '+(i+1)+' '+(draft[i]==='.'?'rest':names[+draft[i]]))
        b.setAttribute('aria-pressed',String(i===step))
      })
    }
    refresh()
    const keys=document.createElement('div')
    keys.style.cssText='display:grid;grid-template-columns:repeat(5,1fr);gap:4px;margin:12px 0'
    panel.append(keys)
    names.forEach((name,i)=>button(keys,i?name:'Rest',()=>{
      draft[step]=i?String(i):'.'
      if(i) a.voice(293.66*2**(scale[i]/12),.4,.1,'triangle',0,1,'music')
      const changed=step
      step=(step+1)%16
      status.textContent='Step '+(changed+1)+' · '+(i?name:'Rest')+' · Next '+(step+1)
      refresh()
    }))
    let cancel=[],timer
    function stop(){
      for(const end of cancel)end?.()
      cancel=[]
      clearTimeout(timer)
      preview.textContent='Preview'
    }
    const preview=button(panel,'Preview',()=>{
      if(cancel.length){stop();return}
      if(a.muted() || !a.prefs.music || a.unavailable()){
        status.textContent='Check music volume and sound before previewing.'
        return
      }
      cancel=draft.map((n,i)=>n==='.'?null:a.voice(293.66*2**(scale[n]/12),.32,.1,'triangle',i*15/records[4].beat,1,'music'))
      preview.textContent='Stop preview'
      timer=setTimeout(stop,16*15000/records[4].beat+320)
    })
    api.onClose(stop)
    button(panel,'Play in garden',()=>{if(api.write('tune',draft.join(''))!==false)api.close()})
    button(panel,'Birdsong',()=>{if(api.write('tune','')!==false)api.close()})
  }
  controls(panel,a)
  const mute=button(panel,a.muted()?'Sound on':'Mute',()=>{
    a.mute()
    mute.textContent=a.muted()?'Sound on':'Mute'
  })
}

// Perches and shadows are scenery, never actors or navigation barriers.
function finch(c,pose,tone) {
  if(!pose)return
  const {x,y,face,peck}=pose
  c.save()
  c.translate(x,y)
  c.scale(face,1)
  c.globalCompositeOperation='source-over'
  const r=(u,v,w,h,color)=>{c.fillStyle=color;c.fillRect(u,v,w,h)}
  r(-9,0,19,3,'#12162d50')
  r(-4,-4,2,5,'#dfa467')
  r(3,-4,2,5,'#dfa467')
  r(-14,-10,11,4,'#17253b')
  r(-10,-13,18,9,'#17253b')
  r(-7,-6,14,4,'#17253b')
  r(-6,-11,12,7,'#ffedc5')
  r(-9,-11,10,5,tone)
  r(-7,-9,7,2,'#e3ffef6e')
  c.translate(peck?5:0,peck?8:0)
  r(0,-18,10,11,'#17253b')
  r(2,-16,6,6,tone)
  r(6,-15,2,2,'#111127')
  r(10,-13,4,3,'#ffb753')
  c.restore()
}
const skylights=[[1400,1110],[2150,2580],[1860,3970]]
export function overflight(ms,index,s,still) {
  if(still)return null
  // An occasional long-tailed shape can cross one skylight on a stormy night.
  const time=ms/1000+index*37
  if(s.night)return s.storm&&time%367<.6?{kind:'shadow',t:time%367/.6}:null
  if(s.storm)return null
  if(time%113<8)return {kind:'hawk',t:time%113/8}
  if(time%43<6)return {kind:'flock',t:time%43/6}
  return null
}
function overhead(c,flight) {
  if(!flight)return
  const {kind,t}=flight
  if(kind==='flock'){
    for(let i=0;i<7;i++){
      const row=Math.ceil(i/2)
      bird(c,t*690-row*37-58,147+(i%2?-1:1)*row*26,1.35,'#2020394d',4+3*Math.sin(31*t+i))
    }
    return
  }
  c.save()
  if(kind==='hawk'){
    // Gliding wings, fingers and broad tail.
    c.translate(510-580*t,76+119*t+24*Math.sin(Math.PI*t))
    c.rotate(Math.PI*1.41)
    c.fillStyle='#20203963'
    c.beginPath()
    c.moveTo(0,-13)
    for(const [x,y] of [[4,-8],[26,-10],[46,-18],[42,-11],[51,-14],[42,-5],[46,-4],[29,3],[7,5],
      [4,11],[10,23],[-10,23],[-4,11],[-7,5],[-29,3],[-46,-4],[-42,-5],[-51,-14],[-42,-11],
      [-46,-18],[-26,-10],[-4,-8]])c.lineTo(x,y)
    c.fill()
  }else{
    c.translate(-180+890*t,156-62*t)
    c.rotate(-.18)
    c.fillStyle='#09051d94'
    c.beginPath()
    c.moveTo(-188,36)
    c.quadraticCurveTo(-80,4,-14,2)
    c.lineTo(-64,-113)
    c.quadraticCurveTo(-23,-73,53,-103)
    c.lineTo(23,-10)
    c.lineTo(91,-16)
    c.lineTo(119,-4)
    c.lineTo(26,10)
    c.lineTo(43,113)
    c.quadraticCurveTo(-12,62,-77,105)
    c.lineTo(-14,11)
    c.fill()
  }
  c.restore()
}

function bird(c,x,y,size,color,wing) {
  c.save()
  c.translate(x,y)
  c.scale(size,size)
  c.fillStyle=color
  c.beginPath()
  c.moveTo(-9,-wing)
  c.lineTo(-2,-3)
  c.lineTo(0,-5)
  c.lineTo(2,-3)
  c.lineTo(9,-wing)
  c.lineTo(2,1)
  c.lineTo(1,4)
  c.lineTo(-1,4)
  c.lineTo(-2,1)
  c.fill()
  c.restore()
}

function ballSprite(c,b,goalTime,reduced) {
  const x=Math.round(b.x), y=Math.round(b.y-b.z)-9
  c.fillStyle='#100e2470'
  c.beginPath()
  c.ellipse(x,b.y,10,4,0,0,tau)
  c.fill()
  if(goalTime>=0 && goalTime<.85) {
    c.strokeStyle='#f7db85'
    c.lineWidth=3
    c.globalAlpha=1-goalTime
    c.beginPath()
    c.arc(x,y,reduced?23:18+56*goalTime,0,tau)
    c.stroke()
    c.globalAlpha=1
  }
  c.save()
  c.translate(x,y)
  c.fillStyle='#12152b'
  c.fillRect(-8,-8,16,16)
  c.fillRect(-6,-10,12,20)
  c.fillRect(-10,-6,20,12)
  c.fillStyle='#fff3c9'
  c.fillRect(-7,-6,14,12)
  c.fillRect(-5,-8,10,16)
  c.fillRect(-8,-4,16,8)
  if(!reduced)c.rotate((b.x+b.y)/9)
  c.fillStyle='#24233c'
  c.fillRect(-2,-2,5,5)
  for(let i=0;i<5;i++) {
    c.rotate(tau/5)
    c.fillRect(-2,-8,4,3)
  }
  c.restore()
}

export function atmosphere(api) {
  const a=audio(api)

  let clockOffsetMs=Number.isFinite(api?.clockOffsetMs)?api.clockOffsetMs:0
  const serverNow=()=>Date.now()+clockOffsetMs
  function setClockOffset(offsetMs) {
    if(Number.isFinite(offsetMs)) clockOffsetMs=offsetMs
    return clockOffsetMs
  }
  let ms=serverNow(), lastStepMs=ms, weather=sky(ms), expiry=api.local('buzz',0), lastThunder=0
  const clock=()=>denTime(ms,a.records[weather.night?3:2].beat,weather.night,a.gentle())
  let stage=clock()
  const drunk=()=>strength(expiry,serverNow())
  const balls=pitches.map(({x,y},i)=>({key:'ball'+i,home:{x,y,z:0},b:{x,y,z:0},goalTime:-1}))
  const glass=api.objects.filter(o=>o.kind==='window')
  const lamps=api.objects.filter(o=>['lamp','fire','jukebox','music','pool','desk','bar'].includes(o.kind))
  const cabinets=api.objects.filter(o=>o.kind==='cabinet')
  const autoCloseObjects=api.objects.filter(o=>
    (o.kind==='shutter'&&o.key==='breakroom')||
    (o.kind==='gate'&&AUTO_CLOSE_GATES.includes(o.key))
  )
  const openSince=new Map()
  const nextCloseAttemptAt=new Map()
  const pendingGateSounds=new Map()
  const AUTO_CLOSE_RETRY_MS=2500
  const roomAlarms={
    arcade:{active:false,synced:false,elapsed:0,intensity:0,lightLevel:1,closingPending:false,dimming:false,reloaded:false,nextToneAt:0,nextWriteAt:0},
    den:{active:false,synced:false,elapsed:0,intensity:0,lightLevel:1,closingPending:false,dimming:false,reloaded:false,nextToneAt:0,nextWriteAt:0},
  }
  let hotelLightLevel=1
  const actorList=()=>[api.player,...(typeof api.people==='function'?api.people():[])].filter(Boolean)
  const objGap=(p,o)=>Math.hypot(Math.max(0,Math.abs((p?.x??0)-(o?.x??0))-(o?.w??0)/2),Math.max(0,Math.abs((p?.y??0)-(o?.y??0))-(o?.h??0)/2))
  const canAutoWrite=o=>api.online?.()!==true||objGap(api.player,o)<=150
  const readConfirmed=(k,f)=>typeof api.confirmed==='function'?api.confirmed(k,f):api.read(k,f)
  const readEffective=(k,f)=>api.online?.()===true?readConfirmed(k,f):api.read(k,f)
  const isObjClosed=(o,key,reader)=>key==='breakroom'
    ?reader(key,false)===true
    :(!reader(o.gateKey,true)||reader(key,true)===true)
  const roomKeyOf=name=>name==='Arcade'||name==='arcade'?'arcade':name==='Den'||name==='den'?'den':null
  function roomLightLevel(name){
    const key=roomKeyOf(name)
    return key?roomAlarms[key].lightLevel:hotelLightLevel
  }
  function alarmState(){
    const active=roomAlarms.arcade.active||roomAlarms.den.active
    const dimming=roomAlarms.arcade.lightLevel>0&&roomAlarms.arcade.lightLevel<1||
      roomAlarms.den.lightLevel>0&&roomAlarms.den.lightLevel<1||
      (hotelLightLevel>0&&hotelLightLevel<1)
    const intensity=Math.max(roomAlarms.arcade.intensity,roomAlarms.den.intensity)
    const playerRoom=typeof api.room==='function'&&api.player?api.room(api.player.x,api.player.y):''
    const insideAlarm=(roomAlarms.arcade.active&&playerRoom==='Arcade')||(roomAlarms.den.active&&playerRoom==='Den')
    const banner=roomAlarms.arcade.active&&roomAlarms.den.active
      ?(insideAlarm?'Gate warning · Arcade & Den closing — please exit room':'Gate warning · Arcade & Den closing')
      :roomAlarms.arcade.active?(insideAlarm?'Gate warning · Arcade closing — please exit room':'Gate warning · Arcade closing')
      :roomAlarms.den.active?(insideAlarm?'Gate warning · Den closing — please exit room':'Gate warning · Den closing'):''
    return {
      active,
      dimming,
      intensity:Number(intensity.toFixed(3)),
      arcade:{active:roomAlarms.arcade.active,intensity:Number(roomAlarms.arcade.intensity.toFixed(3)),lightLevel:Number(roomAlarms.arcade.lightLevel.toFixed(3))},
      den:{active:roomAlarms.den.active,intensity:Number(roomAlarms.den.intensity.toFixed(3)),lightLevel:Number(roomAlarms.den.lightLevel.toFixed(3))},
      hotelLightLevel:Number(hotelLightLevel.toFixed(3)),
      banner,
    }
  }
  function triggerAlarm(key){
    const rk=roomKeyOf(key)
    if(!rk)return false
    const st=roomAlarms[rk]
    st.synced=false
    if(st.active){
      st.closingPending=true
      st.dimming=false
      return true
    }
    st.active=true
    st.closingPending=true
    st.dimming=false
    st.reloaded=false
    st.elapsed=0
    st.intensity=0.25
    st.nextToneAt=0
    st.nextWriteAt=0
    return true
  }
  function stepAlarms(safeDt){
    const people=actorList()
    const adminFlags=api.read('adminFlags',null)
    const hotelMode=adminFlags?.lightsOff?.hotel
    const hotelTarget=hotelMode==='off'?0:1
    hotelLightLevel=hotelLightLevel<hotelTarget
      ?Math.min(hotelTarget,hotelLightLevel+safeDt*2.5)
      :Math.max(hotelTarget,hotelLightLevel-safeDt*1.25)
    for(const [rk,st] of Object.entries(roomAlarms)){
      const target=ROOM_RECTS[rk].name
      const isClosed=readEffective(rk,false)===true
      const sharedAlarm=readEffective(rk+'Alarm',false)===true
      if(sharedAlarm&&!isClosed){
        st.synced=true
        if(!st.active){
          st.active=true
          st.closingPending=true
          st.dimming=false
          st.elapsed=0
          st.intensity=0.25
          st.nextToneAt=0
          st.nextWriteAt=0
        }
      }else if(isClosed&&st.active){
        st.active=false
        st.closingPending=false
        st.intensity=0
        st.synced=false
        pendingGateSounds.delete(rk)
        a.sound('gate')
      }else if(st.active&&st.synced&&!sharedAlarm&&api.read(rk+'Alarm',false)!==true){
        st.active=false
        st.closingPending=false
        st.intensity=0
        st.synced=false
        pendingGateSounds.delete(rk)
      }
      const occupied=typeof api.room==='function'&&people.some(p=>api.room(p.x,p.y)===target)
      const doorwayBlocked=api.objects.some(o=>o.kind==='shutter'&&o.key===rk&&people.some(p=>inside(p,o,12)))
      if(st.active){
        st.elapsed+=safeDt
        st.intensity=clamp(0.25+st.elapsed/6*0.75,0.25,1)
        if(!occupied&&!doorwayBlocked){
          if(isClosed){
            st.active=false
            st.closingPending=false
            st.intensity=0
            st.synced=false
            pendingGateSounds.delete(rk)
            a.sound('gate')
          }else if(ms>=st.nextWriteAt&&api.online?.()!==true){
            st.nextWriteAt=ms+AUTO_CLOSE_RETRY_MS
            api.write?.(rk,true)
            if(readEffective(rk,false)===true){
              st.active=false
              st.closingPending=false
              st.intensity=0
              st.synced=false
              pendingGateSounds.delete(rk)
              a.sound('gate')
            }
          }
        }else if(st.elapsed>=st.nextToneAt){
          const cadence=Math.max(0.32,1.1-st.intensity*0.72)
          st.nextToneAt=st.elapsed+cadence
          if(!a.gentle()){
            const freq=420+st.intensity*440
            a.voice(freq,0.18,0.06+st.intensity*0.07,'sawtooth',0,1.08,'actions')
          }
        }
      }
      const lightOverride=adminFlags?.lightsOff?.[rk]
      const shouldBeDark=lightOverride==='off'?true
        :lightOverride==='on'?false
        :(isClosed&&!occupied&&!doorwayBlocked&&!st.active)
      if(shouldBeDark){
        st.dimming=st.lightLevel>0
        st.lightLevel=Math.max(0,st.lightLevel-safeDt*1.25)
        if(st.lightLevel===0){
          st.dimming=false
          if(isClosed&&!st.reloaded){
            st.reloaded=true
            api.onRoomEmptyReload?.(target)
          }
        }
      }else{
        st.dimming=false
        if(st.lightLevel<1)st.lightLevel=Math.min(1,st.lightLevel+safeDt*2.5)
        if(!isClosed)st.reloaded=false
      }
    }
  }
  function stepPendingGateSounds(){
    for(const [key,pending] of pendingGateSounds){
      const fallback=!['arcade','den','breakroom'].includes(key)
      const confirmedVal=readConfirmed(key,fallback)
      if(confirmedVal===pending.target){
        pendingGateSounds.delete(key)
        a.sound('gate')
      }else if(pending.obj&&pending.target===true&&isObjClosed(pending.obj,key,readConfirmed)){
        pendingGateSounds.delete(key)
        a.sound('gate')
      }else if(api.read(key,fallback)!==pending.target||ms>=pending.expiresAt){
        pendingGateSounds.delete(key)
      }
    }
  }
  // A joystick push into the opening is as deliberate as the action key.
  // Keep the regular fixture edit path (including alarm and server checks).
  const serviceDoor=autoCloseObjects.find(o=>o.key==='breakroom')
  let retryDoorAt=0
  function approachDoor(input){
    const o=serviceDoor,p=api.player
    if(!o?.solid||!p||ms<retryDoorAt||Math.abs(p.y-o.y)>o.h/2-14)return
    const dx=o.x-p.x
    if(Math.abs(dx)>62||!(Math.sign(dx)*input?.x>=.2))return
    retryDoorAt=ms+800
    act(o)
  }
  function stepAutoClose(){
    if(!autoCloseObjects.length)return
    const people=actorList()
    for(const o of autoCloseObjects){
      const key=o.key
      const isConfirmedClosed=isObjClosed(o,key,readConfirmed)
      const isClosed=isObjClosed(o,key,api.read)
      if(isConfirmedClosed){
        openSince.delete(key)
        nextCloseAttemptAt.delete(key)
        if(pendingGateSounds.get(key)?.target===true){
          pendingGateSounds.delete(key)
          a.sound('gate')
        }
        continue
      }
      if(isClosed)continue
      const someoneInThreshold=people.some(p=>inside(p,o,12)||
        (key==='breakroom'&&Math.abs(p.y-o.y)<o.h/2&&Math.abs(p.x-o.x)<62))
      if(someoneInThreshold){
        openSince.delete(key)
        nextCloseAttemptAt.delete(key)
        continue
      }
      if((nextCloseAttemptAt.get(key)??0)>ms)continue
      if(!canAutoWrite(o)){
        openSince.delete(key)
        continue
      }
      if(!openSince.has(key)){
        openSince.set(key,ms)
        continue
      }
      if(ms-openSince.get(key)>=AUTO_CLOSE_MS){
        openSince.delete(key)
        nextCloseAttemptAt.set(key,ms+AUTO_CLOSE_RETRY_MS)
        if(api.write?.(key,true)!==false){
          if(isObjClosed(o,key,readConfirmed)){
            pendingGateSounds.delete(key)
            a.sound('gate')
          }else{
            pendingGateSounds.set(key,{target:true,obj:o,expiresAt:ms+AUTO_CLOSE_RETRY_MS})
          }
        }
      }
    }
  }
  function step(dt) {
    ms=serverNow()
    const safeDt=Number.isFinite(dt)&&dt>=0?Math.min(1,dt):Math.max(0,Math.min(1,(ms-lastStepMs)/1000))
    lastStepMs=ms
    const rawWeather=sky(ms)
    const adminFlags=api.read('adminFlags',null)
    if(adminFlags&&(adminFlags.timeOverride&&adminFlags.timeOverride!=='auto'||adminFlags.weatherOverride&&adminFlags.weatherOverride!=='auto')){
      const night=adminFlags.timeOverride==='night'?true:adminFlags.timeOverride==='day'?false:rawWeather.night
      const light=adminFlags.timeOverride==='night'?0:adminFlags.timeOverride==='day'?1:rawWeather.light
      const w=adminFlags.weatherOverride
      const storm=w==='storm'?true:w==='clear'||w==='rain'?false:rawWeather.storm
      const rain=w==='storm'?1:w==='rain'?0.7:w==='clear'?0:rawWeather.rain
      const cloud=w==='storm'?1:w==='rain'?0.8:w==='clear'?0:rawWeather.cloud
      weather={...rawWeather,night,light,storm,rain,cloud}
    }else{
      weather=rawWeather
    }
    stage=clock()
    a.play(ms,weather,stage)
    stepAlarms(safeDt)
    stepAutoClose()
    stepPendingGateSounds()
    if(weather.storm && ms%38000<1400 && ms-lastThunder>30000 && api.player.y>=220) {
      lastThunder=ms
      a.thunder()
    }
    for(const ball of balls) {
      const start=api.read(ball.key,null)
      if(!start || !Number.isFinite(start.t)) {
        // The authoritative room may have no prior kick after an offline visit.
        ball.b=ball.home
        ball.path=ball.sig=ball.prediction=null
        ball.correction=null
        ball.goalTime=-1
        continue
      }
      const sig=[start.x,start.y,start.vx,start.vy,start.vz,start.z,start.t,start.mask].join(',')
      if(sig!==ball.sig) {
        // The room replaces the kick timestamp with receipt time and may
        // canonicalize the contact point (world.kick). Keep the local playhead
        // only for the matching impulse. A tackle or rejection wins immediately.
        const shot=ball.prediction
        const echo=shot && start!==shot && ball.source===shot &&
          shot.vx===start.vx && shot.vy===start.vy && shot.vz===start.vz &&
          distance(shot,start)<=2 && Math.abs(shot.z-start.z)<=2
        ball.correction=echo?{at:ms,delta:start.t-shot.t}:null
        if(start!==shot) ball.prediction=null
        ball.source=start
        ball.sig=sig
        ball.path=trajectory(start,api.objects)
        if(!echo) ball.goalTime=-1
      }
      const {frames,goal}=ball.path
      // Recover at 0.75–1.25x along the authoritative trajectory. Slewing
      // time rather than coordinates preserves bounces and goal crossings.
      let age=ms-start.t
      if(ball.correction) {
        const {at,delta}=ball.correction
        const remaining=Math.max(0,Math.abs(delta)-Math.max(0,ms-at)*.25)
        age+=Math.sign(delta)*remaining
        if(!remaining)ball.correction=null
      }
      const i=Math.floor(age/(tick*1000))
      ball.b=frames[clamp(i,0,frames.length-1)]
      if(goal>=0) {
        const elapsed=(i-goal)*tick
        if(ball.goalTime<0 && elapsed>=0 && elapsed<.6 && distance(api.player,ball.b)<650) a.sound('goal',.8)
        ball.goalTime=elapsed
      }
    }
  }
  const canKick=()=>balls.some(o=>o.b.z<=60&&distance(api.player,o.b)<46)
  function kick(lob=false) {
    const ball=balls.filter(o=>o.b.z<=60 && distance(api.player,o.b)<46)
      .sort((p,q)=>distance(api.player,p.b)-distance(api.player,q.b))[0]
    if(!ball) return false
    if(!Number.isFinite(api.player?.x)||!Number.isFinite(api.player?.y)) return false
    const {x,y,z}=ball.b
    const angle=Math.atan2(y-api.player.y,x-api.player.x), speed=lob?480:620
    let mask=0
    dynamicKeys.forEach((k,i)=>{if(api.read(k,k!=='breakroom'&&i>=2)) mask|=1<<i})
    const shot={x,y,z,vx:speed*Math.cos(angle),vy:speed*Math.sin(angle),vz:lob?325:54,t:serverNow(),mask}
    if(api.write(ball.key,shot)===false)return true // consume the interaction, no new prediction
    ball.prediction=shot
    a.sound('kick')
    return true
  }
  function act(o) {
    switch(o.kind) {
      case 'bar': {
        const panel=api.panel(api.skin?.labels?.bar||'South bar')
        const note=document.createElement('p')
        note.textContent='Mild and strong drinks affect movement for up to two minutes. A clear drink resets the effect.'
        panel.append(note)
        const drinks=api.skin?.drinks
        for(const [label,amount] of [[(drinks?.[0]??'Seltzer')+' • clear',0],[(drinks?.[1]??'Amber ale')+' • mild',.28],[(drinks?.[2]??'Moonlit punch')+' • strong',.65]]) {
          button(panel,label,()=>{
            expiry=serverNow()+(amount?clamp(drunk()+amount):0)*120000
            api.save('buzz',expiry)
            a.sound('glass')
            api.close()
          })
        }
        controls(panel,a)
        break
      }
      case 'music':
      case 'jukebox':
        studio(api,a,o.kind)
        break
      case 'gate':
      case 'shutter':
      case 'button': {
        if(o.gateKey && !api.read(o.gateKey,true)) {api.say('Rails lowered');break}
        const closing=!api.read(o.key,!['arcade','den','breakroom'].includes(o.key))
        if(o.key==='breakroom'&&!closing&&roomAlarms.arcade.active){
          const here=typeof api.room==='function'?api.room(api.player.x,api.player.y):''
          // Allow exiting from inside Arcade; block opening from Backroom/Warehouse side while Arcade alarm is active.
          if(here!=='Arcade'){
            a.voice(196,0.25,0.08,'triangle',0,0.72,'actions')
            api.say?.('Lockdown active · Breakroom door locked')
            break
          }
        }
        const people=actorList()
        if(closing && (o.key==='arcade'||o.key==='den') && blocked(o,api.objects,people,api.room)) {
          const alreadyAlarm=api.read(o.key+'Alarm',false)===true
          const okAlarm=alreadyAlarm || api.write?.(o.key+'Alarm',true)!==false
          if(!okAlarm && api.online?.()===true) break
          triggerAlarm(o.key)
          if(api.online?.()===true) roomAlarms[o.key].synced=true
          a.voice(420,0.2,0.08,'sawtooth',0,1.08,'actions')
          api.say?.((ROOM_RECTS[o.key].name)+' closing · exit room')
          break
        }
        if(closing && blocked(o,api.objects,people,api.room)) {
          api.say('Space occupied')
          break
        }
        const fallback=!['arcade','den','breakroom'].includes(o.key)
        if(api.write(o.key,closing)!==false){
          if(!closing&&(o.key==='arcade'||o.key==='den')){
            const st=roomAlarms[o.key]
            st.active=false;st.synced=false;st.closingPending=false;st.dimming=false;st.intensity=0;st.reloaded=false
            if(api.read(o.key+'Alarm',false)===true) api.write?.(o.key+'Alarm',false)
          }else if(closing&&(o.key==='arcade'||o.key==='den')){
            const st=roomAlarms[o.key]
            st.active=false;st.synced=false;st.closingPending=false;st.intensity=0;st.dimming=true;st.reloaded=false
            if(api.read(o.key+'Alarm',false)===true) api.write?.(o.key+'Alarm',false)
          }else if(!closing){
            openSince.set(o.key,ms)
            nextCloseAttemptAt.delete(o.key)
          }
          const autoObj=closing?autoCloseObjects.find(x=>x.key===o.key):null
          const confirmedNow=autoObj?isObjClosed(autoObj,o.key,readConfirmed):readConfirmed(o.key,fallback)===closing
          if(confirmedNow){
            pendingGateSounds.delete(o.key)
            a.sound('gate')
          }else{
            pendingGateSounds.set(o.key,{target:closing,obj:autoObj,expiresAt:ms+AUTO_CLOSE_RETRY_MS})
          }
          api.say?.((o.label||'Gate')+(closing?' closed':' open'))
        }
        break
      }
      default: return false
    }
    return true
  }
  function draw(c,x,y,w,h) {
    c.save()
    const visible=(px,py,r)=>Math.abs(px-x)<w/2+r && Math.abs(py-y)<h/2+r
    const t=a.gentle()?0:ms/1000
    // Botanical tile inlays stay under feet. The clear north aisle remains open.
    for(const u of [-1220,-710,-200,310]) {
      if(!visible(u,2240,225))continue
      c.save()
      c.translate(u,2240)
      c.scale(1,.78)
      c.fillStyle='#1229377c'
      c.beginPath()
      c.arc(0,0,159,0,tau)
      c.fill()
      for(const r of [158,149,49,43]) {
        c.strokeStyle=r%2?'#a9dbb553':'#59bb9e74'
        c.lineWidth=3
        c.beginPath()
        c.arc(0,0,r,0,tau)
        c.stroke()
      }
      for(let j=0;j<16;j++) {
        c.rotate(tau/16)
        c.fillStyle=j%2?'#518b793b':'#70c8a54f'
        c.beginPath()
        c.moveTo(0,55)
        c.quadraticCurveTo(28,94,0,136)
        c.quadraticCurveTo(-28,94,0,55)
        c.fill()
        c.fillStyle='#9ad59c4a'
        c.fillRect(-1,59,2,57)
        c.fillStyle='#ffd38791'
        c.fillRect(-2,139,4,4)
        if(j%2===0)c.fillRect(-2,17,4,18)
      }
      c.restore()
      for(let i=0;i<12;i++){
        const phase=i*29+u
        const px=u+180*Math.sin(phase+t*.08),py=2240+Math.cos(phase*13+t*.12)*195
        c.fillStyle=weather.night?'#e7ff9c94':'#cdeea567'
        c.fillRect(Math.round(px),Math.round(py),3,3)
        c.fillStyle='#fff5b721'
        c.fillRect(Math.round(px)-3,Math.round(py)-3,9,9)
      }
    }
    for(const o of garden)if(visible(o.x,o.y,102)){
      finch(c,birdPose(o,ms,weather,stage.still),api.palette?.honey??'#ffbf72')
    }
    const arcadeLit=roomAlarms.arcade.lightLevel*hotelLightLevel
    if(arcadeLit>0) for(const m of cabinets) {
      if(!visible(m.x,m.y,75))continue
      const dir=m.facing==='north'?-1:1
      c.save()
      c.translate(m.x,m.y+dir*24)
      c.scale(1,dir)
      c.fillStyle=api.skin?.neon?.[m.slot%api.skin.neon.length]||'#77fff1'
      for(let j=0;j<7;j++) {
        c.globalAlpha=(7-j)*.024*arcadeLit
        c.fillRect(-23-j*2,j*6,46+j*4,5)
      }
      c.restore()
    }
    for(const ball of balls) if(Math.abs(x-ball.b.x)<w/2+100 && Math.abs(y-ball.b.y)<h/2+240) {
      if(hideBackroomMask&&ball.b.x>-72&&ball.b.x<840&&ball.b.y>=220&&ball.b.y<1840) continue
      ballSprite(c,ball.b,ball.goalTime,a.gentle())
    }
    c.restore()
  }
  let hideBackroomMask=false
  function setHideBackroom(v){hideBackroomMask=Boolean(v)}
  function effects(c,x,y,w,h,opts={}) {
    if(y+h/2<220) return
    const hideBackroom=opts?.hideBackroom!==undefined?Boolean(opts.hideBackroom):hideBackroomMask
    const reduced=a.gentle()
    const t=reduced?0:ms/1000
    const {light,sun,storm,night,rain}=weather
    const visible=(px,py,r)=>Math.abs(px-x)<w/2+r && Math.abs(py-y)<h/2+r
    const inBackroom=(px,py)=>px>-72&&px<840&&py>=220&&py<1840
    const inRoomRect=(px,py,rk)=>{const rc=ROOM_RECTS[rk];return px>=rc.x&&px<rc.x+rc.w&&py>=rc.y&&py<rc.y+rc.h}
    const localLit=(px,py)=>inRoomRect(px,py,'den')?roomAlarms.den.lightLevel:inRoomRect(px,py,'arcade')?roomAlarms.arcade.lightLevel:1
    c.save()
    c.beginPath()
    c.rect(-1460,220,4532,5116)
    if(hideBackroom){
      c.rect(-62,220,892,1554)
      try{c.clip('evenodd')}catch{c.clip()}
    }else{
      c.clip()
    }
    c.fillStyle='rgba(18,16,61,'+(.19*(1-light))+')'
    c.fillRect(x-w/2,y-h/2,w,h)
    function glow(px,py,r,color,gain=1) {
      if(gain<=0||!visible(px,py,r)) return
      const grad=c.createRadialGradient(px,py,0,px,py,r)
      grad.addColorStop(0,color)
      grad.addColorStop(1,'transparent')
      if(gain<1){c.save();c.globalAlpha*=gain}
      c.fillStyle=grad
      c.fillRect(px-r,py-r,r*2,r*2)
      if(gain<1)c.restore()
    }
    c.globalCompositeOperation='lighter'
    for(const o of lamps) {
      if(hideBackroom&&(o.kind==='pool'||o.backroomOnly||inBackroom(o.x,o.y))) continue
      const g=localLit(o.x,o.y)
      if(g<=0) continue
      if(o.kind==='pool'){
        glow(o.x,o.y-30,285,'#ffdc7130',g)
        glow(o.x,o.y-118,110,'#a5f6dc20',g)
      }else if(o.kind==='desk')glow(o.x,o.y,275,'#ffae461e',g)
      else if(o.kind==='bar'){
        for(let i=-2;i<=2;i++)glow(o.x+i*110,o.y-35,156,i%2?'#fe64471a':'#feb14d28',g)
      }else{
        const fire=o.kind==='fire'
        glow(o.x,o.y-32,fire?182+9*Math.sin(t*9):108,fire?'#ff71252b':'#ffe58b1c',g)
      }
    }
    for(const [index,[u,v]] of skylights.entries()) {
      const left=u+192*Math.cos(sun)-224, top=v-146-109*Math.sin(sun)
      if(!visible(left+220,top+140,440)) continue
      const sg=localLit(u,v)
      if(sg<=0) continue
      glow(left+220,top+140,395,'rgba(255,200,140,'+light*.086*sg+')')
      c.fillStyle='rgba(255,231,160,'+light*sg*(.08+.022*Math.cos(t*.35))+')'
      for(let i=0;i<4;i++) for(let j=0;j<3;j++) c.fillRect(left+i*112,top+j*98,106,92)
      c.save()
      c.beginPath()
      c.rect(left,top,442,288)
      c.clip()
      c.globalCompositeOperation='source-over'
      if(rain>0){
        c.fillStyle='rgba(29,47,79,'+rain*.08+')'
        for(let i=0;i<7;i++){
          const u=((t*15+i*37)%865)-190
          c.beginPath()
          c.ellipse(left+u,top+135+45*Math.sin(i*4),72,42,0,0,tau)
          c.fill()
        }
      }
      c.translate(left,top)
      overhead(c,overflight(ms,index,weather,reduced))
      c.restore()
    }
    for(const o of glass) {
      if(!visible(o.x,o.y,300)) continue
      c.fillStyle='rgba(255,200,140,'+light*.09+')'
      for(let i=-1;i<=1;i++) c.fillRect(o.x+i*74-34,o.y-212,68,194)
      if(rain>0){
        c.fillStyle='rgba(180,230,255,'+rain*.62+')'
        for(let i=0;i<28;i++) {
          const xx=o.x-107+56*(i%4)+Math.floor(random(i+o.x)*43)
          const yy=o.y-56+Math.floor((random(i+o.y)*38+t*(31+i%7))%38)
          if(yy<o.y-41 || yy>o.y-32)c.fillRect(xx,yy,2,6)
        }
      }
      finch(c,birdPose(o,ms,weather,reduced),api.palette?.mint??'#73d7d1')
    }
    const denLit=roomAlarms.den.lightLevel
    if(denLit>0&&visible(2480,770,700)) {
      if(night) for(let i=0;i<4;i++) {
        const phase=(reduced?0:ms*a.records[3].beat*tau/960000)+i*tau/4
        glow(2480+230*Math.sin(phase),770+147*Math.cos(phase),194,i%2?'#f52a9e30':'#39d6f039',denLit)
      } else glow(2480,770,275,'#7736dc1c',denLit)
    }
    if(storm && !reduced && ms%38000<1100) {
      const intensity=Math.sin(Math.PI*(ms%38000)/1100)
      for(const [u,v] of skylights)glow(u,v,520,'rgba(150,190,255,'+intensity*.14*localLit(u,v)+')')
      for(const o of glass)glow(o.x,o.y,300,'rgba(150,190,255,'+intensity*.09+')')
    }
    c.globalCompositeOperation='source-over'
    const adminLights=api.read('adminFlags',null)?.lightsOff
    if(hotelLightLevel<1){
      const exemptOn=Object.entries(roomAlarms).filter(([rk])=>adminLights?.[rk]==='on').map(([rk])=>ROOM_RECTS[rk])
      if(exemptOn.length){
        c.save()
        c.beginPath()
        c.rect(x-w/2,y-h/2,w,h)
        for(const rect of exemptOn) c.rect(rect.x,rect.y,rect.w,rect.h)
        try{c.clip('evenodd')}catch{c.clip()}
        c.fillStyle='rgba(0,0,0,'+clamp(1-hotelLightLevel)+')'
        c.fillRect(x-w/2,y-h/2,w,h)
        c.restore()
      }else{
        c.fillStyle='rgba(0,0,0,'+clamp(1-hotelLightLevel)+')'
        c.fillRect(x-w/2,y-h/2,w,h)
      }
    }
    for(const [rk,st] of Object.entries(roomAlarms)){
      const rect=ROOM_RECTS[rk]
      if(adminLights?.[rk]!=='on'&&st.lightLevel<hotelLightLevel){
        const extra=clamp(1-st.lightLevel/Math.max(1e-6,hotelLightLevel))
        c.fillStyle='rgba(0,0,0,'+extra+')'
        c.fillRect(rect.x,rect.y,rect.w,rect.h)
      }
      if(st.active&&!reduced&&st.intensity>0){
        const pulse=0.72+0.28*Math.sin(t*(3+7*st.intensity))
        c.fillStyle='rgba(215,34,48,'+(st.intensity*0.34*pulse)+')'
        c.fillRect(rect.x,rect.y,rect.w,rect.h)
      }
    }
    const buzz=drunk()
    if(buzz>0 && !reduced) {
      if(buzz>=0.15){
        // Warm glow boost for low/moderate buzz (0.15..0.65) and heavier warmth above 0.65.
        const warmth=buzz<0.65?0.06+((buzz-0.15)/0.5)*0.08:0.14+((buzz-0.65)/0.35)*0.06
        c.fillStyle='rgba(255,196,120,'+warmth.toFixed(3)+')'
        c.fillRect(x-w/2,y-h/2,w,h)
      }
      const vignette=c.createRadialGradient(x,y,0,x,y,Math.hypot(w,h)*.5)
      vignette.addColorStop(.48,'transparent')
      vignette.addColorStop(1,'rgba(242,107,90,'+buzz*(.3+.06*Math.cos(t*2))+')')
      c.fillStyle=vignette
      c.fillRect(x-w/2,y-h/2,w,h)
    }
    c.restore()
  }
  function settings(){
    const panel=api.panel('Local preferences')
    const track=document.createElement('p')
    track.textContent='Den · '+a.records[weather.night?3:2].name+' · '+stage.style
    panel.append(track)
    controls(panel,a).open=true
    const mute=button(panel,a.muted()?'Sound on':'Mute',()=>{
      a.mute()
      mute.textContent=a.muted()?'Sound on':'Mute'
    })
  }
  function ballSignature(){
    let moving=false
    const parts=[]
    for(const ball of balls){
      const b=ball.b
      const x=Math.round(b.x*2)/2
      const y=Math.round(b.y*2)/2
      const z=Math.round(b.z*2)/2
      const inFlight=Boolean(ball.path&&(Math.abs(b.vx)>0||Math.abs(b.vy)>0||Math.abs(b.vz)>0||b.z>0))
      if(inFlight)moving=true
      parts.push(x+','+y+','+z+','+(ball.goalTime>=0&&ball.goalTime<.85?1:0))
    }
    return (moving?1:0)+':'+parts.join(';')
  }
  function skySummary(){
    return {
      night:weather.night,
      storm:weather.storm,
      rain:Math.round(weather.rain*100)/100,
      cloud:Math.round(weather.cloud*100)/100,
      light:Math.round(weather.light*100)/100,
      sun:Math.round(weather.sun*100)/100,
    }
  }
  return {
    settings,stage:()=>stage,night:()=>weather.night,weather:skySummary,ballSignature,sound:a.sound,setSkin:a.setSkin,step,draw,effects,act,approachDoor,kick,canKick,drunk,
    mute:a.mute,muted:a.muted,setDucked:a.setDucked,ducked:a.ducked,
    reducedMotionIndicator:()=>reducedMotionIndicator(drunk(),a.gentle()),
    roomLightLevel,alarmState,triggerAlarm,setHideBackroom,
    setClockOffset,clockOffset:()=>clockOffsetMs,
    barrierCache:a.barrierCache,prefs:a.prefs,dispose:a.dispose,
    attachAndroidPort:a.attachAndroidPort,detachAndroidPort:a.detachAndroidPort,androidStatus:a.androidStatus,
  }
}
