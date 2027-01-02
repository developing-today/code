import test from 'node:test'
import assert from 'node:assert/strict'
import {race,step,result,events} from '../live/races/course.mjs'
import {appKey} from '../community/app-keys.mjs'
for(const id of Object.keys(events))test(id+' oracle: all three courses finish, retain finite position and record exactly once',()=>{
  assert.ok(appKey('id.summit.v1.'+id))
  for(let stage=1;stage<=3;stage++){
    const s=race(id,stage)
    for(let tick=0;tick<18000&&!s.finished;tick++){
      const target=s.gates.find(g=>g.z>s.z)
      const dx=(s.ball?0:target?.x??0)-s.x
      step(s,1/60,dx*3,s.ball?target?.z-s.z<14:true,false)
      assert.ok(Math.abs(s.x)<=1.06&&Number.isFinite(s.v))
    }
    assert.ok(s.finished)
    assert.ok(s.gates.every(g=>typeof g.hit==='boolean'))
    if(s.ball||s.boat||s.ski)assert.ok(s.hits>s.gates.length/2)
    const before=result(s);step(s,1/60,-1,true,true);assert.deepEqual(result(s),before)
  }
})
test('oracle: control effects differ, gate misses cost time and boost is finite',()=>{
  for(const id of Object.keys(events)){
    const a=race(id),b=race(id)
    for(let i=0;i<24;i++){step(a,1/60,0,true,false);step(b,1/60,0,false,true)}
    assert.ok(a.v>b.v)
    if(a.ball)assert.ok(a.jump>0)
    if(a.car)assert.ok(a.energy<1)
    if(a.boat||a.ski){
      a.x=-1;a.z=a.gates[0].z-.001
      step(a,1/60,0,false,false)
      assert.equal(a.penalty,3)
    }
  }
})

test('summit-circuit (racecar): spawns zero ramps and zero water wakes on asphalt',()=>{
  for(let stage=1;stage<=3;stage++){
    const s=race('summit-circuit',stage)
    assert.equal(s.ramps.length,0,'racecar must not spawn yellow ramps')
    assert.equal(s.wakes.length,0,'racecar must not spawn water wakes')
  }
})

test('powder-gates (ski): SkiFree obstacles (trees, rocks, stumps, moguls) and escalating Yeti chaser',()=>{
  const s=race('powder-gates',1)
  assert.ok(s.trees.length>0,'ski must generate on-slope trees')
  assert.ok(s.rocks.length>0,'ski must generate on-slope rocks')
  assert.ok(s.stumps.length>0,'ski must generate on-slope stumps')
  assert.ok(s.moguls.length>0,'ski must generate on-slope moguls')
  assert.ok(s.yeti&&s.yeti.active===false,'yeti starts inactive')

  // Mogul hop launches skier into air
  const sMogul=race('powder-gates',1)
  sMogul.v=sMogul.limit
  sMogul.z=sMogul.moguls[0].z-0.5
  sMogul.x=sMogul.moguls[0].x
  for(let i=0;i<5;i++)step(sMogul,1/60,0,false,false)
  assert.ok(sMogul.jump>0||sMogul.vy>0,'mogul must bounce/launch skier')

  // Tree collision causes tumble + damage + penalty
  const sTree=race('powder-gates',1)
  sTree.v=sTree.limit
  sTree.z=sTree.trees[0].z
  sTree.x=sTree.trees[0].x
  step(sTree,1/60,0,false,false)
  assert.ok(sTree.damage>=1,'hitting a tree must increment damage')
  assert.ok(sTree.penalty>=2.5,'hitting a tree must add time penalty')
  assert.ok(sTree.spinout>0,'hitting a tree must trigger tumble/spinout')

  // Jumping clears stumps without penalty
  const sStumpJump=race('powder-gates',1)
  sStumpJump.v=sStumpJump.limit
  sStumpJump.z=sStumpJump.stumps[0].z
  sStumpJump.x=sStumpJump.stumps[0].x
  sStumpJump.jump=0.5
  sStumpJump.vy=2
  step(sStumpJump,1/60,0,false,false)
  assert.equal(sStumpJump.damage,0,'jumping over a stump must avoid collision')

  // Yeti activates past 65% of course and escalates on stage 2/3
  const sYeti=race('powder-gates',1)
  sYeti.v=sYeti.limit
  sYeti.z=sYeti.length*0.66
  step(sYeti,1/60,0,true,false)
  assert.equal(sYeti.yeti.active,true,'yeti must activate past 65% of course')
  const yzBefore=sYeti.yeti.z
  for(let i=0;i<30;i++)step(sYeti,1/60,0,true,false)
  assert.ok(sYeti.yeti.z>yzBefore,'active yeti must pursue skier downslope')
  const sYeti3=race('powder-gates',3)
  assert.ok(sYeti3.yeti.speed>sYeti.yeti.speed,'yeti speed must escalate on higher stages')
})

test('windward (sailboat): player wind shadow slows upwind-shadowed rival and rival recovers when clear',()=>{
  const s=race('windward',1)
  s.v=20
  s.z=120
  s.x=0
  s.wind=0
  s.windAngle=0
  // Place rival directly downwind (behind player in wind-shadow cone)
  const r=s.rivals[0]
  r.z=s.z-12
  r.x=0
  r.speedMult=1
  for(let i=0;i<30;i++){
    r.x=s.x
    step(s,1/60,0,true,false)
  }
  assert.equal(r.shadowed,true,'rival in player wind shadow cone must be marked shadowed')
  assert.ok(r.speedMult<0.95,'shadowed rival speedMult must decrease')
  const slowedMult=r.speedMult

  // Move rival clear of wind shadow and confirm recovery
  r.z=s.z+40
  for(let i=0;i<40;i++)step(s,1/60,0,true,false)
  assert.equal(r.shadowed,false,'rival ahead/clear of player must not be shadowed')
  assert.ok(r.speedMult>slowedMult,'clear rival speedMult must recover')
})

test('powerboat: turbo activation decrements turboLeft, gates on > 0, and green pickups refill',()=>{
  const s=race('powerboat',1)
  assert.equal(s.turboLeft,3,'powerboat starts with 3 turbo charges')
  // Activate 3 distinct turbo bursts (press -> release -> press)
  for(let burst=0;burst<3;burst++){
    step(s,1/60,0,true,false)
    assert.equal(s.turboLeft,2-burst,'each turbo burst activation must decrement turboLeft')
    assert.equal(s.turboActive,true,'turbo must activate while charges remain')
    step(s,1/60,0,false,false)
    assert.equal(s.turboActive,false,'releasing action ends turbo burst')
  }
  // 4th attempt with 0 charges must not activate turbo
  step(s,1/60,0,true,false)
  assert.equal(s.turboLeft,0)
  assert.equal(s.turboActive,false,'turbo must not activate when turboLeft === 0')

  // Collecting a green turbo pickup refills turboLeft and allows another burst
  s.z=s.pickups[0].z
  s.x=s.pickups[0].x
  step(s,1/60,0,false,false)
  assert.equal(s.pickups[0].taken,true,'pickup must be collected')
  assert.equal(s.turboLeft,1,'turbo pickup must refill turboLeft')
  step(s,1/60,0,true,false)
  assert.equal(s.turboActive,true,'refilled turbo charge must allow activation')
  assert.equal(s.turboLeft,0,'refilled turbo burst must decrement turboLeft')
})
