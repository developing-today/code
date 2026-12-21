import {test} from 'node:test'
import assert from 'node:assert/strict'
import {recentScene} from './history.mjs'
test('Time review • snapshots keep only nearby motion and never include account fields, titles or free text',()=>{
  const r=recentScene()
  const p={x:0,y:0,id:'private',avatar:'private',game:'private',name:'private',emote:'private',text:'private',color:'private'}
  const others=[{...p,x:45,emote:'wave'},{...p,y:271},{...p,x:-481}]
  r.capture(0,p,others,true)
  others[0].x=1
  r.capture(50,p,others,true)
  r.capture(200,p,others,false)
  const f=r.read(200)
  assert.equal(f.length,2)
  assert.deepEqual(f.map(x=>x.actors.length),[2,1])
  assert.equal(f[0].actors[1].x,45)
  assert.equal(f[0].actors[1].emote,'wave')
  assert.equal(f[1].offline,true)
  assert.equal(f[0].actors[0].playing,true)
  assert.ok(!JSON.stringify(f).includes('private'))
})
test('Time review • bound burst, stale tab, rewind buffer and clear',()=>{
  const r=recentScene(),p={x:1,y:1},others=Array(128).fill(p)
  for(let t=0;t<90000;t+=200)r.capture(t,p,others,true)
  const f=r.read(90000)
  assert.equal(f[0].at,30000)
  assert.equal(f.length,300)
  assert.equal(f.at(-1).actors.length,96)
  assert.equal(r.read(150001).length,0)
  r.capture(151000,p,[],true)
  r.clear()
  assert.equal(r.read(151000).length,0)
})
