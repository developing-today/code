// Fixed north. Reserve a stable band for hints even when the current one is
// empty. Only recompute layout when an overlay or the viewport changes.
export function watchInsets(doc){
  const elements=['#hud','footer','#keys','#compose','#stick','#commands','#hint','#recover','#motion-note']
    .map(selector=>doc.querySelector(selector))
  let last
  const observer=typeof ResizeObserver==='function'
    ?new ResizeObserver(()=>{last=null}):null
  for(const element of elements)if(element)observer?.observe(element)
  return (W,H)=>{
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
}

const clamp=(v,low,high)=>low>high?(low+high)/2:Math.max(low,Math.min(v,high))

// The center in the previous frame includes a rounded rendering origin.
// Integrate at full precision to avoid a slow frame-rate-dependent stall.
export function cameraFrame(previous,player,hotel,{
  W,H,dpr=1,dt=0,riding=false,reduced=false,zoom=1,focus=null,insets={}
}){
  const top=clamp(insets.top||0,0,H*.32)
  const bottom=clamp(insets.bottom||0,0,H*.44)
  const side=clamp(insets.side||0,0,W*.45)
  const height=H-top-bottom
  const ratio=clamp(Number.isFinite(zoom)?zoom:1,.8,1.25)
  // On arrival in portrait, show both walking lanes beside the desk lamps.
  const fit=Math.min(W/510,clamp(Math.min(W/740,H/565),.92,1.56))
  const z=Math.max(.5,Math.min(fit*ratio,W/250,height/196))
  const w=W/z,h=H/z
  const p=riding?player:focus||player
  const anchorY=H/2+(top-bottom)/2+26*z
  let tx=p.x,ty=p.y+(H/2-anchorY)/z

  // Soft room limits give way to hard visibility limits at a wall. Easing
  // the camera across a doorway takes precedence over recentering on entry.
  if(p.y>=220&&!riding&&!reduced){
    const b=hotel.bounds(p.x,p.y)
    tx=clamp(tx,b.left+w/2,b.right-w/2)
    ty=clamp(ty,b.top+h/2,b.bottom-h/2)
  }
  // Protect the feet, the full jump arc, the name and nearby action points.
  // These constraints hold during a transition as well as at rest.
  const xMargin=side+Math.min((W-2*side)*.38,104*z)
  const yMin=top+Math.min(height*.7,148*z)
  const yMax=H-bottom-Math.min(height*.24,94*z)
  const xRange=(W/2-xMargin)/z
  const minY=p.y+(H/2-yMax)/z,maxY=p.y+(H/2-yMin)/z
  tx=clamp(tx,p.x-xRange,p.x+xRange)
  ty=clamp(ty,minY,maxY)
  const snap=!previous||previous.w!==w||previous.h!==h||riding||reduced||
    Math.abs(previous.x-p.x)>w||Math.abs(previous.y-p.y)>h
  const seconds=clamp(dt,0,.05)
  const follow=1-Math.exp(-seconds*12)
  const slide=(a,b,length)=>a+clamp((b-a)*follow,-length*2*seconds,length*2*seconds)
  const cx=snap?tx:clamp(slide(previous.cx,tx,w),p.x-xRange,p.x+xRange)
  const cy=snap?ty:clamp(slide(previous.cy,ty,h),minY,maxY)
  // Mirror the exact transform used by Canvas for hit testing after rounding.
  const scale=dpr*z,dx=Math.round((w/2-cx)*scale),dy=Math.round((h/2-cy)*scale)
  const x=w/2-dx/scale,y=h/2-dy/scale
  const labels={left:x-w/2+6,right:x+w/2-6,top:y-h/2+top/z,bottom:y+h/2-bottom/z}
  return {x,y,w,h,cx,cy,zoom:z,scale,dx,dy,labels}
}
