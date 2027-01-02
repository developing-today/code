import {isPoolReference} from './avatars/sprites-25d.mjs'
import {openRegistration} from './registration.mjs'
import {openSafety} from './safety.mjs'
import {openChatLog,normalizeCabinet} from './chat-log.mjs'
import {openPostcards} from './postcards.mjs'
import {openShop} from './shop-server.mjs'
import {lineupKey,rotateArcade} from './curation.mjs'
import {applyBatch,finishTurn,openScores,ownsTurn,snapshot,startTurn} from './scores.mjs'
import {floor,pitches,spawn as home} from './floor.mjs'
import {chairAt} from './play.mjs'
import {isDecor,serves,validDecor} from './events.mjs'
import {CHAT_CHANNELS,canHearMessage,parseChatChannel,trajectory} from './atmosphere.mjs'
import {isDualTable} from './backroom.mjs'
import {tableTransition} from './table-authority.mjs'
import {
  address,changePlace,directory,evaluateAccess,evaluateAccessAsync,friendsRoute,generate,
  hashPasswordPbkdf2,isValidPasswordHash,loadPlace,openFriends,permits,proof,routePlace,
  TRANSFER_TOKEN_RE,visible,
} from './places-server.mjs'
import {
  ACHIEVEMENT_CATALOG,signAchievementProof,verifyAchievementClaim,
} from './avatars/achievements.mjs'
import {hasCapability,isNpcId,isReservedServiceId,isValidRole} from './themes/roles.mjs'
import {WAREHOUSE_W,WAREHOUSE_H,WAREHOUSE_HALF_W,stationPoint} from './tube.mjs'
import {
  createPlacementState,placeNextCabinet,moveCabinetManual,syncCabinetRegistration,
  shuffleWarehouse,rerollAllCabinets,getFamilyAccentColor,isValidStation,BANK as WAREHOUSE_BANK,
  MAX_WORLD_COORD,
} from './warehouse-placement.mjs'

export {CHAT_CHANNELS,canHearMessage,parseChatChannel}
export const SPRINT_MAX_SPEED = 390

// One official hotel. Route only /api/super/world to superRequest after session lookup.
// Requires a SQLite-backed Durable Object binding named SUPER_WORLD.
// SPEED=400 allows sustained tier-3 sprint (SPRINT_SPEED=380, <=390 px/s) while bounding movement traces.
const LIMIT = 96, WINDOW = 65536, SPEED = 400
const FRAME_MS = 5, ADAPTIVE_FRAME_MIN_MS = 5, FRAME_MIN_SOCKETS = 4
const ACTIVE_MOVER_WINDOW_MS = 1500, ACTIVE_MOVER_THRESHOLD = 4
const COMMIT_MS = 2, COMMIT_LIMIT = LIMIT, COMMIT_CHUNK = 16
const SCALE_CLASSES = new Set(['small','medium','large'])
const ALLOWED_ROOMS = new Set(['Arcade','Backroom','Atrium','Reception','Bar','Den','Hall','Warehouse'])
const ALLOWED_TOPICS = new Set(['pose','chat','edit','trip','leave','scores'])
const MAX_AOI_RADIUS = 8192, MAX_AOI_SPAN = 16384, MAX_INTEREST_BYTES = 256
const ROOM_PLANS = [
  ['Arcade', -1460, 220, -72, 1840],
  ['Backroom', -72, 220, 840, 1840],
  ['Atrium', -1460, 1840, 840, 2640],
  ['Reception', -1460, 2640, 840, 3792],
  ['Bar', -1460, 3792, 840, 5336],
  ['Den', 840, 220, 3072, 1300],
  ['Hall', 840, 220, 3072, 5336],
]
const roomName=(x,y)=>ROOM_PLANS.find(([,l,t,r,b])=>x>=l&&x<r&&y>=t&&y<b)?.[0]??(y<220?'Warehouse':'Hall')
const sessionAge=15*60*1000
// Every upgrade starts the idle clock, including guests before hello.
function readAtt(ws){
  try{
    const a=ws.deserializeAttachment()
    if(a&&typeof a==='object'&&!Array.isArray(a)&&Number.isFinite(a.at)&&
       (a.opened==null||Number.isFinite(a.opened)))return a
  }catch{}
  return null
}
const expired=(a,now)=>a.user&&now-(a.opened??a.at)>=sessionAge
const isJsonResponse=res=>String(res?.headers?.get?.('content-type')??'').split(';')[0].trim().toLowerCase()==='application/json'
const distance = (a,b) => Math.hypot(a.x-b.x,a.y-b.y)
const NON_WS_CTRL_RE = /[\x00-\x08\x0e-\x1f\x7f-\x9f\u00ad\u061c\u200b-\u200f\u202a-\u202e\u2060\u2066-\u2069\ufeff]/g
const CTRL_RE = /[\x00-\x1f\x7f-\x9f\u00ad\u061c\u200b-\u200f\u202a-\u202e\u2060\u2066-\u2069\ufeff]/g
const AMP_CHAIN_RE = /&(?:amp(?:;|(?![a-z0-9=]))|#0*38(?![0-9]);?|#x0*26(?![0-9a-f]);?)+/gi
const NAMED_ENTITY_RE = /&(amp|lt|gt|quot|apos|colon|tab|newline|sol|plus)(?:;|(?![a-z0-9=]))/gi
const NAMED_ENTITIES = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  colon: ':',
  tab: '\t',
  newline: '\n',
  sol: '/',
  plus: '+',
}
const HEX_ENTITY_RE = /&#x([0-9a-f]+);?/gi
const DEC_ENTITY_RE = /&#([0-9]+);?/g
const DANGEROUS_SCHEME_RE = /\b(?:javascript|vbscript)\s*:|\bdata\s*:\s*(?:text\s*\/\s*(?:html|javascript)|application\s*\/\s*(?:xhtml\s*\+\s*xml|javascript)|image\s*\/\s*svg\s*\+\s*xml)\b/gi
const EVENT_ATTR_RE = /\b(?:srcdoc|formaction|on(?:abort|animation(?:cancel|end|iteration|start)|auxclick|beforeinput|beforematch|beforetoggle|beforeunload|beforexrselect|begin|blur|cancel|canplay\w*|change|click|close|command|contentvisibilityautostatechange|contextmenu|copy|cuechange|cut|dblclick|drag\w*|drop|emptied|encrypted|ended|end|error|focus\w*|formdata|fullscreen(?:change|error)|hashchange|input|invalid|key\w+|load\w*|message|mouse\w+|offline|online|pagehide|pageshow|paste|pause|play\w*|pointer\w+|popstate|progress|ratechange|rejectionhandled|repeat|reset|resize|scroll\w*|securitypolicyviolation|seek\w*|select|slotchange|stalled|storage|submit|suspend|timeupdate|toggle|touch\w+|transition\w*|unhandledrejection|unload|visibilitychange|volumechange|waiting\w*|webkit(?:animation(?:end|iteration|start)|transitionend)|wheel))\s*=/gi
const RESIDUAL_ANGLE_ENTITY_RE = /&(?:amp(?:;|(?![a-z0-9=]))|#0*38;?|#x0*26;?)*(?:(?:lt|gt)(?:;|(?![a-z0-9=]))|#0*6[02];?|#x0*3[ce];?)/i
const isWs = ch => ch===' '||ch==='\t'||ch==='\n'||ch==='\r'||ch==='\f'||ch==='\v'
const isTagBoundary = ch => ch===undefined||isWs(ch)||ch==='>'||ch==='/'
const isTagStartChar = ch => ch!==undefined&&((ch>='a'&&ch<='z')||(ch>='A'&&ch<='Z')||ch==='/'||ch==='!'||ch==='?')
function matchesAsciiLower(str,pos,needle) {
  if(pos+needle.length>str.length)return false
  for(let i=0;i<needle.length;i++) {
    let code=str.charCodeAt(pos+i)
    if(code>=65&&code<=90)code+=32
    if(code!==needle.charCodeAt(i))return false
  }
  return true
}
function stripRawTextBlock(str,tagName) {
  let out='',emit=0,pos=0
  while(pos<str.length) {
    const lt=str.indexOf('<',pos)
    if(lt===-1)break
    if(!matchesAsciiLower(str,lt+1,tagName)||!isTagBoundary(str[lt+1+tagName.length])) {
      pos=lt+1
      continue
    }
    if(lt>emit)out+=str.slice(emit,lt)
    let search=lt+1+tagName.length
    let closedEnd=-1
    while(search<str.length) {
      const closeLt=str.indexOf('</',search)
      if(closeLt===-1)break
      const afterClose=closeLt+2+tagName.length
      if(!matchesAsciiLower(str,closeLt+2,tagName)||!isTagBoundary(str[afterClose])) {
        search=closeLt+2
        continue
      }
      const gt=str.indexOf('>',afterClose)
      closedEnd=gt===-1?str.length:gt+1
      break
    }
    if(closedEnd===-1)return out
    emit=closedEnd
    pos=closedEnd
  }
  return emit===0?str:out+str.slice(emit)
}
function stripHtmlTags(str) {
  let out='',emit=0,pos=0,cachedGt=-2,cachedLt=-2
  while(pos<str.length) {
    const lt=str.indexOf('<',pos)
    if(lt===-1)break
    if(lt>emit)out+=str.slice(emit,lt)
    if(isTagStartChar(str[lt+1])) {
      if(cachedGt!==-1&&cachedGt<=lt)cachedGt=str.indexOf('>',lt+1)
      if(cachedLt!==-1&&cachedLt<=lt)cachedLt=str.indexOf('<',lt+1)
      const gt=cachedGt,nextLt=cachedLt
      if(nextLt!==-1&&(gt===-1||nextLt<gt)) {
        emit=nextLt
        pos=nextLt
        continue
      }
      if(gt!==-1) {
        emit=gt+1
        pos=gt+1
        continue
      }
      return out.replace(/[<>]/g,'')
    }
    // Non-tag '<' (e.g., "2 < 3", "I <3 you", "<<<"): drop only the single '<'.
    emit=lt+1
    pos=lt+1
  }
  return (emit===0?str:out+str.slice(emit)).replace(/[<>]/g,'')
}
const decodeCodePoint = (raw, radix) => {
  const cp = parseInt(raw, radix)
  return Number.isInteger(cp) && cp >= 0 && cp <= 0x10ffff && !(cp >= 0xd800 && cp <= 0xdfff)
    ? String.fromCodePoint(cp)
    : ''
}
function sanitizeToFixedPoint(input) {
  const maxPasses=64,maxBlockPasses=8
  let out=input,converged=false
  for(let i=0;i<maxPasses;i++) {
    const prev=out
    out=out
      .replace(NON_WS_CTRL_RE,'')
      .replace(AMP_CHAIN_RE,'&')
      .replace(NAMED_ENTITY_RE,(_,name)=>NAMED_ENTITIES[name.toLowerCase()]??'')
      .replace(HEX_ENTITY_RE,(_,hex)=>decodeCodePoint(hex,16))
      .replace(DEC_ENTITY_RE,(_,dec)=>decodeCodePoint(dec,10))
      .replace(NON_WS_CTRL_RE,'')
    // Strip closed script/style blocks iteratively before generic tags so nested
    // payloads like <scr<script></script>ipt>alert(1)</scr<script></script>ipt> collapse cleanly.
    for(let b=0;b<maxBlockPasses;b++) {
      const blockPrev=out
      out=stripRawTextBlock(stripRawTextBlock(out,'script'),'style')
      if(out===blockPrev)break
    }
    out=stripHtmlTags(out)
      .replace(CTRL_RE,'')
      .replace(DANGEROUS_SCHEME_RE,'')
      .replace(EVENT_ATTR_RE,'')
    if(out===prev) {
      converged=true
      break
    }
  }
  if(!converged||RESIDUAL_ANGLE_ENTITY_RE.test(out))return null
  return out
}
function sliceCodeUnitsSafe(s, maxLen) {
  if (s.length <= maxLen) return s
  let end = maxLen
  const prev = s.charCodeAt(end - 1)
  const next = s.charCodeAt(end)
  if (prev >= 0xd800 && prev <= 0xdbff && next >= 0xdc00 && next <= 0xdfff) end -= 1
  return s.slice(0, end)
}
export function safe(s,n) {
  const limit=Number.isFinite(n)&&n>0?Math.floor(n):0
  if(typeof s!=='string'||limit===0)return ''
  let out=sliceCodeUnitsSafe(s,Math.max(limit*8,2048))
  for(let round=0;round<8;round++) {
    const clean=sanitizeToFixedPoint(out)
    if(clean===null)return ''
    const trimmed=clean.trim()
    if(trimmed.length===0)return ''
    if(trimmed.length<=limit)return trimmed
    out=sliceCodeUnitsSafe(trimmed,limit).trim()
    if(out.length===0)return ''
  }
  return ''
}
const size = s => new TextEncoder().encode(s).length
const inside = (p,x1,y1,x2,y2) => p.x>=x1 && p.x<=x2 && p.y>=y1 && p.y<=y2
const bounds = p => p && Number.isFinite(p.x) && Number.isFinite(p.y) && (
  p.y<220 ? inside(p,-WAREHOUSE_HALF_W,-WAREHOUSE_H*(2**31),WAREHOUSE_W*(2**31),220) : inside(p,-1460,220,3072,5336))
function inRoom(p,key) {
  if(key==='arcade') return p.x>=-1460 && p.x<-72 && p.y>=220 && p.y<1840
  if(key==='den') return p.x>=840 && p.x<=3072 && p.y>=220 && p.y<1300
  return false
}
export function allowedEdit(key,value,base,revision,people) {
  if(base!==revision) return 'Changed by another player'
  if(value===true && (key==='arcade'||key==='den') && people.some(p=>inRoom(p,key))) return 'Room in use'
  // Validate the complete, bounded shape before serializing any untrusted tree.
  if(!validFixture(key,value)||size(JSON.stringify(value))>8192) return 'Invalid fixture'
  return ''
}
function profile(p,anchor,controls) {
  const emote=safe(p.emote,32)
  const result={
    name:safe(p.name,32)||'Visitor',color:typeof p.color==='string'&&/^#[a-f0-9]{6}$/i.test(p.color)?p.color:'#85daca',
    view:safe(p.view,200),game:safe(p.game,100),emote:emote==='trophy'?'':emote,
    drunk:Number.isFinite(p.drunk)?Math.max(0,Math.min(1,p.drunk)):0,
    jump:Number.isFinite(p.jump)?Math.max(0,Math.min(128,p.jump)):0,
    scaleClass:typeof p.scaleClass==='string'&&SCALE_CLASSES.has(p.scaleClass)?p.scaleClass:'medium',
  }
  result.face=p.face===-1?-1:1
  if(p.facing==='n'||p.facing==='s'||p.facing==='e'||p.facing==='w') result.facing=p.facing
  result.moving=p.moving===true
  if(result.emote==='sit'){
    const seat=controls.seat(anchor,p.seat)
    if(seat){
      result.seat=seat
      result.jump=0
      result.moving=false
    } else result.emote=''
  }
  if(typeof p.avatar==='string') result.avatar=safe(p.avatar,192)
  if(Number.isFinite(p.hue)) result.hue=Math.max(0,Math.min(360,p.hue))
  if(typeof p.palette==='string'&&/^[a-z0-9_-]{1,32}$/i.test(p.palette)) result.palette=p.palette
  // Keep room for position, lease and transport metadata inside socket attachments.
  // Never copy client-supplied role, badge, or syncState into presence.
  if(size(JSON.stringify(result))>1000) delete result.avatar
  if(size(JSON.stringify(result))>1000) result.view=''
  if(size(JSON.stringify(result))>1000) result.game=''
  return result
}

function parseInterest(raw) {
  if(raw===null)return null
  if(!raw||typeof raw!=='object'||Array.isArray(raw))return undefined
  if(Object.keys(raw).some(k=>k!=='rooms'&&k!=='aoi'&&k!=='topics'))return undefined
  const out={}
  if(raw.rooms!==undefined){
    if(!Array.isArray(raw.rooms)||raw.rooms.length>ALLOWED_ROOMS.size||!raw.rooms.every(r=>typeof r==='string'&&ALLOWED_ROOMS.has(r)))return undefined
    out.rooms=[...new Set(raw.rooms)].sort()
  }
  if(raw.topics!==undefined){
    if(!Array.isArray(raw.topics)||raw.topics.length>ALLOWED_TOPICS.size||!raw.topics.every(t=>typeof t==='string'&&ALLOWED_TOPICS.has(t)))return undefined
    out.topics=[...new Set(raw.topics)].sort()
  }
  if(raw.aoi!==undefined){
    const a=raw.aoi
    if(!a||typeof a!=='object'||Array.isArray(a))return undefined
    if(Object.hasOwn(a,'r')){
      if(Object.keys(a).some(k=>k!=='x'&&k!=='y'&&k!=='r'))return undefined
      if(![a.x,a.y,a.r].every(Number.isFinite)||Math.abs(a.x)>WAREHOUSE_W*(2**31)||Math.abs(a.y)>WAREHOUSE_H*(2**31)||a.r<0||a.r>MAX_AOI_RADIUS)return undefined
      out.aoi={x:a.x,y:a.y,r:a.r}
    }else{
      if(Object.keys(a).some(k=>k!=='x1'&&k!=='y1'&&k!=='x2'&&k!=='y2'))return undefined
      if(![a.x1,a.y1,a.x2,a.y2].every(Number.isFinite)||a.x2<a.x1||a.y2<a.y1||
        a.x2-a.x1>MAX_AOI_SPAN||a.y2-a.y1>MAX_AOI_SPAN||
        Math.abs(a.x1)>WAREHOUSE_W*(2**31)||Math.abs(a.x2)>WAREHOUSE_W*(2**31)||Math.abs(a.y1)>WAREHOUSE_H*(2**31)||Math.abs(a.y2)>WAREHOUSE_H*(2**31))return undefined
      out.aoi={x1:a.x1,y1:a.y1,x2:a.x2,y2:a.y2}
    }
  }
  if(!Object.keys(out).length)return null
  if(size(JSON.stringify(out))>MAX_INTEREST_BYTES)return undefined
  return out
}

function inAoi(pos,aoi){
  if(!pos||!Number.isFinite(pos.x)||!Number.isFinite(pos.y))return true
  if(Object.hasOwn(aoi,'r'))return Math.hypot(pos.x-aoi.x,pos.y-aoi.y)<=aoi.r
  return pos.x>=aoi.x1&&pos.x<=aoi.x2&&pos.y>=aoi.y1&&pos.y<=aoi.y2
}

// Canonical room & coordinate metadata sourced directly from floor.mjs / events.mjs.
const FIXTURE_META={
  arcade:{topic:'edit',rooms:['Arcade','Backroom','Atrium'],pos:{x:-764,y:1840},positions:[{x:-764,y:1840},{x:-72,y:1310},{x:-304,y:1880}]},
  breakroom:{topic:'edit',rooms:['Arcade','Backroom'],pos:{x:-72,y:1310}},
  den:{topic:'edit',room:'Den',pos:{x:1956,y:1300}},
  pool:{topic:'edit',room:'Backroom',pos:{x:538,y:1200}},
  chess:{topic:'edit',room:'Backroom',pos:{x:550,y:1540}},
  fridge:{topic:'edit',room:'Backroom',pos:{x:446,y:1788}},
  music:{topic:'edit',rooms:['Atrium','Bar'],positions:[{x:-1200,y:1910},{x:-1140,y:3950}]},
  tune:{topic:'edit',room:'Atrium',pos:{x:-1200,y:1910}},
  jukebox:{topic:'edit',room:'Bar',pos:{x:-1140,y:3950}},
  cards:{topic:'edit',rooms:['Reception','Bar'],positions:[{x:-1130,y:3120},{x:-865,y:4480},{x:-278,y:4480},{x:294,y:4480}]},
  rails1:{topic:'edit',room:'Hall',pos:{x:2470,y:1830}},
  gate1w:{topic:'edit',room:'Hall',pos:{x:2470,y:1830}},
  gate1s:{topic:'edit',room:'Hall',pos:{x:2470,y:1830}},
  gate1e:{topic:'edit',room:'Hall',pos:{x:2470,y:1830}},
  rails2:{topic:'edit',room:'Arcade',pos:{x:-780,y:560}},
  gate2w:{topic:'edit',room:'Arcade',pos:{x:-780,y:560}},
  gate2s:{topic:'edit',room:'Arcade',pos:{x:-780,y:560}},
  gate2e:{topic:'edit',room:'Arcade',pos:{x:-780,y:560}},
  booth0:{topic:'edit',room:'Bar',pos:{x:-865,y:4480}},
  booth1:{topic:'edit',room:'Bar',pos:{x:-278,y:4480}},
  booth2:{topic:'edit',room:'Bar',pos:{x:294,y:4480}},
  booth3:{topic:'edit',room:'Bar',pos:{x:-865,y:4980}},
  booth4:{topic:'edit',room:'Bar',pos:{x:-278,y:4980}},
  booth5:{topic:'edit',room:'Bar',pos:{x:294,y:4980}},
  booth6:{topic:'edit',room:'Hall',pos:{x:1350,y:3060}},
  booth7:{topic:'edit',room:'Hall',pos:{x:2500,y:3170}},
  booth8:{topic:'edit',room:'Hall',pos:{x:2470,y:4700}},
  festival:{topic:'edit',room:'Hall',positions:[{x:1350,y:3060},{x:2500,y:3170},{x:2470,y:4700},{x:1880,y:3900}]},
  rally:{topic:'scores',room:'Arcade',pos:{x:-785,y:1200}},
  arcadeLineup:{topic:'scores',room:'Arcade',pos:{x:-785,y:1200}},
  rallyScores:{topic:'scores'},
}
function fixtureMeta(key,value){
  if(/^ball[0-2]$/.test(key)&&Number.isFinite(value?.x)&&Number.isFinite(value?.y))
    return {topic:'edit',pos:{x:value.x,y:value.y},room:roomName(value.x,value.y)}
  if(Object.hasOwn(FIXTURE_META,key))return FIXTURE_META[key]
  return {topic:'edit'}
}

function matchesInterest(interest,kind,meta={}){
  if(!interest)return true
  const topic=meta.topic??(kind==='poses'?'pose':kind)
  if(interest.topics){
    if(topic==='scores'){
      if(!interest.topics.includes('scores')&&!interest.topics.includes('edit'))return false
    }else if(!interest.topics.includes(topic))return false
  }
  const pos=meta.pos
  const rooms=meta.rooms??(meta.room?[meta.room]:(pos&&Number.isFinite(pos.x)&&Number.isFinite(pos.y)?[roomName(pos.x,pos.y)]:null))
  if(interest.rooms&&rooms&&!rooms.some(r=>interest.rooms.includes(r)))return false
  if(interest.aoi){
    if(Array.isArray(meta.positions)&&meta.positions.length){
      if(!meta.positions.some(pt=>inAoi(pt,interest.aoi)))return false
    }else if(pos&&!inAoi(pos,interest.aoi))return false
  }
  return true
}

// A time budget based on the server clock constrains the entire trace.
// Each sample also spends its own tick budget. Never grant a free jump per packet.
export function validateTrace(start,points,elapsed,blocked=()=>false,continuing=false,replay=false) {
  if(!Array.isArray(points)||points.length>256||!bounds(start)) return null
  // Reserve the longer window for a bounded offline journal. Every
  // metre is still paid for by real time since the durable checkpoint.
  const windowMs=replay?30*60*1000:120000
  let remaining=Math.min(windowMs,Math.max(0,elapsed))*SPEED/1000
  let p=start
  for(const q of points) {
    if(!bounds(q)||!Number.isFinite(q.ms)||q.ms<0||!Number.isSafeInteger(q.n)||q.n<=p.n) return null
    const d=distance(q,p)
    if(d>remaining||d>SPEED*Math.min(1000,q.ms)/1000+4) return null
    if((p.y<220)!==(q.y<220)) {
      const crossing=p.x+(q.x-p.x)*(220-p.y)/(q.y-p.y)
      if(Math.abs(crossing)>60) return null
    }
    // Samples are spaced up to 150 ms apart. Preserve the higher end of
    // an arc between samples, but require actual support at its endpoint.
    const height=v=>Number.isFinite(v)&&v>0&&v<=58?v:0
    for(let i=1,steps=Math.max(1,Math.ceil(d/8));i<=steps;i++) {
      const jump=i===steps?height(q.jump):Math.max(height(p.jump),height(q.jump))
      if(blocked({x:p.x+(q.x-p.x)*i/steps,y:p.y+(q.y-p.y)*i/steps,jump})) return null
    }
    remaining-=d
    p=q
  }
  return {x:p.x,y:p.y,n:p.n,credit:Math.min(continuing?windowMs:500,remaining*1000/SPEED)}
}

async function digest(s) {
  const hash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(s))
  return Array.from(new Uint8Array(hash).slice(0,16),b=>b.toString(16).padStart(2,'0')).join('')
}
export async function superRequest(request,env,identity,opts={}) {
  const url=new URL(request.url)
  if(request.method!=='GET'||request.headers.get('Upgrade')?.toLowerCase()!=='websocket')
    return new Response('WebSocket required',{status:426})
  if(request.headers.get('Origin')!==url.origin) return new Response('Wrong origin',{status:403})
  if(!env.SUPER_WORLD) return new Response('World unavailable',{status:503})
  if(url.searchParams.has('invite'))return new Response('Use a private hello',{status:400})
  const headers=new Headers({Upgrade:'websocket'})
  if(typeof identity==='string'&&identity) {
    headers.set('X-Super-Actor','u-'+await digest('super:'+identity))
    if(opts?.rootAdmin===true) headers.set('X-Super-Root-Admin','1')
  }
  if(url.searchParams.has('place'))return routePlace(url,env.SUPER_WORLD,headers,identity)
  const room=env.SUPER_WORLD.get(env.SUPER_WORLD.idFromName('official-v1'))
  return room.fetch(new Request(request.url,{headers}))
}
function send(ws,packet) {
  try { ws.send(JSON.stringify(packet)) } catch { /* close event reaps the socket */ }
}
function charge(a,now,amount) {
  a.tokens=Math.min(35,a.tokens+Math.max(0,now-a.at)*.014)-amount
  a.at=now
  return a.tokens>=0
}
const int=(v,min,max)=>Number.isInteger(v)&&v>=min&&v<=max
const fields=(o,...names)=>o&&typeof o==='object'&&!Array.isArray(o)&&Object.keys(o).every(k=>names.includes(k))
function balls(v) {
  return Array.isArray(v)&&v.length===16&&v.every(p=>p===null||
    (Array.isArray(p)&&p.length===2&&p.every(Number.isFinite)&&p[0]>=52&&p[0]<=628&&p[1]>=52&&p[1]<=328))
}
export function trimChessHistory(value,maxBytes=7500) {
  if(!value||typeof value!=='object'||Array.isArray(value)||!Array.isArray(value.history))return value
  let encoded=JSON.stringify(value)
  if(size(encoded)<=maxBytes)return value
  let history=value.history.slice()
  while(history.length>0&&size(JSON.stringify({...value,history}))>maxBytes){
    const drop=Math.max(1,Math.ceil(history.length*0.25))
    history=history.slice(Math.min(drop,history.length))
  }
  return {...value,history}
}
const LIGHT_MODES=new Set(['auto','off','on'])
const TIME_MODES=new Set(['auto','day','night'])
const WEATHER_MODES=new Set(['auto','clear','rain','storm'])
const THEME_MODES=new Set(['','house','frost','parade','harvest_moon','arcade_anniversary'])
function validAdminFlags(v){
  if(!fields(v,'lightsOff','timeOverride','weatherOverride','themeOverride'))return false
  if(v.lightsOff!==undefined){
    if(!fields(v.lightsOff,'arcade','den','hotel'))return false
    for(const mode of Object.values(v.lightsOff))if(mode!==undefined&&!LIGHT_MODES.has(mode))return false
  }
  if(v.timeOverride!==undefined&&!TIME_MODES.has(v.timeOverride))return false
  if(v.weatherOverride!==undefined&&!WEATHER_MODES.has(v.weatherOverride))return false
  if(v.themeOverride!==undefined&&!THEME_MODES.has(v.themeOverride))return false
  return true
}
function validFixture(k,v) {
  if(typeof k!=='string'||k.length>16||v==null) return false
  if(/^(arcade|den|arcadeAlarm|denAlarm|breakroom|rails[12]|gate[12][wes])$/.test(k)) return typeof v==='boolean'
  if(k==='adminFlags') return validAdminFlags(v)
  if(isDecor(k))return validDecor(k,v)
  if(k==='music') return int(v,0,4)
  if(k==='tune') return typeof v==='string'&&(v===''||/^[.1-9]{16}$/.test(v))
  if(k==='fridge') return fields(v,'open')&&typeof v.open==='boolean'
  if(k==='rally') return fields(v,'a','b','turn','side','round','until')&&
    [v.a,v.b].every(n=>int(n,0,1e6))&&typeof v.turn==='string'&&v.turn.length<128&&
    int(v.round,0,6)&&['a','b'].includes(v.side)&&Number.isSafeInteger(v.until)
  if(k==='cards') return fields(v,'index','deck')&&int(v.index,0,52)&&Array.isArray(v.deck)&&v.deck.length===52&&
    v.deck.every(n=>int(n,0,51))&&new Set(v.deck).size===52
  if(k==='pool') return fields(v,'id','balls','shot','racked')&&
    (v.racked===undefined||typeof v.racked==='boolean')&&
    (v.id===undefined||(typeof v.id==='string'&&v.id.length<=80))&&
    balls(v.balls)&&(v.shot===undefined||(fields(v.shot,'from','angle','power')&&balls(v.shot.from)&&
    Number.isFinite(v.shot.angle)&&Number.isFinite(v.shot.power)))
  if(k==='chess') {
    if(fields(v,'mode','chess','checkers','history')&&isDualTable(v))return true
    return fields(v,'board','turn','rights','flipped','ep','last')&&
      (v.last===undefined||(Array.isArray(v.last)&&v.last.length===2&&v.last.every(n=>int(n,0,63))))&&
      typeof v.board==='string'&&/^[.KQRBNPkqrbnp]{64}$/.test(v.board)&&
      v.board.split('K').length===2&&v.board.split('k').length===2&&['b','w'].includes(v.turn)&&
      typeof v.rights==='string'&&/^K?Q?k?q?$/.test(v.rights)&&int(v.ep,-1,63)&&typeof v.flipped==='boolean'
  }
  if(/^ball[0-2]$/.test(k)) return fields(v,'x','y','z','vx','vy','vz','t','mask')&&
    bounds(v)&&Number.isFinite(v.z)&&v.z>=0&&v.z<=220&&
    [v.vx,v.vy,v.vz].every(n=>Number.isFinite(n)&&Math.abs(n)<=800)&&Number.isSafeInteger(v.t)&&
    Math.abs(v.t-Date.now())<120000&&(v.mask===undefined||int(v.mask,0,2047))
  return false
}

// Validate only turn shape here. finishTurn replaces both submitted totals.
export function rallyTurn(previous,next,id,now) {
  const old=(!previous||previous.round===6)?{side:'a',a:0,b:0,round:0,turn:'',until:0}:previous
  if(old.turn&&old.until>now) {
    const opposite=old.side==='a'?'b':'a'
    return old.turn===id&&next.turn===''&&next.until===0&&next.side===opposite&&
      next.round===old.round+1&&next[opposite]===old[opposite]&&next[old.side]>=old[old.side]
  }
  return next.turn===id&&next.until>now&&next.until<=now+45000&&
    ['a','b','round','side'].every(k=>next[k]===old[k])
}
const station=stationPoint
export function destination(p,t) {
  const from=station(t.source,!t.returning)
  return from&&distance(p,from)<300 ? station(t.target,!!t.returning) : null
}
// Stamp wire syncState only for opted-in recipients without bloating socket attachments.
// An accepted catch-up is a property of one movement event. The symbol
// survives in-memory frame copies without entering legacy JSON or attachments.
const bufferedPose=Symbol('bufferedPose')
const stampPose=p=>({...p,syncState:p[bufferedPose]?'offline-authored*':'live'})
function presence(a,withSync=false) {
  const base=Array.isArray(a.trip)?{...a.player,trip:a.trip}:{...a.player}
  return withSync?{...base,syncState:'live'}:base
}
const fixtures=read=>floor({read,catalog:[{id:'',title:''}]}).objects
const OCCLUDER_KINDS=new Set(['wall','shutter','locked'])
const OBSTACLE_KINDS=new Set([
  'wall','shutter','locked','desk','table','cards','bar','pool','chess','fridge',
  'crt','cabinet','shelf','sink','shop','jukebox','music','button','fire','lamp','plant','window','net_panel',
])
function spatialMap(read,objects,kindSet) {
  const obstacles=objects.filter(o=>kindSet.has(o.kind))
  return (p,ignore=null)=>{
    if(!p||!Number.isFinite(p.x)||!Number.isFinite(p.y))return true
    // North face of the y=220 hotel divider wall spans y=[210, 220) outside the [-60, 60] passage.
    if(p.y<220) return p.y>=210&&Math.abs(p.x)>60
    return (
      (read('arcade',false)&&inside(p,-1472,208,-72,1852))||(read('den',false)&&inside(p,840,208,3084,1312))||
      inside(p,72,220,840,780)||
      obstacles.some(o=>o!==ignore&&Math.abs(o.x-p.x)<o.w/2&&Math.abs(o.y-p.y)<o.h/2&&o.solid&&
        !(o.surfaceHeight&&Number.isFinite(p.jump)&&p.jump>=o.surfaceHeight&&p.jump<=58))
    )
  }
}
export function occluderMap(read,objects=fixtures(read)) {
  return spatialMap(read,objects,OCCLUDER_KINDS)
}
export function obstacleMap(read,objects=fixtures(read)) {
  return spatialMap(read,objects,OBSTACLE_KINDS)
}
const gap=(p,o)=>Math.hypot(Math.max(0,Math.abs(p.x-o.x)-o.w/2),Math.max(0,Math.abs(p.y-o.y)-o.h/2))
const ballMask=['arcade','den','rails1','gate1w','gate1s','gate1e','rails2','gate2w','gate2s','gate2e','breakroom']
const props={fridge:'fridge',chess:'chess',pool:'pool',cards:'cards',music:'jukebox',tune:'music'}
export function controls(read) {
  const objects=fixtures(read)
  const chairs=objects.filter(o=>o.kind==='chair')
  const buttonKeys=new Set(objects.filter(o=>o.kind==='button'&&o.key).map(o=>o.key))
  const switches=objects.filter(o=>o.kind==='button'||o.kind==='gate'||(o.kind==='shutter'&&!buttonKeys.has(o.key)))
  const barriers=objects.filter(o=>['gate','rail','shutter'].includes(o.kind))
  const blocked=obstacleMap(read,objects)
  const occluded=occluderMap(read,objects)
  const paths=new WeakMap()
  function reachable(actor,target,ignore=null) {
    if(!actor||!target||![actor.x,actor.y,target.x,target.y].every(Number.isFinite))return false
    // Reject targets seated inside the north divider wall face even for sub-8px spans
    // without rejecting solid clickable hotel fixtures (fridge/shop/pool/table at y>=220).
    if(target.y<220&&target.y>=210&&Math.abs(target.x)>60)return false
    // Explicitly enforce the y=220 doorway crossing even for sub-8px spans.
    if((actor.y<220)!==(target.y<220)) {
      const crossing=actor.x+(target.x-actor.x)*(220-actor.y)/(target.y-actor.y)
      if(!Number.isFinite(crossing)||Math.abs(crossing)>60) return false
    }
    const d=distance(actor,target)
    if(!Number.isFinite(d))return false
    // Reject reaching through walls, including from the atrium south of the fridge.
    const steps=Math.ceil(d/8)
    for(let i=1;i<steps;i++) {
      if(occluded({x:actor.x+(target.x-actor.x)*i/steps,y:actor.y+(target.y-actor.y)*i/steps},ignore)) return false
    }
    return true
  }
  function kick(key,actor,ball,previous,now) {
    const speed=ball.vz===54?620:ball.vz===325?480:0
    if(!speed||Math.abs(Math.hypot(ball.vx,ball.vy)-speed)>.01||distance(actor,ball)>96) return null
    let frames,latest
    if(previous) {
      // One deterministic flight per committed impulse. Bounded rewind allows
      // a player who saw the ball shortly before receipt to return it.
      if(!paths.has(previous)) paths.set(previous,trajectory(previous,objects).frames)
      frames=paths.get(previous)
      latest=Math.min(frames.length-1,Math.max(0,Math.floor((now-previous.t)*.12)))
    } else {
      const {x,y}=pitches[Number(key.at(-1))]
      frames=[{x,y,z:0}]
      latest=0
    }
    const earliest=previous?Math.max(0,Math.floor((now-previous.t-300)*.12)):0
    for(let i=latest;i>=Math.min(earliest,latest);i--) {
      const hit=frames[i]
      if(hit.z>60||Math.abs(ball.z-hit.z)>2||distance(hit,ball)>2||distance(actor,hit)>96||!reachable(actor,hit)) continue
      const mask=ballMask.reduce((bits,k,j)=>read(k,k!=='breakroom'&&j>=2)?bits|(1<<j):bits,0)
      return {...ball,x:hit.x,y:hit.y,z:hit.z,t:now,mask}
    }
    return null
  }
  return {
    blocked,
    // An accepted foot position can be on a raised surface. Restore its
    // actual support height without persisting arbitrary airborne state.
    support(p){
      let jump=0
      for(const o of objects)if(o.solid&&o.surfaceHeight&&gap(p,o)===0)jump=Math.max(jump,o.surfaceHeight)
      return jump
    },
    reachable,
    seat(actor,requested) {
      const o=chairAt(actor,chairs,requested)
      if(!o||!reachable(actor,o))return null
      const facing=requested?.facing
      if(typeof facing==='string'&&['n','s','e','w'].includes(facing)&&(!o.facing||facing===o.facing))
        return {x:o.x,y:o.y,facing}
      return {x:o.x,y:o.y}
    },
    interaction(key,actor,value,previous,now) {
      if(/^ball[0-2]$/.test(key)) {
        const next=kick(key,actor,value,previous,now)
        return next?{value:next}:{error:'Move closer to the ball'}
      }
      if(isDecor(key)&&!objects.some(o=>serves(o,key)&&gap(actor,o)<=150&&reachable(actor,o)))
        return {error:'Move closer to the table'}
      const target=props[key]
      if(target&&!objects.some(o=>(o.kind===target||o.activity===target)&&gap(actor,o)<=150&&reachable(actor,o)))
        return {error:'Move closer to the fixture'}
      return {value}
    },
    // Allow one pose interval of travel in addition to the interaction radius.
    check(key,closing,actor,people) {
      const switchKey=key==='arcadeAlarm'?'arcade':key==='denAlarm'?'den':key
      if(!switches.some(o=>o.key===switchKey&&gap(actor,o)<=150&&reachable(actor,o,o))) return 'Move closer to the control'
      if(key==='arcadeAlarm'||key==='denAlarm') return ''
      if(closing&&barriers.some(o=>(o.key===key||o.gateKey===key)&&people.some(p=>gap(p,o)<12)))
        return 'Space occupied'
      return ''
    },
    doorwayBlocked(key,people) {
      return barriers.some(o=>o.key===key&&people.some(p=>gap(p,o)<12))
    }
  }
}

const randomHex32=()=>Array.from(crypto.getRandomValues(new Uint8Array(32)),b=>b.toString(16).padStart(2,'0')).join('')

export class SuperWorld {
  constructor(ctx,env=null) {
    this.ctx=ctx
    this.env=env
    this.sql=ctx.storage.sql
    this.sql.exec('CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER, actor TEXT, kind TEXT, payload TEXT)')
    this.sql.exec('CREATE TABLE IF NOT EXISTS anchors(id TEXT PRIMARY KEY, x REAL, y REAL, n INTEGER, updated INTEGER)')
    this.sql.exec('CREATE INDEX IF NOT EXISTS expiry ON anchors(updated)')
    // Only unfinished multi-packet walks need a balance. Keep the five-field
    // anchors format and ordinary grouped movement writes unchanged.
    this.sql.exec('CREATE TABLE IF NOT EXISTS replay_balances(id TEXT PRIMARY KEY, x REAL, y REAL, n INTEGER, updated INTEGER, credit REAL NOT NULL)')
    this.sql.exec('CREATE INDEX IF NOT EXISTS replay_expiry ON replay_balances(updated)')
    this.sql.exec('CREATE TABLE IF NOT EXISTS fixtures(key TEXT PRIMARY KEY, rev INTEGER, value TEXT)')
    this.sql.exec(`CREATE TABLE IF NOT EXISTS achievements(
      actor TEXT NOT NULL, achievement_id TEXT NOT NULL, proof_id TEXT NOT NULL UNIQUE,
      run_id TEXT NOT NULL DEFAULT '', world_proof TEXT NOT NULL DEFAULT '',
      issued_at INTEGER NOT NULL, expires_at INTEGER, revoked INTEGER NOT NULL DEFAULT 0,
      digest TEXT NOT NULL, hmac TEXT NOT NULL, PRIMARY KEY(actor, achievement_id)
    )`)
    this.sql.exec('CREATE TABLE IF NOT EXISTS achievement_secret(id INTEGER PRIMARY KEY CHECK(id=1), key_hex TEXT NOT NULL)')
    this.sql.exec('CREATE TABLE IF NOT EXISTS player_coins(owner TEXT PRIMARY KEY, balance INTEGER NOT NULL CHECK(balance >= 0), updated_at INTEGER NOT NULL)')
    this.sql.exec('CREATE TABLE IF NOT EXISTS player_titles(owner TEXT NOT NULL, title TEXT NOT NULL, granted_at INTEGER NOT NULL, PRIMARY KEY(owner, title))')
    this.sql.exec('CREATE TABLE IF NOT EXISTS role_assignments(actor TEXT PRIMARY KEY, role TEXT NOT NULL, granted_by TEXT NOT NULL, expires INTEGER, rev INTEGER NOT NULL DEFAULT 1)')
    this.sql.exec(`CREATE TABLE IF NOT EXISTS admin_groups(
      group_id TEXT NOT NULL, actor TEXT NOT NULL,
      role TEXT NOT NULL CHECK(role IN ('admin','member')),
      granted_by TEXT NOT NULL, updated_at INTEGER NOT NULL,
      PRIMARY KEY(group_id, actor)
    )`)
    this.sql.exec('CREATE TABLE IF NOT EXISTS place_pw_attempts(place TEXT NOT NULL, actor TEXT NOT NULL, fails INTEGER NOT NULL, locked_until INTEGER NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY(place, actor))')
    this.sql.exec(`CREATE TABLE IF NOT EXISTS super_cabinet_placements(
      id TEXT PRIMARY KEY,
      title TEXT NOT NULL DEFAULT '',
      slot_x INTEGER NOT NULL,
      slot_y INTEGER NOT NULL,
      slot_index INTEGER NOT NULL,
      world_x REAL NOT NULL,
      world_y REAL NOT NULL,
      slot_dx REAL NOT NULL DEFAULT 0,
      slot_dy REAL NOT NULL DEFAULT 0,
      family_accent TEXT NOT NULL DEFAULT '',
      kind TEXT NOT NULL DEFAULT 'roc',
      vm_family TEXT,
      origin TEXT NOT NULL DEFAULT 'repo',
      is_vm_host INTEGER NOT NULL DEFAULT 0,
      placed_at TEXT NOT NULL,
      seed TEXT NOT NULL DEFAULT '',
      telemetry_json TEXT,
      updated_at INTEGER NOT NULL,
      rev INTEGER NOT NULL DEFAULT 1
    )`)
    this.sql.exec('CREATE INDEX IF NOT EXISTS super_cabinet_placements_slot ON super_cabinet_placements(slot_x, slot_y, slot_index)')
    this.sql.exec(`CREATE TABLE IF NOT EXISTS super_cabinet_history(
      seq INTEGER PRIMARY KEY AUTOINCREMENT,
      cabinet_id TEXT NOT NULL,
      cabinet_seq INTEGER NOT NULL,
      timestamp TEXT NOT NULL,
      actor TEXT NOT NULL,
      reason TEXT NOT NULL,
      prev_slot_json TEXT,
      next_slot_json TEXT NOT NULL,
      prev_world_json TEXT,
      next_world_json TEXT NOT NULL,
      prev_offset_json TEXT,
      next_offset_json TEXT NOT NULL,
      telemetry_json TEXT
    )`)
    this.sql.exec('CREATE INDEX IF NOT EXISTS super_cabinet_history_by_id ON super_cabinet_history(cabinet_id, cabinet_seq)')
    this.sql.exec(`CREATE TABLE IF NOT EXISTS super_arcade_layout(
      slot INTEGER PRIMARY KEY CHECK(slot >= 0 AND slot < 24),
      game_id TEXT NOT NULL,
      updated_by TEXT NOT NULL,
      updated_at INTEGER NOT NULL
    )`)
    let [secretRow]=this.sql.exec('SELECT key_hex FROM achievement_secret WHERE id=1')
    if(!secretRow){
      const keyHex=randomHex32()
      this.sql.exec('INSERT INTO achievement_secret(id,key_hex) VALUES(1,?)',keyHex)
      secretRow={key_hex:keyHex}
    }
    this.achievementSecret=secretRow.key_hex
    this.state=Object.fromEntries([...this.sql.exec('SELECT * FROM fixtures')].map(row=>[row.key,{rev:row.rev,value:JSON.parse(row.value)}]))
    this.postcards=openPostcards(ctx,{
      onSent:(actor,cardId,now)=>this.issueAchievement(actor,'reception_greeter',{worldProof:cardId,now}),
    })
    this.safety=openSafety(this.sql)
    this.chatLog=openChatLog(this.sql)
    this.registry=openRegistration(this.sql,{
      isActiveGuest:actor=>{
        if(typeof actor!=='string')return false
        for(const s of this.ctx.getWebSockets()){
          if(s.readyState!==1)continue
          let att
          try{att=s.deserializeAttachment()}catch{continue}
          if(att?.player?.id===actor&&!att.denied)return true
        }
        return false
      },
    })
    this.scores=openScores(this.sql)
    this.friends=openFriends(this.sql)
    this.state.rallyScores={rev:0,value:this.scores.read()}
    this.controls=controls((k,f)=>this.state[k]?.value??f)
    this.blocked=this.controls.blocked
    this.shop=openShop(ctx,{
      reachable:this.controls.reachable,
      onComplete:(actor,_kind,receiptId,now)=>this.issueAchievement(actor,'shop_artisan',{worldProof:receiptId,now}),
    })
    this.recentMovers=new Map()
    this.carriedCabinets=new Map()
    this._adminQueue=Promise.resolve()
    this._pwInFlight=new Set()
  }
  _rowToPlacement(row){
    let telemetry=null
    if(typeof row.telemetry_json==='string'&&row.telemetry_json){
      try{telemetry=JSON.parse(row.telemetry_json)}catch{telemetry=null}
    }
    return {
      id:row.id,
      title:row.title||row.id,
      slot:{x:row.slot_x,y:row.slot_y,slotIndex:row.slot_index},
      worldPos:{x:row.world_x,y:row.world_y},
      slotOffset:{dx:row.slot_dx,dy:row.slot_dy},
      familyAccent:row.family_accent||getFamilyAccentColor({kind:row.kind,vmFamily:row.vm_family,origin:row.origin,isVmHost:Boolean(row.is_vm_host)}),
      kind:row.kind||'roc',
      vmFamily:row.vm_family??null,
      origin:row.origin||'repo',
      isVmHost:Boolean(row.is_vm_host),
      placedAt:row.placed_at,
      seed:row.seed||'',
      ...(telemetry?{telemetry}:{}),
    }
  }
  _listCabinetPlacements(){
    return [...this.sql.exec('SELECT * FROM super_cabinet_placements ORDER BY placed_at ASC, id ASC')].map(r=>this._rowToPlacement(r))
  }
  _loadPlacementState(){
    const state=createPlacementState()
    const rows=[...this.sql.exec('SELECT * FROM super_cabinet_placements ORDER BY placed_at ASC, id ASC')]
    for(const row of rows){
      const pl=this._rowToPlacement(row)
      state.placements[pl.id]=pl
      state.placementOrder.push(pl.id)
      state.occupiedSlots[`${pl.slot.x},${pl.slot.y},${pl.slot.slotIndex}`]=pl.id
      const sk=`${pl.slot.x},${pl.slot.y}`
      if(!state.stationOccupancy[sk])state.stationOccupancy[sk]=[]
      state.stationOccupancy[sk].push(pl.id)
    }
    for(const row of this.sql.exec('SELECT cabinet_id, MAX(cabinet_seq) AS max_seq FROM super_cabinet_history GROUP BY cabinet_id')){
      if(row?.cabinet_id&&Number.isInteger(row.max_seq))state.seqByCabinet[row.cabinet_id]=row.max_seq
    }
    return state
  }
  _savePlacementRow(pl,now){
    const telemetryJson=pl.telemetry?JSON.stringify(pl.telemetry):null
    this.sql.exec(
      `INSERT INTO super_cabinet_placements(
        id,title,slot_x,slot_y,slot_index,world_x,world_y,slot_dx,slot_dy,
        family_accent,kind,vm_family,origin,is_vm_host,placed_at,seed,telemetry_json,updated_at,rev
      ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,1)
      ON CONFLICT(id) DO UPDATE SET
        title=excluded.title,slot_x=excluded.slot_x,slot_y=excluded.slot_y,slot_index=excluded.slot_index,
        world_x=excluded.world_x,world_y=excluded.world_y,slot_dx=excluded.slot_dx,slot_dy=excluded.slot_dy,
        family_accent=excluded.family_accent,kind=excluded.kind,vm_family=excluded.vm_family,
        origin=excluded.origin,is_vm_host=excluded.is_vm_host,seed=excluded.seed,
        telemetry_json=excluded.telemetry_json,updated_at=excluded.updated_at,rev=super_cabinet_placements.rev+1`,
      pl.id,
      String(pl.title||pl.id).slice(0,120),
      pl.slot.x,
      pl.slot.y,
      pl.slot.slotIndex,
      pl.worldPos.x,
      pl.worldPos.y,
      pl.slotOffset?.dx??0,
      pl.slotOffset?.dy??0,
      pl.familyAccent||getFamilyAccentColor(pl),
      pl.kind||'roc',
      pl.vmFamily??null,
      pl.origin||'repo',
      pl.isVmHost?1:0,
      pl.placedAt||new Date(now).toISOString(),
      pl.seed||'',
      telemetryJson,
      now
    )
  }
  _appendHistoryRow(entry){
    this.sql.exec(
      `INSERT INTO super_cabinet_history(
        cabinet_id,cabinet_seq,timestamp,actor,reason,
        prev_slot_json,next_slot_json,prev_world_json,next_world_json,
        prev_offset_json,next_offset_json,telemetry_json
      ) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)`,
      entry.id,
      Number.isInteger(entry.seq)?entry.seq:1,
      entry.timestamp||new Date().toISOString(),
      String(entry.actor||'system').slice(0,128),
      String(entry.reason||'auto').slice(0,64),
      entry.prevSlot?JSON.stringify(entry.prevSlot):null,
      JSON.stringify(entry.nextSlot),
      entry.prevWorldPos?JSON.stringify(entry.prevWorldPos):null,
      JSON.stringify(entry.nextWorldPos),
      entry.prevSlotOffset?JSON.stringify(entry.prevSlotOffset):null,
      JSON.stringify(entry.nextSlotOffset??{dx:0,dy:0}),
      entry.telemetry?JSON.stringify(entry.telemetry):null
    )
  }
  _listCabinetHistory(cabinetId,limit=100){
    const cap=Math.max(1,Math.min(500,Math.floor(Number(limit)||100)))
    return [...this.sql.exec(
      'SELECT * FROM super_cabinet_history WHERE cabinet_id=? ORDER BY cabinet_seq ASC LIMIT ?',
      cabinetId,cap
    )].map(row=>({
      id:row.cabinet_id,
      seq:row.cabinet_seq,
      timestamp:row.timestamp,
      actor:row.actor,
      reason:row.reason,
      prevSlot:row.prev_slot_json?JSON.parse(row.prev_slot_json):null,
      nextSlot:JSON.parse(row.next_slot_json),
      prevWorldPos:row.prev_world_json?JSON.parse(row.prev_world_json):null,
      nextWorldPos:JSON.parse(row.next_world_json),
      prevSlotOffset:row.prev_offset_json?JSON.parse(row.prev_offset_json):null,
      nextSlotOffset:JSON.parse(row.next_offset_json),
      ...(row.telemetry_json?{telemetry:JSON.parse(row.telemetry_json)}:{}),
    }))
  }
  _getArcadeLayout(){
    const rows=[...this.sql.exec('SELECT slot, game_id FROM super_arcade_layout ORDER BY slot ASC')]
    if(!rows.length)return null
    const slots=new Array(24).fill(null)
    for(const r of rows){
      if(Number.isInteger(r.slot)&&r.slot>=0&&r.slot<24)slots[r.slot]=r.game_id
    }
    return slots
  }
  _setArcadeLayout(rawSlots,actor,now){
    const validGameId=id=>typeof id==='string'&&/^[a-z0-9][a-z0-9_-]{0,99}$/.test(id)&&!['super','constructor','prototype'].includes(id)
    if(rawSlots===null||(Array.isArray(rawSlots)&&rawSlots.length===0)){
      this.ctx.storage.transactionSync(()=>{
        this.sql.exec('DELETE FROM super_arcade_layout')
      })
      return null
    }
    if(!Array.isArray(rawSlots))return undefined
    const normalized=new Array(24).fill(null)
    if(rawSlots.length&&typeof rawSlots[0]==='object'&&rawSlots[0]!==null&&Object.hasOwn(rawSlots[0],'slot')){
      for(const item of rawSlots){
        if(!item||!Number.isInteger(item.slot)||item.slot<0||item.slot>=24)return undefined
        const gid=item.id??item.gameId??null
        if(gid!==null&&!validGameId(gid))return undefined
        normalized[item.slot]=gid
      }
    }else{
      if(rawSlots.length>24)return undefined
      for(let i=0;i<rawSlots.length;i++){
        const gid=rawSlots[i]
        if(gid!==null&&gid!==undefined&&gid!==''){
          if(!validGameId(gid))return undefined
          normalized[i]=gid
        }
      }
    }
    const seenGames=new Set()
    for(const gid of normalized){
      if(gid!==null){
        if(seenGames.has(gid))return undefined
        seenGames.add(gid)
      }
    }
    this.ctx.storage.transactionSync(()=>{
      this.sql.exec('DELETE FROM super_arcade_layout')
      for(let i=0;i<24;i++){
        if(normalized[i]){
          this.sql.exec('INSERT INTO super_arcade_layout(slot,game_id,updated_by,updated_at) VALUES(?,?,?,?)',i,normalized[i],actor,now)
        }
      }
    })
    return normalized.some(Boolean)?normalized:null
  }
  _broadcastAll(payload){
    for(const s of this.ctx.getWebSockets()){
      if(s.readyState===1)send(s,payload)
    }
  }
  _listCarried(){
    return [...this.carriedCabinets.entries()].map(([actor,v])=>({actor,cabinetId:v.cabinetId}))
  }
  _hasCabinetPlacements(){
    const [row]=this.sql.exec('SELECT 1 AS n FROM super_cabinet_placements LIMIT 1')
    return Boolean(row)
  }
  _hasArcadeLayout(){
    const [row]=this.sql.exec('SELECT 1 AS n FROM super_arcade_layout LIMIT 1')
    return Boolean(row)
  }
  async _hydrateFromCatalog({needPlacements=true,needArcade=true}={}){
    if(!this.env?.STORE)return false
    const missingPlacements=needPlacements&&!this._hasCabinetPlacements()
    const missingArcade=needArcade&&!this._hasArcadeLayout()&&!this._catalogHydrated
    if(!missingPlacements&&!missingArcade)return false
    if(this._catalogHydratePromise)return this._catalogHydratePromise
    this._catalogHydratePromise=(async()=>{
      try{
        const stub=this.env.STORE.get(this.env.STORE.idFromName('catalog'))
        const res=await stub.fetch(new Request('https://catalog.internal/internal/warehouse/state'))
        if(!res.ok)return false
        const data=await res.json()
        const now=Date.now()
        let hydrated=false
        const rawPlacements=Array.isArray(data?.placements)?data.placements:[]
        if(rawPlacements.length>0&&!this._hasCabinetPlacements()){
          this.ctx.storage.transactionSync(()=>{
            if(!this._hasCabinetPlacements()){
              for(const pl of rawPlacements){
                if(pl&&typeof pl.id==='string'&&pl.slot&&pl.worldPos)this._savePlacementRow(pl,now)
              }
              hydrated=true
            }
          })
        }
        if(Array.isArray(data?.arcadeLayout)&&data.arcadeLayout.some(Boolean)&&!this._hasArcadeLayout()){
          this._setArcadeLayout(data.arcadeLayout,'catalog-hydrate',now)
          hydrated=true
        }
        this._catalogHydrated=true
        return hydrated
      }catch{
        return false
      }finally{
        this._catalogHydratePromise=null
      }
    })()
    return this._catalogHydratePromise
  }
  _writebackCatalog(payload){
    if(!this.env?.STORE)return null
    const task=(async()=>{
      try{
        const stub=this.env.STORE.get(this.env.STORE.idFromName('catalog'))
        await stub.fetch(new Request('https://catalog.internal/internal/warehouse/writeback',{
          method:'POST',
          headers:{'Content-Type':'application/json'},
          body:JSON.stringify(payload),
        }))
      }catch{}
    })()
    if(typeof this.ctx?.waitUntil==='function')this.ctx.waitUntil(task)
    return task
  }
  _isPasswordLocked(place,actor,now){
    const [row]=this.sql.exec('SELECT fails,locked_until,updated_at FROM place_pw_attempts WHERE place=? AND actor=?',place,actor)
    if(!row)return false
    if(now-row.updated_at>3600000){
      this.sql.exec('DELETE FROM place_pw_attempts WHERE place=? AND actor=?',place,actor)
      return false
    }
    return row.fails>=3&&now<row.locked_until
  }
  _recordPasswordFailure(place,actor,now){
    const [row]=this.sql.exec('SELECT fails,updated_at FROM place_pw_attempts WHERE place=? AND actor=?',place,actor)
    const fails=row&&now-row.updated_at<=3600000?row.fails+1:1
    const lockedUntil=fails>=3?now+Math.min(300000,1000*(2**Math.min(fails-3,9))):0
    this.sql.exec(
      `INSERT INTO place_pw_attempts(place,actor,fails,locked_until,updated_at) VALUES(?,?,?,?,?)
       ON CONFLICT(place,actor) DO UPDATE SET fails=excluded.fails,locked_until=excluded.locked_until,updated_at=excluded.updated_at`,
      place,actor,fails,lockedUntil,now
    )
    const [cnt]=this.sql.exec('SELECT COUNT(*) AS n FROM place_pw_attempts')
    if((cnt?.n??0)>256){
      this.sql.exec(
        'DELETE FROM place_pw_attempts WHERE updated_at < ? AND NOT (place = ? AND actor = ?)',
        now-3600000,place,actor
      )
      const [cnt2]=this.sql.exec('SELECT COUNT(*) AS n FROM place_pw_attempts')
      if((cnt2?.n??0)>256){
        this.sql.exec(
          'DELETE FROM place_pw_attempts WHERE rowid IN (SELECT rowid FROM place_pw_attempts WHERE locked_until <= ? AND NOT (place = ? AND actor = ?) ORDER BY fails ASC, updated_at ASC LIMIT ?)',
          now,place,actor,cnt2.n-256
        )
      }
      const [activeCnt]=this.sql.exec('SELECT COUNT(*) AS n FROM place_pw_attempts')
      if((activeCnt?.n??0)>1024){
        this.sql.exec(
          'DELETE FROM place_pw_attempts WHERE rowid IN (SELECT rowid FROM place_pw_attempts WHERE NOT (place = ? AND actor = ?) ORDER BY locked_until ASC, fails ASC, updated_at ASC LIMIT ?)',
          place,actor,activeCnt.n-1024
        )
      }
    }
  }
  _clearPasswordFailures(place,actor){
    this.sql.exec('DELETE FROM place_pw_attempts WHERE place=? AND actor=?',place,actor)
  }
  // --- Server-only entitlement & achievement helpers (S5.12, S15.7, S15.16) ---
  getRole(actor,now=Date.now()){
    if(!address(actor)||isNpcId(actor)||isReservedServiceId(actor))return 'guest'
    // Owner bootstrap (#31089): SUPER_MOD_ACTORS is a comma-separated
    // deploy-time var of signed-in actor ids (u-…) granted curator
    // (canModerate). No client packet can set it; unset = nobody.
    const boot=this.env?.SUPER_MOD_ACTORS
    if(typeof boot==='string'&&boot.split(',').map(x=>x.trim()).includes(actor))return 'curator'
    const [row]=this.sql.exec('SELECT role,expires FROM role_assignments WHERE actor=?',actor)
    if(!row||(row.expires!=null&&row.expires<=now))return 'guest'
    return isValidRole(row.role)?row.role:'guest'
  }
  setRoleAssignment(actor,role,grantedBy='system',expires=null){
    if(!address(actor)||isNpcId(actor)||isReservedServiceId(actor)||!isValidRole(role))throw Error('Invalid role assignment')
    if(role==='guest'){
      this.sql.exec('DELETE FROM role_assignments WHERE actor=?',actor)
      return
    }
    this.sql.exec(`INSERT INTO role_assignments(actor,role,granted_by,expires,rev) VALUES(?,?,?,?,1)
      ON CONFLICT(actor) DO UPDATE SET role=excluded.role,granted_by=excluded.granted_by,expires=excluded.expires,rev=role_assignments.rev+1`,
      actor,role,grantedBy,expires)
  }
  isAdminMember(actor,att=null){
    if(att?.rootAdmin===true)return true
    if(!address(actor)||isNpcId(actor)||isReservedServiceId(actor))return false
    for(const envKey of ['SUPER_ADMIN_ACTORS','SUPER_MOD_ACTORS']){
      const raw=this.env?.[envKey]
      if(typeof raw==='string'&&raw.split(',').map(x=>x.trim()).includes(actor))return true
    }
    const [row]=this.sql.exec("SELECT role FROM admin_groups WHERE group_id='admins' AND actor=?",actor)
    return Boolean(row)
  }
  isAdminOwner(actor,att=null){
    if(att?.rootAdmin===true)return true
    if(!address(actor)||isNpcId(actor)||isReservedServiceId(actor))return false
    const [row]=this.sql.exec("SELECT role FROM admin_groups WHERE group_id='admins' AND actor=?",actor)
    return row?.role==='admin'
  }
  listAdmins(){
    return [...this.sql.exec("SELECT actor,role,granted_by,updated_at FROM admin_groups WHERE group_id='admins' ORDER BY role ASC, updated_at ASC")]
      .map(r=>({actor:r.actor,role:r.role,grantedBy:r.granted_by,updatedAt:r.updated_at}))
  }
  checkPendingRoomCloses(now=Date.now()){
    if(!this.state||!this.controls)return
    for(const rk of ['arcade','den']){
      const alarmKey=rk+'Alarm'
      if(this.state[alarmKey]?.value!==true)continue
      if(this.state[rk]?.value===true){
        const nextAlarm={rev:(this.state[alarmKey]?.rev??0)+1,value:false}
        this.ctx.storage.transactionSync(()=>{
          this.record('system','edit',{key:alarmKey,...nextAlarm})
          this.sql.exec('INSERT OR REPLACE INTO fixtures VALUES(?,?,?)',alarmKey,nextAlarm.rev,JSON.stringify(false))
        })
        this.state[alarmKey]=nextAlarm
        this.publishEdit({type:'edit',key:alarmKey,...nextAlarm},undefined,fixtureMeta(alarmKey,false))
        continue
      }
      const people=this.people(null)
      const occupied=people.some(q=>inRoom(q,rk))
      const doorwayBlocked=this.controls.doorwayBlocked(rk,people)
      if(occupied||doorwayBlocked)continue
      const beforeRoom=this.state[rk]??{rev:0}
      const nextRoom={rev:beforeRoom.rev+1,value:true}
      const nextAlarm={rev:(this.state[alarmKey]?.rev??0)+1,value:false}
      let lineup
      this.ctx.storage.transactionSync(()=>{
        lineup=rotateArcade(this.sql,rk,beforeRoom,nextRoom)
        if(lineup)this.record('system','edit',{key:lineupKey,...lineup})
        this.record('system','edit',{key:rk,...nextRoom})
        this.sql.exec('INSERT OR REPLACE INTO fixtures VALUES(?,?,?)',rk,nextRoom.rev,JSON.stringify(true))
        this.record('system','edit',{key:alarmKey,...nextAlarm})
        this.sql.exec('INSERT OR REPLACE INTO fixtures VALUES(?,?,?)',alarmKey,nextAlarm.rev,JSON.stringify(false))
      })
      if(lineup){
        this.state[lineupKey]=lineup
        this.publishEdit({type:'edit',key:lineupKey,...lineup},undefined,fixtureMeta(lineupKey,lineup.value))
      }
      this.state[rk]=nextRoom
      this.state[alarmKey]=nextAlarm
      this.publishEdit({type:'edit',key:rk,...nextRoom},undefined,fixtureMeta(rk,true))
      this.publishEdit({type:'edit',key:alarmKey,...nextAlarm},undefined,fixtureMeta(alarmKey,false))
    }
  }
  coinBalance(actor){
    if(!address(actor))return 0
    return [...this.sql.exec('SELECT balance FROM player_coins WHERE owner=?',actor)][0]?.balance??0
  }
  grantCoins(actor,amount,now=Date.now()){
    if(!address(actor)||!Number.isSafeInteger(amount)||amount<=0)throw Error('Invalid coin grant')
    const next=this.coinBalance(actor)+amount
    if(!Number.isSafeInteger(next))throw Error('Coin overflow')
    this.sql.exec('INSERT OR REPLACE INTO player_coins(owner,balance,updated_at) VALUES(?,?,?)',actor,next,now)
    return next
  }
  hasTitle(actor,title){
    if(!address(actor)||typeof title!=='string'||!title)return false
    return [...this.sql.exec('SELECT 1 FROM player_titles WHERE owner=? AND title=?',actor,title)].length>0
  }
  grantTitle(actor,title,now=Date.now()){
    if(!address(actor)||typeof title!=='string'||!title.trim()||title.length>32)throw Error('Invalid title')
    this.sql.exec('INSERT OR IGNORE INTO player_titles(owner,title,granted_at) VALUES(?,?,?)',actor,title.trim(),now)
  }
  issueAchievement(actor,achievementId,{runId='',worldProof='',now=Date.now(),expiresAt=null}={}){
    if(!address(actor)||!Object.hasOwn(ACHIEVEMENT_CATALOG,achievementId))return null
    if(isPoolReference(achievementId)||isPoolReference(runId)||isPoolReference(worldProof))return null
    const [existing]=this.sql.exec('SELECT * FROM achievements WHERE actor=? AND achievement_id=?',actor,achievementId)
    if(existing&&existing.revoked!==0)return null
    if(existing&&(existing.expires_at==null||existing.expires_at>now))return existing
    const proofId='ach-'+crypto.randomUUID()
    const {proof:signed}=signAchievementProof({achievementId,playerId:actor,runId,worldProof,issuedAt:now,expiresAt,proofId,offline:false,verified:true},this.achievementSecret)
    this.sql.exec('INSERT OR REPLACE INTO achievements(actor,achievement_id,proof_id,run_id,world_proof,issued_at,expires_at,revoked,digest,hmac) VALUES(?,?,?,?,?,?,?,?,?,?)',
      actor,achievementId,signed.proofId,signed.runId,signed.worldProof,signed.issuedAt,signed.expiresAt,0,signed.digest,signed.hmac)
    return signed
  }
  _verifyAchievementRow(row,now=Date.now()){
    if(!row)return null
    const record={
      proofId:row.proof_id,achievementId:row.achievement_id,playerId:row.actor,
      runId:row.run_id,worldProof:row.world_proof,issuedAt:row.issued_at,
      expiresAt:row.expires_at,revoked:row.revoked!==0,offline:false,verified:true,
      digest:row.digest,hmac:row.hmac,
    }
    const res=verifyAchievementClaim(record,{getProof:id=>id===record.proofId?record:null,secretKey:this.achievementSecret},{nowMs:now})
    return res.valid?res.badge:null
  }
  hasAchievement(actor,achievementId,now=Date.now()){
    if(!address(actor)||!Object.hasOwn(ACHIEVEMENT_CATALOG,achievementId))return false
    const [row]=this.sql.exec('SELECT * FROM achievements WHERE actor=? AND achievement_id=?',actor,achievementId)
    return Boolean(this._verifyAchievementRow(row,now))
  }
  listAchievements(actor,now=Date.now()){
    if(!address(actor))return []
    const rows=[...this.sql.exec('SELECT * FROM achievements WHERE actor=? AND revoked=0 ORDER BY issued_at',actor)]
    return rows.map(r=>this._verifyAchievementRow(r,now)).filter(Boolean)
  }
  _syncBadge(a,now){
    const p=a.player
    if(!p?.badge)return false
    if(a.user===p.id){
      const [row]=this.sql.exec('SELECT * FROM achievements WHERE actor=? AND achievement_id=?',a.user,p.badge.id)
      const live=this._verifyAchievementRow(row,now)
      if(live){
        const changed=live.proofId!==p.badge.proofId||live.expiresAt!==p.badge.expiresAt
        p.badge=live
        return changed
      }
    }
    delete p.badge
    return true
  }
  _entitlementContext(owner,now=Date.now(),remoteFriends=null,remoteEnt=null){
    return {
      coinBalance:actor=>remoteEnt!==null?Number(remoteEnt.coins??0):this.coinBalance(actor),
      hasAchievement:(actor,id)=>remoteEnt!==null?remoteEnt.achievements?.[id]===true:this.hasAchievement(actor,id,now),
      hasTitle:(actor,title)=>remoteEnt!==null?remoteEnt.titles?.[title]===true:this.hasTitle(actor,title),
      isGroupMember:(groupId,actor)=>{
        if(groupId!=='friends')return false
        if(remoteFriends!==null)return remoteFriends
        return this.friends.isMutualFriend(owner,actor)
      },
    }
  }
  async _callFriends(op,actor,body={}){
    const hub=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('friends-v1'))
    const headers=new Headers({'content-type':'application/json'})
    if(actor)headers.set('X-Super-Actor',actor)
    const res=await hub.fetch(new Request('https://super.internal/friends/'+op,{
      method:'POST',headers,body:JSON.stringify(body),
    }))
    if(!res.ok)return {error:'Friends unavailable.'}
    return await res.json()
  }
  async _checkRemoteFriend(owner,actor){
    if(!this.env?.SUPER_WORLD)return this.friends.isMutualFriend(owner,actor)
    try{
      const data=await this._callFriends('is_member',null,{owner,peer:actor})
      return data?.member===true
    }catch{return false}
  }
  async _fetchRemoteEntitlements(policy,actor){
    const reqAch=Array.isArray(policy?.requiredAchievements)?policy.requiredAchievements:[]
    const reqTitles=Array.isArray(policy?.requiredTitles)?policy.requiredTitles:[]
    const needsEnt=(policy?.minCoins>0)||reqAch.length>0||reqTitles.length>0
    if(!needsEnt||!this.env?.SUPER_WORLD)return null
    try{
      const hub=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('official-v1'))
      const res=await hub.fetch(new Request('https://super.internal/entitlements',{
        method:'POST',headers:{'content-type':'application/json'},
        body:JSON.stringify({actor,requiredAchievements:reqAch,requiredTitles:reqTitles}),
      }))
      if(!res.ok)return {coins:0,achievements:{},titles:{}}
      const data=await res.json()
      return {
        coins:Number.isFinite(Number(data?.coins))?Number(data.coins):0,
        achievements:data?.achievements&&typeof data.achievements==='object'?data.achievements:{},
        titles:data?.titles&&typeof data.titles==='object'?data.titles:{},
      }
    }catch{return {coins:0,achievements:{},titles:{}}}
  }
  async _entitlementsRoute(request){
    let parsed
    try{parsed=new URL(request.url)}catch{return new Response('Place unavailable',{status:403})}
    if(parsed.origin!=='https://super.internal')return new Response('Place unavailable',{status:403})
    let body={}
    try{
      const raw=await request.json()
      if(raw&&typeof raw==='object'&&!Array.isArray(raw))body=raw
    }catch{}
    const actor=body.actor
    if(!address(actor))return new Response('Place unavailable',{status:403})
    const now=Date.now()
    const coins=this.coinBalance(actor)
    const achievements={}
    if(Array.isArray(body.requiredAchievements)){
      for(const id of body.requiredAchievements.slice(0,8)){
        if(typeof id==='string')achievements[id]=this.hasAchievement(actor,id,now)
      }
    }
    const titles={}
    if(Array.isArray(body.requiredTitles)){
      for(const t of body.requiredTitles.slice(0,8)){
        if(typeof t==='string')titles[t]=this.hasTitle(actor,t)
      }
    }
    return Response.json({coins,achievements,titles})
  }
  _rollbackGuard(){
    this.sql.exec('CREATE TABLE IF NOT EXISTS place_rollback_guard(id INTEGER PRIMARY KEY CHECK(id=1), token TEXT NOT NULL, at INTEGER NOT NULL)')
    return [...this.sql.exec('SELECT token, at FROM place_rollback_guard WHERE id=1')][0]??null
  }
  _evictAllForRollback(at=Date.now()){
    const targets=new Set(this.ctx.getWebSockets())
    const commits=this.commits
    if(commits){
      this.commits=null
      clearTimeout(commits.timer)
      for(const ws of commits.moves.keys())targets.add(ws)
      commits.moves.clear()
    }
    const frame=this.frame
    if(frame){
      this.frame=null
      clearTimeout(frame.timer)
      frame.players.length=0
    }
    for(const ws of targets){
      try{ws.serializeAttachment({denied:true,tokens:0,at})}catch{}
      try{ws.close(4004,'place_rollback')}catch{}
    }
  }
  async _checkRegistered(place,actor){
    if(!this.env?.SUPER_WORLD)return {ok:true,independent:false}
    try{
      const hub=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('places-v1'))
      const res=await hub.fetch(new Request('https://super.internal/registered',{
        method:'POST',
        headers:{'X-Super-Place':place,'X-Super-Actor':actor,'X-Super-Check-Only':'1'},
      }))
      return {
        ok:res.status===204,
        independent:res.status===204&&res.headers.get('X-Super-Independent')==='1',
      }
    }catch{return {ok:false,independent:false}}
  }
  async _verifyRegistered(place,actor){
    return (await this._checkRegistered(place,actor)).ok
  }
  async _tryClearStaleRollbackGuard(place,actor){
    const guard=this._rollbackGuard()
    if(!guard)return true
    if(!this.env?.SUPER_WORLD)return false
    const check=await this._checkRegistered(place,actor)
    if(!check.independent)return false
    this.ctx.storage.transactionSync(()=>{
      this.sql.exec('DELETE FROM place_rollback_guard WHERE id=1 AND token=?',guard.token)
    })
    return !this._rollbackGuard()
  }
  _pendingTransferCommitBackoff(attempts){
    return Math.min(60_000,1000*2**Math.min(Math.max(0,attempts),6))
  }
  _ensurePendingTransferCommitSchema(){
    this.sql.exec('CREATE TABLE IF NOT EXISTS pending_transfer_commit(id INTEGER PRIMARY KEY CHECK(id=1), from_owner TEXT NOT NULL, to_owner TEXT NOT NULL, token TEXT NOT NULL, at INTEGER NOT NULL, attempts INTEGER NOT NULL DEFAULT 0)')
    const cols=new Set([...this.sql.exec('PRAGMA table_info(pending_transfer_commit)')].map(c=>c.name))
    if(!cols.has('attempts'))this.sql.exec('ALTER TABLE pending_transfer_commit ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0')
  }
  _pendingTransferCommit(){
    this._ensurePendingTransferCommitSchema()
    return [...this.sql.exec('SELECT from_owner, to_owner, token, at, attempts FROM pending_transfer_commit WHERE id=1')][0]??null
  }
  async _flushPendingTransferCommit({scheduleAlarm=true}={}){
    if(this._pendingCommitFlight)return this._pendingCommitFlight
    const task=(async()=>{
      const row=this._pendingTransferCommit()
      if(!row)return true
      if(this.env?.SUPER_WORLD){
        for(let attempt=0;attempt<2;attempt++){
          try{
            const hub=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('places-v1'))
            const commitRes=await hub.fetch(new Request('https://super.internal/transfer/commit',{
              method:'POST',
              headers:{
                'X-Super-Place':row.from_owner,
                'X-Super-Actor':row.from_owner,
                'X-Super-Target':row.to_owner,
                'X-Super-Transfer-Token':row.token,
              },
            }))
            let commitBody=null
            if(isJsonResponse(commitRes)){
              try{commitBody=await commitRes.json()}catch{}
            }
            if(commitRes.status===200&&commitBody?.status==='committed'&&commitBody?.from===row.from_owner&&commitBody?.to===row.to_owner){
              this.sql.exec('DELETE FROM pending_transfer_commit WHERE id=1 AND token=?',row.token)
              return true
            }
          }catch{}
        }
      }
      this.sql.exec('UPDATE pending_transfer_commit SET attempts=attempts+1 WHERE id=1 AND token=?',row.token)
      const [updated]=this.sql.exec('SELECT attempts FROM pending_transfer_commit WHERE id=1 AND token=?',row.token)
      if(scheduleAlarm&&updated){
        const delayMs=this._pendingTransferCommitBackoff(Math.max(0,updated.attempts-1))
        try{await this.ctx.storage.setAlarm?.(Date.now()+delayMs)}catch{}
      }
      return false
    })()
    this._pendingCommitFlight=task
    try{return await task}finally{if(this._pendingCommitFlight===task)this._pendingCommitFlight=null}
  }
  async _importPlaceRoute(request){
    let parsed
    try{parsed=new URL(request.url)}catch{return new Response('Place unavailable',{status:403})}
    if(parsed.origin!=='https://super.internal')return new Response('Place unavailable',{status:403})
    const owner=request.headers.get('X-Super-Place')
    const actor=request.headers.get('X-Super-Actor')
    if(!address(owner)||!address(actor)||actor===owner)return new Response('Place unavailable',{status:403})
    let body={}
    try{
      const raw=await request.json()
      if(raw&&typeof raw==='object'&&!Array.isArray(raw))body=raw
    }catch{}
    const policy=body.policy
    if(!policy||typeof policy!=='object'||Array.isArray(policy)||policy.owner!==owner)
      return new Response('Invalid policy',{status:400})
    const validToken=typeof body.transferToken==='string'&&TRANSFER_TOKEN_RE.test(body.transferToken)
    return this.ctx.storage.transactionSync(()=>{
      const existing=loadPlace(this.sql,owner)
      if(existing.rev>0||existing.status==='transferred')return new Response('Place already initialized',{status:409})
      const guard=this._rollbackGuard()
      if(guard){
        if(!validToken||body.transferToken===guard.token)
          return new Response('Place rollback in progress',{status:409})
        this.sql.exec('DELETE FROM place_rollback_guard WHERE id=1')
      }
      const imported={
        owner,
        name:typeof policy.name==='string'&&policy.name.trim()?policy.name.trim().slice(0,40):'Side room',
        public:policy.public===true,
        allow:Array.isArray(policy.allow)?policy.allow.filter(id=>address(id)&&id!==owner).slice(0,64):[],
        block:Array.isArray(policy.block)?policy.block.filter(id=>address(id)&&id!==owner).slice(0,64):[],
        epoch:(Number.isInteger(policy.epoch)?policy.epoch:0)+1,
        hash:null,
        pwEpoch:Number.isInteger(policy.pwEpoch)?policy.pwEpoch:0,
        ...(isValidPasswordHash(policy.passwordHash)?{passwordHash:policy.passwordHash}:{}),
        ...(typeof policy.groupId==='string'&&/^[a-z0-9_-]{1,32}$/.test(policy.groupId)?{groupId:policy.groupId}:{}),
        ...(Number.isSafeInteger(policy.minCoins)&&policy.minCoins>0?{minCoins:policy.minCoins}:{}),
        ...(Array.isArray(policy.requiredAchievements)?{requiredAchievements:policy.requiredAchievements.filter(id=>typeof id==='string').slice(0,8)}:{}),
        ...(Array.isArray(policy.requiredTitles)?{requiredTitles:policy.requiredTitles.filter(t=>typeof t==='string').slice(0,8)}:{}),
        ...(validToken?{transferToken:body.transferToken}:{}),
        status:'active',
        rev:Math.max(1,Number.isSafeInteger(policy.rev)?policy.rev:1),
      }
      this.sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',JSON.stringify(imported))
      this.record(actor,'place',{op:'transfer_in',from:actor,rev:imported.rev})
      return Response.json({status:'imported',owner,rev:imported.rev})
    })
  }
  async _importRollbackRoute(request){
    let parsed
    try{parsed=new URL(request.url)}catch{return new Response('Place unavailable',{status:403})}
    if(parsed.origin!=='https://super.internal')return new Response('Place unavailable',{status:403})
    const owner=request.headers.get('X-Super-Place')
    const actor=request.headers.get('X-Super-Actor')
    if(!address(owner)||!address(actor)||actor===owner)return new Response('Place unavailable',{status:403})
    let body
    try{
      const raw=await request.json()
      if(!raw||typeof raw!=='object'||Array.isArray(raw))return new Response('Invalid JSON object',{status:400})
      body=raw
    }catch{return new Response('Invalid JSON',{status:400})}
    if(typeof body.transferToken!=='string'||!TRANSFER_TOKEN_RE.test(body.transferToken))
      return new Response('Invalid token',{status:400})
    return this.ctx.storage.transactionSync(()=>{
      this.sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
      const [row]=this.sql.exec('SELECT policy FROM place_settings WHERE id=1')
      if(!row)return Response.json({status:'absent',owner},{status:404})
      const existing=JSON.parse(row.policy)
      if(existing.owner!==owner||existing.transferToken!==body.transferToken||existing.rev!==body.rev||existing.status!=='active')
        return Response.json({status:'modified',owner},{status:409})
      const at=Date.now()
      this.sql.exec('DELETE FROM place_settings WHERE id=1')
      this.sql.exec('CREATE TABLE IF NOT EXISTS place_rollback_guard(id INTEGER PRIMARY KEY CHECK(id=1), token TEXT NOT NULL, at INTEGER NOT NULL)')
      this.sql.exec('INSERT OR REPLACE INTO place_rollback_guard(id,token,at) VALUES(1,?,?)',body.transferToken,at)
      this.record(actor,'place',{op:'transfer_rollback',from:actor,rev:existing.rev})
      this._evictAllForRollback(at)
      return Response.json({status:'rolled_back',owner})
    })
  }
  async _finalizeRollbackRoute(request){
    let parsed
    try{parsed=new URL(request.url)}catch{return new Response('Place unavailable',{status:403})}
    if(parsed.origin!=='https://super.internal')return new Response('Place unavailable',{status:403})
    const owner=request.headers.get('X-Super-Place')
    const actor=request.headers.get('X-Super-Actor')
    if(!address(owner)||!address(actor)||actor===owner)return new Response('Place unavailable',{status:403})
    const token=request.headers.get('X-Super-Transfer-Token')
    if(typeof token!=='string'||!TRANSFER_TOKEN_RE.test(token))
      return new Response('Invalid token',{status:400})
    return this.ctx.storage.transactionSync(()=>{
      const guard=this._rollbackGuard()
      if(!guard)return Response.json({status:'absent',owner},{status:404})
      if(guard.token!==token)return Response.json({status:'token_mismatch',owner},{status:409})
      this.sql.exec('DELETE FROM place_rollback_guard WHERE id=1')
      this._evictAllForRollback(Date.now())
      return Response.json({status:'finalized',owner})
    })
  }
  activeMoverCount(now,actorId){
    if(!this.recentMovers)this.recentMovers=new Map()
    for(const [id,at] of this.recentMovers){
      if(now-at>ACTIVE_MOVER_WINDOW_MS)this.recentMovers.delete(id)
    }
    if(actorId!==undefined)this.recentMovers.set(actorId,now)
    return this.recentMovers.size
  }
  liveState(withSync=false){
    const out={}
    for(const [k,v] of Object.entries(this.state))out[k]=withSync?{rev:v.rev,value:v.value,syncState:'live'}:{rev:v.rev,value:v.value}
    return out
  }
  async fetch(request) {
    if(request.method==='POST'){
      let pathname=''
      try{pathname=new URL(request.url).pathname}catch{return new Response('Place unavailable',{status:403})}
      if(pathname.startsWith('/friends/'))return friendsRoute(this.sql,request,Date.now(),this.ctx.storage)
      if(pathname==='/entitlements')return this._entitlementsRoute(request)
      if(pathname==='/place/import')return this._importPlaceRoute(request)
      if(pathname==='/place/import/rollback')return this._importRollbackRoute(request)
      if(pathname==='/place/import/finalize_rollback')return this._finalizeRollbackRoute(request)
      if(pathname==='/internal/cabinets/sync'){
        let body
        try{body=await request.json()}catch{return new Response(JSON.stringify({error:'Invalid JSON'}),{status:400,headers:{'Content-Type':'application/json'}})}
        const isObj=(v)=>v!==null&&typeof v==='object'&&!Array.isArray(v)
        const rawList=Array.isArray(body?.placements)?body.placements:body?.placements&&typeof body.placements==='object'?Object.values(body.placements):[]
        const rawHistory=Array.isArray(body?.history)?body.history:[]
        const now=Date.now()
        let historyInserted=0
        this.ctx.storage.transactionSync(()=>{
          if(body?.replace===true)this.sql.exec('DELETE FROM super_cabinet_placements')
          for(const pl of rawList){
            if(isObj(pl)&&typeof pl.id==='string'&&pl.id&&isObj(pl.slot)&&isObj(pl.worldPos))this._savePlacementRow(pl,now)
          }
          if(rawHistory.length>0){
            const seqMap=new Map()
            for(const row of this.sql.exec('SELECT cabinet_id, MAX(cabinet_seq) AS max_seq FROM super_cabinet_history GROUP BY cabinet_id')){
              if(row?.cabinet_id&&Number.isInteger(row.max_seq))seqMap.set(row.cabinet_id,row.max_seq)
            }
            for(const h of rawHistory){
              if(!isObj(h))continue
              const cabId=typeof h.id==='string'&&h.id?h.id:typeof h.cabinetId==='string'&&h.cabinetId?h.cabinetId:null
              const nextSlot=isObj(h.nextSlot)?h.nextSlot:null
              const rawNextWorld=h.nextWorldPos??h.nextWorld
              const nextWorldPos=isObj(rawNextWorld)?rawNextWorld:null
              if(!cabId||!nextSlot||!nextWorldPos)continue
              const prevSlot=isObj(h.prevSlot)?h.prevSlot:null
              const rawPrevWorld=h.prevWorldPos??h.prevWorld
              const prevWorldPos=isObj(rawPrevWorld)?rawPrevWorld:null
              const rawPrevOffset=h.prevSlotOffset??h.prevOffset
              const prevSlotOffset=isObj(rawPrevOffset)?rawPrevOffset:null
              const rawNextOffset=h.nextSlotOffset??h.nextOffset
              const nextSlotOffset=isObj(rawNextOffset)?rawNextOffset:{dx:0,dy:0}
              const telemetry=isObj(h.telemetry)?h.telemetry:null
              const timestamp=typeof h.timestamp==='string'&&h.timestamp?h.timestamp:new Date(now).toISOString()
              const actor=String(h.actor||'system').slice(0,128)
              const reason=String(h.reason||'auto').slice(0,64)
              const nextSlotJson=JSON.stringify(nextSlot)
              const nextWorldJson=JSON.stringify(nextWorldPos)
              const [existing]=this.sql.exec(
                `SELECT 1 AS hit FROM super_cabinet_history
                 WHERE cabinet_id=? AND timestamp=? AND actor=? AND reason=? AND next_slot_json=? AND next_world_json=?
                 LIMIT 1`,
                cabId,timestamp,actor,reason,nextSlotJson,nextWorldJson
              )
              if(existing)continue
              const nextSeq=(seqMap.get(cabId)??0)+1
              seqMap.set(cabId,nextSeq)
              this._appendHistoryRow({
                id:cabId,
                seq:nextSeq,
                timestamp,
                actor,
                reason,
                prevSlot,
                nextSlot,
                prevWorldPos,
                nextWorldPos,
                prevSlotOffset,
                nextSlotOffset,
                telemetry,
              })
              historyInserted++
            }
          }
        })
        const placements=this._listCabinetPlacements()
        this._broadcastAll({type:'cabinet-sync',placements})
        return new Response(JSON.stringify({ok:true,count:placements.length,historyInserted}),{status:200,headers:{'Content-Type':'application/json'}})
      }
      if(pathname==='/internal/arcade-layout/sync'){
        let body
        try{body=await request.json()}catch{return new Response(JSON.stringify({error:'Invalid JSON'}),{status:400,headers:{'Content-Type':'application/json'}})}
        const slots=this._setArcadeLayout(body?.slots??null,String(body?.actor||'catalog'),Date.now())
        if(slots===undefined)return new Response(JSON.stringify({error:'Invalid arcade layout'}),{status:400,headers:{'Content-Type':'application/json'}})
        this._broadcastAll({type:'arcade-layout',slots})
        return new Response(JSON.stringify({ok:true,slots}),{status:200,headers:{'Content-Type':'application/json'}})
      }
      if(['/registered','/delete','/deactivate','/restore','/transfer','/transfer/commit','/transfer/rollback','/quota','/lookup','/sync-meta','/public'].includes(pathname))
        return this.ctx.storage.transactionSync(()=>directory(this.sql,request,{quota:this.env?.PLACE_DIRECTORY_QUOTA}))
      return new Response('Place unavailable',{status:403})
    }
    this.flushPoses()
    const place=request.headers.get('X-Super-Place'),user=request.headers.get('X-Super-Actor')
    if(place!==null&&(!address(place)||!address(user)))return new Response('Unavailable',{status:403})
    const sockets=this.ctx.getWebSockets()
    // Reclaim corrupt slots at both the visitor pre-hello and total limits.
    const visitor=place&&place!==user
    if(sockets.length>=LIMIT||(visitor&&sockets.length>=8)){
      let total=0,visitors=0,waiting=0
      for(const socket of sockets){
        const att=readAtt(socket)
        if(!att){try{socket.close(1011,'corrupt')}catch{};continue}
        total++
        if(att.user!==place)visitors++
        if(!att.player)waiting++
      }
      if(total>=LIMIT||(visitor&&(visitors>=LIMIT-1||waiting>=8)))
        return new Response('Full',{status:503})
    }
    const [client,ws]=Object.values(new WebSocketPair())
    const rootAdmin=request.headers.get('X-Super-Root-Admin')==='1'
    this.ctx.acceptWebSocket(ws)
    ws.serializeAttachment({user,tokens:35,at:Date.now(),...(place?{place}:{}),...(rootAdmin?{rootAdmin:true}:{})})
    const alarm=await this.ctx.storage.getAlarm(),idleAt=Date.now()+30000
    if(alarm===null||alarm>idleAt)await this.ctx.storage.setAlarm(idleAt)
    return new Response(null,{status:101,webSocket:client})
  }
  async alarm() {
    let due=null,shopDue=null,safetyDue=null,bodyErr=null,hasBodyErr=false
    try{
      try{this.flushPoses()}catch(err){bodyErr=err;hasBodyErr=true}
      await this._flushPendingTransferCommit({scheduleAlarm:false})
      const now=Date.now()
      for(const ws of this.ctx.getWebSockets()) {
        const a=readAtt(ws)
        if(!a){try{ws.close(1011,'corrupt')}catch{};continue}
        if(expired(a,now)){try{ws.close(4003,'Renew session')}catch{}}
        else if(now-a.at>(a.player?90000:15000)){try{ws.close(1001,'idle')}catch{}}
      }
      due=this.postcards.expire(now)
      shopDue=this.shop.expire(now)
      safetyDue=this.safety.expire(now)
      if(hasBodyErr)throw bodyErr
    }catch(err){
      if(!hasBodyErr){bodyErr=err;hasBodyErr=true}
      throw bodyErr
    }finally{
      const now=Date.now()
      let pending=null,pendingErr=null,hasPendingErr=false
      try{pending=this._pendingTransferCommit()}catch(err){pendingErr=err;hasPendingErr=true}
      const pendingDue=pending?now+this._pendingTransferCommitBackoff(Math.max(0,pending.attempts-1)):
        (hasPendingErr?now+1000:Infinity)
      let hasSockets=false
      try{hasSockets=this.ctx.getWebSockets().length>0}catch{}
      const next=Math.min(
        due??Infinity,
        safetyDue??Infinity,
        shopDue??Infinity,
        pendingDue,
        hasSockets?now+30000:Infinity
      )
      if(Number.isFinite(next))try{await this.ctx.storage.setAlarm?.(next)}catch{}
      if(hasPendingErr&&!hasBodyErr)throw pendingErr
    }
  }
  others(ws) {
    return this.ctx.getWebSockets().filter(s=>s!==ws&&s.readyState===1)
  }
  people(ws,interest=null,withSync=false) {
    const out=[]
    for(const s of this.others(ws)){
      let a
      try{a=s.deserializeAttachment()}catch{continue}
      if(!a?.player)continue
      if(interest&&!matchesInterest(interest,'pose',{pos:a.player}))continue
      out.push(presence(a,withSync))
    }
    return out
  }
  // The live attachment owns the seat, so closing or evicting the socket
  // releases it even across hibernation. No extra scan on ordinary movement.
  claimSeat(ws,p,m,now){
    if(!p.seat)return m.emote==='sit'?'unavailable':''
    for(const other of this.others(ws)){
      // Pending changes must count before the common 2ms commit. In particular
      // a queued stand supersedes a previously committed seated attachment.
      let a
      try{a=this.commits?.moves.get(other)?.a??other.deserializeAttachment()}catch{continue}
      const q=a?.player
      if(!q||a.denied||a.trip||q.emote!=='sit'||q.id===p.id)continue
      // Recover older hibernated sockets that only carried the sit emote.
      const seat=q.seat??this.controls.seat(q)
      if(seat?.x!==p.seat.x||seat.y!==p.seat.y)continue
      if(expired(a,now)||now-a.at>90000){
        try{other.close(expired(a,now)?4003:1001,'Renew session')}catch{}
        continue
      }
      delete p.seat
      p.emote=''
      return 'occupied'
    }
    return ''
  }
  publish(packet,except,excluded,meta=null) {
    this.flushPoses()
    const data=JSON.stringify(packet)
    let stamped
    for(const s of this.others(except)) {
      try {
        const a=s.deserializeAttachment()
        const p=a.player
        if(!p||excluded?.has(p.id))continue
        if(meta&&a.interest&&!matchesInterest(a.interest,packet.type,meta))continue
        if(packet.type==='pose'&&a.syncState===1){
          stamped??=JSON.stringify({...packet,player:stampPose(packet.player)})
          s.send(stamped)
        }else s.send(data)
      } catch { /* peer closed */ }
    }
  }
  publishEdit(packet,except,meta=null) {
    this.flushPoses()
    let raw,stamped
    for(const s of this.others(except)) {
      try {
        const a=s.deserializeAttachment()
        if(!a?.player)continue
        if(meta&&a.interest&&!matchesInterest(a.interest,'edit',meta))continue
        if(a.syncState===1){
          stamped??=JSON.stringify({...packet,syncState:'live'})
          s.send(stamped)
        }else{
          raw??=JSON.stringify(packet)
          s.send(raw)
        }
      } catch { /* peer closed */ }
    }
  }
  // Emit a list of motion updates while preserving hi.batch=1 ({type:'poses'})
  // and hi.syncState=1 negotiation with zero wire bloat for legacy clients.
  _emitPoses(players){
    if(!players.length)return
    const only=players.every(p=>p.id===players[0].id)?players[0].id:null
    let encodedRaw,encodedSync,legacyRaw,legacySync
    const byGroup=new Map()
    for(const ws of this.ctx.getWebSockets()) {
      if(ws.readyState!==1)continue
      try {
        const a=ws.deserializeAttachment()
        if(!a?.player||only===a.player.id)continue
        const wantSync=a.syncState===1
        if(a.batch===1) {
          if(!a.interest){
            if(wantSync){
              encodedSync??=JSON.stringify({type:'poses',players:players.map(stampPose)})
              ws.send(encodedSync)
            }else{
              encodedRaw??=JSON.stringify({type:'poses',players})
              ws.send(encodedRaw)
            }
          }else{
            const sig=(wantSync?'1:':'0:')+JSON.stringify(a.interest)
            let group=byGroup.get(sig)
            if(!group){
              const filtered=players.filter(q=>matchesInterest(a.interest,'pose',{pos:q,topic:'pose'}))
              const single=filtered.length&&filtered.every(q=>q.id===filtered[0].id)?filtered[0].id:null
              const out=wantSync?filtered.map(stampPose):filtered
              group={data:filtered.length?JSON.stringify({type:'poses',players:out}):null,single}
              byGroup.set(sig,group)
            }
            if(group.data&&group.single!==a.player.id)ws.send(group.data)
          }
        } else {
          const table=wantSync
            ?(legacySync??=players.map(p=>JSON.stringify({type:'pose',player:stampPose(p)})))
            :(legacyRaw??=players.map(player=>JSON.stringify({type:'pose',player})))
          for(let i=0;i<players.length;i++){
            const q=players[i]
            if(q.id===a.player.id)continue
            if(a.interest&&!matchesInterest(a.interest,'pose',{pos:q,topic:'pose'}))continue
            ws.send(table[i])
          }
        }
      } catch { /* One lost connection must not prevent peer delivery. */ }
    }
  }
  // Only ordinary, accepted movement can wait for a frame. Sparse rooms (< 4
  // active movers inside ACTIVE_MOVER_WINDOW_MS) publish immediately with zero
  // timer wait; crowded bursts coalesce over an adaptive 2–5 ms window.
  queuePose(ws,player,fromCommit=false) {
    const snap={...player}
    const active=this.activeMoverCount(Date.now(),snap.id)
    if(!this.frame) {
      const sockets=this.ctx.getWebSockets().length
      if(sockets<FRAME_MIN_SOCKETS||active<ACTIVE_MOVER_THRESHOLD)
        return this._emitPoses([snap])
      const targetMs=active>=32?FRAME_MS:ADAPTIVE_FRAME_MIN_MS
      const ms=fromCommit?Math.max(0,targetMs-COMMIT_MS):targetMs
      if(fromCommit&&ms===0)return this._emitPoses([snap])
      const frame=this.frame={players:[]}
      frame.timer=setTimeout(()=>{
        if(this.frame===frame)this.flushPoses()
      },ms)
    }
    // All profile fields are bounded primitives. Preserve repeated poses by
    // the same author and their exact order, including non-moving emotes.
    this.frame.players.push(snap)
    if(this.frame.players.length>=LIMIT)this.flushPoses()
  }
  flushPoses() {
    this.commitPoses()
    const frame=this.frame
    if(!frame)return
    this.frame=null
    clearTimeout(frame.timer)
    this._emitPoses(frame.players)
  }
  record(actor,kind,payload) {
    const [{seq}]=[...this.sql.exec('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?) RETURNING seq',
      Date.now(),actor,kind,JSON.stringify(payload))]
    this.trim(seq)
    return seq
  }
  trim(seq) {
    if(!(seq%512)) {
      this.sql.exec('DELETE FROM events WHERE seq<=?',seq-WINDOW)
      const expired=Date.now()-30*86400000
      this.sql.exec('DELETE FROM anchors WHERE id IN (SELECT id FROM anchors WHERE updated<? LIMIT 512)',expired)
      this.sql.exec('DELETE FROM replay_balances WHERE id IN (SELECT id FROM replay_balances WHERE updated<? LIMIT 512)',expired)
    }
  }
  // Experimental, separately negotiated (hi.commit=1). Bypass grouping when
  // fewer than ACTIVE_MOVER_THRESHOLD distinct movers are active so single-mover
  // latency stays immediate without adding COMMIT_MS.
  queueCommit(ws,a,data) {
    const active=this.activeMoverCount(Date.now(),a.player.id)
    if(!this.commits) {
      const sockets=this.ctx.getWebSockets().length
      if(sockets<FRAME_MIN_SOCKETS||active<ACTIVE_MOVER_THRESHOLD)return false
      const group=this.commits={moves:new Map()}
      group.timer=setTimeout(()=>{
        if(this.commits===group)this.commitPoses()
      },COMMIT_MS)
    }
    this.commits.moves.set(ws,{a,payload:JSON.stringify(data),catchUp:data.catchUp===true})
    if(this.commits.moves.size>=COMMIT_LIMIT)this.commitPoses()
    return true
  }
  commitPoses() {
    const group=this.commits
    if(!group)return
    this.commits=null
    clearTimeout(group.timer)
    const live=[]
    for(const [ws,entry] of group.moves){
      let cur
      try{cur=ws.deserializeAttachment()}catch{continue}
      if(!cur?.player||cur.denied||ws.readyState!==1)continue
      live.push([ws,entry])
    }
    if(!live.length)return
    // Commit up to LIMIT (96) moves in one transaction while chunking each
    // statement to <=COMMIT_CHUNK (16) rows (<=80 bound params, no interpolation).
    // Coalesce duplicate actor IDs in anchors so the latest pose wins.
    const eventRows=live.map(([,{a,payload}])=>[a.time,a.player.id,'pose',payload])
    const latestAnchors=new Map()
    for(const [,{a}] of live) {
      const {id,x,y}=a.player
      latestAnchors.set(id,[id,x,y,a.n,a.time])
    }
    const anchorRows=[...latestAnchors.values()]
    const rows=(count,shape)=>Array(count).fill(shape).join(',')
    try {
      this.ctx.storage.transactionSync(()=>{
        const ids=[]
        for(let i=0;i<eventRows.length;i+=COMMIT_CHUNK) {
          const chunk=eventRows.slice(i,i+COMMIT_CHUNK)
          const inserted=[...this.sql.exec('INSERT INTO events(at,actor,kind,payload) VALUES '+
            rows(chunk.length,'(?,?,?,?)')+' RETURNING seq',...chunk.flat())]
          for(const row of inserted)ids.push(row)
        }
        for(let i=0;i<anchorRows.length;i+=COMMIT_CHUNK) {
          const chunk=anchorRows.slice(i,i+COMMIT_CHUNK)
          this.sql.exec('INSERT OR REPLACE INTO anchors VALUES '+
            rows(chunk.length,'(?,?,?,?,?)'),...chunk.flat())
        }
        for(const {seq} of ids)this.trim(seq)
      })
    } catch(error) {
      // None of these local traces was accepted. A reconnect replays against
      // the last good anchor. Never acknowledge a failed storage transaction.
      for(const [ws] of live)try{ws.close(1011,'Commit failed')}catch{}
      throw error
    }
    const now=Date.now()
    const players=[]
    let maxActive=this.activeMoverCount(now)
    for(const [ws,{a,catchUp}] of live) {
      let cur
      try{cur=ws.deserializeAttachment()}catch{continue}
      if(!cur?.player||cur.denied||ws.readyState!==1)continue
      try {ws.serializeAttachment(a)}
      catch {try{ws.close(1011,'Session failed')}catch{}}
      if(ws.readyState===1)send(ws,{type:'ack',x:a.player.x,y:a.player.y,n:a.n})
      players.push(catchUp?{...a.player,[bufferedPose]:true}:{...a.player})
      const active=this.activeMoverCount(now,a.player.id)
      if(active>maxActive)maxActive=active
    }
    // Emit the entire committed batch together so ms===0 never explodes into N unbatched pose frames.
    // When a queued burst (>=COMMIT_CHUNK) drains, emit immediately instead of re-arming the extra 3 ms timer.
    if(!players.length){this.checkPendingRoomCloses(now);return}
    if(this.frame){
      this.frame.players.push(...players)
      if(players.length>=COMMIT_CHUNK||this.frame.players.length>=LIMIT)this.flushPoses()
      this.checkPendingRoomCloses(now)
      return
    }
    const sockets=this.ctx.getWebSockets().length
    const targetMs=maxActive>=32?FRAME_MS:ADAPTIVE_FRAME_MIN_MS
    const ms=Math.max(0,targetMs-COMMIT_MS)
    if(sockets<FRAME_MIN_SOCKETS||maxActive<ACTIVE_MOVER_THRESHOLD||ms===0||players.length>=COMMIT_CHUNK){
      this._emitPoses(players)
      this.checkPendingRoomCloses(now)
      return
    }
    const frame=this.frame={players:[]}
    frame.timer=setTimeout(()=>{
      if(this.frame===frame)this.flushPoses()
    },ms)
    this.frame.players.push(...players)
    this.checkPendingRoomCloses(now)
  }
  save(ws,a,kind,data) {
    // Keep the intermediate anchor and its remaining server time in one
    // transaction, including the last packet that consumes the balance.
    if(kind==='pose'&&a.commit===1&&!a.replayPending&&this.queueCommit(ws,a,data))return
    const p=a.player
    this.ctx.storage.transactionSync(()=>{
      this.record(p.id,kind,data)
      this.sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',p.id,p.x,p.y,a.n,a.time)
      if(a.replayPending&&kind!=='join'){
        if(kind==='pose'&&a.replayUntil){
          this.sql.exec('INSERT OR REPLACE INTO replay_balances VALUES(?,?,?,?,?,?)',p.id,p.x,p.y,a.n,a.time,a.credit)
        }else{
          this.sql.exec('DELETE FROM replay_balances WHERE id=?',p.id)
          delete a.replayPending
          delete a.replayUntil
          a.credit=Math.min(500,a.credit)
        }
      }
    })
    ws.serializeAttachment(a)
    if(kind==='pose'){
      // Match the grouped path. Once the transaction and socket checkpoint
      // succeed, a sparse sender need not wait for every observer's frame.
      send(ws,{type:'ack',x:p.x,y:p.y,n:a.n})
      this.queuePose(ws,data.catchUp?{...p,[bufferedPose]:true}:p)
      return
    }
    const proj=presence(a)
    this.publish({type:'pose',player:proj,at:a.trip?Date.now():undefined},ws,undefined,{pos:proj,topic:kind==='trip'?'trip':'pose'})
    send(ws,{type:'ack',x:p.x,y:p.y,n:a.n})
  }
  administer(ws,a,m) {
    const run=()=>this._administerSerial(ws,a,m)
    const next=this._adminQueue.then(run,run)
    this._adminQueue=next.catch(()=>{})
    return next
  }
  async _administerSerial(ws,a,m) {
    if(!Number.isSafeInteger(m.request)||m.request<1)return
    const reply=data=>send(ws,{type:'place',request:m.request,...data})
    const live=readAtt(ws)
    if(ws.readyState!==1||!live?.player||live.denied)return
    if(expired(live,Date.now()))return ws.close(4003,'Renew session')
    a=live
    if(!a.place||a.user!==a.place||a.player.id!==a.user)return reply({error:'Owner only.'})
    const now=Date.now()
    if(this._rollbackGuard()){
      const okGuard=await this._tryClearStaleRollbackGuard(a.place,a.user)
      const postGuard=readAtt(ws)
      if(ws.readyState!==1||!postGuard?.player||postGuard.denied)return
      if(expired(postGuard,Date.now()))return ws.close(4003,'Renew session')
      if(!okGuard)return reply({error:'Room rollback in progress.'})
      a=postGuard
    }
    let current0=loadPlace(this.sql,a.place)
    if(m.rev!==current0.rev)return reply({error:'Settings changed. Check the current settings.',place:visible(current0,a.user)})
    if(current0.status==='transferred')return reply({error:'Transferred rooms cannot be modified.',place:visible(current0,a.user)})
    const rotation=m.op==='rotate'?await generate():
      m.op==='setPassword'?{passwordHash:await hashPasswordPbkdf2(m.password)}:
      {now}
    if(m.op==='rotate'||m.op==='setPassword'){
      const postHash=readAtt(ws)
      if(ws.readyState!==1||!postHash?.player||postHash.denied)return
      if(expired(postHash,Date.now()))return ws.close(4003,'Renew session')
      a=postHash
      current0=loadPlace(this.sql,a.place)
      if(m.rev!==current0.rev)return reply({error:'Settings changed. Check the current settings.',place:visible(current0,a.user)})
      if(current0.status==='transferred')return reply({error:'Transferred rooms cannot be modified.',place:visible(current0,a.user)})
    }
    if(current0.rev===0&&a.place&&this.env?.SUPER_WORLD){
      const ok=await this._verifyRegistered(a.place,a.user)
      const postReg=readAtt(ws)
      if(ws.readyState!==1||!postReg?.player||postReg.denied)return
      if(expired(postReg,Date.now()))return ws.close(4003,'Renew session')
      if(this._rollbackGuard())return reply({error:'Room rollback in progress.'})
      if(!ok){
        reply({error:'This room transfer was rolled back. Please reconnect.'})
        try{ws.serializeAttachment({denied:true,tokens:0,at:Date.now()})}catch{}
        try{ws.close(4004,'place_rollback')}catch{}
        return
      }
    }
    let transferToken=null,dirTransferred=false,destAttempted=false,destPreCommitRefused=false,importedRev=current0.rev+1,rollbackError=null
    const rollbackTransfer=async()=>{
      let destCleared=!destAttempted||destPreCommitRefused
      let destRolledBack=false
      if(destAttempted&&!destPreCommitRefused&&transferToken){
        try{
          const dest=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('place-v1:'+m.nextOwner))
          const rbRes=await dest.fetch(new Request('https://super.internal/place/import/rollback',{
            method:'POST',
            headers:{'content-type':'application/json','X-Super-Place':m.nextOwner,'X-Super-Actor':a.user},
            body:JSON.stringify({transferToken,rev:importedRev}),
          }))
          let rbBody=null
          if(isJsonResponse(rbRes)){
            try{rbBody=await rbRes.json()}catch{}
          }
          destRolledBack=rbRes.status===200&&rbBody?.status==='rolled_back'&&rbBody?.owner===m.nextOwner
          destCleared=destRolledBack||(rbRes.status===404&&rbBody?.status==='absent'&&rbBody?.owner===m.nextOwner)
        }catch{destCleared=false}
      }
      let hubCleared=!dirTransferred
      if(dirTransferred&&destCleared){
        try{
          const hub=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('places-v1'))
          const hubRes=await hub.fetch(new Request('https://super.internal/transfer/rollback',{
            method:'POST',
            headers:{
              'X-Super-Place':a.place,
              'X-Super-Actor':a.user,
              'X-Super-Target':m.nextOwner,
              ...(transferToken?{'X-Super-Transfer-Token':transferToken}:{}),
            },
          }))
          let hubBody=null
          if(isJsonResponse(hubRes)){
            try{hubBody=await hubRes.json()}catch{}
          }
          hubCleared=hubRes.status===200&&hubBody?.status==='rolled_back'&&hubBody?.from===a.place&&hubBody?.to===m.nextOwner
        }catch{hubCleared=false}
      }
      let finalizeFailed=false
      if(destRolledBack&&hubCleared&&transferToken){
        let finalized=false
        let retryCanBeAbsent=false
        const dest=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('place-v1:'+m.nextOwner))
        for(let attempt=0;attempt<2;attempt++){
          try{
            const finRes=await dest.fetch(new Request('https://super.internal/place/import/finalize_rollback',{
              method:'POST',
              headers:{
                'X-Super-Place':m.nextOwner,
                'X-Super-Actor':a.user,
                'X-Super-Transfer-Token':transferToken,
              },
            }))
            let finBody=null
            if(isJsonResponse(finRes)){
              try{finBody=await finRes.json()}catch{}
            }
            if((finRes.status===200&&finBody?.status==='finalized'&&finBody?.owner===m.nextOwner)||
              (attempt>0&&retryCanBeAbsent&&finRes.status===404&&finBody?.status==='absent'&&finBody?.owner===m.nextOwner)){
              finalized=true
              break
            }
            if(attempt===0&&finRes.status>=500)retryCanBeAbsent=true
          }catch{
            if(attempt===0)retryCanBeAbsent=true
          }
        }
        finalizeFailed=!finalized
      }
      rollbackError=!destCleared?'Transfer rollback blocked: target room changed.':
        (!hubCleared||finalizeFailed)?'Transfer rollback incomplete: reconciliation needed.':
        null
      return (!destAttempted||destCleared)&&hubCleared&&!finalizeFailed
    }
    // Perform cross-DO directory/migration and remote entitlement prefetches BEFORE
    // entering the synchronous revision-check -> commit -> evict critical section.
    if(this.env?.SUPER_WORLD&&['delete','deactivate','restore','transfer'].includes(m.op)){
      if(m.op==='transfer'){
        const extraKeys=Object.keys(m).some(k=>!['type','op','request','rev','nextOwner'].includes(k))
        if(extraKeys||!address(m.nextOwner)||m.nextOwner===a.user)
          return reply({error:'Invalid transfer owner.',place:visible(current0,a.user)})
        if(current0.status&&current0.status!=='active')
          return reply({error:'Only active rooms can be transferred.',place:visible(current0,a.user)})
      }else if(Object.keys(m).some(k=>!['type','op','request','rev'].includes(k))){
        return reply({error:'Invalid settings.',place:visible(current0,a.user)})
      }else if(m.op==='deactivate'&&current0.status==='deleted'){
        return reply({error:'Deleted rooms must be restored first.',place:visible(current0,a.user)})
      }
      let dirRes
      try{
        const hub=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('places-v1'))
        const headers=new Headers({'X-Super-Place':a.place,'X-Super-Actor':a.user})
        if(m.op==='transfer'){
          transferToken=crypto.randomUUID()
          headers.set('X-Super-Target',m.nextOwner)
          headers.set('X-Super-Transfer-Token',transferToken)
        }
        dirRes=await hub.fetch(new Request('https://super.internal/'+m.op,{method:'POST',headers}))
      }catch{return reply({error:'Directory unavailable.',place:visible(current0,a.user)})}
      if(!dirRes.ok){
        const errText=dirRes.status===409?await dirRes.text().catch(()=>''):''
        const msg=dirRes.status===409?(errText==='Place transfer in progress.'?errText:'Target already owns a place.'):
          dirRes.status===404?'Place not found.':
          'Directory unavailable.'
        return reply({error:msg,place:visible(current0,a.user)})
      }
      if(m.op==='transfer'){
        dirTransferred=true
        destAttempted=true
        let impRes
        try{
          const dest=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('place-v1:'+m.nextOwner))
          impRes=await dest.fetch(new Request('https://super.internal/place/import',{
            method:'POST',
            headers:{'content-type':'application/json','X-Super-Place':m.nextOwner,'X-Super-Actor':a.user},
            body:JSON.stringify({
              transferToken,
              policy:{...current0,owner:m.nextOwner,rev:importedRev,status:'active',hash:null},
            }),
          }))
        }catch{
          const rbOk=await rollbackTransfer()
          return reply({error:rbOk?'Transfer failed while migrating room.':rollbackError,place:visible(current0,a.user)})
        }
        if(!impRes.ok){
          if(impRes.status===409)destPreCommitRefused=true
          const rbOk=await rollbackTransfer()
          return reply({error:rbOk?'Transfer failed while migrating room.':rollbackError,place:visible(current0,a.user)})
        }
      }
    }
    const skipPrefetch=['delete','deactivate','transfer'].includes(m.op)
    const mergedPolicy={
      groupId:m.op==='configure'&&Object.hasOwn(m,'groupId')?m.groupId:current0.groupId,
      minCoins:m.op==='configure'&&Object.hasOwn(m,'minCoins')?m.minCoins:current0.minCoins,
      requiredAchievements:m.op==='configure'&&Object.hasOwn(m,'requiredAchievements')?m.requiredAchievements:current0.requiredAchievements,
      requiredTitles:m.op==='configure'&&Object.hasOwn(m,'requiredTitles')?m.requiredTitles:current0.requiredTitles,
    }
    const collectPeers=()=>this.env?.SUPER_WORLD
      ?[...new Set(this.others(ws).map(s=>{try{return s.deserializeAttachment()}catch{return null}}).filter(att=>att?.player&&att.user!==a.place).map(att=>att.user))]
      :[]
    const remoteFriendMap=!skipPrefetch&&this.env?.SUPER_WORLD&&mergedPolicy.groupId==='friends'?new Map():null
    const remoteEntMap=!skipPrefetch&&this.env?.SUPER_WORLD&&(mergedPolicy.minCoins>0||mergedPolicy.requiredAchievements?.length||mergedPolicy.requiredTitles?.length)?new Map():null
    const prefetchPeers=async ids=>{
      if(remoteFriendMap&&ids.length)await Promise.all(ids.map(async u=>{remoteFriendMap.set(u,await this._checkRemoteFriend(a.place,u))}))
      if(remoteEntMap&&ids.length)await Promise.all(ids.map(async u=>{remoteEntMap.set(u,await this._fetchRemoteEntitlements(mergedPolicy,u))}))
    }
    if(remoteFriendMap||remoteEntMap){
      await prefetchPeers(collectPeers())
      // Re-prefetch once for any non-owner who completed hi during the first await.
      const missing=collectPeers().filter(u=>(remoteFriendMap&&!remoteFriendMap.has(u))||(remoteEntMap&&!remoteEntMap.has(u)))
      if(missing.length)await prefetchPeers(missing)
    }

    let current,result,rbTried=false
    try{
      this.flushPoses()
      let liveAfter=null
      try{liveAfter=ws.deserializeAttachment()}catch{}
      if(ws.readyState!==1||!liveAfter||liveAfter.denied||liveAfter.player?.id!==a.user){
        if(dirTransferred){rbTried=true;await rollbackTransfer()}
        return
      }
      if(expired(a,Date.now())){
        if(dirTransferred){rbTried=true;await rollbackTransfer()}
        return ws.close(4003,'Renew session')
      }
      // No awaits from the revision check through changed membership and replies.
      if(this._rollbackGuard()){
        if(dirTransferred){rbTried=true;await rollbackTransfer()}
        return reply({error:'Room rollback in progress.'})
      }
      current=loadPlace(this.sql,a.place)
      result=this.ctx.storage.transactionSync(()=>{
        if(this._rollbackGuard())return {error:'Room rollback in progress.'}
        const res=changePlace(this.sql,current,a.user,m,rotation)
        if(res.next){
          this.record(a.user,'place',{op:m.op,rev:res.next.rev})
          if(res.next.status==='transferred'&&dirTransferred&&transferToken&&this.env?.SUPER_WORLD){
            this._ensurePendingTransferCommitSchema()
            this.sql.exec('INSERT OR REPLACE INTO pending_transfer_commit(id,from_owner,to_owner,token,at,attempts) VALUES(1,?,?,?,?,0)',a.place,m.nextOwner,transferToken,Date.now())
          }
        }
        return res
      })
    }catch(err){
      if(dirTransferred&&!rbTried){try{await rollbackTransfer()}catch{}}
      throw err
    }
    const {next,invite,error}=result
    if(error){
      if(dirTransferred){
        const rbOk=await rollbackTransfer()
        if(!rbOk)return reply({error:rollbackError,place:visible(current,a.user)})
      }
      return reply({error,place:visible(current,a.user)})
    }
    const pwChanged=(next.pwEpoch??0)!==(current.pwEpoch??0)
    const reason=next.status==='transferred'?'place_transferred':
      next.status==='deleted'?'place_deleted':
      next.status==='inactive'?'place_inactive':
      (m.op==='setPassword'||m.op==='clearPassword'||pwChanged)?'password_changed':'Place unavailable'
    const removed=[]
    for(const peer of this.others(ws)){
      let member
      try{member=peer.deserializeAttachment()}catch{
        try{peer.serializeAttachment({denied:true,tokens:0,at:Date.now()})}catch{}
        try{peer.close(4004,reason||'Place unavailable')}catch{}
        continue
      }
      if(!member?.player)continue
      const rf=remoteFriendMap?remoteFriendMap.get(member.user)??false:null
      const re=remoteEntMap?remoteEntMap.get(member.user)??{coins:0,achievements:{},titles:{}}:null
      const ent={...this._entitlementContext(next.owner,Date.now(),rf,re),pwEpoch:member.pwEpoch??0}
      if(permits(next,member.user,member.ticket,ent))continue
      // Remove authority first. Never depend on a delayed close handshake to
      // hide new chat, personal inboxes, movement or fixture updates.
      try{peer.serializeAttachment({denied:true,tokens:0,at:Date.now()})}catch{ /* peer closing */ }
      removed.push(member.player)
      try {peer.close(4004,reason)} catch { /* already closed */ }
    }
    for(const mp of removed) {
      this.record(mp.id,'leave',{code:4004})
      this.publish({type:'leave',id:mp.id},undefined,undefined,{pos:mp,topic:'leave'})
    }
    this.publish({type:'place',place:visible(next,null)},ws)
    if(this.env?.SUPER_WORLD&&a.place&&next.status!=='transferred'){
      try{
        const hub=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('places-v1'))
        await hub.fetch(new Request('https://super.internal/sync-meta',{
          method:'POST',
          headers:{
            'X-Super-Place':a.place,
            'X-Super-Actor':a.user,
            'X-Super-Public':next.public&&(!next.status||next.status==='active')?'1':'0',
            'X-Super-Name':encodeURIComponent(next.name||'Side room'),
          },
        }))
      }catch{}
    }
    if(next.status==='transferred'){
      try{ws.serializeAttachment({denied:true,tokens:0,at:Date.now()})}catch{ /* socket closing */ }
      let committed=true
      if(dirTransferred&&transferToken&&this.env?.SUPER_WORLD){
        committed=await this._flushPendingTransferCommit()
      }
      reply({
        place:visible(next,a.user),
        invite,
        ...(next.transferredTo?{transferredTo:next.transferredTo}:{}),
        ...(!committed?{pendingCommit:true}:{}),
      })
      try{ws.close(4004,'place_transferred')}catch{}
    }else{
      reply({place:visible(next,a.user),invite,...(next.transferredTo?{transferredTo:next.transferredTo}:{})})
    }
  }
  async webSocketMessage(ws,raw) {
    if(typeof raw!=='string'||size(raw)>24576) return ws.close(1009,'size')
    let m
    try { m=JSON.parse(raw) } catch { return ws.close(1007,'json') }
    if(m?.type!=='pose')this.flushPoses()
    else if(this.commits?.moves.has(ws))this.commitPoses()
    let a=readAtt(ws)
    if(!a) { try{ws.close(1011,'corrupt')}catch{} return }
    const now=Date.now()
    if(a.denied)return ws.close(4004,'Place unavailable')
    // The first attachment's at is the upgrade time. Never slide this lease
    // on heartbeat, including for sockets opened before this migration.
    if(a.user){
      a.opened??=a.at
      if(expired(a,now))return ws.close(4003,'Renew session')
    }
    if(a.commit!==1)this.commitPoses()
    const cost=m?.type==='chat'?10:
      m?.type==='postcard'||m?.type==='safety'||m?.type==='chat-log'||m?.type==='place'||m?.type==='shop'||m?.type==='friends'||m?.type==='freight-page'?5:
      m?.type==='edit'?4:1
    if(!m||!charge(a,now,cost)) return ws.close(1008,'rate')
    ws.serializeAttachment(a)
    if(m.type==='hi'&&!a.player&&typeof m.key==='string'&&/^[a-f0-9-]{36}$/.test(m.key)) {
      const id=a.user||'g-'+await digest('guest:'+m.key)
      const invite=a.place&&m.invite!==undefined?await proof(m.invite):null
      const prePolicy=a.place?loadPlace(this.sql,a.place):null
      const remoteFriend=prePolicy?.groupId==='friends'&&id!==a.place?await this._checkRemoteFriend(a.place,id):false
      const remoteEnt=prePolicy&&id!==a.place?await this._fetchRemoteEntitlements(prePolicy,id):null
      // The digest may have yielded while other sockets were moving.
      this.flushPoses()
      const latest=readAtt(ws)
      if(ws.readyState!==1||!latest||latest.player||latest.denied)return
      // A tab left open through a sign-in change must not publish its old
      // profile, location and queued trace into a different account.
      if(m.expected!==undefined&&m.expected!==id) return ws.close(4002,'Account changed')
      let place
      if(a.place) {
        if(m.place!==a.place||m.expected!==a.user||id!==a.user||expired(a,Date.now()))
          return ws.close(4004,'Place unavailable')
        if(this._rollbackGuard()){
          const okGuard=await this._tryClearStaleRollbackGuard(a.place,a.user)
          this.flushPoses()
          const postGuard=readAtt(ws)
          if(ws.readyState!==1||!postGuard||postGuard.player||postGuard.denied)return
          if(expired(postGuard,Date.now()))return ws.close(4003,'Renew session')
          if(!okGuard){
            if(m.reasons===1)send(ws,{type:'denied',reason:'place_rollback'})
            return ws.close(4004,'place_rollback')
          }
          a=postGuard
        }
        // Load after hashing. A rotation while this hello yielded wins.
        let policy=loadPlace(this.sql,a.place)
        const hasRow=Boolean([...this.sql.exec('SELECT 1 FROM place_settings WHERE id=1')][0])
        if(this.env?.SUPER_WORLD&&policy.rev===0&&!hasRow){
          const ok=await this._verifyRegistered(a.place,a.user)
          this.flushPoses()
          const postReg=readAtt(ws)
          if(ws.readyState!==1||!postReg||postReg.player||postReg.denied)return
          if(expired(postReg,Date.now()))return ws.close(4003,'Renew session')
          if(this._rollbackGuard()){
            if(m.reasons===1)send(ws,{type:'denied',reason:'place_rollback'})
            return ws.close(4004,'place_rollback')
          }
          if(!ok){
            try{ws.serializeAttachment({denied:true,tokens:0,at:Date.now()})}catch{}
            if(m.reasons===1)send(ws,{type:'denied',reason:'place_rollback'})
            return ws.close(4004,'place_rollback')
          }
          policy=loadPlace(this.sql,a.place)
        }
        const needsEnt=(policy.minCoins>0)||policy.requiredAchievements?.length||policy.requiredTitles?.length
        const safeEnt=remoteEnt!==null?remoteEnt:(this.env?.SUPER_WORLD&&needsEnt?{coins:0,achievements:{},titles:{}}:null)
        const ent=this._entitlementContext(policy.owner,Date.now(),policy.groupId==='friends'?remoteFriend:null,safeEnt)
        let decision
        if(policy.passwordHash&&id!==policy.owner&&this._isPasswordLocked(a.place,id,Date.now())){
          decision={allowed:false,ticket:null,reason:'password_invalid'}
        }else if(policy.passwordHash&&id!==policy.owner){
          this._pwInFlight??=new Set()
          const inflightKey=`${a.place}\0${id}`
          if(this._pwInFlight.has(inflightKey)){
            decision={allowed:false,ticket:null,reason:'password_invalid'}
          }else{
            this._pwInFlight.add(inflightKey)
            let skipFailRecord=false
            try{
              const checkedHash=policy.passwordHash
              decision=await evaluateAccessAsync(policy,id,{inviteHash:invite,password:m.password},ent)
              this.flushPoses()
              let postPw=readAtt(ws)
              if(ws.readyState!==1||!postPw||postPw.player||postPw.denied)return
              if(expired(postPw,Date.now()))return ws.close(4003,'Renew session')
              a=postPw
              const latestPolicy=loadPlace(this.sql,a.place)
              const pwVerified=decision.allowed||
                decision.reason==='coins_required'||
                decision.reason==='achievement_required'||
                decision.reason==='title_required'
              if(latestPolicy.passwordHash!==checkedHash){
                const checkedHash2=latestPolicy.passwordHash
                decision=await evaluateAccessAsync(latestPolicy,id,{inviteHash:invite,password:m.password},ent)
                this.flushPoses()
                postPw=readAtt(ws)
                if(ws.readyState!==1||!postPw||postPw.player||postPw.denied)return
                if(expired(postPw,Date.now()))return ws.close(4003,'Renew session')
                a=postPw
                policy=loadPlace(this.sql,a.place)
                if(policy.passwordHash===checkedHash2){
                  const pwVerified2=decision.allowed||
                    decision.reason==='coins_required'||
                    decision.reason==='achievement_required'||
                    decision.reason==='title_required'
                  if(pwVerified2){
                    decision=evaluateAccess(policy,id,{inviteHash:invite,password:m.password},{...ent,passwordVerified:true})
                  }else if(decision.reason==='password_invalid'||decision.reason==='password_required'){
                    const base=evaluateAccess({...policy,passwordHash:null,minCoins:0,requiredAchievements:[],requiredTitles:[]},id,{inviteHash:invite,password:m.password},ent)
                    if(!base.allowed)decision=base
                  }
                }else{
                  skipFailRecord=true
                  decision={allowed:false,ticket:null,reason:'password_invalid'}
                }
              }else{
                policy=latestPolicy
                if(pwVerified){
                  decision=evaluateAccess(latestPolicy,id,{inviteHash:invite,password:m.password},{...ent,passwordVerified:true})
                }else if(decision.reason==='password_invalid'||decision.reason==='password_required'){
                  const base=evaluateAccess({...latestPolicy,passwordHash:null,minCoins:0,requiredAchievements:[],requiredTitles:[]},id,{inviteHash:invite,password:m.password},ent)
                  if(!base.allowed)decision=base
                }
              }
              if(!skipFailRecord&&decision.reason==='password_invalid')this._recordPasswordFailure(a.place,id,Date.now())
              else if(decision.allowed)this._clearPasswordFailures(a.place,id)
            }finally{
              this._pwInFlight.delete(inflightKey)
            }
          }
        }else{
          decision=evaluateAccess(policy,id,{inviteHash:invite,password:m.password},ent)
        }
        if(!decision.allowed){
          if(m.reasons===1)send(ws,{type:'denied',reason:decision.reason})
          return ws.close(4004,m.reasons===1?decision.reason:'Place unavailable')
        }
        a.ticket=decision.ticket
        a.pwEpoch=decision.pwEpoch??0
        place=visible(policy,id)
      } else if(m.place!==undefined||m.invite!==undefined)return ws.close(4004,'Place unavailable')
      if(m.interest!==undefined){
        const parsed=parseInterest(m.interest)
        if(parsed)a.interest=parsed
      }
      if(this.env?.STORE&&(!this._hasCabinetPlacements()||(!this._hasArcadeLayout()&&!this._catalogHydrated))){
        await this._hydrateFromCatalog({needPlacements:true,needArcade:true})
        if(ws.readyState!==1)return
      }
      for(const other of this.others(ws)){
        let oa
        try{oa=other.deserializeAttachment()}catch{continue}
        if(oa?.player?.id===id)try{other.close(4001,'Another window joined')}catch{}
      }
      const [anchor]=this.sql.exec('SELECT * FROM anchors WHERE id=?',id)
      const jump=anchor?this.controls.support(anchor):0
      const resume=anchor&&!this.blocked({...anchor,jump})
      const {x,y,n,updated}=resume?anchor:{...home,n:0,updated:now}
      a.player={...profile(m,{x,y},this.controls),id,x,y,view:''}
      if(resume&&jump)a.player.jump=jump
      const refusal=this.claimSeat(ws,a.player,m,Date.now())
      if(m.batch===1)a.batch=1
      if(a.batch===1&&m.commit===1)a.commit=1
      if(m.syncState===1)a.syncState=1
      a.n=n
      a.time=updated
      // A 128-step receipt advances updated. A second disconnect must not
      // erase the unspent time, nor grant another 500 ms for each rejoin.
      const [balance]=resume?this.sql.exec(
        'SELECT credit FROM replay_balances WHERE id=? AND x=? AND y=? AND n=? AND updated=?',
        id,x,y,n,updated):[]
      a.credit=balance?.credit??500
      if(balance)a.replayPending=true
      a.replayUntil=now+15000
      const stops=this.registry.restore(id,anchor,now)
      if(stops.rescue)a.rescue=true
      if(m.registry===1)a.registry=1
      if(a.rootAdmin&&address(id)){
        this.sql.exec(
          "INSERT INTO admin_groups(group_id,actor,role,granted_by,updated_at) VALUES('admins',?,'admin','root:drewrypope@gmail.com',?) ON CONFLICT(group_id,actor) DO UPDATE SET role='admin',updated_at=excluded.updated_at",
          id,now
        )
      }
      const admin={member:this.isAdminMember(id,a),owner:this.isAdminOwner(id,a),group:'admins'}
      const cabinetPlacements=this._listCabinetPlacements()
      const arcadeLayout=this._getArcadeLayout()
      const carriedCabinets=this._listCarried()
      send(ws,{type:'welcome',player:presence(a,a.syncState===1),n,state:this.liveState(a.syncState===1),
        people:this.people(ws,a.interest??null,a.syncState===1),at:now,commit:a.commit,
        ...(m.interest!==undefined?{interest:a.interest??null}:{}),
        ...(cabinetPlacements.length?{cabinetPlacements}:{}),
        ...(arcadeLayout?{arcadeLayout}:{}),
        ...(carriedCabinets.length?{carriedCabinets}:{}),
        admin,place,blocks:this.safety.list(id,now),freight:a.registry===1?{actor:id,...stops}:undefined})
      this.save(ws,a,'join',a.player)
      if(refusal&&Number.isSafeInteger(m.seatRequest))
        send(ws,{type:'seat-denied',request:m.seatRequest,reason:refusal})
      return
    }
    const p=a.player
    if(!p||ws.readyState!==1) return ws.close(1008,'join')
    if(m.type==='places-list'){
      if(!Number.isSafeInteger(m.request)||m.request<1)return
      let publicRooms=[]
      if(this.env?.SUPER_WORLD){
        try{
          const hub=this.env.SUPER_WORLD.get(this.env.SUPER_WORLD.idFromName('places-v1'))
          const res=await hub.fetch(new Request('https://super.internal/public',{method:'POST'}))
          if(res.ok){
            const data=await res.json()
            if(Array.isArray(data?.rooms))publicRooms=data.rooms
          }
        }catch{}
      }
      const rooms=[
        {id:'official',name:'Super Hotel (Main)',official:true},
        ...publicRooms.filter(r=>r&&address(r.owner)).map(r=>({id:r.owner,name:safe(r.name,40)||'Side room',official:false})),
      ]
      return send(ws,{type:'places-list',request:m.request,rooms})
    }
    if(m.type==='admin'){
      if(!Number.isSafeInteger(m.request)||m.request<1)return
      const replyAdmin=data=>send(ws,{type:'admin',request:m.request,...data})
      if(!this.isAdminMember(p.id,a))return replyAdmin({error:'Admin access required'})
      const ADMIN_ZONES={
        Reception:{x:-550,y:2950},
        Atrium:{x:-550,y:2240},
        Arcade:{x:-764,y:1200},
        Bar:{x:-100,y:4200},
        Hall:{x:1600,y:3200},
        Den:{x:2000,y:900},
        Backroom:{x:320,y:1310},
        Warehouse:{x:0,y:0},
      }
      if(m.op==='group-list'){
        return replyAdmin({ok:true,members:this.listAdmins()})
      }
      if(m.op==='group-add'){
        if(!this.isAdminOwner(p.id,a))return replyAdmin({error:'Group admin role required'})
        const role=m.role==='admin'?'admin':'member'
        if(!address(m.actor))return replyAdmin({error:'Invalid hotel ID'})
        this.sql.exec(
          "INSERT INTO admin_groups(group_id,actor,role,granted_by,updated_at) VALUES('admins',?,?,?,?) ON CONFLICT(group_id,actor) DO UPDATE SET role=excluded.role,granted_by=excluded.granted_by,updated_at=excluded.updated_at",
          m.actor,role,p.id,now
        )
        for(const s of this.ctx.getWebSockets()){
          if(s.readyState!==1)continue
          const sa=readAtt(s)
          if(sa?.player?.id===m.actor){
            send(s,{type:'admin-status',member:true,owner:role==='admin'||sa.rootAdmin===true,group:'admins'})
          }
        }
        return replyAdmin({ok:true,members:this.listAdmins()})
      }
      if(m.op==='group-remove'){
        if(!this.isAdminOwner(p.id,a))return replyAdmin({error:'Group admin role required'})
        if(!address(m.actor))return replyAdmin({error:'Invalid hotel ID'})
        const storedRow=[...this.sql.exec("SELECT granted_by FROM admin_groups WHERE group_id='admins' AND actor=?",m.actor)][0]
        if(typeof storedRow?.granted_by==='string'&&storedRow.granted_by.startsWith('root:'))return replyAdmin({error:'Cannot remove root admin'})
        for(const s of this.ctx.getWebSockets()){
          const sa=readAtt(s)
          if(sa?.player?.id===m.actor&&sa.rootAdmin===true)return replyAdmin({error:'Cannot remove root admin'})
        }
        const owners=this.listAdmins().filter(r=>r.role==='admin')
        if(m.actor===p.id&&!a.rootAdmin&&owners.length<=1)return replyAdmin({error:'Cannot remove the last group admin'})
        this.sql.exec("DELETE FROM admin_groups WHERE group_id='admins' AND actor=?",m.actor)
        for(const s of this.ctx.getWebSockets()){
          if(s.readyState!==1)continue
          const sa=readAtt(s)
          if(sa?.player?.id===m.actor&&sa.rootAdmin!==true){
            send(s,{type:'admin-status',member:this.isAdminMember(m.actor,sa),owner:this.isAdminOwner(m.actor,sa),group:'admins'})
          }
        }
        return replyAdmin({ok:true,members:this.listAdmins()})
      }
      if(m.op==='teleport'){
        let dest=null
        if(typeof m.zone==='string'&&Object.hasOwn(ADMIN_ZONES,m.zone)){
          dest={...ADMIN_ZONES[m.zone]}
        }else if(Number.isFinite(m.x)&&Number.isFinite(m.y)){
          const tx=Math.round(m.x),ty=Math.round(m.y)
          dest=ty<220
            ?{x:Math.max(-WAREHOUSE_HALF_W+20,Math.min(WAREHOUSE_W*1000,tx)),y:Math.max(-WAREHOUSE_H*1000,Math.min(195,ty))}
            :{x:Math.max(-1440,Math.min(3052,tx)),y:Math.max(240,Math.min(5316,ty))}
        }
        if(!dest)return replyAdmin({error:'Invalid destination'})
        if(this.blocked({...dest,jump:0}))return replyAdmin({error:'Destination is blocked or closed.'})
        const target=typeof m.target==='string'?m.target:'self'
        const moved=[]
        this.flushPoses()
        for(const s of this.ctx.getWebSockets()){
          if(s.readyState!==1)continue
          const sa=readAtt(s)
          if(!sa?.player||sa.denied)continue
          const match=target==='all'||(target==='self'&&sa.player.id===p.id)||sa.player.id===target
          if(!match)continue
          sa.trip=null
          delete sa.player.seat
          sa.player.emote=''
          sa.player.moving=false
          sa.player.jump=0
          sa.player.x=dest.x
          sa.player.y=dest.y
          sa.n=(Number.isSafeInteger(sa.n)?sa.n:0)+1
          sa.time=now
          sa.credit=500
          delete sa.replayUntil
          delete sa.replayPending
          s.serializeAttachment(sa)
          this.sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',sa.player.id,dest.x,dest.y,sa.n,now)
          this.sql.exec('DELETE FROM replay_balances WHERE id=?',sa.player.id)
          this.record(p.id,'admin-teleport',{target:sa.player.id,x:dest.x,y:dest.y})
          send(s,{type:'recover',x:dest.x,y:dest.y,n:sa.n,teleported:true,by:p.id})
          this.publish({type:'pose',player:presence(sa),at:now},s,undefined,{pos:sa.player,topic:'pose'})
          moved.push(sa.player.id)
        }
        this.checkPendingRoomCloses(now)
        return replyAdmin({ok:true,moved,dest})
      }
      if(m.op==='fixture'){
        const k=m.key
        if(typeof k!=='string'||k.length>16||k in Object.prototype)return replyAdmin({error:'Invalid key'})
        if(!validFixture(k,m.value)||size(JSON.stringify(m.value))>8192)return replyAdmin({error:'Invalid fixture'})
        const before=this.state[k]??{rev:0}
        const next={rev:before.rev+1,value:m.value}
        let lineup,clearAlarm
        this.ctx.storage.transactionSync(()=>{
          lineup=rotateArcade(this.sql,k,before,next)
          if(lineup)this.record(p.id,'edit',{key:lineupKey,...lineup})
          this.record(p.id,'admin-edit',{key:k,...next})
          this.sql.exec('INSERT OR REPLACE INTO fixtures VALUES(?,?,?)',k,next.rev,JSON.stringify(next.value))
          if((k==='arcade'||k==='den')&&this.state[k+'Alarm']?.value===true){
            const ak=k+'Alarm'
            clearAlarm={key:ak,rev:(this.state[ak]?.rev??0)+1,value:false}
            this.record(p.id,'admin-edit',clearAlarm)
            this.sql.exec('INSERT OR REPLACE INTO fixtures VALUES(?,?,?)',ak,clearAlarm.rev,JSON.stringify(false))
          }
        })
        if(lineup){
          this.state[lineupKey]=lineup
          this.publishEdit({type:'edit',key:lineupKey,...lineup},undefined,fixtureMeta(lineupKey,lineup.value))
        }
        this.state[k]=next
        this.publishEdit({type:'edit',key:k,...next},undefined,fixtureMeta(k,next.value))
        if(clearAlarm){
          this.state[clearAlarm.key]={rev:clearAlarm.rev,value:false}
          this.publishEdit({type:'edit',key:clearAlarm.key,rev:clearAlarm.rev,value:false},undefined,fixtureMeta(clearAlarm.key,false))
        }
        if(k==='arcadeAlarm'||k==='denAlarm')this.checkPendingRoomCloses(now)
        return replyAdmin({ok:true,key:k,rev:next.rev,value:next.value})
      }
      if(m.op==='rotate-arcade'){
        const before=this.state.arcade??{rev:0,value:false}
        const nextRev=Math.max(before.rev,this.state[lineupKey]?.rev??0)+1
        let lineup
        this.ctx.storage.transactionSync(()=>{
          lineup=rotateArcade(this.sql,'arcade',{rev:before.rev,value:false},{rev:nextRev,value:true})
          if(lineup)this.record(p.id,'admin-edit',{key:lineupKey,...lineup})
        })
        if(lineup){
          this.state[lineupKey]=lineup
          this.publishEdit({type:'edit',key:lineupKey,...lineup},undefined,fixtureMeta(lineupKey,lineup.value))
        }
        return replyAdmin({ok:true,lineup:lineup?.value??this.state[lineupKey]?.value??null})
      }
      const CABINET_OPS=new Set([
        'cabinet-list','cabinet-place','cabinet-pickup','cabinet-drop','cabinet-move',
        'cabinet-sync-registration','warehouse-shuffle','warehouse-reroll',
      ])
      if(CABINET_OPS.has(m.op)&&this.env?.STORE&&!this._hasCabinetPlacements()){
        await this._hydrateFromCatalog({needPlacements:true,needArcade:true})
      }else if(m.op==='arcade-layout-get'&&this.env?.STORE&&!this._hasArcadeLayout()&&!this._catalogHydrated){
        await this._hydrateFromCatalog({needPlacements:false,needArcade:true})
      }
      if(m.op==='cabinet-list'){
        return replyAdmin({
          ok:true,
          placements:this._listCabinetPlacements(),
          arcadeLayout:this._getArcadeLayout(),
          carried:this._listCarried(),
        })
      }
      if(m.op==='cabinet-place'){
        const cab=m.cabinet
        if(!cab||typeof cab.id!=='string'||!cab.id.trim()||cab.id.length>100)return replyAdmin({error:'Invalid cabinet descriptor'})
        const state=this._loadPlacementState()
        if(Object.hasOwn(state.placements,cab.id)){
          return replyAdmin({ok:true,existed:true,placement:state.placements[cab.id]})
        }
        try{
          const res=placeNextCabinet(state,cab,{actor:p.id,reason:m.reason||'auto',timestamp:new Date(now).toISOString()})
          this.ctx.storage.transactionSync(()=>{
            this._savePlacementRow(res.placement,now)
            this._appendHistoryRow(res.historyEntry)
          })
          this._writebackCatalog({kind:'placements',placements:[res.placement],history:[res.historyEntry]})
          this._broadcastAll({type:'cabinet-update',placement:res.placement,historyEntry:res.historyEntry})
          return replyAdmin({ok:true,existed:false,placement:res.placement,historyEntry:res.historyEntry})
        }catch(err){
          return replyAdmin({error:err?.message||'Failed to place cabinet'})
        }
      }
      if(m.op==='cabinet-pickup'){
        const cabinetId=typeof m.cabinetId==='string'?m.cabinetId.trim():''
        if(!cabinetId)return replyAdmin({error:'Invalid cabinet ID'})
        const [exists]=this.sql.exec('SELECT id FROM super_cabinet_placements WHERE id=?',cabinetId)
        if(!exists)return replyAdmin({error:'Cabinet not found'})
        for(const [holder,info] of this.carriedCabinets){
          if(info.cabinetId===cabinetId&&holder!==p.id)return replyAdmin({error:'Cabinet is already being carried'})
        }
        this.carriedCabinets.set(p.id,{cabinetId,pickedAt:now})
        this._broadcastAll({type:'cabinet-carry',actor:p.id,cabinetId})
        return replyAdmin({ok:true,cabinetId})
      }
      if(m.op==='cabinet-cancel-carry'){
        this.carriedCabinets.delete(p.id)
        this._broadcastAll({type:'cabinet-carry',actor:p.id,cabinetId:null})
        return replyAdmin({ok:true})
      }
      if(m.op==='cabinet-drop'){
        const carried=this.carriedCabinets.get(p.id)
        const cabinetId=typeof m.cabinetId==='string'&&m.cabinetId.trim()?m.cabinetId.trim():carried?.cabinetId||''
        if(!cabinetId)return replyAdmin({error:'No cabinet specified or carried'})
        if(
          typeof m.x!=='number'||!Number.isFinite(m.x)||typeof m.y!=='number'||!Number.isFinite(m.y)||
          m.y>=220||m.x<-WAREHOUSE_HALF_W||Math.abs(m.x)>MAX_WORLD_COORD||Math.abs(m.y)>MAX_WORLD_COORD
        ){
          return replyAdmin({error:'Drop coordinates must be inside the Warehouse'})
        }
        const x=m.x,y=m.y
        const state=this._loadPlacementState()
        if(!Object.hasOwn(state.placements,cabinetId))return replyAdmin({error:'Cabinet not found'})
        try{
          const res=moveCabinetManual(state,cabinetId,{
            worldPos:{x,y},
            actor:p.id,
            reason:'admin-pickup-drop',
            timestamp:new Date(now).toISOString(),
          })
          this.ctx.storage.transactionSync(()=>{
            this._savePlacementRow(res.placement,now)
            this._appendHistoryRow(res.historyEntry)
          })
          this.carriedCabinets.delete(p.id)
          const releasedHolders=[]
          for(const [holder,info] of this.carriedCabinets){
            if(info.cabinetId===cabinetId){
              this.carriedCabinets.delete(holder)
              releasedHolders.push(holder)
            }
          }
          for(const holder of releasedHolders){
            this._broadcastAll({type:'cabinet-carry',actor:holder,cabinetId:null})
          }
          this._writebackCatalog({kind:'placements',placements:[res.placement],history:[res.historyEntry]})
          this._broadcastAll({type:'cabinet-update',placement:res.placement,historyEntry:res.historyEntry,clearedCarry:p.id})
          return replyAdmin({ok:true,placement:res.placement,historyEntry:res.historyEntry})
        }catch(err){
          return replyAdmin({error:err?.message||'Failed to drop cabinet'})
        }
      }
      if(m.op==='cabinet-move'){
        const cabinetId=typeof m.cabinetId==='string'?m.cabinetId.trim():''
        if(!cabinetId)return replyAdmin({error:'Invalid cabinet ID'})
        const state=this._loadPlacementState()
        if(!Object.hasOwn(state.placements,cabinetId))return replyAdmin({error:'Cabinet not found'})
        if(m.slot!=null){
          if(!isValidStation(m.slot.x,m.slot.y)||!Number.isInteger(m.slot.slotIndex)||m.slot.slotIndex<0||m.slot.slotIndex>=WAREHOUSE_BANK){
            return replyAdmin({error:'Invalid target slot'})
          }
        }
        try{
          const res=moveCabinetManual(state,cabinetId,{
            worldPos:m.worldPos??undefined,
            slot:m.slot??undefined,
            actor:p.id,
            reason:'admin-move',
            timestamp:new Date(now).toISOString(),
          })
          this.ctx.storage.transactionSync(()=>{
            this._savePlacementRow(res.placement,now)
            this._appendHistoryRow(res.historyEntry)
          })
          this._writebackCatalog({kind:'placements',placements:[res.placement],history:[res.historyEntry]})
          this._broadcastAll({type:'cabinet-update',placement:res.placement,historyEntry:res.historyEntry})
          return replyAdmin({ok:true,placement:res.placement,historyEntry:res.historyEntry})
        }catch(err){
          return replyAdmin({error:err?.message||'Failed to move cabinet'})
        }
      }
      if(m.op==='cabinet-sync-registration'){
        const cabinetId=typeof m.cabinetId==='string'?m.cabinetId.trim():''
        if(!cabinetId)return replyAdmin({error:'Invalid cabinet ID'})
        const state=this._loadPlacementState()
        if(!Object.hasOwn(state.placements,cabinetId))return replyAdmin({error:'Cabinet not found'})
        try{
          const res=syncCabinetRegistration(state,cabinetId,{
            actor:p.id,
            timestamp:new Date(now).toISOString(),
          })
          this.ctx.storage.transactionSync(()=>{
            this._savePlacementRow(res.placement,now)
            this._appendHistoryRow(res.historyEntry)
          })
          this._writebackCatalog({kind:'placements',placements:[res.placement],history:[res.historyEntry]})
          this._broadcastAll({type:'cabinet-update',placement:res.placement,historyEntry:res.historyEntry})
          return replyAdmin({ok:true,placement:res.placement,historyEntry:res.historyEntry})
        }catch(err){
          return replyAdmin({error:err?.message||'Failed to sync registration'})
        }
      }
      if(m.op==='cabinet-history'){
        const cabinetId=typeof m.cabinetId==='string'?m.cabinetId.trim():''
        if(!cabinetId)return replyAdmin({error:'Invalid cabinet ID'})
        return replyAdmin({ok:true,cabinetId,history:this._listCabinetHistory(cabinetId,m.limit)})
      }
      if(m.op==='warehouse-shuffle'){
        const state=this._loadPlacementState()
        const mode=m.mode==='reroll'?'reroll':'nudge'
        const cycles=Math.max(1,Math.min(3,Math.floor(Number(m.cycles)||2)))
        try{
          const res=shuffleWarehouse(state,{
            mode,
            cycles,
            seed:typeof m.seed==='string'&&m.seed?m.seed:undefined,
            actor:p.id,
            timestamp:new Date(now).toISOString(),
          })
          this.ctx.storage.transactionSync(()=>{
            for(const pl of Object.values(res.placements))this._savePlacementRow(pl,now)
            for(const entry of res.history)this._appendHistoryRow(entry)
          })
          const placements=this._listCabinetPlacements()
          this._writebackCatalog({kind:'placements',placements,history:res.history,replace:true})
          this._broadcastAll({type:'cabinet-sync',placements})
          return replyAdmin({ok:true,count:placements.length,mode,cycles})
        }catch(err){
          return replyAdmin({error:err?.message||'Failed to shuffle warehouse'})
        }
      }
      if(m.op==='warehouse-reroll'){
        const state=this._loadPlacementState()
        const descriptors=state.placementOrder.map(cid=>{
          const pl=state.placements[cid]
          return {id:pl.id,title:pl.title,kind:pl.kind,vmFamily:pl.vmFamily,origin:pl.origin,isVmHost:pl.isVmHost}
        })
        try{
          const res=rerollAllCabinets(descriptors,{
            seed:typeof m.seed==='string'&&m.seed?m.seed:undefined,
            actor:p.id,
            reason:'reroll',
            timestamp:new Date(now).toISOString(),
          })
          const appendedHistory=[]
          this.ctx.storage.transactionSync(()=>{
            for(const pl of Object.values(res.placements))this._savePlacementRow(pl,now)
            for(const entry of res.history){
              const prev=Object.hasOwn(state.placements,entry.id)?state.placements[entry.id]:undefined
              const prevSeq=Object.hasOwn(state.seqByCabinet,entry.id)?state.seqByCabinet[entry.id]:0
              const fullEntry={
                ...entry,
                seq:prevSeq+1,
                prevSlot:prev?.slot??entry.prevSlot??null,
                prevWorldPos:prev?.worldPos??entry.prevWorldPos??null,
                prevSlotOffset:prev?.slotOffset??entry.prevSlotOffset??null,
              }
              appendedHistory.push(fullEntry)
              this._appendHistoryRow(fullEntry)
            }
          })
          const placements=this._listCabinetPlacements()
          this._writebackCatalog({kind:'placements',placements,history:appendedHistory,replace:true})
          this._broadcastAll({type:'cabinet-sync',placements})
          return replyAdmin({ok:true,count:placements.length})
        }catch(err){
          return replyAdmin({error:err?.message||'Failed to reroll warehouse'})
        }
      }
      if(m.op==='arcade-layout-get'){
        return replyAdmin({ok:true,slots:this._getArcadeLayout()})
      }
      if(m.op==='arcade-layout-set'){
        const slots=this._setArcadeLayout(m.slots??null,p.id,now)
        if(slots===undefined)return replyAdmin({error:'Invalid arcade layout'})
        this._writebackCatalog({kind:'arcade-layout',slots,actor:p.id})
        this._broadcastAll({type:'arcade-layout',slots})
        return replyAdmin({ok:true,slots})
      }
      return replyAdmin({error:'Unknown admin operation'})
    }
    if(m.type==='subscribe'){
      const rawInterest=Object.hasOwn(m,'interest')
        ? m.interest
        : (Object.keys(m).some(k=>k==='rooms'||k==='aoi'||k==='topics')
          ? {...(m.rooms!==undefined?{rooms:m.rooms}:{}),...(m.aoi!==undefined?{aoi:m.aoi}:{}),...(m.topics!==undefined?{topics:m.topics}:{})}
          : null)
      const next=parseInterest(rawInterest)
      if(next===undefined)return send(ws,{type:'subscribed',error:'Invalid interest'})
      if(next)a.interest=next
      else delete a.interest
      ws.serializeAttachment(a)
      return send(ws,{type:'subscribed',interest:a.interest??null,people:this.people(ws,a.interest??null,a.syncState===1),at:now})
    }
    if(m.type==='place')return this.administer(ws,a,m)
    if(m.type==='shop')return this.shop.dispatch(ws,m,now)
    if(m.type==='friends'){
      if(!Number.isSafeInteger(m.request)||m.request<1)return
      if(!a.user||a.user!==p.id)return send(ws,{type:'friends',request:m.request,error:'Sign in to manage friends.'})
      let result
      const ops=['request','accept','revoke','list','set_petname','list_petnames','export_petnames','import_petnames']
      if(this.env?.SUPER_WORLD){
        if(!ops.includes(m.op))return send(ws,{type:'friends',request:m.request,error:'Invalid friend request.'})
        try{
          result=await this._callFriends(m.op,a.user,{
            peer:m.peer,cursor:m.cursor,limit:m.limit,pet:m.pet,jsonl:m.jsonl,
          })
        }catch{result={error:'Friends unavailable.'}}
        const live=readAtt(ws)
        if(ws.readyState!==1||!live||live.denied||live.user!==a.user||live.player?.id!==p.id)return
        if(expired(live,Date.now()))return ws.close(4003,'Renew session')
        return send(ws,{type:'friends',request:m.request,...result})
      }
      try{
        result=this.ctx.storage.transactionSync(()=>{
          if(m.op==='request')return this.friends.request(a.user,m.peer,now)
          if(m.op==='accept')return this.friends.accept(a.user,m.peer,now)
          if(m.op==='revoke')return this.friends.revoke(a.user,m.peer)
          if(m.op==='list')return this.friends.list(a.user,{cursor:m.cursor,limit:m.limit})
          if(m.op==='set_petname')return this.friends.setPetname(a.user,m.peer,m.pet,now)
          if(m.op==='list_petnames')return this.friends.listPetnames(a.user,{cursor:m.cursor,limit:m.limit})
          if(m.op==='export_petnames')return this.friends.exportPetnamesJsonl(a.user,{cursor:m.cursor,limit:m.limit})
          if(m.op==='import_petnames')return this.friends.importPetnamesJsonl(a.user,m.jsonl,now)
          return {error:'Invalid friend request.'}
        })
      }catch{result={error:'Friends unavailable.'}}
      return send(ws,{type:'friends',request:m.request,...result})
    }
    if(m.type==='achievements-list'){
      if(!a.user||a.user!==p.id)return send(ws,{type:'achievements',items:[]})
      return send(ws,{type:'achievements',items:this.listAchievements(a.user,now)})
    }
    if(m.type==='achievement-display'){
      if(!a.user||a.user!==p.id)return send(ws,{type:'achievement-display',error:'Sign in to display achievements.'})
      const id=typeof m.achievementId==='string'?m.achievementId:''
      if(!id){
        delete p.badge
        ws.serializeAttachment(a)
        this.publish({type:'pose',player:presence(a)},ws,undefined,{pos:p,topic:'pose'})
        return send(ws,{type:'achievement-display',badge:null})
      }
      if(isPoolReference(id)||!Object.hasOwn(ACHIEVEMENT_CATALOG,id))
        return send(ws,{type:'achievement-display',error:'Achievement unavailable.'})
      const [row]=this.sql.exec('SELECT * FROM achievements WHERE actor=? AND achievement_id=?',a.user,id)
      const badge=this._verifyAchievementRow(row,now)
      if(!badge)return send(ws,{type:'achievement-display',error:'Achievement not earned.'})
      p.badge=badge
      ws.serializeAttachment(a)
      this.publish({type:'pose',player:presence(a)},ws,undefined,{pos:p,topic:'pose'})
      return send(ws,{type:'achievement-display',badge})
    }
    if(m.type==='freight-page'){
      if(!Number.isSafeInteger(m.request)||m.request<1)return
      const result={type:'freight-page',actor:p.id,request:m.request}
      if(a.registry!==1||m.actor!==p.id||!Number.isSafeInteger(m.cursor)||m.cursor<1)
        return send(ws,{...result,error:'Reopen the return map.'})
      // Never read a caller-supplied actor or expose this page to room peers.
      const page=this.ctx.storage.transactionSync(()=>this.registry.listPage(p.id,m.cursor))
      return send(ws,{...result,...page})
    }
    if(m.type==='freight') {
      if(!a.trip&&a.registry===1&&m.actor===p.id&&Number.isSafeInteger(m.request)) {
        let receipt
        this.ctx.storage.transactionSync(()=>{
          receipt=this.registry.register(p,m.point,m.target,now)
          if(receipt){
            this.record(p.id,'freight',{x:m.point.x,y:m.point.y,
              greeting:receipt.greeting,warning:receipt.warning})
            if(a.user===p.id)this.issueAchievement(p.id,'warehouse_cartographer',{worldProof:`${m.point.x},${m.point.y}`,now})
          }
        })
        if(receipt){
          if(a.rescue){delete a.rescue;ws.serializeAttachment(a)}
          return send(ws,{type:'freight',actor:p.id,request:m.request,...receipt})
        }
      }
      return send(ws,{type:'freight',actor:p.id,request:m.request,error:'Move closer to the map'})
    }
    if(m.type==='postcard'){
      return this.postcards.dispatch(ws,m,now)
    }
    if(m.type==='safety'){
      if(!Number.isSafeInteger(m.request)||m.request<1)return
      let result
      try {
        result=this.ctx.storage.transactionSync(()=>this.safety.handle(a,m,now,()=>this.people(ws)))
      } catch {result={error:'Room safety unavailable.'}}
      return send(ws,{type:'safety',request:m.request,...result})
    }
    if(m.type==='chat-log'){
      if(!Number.isSafeInteger(m.request)||m.request<1)return
      const mod=a.user===p.id&&hasCapability(this.getRole(p.id,now),'canModerate')
      let result
      try{
        result=this.ctx.storage.transactionSync(()=>{
          if(m.op==='page'){
            const {entries,next}=this.chatLog.page({actor:p.id,mod,
              channel:m.channel??null,cabinet:m.cabinet??null,
              before:m.before??null,limit:m.limit})
            return {entries,next,mod,actor:p.id}
          }
          if(!mod)return {error:'Only a mod can do that.'}
          if(m.op==='block-message'){
            const author=this.chatLog.blockMessage(m.seq,p.id)
            if(!author)return {error:'Message not found in the archive.'}
            return {blocked:m.seq,author}
          }
          if(m.op==='mute'){
            if(!this.chatLog.mute(m.peer,p.id,now,m.minutes))
              return {error:'Could not mute that visitor.'}
            return {muted:m.peer}
          }
          if(m.op==='unmute')return {unmuted:m.peer,wasMuted:this.chatLog.unmute(m.peer)}
          if(m.op==='mutes')return {mutes:this.chatLog.listMutes(now)}
          return {error:'Unknown chat-log request.'}
        })
      }catch{result={error:'Chat log unavailable.'}}
      if(result.blocked)this.publish({type:'chat-blocked',seq:result.blocked},null,undefined,{topic:'chat'})
      return send(ws,{type:'chat-log',request:m.request,...result})
    }
    if(m.type==='ping') return send(ws,{type:'pong'})
    if(m.type==='withdraw-score') {
      if(!a.user||a.user!==p.id||!this.scores.has(a.user)) return send(ws,{type:'score-removed'})
      const board={rev:(this.state.rallyScores?.rev??0)+1}
      this.ctx.storage.transactionSync(()=>{
        board.value=this.scores.withdraw(a.user)
        this.record(p.id,'withdraw-score',{})
      })
      if(a.rally){a.rally.eligible=false;ws.serializeAttachment(a)}
      this.state.rallyScores=board
      this.publishEdit({type:'edit',key:'rallyScores',...board},undefined,{topic:'scores'})
      if(p.emote==='trophy') {
        p.emote=''
        this._syncBadge(a,now)
        ws.serializeAttachment(a)
        this.publish({type:'pose',player:presence(a)},ws,undefined,{pos:p,topic:'pose'})
      }
      return send(ws,{type:'score-removed'})
    }
    if(m.type==='rally-input') {
      const room=this.state.rally?.value
      const turn=!a.trip&&applyBatch(a.rally,room,p.id,m,now)
      if(!turn) {
        a.rally=null
        ws.serializeAttachment(a)
        return send(ws,{type:'rally-error'})
      }
      this.record(p.id,'rally-input',{until:m.until,tick:m.tick,controls:m.controls,paused:m.paused,share:m.share})
      a.rally=turn
      ws.serializeAttachment(a)
      return
    }
    if(m.type==='chat') {
      const rawText=safe(m.text,240)
      if(!rawText) return
      const parsed=parseChatChannel(rawText,m.channel)
      if(!parsed.text) return
      if(this.chatLog.isMuted(p.id,now))
        return send(ws,{type:'safety',notice:'You are muted by a mod · chat is not sent or recorded'})
      if(this.safety.slow(p.id,parsed.text,now))
        return send(ws,{type:'safety',notice:'Chat paused · wait or change the message'})
      const proof=crypto.randomUUID()
      const seq=this.record(p.id,'chat',{text:rawText,proof,alias:p.name,...(parsed.explicit?{channel:parsed.channel}:{})})
      this.chatLog.append({seq,at:now,actor:p.id,alias:p.name,channel:parsed.channel,
        cabinet:normalizeCabinet(p.game?.id??p.game)??'super',room:roomName(p.x,p.y),text:parsed.text})
      if(a.user===p.id&&roomName(p.x,p.y)==='Reception')this.issueAchievement(p.id,'reception_greeter',{worldProof:`chat:${seq}`,now})
      if(this._syncBadge(a,now))ws.serializeAttachment(a)
      const excluded=new Set(this.safety.excluded(p.id,now))
      if(parsed.channel!=='global'){
        for(const s of this.ctx.getWebSockets()){
          if(s.readyState!==1)continue
          let oa
          try{oa=s.deserializeAttachment()}catch{continue}
          const listener=oa?.player
          if(!listener||listener.id===p.id)continue
          if(!canHearMessage(p,listener,parsed.channel,{room:roomName}))excluded.add(listener.id)
        }
      }
      const packet={type:'chat',player:presence(a),text:rawText,seq,proof,...(parsed.explicit?{channel:parsed.channel}:{})}
      this.publish(packet,null,excluded,{pos:p,topic:'chat'})
      return
    }
    if(m.type==='edit') {
      const k=m.key
      if(typeof k!=='string'||k.length>16||k in Object.prototype) return ws.close(1008,'key')
      const before=this.state[k]??{rev:0}
      const incomingValue=k==='chess'&&isDualTable(m.value)?trimChessHistory(m.value,7500):m.value
      const switchEdit=typeof incomingValue==='boolean'
      if(k==='adminFlags'&&!this.isAdminMember(p.id,a))
        return send(ws,{type:'edit',key:k,...before,...(a.syncState===1?{syncState:'live'}:{}),error:'Admin access required'})
      // Always use unfiltered people() for occupancy checks so interest filters cannot hide bodies!
      const people=switchEdit?[p,...this.people(ws)]:[]
      const error=allowedEdit(k,incomingValue,m.rev,before.rev,people)||
        (switchEdit&&this.controls.check(k,incomingValue,p,people))
      const editTag=a.syncState===1?{syncState:'live'}:{}
      if(!error&&k==='rally'&&!rallyTurn(before.value,incomingValue,p.id,now))
        return send(ws,{type:'edit',key:k,...before,...editTag,error:'Turn unavailable'})
      if(error) return send(ws,{type:'edit',key:k,...before,...editTag,error})
      if(a.trip) return send(ws,{type:'edit',key:k,...before,...editTag,error:'In transit'})
      const checked=this.controls.interaction(k,p,incomingValue,before.value,now)
      if(checked.error) return send(ws,{type:'edit',key:k,...before,...editTag,error:checked.error})
      if(k==='pool'||k==='chess') {
        const value=tableTransition(k,before.value,checked.value,{actor:p.id,at:now})
        if(!value)return send(ws,{type:'edit',key:k,...before,...editTag,error:k==='chess'?'Illegal board update':'Illegal pool update'})
        checked.value=k==='chess'&&isDualTable(value)?trimChessHistory(value,7500):value
      }
      let best=null
      if(k==='rally') {
        if(checked.value.turn) a.rally=startTurn(checked.value,now)
        else {
          const result=finishTurn(a.rally,before.value,p,a.user,now)
          checked.value=result.value
          best=result.best
          a.rally=null
        }
      }
      const next={rev:before.rev+1,value:checked.value}
      let lineup,clearAlarm
      this.ctx.storage.transactionSync(()=>{
        lineup=rotateArcade(this.sql,k,before,next)
        if(lineup)this.record(p.id,'edit',{key:lineupKey,...lineup})
        if(best){
          this.scores.credit(best)
          if(a.user===p.id&&this.scores.has(a.user))this.issueAchievement(a.user,'arcade_champion',{runId:`rally:${next.rev}`,now})
        }
        if(k==='tune'&&typeof next.value==='string'&&next.value.length===16&&/[1-9]/.test(next.value)&&a.user===p.id){
          this.issueAchievement(a.user,'garden_composer',{worldProof:`tune:${next.rev}`,now})
        }
        this.record(p.id,'edit',{key:k,...next})
        this.sql.exec('INSERT OR REPLACE INTO fixtures VALUES(?,?,?)',k,next.rev,JSON.stringify(next.value))
        if((k==='arcade'||k==='den')&&this.state[k+'Alarm']?.value===true){
          const ak=k+'Alarm'
          clearAlarm={key:ak,rev:(this.state[ak]?.rev??0)+1,value:false}
          this.record(p.id,'edit',clearAlarm)
          this.sql.exec('INSERT OR REPLACE INTO fixtures VALUES(?,?,?)',ak,clearAlarm.rev,JSON.stringify(false))
        }
      })
      if(k==='rally') ws.serializeAttachment(a)
      if(best) {
        const board={rev:(this.state.rallyScores?.rev??0)+1,value:this.scores.read()}
        this.state.rallyScores=board
        this.publishEdit({type:'edit',key:'rallyScores',...board},undefined,{topic:'scores'})
      }
      if(lineup) {
        this.state[lineupKey]=lineup
        this.publishEdit({type:'edit',key:lineupKey,...lineup},undefined,fixtureMeta(lineupKey,lineup.value))
      }
      this.state[k]=next
      this.publishEdit({type:'edit',key:k,...next},undefined,fixtureMeta(k,next.value))
      if(clearAlarm){
        this.state[clearAlarm.key]={rev:clearAlarm.rev,value:false}
        this.publishEdit({type:'edit',key:clearAlarm.key,rev:clearAlarm.rev,value:false},undefined,fixtureMeta(clearAlarm.key,false))
      }
      if(k==='arcadeAlarm'||k==='denAlarm')this.checkPendingRoomCloses(now)
      return
    }
    const reject=()=>{
      this.flushPoses()
      const interrupted=!!a.trip
      a.trip=null
      ws.serializeAttachment(a)
      if(interrupted) {
        this._syncBadge(a,now)
        ws.serializeAttachment(a)
        this.record(p.id,'trip',{phase:'cancel',x:p.x,y:p.y})
        this.publish({type:'pose',player:presence(a)},ws,undefined,{pos:p,topic:'pose'})
      }
      send(ws,{type:'recover',x:p.x,y:p.y,n:a.n})
    }
    if(m.type==='trip') {
      let finishedTrip=null
      if(m.phase==='start'&&!a.trip) {
        const target=destination(p,m)
        if(!target) return reject()
        const source=station(m.source,!m.returning)
        if(typeof m.returning!=='boolean')return reject()
        if(m.returning) {
          if(distance(p,source)>34)return reject()
          if(!this.registry.permits(p.id,m.target,a.rescue)){
            // A hibernating pre-upgrade socket may never have seen a welcome
            // with station data. Recover strictly from its own durable events.
            if(a.registry===1)return reject()
            const recovered=this.registry.restore(p.id,p,now)
            if(!this.registry.permits(p.id,m.target,recovered.rescue))return reject()
          }
        } else if(a.registry!==1) {
          // Legacy clients had no separate map packet. An accepted departure
          // from within walking distance can register only its own entrance.
          const far=Math.max(m.target.x,m.target.y)>100
          if(!this.registry.register(p,m.source,far?m.target:undefined,now))return reject()
        } else if(!this.registry.permits(p.id,m.source,false)) {
          // A bookmarked shortcut may use an unregistered walk-in after a
          // first registration. It never grants a new return entitlement.
          const stops=this.registry.restore(p.id,null,now)
          if(!stops.entries.length)return reject()
        }
        // Never carry a pre-upgrade attachment's seat through a ride, even
        // if the ride is canceled and the visitor returns to its origin.
        if(p.emote==='sit')p.emote=''
        delete p.seat
        a.trip=[now,source.x,source.y,target.x,target.y,m.returning?1:0]
      } else if(m.phase==='finish'&&a.trip) {
        // Older hibernated sockets can still be carrying {time,target}.
        const elapsed=now-(a.trip[0]??a.trip.time)
        if(!(elapsed>=3800&&elapsed<=120000))return reject()
        const target=a.trip.target??{x:a.trip[3],y:a.trip[4]}
        finishedTrip=target
        Object.assign(p,target)
        a.trip=null
        a.time=now
      } else if(m.phase==='cancel') a.trip=null
      else return reject()
      this.save(ws,a,'trip',{phase:m.phase,x:p.x,y:p.y,trip:a.trip})
      if(finishedTrip){
        this.checkPendingRoomCloses(now)
        if(a.user===p.id){
          this.issueAchievement(p.id,'tube_commuter',{worldProof:`${finishedTrip.x},${finishedTrip.y}`,now})
          if(Math.max(Math.abs(finishedTrip.x)/WAREHOUSE_W,Math.abs(finishedTrip.y)/WAREHOUSE_H)>100)
            this.issueAchievement(p.id,'siberia_pioneer',{worldProof:`${finishedTrip.x},${finishedTrip.y}`,now})
        }
      }
      return
    }
    if(m.type!=='pose'||a.trip) return reject()
    // Only a contiguous reconnect sequence can spend the remaining original
    // server-clock budget. Ordinary poses never inherit that extra credit.
    const replay=m.catchUp===true&&now<=a.replayUntil&&Array.isArray(m.points)&&m.points.length>0
    const continuing=replay&&m.more===true&&m.points.length===128
    const credit=replay?a.credit:Math.min(500,a.credit)
    const result=validateTrace({...p,n:a.n},m.points,now-a.time+credit,this.blocked,continuing,replay)
    if(!continuing)delete a.replayUntil
    if(!result) return reject()
    if(continuing){
      a.replayUntil=now+15000
      a.replayPending=true
    }
    a.time=now
    a.credit=result.credit
    a.n=result.n
    const savedBadge=p.badge
    delete p.seat
    Object.assign(p,profile(m,result,this.controls),{x:result.x,y:result.y})
    if(savedBadge)p.badge=savedBadge
    const refusal=this.claimSeat(ws,p,m,now)
    this._syncBadge(a,now)
    if(m.emote==='trophy'&&a.user===p.id&&this.scores.has(p.id))p.emote='trophy'
    if(p.game==='rally') {
      p.view=ownsTurn(a.rally,this.state.rally?.value,p.id,now)
        ?snapshot(a.rally.state,a.rally.paused):''
    }
    // Advisory provenance only. The trace above must validate either way.
    const catchUp=m.catchUp===true&&m.points.length>0
    this.save(ws,a,'pose',{player:p,...(catchUp?{catchUp:true}:{}),points:m.points.map(({x,y,n,ms,jump})=>({x,y,n,ms,...(Number.isFinite(jump)&&jump>0&&jump<=58?{jump}:{})}))})
    this.checkPendingRoomCloses(now)
    if(refusal&&Number.isSafeInteger(m.seatRequest))
      send(ws,{type:'seat-denied',request:m.seatRequest,reason:refusal})
  }
  webSocketClose(ws,code) {
    this.flushPoses()
    try {ws.close(1000,'left')} catch { /* already closed */ }
    let p
    try{p=ws.deserializeAttachment()?.player}catch{return}
    if(!p||this.people(ws).some(q=>q.id===p.id)) return
    if(this.carriedCabinets?.has(p.id)){
      this.carriedCabinets.delete(p.id)
      this._broadcastAll({type:'cabinet-carry',actor:p.id,cabinetId:null})
    }
    this.record(p.id,'leave',{code})
    this.publish({type:'leave',id:p.id},ws,undefined,{pos:p,topic:'leave'})
    this.checkPendingRoomCloses(Date.now())
  }
  webSocketError(ws) { this.webSocketClose(ws,1011) }
}
