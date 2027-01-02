import {lanternScreen} from './lanterns.mjs'
import {poseClock} from './expressions.mjs'
import {stitch} from './wardrobe.mjs'
import {chairAt} from './play.mjs'
import {cabinetScreenSourceRect,genreScreenMotif,resolveCabinetImageChain,resolveCabinetMediaTiers,resolvePrimaryGenre} from './cabinet.mjs'
import {getFamilyAccentColor} from './warehouse-placement.mjs'

// Super • original hotel sprites. Identity modules are optional during cold offline starts.
export const SCALE_FACTORS = Object.freeze({ small: 0.82, medium: 1.0, large: 1.28 })
const CABINET_IMAGE_CACHE_MAX = 512
export const CABINET_VIDEO_POOL_MAX = 8
// Portraits are kept in least-recently-drawn order. The cache settles at 192
// entries but never evicts a portrait drawn in this frame or the one before,
// so a crowd larger than the cap grows it instead of re-decoding every face
// on every frame (#27938). A hard ceiling bounds memory for extreme crowds.
const PORTRAIT_CACHE_SOFT = 192
const PORTRAIT_CACHE_HARD = 4096
const RETRY_DELAY_MS = 1000
const nextTurn=typeof queueMicrotask==='function'?queueMicrotask:fn=>Promise.resolve().then(fn)
const defaultNeon=['#78f0bd','#ff8194','#ffcf63','#9d9aff','#72ddeb','#fb98e6']
const scaleFor=p=>SCALE_FACTORS[Object.hasOwn(SCALE_FACTORS,p?.scaleClass)?p.scaleClass:'medium']
function seed(value) {
  const text=String(value)
  let h=2166136261
  for(let i=0;i<text.length;i++) h=Math.imul(h^text.charCodeAt(i),16777619)
  return h>>>0
}
const ink='#181328',ivory='#fff4d3',slate='#433858'
const box=(c,x,y,w,h,color)=>{c.fillStyle=color;c.fillRect(x,y,w,h)}
const dot=(c,x,y,color)=>box(c,x,y,2,2,color)

const graphemeSegmenter=typeof Intl!=='undefined'&&typeof Intl.Segmenter==='function'
  ? new Intl.Segmenter(undefined,{granularity:'grapheme'})
  : null
function splitGraphemes(str){
  if(!str)return []
  if(graphemeSegmenter)return Array.from(graphemeSegmenter.segment(str),s=>s.segment)
  return Array.from(str)
}
function splitLongToken(word,cap){
  if(splitGraphemes(word).length<=cap||!word.includes('-'))return [word]
  const parts=word.split('-')
  const out=[]
  for(let i=0;i<parts.length;i++){
    const piece=i<parts.length-1?parts[i]+'-':parts[i]
    if(piece)out.push(piece)
  }
  return out.length?out:[word]
}
function truncateGraphemes(word,cap){
  const chars=splitGraphemes(word)
  if(chars.length<=cap)return word
  return cap<=1?chars.slice(0,Math.max(0,cap)).join(''):chars.slice(0,cap-1).join('')+'…'
}
// Word-boundary 2-line marquee wrapper (grapheme-cluster safe for ZWJ emoji/modifiers/marks, hyphen-aware).
// Mirrors tube.mjs fitLabel's whole-word wrapping without chopping titles to 10 scrolling chars.
export function wrapCabinetLabel(title,maxCharsPerLine=11){
  const cap=Math.max(4,Math.floor(Number.isFinite(maxCharsPerLine)?maxCharsPerLine:11))
  const fallbackLabel=()=>truncateGraphemes('ARCADE',cap)
  const clean=String(title??'').trim().replace(/\s+/g,' ')
  if(!clean)return [fallbackLabel()]
  const tokens=clean.split(' ').flatMap(w=>splitLongToken(w,cap))
  const lines=[]
  let current=''
  const gLen=s=>splitGraphemes(s).length
  for(let i=0;i<tokens.length;i++){
    const tok=tokens[i]
    if(!current){
      current=truncateGraphemes(tok,cap)
      continue
    }
    const sep=current.endsWith('-')?'':' '
    if(gLen(current)+sep.length+gLen(tok)<=cap){
      current+=sep+tok
    }else if(lines.length<1){
      lines.push(current)
      current=truncateGraphemes(tok,cap)
    }else{
      if(!current.endsWith('…')){
        const chars=splitGraphemes(current)
        lines.push(chars.length<cap?current+'…':chars.slice(0,cap-1).join('')+'…')
      }else{
        lines.push(current)
      }
      return lines
    }
  }
  if(current)lines.push(current)
  return lines.length?lines.slice(0,2):[fallbackLabel()]
}

const RACING_HINT_RE=/(?:^|[\s_-])(rac(?:ing|er|e)|rally|drift|kart|sled|grand-prix|circuit|slalom|speedway)(?:$|[\s_-])/i
const SHOOTER_HINT_RE=/(?:^|[\s_-])(shoot(?:er|em)?|invader|asteroid|missile|tank|twinstick|laser|turret|bullet|galaga|defender)(?:$|[\s_-])/i
const CLI_HINT_RE=/(?:^|[\s_-])(cli|term(?:inal)?|telnet|ssh|shell|regex|glob|diff|patch|log|trace|hash|checksum|base-encoding|url-encoding|cidr|subnet|baud|semver|env-config|http-request|http-status|git|awk|sed)(?:$|[\s_-])/i
const FORM_HINT_RE=/(?:^|[\s_-])(calc(?:ulator)?|ratio|brew|split|estimator|planner|converter|convert|budget|amortizer|tax|sizing|metrics|scaler|gpa|paycheck|mortgage|rent|savings|loan|recipe|paint|tile|lumber|fence|stair|roof|mitre|pwm|resistor|capacitor|wire|voltage|ev-charging|pool-chemistry|compost|seed|yarn|form|survey|quiz|checklist|notes)(?:$|[\s_-])/i

export function resolveCabinetMotif(game){
  const base=genreScreenMotif(resolvePrimaryGenre(game))
  const text=[game?.primaryGenre,...(Array.isArray(game?.genres)?game.genres:[]),game?.id,game?.title]
    .filter(v=>typeof v==='string'&&v).join(' ')
  if(base==='arcade'){
    if(RACING_HINT_RE.test(text))return 'racing'
    if(SHOOTER_HINT_RE.test(text))return 'shooter'
  }
  if(base==='utility'){
    if(game?.surface==='text'&&!FORM_HINT_RE.test(text))return 'cli'
    if(CLI_HINT_RE.test(text))return 'cli'
    if(game?.surface==='semantic'||FORM_HINT_RE.test(text))return 'form'
  }
  if(base==='programming'&&CLI_HINT_RE.test(text))return 'cli'
  return base
}

// Exported pure miniature CRT attract-screen renderer for all cabinet genres & tool classes.
export function drawGenreScreen(c,motif,r,color,accent,t=0,n=0){
  switch(motif){
    case 'roguelike': {
      r(2,2,16,12,slate);r(4,4,12,8,'#151026')
      r(22,12,16,15,slate);r(24,14,12,11,'#151026')
      r(16,6,8,3,'#151026');r(18,9,4,6,'#151026')
      const step=(t>>1)%4
      r(7+step,6,3,3,ivory)
      r(28,17,4,4,accent);r(31,15,2,2,'#ffe883')
      r(25,21,3,3,color)
      break
    }
    case 'board': {
      for(let row=0;row<4;row++)for(let col=0;col<6;col++){
        r(4+col*5,4+row*5,5,5,(row+col)%2?slate:'#1f253f')
      }
      r(5+((t>>2)%3)*5,5,3,3,ivory)
      r(20,10,3,3,color)
      r(10,15,3,3,accent)
      r(25,20,3,3,color)
      break
    }
    case 'card': {
      const lift=Math.round(Math.sin(t/5)*1.5)
      r(3,7,11,16,ink);r(4,8,9,14,ivory);r(7,13,3,4,'#ff697d')
      r(14,4+lift,12,18,ink);r(15,5+lift,10,16,ivory);r(18,11+lift,4,5,color)
      r(26,8,11,16,ink);r(27,9,9,14,ivory);r(30,14,3,4,accent)
      r(6,10,2,2,'#ff697d');r(33,19,2,2,ink)
      break
    }
    case 'dice': {
      r(4,5,13,13,ivory);r(18,11,13,13,ivory)
      const pip=(x,y)=>r(x,y,2,2,ink)
      pip(6,7);pip(13,14);pip(9,10)
      pip(20,13);pip(27,13);pip(20,20);pip(27,20)
      if(t%2===0)pip(23,16)
      r(33,3,3,3,accent)
      break
    }
    case 'puzzle': {
      r(3,21,8,5,color);r(11,21,8,5,accent);r(19,21,8,5,color)
      r(7,16,8,5,ivory);r(23,16,8,5,accent)
      const fy=3+(t%12)
      r(15,fy,4,4,color);r(19,fy,4,4,color);r(15,fy+4,4,4,accent)
      r(30,5,7,19,slate);r(32,7,3,3,ivory);r(32,12,3,3,accent)
      break
    }
    case 'racing': {
      // Horizon + perspective asphalt corridor + checkered finish + player car.
      r(0,0,40,8,'#1c2342');r(0,6,40,2,accent)
      r(0,8,40,21,'#1e2e24')
      for(let row=0;row<21;row++){
        const half=4+Math.floor(row*0.65)
        const sway=Math.round(Math.sin((t+row)/6)*1.5)
        r(20-half+sway,8+row,half*2,1,'#2c3040')
        if(row%3===0)r(20-half+sway,8+row,2,1,row%6===0?'#ff697d':ivory)
        if(row%3===0)r(20+half+sway-2,8+row,2,1,row%6===0?'#ff697d':ivory)
        if((row+Math.floor(t/2))%5<2)r(19+sway,8+row,2,1,ivory)
      }
      r(17,22,6,5,color);r(18,21,4,2,ivory);r(16,23,1,3,ink);r(23,23,1,3,ink)
      break
    }
    case 'shooter': {
      // Starfield, alien formation, shield bunkers, laser bolt, player ship.
      for(let s=0;s<6;s++)r((s*11+n)%38,(s*7)%10,1,1,'#fff4d388')
      const ox=Math.round(Math.sin(t/4)*2)
      for(let col=0;col<4;col++){
        r(5+col*8+ox,3,5,3,accent)
        r(7+col*8+ox,8,5,3,color)
      }
      for(let b=0;b<3;b++)r(5+b*12,18,7,3,'#58e09e')
      const ly=14-(t%10)
      r(19,ly,2,3,'#ffe883')
      r(16,24,8,3,ivory);r(19,22,2,2,ivory)
      break
    }
    case 'simulation': {
      // Top-down ecosystem/cellular grid (avoids generic bar-chart lookalike).
      r(1,1,38,27,'#17292a')
      for(let row=0;row<4;row++)for(let col=0;col<6;col++){
        const v=(row*5+col*3+n+Math.floor(t/6))%5
        const tile=v===0?color:v===1?accent:v===2?'#366858':'#1f3e3b'
        r(3+col*6,3+row*6,5,5,tile)
      }
      r(11+(t%18),9,3,3,ivory)
      break
    }
    case 'cli': {
      // Crisp phosphor CRT terminal with >_ prompt, output lines, and blinking cursor.
      r(0,0,40,29,'#09140e')
      r(0,0,40,4,'#193326');r(2,1,3,2,'#6ef7a2');r(7,1,12,2,'#a4e9c7')
      r(3,7,2,2,'#6ef7a2');r(6,9,2,2,'#6ef7a2');r(3,11,2,2,'#6ef7a2');r(9,11,16,2,'#ffd66e')
      r(3,15,24,2,'#6ef7a2');r(3,19,18,2,'#a4e9c7')
      r(3,23,2,2,'#6ef7a2')
      if((t>>1)%2===0)r(7,23,4,3,'#6ef7a2')
      break
    }
    case 'form':
    case 'utility': {
      // Clean miniature form/tool card (header, labeled input fields, toggle & action pill).
      r(2,2,36,25,'#23293c')
      r(2,2,36,5,color);r(4,4,14,2,ink)
      r(5,9,10,2,ivory);r(5,12,30,4,'#eef2ff');r(7,13,12,2,'#3a4562')
      r(5,18,9,2,ivory);r(5,21,19,4,'#eef2ff');r(7,22,8,2,color)
      r(26,21,9,4,accent);r(28,22,5,2,ink)
      break
    }
    case 'programming': {
      r(0,0,40,5,slate);r(2,2,3,2,accent);r(7,2,3,2,color)
      r(3,8,6,2,accent);r(11,8,14,2,color)
      r(6,13,18,2,ivory)
      r(6,18,10,2,color);r(18,18,12,2,accent)
      if((t>>1)%2===0)r(3,23,4,3,ivory)
      break
    }
    case 'mmorpg': {
      r(2,3,36,23,'#1b2e3b')
      r(5,7,12,8,'#3a6b4f');r(22,12,13,9,'#3a6b4f')
      r(16,10,8,3,'#c8a96a')
      r(9,10,3,3,ivory);r(27,15,3,3,accent);r(19,10,2,2,color)
      r(2,24,36,3,ink);r(4,25,20,1,color)
      break
    }
    case 'social': {
      r(3,4,21,8,color);r(6,12,4,2,color);r(6,7,14,2,ink)
      r(15,15,22,8,accent);r(29,23,4,2,accent);r(18,18,15,2,ink)
      r(5,20,3,3,ivory)
      break
    }
    case 'music': {
      for(let j=0;j<9;j++){
        const height=Math.round(11+9*Math.sin((t+j*3)/4))
        r(3+j*4,26-height,3,height,j%2?color:accent)
        r(3+j*4,23-height,3,1,ivory)
      }
      break
    }
    case 'platform': {
      for(let layer=0;layer<3;layer++){
        const y=4+layer*8
        r(5,y,30,6,slate)
        r(7,y+2,4,2,layer===1?accent:color)
        r(13,y+2,16,2,ink)
        r(31,y+2,2,2,ivory)
      }
      r(19,10,2,2,color);r(19,18,2,2,accent)
      break
    }
    default: {
      // arcade
      for(let j=0;j<15;j++){
        const x=2+(j%5)*8,y=Math.floor(j/5)*5+2
        if((j+Math.floor(t/6))%7)r(x,y,6,3,j%2?color:accent)
      }
      r(14+Math.round(Math.sin(t/4)*11),25,13,2,ivory)
      dot(c,Math.abs((t*2)%68-34),Math.abs(t%28-14)+9,ivory)
      break
    }
  }
}
function glint(c,x,y,color) {
  box(c,x-2,y,6,2,color)
  box(c,x,y-2,2,6,color)
}

// Use the isolated face transform from the same immutable edition-2/3 generator
// as the profile editor. No player-supplied markup reaches the SVG parser.
function faceImage(profiles,id,variant,hue,palette,view='front',predecoded=undefined) {
  const traits=predecoded!==undefined?predecoded:(profiles.decodePortrait(variant)??profiles.portraitFor(id))
  if(view==='back'&&typeof profiles.portraitBackSVG!=='function') return null
  const source=view==='back'
    ? profiles.portraitBackSVG(id,traits,hue,palette)
    : profiles.portraitSVG(id,traits,hue,palette)
  const svg=new DOMParser().parseFromString(source,'image/svg+xml').documentElement
  const face=svg.querySelector('.id-portrait-effect')?.previousElementSibling
  if(face?.localName!=='g' || !face.hasAttribute('transform')) return null
  svg.replaceChildren(face)
  svg.setAttribute('width','96')
  svg.setAttribute('height','96')
  // The caller attaches load and error handlers before it sets `src`, so a
  // synchronous decode or failure cannot slip past them.
  return {img:new Image(),src:'data:image/svg+xml;charset=utf-8,'+encodeURIComponent(new XMLSerializer().serializeToString(svg))}
}

function fallback(c,n,primary,trim,t,outline=ink) {
  const ears=n%4, fur=['#f0a35b','#e79485','#d6ecfc','#cc8a6c','#9ae4c9',primary][(n>>>5)%6]
  const blink=t%3600<105
  for(const side of [-1,1]) {
    c.save()
    c.scale(side,1)
    if(ears===0) {
      box(c,4,-47,7,13,outline)
      box(c,6,-45,3,12,fur)
      box(c,6,-42,2,7,'#fa8e94')
    } else if(ears===1) {
      box(c,4,-42,9,8,outline)
      box(c,6,-44,5,12,outline)
      box(c,6,-41,5,7,fur)
      box(c,7,-40,3,5,'#ff8497')
    } else if(ears===2) {
      box(c,7,-42,5,9,outline)
      box(c,5,-40,6,8,outline)
      box(c,7,-39,3,6,fur)
    } else {
      box(c,7,-36,8,8,outline)
      box(c,8,-34,5,4,trim)
    }
    c.restore()
  }
  box(c,-10,-40,20,19,outline)
  box(c,-13,-36,26,12,outline)
  box(c,-7,-42,14,23,outline)
  box(c,-8,-38,16,15,fur)
  box(c,-11,-35,22,10,fur)
  box(c,-6,-40,12,18,fur)
  box(c,-8,-27,16,3,ivory)
  box(c,-6,-25,12,4,ivory)
  for(const x of [-6,4]) {
    box(c,x,blink?-29:-32,3,blink?1:5,outline)
    if(!blink) box(c,x,-32,1,2,ivory)
    box(c,x-1,-27,4,2,'#ff917e')
  }
  box(c,-1,-27,4,2,outline)
  dot(c,0,-25,outline)
  if(n%3===0) {
    box(c,-11,-39,23,3,primary)
    box(c,-7,-43,15,4,primary)
    box(c,1,-45,5,3,trim)
    box(c,5,-38,10,2,outline)
  } else if(n%3===1) {
    box(c,-1,-46,2,6,outline)
    box(c,0,-47,6,3,'#89dd99')
    box(c,-6,-44,5,3,'#60be85')
  } else glint(c,-9,-37,trim)
}

// Resolve before painter sorting and labels. Never use coordinates sent by
// another visitor as a draw position without matching the actual furniture.
export function seatedActor(p,objects){
  if(p.emote!=='sit'||p.ride)return p
  const chair=chairAt(p,objects,p.seat)
  if(!chair)return {...p,emote:''}
  const facing=chair.facing||p.seat?.facing
  return {
    ...p,
    x:chair.x,
    y:chair.y,
    moving:false,
    jump:0,
    ...(facing?{seat:{...(p.seat||{x:chair.x,y:chair.y}),x:chair.x,y:chair.y,facing}}:{}),
  }
}

// The cushion top ends at local y=3 and its front face extends to y=17.
// Place the hips on it, knees over the edge and feet below the cushion.
function foldedLegs(c,trim,inkTone){
  box(c,-11,-11,22,13,inkTone)
  for(const side of [-1,1]){
    c.save()
    c.scale(side,1)
    // Foreshorten the thigh toward the viewer. The near edge catches light.
    box(c,1,-9,14,12,inkTone)
    box(c,5,-7,8,9,slate)
    box(c,7,-4,10,13,inkTone)
    box(c,9,-2,6,9,slate)
    box(c,8,-3,7,4,'#998ba8')
    box(c,9,6,11,8,inkTone)
    box(c,11,7,6,4,trim)
    box(c,14,8,4,3,ivory)
    box(c,10,12,9,1,slate)
    c.restore()
  }
}

function backLegs(c,trim,inkTone){
  box(c,-10,-9,20,10,inkTone)
  for(const side of [-1,1]){
    c.save()
    c.scale(side,1)
    box(c,2,-2,8,10,inkTone)
    box(c,4,0,4,6,slate)
    box(c,3,6,7,5,inkTone)
    box(c,4,7,5,2,trim)
    c.restore()
  }
}

function sideLegs(c,trim,inkTone){
  box(c,-8,-10,19,12,inkTone)
  box(c,-4,-8,14,8,slate)
  box(c,4,-3,10,12,inkTone)
  box(c,6,-1,6,8,slate)
  box(c,5,-2,6,3,'#998ba8')
  box(c,5,6,12,7,inkTone)
  box(c,7,7,7,4,trim)
  box(c,11,8,4,3,ivory)
}

function backHead(c,n,primary,trim,outline=ink){
  const ears=n%4, fur=['#f0a35b','#e79485','#d6ecfc','#cc8a6c','#9ae4c9',primary][(n>>>5)%6]
  for(const side of [-1,1]) {
    c.save()
    c.scale(side,1)
    if(ears===0) {
      box(c,4,-47,7,13,outline)
      box(c,6,-45,3,12,fur)
    } else if(ears===1) {
      box(c,4,-42,9,8,outline)
      box(c,6,-44,5,12,outline)
      box(c,6,-41,5,7,fur)
    } else if(ears===2) {
      box(c,7,-42,5,9,outline)
      box(c,5,-40,6,8,outline)
      box(c,7,-39,3,6,fur)
    } else {
      box(c,7,-36,8,8,outline)
      box(c,8,-34,5,4,trim)
    }
    c.restore()
  }
  box(c,-10,-40,20,19,outline)
  box(c,-13,-36,26,12,outline)
  box(c,-7,-42,14,23,outline)
  box(c,-8,-38,16,15,fur)
  box(c,-11,-35,22,10,fur)
  box(c,-6,-40,12,18,fur)
  box(c,-8,-23,16,2,'#12163544')
  if(n%3===0) {
    box(c,-11,-39,23,4,primary)
    box(c,-7,-43,15,5,primary)
    box(c,-5,-41,10,2,trim)
  } else if(n%3===1) {
    box(c,-1,-46,2,6,outline)
    box(c,0,-47,6,3,'#89dd99')
    box(c,-6,-44,5,3,'#60be85')
  }
}

export function art(api,onReady) {
  const skinState=()=>{
    const skin=api?.skin
    const neon=skin?.neon?.length?skin.neon:defaultNeon
    const overrides=skin?.overrides&&typeof skin.overrides==='object'?skin.overrides:{}
    return {
      neon,
      overrides,
      coatOverride:typeof overrides.coat==='string'&&overrides.coat?overrides.coat:null,
      trimOverride:typeof overrides.trim==='string'&&overrides.trim?overrides.trim:null,
      skinTint:typeof overrides.skinTint==='string'&&overrides.skinTint?overrides.skinTint:null,
      inkTone:typeof overrides.ink==='string'&&overrides.ink?overrides.ink:ink,
    }
  }
  const media=globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')
  const reduced=()=>!!(api.stage?.()?.still||media?.matches)
  const portraits=new Map(),motion=poseClock()
  // One synchronous render is one frame: the epoch moves on in the next
  // microtask after the first portrait of a frame is drawn.
  let frame=0,frameOpen=false
  const currentFrame=()=>{
    if(!frameOpen){
      frameOpen=true
      nextTurn(()=>{frameOpen=false;frame++})
    }
    return frame
  }
  const remember=(key,sprite,now)=>{
    sprite.frame=now
    if(portraits.has(key)) portraits.delete(key)
    else while(portraits.size>=PORTRAIT_CACHE_HARD || (portraits.size>=PORTRAIT_CACHE_SOFT && portraits.values().next().value.frame<now-1)) {
      portraits.delete(portraits.keys().next().value)
    }
    portraits.set(key,sprite)
  }
  let profiles=api.profiles
  if(!profiles && typeof document!=='undefined') {
    import('../community/portraits.mjs').then(module=>{profiles=module}).catch(()=>{})
  }
  function avatar(c,p) {
    const {neon,coatOverride,trimOverride,skinTint,inkTone}=skinState()
    const id=p.id||p.name||'guest', variant=typeof p.avatar==='string'?p.avatar:''
    // JSON keeps fields apart even when an id or variant contains a `|`.
    const key=JSON.stringify([id,variant,p.hue??null,p.palette??null,p.color??null])
    const now=Date.now(),drawn=currentFrame()
    let sprite=portraits.get(key)
    // A clock that jumped backwards must not postpone the retry indefinitely.
    const shouldRetry=sprite && !sprite.ready && profiles && (now>=sprite.nextRetryAt || sprite.nextRetryAt-now>RETRY_DELAY_MS)
    if(sprite && !shouldRetry) remember(key,sprite,drawn)
    if(!sprite || shouldRetry) {
      const n=sprite?.n??seed(id)
      const retries=sprite?.retries??0
      let head=null,headBack=null,failed=false,source='',backSource=''
      if(profiles && (!variant || variant.startsWith('p2:') || variant.startsWith('p3:'))) {
        try {
          const decodedTraits=profiles.decodePortrait(variant)??profiles.portraitFor(id)
          const face=faceImage(profiles,id,variant,p.hue,p.palette,'front',decodedTraits)
          if(face) { head=face.img; source=face.src } else failed=true
          try {
            const back=faceImage(profiles,id,variant,p.hue,p.palette,'back',decodedTraits)
            if(back) { headBack=back.img; backSource=back.src }
          } catch {}
        } catch { failed=true }
      }
      const primary=p.color||coatOverride||neon[n%neon.length],trim=trimOverride||neon[(n>>>8)%neon.length]
      const nextRetries=failed?retries+1:retries
      const ready=!!head || (!failed && !!profiles) || nextRetries>=5
      sprite={head,headBack,n,primary,trim,ready,retries:nextRetries,nextRetryAt:failed?now+RETRY_DELAY_MS:0}
      remember(key,sprite,drawn)
      if(head && typeof head==='object' && ('onerror' in head || 'onload' in head)) {
        const ref=sprite
        let settled=false
        const fail=()=>{
          if(settled || ref.head!==head || portraits.get(key)!==ref) return
          settled=true
          ref.head=null
          ref.retries+=1
          ref.ready=ref.retries>=5
          ref.nextRetryAt=Date.now()+RETRY_DELAY_MS
        }
        if('onerror' in head) head.onerror=fail
        if('onload' in head) head.onload=()=>{
          if(settled || ref.head!==head || portraits.get(key)!==ref) return
          // A load that left no decoded pixels is a failure, not a ready face.
          if(('complete' in head && !head.complete) || ('naturalWidth' in head && !head.naturalWidth)) return fail()
          settled=true
          if(typeof onReady==='function') onReady()
          else if(typeof api?.wake==='function') api.wake()
        }
      }
      if(headBack && typeof headBack==='object' && ('onerror' in headBack || 'onload' in headBack)) {
        const ref=sprite
        let backSettled=false
        const failBack=()=>{
          if(backSettled || ref.headBack!==headBack || portraits.get(key)!==ref) return
          backSettled=true
          ref.headBack=null
        }
        if('onerror' in headBack) headBack.onerror=failBack
        if('onload' in headBack) headBack.onload=()=>{
          if(backSettled || ref.headBack!==headBack || portraits.get(key)!==ref) return
          if(('complete' in headBack && !headBack.complete) || ('naturalWidth' in headBack && !headBack.naturalWidth)) return failBack()
          backSettled=true
          if(typeof onReady==='function') onReady()
          else if(typeof api?.wake==='function') api.wake()
        }
      }
      if(head && source) head.src=source
      if(headBack && backSource) headBack.src=backSource
    }
    const {head,headBack,n}=sprite
    const syncState=p.syncState??'live', isStale=syncState!=='live'
    const primary=isStale?'#7f828d':(p.color||coatOverride||neon[n%neon.length])
    const trim=isStale?'#b2b5be':(trimOverride||neon[(n>>>8)%neon.length])
    const online=typeof api.online==='function'?api.online():true
    const still=reduced() || (p.id!==api.player?.id && (!online || isStale))
    const ms=still?1200:now+n%1321
    const pose=motion(id,p.emote,now,still)
    const dance=p.emote==='dance'||p.emote==='dance_rave'
    const oneArm=p.emote==='tip_hat'||p.emote==='wave'
    const seat=p.emote==='sit',fall=p.emote==='fall'
    const seatFacing=seat&&['n','s','e','w'].includes(p.seat?.facing)?p.seat.facing:'s'
    const seatBack=seat&&seatFacing==='n'
    const seatSide=seat&&(seatFacing==='e'||seatFacing==='w')
    const showBack=seatBack||(!seat&&!fall&&p.facing==='n')
    const jump=seat?0:Math.max(0,p.jump||0),buzz=p.drunk||0
    const beat=pose?.waveSin??Math.sin(ms/124)
    const walking=p.moving&&!seat&&!fall&&!jump&&!dance
    const stride=Number.isFinite(p.stride)?Math.sin(2*Math.PI*p.stride):Math.sin(ms/86)
    // Reduced motion removes decorative bob/tilt, never locomotion itself:
    // a gliding avatar with frozen legs reads as broken walking (#37162).
    const swing=walking?stride*(still?.45:1):still?0:dance?beat:0
    const bounce=still?0:Math.round(walking?Math.abs(stride)*4:pose?.bobPx??Math.sin(ms/382)*.7)
    const s=scaleFor(p)
    c.save()
    if(isStale) {
      let filtered=false
      try {
        if(typeof c?.filter==='string') { c.filter='grayscale(1)'; filtered=true }
      } catch { filtered=false }
      if(!filtered) c.globalAlpha=(typeof c.globalAlpha==='number'?c.globalAlpha:1)*.78
    }
    c.translate(Math.round(p.x),Math.round(p.y))
    c.fillStyle='#100e205e'
    c.beginPath()
    c.ellipse(0,seat?-7*s:0,(fall?22:seat?18:13)*s,5*s,0,0,Math.PI*2)
    c.fill()
    const faceSign=seatSide?(seatFacing==='w'?-1:1):showBack?1:(p.face===-1?-1:1)
    c.scale(faceSign*s,s)
    if(seat){
      if(seatBack)backLegs(c,trim,inkTone)
      else if(seatSide)sideLegs(c,trim,inkTone)
      else foldedLegs(c,trim,inkTone)
    }
    c.translate(0,seat?3:p.emote==='sleep'?-8:-Math.round(jump))
    if(fall) {c.translate(-19,-3);c.rotate(Math.PI*.46)}
    else if(!still)c.rotate((pose?.tiltRad??0)+buzz*.19*Math.sin(ms/250))
    if(!seat)for(const side of [-1,1]) {
      const x=side*5-4+Math.round(swing*side*(walking?5:3))
      const y=p.emote==='sleep'?0:jump?(side===1?-6:-3):Math.round((walking?-7:-4)*Math.max(0,side*swing))
      box(c,x,-11+y,8,11,inkTone)
      box(c,x+2,-9+y,4,6,slate)
      box(c,x,-5+y,10,5,inkTone)
      box(c,x+2,-5+y,6,3,trim)
      box(c,x+5,-4+y,3,2,ivory)
    }
    if(!seat)c.translate(0,-bounce)
    // Reversible coat, contrasting cuffs, double-stitched hem, ID pin.
    if(seatSide){
      box(c,-8,-22,16,16,inkTone)
      box(c,-6,-21,12,13,primary)
      box(c,-6,-12,12,4,'#12163566')
      box(c,-6,-18,12,2,trim)
    } else {
      box(c,-10,-22,20,16,inkTone)
      box(c,-8,-21,16,13,primary)
      box(c,-8,-12,16,4,'#12163566')
      box(c,-8,-18,16,2,trim)
    }
    if(showBack){
      box(c,-1,-19,2,11,'#12163555')
    } else if(!seatSide){
      if(n%3===1) box(c,-2,-18,4,9,ivory)
      else if(n%3===2) {
        box(c,-6,-17,3,6,slate)
        box(c,4,-17,3,6,slate)
        box(c,-6,-13,13,5,slate)
      } else box(c,1,-16,2,8,inkTone)
      if(!stitch(c,primary))dot(c,4,-15,ivory)
    }
    for(const side of (seatSide?[1]:[-1,1])) {
      c.save()
      c.translate(seatSide?1:side*9,-18)
      if(seat){
        if(seatSide){
          box(c,-3,-1,8,10,inkTone)
          box(c,-1,1,4,6,primary)
          box(c,1,6,11,7,inkTone)
          box(c,2,7,4,5,trim)
          box(c,6,8,4,4,ivory)
        } else if(seatBack){
          c.scale(side,1)
          box(c,-3,-1,7,12,inkTone)
          box(c,-1,1,3,8,primary)
          box(c,-1,8,4,4,trim)
        } else {
          // Sleeves relax by the sides and both hands rest on the lap.
          c.scale(side,1)
          box(c,-2,-1,8,13,inkTone)
          box(c,0,1,4,8,primary)
          box(c,-7,7,12,8,inkTone)
          box(c,-1,8,4,5,trim)
          box(c,-5,9,4,4,ivory)
        }
        c.restore()
        continue
      }
      const angle=jump>9?2.42+.48*beat*side:pose&&(!oneArm||side===1)
        ?pose.armAngle+(dance?side*.34*pose.armSwing:0):.14+swing*(walking?.80:.46)*side
      c.rotate(-side*angle)
      box(c,-4,-1,8,12,inkTone)
      box(c,-2,0,4,6,primary)
      box(c,-3,4,6,2,trim)
      box(c,-2,6,4,3,ivory)
      c.restore()
    }
    c.translate(seatSide?2:1,-1)
    if(showBack) {
      if(headBack?.complete && headBack.naturalWidth) {
        c.imageSmoothingEnabled=true
        c.drawImage(headBack,-20,-49,40,40)
      } else backHead(c,n,primary,trim,inkTone)
    } else if(head?.complete && head.naturalWidth) {
      c.imageSmoothingEnabled=true
      c.drawImage(head,-20,-49,40,40)
    } else fallback(c,n,primary,trim,ms,inkTone)
    if(skinTint) {
      c.save()
      c.beginPath()
      c.ellipse(0,-30,10,10,0,0,Math.PI*2)
      c.globalAlpha=.18
      if(typeof c.clip==='function') {
        c.clip()
        box(c,-10,-40,20,20,skinTint)
      } else {
        c.fillStyle=skinTint
        c.fill()
      }
      c.restore()
    }
    if(!showBack&&buzz>.03) {
      box(c,-9,-25,5,2,'#ff6e78')
      box(c,5,-25,5,2,'#ff6e78')
      if(buzz>.45) glint(c,14,-40+Math.round(beat*3),'#ffe883')
    }
    if(dance||oneArm||p.emote==='cheer')glint(c,18,-34+Math.round(beat*4),pose?.badge?.color??trim)
    if(p.emote==='dance_rave'||p.emote==='cheer')glint(c,-20,-38-Math.round(beat*4),trim)
    if(p.emote==='sleep'){
      for(const [x,y] of [[13,-36],[19,-43]]){
        const h=y+Math.round(beat*2)
        box(c,x,h,5,1,ivory);box(c,x+2,h+1,2,2,ivory);box(c,x,h+3,5,1,ivory)
      }
    }
    c.restore()
    if(fall) {
      c.save()
      c.translate(Math.round(p.x),Math.round(p.y))
      c.scale(s,s)
      const hx=faceSign*22,hy=-22
      const spin=still?0:ms/170
      if(typeof c.stroke==='function'){
        c.strokeStyle='#ffe883aa'
        c.lineWidth=1.5
        c.beginPath()
        c.arc(hx,hy,11,Math.PI*1.05,Math.PI*1.95)
        c.stroke()
      }
      for(let i=0;i<3;i++){
        const a=spin+i*(Math.PI*2/3)
        glint(c,Math.round(hx+Math.cos(a)*11),Math.round(hy+Math.sin(a)*5),'#ffe883')
      }
      c.restore()
    }
  }

  const wakeReady=()=>{
    if(typeof onReady==='function') onReady()
    else if(typeof api?.wake==='function') api.wake()
  }
  const mediaLoader=createCabinetMediaLoader({wake:wakeReady,reduced})
  const {cabinetImage,drawCabinetScreen}=mediaLoader
  let active=new Set(), checked=-Infinity
  function cabinet(c,o) {
    const game=o.game||{}, title=game.title||o.label||'Arcade'
    const id=game.id||title,n=seed(id),now=Date.now()
    if(now-checked>150 || now<checked) {
      checked=now
      active=new Set([api.player,...(api.online()?api.people():[])].map(p=>p?.game?.id??p?.game).filter(Boolean))
    }
    const live=active.has(id)
    const t=reduced()?0:Math.floor(now/110)+n%36
    const {neon}=skinState()
    const familyAccent=o.familyAccent||(game.vmFamily||game.origin==='web'?getFamilyAccentColor(game):null)
    const color=familyAccent||neon[n%neon.length], accent=neon[((n>>>12)+1)%neon.length]
    const back=o.facing==='north'
    c.save()
    c.translate(o.x,o.y)
    const r=(x,y,w,h,k)=>box(c,x,y,w,h,k)
    // Cabinet toe, molded shell, side rails and a high-contrast 2-line illuminated marquee plate.
    const light=c.createRadialGradient(0,-28,2,0,-28,live?72:51)
    light.addColorStop(0,color)
    light.addColorStop(1,'transparent')
    c.globalAlpha=live ? .43 : .21
    r(-72,-100,144,144,light)
    c.globalAlpha=1
    r(-29,12,66,18,'#0e0a1e92')
    r(-28,-59,56,83,ink)
    r(-25,-57,50,76,slate)
    r(-25,-51,50,70,'#302740')
    for(const x of [-31,24]) {
      r(x,-61,7,72,ink)
      r(x+2,-57,3,61,color)
      r(x+2,3,3,6,accent)
    }
    r(-33,-77,66,26,ink)
    r(-30,-74,60,19,color)
    r(-30,-74,60,2,ivory)
    r(-30,-55,60,2,accent)
    // Inner cream marquee glass keeps dark title text crisp even under dark neon skins.
    r(-29,-72,58,16,'#fff6e3')
    c.textAlign='center'
    c.textBaseline='middle'
    c.fillStyle=ink
    const marqueeLines=wrapCabinetLabel(String(title).toUpperCase(),11)
    if(marqueeLines.length===1){
      c.font='bold 9px monospace'
      c.fillText(marqueeLines[0],0,-64,55)
    }else{
      c.font='bold 8px monospace'
      c.fillText(marqueeLines[0],0,-68,55)
      c.fillText(marqueeLines[1],0,-59,55)
    }
    r(-23,-51,46,35,ink)
    r(-20,-48,40,29,'#111934')
    c.save()
    c.translate(-20,-48)
    c.beginPath()
    c.rect(0,0,40,29)
    c.clip()
    if(!drawCabinetScreen(c,game,40,29,{desiredPx:o?.desiredPx})){
      for(let j=0;j<12;j++) r((j*13+n)%40,(j*19+Math.floor(t/2))%29,1,1,'#efe3ff98')
      // Attract screens are original geometric miniatures, independent of the launched game.
      if(id==='lanterns')lanternScreen(c,t)
      else drawGenreScreen(c,resolveCabinetMotif(game),r,color,accent,t,n)
    }
    for(let y=1;y<29;y+=3)r(0,y,40,1,'#120c292c')
    r(1,1,19,1,'#ffffff80')
    c.restore()
    if(back) {
      // Rear-facing units repeat the attract feed above their service panel.
      r(-23,-13,46,30,ink)
      r(-20,-10,40,24,'#302944')
      for(let j=0;j<4;j++)r(-14,-7+j*4,28,2,ink)
      dot(c,-17,10,ivory);dot(c,15,10,ivory)
      r(-6,10,12,2,color)
    } else {
      r(-30,-17,60,17,ink)
      r(-27,-15,54,10,slate)
      r(-26,-5,52,3,color)
      r(-17,-13,9,4,ink)
      r(-14,-20,3,9,ivory)
      r(-17,-22,9,6,ink)
      r(-16,-22,7,5,'#ff697d')
      dot(c,-15,-22,ivory)
      for(let j=0;j<3;j++){
        r(2+j*7,-12-j,6,5,ink)
        r(3+j*7,-13-j,4,4,j%2?accent:color)
      }
      r(-9,2,18,14,ink)
      r(-6,5,12,3,'#ff9e60')
      r(-1,9,2,4,ivory)
    }
    if(live) {
      r(-19,-89,38,12,ink)
      r(-15,-85,4,4,'#86f4be')
      c.font='bold 8px monospace'
      c.fillStyle=ivory
      c.fillText('LIVE',3,-83)
    }
    if(o?.hovered||o?.selected||o?.nearest){
      const full=String(title).trim().replace(/\s+/g,' ')
      if(full){
        const pillY=live?-106:-95
        const pillW=Math.min(180,Math.max(66,splitGraphemes(full).length*7+14))
        r(-pillW/2-1,pillY-8,pillW+2,16,color)
        r(-pillW/2,pillY-7,pillW,14,'#181328f2')
        c.font='bold 10px monospace'
        c.fillStyle=ivory
        c.fillText(full,0,pillY,pillW-8)
      }
    }
    c.restore()
  }
  return {avatar,cabinet,cabinetImage,drawCabinetScreen}
}

export function computeCabinetDesiredPx(c,screenW=40,screenH=29,explicitPx=null){
  if(Number.isFinite(explicitPx)&&explicitPx>0)return explicitPx
  const base=Math.max(Number.isFinite(screenW)&&screenW>0?screenW:40,Number.isFinite(screenH)&&screenH>0?screenH:29)
  if(typeof c?.getTransform==='function'){
    try{
      const m=c.getTransform()
      if(m&&Number.isFinite(m.a)&&Number.isFinite(m.b)&&Number.isFinite(m.c)&&Number.isFinite(m.d)){
        const scale=Math.max(Math.hypot(m.a,m.b),Math.hypot(m.c,m.d))
        if(Number.isFinite(scale)&&scale>0)return base*scale
      }
    }catch{}
  }
  return base
}

export function createCabinetMediaLoader({wake,reduced}={}){
  const cabinetImageCache=new Map()
  const activeVideos=new Map()
  const wakeReady=()=>{if(typeof wake==='function')wake()}
  const isReduced=()=>typeof reduced==='function'?Boolean(reduced()):false

  function releaseEntryVideo(entry){
    const video=entry?.video
    if(!video)return
    try{video.pause?.()}catch{}
    try{
      video.onloadeddata=null
      video.oncanplay=null
      video.onerror=null
    }catch{}
    try{
      if(typeof video.querySelectorAll==='function'){
        for(const srcEl of video.querySelectorAll('source')){
          try{srcEl.onerror=null}catch{}
          try{srcEl.remove?.()}catch{}
        }
      }else if(Array.isArray(video.children)){
        for(const child of video.children.slice()){
          if(child?.tagName==='SOURCE'||child?.nodeName==='SOURCE'){
            try{child.onerror=null}catch{}
            try{child.remove?.()}catch{}
          }
        }
      }
    }catch{}
    try{
      if(typeof video.removeAttribute==='function')video.removeAttribute('src')
      else video.src=''
    }catch{}
    try{video.load?.()}catch{}
    entry.video=null
    entry.videoReady=false
    entry.videoStarted=false
  }

  function touchActiveVideo(key,entry){
    if(activeVideos.has(key))activeVideos.delete(key)
    activeVideos.set(key,entry)
  }

  function loadCabinetStep(key,entry,idx){
    if(cabinetImageCache.get(key)!==entry)return
    if(idx>=entry.chain.length){
      entry.index=entry.chain.length
      if(!entry.img){
        entry.url=null
        entry.status='exhausted'
      }
      return
    }
    entry.index=idx
    const url=entry.chain[idx]
    let img
    try{img=new Image()}catch{if(!entry.img){entry.url=null;entry.status='exhausted'}return}
    let settled=false
    if('decoding' in img)img.decoding='async'
    img.onload=()=>{
      if(settled||cabinetImageCache.get(key)!==entry)return
      settled=true
      if(img.complete&&img.naturalWidth>0){
        if(!entry.img||entry.tierRank<=0){
          entry.img=img
          entry.url=url
          entry.tierRank=Math.max(entry.tierRank,1)
        }
        entry.status='ready'
        wakeReady()
      }else{
        loadCabinetStep(key,entry,idx+1)
      }
    }
    img.onerror=()=>{
      if(settled||cabinetImageCache.get(key)!==entry)return
      settled=true
      loadCabinetStep(key,entry,idx+1)
    }
    img.src=url
  }

  function preloadCabinetUpgrade(key,entry,url,rank){
    if(!url||url===entry.chain[0]||entry.upgradeSeen.has(url)||cabinetImageCache.get(key)!==entry)return
    entry.upgradeSeen.add(url)
    let img
    try{img=new Image()}catch{return}
    let settled=false
    if('decoding' in img)img.decoding='async'
    img.onload=()=>{
      if(settled||cabinetImageCache.get(key)!==entry)return
      settled=true
      if(img.complete&&img.naturalWidth>0&&rank>=entry.tierRank){
        entry.img=img
        entry.url=url
        entry.tierRank=rank
        entry.status='ready'
        wakeReady()
      }
    }
    img.src=url
  }

  function preloadDemoFrames(key,entry,frames){
    if(!Array.isArray(frames)||!frames.length||entry.framesStarted)return
    entry.framesStarted=true
    frames.slice(0,8).forEach((url,i)=>{
      let img
      try{img=new Image()}catch{return}
      let settled=false
      if('decoding' in img)img.decoding='async'
      img.onload=()=>{
        if(settled||cabinetImageCache.get(key)!==entry)return
        settled=true
        if(img.complete&&img.naturalWidth>0){
          entry.demoImages[i]={img,url}
          entry.loadedFrames=entry.demoImages.filter(Boolean)
          if(entry.tierRank<4){
            entry.img=img
            entry.url=url
            entry.tierRank=4
            entry.status='ready'
          }
          wakeReady()
        }
      }
      img.src=url
    })
  }

  function preloadDemoVideo(key,entry,videoUrl){
    if(!videoUrl||entry.videoFailed||typeof globalThis.document?.createElement!=='function')return
    if(entry.video){
      touchActiveVideo(key,entry)
      return
    }
    if(entry.videoStarted)return
    while(activeVideos.size>=CABINET_VIDEO_POOL_MAX){
      const oldestKey=activeVideos.keys().next().value
      const oldestEntry=activeVideos.get(oldestKey)
      activeVideos.delete(oldestKey)
      releaseEntryVideo(oldestEntry)
    }
    entry.videoStarted=true
    let video
    try{video=globalThis.document.createElement('video')}catch{entry.videoStarted=false;return}
    if(!video){entry.videoStarted=false;return}
    video.muted=true
    video.loop=true
    video.autoplay=true
    video.playsInline=true
    video.preload='auto'
    video.setAttribute?.('muted','')
    video.setAttribute?.('loop','')
    video.setAttribute?.('autoplay','')
    video.setAttribute?.('playsinline','')
    const onReady=()=>{
      if(cabinetImageCache.get(key)!==entry||entry.video!==video||entry.videoFailed)return
      entry.videoReady=true
      try{video.play?.()?.catch?.(()=>{})}catch{}
      wakeReady()
    }
    const onError=()=>{
      if(cabinetImageCache.get(key)!==entry||entry.video!==video)return
      activeVideos.delete(key)
      entry.videoFailed=true
      releaseEntryVideo(entry)
    }
    video.onloadeddata=onReady
    video.oncanplay=onReady
    video.onerror=onError
    video.src=videoUrl
    entry.video=video
    touchActiveVideo(key,entry)
  }

  function cabinetImage(game,desiredPx=64){
    if(typeof Image!=='function')return null
    const origin=typeof globalThis.location?.origin==='string'&&globalThis.location.origin!=='null'
      ? globalThis.location.origin
      : undefined
    const tiers=resolveCabinetMediaTiers(game,{origin,desiredPx})
    const fallbackChain=resolveCabinetImageChain(game,origin)
    const baseChain=[]
    const pushBase=u=>{if(u&&!baseChain.includes(u))baseChain.push(u)}
    if(tiers.thumb32)pushBase(tiers.thumb32)
    // First-frame fallback before cabinet icon / genre placeholder.
    if(tiers.screenshot)pushBase(tiers.screenshot)
    if(tiers.demoFrames.length)pushBase(tiers.demoFrames[0])
    for(const u of fallbackChain)pushBase(u)
    if(!baseChain.length)return null
    const key=[baseChain.join('\n'),tiers.mid64||'',tiers.hi128||'',tiers.demoGif||'',tiers.demoMp4||'',tiers.demoFrames.join(',')].join('|')
    let entry=cabinetImageCache.get(key)
    if(!entry){
      entry={
        chain:baseChain,
        index:0,
        img:null,
        url:null,
        tierRank:0,
        status:'loading',
        upgradeSeen:new Set(),
        framesStarted:false,
        demoImages:[],
        loadedFrames:[],
        videoStarted:false,
        videoReady:false,
        videoFailed:false,
        video:null,
      }
      if(cabinetImageCache.size>=CABINET_IMAGE_CACHE_MAX){
        const evictedKey=cabinetImageCache.keys().next().value
        const evictedEntry=cabinetImageCache.get(evictedKey)
        cabinetImageCache.delete(evictedKey)
        if(activeVideos.has(evictedKey)){
          activeVideos.delete(evictedKey)
          releaseEntryVideo(evictedEntry)
        }
      }
      cabinetImageCache.set(key,entry)
      loadCabinetStep(key,entry,0)
    }
    const px=Number.isFinite(desiredPx)&&desiredPx>0?desiredPx:64
    // Scale-aware progressive resolution upgrade: 32 -> 64 -> 128 -> 256 -> animated demo
    if(px>32&&tiers.mid64)preloadCabinetUpgrade(key,entry,tiers.mid64,2)
    if(px>64&&tiers.hi128)preloadCabinetUpgrade(key,entry,tiers.hi128,3)
    if(px>128&&tiers.hi256)preloadCabinetUpgrade(key,entry,tiers.hi256,3.5)
    if(!isReduced()&&tiers.demoGif)preloadCabinetUpgrade(key,entry,tiers.demoGif,5)
    if(!isReduced()&&tiers.demoFrames.length)preloadDemoFrames(key,entry,tiers.demoFrames)
    if(!isReduced()&&tiers.demoMp4)preloadDemoVideo(key,entry,tiers.demoMp4)

    if(!isReduced()&&entry.video&&entry.videoReady&&!entry.videoFailed&&(entry.video.readyState??2)>=2&&(entry.video.videoWidth||0)>0){
      touchActiveVideo(key,entry)
      return {
        img:entry.video,
        url:tiers.demoMp4,
        width:entry.video.videoWidth,
        height:entry.video.videoHeight||29,
        isVideo:true,
      }
    }
    if(!isReduced()&&entry.loadedFrames.length>1){
      const frameIdx=Math.floor(Date.now()/650)%entry.loadedFrames.length
      const f=entry.loadedFrames[frameIdx]
      if(f?.img?.complete&&f.img.naturalWidth>0){
        return {img:f.img,url:f.url,width:f.img.naturalWidth,height:f.img.naturalHeight||29}
      }
    }
    if(entry.status==='exhausted')return null
    return entry.img?.complete&&entry.img.naturalWidth>0&&entry.url
      ? {img:entry.img,url:entry.url,width:entry.img.naturalWidth,height:entry.img.naturalHeight||29}
      : null
  }

  function drawCabinetScreen(c,game,w=40,h=29,opts={}){
    const desiredPx=computeCabinetDesiredPx(c,w,h,opts?.desiredPx)
    const resolved=cabinetImage(game,desiredPx)
    if(!resolved)return false
    const srcW=resolved.width??resolved.img?.naturalWidth??0
    const srcH=resolved.height??resolved.img?.naturalHeight??h
    const rect=cabinetScreenSourceRect(resolved.url,srcW,srcH,w,h)
    if(!rect)return false
    c.imageSmoothingEnabled=true
    c.drawImage(resolved.img,rect.sx,rect.sy,rect.sw,rect.sh,0,0,w,h)
    return true
  }

  function clear(){
    for(const entry of activeVideos.values())releaseEntryVideo(entry)
    activeVideos.clear()
    cabinetImageCache.clear()
  }

  return {cabinetImage,drawCabinetScreen,clear,activeVideoCount:()=>activeVideos.size}
}

let sharedCabinetMediaLoader=null
export function drawCabinetScreen(c,game,w=40,h=29,opts={}){
  if(!sharedCabinetMediaLoader)sharedCabinetMediaLoader=createCabinetMediaLoader()
  return sharedCabinetMediaLoader.drawCabinetScreen(c,game,w,h,opts)
}
