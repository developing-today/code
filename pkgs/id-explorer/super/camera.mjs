// Fixed north. Reserve a stable band for hints even when the current one is
// empty. Only recompute layout when an overlay or the viewport changes.
export function watchInsets(doc){
  const elements=['#hud','footer','#keys','#compose','#stick','#commands','#hint','#recover','#motion-note']
    .map(selector=>doc.querySelector(selector))
  let last
  const observer=typeof ResizeObserver==='function'
    ?new ResizeObserver(()=>{last=null}):null
  for(const element of elements)if(element)observer?.observe(element)
  const measure=(W,H)=>{
    if(last?.W===W&&last.H===H)return last
    const [hud,footer,keys,compose,stick,commands,hint,recover,motion]=elements.map(element=>{
      const b=element?.getBoundingClientRect()
      return b?.height?b:null
    })
    const short=W>H&&H<=520
    let top=Math.max(hud?.bottom??0,recover?.bottom??0)+8
    let bottom=Math.max(0,...[footer,keys,compose].map(b=>b?H-b.top+8:0))
    let side=0
    // In landscape the two thumb zones occupy the lower corners. Use the
    // corridor between them instead of squeezing play above both thumbs.
    if(short&&commands){
      const span=b=>b?Math.min(b.right,W-b.left):0
      const edge=Math.ceil(Math.max(span(stick),span(commands)))+8
      if(W-2*edge>=112){
        side=edge
        bottom=Math.max(60,compose?H-compose.top+8:0)
      }
    }
    if(motion&&motion.top<H*.45)top=Math.max(top,motion.bottom+4)
    if(motion&&motion.top>=H*.45)bottom=Math.max(bottom,H-motion.top+4)
    if(hint&&hint.top<H*.45)top=Math.max(top,hint.bottom+4)
    if(hint&&hint.top>=H*.45)bottom=Math.max(bottom,H-hint.top+4)
    if(!short){
      top=Math.max(top,112)
      // A short-lived notice wraps at phone widths. Keep the same space
      // when it changes to a one-line action or disappears entirely.
      if(W<=520&&elements[6]&&doc.defaultView?.getComputedStyle){
        const css=doc.defaultView.getComputedStyle(elements[6])
        const reserve=parseFloat(css.top)+2*parseFloat(css.lineHeight)+
          parseFloat(css.paddingTop)+parseFloat(css.paddingBottom)+4
        if(Number.isFinite(reserve))top=Math.max(top,Math.ceil(reserve))
      }
    }
    return last={W,H,side,top,bottom}
  }
  measure.dispose=()=>{observer?.disconnect();last=null}
  return measure
}

const clamp=(v,low,high)=>low>high?(low+high)/2:Math.max(low,Math.min(v,high))
const exterior={left:-1460,top:220,right:3072,bottom:5336}
const BACKROOM_MIN_X=-72,BACKROOM_MAX_X=840
const isBackroomBounds=b=>Boolean(b&&(b.name==='Backroom'||(b.left===BACKROOM_MIN_X&&b.right===BACKROOM_MAX_X)))

// The center in the previous frame includes a rounded rendering origin.
// Integrate at full precision to avoid a slow frame-rate-dependent stall.
export function cameraFrame(previous,player,hotel,{
  W,H,dpr=1,dt=0,riding=false,reduced=false,zoom=1,focus=null,insets={}
}){
  const safeW=Number.isFinite(W)&&W>0?W:1
  const safeH=Number.isFinite(H)&&H>0?H:1
  const safeDpr=Number.isFinite(dpr)&&dpr>0?dpr:1
  const safeDt=Number.isFinite(dt)?dt:0
  const rawTop=Number.isFinite(insets?.top)?insets.top:0
  const rawBottom=Number.isFinite(insets?.bottom)?insets.bottom:0
  const rawSide=Number.isFinite(insets?.side)?insets.side:0
  const top=clamp(rawTop,0,safeH*.32)
  const bottom=clamp(rawBottom,0,safeH*.44)
  const side=clamp(rawSide,0,safeW*.45)
  const height=safeH-top-bottom
  const ratio=clamp(Number.isFinite(zoom)?zoom:1,.8,1.25)
  // On arrival in portrait, show both walking lanes beside the desk lamps.
  const fit=Math.min(safeW/510,clamp(Math.min(safeW/740,safeH/565),.92,1.56))
  const z=Math.max(.5,Math.min(fit*ratio,safeW/250,height/196))
  const w=safeW/z,h=safeH/z
  const p=riding?player:focus||player
  const anchorY=safeH/2+(top-bottom)/2+26*z
  let tx=p.x,ty=p.y+(safeH/2-anchorY)/z

  // Protect the feet, the full jump arc, the name and nearby action points
  // first, then let hard room/exterior walls win so comfort offsets never
  // pull the viewport into void, Warehouse, or adjacent rooms.
  const xMargin=side+Math.min((safeW-2*side)*.38,104*z)
  const yMin=top+Math.min(height*.7,148*z)
  const yMax=safeH-bottom-Math.min(height*.24,94*z)
  const xRange=(safeW/2-xMargin)/z
  const minY=p.y+(safeH/2-yMax)/z,maxY=p.y+(safeH/2-yMin)/z
  tx=clamp(tx,p.x-xRange,p.x+xRange)
  ty=clamp(ty,minY,maxY)
  let rawBounds=p.y>=220&&!riding?hotel.bounds(p.x,p.y):null
  if(rawBounds?.name==='Arcade'){
    const arcadeDoor=hotel.objects?.find?.(o=>o.kind==='shutter'&&o.key==='arcade')
    if(!arcadeDoor?.solid){
      // The open south aisle continues into the Atrium. Follow across it
      // without pushing the view a half-screen north. Ease in the eastern
      // partition only inside the open doorway lane (x <= -348); keep it
      // clamped strictly at x=-72 like an exterior wall past x=-200.
      const aisle=clamp((p.y-1370)/(rawBounds.bottom-1370),0,1)
      const eastFade=clamp((-200-p.x)/148,0,1)
      rawBounds={...rawBounds,bottom:exterior.bottom,right:rawBounds.right+w/2*aisle*eastFade}
    }
  }
  if(rawBounds?.name==='Atrium'){
    const arcadeDoor=hotel.objects?.find?.(o=>o.kind==='shutter'&&o.key==='arcade')
    if(!arcadeDoor?.solid&&p.x>=-1180&&p.x<=-348){
      rawBounds={...rawBounds,top:exterior.top}
    }
  }
  if(rawBounds?.name==='Reception'&&top>0){
    // Keep the Reception north baffle and counter clear of top HUD chrome on
    // narrow viewports while clamping strictly to the open Atrium directly north
    // (never exterior void) and tight west/east/south room walls.
    rawBounds={...rawBounds,top:Math.max(1840,Math.min(rawBounds.top,rawBounds.top-top/z))}
  }
  if(rawBounds?.name==='Den'){
    const denDoor=hotel.objects?.find?.(o=>o.kind==='shutter'&&o.key==='den')
    if(!denDoor?.solid) rawBounds={...rawBounds,bottom:exterior.bottom}
  }
  const pinBackroomEast=Boolean(rawBounds&&isBackroomBounds(rawBounds)&&w>rawBounds.right-rawBounds.left)
  const roomBounds=reduced&&!pinBackroomEast?null:rawBounds
  if(roomBounds){
    // Pin Backroom east wall flush to the right screen edge on wide viewports (S11.10).
    tx=pinBackroomEast
      ?roomBounds.right-w/2
      :clamp(tx,roomBounds.left+w/2,roomBounds.right-w/2)
    ty=clamp(ty,roomBounds.top+h/2,roomBounds.bottom-h/2)
  }
  const validPrev=Boolean(previous&&Number.isFinite(previous.cx)&&Number.isFinite(previous.cy)&&
    Number.isFinite(previous.x)&&Number.isFinite(previous.y))
  const roomChangedFocus=Boolean(validPrev&&focus&&rawBounds&&previous.y>=220&&
    hotel.bounds(previous.x,previous.y)?.name!==rawBounds.name)
  const snap=!validPrev||previous.w!==w||previous.h!==h||riding||reduced||roomChangedFocus||
    Math.abs(previous.x-p.x)>w||Math.abs(previous.y-p.y)>h
  const seconds=clamp(safeDt,0,.05)
  const follow=1-Math.exp(-seconds*12)
  const slide=(a,b,length)=>a+clamp((b-a)*follow,-length*2*seconds,length*2*seconds)
  let cx=snap?tx:slide(previous.cx,tx,w)
  let cy=snap?ty:slide(previous.cy,ty,h)
  if(roomBounds){
    // Easing across a shared interior doorway takes precedence over snapping
    // on entry, while never crossing the hotel exterior envelope or allowing
    // comfort clamping to drift outside the active room bounds.
    const rLeft=roomBounds.left+w/2,rRight=roomBounds.right-w/2
    const rTop=roomBounds.top+h/2,rBottom=roomBounds.bottom-h/2
    if(snap||previous.y<220){
      cx=pinBackroomEast?rRight:clamp(cx,rLeft,rRight)
      cy=clamp(cy,rTop,rBottom)
    }else{
      if(rLeft>rRight)cx=clamp(cx,Math.min(previous.cx,tx),Math.max(previous.cx,tx))
      else cx=clamp(cx,Math.min(previous.cx,rLeft),Math.max(previous.cx,rRight))
      if(rTop>rBottom)cy=clamp(cy,Math.min(previous.cy,ty),Math.max(previous.cy,ty))
      else cy=clamp(cy,Math.min(previous.cy,rTop),Math.max(previous.cy,rBottom))
      if(!pinBackroomEast&&w<=exterior.right-exterior.left)cx=clamp(cx,exterior.left+w/2,exterior.right-w/2)
      if(h<=exterior.bottom-exterior.top)cy=clamp(cy,exterior.top+h/2,exterior.bottom-h/2)
    }
  }else if(!snap){
    cx=clamp(cx,p.x-xRange,p.x+xRange)
    cy=clamp(cy,minY,maxY)
  }
  // Mirror the exact transform used by Canvas for hit testing after rounding.
  // Round inward at clamped wall edges so subpixel rounding never bleeds
  // past a wall into Warehouse, Atrium, or exterior void.
  const scale=safeDpr*z
  let dx=Math.round((w/2-cx)*scale),dy=Math.round((h/2-cy)*scale)
  if(roomBounds){
    const canClampX=(snap||previous.y<220||
      (previous.cx>=roomBounds.left+w/2-.5&&previous.cx<=roomBounds.right-w/2+.5))&&
      roomBounds.right-roomBounds.left>=w
    const canPinEast=pinBackroomEast&&(snap||previous.y<220||
      previous.cx<=roomBounds.right-w/2+.5)
    const canClampY=(snap||previous.y<220||
      (previous.cy>=roomBounds.top+h/2-.5&&previous.cy<=roomBounds.bottom-h/2+.5))&&
      roomBounds.bottom-roomBounds.top>=h
    if(canClampX){
      const minDx=Math.ceil((w-roomBounds.right)*scale)
      const maxDx=Math.floor(-roomBounds.left*scale)
      if(minDx<=maxDx)dx=clamp(dx,minDx,maxDx)
    }else if(canPinEast){
      const minDx=Math.ceil((w-roomBounds.right)*scale)
      if(dx<minDx)dx=minDx
    }else if(!pinBackroomEast&&exterior.right-exterior.left>=w&&previous&&previous.y>=220){
      const minDx=Math.ceil((w-exterior.right)*scale)
      const maxDx=Math.floor(-exterior.left*scale)
      if(minDx<=maxDx)dx=clamp(dx,minDx,maxDx)
    }
    if(canClampY){
      const minDy=Math.ceil((h-roomBounds.bottom)*scale)
      const maxDy=Math.floor(-roomBounds.top*scale)
      if(minDy<=maxDy)dy=clamp(dy,minDy,maxDy)
    }else if(exterior.bottom-exterior.top>=h&&previous&&previous.y>=220){
      const minDy=Math.ceil((h-exterior.bottom)*scale)
      const maxDy=Math.floor(-exterior.top*scale)
      if(minDy<=maxDy)dy=clamp(dy,minDy,maxDy)
    }
  }
  const x=w/2-dx/scale,y=h/2-dy/scale
  const labels={left:x-w/2+6,right:x+w/2-6,top:y-h/2+top/z,bottom:y+h/2-bottom/z}
  return {x,y,w,h,cx,cy,zoom:z,scale,dx,dy,labels}
}

// Mirror the exact rounded canvas transform for pointer/touch hit testing.
export function worldToScreen(frame,wx,wy){
  if(!frame||!Number.isFinite(frame.scale)||frame.scale<=0||
    !Number.isFinite(frame.dx)||!Number.isFinite(frame.dy)||
    !Number.isFinite(wx)||!Number.isFinite(wy))return null
  return {x:wx*frame.scale+frame.dx,y:wy*frame.scale+frame.dy}
}

export function screenToWorld(frame,sx,sy){
  if(!frame||!Number.isFinite(frame.scale)||frame.scale<=0||
    !Number.isFinite(frame.dx)||!Number.isFinite(frame.dy)||
    !Number.isFinite(sx)||!Number.isFinite(sy))return null
  return {x:(sx-frame.dx)/frame.scale,y:(sy-frame.dy)/frame.scale}
}
