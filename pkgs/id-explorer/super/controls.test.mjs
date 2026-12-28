import test from 'node:test'
import assert from 'node:assert/strict'
import {defaults,options,pollGamepad,tapTarget} from './controls.mjs'
import {cabinetURL,cabinetBack} from './cabinet.mjs'
test('oracle: preferred defaults match Screenshot #44 and include dragWalk and gamepad controls',()=>{
  assert.deepEqual(defaults,{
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
  })
})
test('untrusted stale settings cannot lock out all movement or break the camera',()=>{
  assert.deepEqual(options({tapWalk:'yes',controlSize:'huge',cameraZoom:0,gamepadDeadzone:9,gamepadAction:99}),defaults)
  assert.deepEqual(options({tapWalk:false,showPad:'off'}),{...defaults,tapWalk:false,showPad:'auto'})
  assert.deepEqual(options({tapWalk:true,showPad:'off',cameraZoom:1.25}),{...defaults,tapWalk:true,showPad:'off',cameraZoom:1.25})
})
test('tap commits once only on uninterrupted primary release',()=>{
  const canvas={setPointerCapture(){}}
  let n=0
  const reset=tapTarget(canvas,()=>true,()=>n++)
  const e={pointerId:4,button:0,isPrimary:true,clientX:3,clientY:10}
  const secondary={pointerId:5,button:0,isPrimary:false,clientX:3,clientY:10}
  const rightClick={pointerId:6,button:2,isPrimary:true,clientX:3,clientY:10}
  const down=()=>canvas.onpointerdown(e),up=()=>canvas.onpointerup(e)
  down();reset();up()
  down();canvas.onpointermove({...e,clientX:21});up()
  down();canvas.onpointercancel(e);up()
  // Lone secondary finger and non-primary button never start a tap.
  canvas.onpointerdown(secondary);canvas.onpointerup(secondary)
  canvas.onpointerdown(rightClick);canvas.onpointerup(rightClick)
  assert.equal(n,0)
  // Secondary finger and non-primary button during an active primary tap do not cancel it.
  down()
  canvas.onpointerdown(secondary)
  canvas.onpointermove({...secondary,clientX:80})
  canvas.onpointerup(secondary)
  canvas.onpointercancel(secondary)
  canvas.onpointerdown(rightClick)
  canvas.onpointerup(rightClick)
  up();up()
  assert.equal(n,1)
})
test('oracle: drag-to-follow streams walk/run/sprint tiers past 12px and cancels cleanly without firing tap commit',()=>{
  const canvas={setPointerCapture(){}}
  const taps=[],drags=[]
  const reset=tapTarget(canvas,()=>true,t=>taps.push(t),e=>({x:e.clientX,y:e.clientY}),(dx,dy,tier)=>drags.push([dx,dy,tier]))
  const base={pointerId:9,button:0,isPrimary:true,clientX:100,clientY:100}
  canvas.onpointerdown(base)
  // Inside 12px deadzone -> neither drag nor cancel.
  canvas.onpointermove({...base,clientX:108,clientY:100})
  assert.deepEqual(drags,[])
  // Walk tier (12 < dist < 56).
  canvas.onpointermove({...base,clientX:130,clientY:100})
  // Run tier (56 <= dist < 110).
  canvas.onpointermove({...base,clientX:170,clientY:100})
  // Sprint tier (dist >= 110).
  canvas.onpointermove({...base,clientX:230,clientY:100})
  canvas.onpointerup({...base,clientX:230,clientY:100})
  assert.deepEqual(taps,[])
  assert.deepEqual(drags,[
    [1,0,'walk'],
    [1,0,'run'],
    [1,0,'sprint'],
    [0,0,null],
  ])
  // Cancelled drag and explicit reset both emit [0,0,null].
  drags.length=0
  canvas.onpointerdown(base)
  canvas.onpointermove({...base,clientX:100,clientY:160})
  canvas.onpointercancel(base)
  assert.deepEqual(drags,[[0,1,'run'],[0,0,null]])
  drags.length=0
  canvas.onpointerdown(base)
  canvas.onpointermove({...base,clientX:100,clientY:220})
  reset()
  assert.deepEqual(drags,[[0,1,'sprint'],[0,0,null]])
})
test('oracle: pollGamepad applies radial deadzone, sensitivity scaling, sprint detection, and button remapping',()=>{
  const btn=pressed=>({pressed,value:pressed?1:0})
  const prefs={gamepadDeadzone:.2,gamepadSensitivity:1.25,gamepadAction:2,gamepadJump:3,gamepadRun:7}
  // Inside deadzone -> zeroed axes.
  assert.deepEqual(
    pollGamepad(prefs,()=>[{connected:true,axes:[0.12,-0.1],buttons:[]}]),
    {x:0,y:0,fast:false,sprint:false,jump:false,action:false},
  )
  // Outside deadzone with remapped buttons and full-deflection run -> sprint.
  const buttons=Array.from({length:8},()=>btn(false))
  buttons[2]=btn(true);buttons[3]=btn(true);buttons[7]=btn(true)
  const out=pollGamepad(prefs,()=>[{connected:true,axes:[0.95,0],buttons}])
  assert.ok(out.x>0.99&&out.x<=1)
  assert.equal(out.y,0)
  assert.equal(out.fast,true)
  assert.equal(out.sprint,true)
  assert.equal(out.action,true)
  assert.equal(out.jump,true)
  // Analog trigger >0.5 counts as pressed, default button indices stay quiet when remapped.
  const partial=pollGamepad(prefs,()=>[{connected:true,axes:[0.5,0],buttons:[btn(true),btn(true),btn(false),btn(false),btn(false),btn(true),btn(false),{pressed:false,value:0.8}]}])
  assert.equal(partial.fast,true)
  assert.equal(partial.sprint,false)
  assert.equal(partial.action,false)
  assert.equal(partial.jump,false)
  assert.ok(Math.abs(partial.x-Math.min(1,((0.5-0.2)/0.8)*1.25))<1e-9)
  // Disconnected or missing pads return idle.
  assert.deepEqual(pollGamepad(prefs,()=>[{connected:false,axes:[1,1],buttons:[btn(true)]}]),{x:0,y:0,fast:false,sprint:false,jump:false,action:false})
})
test('a cabinet identifies the game and keeps the guest on this origin',()=>{
  const url=(launch,id='bricks')=>cabinetURL({id,launch},'https://example.org')?.href
  for(const bad of ['https://elsewhere.org/try/player/','//other/try/player/','/try/../api/','javascript:alert(1)','https://person@example.org/try/player/'])
    assert.equal(url(bad),undefined)
  assert.equal(url('/try/player/?app=bricks'),'https://example.org/try/player/?app=bricks&return=super&cabinet=1')
  assert.equal(url('/try/live/?seed=11'),'https://example.org/try/live/?seed=11&return=super&cabinet=1')
  assert.equal(url('/try/player/?app=irc&room=links','irc'),'https://example.org/try/player/?app=irc&room=links&return=super')
})

import {sample} from './history.mjs'
test('journal keeps exact settings and the selected seat without unrelated text',()=>{
  const point={x:-1050,y:3020}
  const core={tapWalk:true,dragWalk:true,leftHanded:true,showPad:'off',runMode:'edge',cameraZoom:.8,controlSize:'large',fullScreen:true,
    gamepadDeadzone:.2,gamepadSensitivity:1,gamepadAction:0,gamepadJump:1,gamepadRun:5}
  const data={...defaults,...core}
  const write=(type,payload)=>sample(type,payload,point,3,5,true)
  assert.deepEqual(write('settings',{...data,extra:'private'}),{...point,...core,seq:3,at:5,type:'settings',offline:false})
  assert.equal(write('settings',{showPad:'private'}).showPad,undefined)
  assert.equal(write('chat',data).tapWalk,undefined)
  const pose=write('pose',{emote:'sit',seat:{x:-1084,y:3036}})
  assert.deepEqual([pose.x,pose.y,pose.seatX,pose.seatY],[-1050,3020,-1084,3036])
})

test('press oracle • commit the original world point only for the pointer that pressed',()=>{
  const canvas={setPointerCapture(){}},hits=[]
  let left=100
  const event={pointerId:17,button:0,isPrimary:true,clientX:20,clientY:60}
  tapTarget(canvas,()=>true,target=>hits.push(target),e=>left+e.clientX)
  canvas.onpointerdown(event)
  left=200
  canvas.onlostpointercapture({...event,pointerId:16})
  canvas.onpointercancel({...event,pointerId:18})
  assert.deepEqual(hits,[])
  canvas.onpointerup({...event,clientX:23})
  assert.deepEqual(hits,[120])
  canvas.onpointerdown(event)
  canvas.onlostpointercapture(event)
  canvas.onpointerup(event)
  assert.deepEqual(hits,[120])
})


test('Back closes the cabinet once in the same hotel and X consumes only its own entry',()=>{
  for(const native of [true,false]){
    const host=new EventTarget(), original={room:'hotel'}
    let count=0,closed=0,release
    host.history={state:original,pushState(s){this.state=s},back(){
      count++;this.state=original;host.dispatchEvent(new Event('popstate'))
    }}
    const api={onClose(fn){release=fn},close(){closed++;release()}}
    cabinetBack(api,host)
    if(native)host.history.back()
    else api.close()
    host.dispatchEvent(new Event('popstate'))
    assert.equal(count,1)
    assert.equal(closed,1)
    assert.equal(host.history.state,original)
  }
})

test('drag-to-follow zeroes motion when returning inside the deadzone without firing a tap',()=>{
  const canvas={setPointerCapture(){}}
  const taps=[],drags=[]
  tapTarget(canvas,()=>true,t=>taps.push(t),e=>({x:e.clientX,y:e.clientY}),(dx,dy,tier)=>drags.push([dx,dy,tier]))
  const base={pointerId:11,button:0,isPrimary:true,clientX:100,clientY:100}
  canvas.onpointerdown(base)
  canvas.onpointermove({...base,clientX:140,clientY:100})
  canvas.onpointermove({...base,clientX:104,clientY:100})
  canvas.onpointerup({...base,clientX:104,clientY:100})
  assert.deepEqual(taps,[])
  assert.deepEqual(drags,[[1,0,'walk'],[0,0,null],[0,0,null]])
})

test('oracle: secondary fingers and non-primary buttons do not cancel an active primary drag while disabled clears it',()=>{
  const canvas={setPointerCapture(){}}
  let active=true
  const taps=[],drags=[]
  tapTarget(canvas,()=>active,t=>taps.push(t),e=>({x:e.clientX,y:e.clientY}),(dx,dy,tier)=>drags.push([dx,dy,tier]))
  const primary={pointerId:21,button:0,isPrimary:true,clientX:100,clientY:100}
  const second={pointerId:22,button:0,isPrimary:false,clientX:300,clientY:300}
  const right={pointerId:23,button:2,isPrimary:true,clientX:250,clientY:250}
  canvas.onpointerdown(primary)
  canvas.onpointermove({...primary,clientX:130,clientY:100})
  assert.deepEqual(drags,[[1,0,'walk']])
  // Secondary finger lifecycle + non-primary button must not emit [0,0,null] or stop drag.
  canvas.onpointerdown(second)
  canvas.onpointermove({...second,clientX:400,clientY:300})
  canvas.onpointerup({...second,clientX:400,clientY:300})
  canvas.onpointercancel(second)
  canvas.onlostpointercapture(second)
  canvas.onpointerdown(right)
  canvas.onpointerup(right)
  assert.deepEqual(drags,[[1,0,'walk']])
  // Primary drag continues cleanly into run/sprint and ends once on primary pointerup.
  canvas.onpointermove({...primary,clientX:170,clientY:100})
  canvas.onpointermove({...primary,clientX:230,clientY:100})
  canvas.onpointerup({...primary,clientX:230,clientY:100})
  assert.deepEqual(taps,[])
  assert.deepEqual(drags,[[1,0,'walk'],[1,0,'run'],[1,0,'sprint'],[0,0,null]])
  // Disabling controls still clears an in-flight drag on pointerdown.
  drags.length=0
  canvas.onpointerdown(primary)
  canvas.onpointermove({...primary,clientX:170,clientY:100})
  active=false
  canvas.onpointerdown(second)
  assert.deepEqual(drags,[[1,0,'run'],[0,0,null]])
})

test('regression: tapTarget ignores idle undefined pointerId events and non-finite coordinates without throwing or emitting NaN',()=>{
  const canvas={setPointerCapture(){}}
  const taps=[],drags=[]
  tapTarget(canvas,()=>true,t=>taps.push(t),e=>({x:e.clientX,y:e.clientY}),(dx,dy,tier)=>drags.push([dx,dy,tier]))

  // Idle events with missing/undefined pointerId must never throw.
  assert.doesNotThrow(()=>canvas.onpointermove({clientX:10,clientY:10}))
  assert.doesNotThrow(()=>canvas.onpointerup({clientX:10,clientY:10}))
  assert.doesNotThrow(()=>canvas.onpointercancel({}))
  assert.doesNotThrow(()=>canvas.onlostpointercapture({}))
  assert.deepEqual(taps,[])
  assert.deepEqual(drags,[])

  // Non-finite pointerdown coordinates are rejected before starting tracking.
  for(const bad of [
    {pointerId:1,button:0,isPrimary:true,clientX:Number.NaN,clientY:100},
    {pointerId:1,button:0,isPrimary:true,clientX:100,clientY:Number.NaN},
    {pointerId:1,button:0,isPrimary:true,clientX:Number.POSITIVE_INFINITY,clientY:100},
  ]){
    canvas.onpointerdown(bad)
    canvas.onpointermove({...bad,clientX:200,clientY:100})
    canvas.onpointerup({...bad,clientX:200,clientY:100})
  }
  assert.deepEqual(taps,[])
  assert.deepEqual(drags,[])

  // Non-finite pointermove coordinates during an active drag must never emit NaN vectors.
  const base={pointerId:7,button:0,isPrimary:true,clientX:100,clientY:100}
  canvas.onpointerdown(base)
  canvas.onpointermove({...base,clientX:Number.NaN,clientY:100})
  canvas.onpointermove({...base,clientX:100,clientY:Number.POSITIVE_INFINITY})
  assert.deepEqual(drags,[])
  // Dragging continues normally on valid moves and stops cleanly on non-finite move / pointerup.
  canvas.onpointermove({...base,clientX:140,clientY:100})
  canvas.onpointermove({...base,clientX:Number.NaN,clientY:100})
  canvas.onpointerup({...base,clientX:140,clientY:100})
  assert.deepEqual(taps,[])
  for(const [dx,dy] of drags){
    assert.ok(Number.isFinite(dx)&&Number.isFinite(dy),`drag vector must stay finite, got [${dx}, ${dy}]`)
  }
  assert.deepEqual(drags,[[1,0,'walk'],[0,0,null],[0,0,null]])
})

test('oracle: tapTarget stops sprint drag via window pointerup/pointercancel/blur when setPointerCapture throws and on buttons === 0',()=>{
  const listeners=new Map()
  const win={
    addEventListener(type,fn){
      if(!listeners.has(type))listeners.set(type,new Set())
      listeners.get(type).add(fn)
    },
    removeEventListener(type,fn){
      listeners.get(type)?.delete(fn)
    },
    dispatch(ev){
      for(const fn of [...(listeners.get(ev.type)??[])])fn(ev)
    },
    count(){
      let n=0
      for(const s of listeners.values())n+=s.size
      return n
    },
  }
  const canvas={
    ownerDocument:{defaultView:win},
    setPointerCapture(){throw new Error('InvalidPointerId')},
  }
  const taps=[],drags=[]
  tapTarget(canvas,()=>true,t=>taps.push(t),e=>({x:e.clientX,y:e.clientY}),(dx,dy,tier)=>drags.push([dx,dy,tier]))

  // 1. Capture throws -> sprint drag -> foreign window pointerup ignored -> matching window pointerup stops drag & detaches all window listeners
  const base={pointerId:1,button:0,isPrimary:true,clientX:100,clientY:100}
  canvas.onpointerdown(base)
  assert.equal(win.count(),3,'active press binds pointerup/pointercancel/blur on window')
  canvas.onpointermove({...base,buttons:1,clientX:250,clientY:100})
  assert.deepEqual(drags,[[1,0,'sprint']])
  win.dispatch({type:'pointerup',pointerId:99,clientX:900,clientY:900})
  assert.equal(win.count(),3,'foreign pointerup must not stop active drag')
  win.dispatch({type:'pointerup',pointerId:1,clientX:900,clientY:900})
  assert.equal(win.count(),0,'matching window pointerup detaches all window listeners')
  assert.deepEqual(drags,[[1,0,'sprint'],[0,0,null]])
  // Subsequent hover with buttons: 0 emits nothing
  canvas.onpointermove({...base,buttons:0,clientX:260,clientY:100})
  assert.deepEqual(drags,[[1,0,'sprint'],[0,0,null]])

  // 2. window pointercancel and blur stop active drag and detach listeners
  drags.length=0
  canvas.onpointerdown({...base,pointerId:2})
  canvas.onpointermove({...base,pointerId:2,buttons:1,clientX:250,clientY:100})
  win.dispatch({type:'pointercancel',pointerId:2})
  assert.equal(win.count(),0)
  assert.deepEqual(drags,[[1,0,'sprint'],[0,0,null]])

  drags.length=0
  canvas.onpointerdown({...base,pointerId:3})
  canvas.onpointermove({...base,pointerId:3,buttons:1,clientX:250,clientY:100})
  win.dispatch({type:'blur'})
  assert.equal(win.count(),0)
  assert.deepEqual(drags,[[1,0,'sprint'],[0,0,null]])

  // 3. canvas.onpointermove with e.buttons === 0 immediately stops active drag
  drags.length=0
  canvas.onpointerdown({...base,pointerId:4})
  canvas.onpointermove({...base,pointerId:4,buttons:1,clientX:250,clientY:100})
  canvas.onpointermove({...base,pointerId:4,buttons:0,clientX:260,clientY:100})
  assert.equal(win.count(),0)
  assert.deepEqual(drags,[[1,0,'sprint'],[0,0,null]])
  assert.deepEqual(taps,[])
})




test('oracle: shortcuts accept only known positions and settings cannot be hidden',()=>{
  for(const value of ['hidden','top','bottom','',false,null,42]){
    const prefs=options({chatButton:value,menuButton:value,settingsButton:value,showAction:value})
    assert.equal(prefs.settingsButton,value==='bottom'?'bottom':'top')
    assert.equal(prefs.chatButton,['hidden','top'].includes(value)?value:'bottom')
    assert.equal(prefs.menuButton,['hidden','bottom'].includes(value)?value:'top')
    assert.equal(prefs.showAction,value!==false)
  }
})
