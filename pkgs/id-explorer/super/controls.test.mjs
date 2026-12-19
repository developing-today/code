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
