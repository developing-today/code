import assert from 'node:assert/strict'
import {test} from 'node:test'
import {advance,claim,decode,hoop,idle,over,passTurn,rallyGame,release,replayRally,serve,snapshot} from './rally.mjs'
import {createRun,verifyRun} from './sdk.mjs'

test('Rally physics oracle • ceiling, rail, hoop, paddle, miss and terminal states',()=>{
  const s=serve(8)
  assert.ok(advance({...s,x:453,vx:3}).vx<0)
  assert.ok(advance({...s,y:56}).vy>0)
  assert.equal(advance({...s,x:hoop({...s,tick:1}),y:121}).score,4)
  assert.equal(advance({...s,x:30,y:121}).score,0)
  const hit=advance({...s,y:311,vy:4})
  assert.ok(hit.vy<0)
  assert.equal(hit.score,1)
  assert.equal(advance({...s,y:354,vy:4}).lives,2)
  const end=advance({...s,y:354,vy:4,lives:1})
  assert.ok(over(end))
  assert.equal(advance(end),end)
})

test('Rally replay oracle • same seed and changed controls reproduce every sampled tick',()=>{
  const input=[{tick:0,control:'keys',angle:-1},{tick:17,control:'pointer',power:270},{tick:28,control:'keys',angle:1}]
  for (const seed of [0,17,123,999]) {
    let s=serve(seed)
    for (let i=0;i<150;i++) {
      s=advance(s,i<17 ? {direction:-1} : i<28 ? {target:270} : {direction:1})
      if (i%15===0) assert.deepEqual(s,replayRally(seed,input,i+1))
    }
  }
})

test('Rally snapshot oracle • phone input stays bounded, compact frames round-trip and corrupt data fails closed',()=>{
  for (const seed of [0,99,999]) {
    let s=serve(seed)
    while (!over(s)) {
      s=advance(s,{target:Math.round(s.x)})
      const text=snapshot(s,false)
      assert.ok(text.length<=64)
      assert.equal(snapshot(decode(text),false),text)
      assert.ok(s.pad>25&&s.pad<455&&s.tick<=1440)
    }
  }
  for (const bad of [null,'[0]','{}','oops','x'.repeat(201),snapshot({...serve(),lives:91},true)])
    assert.equal(decode(bad),null)
})

test('Rally shared-turn model • six alternating turns, no theft, no timeout score, fresh match',()=>{
  let room=idle()
  for (let i=0;i<6;i++) {
    const id=i%2 ? 'p2' : 'p1'
    room=claim(room,id,123)
    assert.equal(room.turn,id)
    assert.equal(claim(room,'p3',124),null)
    assert.equal(release(room,'p3',124,1),null)
    assert.equal(release(room,id,room.until,12),null)
    assert.ok(claim(room,'p3',room.until))
    room=release(room,id,124,i)
  }
  assert.deepEqual(room,{...idle(),round:6,a:6,b:9})
  assert.deepEqual(claim(room,'p1',456),claim(idle(),'p1',456))
})

test('Rally SDK oracle • a paused frame cannot advance continuously, explicit stepping stays unranked',()=>{
  const run=createRun(rallyGame,{id:'trial',seed:17,online:()=>false})
  run.input({direction:1})
  assert.throws(()=>run.input({target:900}))
  run.tick()
  run.pause()
  assert.throws(()=>run.tick())
  assert.equal(run.nextTick().tick,2)
  run.resume()
  run.end()
  const report=verifyRun(rallyGame,run.export())
  assert.ok(report.ok&&report.offline&&report.assisted)
  assert.equal(report.eligible,false)
})

test('Rally handoff oracle • closing before ack waits for the exact owned lease and skips later claims',()=>{
  const lease=claim(idle(),'player',100)
  const sent=[], pending=[]
  let writable=false, room=lease
  const host={
    player:{id:'player'},online:()=>true,read:()=>room,writable:()=>writable,
    write:(key,data)=>sent.push([key,data])
  }
  const close=()=>passTurn(host,lease,9,()=>101,fn=>pending.push(fn))
  close()
  assert.equal(sent.length,0)
  writable=true
  pending.shift()()
  assert.deepEqual(sent,[['rally',release(lease,'player',101,9)]])
  writable=false
  close()
  room=claim(idle(),'player',102)
  writable=true
  pending.shift()()
  assert.equal(sent.length,1)
})
