import {readFileSync} from 'node:fs'
import test from 'node:test'
import assert from 'node:assert/strict'
import {art,seatedActor} from './art.mjs'
import {floor,pitches} from './floor.mjs'
import {avatarRadiusPx,canSitFrom,createTapWalk,gap,movement,near,RUN_SPEED,SOCCER_GATE_SPEED_FACTOR,SPRINT_HOLD_SEC,SPRINT_SPEED} from './play.mjs'
import {bindPointerControl,computeStick,createKeyOwners,gatherNearby,isButtonLike,isEditableElement,screenToWorld} from './main.mjs'

// Exercise the game's actual footprint sizes and live gate getters, isolating
// one obstacle so surrounding chairs cannot accidentally make a table pass.
const settings={}
const read=(key,fallback)=>settings[key]??fallback
const {objects}=floor({catalog:[{id:'rally',title:'Rally'}],read})
const chair=objects.find(o=>o.kind==='chair'&&o.activity==='chess')
const rail=objects.find(o=>o.kind==='rail'&&o.gateKey==='rails1'&&o.w>500)
const gate=objects.find(o=>o.key==='gate1s')
const idle={x:0,y:0},right={x:1,y:0},south={x:0,y:1},run={...south,fast:true}

function driver(x,y,obstacles=[],hz=60,extraApi={}) {
  const p={x,y,face:1,jump:0,emote:'',moving:false}
  const sounds=[]
  const controls=movement(p,{read,sound:name=>sounds.push(name),...extraApi})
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

test('Pitch oracle • any jump above p.jump > 32 clears the rail or closed gate; grounded run is blocked',()=>{
  for(const hz of [30,60,120])for(const barrier of [rail,gate]){
    assert.equal(barrier.solid,true)
    const player=driver(barrier.x,barrier.y-75,[barrier],hz)
    player.jump(true)
    player.step(hz,run)
    assert.ok(player.p.y>barrier.y+15)
    assert.equal(player.p.jump,0)
    assert.deepEqual(player.sounds,['jump'])
    // Grounded run without jumping is still blocked by closed rail/gate.
    const grounded=driver(barrier.x,barrier.y-57,[barrier],hz)
    grounded.step(hz,run)
    assert.ok(grounded.p.y<=barrier.y-15)
    // Short walk-jump clearing p.jump > 32 crosses cleanly with zero invisible wall.
    for(const takeoff of [false,true]){
      const walker=driver(barrier.x,barrier.y-57,[barrier],hz)
      walker.jump(takeoff)
      walker.step(hz,south)
      assert.ok(walker.p.y>barrier.y+15)
      assert.equal(walker.p.emote,'')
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

test('Table oracle • grounded feet stop, jumping feet clear the real top and walk off either edge',()=>{
  for(const kind of ['table','cards','chess','pool']){
    const table=objects.find(o=>o.kind===kind)
    for(const [x,y] of [[1,0],[-1,0],[0,1],[0,-1]]){
      const half=(x?table.w:table.h)/2
      const {p,jump,step}=driver(table.x-x*(half+40),table.y-y*(half+40),[table])
      const input={x,y,fast:true}
      const along=()=> (p.x-table.x)*x+(p.y-table.y)*y
      step(30,input)
      assert.ok(along()<=-half-10)
      jump(true)
      for(let i=0;i<85;i++){
        step(1,input)
        if(Math.abs(along())<half+10)assert.ok(p.jump>=table.surfaceHeight)
      }
      assert.ok(along()>half+10,kind+' did not clear')
      assert.equal(p.jump,0)
      assert.equal(p.emote,'')
    }
  }
})

test('#27748 overshoot oracle • varying dt sequences clamp fall to zero and restore jump/sit without tunneling',()=>{
  const sequences=[
    [0.1,0.1,0.1,0.1,0.1,0.1,0.1,0.05],
    [0.08,0.09,0.07,0.1,0.1,0.1,0.1,0.1],
    [0.03,0.05,0.09,0.1,0.1,0.1,0.1,0.1,0.1],
  ]
  for(const seq of sequences){
    const p={x:rail.x,y:rail.y-26,face:1,jump:0,emote:'',moving:false}
    const c=movement(p,{read,sound(){}})
    c.jump(true)
    for(let i=0;i<10&&p.emote!=='fall';i++)c.step(0.02,run,[rail])
    assert.equal(p.emote,'fall')
    const stopY=p.y
    assert.ok(stopY<=rail.y-15)
    for(const dt of seq)c.step(dt,run,[rail])
    assert.equal(p.emote,'')
    assert.equal(p.y,stopY)
    const nearby={...chair,x:p.x+44,y:p.y}
    c.sit(nearby)
    assert.equal(c.seat(),nearby)
    assert.deepEqual(p.seat,{x:nearby.x,y:nearby.y,facing:nearby.facing})
    c.stand()
    c.jump(false)
    c.step(1/60,idle,[rail])
    assert.ok(p.jump>0)
  }
})

test('#27749 drink-sway drift oracle • zero-input landing with drunk>0 drifts and rolls balance, sober stays perched',t=>{
  let roll=0.9
  const random=t.mock.method(Math,'random',()=>roll)
  // Sober idle landing on chair never rolls.
  const sober=driver(chair.x-82,chair.y,[chair])
  sober.jump(false)
  sober.step(32,right)
  sober.step(1,idle)
  assert.equal(sober.p.emote,'')
  assert.equal(random.mock.callCount(),0)
  // Pure drink-sway drift (input={x:0,y:0}, p.drunk=0.8) rolls once (0.9 < 0.96 -> fall; 0.97 -> survive).
  for(const [draw,falls] of [[0.9,true],[0.97,false]]){
    roll=draw
    const before=random.mock.callCount()
    const tip=driver(chair.x-82,chair.y,[chair],60,{simTimeSec:0})
    tip.jump(false)
    tip.step(32,right)
    tip.p.drunk=0.8
    tip.step(1,idle)
    assert.equal(tip.p.emote==='fall',falls)
    assert.equal(random.mock.callCount(),before+1)
  }
})

test('LCG chair determinism oracle • seeded rng reproduces identical fall sequences near 0.80 sober rate',()=>{
  const runTrials=seed=>{
    const out=[]
    let current=seed
    for(let i=0;i<1000;i++){
      const p={x:chair.x-82,y:chair.y,face:1,jump:0,emote:'',moving:false}
      const c=movement(p,{read,sound(){},rngSeed:current})
      c.jump(false)
      for(let f=0;f<32;f++)c.step(1/60,right,[chair])
      c.step(1/60,right,[chair])
      out.push(p.emote==='fall'?1:0)
      current=c.rngSeed()
    }
    return out
  }
  const a=runTrials(0x12345678),b=runTrials(0x12345678)
  assert.deepEqual(a,b)
  const rate=a.reduce((s,v)=>s+v,0)/a.length
  assert.ok(rate>0.75&&rate<0.85,'unexpected chair fall rate '+rate)
})

test('Gate speed oracle (S8.8) • grounded open gate applies 0.72 factor while airborne jump over rail stays faster',()=>{
  assert.equal(SOCCER_GATE_SPEED_FACTOR,0.72)
  settings[gate.key]=false
  try{
    assert.equal(gate.solid,false)
    const walker=driver(gate.x,gate.y,[gate])
    walker.step(1,south)
    assert.ok(Math.abs((walker.p.y-gate.y)-155*0.72/60)<1e-6)
    const openFloor=driver(1100,2700,[gate])
    openFloor.step(1,south)
    assert.ok(Math.abs((openFloor.p.y-2700)-155/60)<1e-6)
    const runnerGate=driver(gate.x,gate.y,[gate])
    runnerGate.step(1,run)
    const jumper=driver(gate.x,gate.y,[gate])
    jumper.jump(true)
    jumper.step(1,run)
    assert.ok((jumper.p.y-gate.y)>(runnerGate.p.y-gate.y))
    assert.ok(Math.abs((jumper.p.y-gate.y)-278/60)<1e-6)
  }finally{delete settings[gate.key]}
})

test('Takeoff jumpRun oracle • any jump clearing p.jump > 32 crosses rail/gate, low early/late release trips, dt<=0 preserves takeoff',()=>{
  const released=driver(rail.x,rail.y-75,[rail],60)
  released.jump(true)
  released.step(1,run)
  released.step(59,south)
  assert.ok(released.p.y>rail.y+15)
  assert.equal(released.p.emote,'')
  // Mid-air Shift press from rail.y-57 reaches p.jump > 32 and clears cleanly (no invisible wall).
  const cleared=driver(rail.x,rail.y-57,[rail],60)
  cleared.jump(false)
  cleared.step(1,south)
  cleared.step(59,run)
  assert.ok(cleared.p.y>rail.y+15)
  assert.equal(cleared.p.emote,'')
  // Low collisions (p.jump <= 32) while running still trip.
  for(const dist of [26,146]){
    const rel=driver(rail.x,rail.y-dist,[rail],100)
    rel.jump(true)
    rel.step(1,run)
    for(let i=0;i<55&&rel.p.emote!=='fall';i++)rel.step(1,south)
    assert.equal(rel.p.emote,'fall','mid-air Shift release at dist='+dist+' must trip')
    assert.ok(rel.p.y<=rail.y-15)
    assert.equal(rel.p.jump,0)
  }
  // dt=0 and dt=-1 immediately after jump(true) must not swallow pendingTakeoff.
  for(const badDt of [0,-1]){
    const p={x:rail.x,y:rail.y-75,face:1,jump:0,emote:'',moving:false}
    const c=movement(p,{read,sound(){}})
    c.jump(true)
    c.step(badDt,{x:0,y:0,fast:false},[rail])
    for(let i=0;i<60;i++)c.step(1/60,run,[rail])
    assert.ok(p.y>rail.y+15,'dt='+badDt+' must not swallow jumpRun takeoff')
    assert.equal(p.emote,'')
  }
})

test('Low-drunk chair fall rate independence oracle • drunk 0.05/0.08/0.10 fall consistently across 30/60/120Hz while sober idle stays perched',t=>{
  t.mock.method(Math,'random',()=>0)
  for(const buzz of [0.05,0.08,0.10]){
    for(const hz of [30,60,120]){
      const tip=driver(chair.x-82,chair.y,[chair],hz,{simTimeSec:0})
      tip.jump(false)
      tip.step(Math.round(0.5333*hz),right)
      tip.p.drunk=buzz
      let fell=false
      for(let i=0;i<hz&&!fell;i++){tip.step(1,idle);if(tip.p.emote==='fall')fell=true}
      assert.equal(fell,true,'buzz='+buzz+' at '+hz+'Hz must fall consistently')
    }
  }
  const sober=driver(chair.x-82,chair.y,[chair],60,{simTimeSec:0})
  sober.jump(false)
  sober.step(32,right)
  sober.step(60,idle)
  assert.equal(sober.p.emote,'')
})

test('Scale radius oracle • small/medium/large/unknown map accurately and large clears hotel doorways',()=>{
  assert.ok(Math.abs(avatarRadiusPx('small')-10*0.29/0.35)<1e-9)
  assert.equal(avatarRadiusPx('medium'),10)
  assert.ok(Math.abs(avatarRadiusPx('large')-10*0.45/0.35)<1e-9)
  assert.equal(avatarRadiusPx('unknown'),10)
  assert.equal(avatarRadiusPx('toString'),10)
  const table=objects.find(o=>o.kind==='table')
  const big=driver(table.x-table.w/2-60,table.y,[table])
  big.p.scaleClass='large'
  big.step(60,right)
  assert.ok(table.x-table.w/2-big.p.x>=avatarRadiusPx('large')-1e-6)
  // Large avatar walks cleanly through Arcade doorway (x=-72, y=1310) and Warehouse hall (x=0, y=220).
  const doorWalker=driver(-130,1310,objects)
  doorWalker.p.scaleClass='large'
  doorWalker.step(60,right)
  assert.ok(doorWalker.p.x>-40)
  const hallWalker=driver(0,260,objects)
  hallWalker.p.scaleClass='large'
  hallWalker.step(30,{x:0,y:-1})
  assert.ok(hallWalker.p.y<210)
})

test('Sim-time sway oracle • wall clock changes have zero effect on alcohol drift',t=>{
  const p1={x:1100,y:2700,face:1,jump:0,drunk:0.7}
  const p2={x:1100,y:2700,face:1,jump:0,drunk:0.7}
  const now=t.mock.method(performance,'now',()=>123)
  const m1=movement(p1,{read,sound(){}})
  for(let i=0;i<20;i++)m1.step(1/60,idle,[])
  now.mock.mockImplementation(()=>987654321)
  const m2=movement(p2,{read,sound(){}})
  for(let i=0;i<20;i++)m2.step(1/60,idle,[])
  assert.equal(p1.x,p2.x)
  assert.equal(p1.y,p2.y)
  assert.notEqual(p1.y,2700)
})

test('Substep & axis-trip oracle • high dt never tunnels through 10px rails and y-trip does not corrupt x',()=>{
  for(const dt of [0.05,0.1]){
    const p={x:rail.x,y:rail.y-24,face:1,jump:0,emote:'',moving:false}
    const c=movement(p,{read,sound(){}})
    c.step(dt,run,[rail])
    assert.ok(p.y<=rail.y-15,'tunneled at dt='+dt)
  }
  const p={x:rail.x,y:rail.y-16,face:1,jump:0,emote:'',moving:false}
  const c=movement(p,{read,sound(){}})
  c.jump(true)
  c.step(1/60,{x:1,y:1,fast:true},[rail])
  assert.equal(p.emote,'fall')
  assert.equal(p.x,rail.x)
})

test('Occlusion near() oracle • blocks through solid walls/locked doors, ignores gates/unlocked doors/self, reaches live props',()=>{
  const prop={kind:'fridge',x:100,y:100,w:40,h:40,label:'Fridge',solid:true}
  const wall={kind:'wall',x:60,y:100,w:10,h:120,solid:true}
  const openGate={kind:'gate',x:60,y:100,w:10,h:120,solid:false}
  const unlockedDoor={kind:'door',x:60,y:100,w:10,h:120,solid:true,locked:false}
  const lockedDoor={kind:'door',x:60,y:100,w:10,h:120,solid:true,locked:true}
  const selfLocked={kind:'locked',x:100,y:100,w:40,h:14,label:'Locked',solid:true}
  assert.equal(near({x:30,y:100},[prop,wall]),undefined)
  assert.equal(near({x:30,y:100},[prop,lockedDoor]),undefined)
  assert.equal(near({x:30,y:100},[prop,openGate]),prop)
  assert.equal(near({x:30,y:100},[prop,unlockedDoor]),prop)
  assert.equal(near({x:100,y:130},[selfLocked]),selfLocked)
  // Live Backroom fridge reachable from north (Backroom), occluded from south (Atrium behind y=1840 wall).
  const fridge=objects.find(o=>o.kind==='fridge')
  assert.equal(near({x:fridge.x,y:fridge.y-fridge.h/2-34},objects),fridge)
  assert.equal(near({x:fridge.x,y:1872},objects),undefined)
  for(const [kind,dx,dy] of [['desk',0,55],['pool',-85,0],['chess',-60,0],['crt',-85,0],['cabinet',0,50]]){
    const o=objects.find(x=>x.kind===kind)
    assert.equal(near({x:o.x+dx,y:o.y+dy},objects),o,kind+' should be reachable')
  }
  const pitchBtn=objects.find(o=>o.kind==='button'&&o.key==='rails1')
  assert.equal(near({x:pitchBtn.x,y:pitchBtn.y+30},objects),pitchBtn)
})

test('Fuzz oracle • NaN, Infinity, null and degenerate dt stay finite',()=>{
  const p={x:NaN,y:Infinity,jump:-50,drunk:99}
  const c=movement(p,{read,sound(){}})
  c.step(NaN,null,null)
  c.step(-2,{x:Infinity,y:-Infinity,fast:true},[null,{solid:true,x:NaN,y:NaN,w:NaN,h:NaN}])
  assert.ok(Number.isFinite(p.x)&&Number.isFinite(p.y)&&Number.isFinite(p.jump)&&p.jump>=0)
  assert.equal(near({x:NaN,y:0},objects),undefined)
})

test('Input owners & guards oracle • ShiftLeft/ShiftRight and W/ArrowUp release independently, editable/button guards handle contenteditable/disabled/a[href]',()=>{
  const ko=createKeyOwners()
  ko.press({code:'ShiftLeft',key:'Shift'})
  ko.press({code:'ShiftRight',key:'Shift'})
  assert.equal(ko.has('shift'),true)
  ko.release({code:'ShiftLeft',key:'Shift'})
  assert.equal(ko.has('shift'),true)
  ko.release({code:'ShiftRight',key:'Shift'})
  assert.equal(ko.has('shift'),false)
  ko.press({code:'KeyW',key:'w'})
  ko.press({code:'ArrowUp',key:'ArrowUp'})
  ko.release({code:'KeyW',key:'w'})
  assert.equal(ko.has('w'),true)
  ko.release({code:'ArrowUp',key:'ArrowUp'})
  assert.equal(ko.has('w'),false)
  assert.equal(ko.mapEvent({code:'KeyX',key:'x'}).action,'x')
  assert.equal(ko.mapEvent({code:'Enter',key:'Enter'}).action,'enter')
  assert.equal(ko.mapEvent({code:'KeyR',key:'r'}).action,'r')
  assert.equal(isEditableElement({tagName:'INPUT'}),true)
  assert.equal(isEditableElement({tagName:'DIV',isContentEditable:true}),true)
  assert.equal(isEditableElement({tagName:'DIV',getAttribute:k=>k==='contenteditable'?'':null}),true)
  assert.equal(isEditableElement({tagName:'DIV',isContentEditable:false,getAttribute:k=>k==='contenteditable'?'false':null,closest:sel=>sel==='[contenteditable]'?{isContentEditable:false,getAttribute:()=> 'false'}:null}),false)
  assert.equal(isEditableElement({tagName:'DIV',getAttribute:k=>k==='role'?'textbox':null}),true)
  assert.equal(isEditableElement({tagName:'CANVAS'}),false)
  assert.equal(isButtonLike({tagName:'BUTTON'}),true)
  assert.equal(isButtonLike({tagName:'BUTTON',disabled:true}),false)
  assert.equal(isButtonLike({tagName:'SUMMARY'}),true)
  assert.equal(isButtonLike({tagName:'A',getAttribute:k=>k==='href'?'/try/store/':null}),true)
  assert.equal(isButtonLike({tagName:'DIV',getAttribute:k=>k==='role'?'button':null}),true)
  assert.equal(isButtonLike({tagName:'CANVAS'}),false)
})

test('Pointer & stick oracle • rejects 2nd pointer & non-primary mouse, attaches window fallback when capture throws, clears handled outside, stick enforces zones',()=>{
  const listeners=new Map(),winListeners=new Map()
  const oldAdd=globalThis.addEventListener,oldRem=globalThis.removeEventListener
  globalThis.addEventListener=(t,fn)=>winListeners.set(t,fn)
  globalThis.removeEventListener=(t,fn)=>{if(winListeners.get(t)===fn)winListeners.delete(t)}
  try{
    const el={
      addEventListener:(t,fn)=>listeners.set(t,fn),
      setPointerCapture(){throw new Error('InvalidStateError')},
      hasPointerCapture(){return false},
      contains:node=>node===el,
    }
    const calls=[]
    const ctrl=bindPointerControl(el,{onStart:(_e,pid)=>calls.push(['start',pid]),onEnd:(_e,pid,c)=>calls.push(['end',pid,c])})
    // Non-primary mouse button ignored.
    listeners.get('pointerdown')({pointerType:'mouse',button:2,pointerId:9,preventDefault(){}})
    assert.equal(ctrl.activePointer(),null)
    // Pointer 1 starts; pointer 2 must be ignored (no hijack).
    listeners.get('pointerdown')({pointerId:1,preventDefault(){}})
    listeners.get('pointerdown')({pointerId:2,preventDefault(){}})
    assert.equal(ctrl.activePointer(),1)
    assert.equal(ctrl.isHandled(),true)
    assert.equal(winListeners.has('pointerup'),true,'window fallback bound when setPointerCapture throws')
    // Off-element pointerup via window fallback cleans up and clears pointerHandled.
    winListeners.get('pointerup')({pointerId:1,target:{}})
    assert.equal(ctrl.activePointer(),null)
    assert.equal(ctrl.isHandled(),false)
    assert.equal(winListeners.has('pointerup'),false,'window fallback removed on finish')
    // In-element pointerup keeps pointerHandled for click dedup.
    listeners.get('pointerdown')({pointerId:3,preventDefault(){}})
    listeners.get('pointerup')({pointerId:3,target:el})
    assert.equal(ctrl.consumeHandled(),true)
    assert.equal(ctrl.consumeHandled(),false)
    listeners.get('pointerdown')({pointerId:7,preventDefault(){}})
    listeners.get('pointercancel')({pointerId:7})
    assert.equal(ctrl.isHandled(),false)
    assert.deepEqual(calls,[['start',1],['end',1,false],['start',3],['end',3,false],['start',7],['end',7,true]])
  }finally{
    globalThis.addEventListener=oldAdd
    globalThis.removeEventListener=oldRem
  }
  assert.deepEqual(computeStick(0,0,{deadZone:0}),{active:false,x:0,y:0,fast:false,distance:0})
  assert.deepEqual(computeStick(5,5),{active:true,x:0,y:0,fast:false,distance:Math.hypot(5,5)})
  const cardinal=computeStick(30,2)
  assert.equal(cardinal.x,1);assert.equal(cardinal.y,0);assert.equal(cardinal.fast,false)
  const diag=computeStick(40,40)
  assert.ok(Math.abs(diag.x-Math.SQRT1_2)<1e-9&&Math.abs(diag.y-Math.SQRT1_2)<1e-9&&diag.fast===true)
  assert.equal(computeStick(NaN,0).active,false)
  assert.equal(computeStick(Infinity,10).active,false)
})

test('CSS/HTML & threshold oracle • 200% zoom lifts #hint above #keys, resets #motion-note bottom:auto, separates narrow landscape, unions y=220 by identity',()=>{
  const css=readFileSync(new URL('./hotel.css',import.meta.url),'utf8')
  const html=readFileSync(new URL('./index.html',import.meta.url),'utf8')
  assert.match(css,/@media\s*\(hover:\s*none\)\s*and\s*\(pointer:\s*coarse\)\s*\{\s*#keys\s*\{\s*display:\s*none/)
  assert.match(css,/@media\s*\(hover:\s*hover\),\s*\(pointer:\s*fine\)\s*\{\s*footer\s*\{\s*display:\s*none/)
  assert.doesNotMatch(css,/max-width:\s*849px|min-width:\s*850px/)
  assert.doesNotMatch(css,/#recover\s*\{[^}]*position:\s*absolute/)
  assert.match(css,/#motion-note\s*\{[^}]*--motion-anchor:\s*bottom[^}]*top:\s*auto[^}]*bottom:\s*calc\(82px/)
  assert.match(css,/@media\s*\(max-width:\s*580px\)\s*\{[\s\S]*?#hud:has\(#recover:not\(\[hidden\]\)\)\s*~\s*#hint\s*\{[^}]*top:\s*calc\(116px/)
  assert.match(css,/#hint\s*\{[^}]*--hint-anchor:\s*top/)
  // Desktop short landscape lifts #hint above #keys and anchors #motion-note to top; touch short landscape keeps bottom: 14px.
  const landBlock=css.match(/@media\s*\(orientation:\s*landscape\)\s*and\s*\(max-height:\s*520px\)\s*\{([\s\S]*?)\n\}/)?.[1]??''
  assert.match(landBlock,/#hint[\s\S]*?--hint-anchor:\s*bottom[\s\S]*?top:\s*auto[\s\S]*?bottom:\s*calc\(64px/)
  assert.match(landBlock,/#motion-note[\s\S]*?--motion-anchor:\s*top[\s\S]*?bottom:\s*auto/)
  assert.match(css,/@media\s*\(max-width:\s*580px\)\s*and\s*\(orientation:\s*landscape\)\s*and\s*\(max-height:\s*520px\)\s*\{[\s\S]*?#hud:has\(#recover:not\(\[hidden\]\)\)\s*~\s*#motion-note\s*\{[^}]*top:\s*calc\(116px/)
  assert.match(css,/@media\s*\(orientation:\s*landscape\)\s*and\s*\(max-height:\s*520px\)\s*and\s*\(hover:\s*none\)\s*and\s*\(pointer:\s*coarse\)\s*\{[\s\S]*?bottom:\s*calc\(14px/)
  assert.match(css,/#keys\s*\{[^}]*width:\s*max-content/)
  assert.match(html,/<div id="keys">[^<]*R\s+·\s+Read\s+room\s*<\/div>/)
  const tubeCab={kind:'cabinet',x:0,y:156,w:50,h:48,label:'TubeCab'}
  const dupCab={kind:'cabinet',x:0,y:156,w:50,h:48,label:'TubeCab2'}
  const hotelProp={kind:'desk',x:0,y:250,w:40,h:40,label:'HotelProp'}
  const merged=gatherNearby({x:0,y:220},[tubeCab,tubeCab,dupCab],[hotelProp])
  assert.equal(merged.length,3,'distinct objects sharing kind/x/y/key must both be preserved')
  assert.deepEqual(gatherNearby(null,[tubeCab],[hotelProp]),[])
  assert.equal(gatherNearby({x:0,y:400},[tubeCab],[hotelProp]).length,1)
  assert.equal(gatherNearby({x:0,y:50},[tubeCab],[hotelProp]).length,1)
  const pt=screenToWorld(210,160,{x:100,y:200},2,{rectLeft:10,rectTop:10,rectWidth:400,rectHeight:300,offsetWidth:200,offsetHeight:150,clientWidth:196,clientHeight:146,clientLeft:2,clientTop:2})
  assert.ok(pt&&Math.abs(pt.x-100)<1e-9&&Math.abs(pt.y-200)<1e-9)
  assert.equal(screenToWorld(50,50,{x:0,y:0},1,{rectWidth:0,rectHeight:0}),null)
  assert.equal(screenToWorld(50,50,{x:0,y:0},1,null),null)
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

test('oracle: tier-3 sprint accelerates past run, coasts on release, and veers on turn',()=>{
  // 1. Explicit sprint accelerates from RUN_SPEED (278) up to SPRINT_SPEED (380);
  //    plain fast:true stays capped at RUN_SPEED so tap-to-walk pathfinding stays exact.
  const runner=driver(1100,2700,[])
  runner.step(Math.ceil(SPRINT_HOLD_SEC*60)+10,{x:1,y:0,fast:true})
  assert.equal(runner.sprinting(),false)
  assert.ok(Math.abs(runner.speed()-RUN_SPEED)<1e-6)
  runner.step(10,{x:1,y:0,sprint:true})
  assert.equal(runner.sprinting(),true)
  assert.ok(runner.speed()>RUN_SPEED)
  runner.step(40,{x:1,y:0,sprint:true})
  assert.ok(Math.abs(runner.speed()-SPRINT_SPEED)<1e-6)

  // 2. Veering: snapping input 180° while sprinting cannot reverse instantly.
  const xBeforeTurn=runner.p.x
  runner.step(1,{x:-1,y:0,sprint:true})
  assert.ok(runner.p.x>xBeforeTurn,'sprint must veer forward instead of snapping 180° instantly')

  // 3. Momentum deceleration: releasing input coasts forward and slows down smoothly.
  const xBeforeRelease=runner.p.x
  runner.step(1,idle)
  assert.ok(runner.p.x>xBeforeRelease,'sprint must coast forward on release')
  assert.ok(runner.speed()<SPRINT_SPEED&&runner.speed()>0)
  runner.step(60,idle)
  assert.equal(runner.speed(),0)

  // 4. Below sprint speed, turning 180° responds on a dime.
  const nimble=driver(1100,2700,[])
  nimble.step(5,{x:1,y:0,fast:true})
  const xSnap=nimble.p.x
  nimble.step(1,{x:-1,y:0,fast:true})
  assert.ok(nimble.p.x<xSnap,'normal run must turn on a dime')

})

test('Ground contact oracle • stop at solids, slide diagonally and reverse immediately without a fall',()=>{
  for(const hz of [30,60,120])for(const input of [{},{fast:true},{sprint:true}]){
    for(const kind of ['wall','chair','table','cabinet','gate','rail','boundary']){
      const wall={kind,x:1350,y:2700,w:40,h:200,solid:true}
      const boundary=kind==='boundary'
      const actor=driver(boundary?2800:1100,2700,boundary?[]:[wall],hz)
      actor.step(hz*2,{...input,x:1,y:0})
      const x=actor.p.x
      const limit=boundary?3052:wall.x-wall.w/2-avatarRadiusPx()
      assert.ok(x<=limit&&x>=limit-8,kind+' contact at '+x)
      assert.equal(actor.speed(),0)
      assert.equal(actor.p.emote,'')
      assert.deepEqual(actor.sounds,[])
      actor.step(1,{...input,x:-1,y:0})
      assert.ok(actor.p.x<x)
      actor.step(5,{...input,x:1,y:1})
      assert.ok(actor.p.y>2700&&actor.p.x<=limit)
      assert.equal(actor.p.emote,'')
    }
  }
})

test('oracle: backrest sit guard blocks approaching from behind and propagates chair.facing onto p.seat',()=>{
  const southCouch={kind:'chair',x:500,y:500,w:46,h:38,label:'Sit',facing:'s'}
  const northChair={kind:'chair',x:500,y:700,w:46,h:38,label:'Sit',facing:'n'}
  const eastChair={kind:'chair',x:800,y:500,w:46,h:38,label:'Sit',facing:'e'}
  const westChair={kind:'chair',x:1000,y:500,w:46,h:38,label:'Sit',facing:'w'}
  assert.equal(canSitFrom({x:500,y:470},southCouch),false)
  assert.equal(canSitFrom({x:500,y:535},southCouch),true)
  assert.equal(canSitFrom({x:500,y:735},northChair),false)
  assert.equal(canSitFrom({x:500,y:665},northChair),true)
  assert.equal(canSitFrom({x:765,y:500},eastChair),false)
  assert.equal(canSitFrom({x:835,y:500},eastChair),true)
  assert.equal(canSitFrom({x:1035,y:500},westChair),false)
  assert.equal(canSitFrom({x:965,y:500},westChair),true)
  // near() omits couch from behind its backrest, includes it from the front.
  assert.equal(near({x:500,y:460},[southCouch]),undefined)
  assert.equal(near({x:500,y:540},[southCouch]),southCouch)
  // sit() rejects backrest approach and records facing when seated from front.
  const behind=driver(500,460,[southCouch])
  behind.sit(southCouch)
  assert.equal(behind.seat(),null)
  const front=driver(500,540,[southCouch])
  front.sit(southCouch)
  assert.deepEqual(front.p.seat,{x:500,y:500,facing:'s'})
  const north=driver(500,660,[northChair])
  north.sit(northChair)
  assert.deepEqual(north.p.seat,{x:500,y:700,facing:'n'})
})

test('oracle: seated avatars in art.mjs respect chair facing (n back view hides portrait, s/e/w differ)',t=>{
  const face={localName:'g',hasAttribute:()=>true}
  const originals={}
  for(const [k,val] of Object.entries({
    DOMParser:class{parseFromString(){return{documentElement:{querySelector(){return{previousElementSibling:face}},replaceChildren(){},setAttribute(){}}}}},
    XMLSerializer:class{serializeToString(){return'<svg/>'}},
    Image:class{complete=true;naturalWidth=96},
  })){
    originals[k]=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{value:val,configurable:true})
  }
  t.after(()=>{
    for(const [k,d] of Object.entries(originals)){
      if(d)Object.defineProperty(globalThis,k,d)
      else delete globalThis[k]
    }
  })
  const northChair={kind:'chair',x:550,y:1612,w:46,h:38,label:'Sit',facing:'n'}
  const southChair={kind:'chair',x:550,y:1468,w:46,h:38,label:'Sit',facing:'s'}
  const eastChair={kind:'chair',x:650,y:1468,w:46,h:38,label:'Sit',facing:'e'}
  const westChair={kind:'chair',x:450,y:1468,w:46,h:38,label:'Sit',facing:'w'}
  const profiles={decodePortrait:()=>({}),portraitSVG:()=>'<svg/>'}
  const {avatar}=art({player:{id:'p'},profiles,stage:()=>({still:true}),online:()=>true})
  const capture=actor=>{
    let sx=1
    const stack=[],rects=[],images=[],scales=[]
    const c={
      save(){stack.push(sx)},restore(){sx=stack.pop()},
      translate(){},scale(k){sx*=k;scales.push(sx)},
      beginPath(){},ellipse(){},fill(){},rotate(){},
      fillRect(x,y,w,h){rects.push([sx,x,y,w,h,this.fillStyle])},
      drawImage(){images.push(sx)},
    }
    avatar(c,actor)
    assert.equal(stack.length,0)
    return {rects,images,scales}
  }
  const nActor=seatedActor({id:'u',color:'#2060aa',avatar:'p2:x',x:550,y:1575,emote:'sit',seat:{x:550,y:1612}},[northChair])
  const sActor=seatedActor({id:'u',color:'#2060aa',avatar:'p2:x',x:550,y:1505,emote:'sit',seat:{x:550,y:1468}},[southChair])
  const eActor=seatedActor({id:'u',color:'#2060aa',avatar:'p2:x',x:685,y:1468,emote:'sit',seat:{x:650,y:1468}},[eastChair])
  const wActor=seatedActor({id:'u',color:'#2060aa',avatar:'p2:x',x:415,y:1468,emote:'sit',seat:{x:450,y:1468}},[westChair])
  assert.equal(nActor.seat.facing,'n')
  assert.equal(sActor.seat.facing,'s')
  const nDraw=capture(nActor),sDraw=capture(sActor),eDraw=capture(eActor),wDraw=capture(wActor)
  assert.equal(nDraw.images.length,0,'north-facing seated avatar must render back of head, not front portrait')
  assert.equal(sDraw.images.length,1,'south-facing seated avatar renders front portrait')
  assert.deepEqual(eDraw.images,[1],'east-facing seated avatar faces +1')
  assert.deepEqual(wDraw.images,[-1],'west-facing seated avatar faces -1')
  assert.notDeepEqual(nDraw.rects,sDraw.rects)
  assert.notDeepEqual(eDraw.rects,sDraw.rects)
})

test('backroom SW corner has no stray chairs, chess/CRT facing-n seats restore chair.facing, and L-counter shelves do not overlap',()=>{
  const stray=objects.filter(o=>o.kind==='chair'&&(o.x===346||o.x===278)&&o.y===1662)
  assert.equal(stray.length,0,'SW corner chairs from prior layout must be removed')
  const seats=objects.filter(o=>o.kind==='chair'&&((o.x===550&&o.y===1612)||(o.x===730&&o.y===936)))
  assert.equal(seats.length,2)
  for(const chair of seats){
    assert.equal(chair.facing,'n',`chair (${chair.x},${chair.y}) must retain facing 'n'`)
    const actor=seatedActor({id:'u',color:'#2060aa',avatar:'p2:x',x:chair.x,y:chair.y-37,emote:'sit',seat:{x:chair.x,y:chair.y}},objects)
    assert.equal(actor.seat.facing,chair.facing)
  }
  const horiz=objects.find(o=>o.kind==='shelf'&&o.x===726&&o.y===1796)
  const vert=objects.find(o=>o.kind==='shelf'&&o.x===792&&o.y===1697)
  assert.ok(horiz&&vert,'expected both backroom L-counter shelves')
  assert.ok(vert.y+vert.h/2<=horiz.y-horiz.h/2,'L-counter shelves must not overlap in Y')
})

test('F1 soccer goal collision oracle • all 6 nets block back and side panels while leaving front mouth open',()=>{
  const nets=objects.filter(o=>o.kind==='net')
  assert.equal(nets.length,pitches.length*2)
  const stepToward=(startX,startY,dx,dy,net)=>{
    const d=driver(startX,startY,[net])
    d.step(60,{x:dx,y:dy})
    return d.p
  }
  for(const net of nets){
    const field=pitches.find(f=>Math.abs(net.x-f.x)<=f.w/2+55&&Math.abs(net.y-f.y)<=f.h/2+55)
    assert.ok(field,`expected matching pitch for net at (${net.x},${net.y})`)
    const dir=Math.sign(net.x-field.x) // -1 for west goal, +1 for east goal
    const backX=net.x+dir*net.w/2
    const mouthX=net.x-dir*net.w/2

    // 1. Cannot walk through the back panel from outside the goal toward the pitch.
    const fromBack=stepToward(backX+dir*30,net.y,-dir,0,net)
    assert.ok((fromBack.x-backX)*dir>0,`must be blocked by back panel of net at (${net.x},${net.y}), got x=${fromBack.x}, backX=${backX}`)

    // 2. Cannot walk through the top side panel from north toward center.
    const topY=net.y-net.h/2
    const fromTop=stepToward(net.x,topY-30,0,1,net)
    assert.ok(fromTop.y<topY,`must be blocked by top side panel of net at (${net.x},${net.y}), got y=${fromTop.y}, topY=${topY}`)

    // 3. Cannot walk through the bottom side panel from south toward center.
    const botY=net.y+net.h/2
    const fromBot=stepToward(net.x,botY+30,0,-1,net)
    assert.ok(fromBot.y>botY,`must be blocked by bottom side panel of net at (${net.x},${net.y}), got y=${fromBot.y}, botY=${botY}`)

    // 4. CAN enter through the open front mouth from the pitch (stopped inside by the back panel).
    const fromMouth=stepToward(mouthX-dir*25,net.y,dir,0,net)
    assert.ok((fromMouth.x-mouthX)*dir>0,`must be able to enter open mouth of net at (${net.x},${net.y}), got x=${fromMouth.x}, mouthX=${mouthX}`)
    assert.ok((fromMouth.x-backX)*dir<0,`must be stopped inside by back panel of net at (${net.x},${net.y}), got x=${fromMouth.x}, backX=${backX}`)
  }
})


