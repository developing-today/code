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
