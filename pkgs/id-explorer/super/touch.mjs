// Use one owner per control. A second thumb can jump while the first steers.
// Keep sprint separate from keyboard Shift so one release never erases another.
export function stickVector(dx,dy,radius,wasFast=false){
  if(!Number.isFinite(dx)||!Number.isFinite(dy)||!Number.isFinite(radius)||radius<=0)
    return {x:0,y:0,edge:false}
  const length=Math.hypot(dx,dy),distance=length/radius
  if(distance<=.115)return {x:0,y:0,edge:false}
  const scale=Math.min(1,(distance-.115)/.53)/length
  return {x:dx*scale,y:dy*scale,edge:distance>=(wasFast ? .71 : .86)}
}

export function actionLabel(active,seated,riding,kick){
  if(riding)return 'Riding'
  if(kick)return 'Kick'
  if(seated)return 'Stand'
  if(!active)return 'Action'
  if(active.kind==='terminal')return 'Map'
  switch(active.activity||active.kind){
    case 'chair':return 'Sit'
    case 'cabinet':case 'pool':case 'cards':case 'chess':return 'Play'
    case 'shop':return 'Shop'
    case 'desk':return 'Desk'
    case 'fridge':case 'crt':return 'Look'
    case 'music':return 'Mix'
    default:return 'Use'
  }
}

export function touchControls({joy,log,jump,act,enabled,settings,doc=document}){
  const get=id=>doc.getElementById(id)
  const footer=get('controls'),stick=get('stick'),knob=stick.firstElementChild
  const run=get('run'),leap=get('jump'),use=get('act'),verb=use.lastElementChild
  const owners=new Map()
  let mode,latch=false,edge=false,fast=false,slid=false,riding=false
  const available=()=>!riding&&enabled()
  function update(){
    const next=latch||edge||(mode!=='toggle'&&owners.has(run))
    if(next===fast)return
    fast=next
    run.setAttribute('aria-pressed',String(fast))
    run.classList.toggle('active',fast)
    stick.classList.toggle('fast',fast)
    log('input',{key:'shift',phase:fast?'down':'up',source:'touch'})
  }
  function steer(x,y){
    if(x===joy.x&&y===joy.y)return
    joy.x=x;joy.y=y
    knob.style.transform=x||y?'translate('+x*65+'%,'+y*65+'%)':''
    log('input',{action:'stick',x,y})
  }
  function move(e){
    const rect=stick.getBoundingClientRect()
    const v=stickVector(e.clientX-rect.left-rect.width/2,e.clientY-rect.top-rect.height/2,rect.width/2,edge)
    edge=!riding&&mode==='edge'&&v.edge
    steer(v.x,v.y)
    update()
  }
  function release(){
    for(const [el,id] of owners){
      owners.delete(el)
      if(el.hasPointerCapture(id))el.releasePointerCapture(id)
    }
    use.classList.remove('active')
    leap.classList.remove('active')
    slid=latch=edge=false
    steer(0,0)
    update()
  }
  function configure(prefs){
    release()
    const p=prefs||{}
    mode=['toggle','edge'].includes(p.runMode)?p.runMode:'hold'
    footer.dataset.size=['large','compact'].includes(p.controlSize)?p.controlSize:'normal'
    footer.dataset.pad=['off','on'].includes(p.showPad)?p.showPad:'auto'
    footer.dataset.hand=p.leftHanded===true?'left':'right'
    footer.dataset.mode=mode
    run.hidden=mode==='edge'
    run.title=mode==='toggle'?'Tap to toggle running':mode==='edge'?'Drag to the rim or hold to run':'Hold to run, slide onto Jump to leap'
    stick.setAttribute('aria-label',mode==='edge'?'Drag to move. Drag to the outer rim to run.':'Drag to move')
  }
  function context(o,seated,onRide,kick){
    const text=actionLabel(o,seated,onRide,kick)
    if(verb.textContent!==text)verb.textContent=text
    if(riding===onRide)return
    riding=onRide
    release()
    footer.dataset.ride=String(riding)
    use.disabled=leap.disabled=run.disabled=riding
  }
  // Keep the native click path for keyboard and assistive technology. Pointer
  // handlers also work for secondary touches, which receive no browser click.
  function bind(el,down,drag,up){
    // Steering can still interrupt the approach to an automatic tube ride.
    const canPress=el===stick?enabled:available
    el.oncontextmenu=e=>e.preventDefault()
    el.onpointerdown=e=>{
      if(e.button!==0||!canPress()||owners.has(el))return
      e.preventDefault()
      el.setPointerCapture(e.pointerId)
      owners.set(el,e.pointerId)
      down(e)
    }
    if(drag)el.onpointermove=e=>{
      if(owners.get(el)===e.pointerId&&canPress())drag(e)
    }
    el.onpointerup=el.onlostpointercapture=el.onpointercancel=e=>{
      if(e.type==='lostpointercapture'&&e.target&&e.target!==el)return
      if(owners.get(el)!==e.pointerId)return
      owners.delete(el)
      up(e,e.type==='pointerup'&&available())
    }
  }
  function inside(el,e){
    const r=el.getBoundingClientRect()
    return e.clientX>=r.left&&e.clientX<=r.right&&e.clientY>=r.top&&e.clientY<=r.bottom
  }
  bind(stick,move,move,()=>{edge=false;steer(0,0);update()})
  bind(run,()=>{
    slid=false
    if(mode!=='toggle'){latch=false;update()}
  },e=>{
    // One thumb holds sprint through the whole jump, the other steers.
    if(mode==='toggle'||slid||!inside(leap,e))return
    slid=true
    leap.classList.add('active')
    jump()
  },(e,ok)=>{
    if(mode==='toggle'&&ok&&inside(run,e))latch=!latch
    if(!owners.has(leap))leap.classList.remove('active')
    slid=false
    update()
  })
  bind(leap,()=>{leap.classList.add('active');jump()},null,()=>{
    if(!slid)leap.classList.remove('active')
  })
  // A native compatibility click can be retargeted to a dialog opened on
  // pointerup. Suppress it for touches already owned by this action button.
  use.ontouchstart=e=>{
    if(e.cancelable&&owners.has(use))e.preventDefault()
  }
  bind(use,()=>use.classList.add('active'),null,(e,ok)=>{
    use.classList.remove('active')
    if(ok&&inside(use,e))act()
  })
  for(const [button,invoke] of [[run,()=>{latch=!latch;update()}],[leap,jump],[use,act]]){
    button.onclick=e=>{if(e.detail===0&&!e.pointerType&&available())invoke()}
  }
  configure(settings)
  doc.defaultView?.addEventListener('resize',release)
  doc.defaultView?.addEventListener('pagehide',release)
  return {running:()=>fast,release,configure,context}
}
