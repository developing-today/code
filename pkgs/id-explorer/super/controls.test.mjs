import test from 'node:test'
import assert from 'node:assert/strict'
import {defaults,options,tapTarget} from './controls.mjs'
import {cabinetURL} from './cabinet.mjs'
test('untrusted stale settings cannot lock out all movement or break the camera',()=>{
  assert.deepEqual(options({tapWalk:'yes',showPad:'off',controlSize:'huge',cameraZoom:0}),defaults)
  assert.deepEqual(options({tapWalk:true,showPad:'off',cameraZoom:1.25}),{...defaults,tapWalk:true,showPad:'off',cameraZoom:1.25})
})
test('tap commits once only on uninterrupted primary release',()=>{
  const canvas={setPointerCapture(){}}
  let n=0
  const reset=tapTarget(canvas,()=>true,()=>n++)
  const e={pointerId:4,button:0,isPrimary:true,clientX:3,clientY:10}
  const down=()=>canvas.onpointerdown(e),up=()=>canvas.onpointerup(e)
  down();reset();up()
  down();canvas.onpointermove({...e,clientX:21});up()
  down();canvas.onpointercancel(e);up()
  down();canvas.onpointerdown({...e,isPrimary:false,pointerId:5});up()
  assert.equal(n,0)
  down();up();up()
  assert.equal(n,1)
})
test('a cabinet identifies the game and keeps the guest on this origin',()=>{
  const url=(launch,id='bricks')=>cabinetURL({id,launch},'https://example.org')?.href
  for(const bad of ['https://elsewhere.org/try/player/','//other/try/player/','/try/../api/','javascript:alert(1)','https://person@example.org/try/player/'])
    assert.equal(url(bad),undefined)
  assert.equal(url('/try/player/?app=bricks'),'https://example.org/try/player/?app=bricks&cabinet=1')
  assert.equal(url('/try/live/?seed=11'),'https://example.org/try/live/?seed=11&cabinet=1')
  assert.equal(url('/try/player/?app=irc&room=links','irc'),'https://example.org/try/player/?app=irc&room=links')
})

import {sample} from './history.mjs'
test('journal keeps exact settings and the selected seat without unrelated text',()=>{
  const point={x:-1050,y:3020}
  const data={...defaults,tapWalk:true,leftHanded:true,showPad:'off',runMode:'edge',cameraZoom:.8,controlSize:'large'}
  const write=(type,payload)=>sample(type,payload,point,3,5,true)
  assert.deepEqual(write('settings',{...data,extra:'private'}),{...point,...data,seq:3,at:5,type:'settings',offline:false})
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
