// Local preferences are scoped by Launchpad profile and room in main.mjs.
export const defaults={tapWalk:false,leftHanded:false,controlSize:'normal',runMode:'hold',showPad:'auto',cameraZoom:1,fullScreen:true}
const fields=[
  ['tapWalk','Click or tap to walk',[[false,'Off'],[true,'On']]],
  ['cameraZoom','Camera',[[.8,'Wide'],[1,'Auto'],[1.25,'Close']]],
  ['showPad','Movement pad',[['auto','Auto'],['on','Always'],['off','Hidden']]],
  ['leftHanded','Move with',[[false,'Left hand'],[true,'Right hand']]],
  ['controlSize','Button size',[['compact','Compact'],['normal','Standard'],['large','Large']]],
  ['runMode','Run',[['hold','Hold'],['toggle','Tap to toggle'],['edge','Stick edge']]],
  ['fullScreen','Hide browser in games',[[true,'When available'],[false,'Keep browser']]]
]
export function options(stored){
  const state={...defaults}
  for(const [key,,values] of fields)if(values.some(([v])=>v===stored?.[key]))state[key]=stored[key]
  if(state.showPad==='off'&&!state.tapWalk)state.showPad='auto'
  return state
}
export function settings(api,prefs,update){
  const root=api.panel('Settings')
  const form=document.createElement('div')
  root.append(form)
  form.className='control-prefs'
  const selects=new Map()
  const info=document.createElement('small')
  const reset=document.createElement('button')
  const done=document.createElement('button')
  function sync(){
    for(const [key,select] of selects)select.value=String(prefs[key])
    info.textContent=prefs.tapWalk?'Tap a clear spot to walk there, or tap an object to approach and use it. Steer to stop.':'Use the pad or arrow keys to move. Tap an object within reach to use it.'
  }
  for(const [key,name,values] of fields){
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
  note.textContent='Hiding the pad turns on tap walking. Games always fill Super. Your browser may keep its bars visible.'
  reset.textContent='Reset controls';reset.onclick=()=>{update({...defaults});sync()}
  done.textContent='Done';done.onclick=api.close
  const bar=document.createElement('div')
  bar.append(reset,done);form.append(note,bar)
  sync()
}

// A release, not a drag or cancelled pointer, commits the action.
export function tapTarget(canvas,enabled,commit,project=e=>e){
  let point
  const clear=()=>{point=null}
  canvas.oncontextmenu=e=>e.preventDefault()
  canvas.onpointerdown=e=>{
    if(!enabled()||!e.isPrimary||e.button!==0)return clear()
    // The camera can move while a finger is down. Capture the floor point
    // now, but wait for the owner to release before starting any action.
    point={id:e.pointerId,x:e.clientX,y:e.clientY,target:project(e)}
    canvas.setPointerCapture(e.pointerId)
  }
  canvas.onpointercancel=canvas.onlostpointercapture=e=>{
    if(point?.id===e.pointerId)clear()
  }
  canvas.onpointermove=e=>{
    if(point?.id===e.pointerId&&Math.hypot(e.clientX-point.x,e.clientY-point.y)>12)clear()
  }
  canvas.onpointerup=e=>{
    if(point?.id!==e.pointerId)return
    const start=point;clear()
    if(enabled()&&Math.hypot(e.clientX-start.x,e.clientY-start.y)<=12)commit(start.target)
  }
  return clear
}
