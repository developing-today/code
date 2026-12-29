// Local preferences are scoped by Launchpad profile and room in main.mjs.
export const defaults={
  tapWalk:true,
  leftHanded:false,
  controlSize:'normal',
  runMode:'edge',
  showPad:'auto',
  cameraZoom:.8,
  fullScreen:true,
  dragWalk:true,
  gamepadDeadzone:.2,
  gamepadSensitivity:1,
  gamepadAction:0,
  gamepadJump:1,
  gamepadRun:5,
  chatButton:'bottom',
  menuButton:'top',
  settingsButton:'top',
  padButton:'top',
  profileButton:'top',
  showRoom:true,
  showKeys:true,
  showJump:true,
  showAction:true,
  showRun:true,
}
const gamepadButtons=[
  [0,'A / Cross'],
  [1,'B / Circle'],
  [2,'X / Square'],
  [3,'Y / Triangle'],
  [4,'LB / L1'],
  [5,'RB / R1'],
  [6,'LT / L2'],
  [7,'RT / R2'],
]
const dock=[['top','Top'],['bottom','Bottom']]
const optional=[...dock,['hidden','Hidden']]
const visibility=[[true,'Show'],[false,'Hide']]
const fields=[
  ['chatButton','Chat',optional],
  ['menuButton','Hotel menu',optional],
  ['settingsButton','Settings',dock],
  ['padButton','Pad shortcut',optional],
  ['profileButton','Profile',optional],
  ['showRoom','Room and status',visibility],
  ['showKeys','Keyboard tips',visibility],
  ['showJump','Jump button',visibility],
  ['showAction','Action button',visibility],
  ['showRun','Run button',visibility],
  ['tapWalk','Click or tap to walk',[[false,'Off'],[true,'On']]],
  ['dragWalk','Drag to walk',[[false,'Off'],[true,'On']]],
  ['cameraZoom','Camera',[[.8,'Wide'],[1,'Auto'],[1.25,'Close']]],
  ['showPad','Movement pad',[['auto','Auto'],['on','Always'],['off','Hidden']]],
  ['leftHanded','Move with',[[false,'Left hand'],[true,'Right hand']]],
  ['controlSize','Button size',[['compact','Compact'],['normal','Standard'],['large','Large']]],
  ['runMode','Run',[['hold','Hold'],['toggle','Tap to toggle'],['edge','Stick edge']]],
  ['fullScreen','Hide browser in games',[[true,'When available'],[false,'Keep browser']]],
  ['gamepadDeadzone','Gamepad deadzone',[[.1,'10%'],[.15,'15%'],[.2,'20%'],[.25,'25%'],[.35,'35%']]],
  ['gamepadSensitivity','Gamepad sensitivity',[[.75,'0.75×'],[1,'1×'],[1.25,'1.25×'],[1.5,'1.5×']]],
  ['gamepadAction','Gamepad Action',gamepadButtons],
  ['gamepadJump','Gamepad Jump',gamepadButtons],
  ['gamepadRun','Gamepad Run',gamepadButtons],
]
export function options(stored){
  const state={...defaults}
  for(const [key,,values] of fields)if(values.some(([v])=>v===stored?.[key]))state[key]=stored[key]
  if(state.showPad==='off'&&!state.tapWalk)state.showPad='auto'
  return state
}
// Move the existing elements so their listeners and account state survive.
export function arrangeShortcuts(doc,prefs){
  const get=id=>doc.getElementById(id)
  const top=get('hud'),bottom=get('hud-bottom')
  for(const [id,key] of [['profile','profileButton'],['talk','chatButton'],['settings','settingsButton'],['pad-toggle','padButton'],['menu','menuButton']]){
    const el=get(id)
    el.toggleAttribute('data-layout-hidden',prefs[key]==='hidden'&&id!=='settings')
    const parent=prefs[key]==='bottom'?bottom:top
    if(el.parentElement!==parent)parent.append(el)
  }
  top.querySelector('.sign').hidden=!prefs.showRoom
  get('keys').hidden=!prefs.showKeys
  for(const [id,key] of [['jump','showJump'],['act','showAction'],['run','showRun']]){
    get(id).toggleAttribute('data-layout-hidden',!prefs[key])
  }
}

export function settings(api,prefs,update){
  const root=api.panel('Settings')
  const form=document.createElement('div')
  root.append(form)
  form.className='control-prefs'
  const editor=document.createElement('button')
  editor.type='button'
  editor.textContent='Edit touch layout'
  editor.onclick=()=>api.layout.edit()
  const guide=document.createElement('small')
  guide.textContent='Drag a control or use the arrow keys. Adjust its size with the slider. Save separate layouts for portrait and landscape.'
  form.append(editor,guide)
  const selects=new Map()
  const info=document.createElement('small')
  const reset=document.createElement('button')
  reset.type='button'
  const done=document.createElement('button')
  done.type='button'
  function sync(){
    for(const [key,select] of selects)select.value=String(prefs[key])
    selects.get('showRun').disabled=prefs.runMode==='edge'
    info.textContent=prefs.tapWalk?'Tap a clear spot to walk there, or tap an object to approach and use it. Hold and drag to steer continuously.':'Use the pad, arrow keys, or drag to move. Tap an object within reach to use it.'
  }
  for(const [key,name,values] of fields){
    const section={chatButton:'Shortcuts',showJump:'Touch buttons',tapWalk:'Movement and camera',gamepadDeadzone:'Gamepad'}[key]
    if(section){
      const heading=document.createElement('h3')
      heading.textContent=section
      form.append(heading)
    }
    const label=document.createElement('label'),select=document.createElement('select')
    select.id='pref-'+key
    label.textContent=name
    for(const [v,title] of values)select.add(new Option(title,String(v)))
    select.onchange=()=>{
      const next={...prefs,[key]:values[select.selectedIndex][0]}
      if(key==='showPad'&&next.showPad==='off')next.tapWalk=true
      update(options(next))
      sync()
    }
    selects.set(key,select)
    label.append(select);form.append(label)
    if(key==='tapWalk')form.append(info)
  }
  const note=document.createElement('small')
  note.textContent='Hiding the pad turns on tap walking. Stick edge replaces the Run button. Push farther to run or sprint. Games always fill Super.'
  reset.textContent='Reset controls';reset.onclick=()=>{api.layout.resetAll();update({...defaults});sync()}
  done.textContent='Done';done.onclick=api.close
  const bar=document.createElement('div')
  bar.append(reset,done);form.append(note,bar)
  sync()
}

export const DRAG_DEADZONE_PX = 12
export const DRAG_RUN_PX = 56
export const DRAG_SPRINT_PX = 110

// A quick release commits a tap. When onDrag is supplied, holding and moving
// past 12px streams continuous directional input scaled into walk/run/sprint tiers.
export function tapTarget(canvas,enabled,commit,project=e=>e,onDrag=null){
  let point=null
  let winBound=false
  const hasDrag=typeof onDrag==='function'
  const win=canvas?.ownerDocument?.defaultView ?? (typeof window!=='undefined' ? window : null)
  const onWinEnd=e=>{
    if(!point)return
    if(e && e.type!=='blur' && e.pointerId!==undefined && point.id!==undefined && e.pointerId!==point.id)return
    clear()
  }
  const detachWin=()=>{
    if(!winBound || !win)return
    winBound=false
    win.removeEventListener?.('pointerup',onWinEnd)
    win.removeEventListener?.('pointercancel',onWinEnd)
    win.removeEventListener?.('blur',onWinEnd)
  }
  const attachWin=()=>{
    if(winBound || !win)return
    winBound=true
    win.addEventListener?.('pointerup',onWinEnd)
    win.addEventListener?.('pointercancel',onWinEnd)
    win.addEventListener?.('blur',onWinEnd)
  }
  const clear=()=>{
    const wasDragging=Boolean(point?.dragging)
    point=null
    detachWin()
    if(wasDragging&&hasDrag)onDrag(0,0,null)
  }
  canvas.oncontextmenu=e=>e.preventDefault()
  canvas.onpointerdown=e=>{
    if(!enabled())return clear()
    if(!e.isPrimary||e.button!==0)return
    if(!Number.isFinite(e.clientX)||!Number.isFinite(e.clientY))return
    if(point)clear()
    // The camera can move while a finger is down. Capture the floor point
    // now, but wait for the owner to release before starting any action.
    point={id:e.pointerId,x:e.clientX,y:e.clientY,target:project(e),dragging:false}
    attachWin()
    try{canvas.setPointerCapture?.(e.pointerId)}catch{}
  }
  canvas.onpointercancel=canvas.onlostpointercapture=e=>{
    if(!point||point.id!==e.pointerId)return
    clear()
  }
  canvas.onpointermove=e=>{
    if(!point||point.id!==e.pointerId)return
    if(e.buttons===0){clear();return}
    const dx=e.clientX-point.x,dy=e.clientY-point.y
    const dist=Math.hypot(dx,dy)
    if(!Number.isFinite(dist)||dist<=DRAG_DEADZONE_PX){
      if(point.dragging&&hasDrag)onDrag(0,0,null)
      return
    }
    if(!hasDrag){clear();return}
    if(!enabled()){clear();return}
    point.dragging=true
    const tier=dist>=DRAG_SPRINT_PX?'sprint':dist>=DRAG_RUN_PX?'run':'walk'
    onDrag(dx/dist,dy/dist,tier)
  }
  canvas.onpointerup=e=>{
    if(!point||point.id!==e.pointerId)return
    const start=point
    const wasDragging=start.dragging
    clear()
    if(!wasDragging&&enabled()&&Math.hypot(e.clientX-start.x,e.clientY-start.y)<=DRAG_DEADZONE_PX)commit(start.target)
  }
  return clear
}

export function pollGamepad(prefs=defaults,getGamepads=()=>globalThis.navigator?.getGamepads?.()??[]){
  const idle={x:0,y:0,fast:false,sprint:false,jump:false,action:false}
  let pads
  try{pads=typeof getGamepads==='function'?getGamepads():[]}catch{return idle}
  if(!pads || typeof pads[Symbol.iterator]!=='function')return idle
  let pad=null
  try{
    for(const candidate of pads){
      if(candidate&&candidate.connected!==false&&(Array.isArray(candidate.axes)||typeof candidate.axes?.length==='number'||Array.isArray(candidate.buttons)||typeof candidate.buttons?.length==='number')){
        pad=candidate;break
      }
    }
  }catch{return idle}
  if(!pad)return idle
  const cfg=prefs&&typeof prefs==='object'?prefs:defaults
  const deadzone=Number.isFinite(cfg.gamepadDeadzone)?Math.max(0,Math.min(0.9,cfg.gamepadDeadzone)):defaults.gamepadDeadzone
  const sensitivity=Number.isFinite(cfg.gamepadSensitivity)&&cfg.gamepadSensitivity>0?cfg.gamepadSensitivity:defaults.gamepadSensitivity
  const btnAction=Number.isInteger(cfg.gamepadAction)&&cfg.gamepadAction>=0?cfg.gamepadAction:defaults.gamepadAction
  const btnJump=Number.isInteger(cfg.gamepadJump)&&cfg.gamepadJump>=0?cfg.gamepadJump:defaults.gamepadJump
  const btnRun=Number.isInteger(cfg.gamepadRun)&&cfg.gamepadRun>=0?cfg.gamepadRun:defaults.gamepadRun
  const ax=Number.isFinite(pad.axes?.[0])?pad.axes[0]:0
  const ay=Number.isFinite(pad.axes?.[1])?pad.axes[1]:0
  const mag=Math.hypot(ax,ay)
  let x=0,y=0
  if(mag>deadzone){
    const norm=Math.min(1,((mag-deadzone)/Math.max(1e-6,1-deadzone))*sensitivity)
    x=(ax/mag)*norm
    y=(ay/mag)*norm
  }
  const pressed=idx=>{
    const b=pad.buttons?.[idx]
    return Boolean(b&&(b.pressed===true||(Number.isFinite(b.value)&&b.value>0.5)))
  }
  const fast=pressed(btnRun)
  const sprint=fast&&Math.hypot(x,y)>=0.92
  return {x,y,fast,sprint,jump:pressed(btnJump),action:pressed(btnAction)}
}

