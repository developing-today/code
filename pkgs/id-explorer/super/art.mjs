import {lanternScreen} from './lanterns.mjs'
import {poseClock} from './expressions.mjs'
import {stitch} from './wardrobe.mjs'
import {chairAt} from './play.mjs'
import {cabinetScreenSourceRect,genreScreenMotif,resolveCabinetImageChain,resolvePrimaryGenre} from './cabinet.mjs'

// Super • original hotel sprites. Identity modules are optional during cold offline starts.
export const SCALE_FACTORS = Object.freeze({ small: 0.82, medium: 1.0, large: 1.28 })
const CABINET_IMAGE_CACHE_MAX = 512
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
function glint(c,x,y,color) {
  box(c,x-2,y,6,2,color)
  box(c,x,y-2,2,6,color)
}

// Use the isolated face transform from the same immutable edition-2/3 generator
// as the profile editor. No player-supplied markup reaches the SVG parser.
function faceImage(profiles,id,variant,hue,palette) {
  const traits=profiles.decodePortrait(variant)??profiles.portraitFor(id)
  const source=profiles.portraitSVG(id,traits,hue,palette)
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
      let head=null,failed=false,source=''
      if(profiles && (!variant || variant.startsWith('p2:') || variant.startsWith('p3:'))) {
        try {
          const face=faceImage(profiles,id,variant,p.hue,p.palette)
          if(face) { head=face.img; source=face.src } else failed=true
        } catch { failed=true }
      }
      const primary=p.color||coatOverride||neon[n%neon.length],trim=trimOverride||neon[(n>>>8)%neon.length]
      const nextRetries=failed?retries+1:retries
      const ready=!!head || (!failed && !!profiles) || nextRetries>=5
      sprite={head,n,primary,trim,ready,retries:nextRetries,nextRetryAt:failed?now+RETRY_DELAY_MS:0}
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
      if(head && source) head.src=source
    }
    const {head,n}=sprite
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
    const jump=seat?0:Math.max(0,p.jump||0),buzz=p.drunk||0
    const beat=pose?.waveSin??Math.sin(ms/124)
    const walking=p.moving&&!seat&&!fall&&!jump&&!dance
    const stride=Number.isFinite(p.stride)?Math.sin(2*Math.PI*p.stride):Math.sin(ms/86)
    const swing=still?0:walking?stride:dance?beat:0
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
    const faceSign=seatSide?(seatFacing==='w'?-1:1):seatBack?1:(p.face===-1?-1:1)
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
    if(seatBack){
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
    if(seatBack) backHead(c,n,primary,trim,inkTone)
    else if(head?.complete && head.naturalWidth) {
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
    if(!seatBack&&buzz>.03) {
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

  const cabinetImageCache=new Map()
  const wakeReady=()=>{
    if(typeof onReady==='function') onReady()
    else if(typeof api?.wake==='function') api.wake()
  }
  function loadCabinetStep(key,entry,idx){
    if(cabinetImageCache.get(key)!==entry)return
    if(idx>=entry.chain.length){
      entry.index=entry.chain.length
      entry.img=null
      entry.url=null
      entry.status='exhausted'
      return
    }
    entry.index=idx
    const url=entry.chain[idx]
    let img
    try{img=new Image()}catch{entry.img=null;entry.url=null;entry.status='exhausted';return}
    entry.img=img
    entry.url=url
    let settled=false
    if('decoding' in img)img.decoding='async'
    img.onload=()=>{
      if(settled||cabinetImageCache.get(key)!==entry||entry.img!==img)return
      settled=true
      if(img.complete&&img.naturalWidth>0){
        entry.status='ready'
        wakeReady()
      }else{
        loadCabinetStep(key,entry,idx+1)
      }
    }
    img.onerror=()=>{
      if(settled||cabinetImageCache.get(key)!==entry||entry.img!==img)return
      settled=true
      loadCabinetStep(key,entry,idx+1)
    }
    img.src=url
  }
  function cabinetImage(game){
    if(typeof Image!=='function')return null
    const origin=typeof globalThis.location?.origin==='string'&&globalThis.location.origin!=='null'
      ? globalThis.location.origin
      : undefined
    const chain=resolveCabinetImageChain(game,origin)
    if(!chain.length)return null
    const key=chain.join('\n')
    let entry=cabinetImageCache.get(key)
    if(!entry){
      entry={chain,index:0,img:null,url:null,status:'loading'}
      if(cabinetImageCache.size>=CABINET_IMAGE_CACHE_MAX){
        cabinetImageCache.delete(cabinetImageCache.keys().next().value)
      }
      cabinetImageCache.set(key,entry)
      loadCabinetStep(key,entry,0)
    }
    if(entry.status==='exhausted')return null
    return entry.img?.complete&&entry.img.naturalWidth>0&&entry.url
      ? {img:entry.img,url:entry.url}
      : null
  }
  function drawGenreScreen(c,motif,r,color,accent,t,n){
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
        r(4,7,11,16,ink);r(5,8,9,14,ivory);r(8,13,3,4,'#ff697d')
        r(14,4+lift,12,18,ink);r(15,5+lift,10,16,ivory);r(18,11+lift,4,5,color)
        r(25,8,11,16,ink);r(26,9,9,14,ivory);r(29,14,3,4,accent)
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
        r(30,6,6,18,slate)
        break
      }
      case 'simulation': {
        for(let col=0;col<10;col++){
          const h=5+Math.round(4+3*Math.sin(col*.9+t/7))
          r(col*4,29-h,4,h,col%3===0?accent:color)
        }
        for(let j=0;j<8;j++){
          r((j*5+t)%38,(j*7+t*2)%18,2,2,j%2?ivory:accent)
        }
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
      case 'utility': {
        r(2,2,36,5,slate);r(4,4,10,2,ivory);r(30,4,6,2,color)
        r(2,9,16,17,'#211b36');r(20,9,18,17,'#211b36')
        r(4,12,12,2,color);r(4,16,9,2,accent);r(4,20,11,2,ivory)
        for(let j=0;j<4;j++){
          const bh=4+((n+j*5+Math.floor(t/4))%10)
          r(22+j*4,24-bh,3,bh,j%2?accent:color)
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
    const color=neon[n%neon.length], accent=neon[((n>>>12)+1)%neon.length]
    const back=o.facing==='north'
    c.save()
    c.translate(o.x,o.y)
    const r=(x,y,w,h,k)=>box(c,x,y,w,h,k)
    // Cabinet toe, molded shell, side rails and a softly lit glass title plate.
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
    r(-31,-71,62,20,ink)
    r(-28,-68,56,13,color)
    r(-28,-68,56,2,ivory)
    r(-28,-55,56,2,accent)
    c.font='bold 9px monospace'
    c.textAlign='center'
    c.textBaseline='middle'
    c.fillStyle=ink
    const text=Array.from(String(title).toUpperCase())
    const cycle=text.concat([' ','·',' '],text)
    const i=Math.floor(t/3)%(text.length+3)
    c.fillText(text.length>10?cycle.slice(i,i+10).join(''):text.join(''),0,-60,52)
    r(-23,-51,46,35,ink)
    r(-20,-48,40,29,'#111934')
    c.save()
    c.translate(-20,-48)
    c.beginPath()
    c.rect(0,0,40,29)
    c.clip()
    const resolved=cabinetImage(game)
    const rect=resolved
      ? cabinetScreenSourceRect(resolved.url,resolved.img.naturalWidth,resolved.img.naturalHeight||29,40,29)
      : null
    if(resolved&&rect){
      c.imageSmoothingEnabled=true
      c.drawImage(resolved.img,rect.sx,rect.sy,rect.sw,rect.sh,0,0,40,29)
    }else{
      for(let j=0;j<12;j++) r((j*13+n)%40,(j*19+Math.floor(t/2))%29,1,1,'#efe3ff98')
      // Attract screens are original geometric miniatures, independent of the launched game.
      if(id==='lanterns')lanternScreen(c,t)
      else drawGenreScreen(c,genreScreenMotif(resolvePrimaryGenre(game)),r,color,accent,t,n)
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
      r(-19,-82,38,12,ink)
      r(-15,-78,4,4,'#86f4be')
      c.fillStyle=ivory
      c.fillText('LIVE',3,-75)
    }
    c.restore()
  }
  return {avatar,cabinet}
}
