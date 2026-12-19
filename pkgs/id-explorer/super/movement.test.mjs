import test from 'node:test'
import assert from 'node:assert/strict'
import {floor} from './floor.mjs'
import {movement,createTapWalk,gap} from './play.mjs'

// Exercise the game's actual footprint sizes and live gate getters, isolating
// one obstacle so surrounding chairs cannot accidentally make a table pass.
const settings={}
const read=(key,fallback)=>settings[key]??fallback
const {objects}=floor({catalog:[{id:'rally',title:'Rally'}],read})
const chair=objects.find(o=>o.kind==='chair'&&o.activity==='chess')
const rail=objects.find(o=>o.kind==='rail'&&o.gateKey==='rails1'&&o.w>500)
const gate=objects.find(o=>o.key==='gate1s')
const idle={x:0,y:0},right={x:1,y:0},south={x:0,y:1},run={...south,fast:true}

function driver(x,y,obstacles=[],hz=60) {
  const p={x,y,face:1,jump:0,emote:'',moving:false}
  const sounds=[]
  const controls=movement(p,{read,sound:name=>sounds.push(name)})
  function step(count=1,input=idle){
    for(let i=0;i<count;i++)controls.step(1/hz,input,obstacles)
  }
  return {p,sounds,...controls,step}
}

test('Speed oracle • a second at walk or run speed covers the same distance on a diagonal',()=>{
  for(const hz of [30,60,120])for(const fast of [false,true])for(const y of [0,1]){
    const {p,step}=driver(1100,2700,[],hz)
    step(hz,{x:-1,y,fast})
    assert.ok(Math.abs(Math.hypot(p.x-1100,p.y-2700)-(fast?278:155))<1e-6)
    assert.equal(p.face,-1)
    assert.equal(p.moving,true)
    step()
    assert.equal(p.moving,false)
  }
})

test('Pitch oracle • a sustained run and well-timed jump clear the rail or closed gate, walking needs an open gate',()=>{
  for(const hz of [30,60,120])for(const barrier of [rail,gate]){
    assert.equal(barrier.solid,true)
    const player=driver(barrier.x,barrier.y-75,[barrier],hz)
    player.jump(true)
    player.step(hz,run)
    assert.ok(player.p.y>barrier.y+15)
    assert.equal(player.p.jump,0)
    assert.deepEqual(player.sounds,['jump'])
    for(const [takeoff,input] of [[null,run],[false,south],[true,south]]){
      const slow=driver(barrier.x,barrier.y-57,[barrier],hz)
      if(takeoff!==null)slow.jump(takeoff)
      slow.step(hz,input)
      assert.ok(slow.p.y<=barrier.y-15)
    }
  }
  settings[gate.key]=false
  try{
    const player=driver(gate.x,gate.y-57,[gate])
    player.step(60,south)
    assert.ok(player.p.y>gate.y+15)
  }finally{delete settings[gate.key]}
})

test('Impact oracle • early and late attempts fall on the near side, remain grounded for 720 ms and recover control',()=>{
  // At 278 px/s the first contact is about 471 ms or 40 ms after takeoff.
  for(const distance of [146,26]){
    const player=driver(rail.x,rail.y-distance,[rail],100)
    const {p,step,sounds}=player
    player.jump(true)
    for(let i=0;i<55&&p.emote!=='fall';i++)step(1,run)
    assert.equal(p.emote,'fall')
    assert.ok(p.y<=rail.y-15)
    assert.equal(p.jump,0)
    assert.equal(p.moving,false)
    const y=p.y
    // Keep the chair within reach for both attempts. Otherwise the range check
    // alone would prevent sitting during the fall.
    const nearby={...chair,x:p.x+44,y:p.y}
    step(71,run)
    assert.equal(p.y,y)
    assert.equal(p.emote,'fall')
    player.jump(true)
    player.sit(nearby)
    assert.equal(player.seat(),null)
    assert.deepEqual(sounds,['jump','click'])
    step(2,run)
    assert.equal(p.emote,'')
    assert.equal(p.jump,0)
    assert.ok(p.y<=rail.y-15)
    player.sit(chair)
    assert.equal(player.seat(),null,'a distant seat is still out of reach')
    player.sit(nearby)
    assert.equal(player.seat(),nearby)
    player.stand()
    player.jump(false)
    step()
    assert.ok(p.jump>0)
  }
})

test('Perch oracle • jumping onto a chair is safe while still, the first step can cause a heavy fall',t=>{
  const roll=t.mock.method(Math,'random',()=>.79)
  const {p,jump,step}=driver(chair.x-52,chair.y,[chair])
  jump(false)
  step(20,right)
  step(20)
  assert.ok(Math.abs(p.x-chair.x)<1)
  assert.equal(p.jump,0)
  assert.equal(p.emote,'')
  assert.equal(roll.mock.callCount(),0)
  step(1,right)
  assert.equal(p.emote,'fall')
  assert.equal(roll.mock.callCount(),1)
  const x=p.x
  step(43,right)
  assert.equal(p.x,x)
  assert.equal(p.emote,'fall')
  step(2,right)
  assert.ok(p.x>x)
  assert.equal(p.emote,'')
  assert.equal(roll.mock.callCount(),1)
})

test('Balance oracle • a held direction on landing also rolls once and a drink raises the risk',t=>{
  let roll=.79
  const random=t.mock.method(Math,'random',()=>roll)
  for(const [draw,drunk,falls] of [[.79,0,true],[.8,0,false],[.9,0,false],[.9,.8,true]]){
    roll=draw
    const before=random.mock.callCount()
    const {p,jump,step}=driver(chair.x-82,chair.y,[chair])
    jump(false)
    step(32,right)
    assert.ok(p.jump>0)
    p.drunk=drunk
    step(1,right)
    assert.ok(Math.abs(p.x-chair.x)<6)
    assert.equal(p.emote==='fall',falls)
    step(4,right)
    assert.equal(random.mock.callCount(),before+1)
  }
})

test('Chair exit oracle • jumping off a perch leaves no balance check on the bare floor',t=>{
  const random=t.mock.method(Math,'random',()=>0)
  const {p,jump,step}=driver(chair.x-52,chair.y,[chair])
  jump(false)
  step(20,right)
  step(20)
  jump(false)
  step(40,right)
  assert.ok(p.x>chair.x+chair.w/2+10)
  assert.equal(p.emote,'')
  assert.equal(random.mock.callCount(),0)
})

test('Table oracle • every face of a lounge, card, chess or pool table blocks the whole run-jump arc',()=>{
  for(const kind of ['table','cards','chess','pool']){
    const table=objects.find(o=>o.kind===kind)
    for(const [x,y] of [[1,0],[-1,0],[0,1],[0,-1]])for(const phase of [0,6,12,18,24]){
      const half=(x?table.w:table.h)/2
      const {p,jump,step}=driver(table.x-x*(half+88),table.y-y*(half+88),[table])
      let distance
      for(let frame=0;frame<65;frame++){
        if(frame===phase)jump(true)
        step(1,{x,y,fast:true})
        distance=(table.x-p.x)*x+(table.y-p.y)*y-half
        assert.ok(distance>=10,kind+' penetration on frame '+frame)
      }
      assert.ok(distance<=10+278/60+1e-6,kind+' approach did not reach the table')
      assert.equal(p.jump,0)
    }
  }
})

test('Tap-to-walk oracle • reaches floor spots, stops at fixture edges, cancels on obstacles or manual input',()=>{
  // 1. Open floor walk reaches target and clears cleanly.
  const open=driver(1100,2700,[])
  const walkOpen=createTapWalk(open.p)
  walkOpen.set({x:1260,y:2700})
  for(let i=0;i<90&&walkOpen.target();i++){
    const dir=walkOpen.steer(1/60,idle)
    open.step(1,dir)
    walkOpen.afterStep(1/60,open.p.moving)
  }
  assert.equal(walkOpen.target(),null)
  assert.ok(Math.hypot(open.p.x-1260,open.p.y-2700)<=14)

  // 2. Fixture walk stops at usable edge (gap < 76) and invokes onArrive once.
  const fixture=objects.find(o=>o.kind==='chair'&&o.activity==='chess')
  const toFixture=driver(fixture.x-220,fixture.y,[fixture])
  const walkFix=createTapWalk(toFixture.p)
  let arrivedObj=null
  walkFix.set({x:fixture.x,y:fixture.y},fixture,obj=>{arrivedObj=obj})
  for(let i=0;i<150&&walkFix.target();i++){
    const dir=walkFix.steer(1/60,idle)
    toFixture.step(1,dir)
    walkFix.afterStep(1/60,toFixture.p.moving)
  }
  assert.equal(arrivedObj,fixture)
  assert.ok(gap(toFixture.p,fixture)<76)

  // 3. Solid rail cancels auto-walk cleanly without passing through.
  const blocked=driver(rail.x,rail.y-90,[rail])
  const walkBlocked=createTapWalk(blocked.p)
  walkBlocked.set({x:rail.x,y:rail.y+120})
  for(let i=0;i<120&&walkBlocked.target();i++){
    const dir=walkBlocked.steer(1/60,idle)
    blocked.step(1,dir)
    walkBlocked.afterStep(1/60,blocked.p.moving)
  }
  assert.equal(walkBlocked.target(),null)
  assert.ok(blocked.p.y<=rail.y-15)

  // 4. Manual steering immediately cancels active auto-walk.
  const manual=driver(1100,2700,[])
  const walkManual=createTapWalk(manual.p)
  walkManual.set({x:1400,y:2700})
  const overridden=walkManual.steer(1/60,{x:-1,y:0,fast:false})
  assert.equal(overridden.x,-1)
  assert.equal(walkManual.target(),null)
})
