import {readFileSync} from 'node:fs'
import test from 'node:test'
import assert from 'node:assert/strict'
import {floor} from './floor.mjs'
import {avatarRadiusPx,movement,near,SOCCER_GATE_SPEED_FACTOR} from './play.mjs'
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
    step(71,run)
    assert.equal(p.y,y)
    assert.equal(p.emote,'fall')
    player.jump(true)
    player.sit(chair)
    assert.equal(player.seat(),null)
    assert.deepEqual(sounds,['jump','click'])
    step(2,run)
    assert.equal(p.emote,'')
    assert.equal(p.jump,0)
    assert.ok(p.y<=rail.y-15)
    player.sit(chair)
    assert.equal(player.seat(),chair)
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
    c.sit(chair)
    assert.equal(c.seat(),chair)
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

test('Takeoff jumpRun oracle • releasing Shift mid-air keeps clearance, pressing Shift mid-air does not',()=>{
  const released=driver(rail.x,rail.y-75,[rail],60)
  released.jump(true)
  released.step(1,run)
  released.step(59,south)
  assert.ok(released.p.y>rail.y+15)
  assert.equal(released.p.emote,'')
  const cheated=driver(rail.x,rail.y-57,[rail],60)
  cheated.jump(false)
  cheated.step(1,south)
  cheated.step(59,run)
  assert.ok(cheated.p.y<=rail.y-15)
  assert.equal(cheated.p.emote,'fall')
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
  // Live Backroom fridge reachable from west (Backroom), occluded from east (Hall behind x=840 wall).
  const fridge=objects.find(o=>o.kind==='fridge')
  assert.equal(near({x:fridge.x-58,y:fridge.y},objects),fridge)
  assert.equal(near({x:872,y:fridge.y},objects),undefined)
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

test('Input owners & guards oracle • ShiftLeft/ShiftRight and W/ArrowUp release independently, editable/button guards work',()=>{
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
  assert.equal(isEditableElement({tagName:'DIV',getAttribute:k=>k==='role'?'textbox':null}),true)
  assert.equal(isEditableElement({tagName:'CANVAS'}),false)
  assert.equal(isButtonLike({tagName:'BUTTON'}),true)
  assert.equal(isButtonLike({tagName:'SUMMARY'}),true)
  assert.equal(isButtonLike({tagName:'DIV',getAttribute:k=>k==='role'?'button':null}),true)
  assert.equal(isButtonLike({tagName:'CANVAS'}),false)
})

test('Pointer & stick oracle • setPointerCapture failure still tracks/dedups, pointercancel clears handled, stick enforces zones',()=>{
  const listeners=new Map()
  const el={
    addEventListener:(t,fn)=>listeners.set(t,fn),
    setPointerCapture(){throw new Error('InvalidStateError')},
    hasPointerCapture(){return false},
  }
  const calls=[]
  const ctrl=bindPointerControl(el,{onStart:(_e,pid)=>calls.push(['start',pid]),onEnd:(_e,pid,c)=>calls.push(['end',pid,c])})
  listeners.get('pointerdown')({preventDefault(){}})
  assert.equal(ctrl.activePointer(),0)
  assert.equal(ctrl.isHandled(),true)
  listeners.get('pointerup')({})
  assert.equal(ctrl.consumeHandled(),true)
  assert.equal(ctrl.consumeHandled(),false)
  listeners.get('pointerdown')({pointerId:7,preventDefault(){}})
  listeners.get('pointercancel')({pointerId:7})
  assert.equal(ctrl.isHandled(),false)
  assert.deepEqual(calls,[['start',0],['end',0,false],['start',7],['end',7,true]])
  assert.deepEqual(computeStick(5,5),{active:true,x:0,y:0,fast:false,distance:Math.hypot(5,5)})
  const cardinal=computeStick(30,2)
  assert.equal(cardinal.x,1);assert.equal(cardinal.y,0);assert.equal(cardinal.fast,false)
  const diag=computeStick(40,40)
  assert.ok(Math.abs(diag.x-Math.SQRT1_2)<1e-9&&Math.abs(diag.y-Math.SQRT1_2)<1e-9&&diag.fast===true)
  assert.equal(computeStick(NaN,0).active,false)
  assert.equal(computeStick(Infinity,10).active,false)
})

test('CSS/HTML & threshold oracle • 200% zoom uses capability queries, #recover avoids #hint (#27701), #keys shows R, nearby unions y=220 (#27723)',()=>{
  const css=readFileSync(new URL('./hotel.css',import.meta.url),'utf8')
  const html=readFileSync(new URL('./index.html',import.meta.url),'utf8')
  assert.match(css,/@media\s*\(hover:\s*none\)\s*and\s*\(pointer:\s*coarse\)\s*\{\s*#keys\s*\{\s*display:\s*none/)
  assert.match(css,/@media\s*\(hover:\s*hover\),\s*\(pointer:\s*fine\)\s*\{\s*footer\s*\{\s*display:\s*none/)
  assert.doesNotMatch(css,/max-width:\s*849px|min-width:\s*850px/)
  assert.doesNotMatch(css,/#recover\s*\{[^}]*position:\s*absolute/)
  assert.match(css,/#hud:has\(#recover:not\(\[hidden\]\)\)\s*~\s*#hint/)
  assert.match(html,/R · Read room/)
  const tubeCab={kind:'cabinet',x:0,y:156,w:50,h:48,label:'TubeCab'}
  const hotelProp={kind:'desk',x:0,y:250,w:40,h:40,label:'HotelProp'}
  const merged=gatherNearby({x:0,y:220},[tubeCab,tubeCab],[hotelProp])
  assert.equal(merged.length,2)
  assert.equal(gatherNearby({x:0,y:400},[tubeCab],[hotelProp]).length,1)
  assert.equal(gatherNearby({x:0,y:50},[tubeCab],[hotelProp]).length,1)
  const pt=screenToWorld(210,160,{x:100,y:200},2,{rectLeft:10,rectTop:10,rectWidth:400,rectHeight:300,offsetWidth:200,offsetHeight:150,clientWidth:196,clientHeight:146,clientLeft:2,clientTop:2})
  assert.ok(pt&&Math.abs(pt.x-100)<1e-9&&Math.abs(pt.y-200)<1e-9)
  assert.equal(screenToWorld(50,50,{x:0,y:0},1,{rectWidth:0,rectHeight:0}),null)
})
