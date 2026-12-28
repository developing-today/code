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
  let sprint=false,mode,latch=false,edge=false,fast=false,slid=false,riding=false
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
    const radius=rect.width/2
    const dx=e.clientX-rect.left-radius,dy=e.clientY-rect.top-rect.height/2
    const v=stickVector(dx,dy,radius,edge)
    const distance=Number.isFinite(radius)&&radius>0 ? Math.hypot(dx,dy)/radius : 0
    edge=!riding&&mode==='edge'&&distance>=(edge ? .46 : .56)
    sprint=edge&&distance>=(sprint ? .76 : .86)
    steer(v.x,v.y)
    update()
  }
  const fallbacks=new Map()
  function clearFallback(el){
    const stop=fallbacks.get(el)
    if(!stop)return
    fallbacks.delete(el)
    stop()
  }
  function release(){
    for(const [el,id] of owners){
      owners.delete(el)
      clearFallback(el)
      try{if(el.hasPointerCapture?.(id))el.releasePointerCapture?.(id)}catch{}
    }
    use.classList.remove('active')
    leap.classList.remove('active')
    slid=latch=sprint=edge=false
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
      let captured=false
      if(typeof el.setPointerCapture==='function'){
        try{el.setPointerCapture(e.pointerId);captured=true}catch{}
      }
      owners.set(el,e.pointerId)
      if(!captured&&doc.defaultView?.addEventListener){
        const end=ev=>{if(owners.get(el)===ev.pointerId)finish(ev)}
        doc.defaultView.addEventListener('pointerup',end)
        doc.defaultView.addEventListener('pointercancel',end)
        fallbacks.set(el,()=>{
          doc.defaultView.removeEventListener?.('pointerup',end)
          doc.defaultView.removeEventListener?.('pointercancel',end)
        })
      }
      down(e)
    }
    if(drag)el.onpointermove=e=>{
      if(owners.get(el)===e.pointerId&&canPress())drag(e)
    }
    const finish=e=>{
      if(e.type==='lostpointercapture'&&e.target&&e.target!==el)return
      if(owners.get(el)!==e.pointerId)return
      owners.delete(el)
      clearFallback(el)
      up(e,e.type==='pointerup'&&available())
    }
    el.onpointerup=el.onlostpointercapture=el.onpointercancel=finish
  }
  function inside(el,e){
    const r=el.getBoundingClientRect()
    return e.clientX>=r.left&&e.clientX<=r.right&&e.clientY>=r.top&&e.clientY<=r.bottom
  }
  bind(stick,move,move,()=>{sprint=edge=false;steer(0,0);update()})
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
  doc.defaultView?.addEventListener('blur',release)
  function destroy(){
    release()
    doc.defaultView?.removeEventListener?.('resize',release)
    doc.defaultView?.removeEventListener?.('pagehide',release)
    doc.defaultView?.removeEventListener?.('blur',release)
  }
  return {sprinting:()=>sprint,edgeActive:()=>edge,running:()=>fast,release,destroy,configure,context}
}

// Coordinates are fractions of the free travel area, not screen pixels.
// Leave thumb clearance below the stick even at its lowest setting.
export function controlBox(id,value,w,h,{left=12,right=12,top=104,dock=0}={}){
  const v=value&&typeof value==='object'?value:{}
  const vw=Number.isFinite(w)&&w>0?w:320
  const vh=Number.isFinite(h)&&h>0?h:568
  const min=id==='stick'?76:id==='act'?56:46
  const rawSize=Number.isFinite(v.size)?v.size:min
  const bottom=(id==='stick'?32:16)+dock
  const size=Math.max(1,Math.min(Math.max(min,rawSize),id==='stick'?190:124,vw-left-right,vh-top-bottom))
  const dx=Math.max(0,vw-size-left-right),dy=Math.max(0,vh-size-bottom-top)
  const clamp=n=>Number.isFinite(n)?Math.max(0,Math.min(1,n)):0
  return {left:left+dx*clamp(v.x),top:top+dy*clamp(v.y),size,dx,dy}
}

export function layoutControls(api,prefs){
  const ids=['stick','jump','act','run']
  const names={stick:'Joystick',jump:'Jump',act:'Action',run:'Run'}
  const get=id=>document.getElementById(id)
  const slot=()=>['touchLayout',innerWidth>innerHeight?'wide':'tall',prefs.leftHanded?'left':'right',prefs.runMode].join('.')
  const visible=()=>ids.filter(id=>id!=='run'||prefs.runMode!=='edge')
  let margins
  function measure(){
    const hud=get('hud')?.getBoundingClientRect()
    const dock=get('hud-bottom')?.getBoundingClientRect()
    margins={
      left:Math.max(12,hud?.left||0),
      right:Math.max(12,hud?innerWidth-hud.right:0),
      top:Math.max(104,(hud?.bottom||0)+8,(hud?.top||0)+94),
      dock:dock?innerHeight-dock.top:0,
    }
  }
  function place(el,id,v){
    const b=controlBox(id,v,innerWidth,innerHeight,margins)
    Object.assign(el.style,{position:'fixed',left:b.left+'px',top:b.top+'px',width:b.size+'px',height:b.size+'px'})
    el.style.setProperty(id==='act'?'--action':id==='stick'?'--pad':'--key',b.size+'px')
    return b
  }
  function apply(){
    measure()
    const saved=api.local(slot(),null)
    for(const id of ids){
      const el=get(id),v=saved?.[id]
      el.removeAttribute('style')
      if(v&&[v.x,v.y,v.size].every(Number.isFinite))place(el,id,v)
    }
  }
  function reset(){api.save(slot(),null);apply()}
  function resetAll(){
    for(const orientation of ['wide','tall'])
      for(const hand of ['left','right'])
        for(const mode of ['edge','hold','toggle']){
          const key=['touchLayout',orientation,hand,mode].join('.')
          if(api.local(key,null))api.save(key,null)
        }
    apply()
  }
  function edit(){
    measure()
    const key=slot(),controls=visible(),dots={},draft={}
    const modal=document.createElement('dialog')
    modal.id='layout-editor'
    modal.setAttribute('aria-label','Move and resize controls')
    const bar=document.createElement('div')
    modal.append(bar)
    const info=document.createElement('strong'),slider=document.createElement('input')
    slider.type='range';slider.setAttribute('aria-label','Selected control size')
    bar.append(info,slider)
    let selected='stick'
    function button(label,fn){
      const el=document.createElement('button')
      el.type='button'
      el.textContent=label;el.onclick=fn;bar.append(el)
      return el
    }
    info.setAttribute('role','status')
    const save=button('Save',()=>{
      if(api.save(key,draft)===false){info.textContent='Unable to save';return}
      modal.close()
    })
    button('Reset',()=>{reset();modal.close()})
    button('Cancel',()=>modal.close())
    function render(){
      const boxes=controls.map(id=>place(dots[id],id,draft[id]))
      save.disabled=boxes.some((a,i)=>boxes.slice(i+1).some(b=>
        Math.hypot(a.left+a.size/2-b.left-b.size/2,a.top+a.size/2-b.top-b.size/2)<(a.size+b.size)/2+2))
      for(const id of controls)dots[id].setAttribute('aria-pressed',String(selected===id))
      slider.min=selected==='stick'?76:selected==='act'?56:46
      slider.max=controlBox(selected,{size:190},innerWidth,innerHeight,margins).size
      slider.value=draft[selected].size
      info.textContent=save.disabled?'Separate controls':names[selected]+' · '+slider.value+' px'
    }
    slider.oninput=()=>{draft[selected].size=Number(slider.value);render()}
    // Measure even controls currently hidden by the user's input preferences.
    get('controls')?.classList.add('measuring')
    let activeEnd=null
    for(const id of controls){
      const dot=dots[id]=document.createElement('button')
      dot.type='button'
      dot.textContent=names[id];modal.append(dot)
      const r=get(id).getBoundingClientRect()
      const size=r.width||104
      const b=controlBox(id,{x:0,y:0,size},innerWidth,innerHeight,margins)
      const unit=(n,max)=>Math.min(1,Math.max(0,n/Math.max(1,max)))
      draft[id]={x:unit(r.left-b.left,b.dx),y:unit(r.width?r.top-b.top:b.dy,b.dy),size}
      dot.setAttribute('aria-label',names[id]+', move with arrow keys')
      dot.onkeydown=e=>{
        const delta={ArrowUp:[0,-1],ArrowDown:[0,1],ArrowLeft:[-1,0],ArrowRight:[1,0]}[e.key]
        if(!delta)return
        e.preventDefault()
        selected=id
        const v=draft[id],box=controlBox(id,v,innerWidth,innerHeight,margins)
        const step=e.shiftKey?12:2
        v.x=unit(v.x*box.dx+delta[0]*step,box.dx)
        v.y=unit(v.y*box.dy+delta[1]*step,box.dy)
        render()
      }
      dot.onclick=()=>{selected=id;render()}
      dot.onpointerdown=e=>{
        activeEnd?.()
        selected=id;render()
        let captured=false
        if(typeof dot.setPointerCapture==='function'){
          try{dot.setPointerCapture(e.pointerId);captured=true}catch{}
        }
        const box=dot.getBoundingClientRect()
        const ox=e.clientX-box.left,oy=e.clientY-box.top
        let dragging=true
        const onMove=p=>{
          if(!dragging||p.pointerId!==e.pointerId||(captured&&!dot.hasPointerCapture?.(p.pointerId)))return
          const v=draft[id],bounds=controlBox(id,v,innerWidth,innerHeight,margins)
          v.x=unit(p.clientX-ox-margins.left,bounds.dx)
          v.y=unit(p.clientY-oy-margins.top,bounds.dy)
          render()
        }
        const end=p=>{
          if(!dragging)return
          if(p&&p.pointerId!==undefined&&p.pointerId!==e.pointerId)return
          dragging=false
          if(activeEnd===end)activeEnd=null
          dot.onpointermove=dot.onpointerup=dot.onpointercancel=dot.onlostpointercapture=null
          if(!captured){
            window.removeEventListener('pointermove',onMove)
            window.removeEventListener('pointerup',end)
            window.removeEventListener('pointercancel',end)
          }
          try{if(captured&&dot.hasPointerCapture?.(e.pointerId))dot.releasePointerCapture?.(e.pointerId)}catch{}
        }
        activeEnd=end
        dot.onpointermove=onMove
        dot.onpointerup=dot.onpointercancel=dot.onlostpointercapture=end
        if(!captured){
          window.addEventListener('pointermove',onMove)
          window.addEventListener('pointerup',end)
          window.addEventListener('pointercancel',end)
        }
      }
    }
    get('controls')?.classList.remove('measuring')
    const cancel=()=>modal.close()
    window.addEventListener('resize',cancel)
    modal.onclose=()=>{activeEnd?.();window.removeEventListener('resize',cancel);modal.remove();apply()}
    document.body.append(modal);modal.showModal();render()
  }
  window.addEventListener('resize',apply)
  apply()
  return {apply,edit,reset,resetAll}
}
