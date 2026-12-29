import test from 'node:test'
import assert from 'node:assert/strict'
import {floor,spawn} from './floor.mjs'
import {catalog,gap,movement,near} from './play.mjs'
import {warehouse,WAREHOUSE_W,WAREHOUSE_H} from './tube.mjs'
import {clickWalk,destinations} from './walk.mjs'
import {obstacleMap,validateTrace,controls} from './world.mjs'

function hotel(start=spawn){
  const p={...start},states={},actions=[],messages=[],log=[]
  const api={
    player:p,catalog:catalog([]),read:(key,d)=>states[key]??d,local:(_,d)=>d,
    validating:()=>!!states.validating,log:(kind,value)=>log.push([kind,value]),
    say:s=>messages.push(s),sound(){}
  }
  Object.assign(api,floor(api))
  const tube=warehouse(api),feet=movement(p,api)
  const nav=clickWalk(api,tube,o=>actions.push(o))
  const blocked=obstacleMap(api.read,api.objects)
  const points=[]
  function frame(dt=.05,fast=false){
    const before={x:p.x,y:p.y}
    const control=nav.steer(dt,{x:0,y:0,fast})
    assert.deepEqual({x:p.x,y:p.y},before,'navigator must never move the player directly')
    feet.step(dt,control,p.y<220?tube.objects(p.x,p.y):api.objects)
    assert.ok(Math.hypot(p.x-before.x,p.y-before.y)<=(fast?278:155)*dt+.001)
    assert.ok(!blocked(p),'walk cannot cross a server-side wall')
    points.push({x:p.x,y:p.y,ms:dt*1000,n:points.length+1})
  }
  function finish(fast=false){
    for(let i=0;i<620&&nav.active();i++)frame(.05,fast)
    assert.equal(nav.active(),false,'route ends without an endless steering loop')
    assert.deepEqual(messages,[])
    for(let i=0;i<4;i++)frame(.05,fast)
  }
  return {p,states,actions,messages,nav,api,points,frame,finish,tube,feet,blocked,log}
}

test('walk around reception using ordinary inputs, route east via Hall into Atrium, and replay the sampled route',()=>{
  const h=hotel(),goal={x:-700,y:2310}
  assert.ok(h.nav.go(goal))
  assert.deepEqual(h.log,[['input',{action:'walk',phase:'start',dx:goal.x-spawn.x,dy:goal.y-spawn.y,kind:undefined}]])
  h.finish()
  assert.equal(h.log.at(-1)[1].phase,'arrive')
  assert.ok(Math.hypot(h.p.x-goal.x,h.p.y-goal.y)<=1)
  assert.deepEqual(h.actions,[])
  // Reception-to-Atrium baffle at y=2640 ends at x=-72, so route bypasses east of x=-72.
  assert.ok(h.points.some(p=>p.x>=-72&&p.y<2640))
  const trace=h.points.filter((_,i)=>i%3===2).map(p=>({...p,ms:150}))
  assert.ok(validateTrace({...spawn,n:0},trace,h.points.length*50,h.blocked))
})

test('tap the upper cabinet screen from reception, route into the arcade and launch exactly once',()=>{
  const h=hotel()
  const cabinet=h.api.objects.find(o=>o.kind==='cabinet'&&o.game.id==='rally')
  assert.ok(h.nav.go({x:cabinet.x,y:cabinet.y-50}))
  assert.equal(h.actions.length,0)
  h.finish(true)
  assert.deepEqual(h.actions,[cabinet])
  assert.ok(gap(h.p,cabinet)>=10&&gap(h.p,cabinet)<=42)
  assert.ok(h.points.some(p=>p.y<1840))
})

test('chair selection is precise, moving after sitting releases the chair',()=>{
  const h=hotel({x:-930,y:3490})
  const chair=h.api.objects.find(o=>o.kind==='chair'&&o.x===-932&&o.y===3618)
  assert.ok(h.nav.go(chair))
  h.finish()
  assert.deepEqual(h.actions,[chair])
  h.feet.sit(chair)
  assert.equal(h.feet.seat(),chair)
  assert.ok(h.nav.go({x:-920,y:3490}))
  h.finish()
  assert.equal(h.feet.seat(),null)
})

test('manual control, explicit cancellation, validation and replacement all stop the old action',()=>{
  const h=hotel(),desk=h.api.objects.find(o=>o.kind==='desk')
  const manual={x:-1,y:0,fast:true}
  assert.ok(h.nav.go(desk))
  assert.equal(h.nav.steer(.05,manual),manual)
  assert.equal(h.nav.active(),false)
  assert.equal(h.log.at(-1)[1].phase,'cancel')
  h.nav.go(desk);h.nav.cancel();h.frame()
  assert.equal(h.nav.active(),false)
  h.nav.go(desk);h.states.validating=true;h.frame()
  assert.equal(h.nav.active(),false)
  assert.equal(h.nav.go(desk),false)
  h.states.validating=false
  assert.ok(h.nav.go(desk))
  assert.ok(h.nav.go({x:-550,y:3100}))
  h.finish()
  assert.equal(h.actions.length,0)
  assert.ok(Math.abs(h.p.y-3100)<=1)
})

test('a newly closed shutter cannot be walked through, a replaced cabinet cannot auto-launch',()=>{
  const h=hotel({x:-720,y:1980})
  const machine=h.api.objects.find(o=>o.kind==='cabinet'&&o.y===1604)
  assert.ok(h.nav.go(machine))
  h.frame()
  h.states.arcade=true
  for(let i=0;i<120&&h.nav.active();i++)h.frame()
  assert.equal(h.nav.active(),false)
  assert.deepEqual(h.actions,[])
  assert.equal(h.messages.length,1)
  assert.ok(h.p.y>1852)
  h.states.arcade=false
  assert.ok(h.nav.go(machine))
  machine.game={id:'different'}
  h.frame()
  assert.equal(h.nav.active(),false)
  assert.deepEqual(h.actions,[])
})

test('blocked solids, invalid points and distant requests cannot teleport or interact',()=>{
  const h=hotel()
  assert.equal(h.nav.go({x:-1360,y:2890}),false)
  assert.equal(h.nav.go({x:NaN,y:2}),false)
  assert.equal(h.nav.go({x:1e9,y:1e9}),false)
  assert.equal(h.nav.active(),false)
  assert.equal(h.actions.length,0)
  assert.deepEqual(h.p,spawn)
})

test('the freight hall can enter the warehouse, and a remote iris requires walking to its center',()=>{
  const h=hotel({x:0,y:480})
  assert.ok(h.nav.go({x:114,y:21}))
  h.finish()
  assert.deepEqual(h.actions.map(o=>o.kind),['terminal'])
  const x=WAREHOUSE_W*2000000000,y=-WAREHOUSE_H*2000000000
  const far=hotel({x:x+185,y:y+18})
  const iris=far.tube.objects(x,y).find(o=>o.kind==='iris')
  assert.ok(far.nav.go(iris))
  far.finish(true)
  assert.deepEqual(far.actions,[iris])
  assert.ok(Math.hypot(far.p.x-iris.x,far.p.y-iris.y)<=24)
})

test('a wall blocks use even when a player is close to the back of the refrigerator',()=>{
  const h=hotel({x:446,y:1868})
  const fridge=h.api.objects.find(o=>o.kind==='fridge')
  assert.ok(gap(h.p,fridge)<42)
  assert.equal(h.nav.go(fridge),false)
  assert.deepEqual(h.actions,[])
})

test('a distant bar request goes through the east opening and stops at the actual shop',()=>{
  const h=hotel()
  const shop=h.api.objects.find(o=>o.kind==='shop')
  assert.ok(h.nav.go(shop))
  h.finish(true)
  assert.deepEqual(h.actions,[shop])
  assert.ok(h.points.some(q=>Math.abs(q.y-3792)<12&&q.x>860))
  assert.ok(gap(h.p,shop)<=42)
  const trace=h.points.filter((_,i)=>i%3===2).map(q=>({...q,ms:150}))
  assert.ok(validateTrace({...spawn,n:0},trace,h.points.length*50,h.blocked))
})

test('walk from reception to the walk-in through the arcade, service door and freight hall',()=>{
  const h=hotel()
  const tube=h.tube.objects(0,0).find(o=>o.kind==='tube')
  assert.ok(h.nav.go(tube))
  h.finish(true)
  assert.deepEqual(h.actions,[tube])
  assert.ok(h.points.some(q=>Math.abs(q.x+72)<10&&q.y>1260&&q.y<1360))
  assert.ok(h.points.some(q=>Math.abs(q.x)<49&&q.y<220))
  const trace=h.points.filter((_,i)=>i%3===2).map(q=>({...q,ms:150}))
  assert.ok(validateTrace({...spawn,n:0},trace,h.points.length*50,h.blocked))
})

test('23,040 px requests load only the immediate section, even two billion districts from the lobby',()=>{
  const h=hotel({x:WAREHOUSE_W*2000000000,y:-WAREHOUSE_H*2000000000-112})
  const goal={x:h.p.x+23040,y:h.p.y}
  const original=h.tube.objects
  let queries=0
  h.tube.objects=(...args)=>{queries++;return original(...args)}
  assert.equal(h.nav.go({...goal,x:goal.x+1}),false)
  assert.equal(queries,0)
  h.messages.length=0
  assert.ok(h.nav.go(goal))
  assert.ok(queries<=5,'no raster of all intervening warehouse tiles')
  let maxQueries=0
  for(let n=0;n<2100&&h.nav.active();n++){
    const before=queries
    h.frame(.05,true)
    maxQueries=Math.max(maxQueries,queries-before)
  }
  assert.ok(maxQueries<=7,'bounded per-section refinement, including movement lookup')
  assert.deepEqual(h.messages,[])
  assert.equal(h.nav.active(),false)
  assert.ok(Math.hypot(goal.x-h.p.x,goal.y-h.p.y)<=1)
  assert.deepEqual(h.log.map(([,v])=>v.phase),['start','arrive'])
  assert.equal(h.actions.length,0)
})

test('a manual override or a changed deal at a later cabinet cancels the entire itinerary',()=>{
  for(const manual of [true,false]){
    const h=hotel({x:WAREHOUSE_W*4,y:-112})
    const machine=h.tube.objects(0,0).find(o=>o.kind==='cabinet')
    assert.ok(h.nav.go(machine))
    for(let i=0;i<30;i++)h.frame()
    if(manual){
      const stick={x:1,y:0,fast:false}
      assert.equal(h.nav.steer(.05,stick),stick)
    }else{
      machine.game={...machine.game,seed:92489}
      h.frame()
    }
    assert.equal(h.nav.active(),false)
    assert.equal(h.log.at(-1)[1].phase,'cancel')
    assert.deepEqual(h.actions,[])
  }
})

test('every directory entry walks from reception to the selected public fixture',()=>{
  const list=destinations(hotel().api)
  assert.equal(list.length,29)
  for(const [i,entry] of list.entries()){
    const h=hotel()
    assert.ok(destinations(h.api)[i].go(h.nav),entry.label)
    h.finish(true)
    assert.equal(h.actions.length,1,entry.label)
    const [o]=h.actions
    if(i<5)assert.equal(o.kind,['desk','music','bar','jukebox','shop'][i])
    else assert.equal(o.slot,i-5,entry.label)
  }
})

test('a shutter or a new game invalidates a directory selection before departure',()=>{
  const h=hotel(),game=destinations(h.api)[5]
  h.states.arcade=true
  assert.equal(destinations(h.api).length,5)
  assert.equal(game.go(h.nav),false)
  h.states.arcade=false
  h.api.objects.find(o=>o.kind==='cabinet').game={id:'other'}
  assert.equal(game.go(h.nav),false)
  assert.ok(!h.nav.active())
  assert.deepEqual(h.actions,[])
})

test('#27935 route oracle • 230,400 px online walk refines a single district at a time and stops on disconnect',()=>{
  const start={x:WAREHOUSE_W*2000000000,y:-WAREHOUSE_H*2000000000-112}
  const h=hotel(start),goal={x:start.x+230400,y:start.y}
  let online=true,calls=0
  h.api.online=()=>online
  const objects=h.tube.objects
  h.tube.objects=(...args)=>{calls++;return objects(...args)}
  assert.equal(h.nav.go({...goal,x:goal.x+1}),false)
  assert.equal(calls,0)
  h.messages.length=0
  assert.ok(h.nav.go(goal))
  assert.ok(calls<=5)
  for(let n=0;n<18000&&h.nav.active();n++){
    const before=calls
    h.frame(.05,true)
    assert.ok(calls-before<=7)
  }
  assert.equal(h.nav.active(),false)
  assert.deepEqual(h.messages,[])
  assert.ok(Math.hypot(goal.x-h.p.x,goal.y-h.p.y)<=1)
  assert.deepEqual(h.log.map(([,v])=>v.phase),['start','arrive'])
  assert.ok(h.nav.go({x:h.p.x-200000,y:h.p.y}))
  h.frame()
  online=false
  const still={x:0,y:0}
  assert.equal(h.nav.steer(.05,still),still)
  assert.equal(h.nav.active(),false)
  assert.equal(h.log.at(-1)[1].phase,'cancel')
  assert.equal(h.actions.length,0)
})

test('Door oracle • X and tap can open from both sides, then a tap can cross the threshold',()=>{
  for(const side of [-1,1]){
    const {p,api,states,nav,actions,finish}=hotel({x:-72+side*38,y:1310})
    states.breakroom=true
    const door=api.objects.find(o=>o.key==='breakroom')
    assert.equal(near(p,api.objects),door)
    assert.equal(door.label,'Open door')
    assert.equal(nav.go(door),true)
    finish()
    assert.deepEqual(actions,[door])
    assert.equal(controls(api.read).check('breakroom',false,p,[p]),'')
    states.breakroom=false
    assert.equal(door.label,'')
    assert.equal(nav.go({x:-72-side*36,y:1310}),true)
    finish()
    assert.ok((p.x+72)*side<0)
    assert.equal(actions.length,1)
  }
})

test('Reception oracle • the rug between each tabletop and armchairs is traversable, bases stay solid',()=>{
  for(const x of [-250,-1130])for(const scaleClass of ['small','medium','large']){
    const tableY=x===-250?3390:3120
    const {p,api,feet,blocked}=hotel({x:x-125,y:tableY+31,scaleClass})
    const table=api.objects.find(o=>o.x===x&&o.y===tableY)
    assert.ok(blocked(table))
    for(let i=0;i<105;i++){
      feet.step(1/60,{x:1,y:0},api.objects)
      assert.ok(!blocked(p))
    }
    assert.ok(p.x>x+125,'cross the entire front of '+table.kind+' at '+scaleClass)
    p.x=x
    for(let i=0;i<25;i++)feet.step(1/60,{x:0,y:-1},api.objects)
    assert.ok(!blocked(p)&&p.y>tableY&&p.y<=tableY+30)
  }
})

test('Shared trace oracle • height clears a low tabletop only, never the hotel wall',()=>{
  const {blocked}=hotel()
  const start={x:-250,y:3430,n:0}
  const end={x:-250,y:3390,n:1,ms:150}
  for(const jump of [0,24,59,Infinity,'25']){
    assert.equal(validateTrace(start,[{...end,jump}],150,blocked),null)
  }
  assert.ok(validateTrace(start,[{...end,jump:25}],150,blocked))
  assert.equal(validateTrace({x:-250,y:2670,n:0},[{...end,y:2620,jump:58}],150,blocked),null)
})

import {atmosphere} from './atmosphere.mjs'
test('Door oracle • continuous gamepad movement enters and exits via the ordinary server-approved door edit',()=>{
  for(const side of [-1,1])for(const scaleClass of ['small','medium','large']){
    const {p,api,states,feet,blocked}=hotel({x:-72+side*80,y:1310,scaleClass})
    states.breakroom=true
    let edits=0
    const authority=controls(api.read)
    api.online=()=>true
    api.people=()=>[]
    api.write=(key,value)=>{
      if(key!=='breakroom')return false
      assert.equal(authority.check(key,value,p,[p]),'')
      assert.equal(value,false)
      states[key]=value
      edits++
      return true
    }
    const env=atmosphere(api)
    const input={x:-side,y:0}
    env.step(1/60)
    env.approachDoor(input)
    assert.ok(states.breakroom)
    for(let i=0;i<66;i++){
      env.step(1/60)
      env.approachDoor(input)
      feet.step(1/60,input,api.objects)
      assert.equal(Boolean(blocked(p)),false)
    }
    assert.equal(edits,1)
    assert.ok((p.x+72)*side<0)
  }
})

test('Hidden Backroom exterior oracle • tapping inside shrouded Backroom or on hidden fixtures fails from outside',()=>{
  const h=hotel({x:-200,y:1310})
  h.states.breakroom=false
  const pool=h.api.objects.find(o=>o.kind==='pool')
  const fridge=h.api.objects.find(o=>o.kind==='fridge')
  assert.ok(pool&&fridge)
  assert.equal(h.nav.go({x:pool.x,y:pool.y}),false,'hidden pool table must not be clickable from Arcade')
  assert.equal(h.nav.go({x:fridge.x,y:fridge.y}),false,'hidden fridge must not be clickable from Arcade')
  assert.equal(h.nav.go({x:300,y:1200}),false,'hidden Backroom floor must not be clickable from Arcade')
  // Stepping right across the open breakroom doorway remains allowed.
  assert.equal(h.nav.go({x:-36,y:1310}),true,'stepping across open breakroom door stays valid')
  // From inside Backroom, tapping the pool table works normally.
  const inside=hotel({x:420,y:1200})
  assert.equal(inside.nav.go({x:pool.x,y:pool.y}),true)
})

test('Chair backrest approach oracle • tapping a north-facing chair from behind requires walking to its front',()=>{
  const h=hotel({x:-310,y:4130})
  const stool=h.api.objects.find(o=>o.kind==='chair'&&o.facing==='n'&&o.x===-310&&o.y===4084)
  assert.ok(stool)
  assert.equal(h.nav.go({x:stool.x,y:stool.y}),true)
  // Must keep an active route instead of immediately triggering sit behind the backrest (y > stool.y).
  assert.equal(h.nav.active(),true,'must route around chair rather than accepting behind-backrest')
  assert.equal(h.actions.length,0,'must not immediately fire sit from behind backrest')
})

