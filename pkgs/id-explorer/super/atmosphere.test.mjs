import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { atmosphere, audible, soundField, denTime, birdPose, overflight, mixSettings, blocked, crosses, sky, strength, trajectory, createBarrierCache, reducedMotionIndicator, MAX_BALL_SPEED } from './atmosphere.mjs'
import { floor, pitches } from './floor.mjs'
import { createCabinetAmbienceDucker } from './cabinet.mjs'

const kick={x:0,y:0,z:0,vx:480,vy:0,vz:0}

test('calendar oracle • 06 UTC is hotel midnight, 18 UTC noon, storm forecast repeats on all clients',()=>{
  for(let d=1;d<=70;d++) {
    const start=d*86400000
    const midnight=sky(start+6*3600000),noon=sky(start+18*3600000)
    assert.equal(midnight.light,0)
    assert.ok(midnight.night && !noon.night && noon.light>.4)
    assert.deepEqual(sky(start+18*3600000),noon)
  }
})

test('expiry oracle • strength is bounded and fades linearly, including after reload',()=>{
  assert.equal(strength(120000,60000),.5)
  assert.equal(strength(120000,130000),0)
  assert.equal(strength(300000,1),1)
  assert.equal(strength(NaN,0),0)
})

test('ray oracle • wall on direct acoustic path attenuates, parallel and beyond-source walls do not',()=>{
  const wall={x:10,y:0,w:1,h:20}
  for(let i=-20;i<=20;i++) {
    const a={x:0,y:i}, b={x:20,y:i}
    assert.equal(crosses(a,b,wall),Math.abs(i)<=10)
    assert.equal(crosses(b,a,wall),Math.abs(i)<=10)
    assert.equal(crosses(a,{x:5,y:0},wall),false)
    assert.equal(crosses(a,{x:0,y:100},wall),false)
  }
})

test('barrier oracle • lofted shots clear a low rail, floor shots rebound, late join uses kick-time mask',()=>{
  const rail={kind:'rail',x:100,y:0,w:10,h:500,solid:true,key:'rails1',gateKey:'rails1'}
  const ground=trajectory({...kick,mask:4},[rail])
  assert.ok(ground.frames.every(f=>f.x<=86))
  assert.ok(ground.frames.some(f=>f.vx<0))
  assert.ok(trajectory({...kick,vz:325},[rail]).frames.at(-1).x>150)
  assert.ok(trajectory({...kick,mask:0},[rail]).frames.at(-1).x>150)
  rail.solid=false
  assert.deepEqual(trajectory({...kick,mask:4},[rail]),ground)
})

test('drag oracle • all directions settle within six seconds, never gain horizontal speed or hit invisible boundaries',()=>{
  const open={...kick,x:pitches[0].x,y:pitches[0].y}
  for(let i=0;i<64;i++) {
    const angle=i*Math.PI/32
    const {frames}=trajectory({...open,vx:620*Math.cos(angle),vy:620*Math.sin(angle),vz:i%2?325:54},[])
    assert.ok(frames.length<=721)
    let speed=621
    for(const b of frames) {
      assert.ok(b.z>=0 && Math.hypot(b.vx,b.vy)<=speed+.00001)
      speed=Math.hypot(b.vx,b.vy)
    }
    const end=frames.at(-1)
    assert.equal(speed,0)
    assert.ok(Math.hypot(end.x-open.x,end.y-open.y)>400)
  }
})

test('net oracle • centre shot enters each goal, misses and high shots do not register',()=>{
  for(const {x,y,w} of pitches) for(const dir of [-1,1]) {
    const start={...kick,x:x+(w/2-150)*dir,y,vx:480*dir}
    const net={kind:'net',x:x+(w/2+22)*dir,y,w:43,h:136}
    const {frames,goal}=trajectory(start,[net])
    assert.ok(goal>0 && frames.some(f=>f.vx*dir<0))
    assert.equal(trajectory({...start,y:y+90},[net]).goal,-1)
    assert.equal(trajectory({...start,z:50,vz:325},[net]).goal,-1)
  }
})

test('interlock oracle • room occupant or body in blade path blocks closure, empty room permits it',()=>{
  const button={kind:'button',key:'arcade'}
  const shutter={kind:'shutter',key:'arcade',x:0,y:0,w:400,h:20}
  const room=(x,y)=>y<0?'Arcade':'Atrium'
  for(const y of [-600,10,21,23,70]) {
    assert.equal(blocked(button,[shutter],[{x:0,y}],room),y<22)
  }
  assert.equal(blocked(button,[shutter],[],room),false)
  assert.equal(blocked({kind:'button',key:'rails2'},[{gateKey:'rails2',x:0,y:0,w:100,h:5}],[{x:8,y:4}],room),true)
})

test('interaction oracle • no background writes, one event per kick, an empty room need not have a Web Audio device',()=>{
  const events=[]
  const player={x:0,y:0}
  const env=atmosphere({player,objects:[],read:(k,d)=>d,local:(k,d)=>d,write:(...args)=>events.push(args)})
  env.step(1/60)
  assert.equal(env.kick(),false)
  assert.equal(events.length,0)
  Object.assign(player,{x:pitches[0].x-30,y:pitches[0].y})
  assert.ok(env.kick(true))
  assert.equal(events.length,1)
  assert.equal(events[0][0],'ball0')
  assert.ok(events[0][1].vx>0 && events[0][1].vz>300)
})

test('weather oracle • forecast boundaries are continuous and generated precipitation stays bounded',()=>{
  for(let i=1;i<=256;i++){
    const t=i*540000
    assert.ok(Math.abs(sky(t).cloud-sky(t-1).cloud)<1e-9)
    for(const dt of [0,10000,22500,45000,500000]){
      const {cloud,rain,storm}=sky(t+dt)
      assert.ok(cloud>=0&&cloud<=1&&rain>=0&&rain<=1)
      if(storm)assert.ok(rain>.7)
    }
  }
})

test('acoustic oracle • direct sound falls smoothly with distance and closed barriers add attenuation',()=>{
  const listener={x:0,y:0},source={x:500,y:0},wall={x:200,y:0,w:10,h:50,solid:true}
  const direct=audible(listener,source,[])
  assert.equal(audible(listener,source,[wall]),direct*.34)
  assert.equal(audible(listener,source,[{...wall,solid:false}]),direct)
  let previous=1
  for(let x=0;x<=1800;x+=10){
    const now=audible(listener,{x,y:0},[])
    assert.ok(now>=0&&now<=previous)
    previous=now
  }
  assert.equal(previous,0)
})

test('mixer oracle • persisted silence is retained, invalid levels never reach an AudioParam',()=>{
  const saved={music:0,ambience:.4,actions:1,gentle:true}
  assert.deepEqual(mixSettings(saved),saved)
  assert.deepEqual(mixSettings({music:NaN,ambience:'bad',actions:Infinity,gentle:'false'}),mixSettings(null))
  assert.equal(mixSettings({actions:100}).actions,1)
  assert.equal(mixSettings({music:-1}).music,0)
})

test('render oracle • gentle atrium and occupied floor preserve caller state and never paint above the hotel',()=>{
  const player={x:-710,y:2240}
  const env=atmosphere({player,objects:[{kind:'cabinet',slot:0,x:-710,y:2240}],read:(k,d)=>d,
    local:(k,d)=>k==='sound-light'?{gentle:true}:d})
  let depth=0,draws=0
  const c=new Proxy({
    save(){depth++},restore(){assert.ok(--depth>=0)},
    fillRect(...args){assert.ok(args.every(Number.isFinite));draws++},
    createRadialGradient(){return {addColorStop(){}}}
  },{get:(o,key)=>o[key]??(()=>{})})
  env.effects(c,0,-100,320,500)
  assert.equal(draws,0)
  env.draw(c,-710,2240,390,844)
  env.effects(c,-710,2240,390,844)
  assert.ok(draws>20)
  assert.equal(depth,0)
})

test('masking oracle • soft obstacles, hard walls and competing sources have different attenuation',()=>{
  const p={x:0,y:0},far={x:640,y:0},near={x:16,y:0}
  const cabinet={kind:'cabinet',x:120,y:0,w:48,h:58,solid:true}
  const open=audible(p,far,[]),blocked=audible(p,far,[cabinet])
  assert.ok(open>blocked&&blocked>audible(p,far,[{...cabinet,kind:'wall'}]))
  assert.equal(audible(p,cabinet,[cabinet]),audible(p,cabinet,[]))
  const both=soundField(p,[near,far],[])
  assert.ok(both.get(far)<open)
  assert.ok(both.get(far)/open < both.get(near)/audible(p,near,[]))
  assert.equal(both.get(far),soundField(p,[far,near],[]).get(far))
  assert.equal(soundField(p,[near,far],[],o=>o===near?0:1).get(far),open)
})

test('perch oracle • indoor finches hop by day, sill birds shelter during rain, still mode fixes their position',()=>{
  const day={night:false,rain:0}
  const garden={x:-916,y:2316,kind:'songbird'},sill={x:240,y:5306,kind:'window'}
  const poses=Array.from({length:72},(_,i)=>birdPose(garden,i*125,day))
  assert.ok(poses.some(p=>p.y<garden.y)&&poses.some(p=>p.y===garden.y))
  assert.deepEqual(birdPose(garden,0,day,true),birdPose(garden,4600,day,true))
  const visits=Array.from({length:64},(_,i)=>birdPose(sill,i*31000,day))
  assert.ok(visits.includes(null)&&visits.some(p=>p&&p.y===sill.y-13))
  assert.equal(birdPose(sill,31000,{...day,rain:.8}),null)
  assert.equal(birdPose(garden,31000,{...day,night:true}),null)
})

test('skylight oracle • hawks and flocks fly in daylight, the long shadow crosses on stormy nights only',()=>{
  const day={night:false,storm:false},night={night:true,storm:true}
  assert.equal(overflight(1000,0,day).kind,'hawk')
  assert.equal(overflight(43000,0,day).kind,'flock')
  assert.equal(overflight(120,0,night).kind,'shadow')
  assert.equal(overflight(120,1,night),null)
  assert.equal(overflight(120,0,{...night,storm:false}),null)
  assert.equal(overflight(120,0,{...day,storm:true}),null)
  for(const sky of [day,night])assert.equal(overflight(120,0,sky,true),null)
})

test('dance oracle • eight bars per style, motion preferences stop the floor without changing musical time',()=>{
  const cue=t=>denTime(t,120,true,false)
  assert.deepEqual([0,16000,32000,48000,64000].map(t=>cue(t).style),['club','half-time','pop','rock','club'])
  assert.equal(denTime(48000,120,false,false).style,'lounge')
  assert.equal(cue(499).tile,0)
  assert.equal(cue(500).tile,1)
  assert.equal(cue(500).step,4)
  assert.deepEqual(denTime(500,120,true,true),{...cue(500),tile:0,still:true})
})

test('gesture oracle • den voices wait for input, fire once per step and obey local mute',t=>{
  const started=[],saved=new Map()
  for(const key of ['window','AudioContext']){
    const old=Object.getOwnPropertyDescriptor(globalThis,key)
    t.after(()=>{if(old)Object.defineProperty(globalThis,key,old);else delete globalThis[key]})
  }
  globalThis.window=new EventTarget()
  const param=()=>({setValueAtTime(){},exponentialRampToValueAtTime(){},setTargetAtTime(){}})
  globalThis.AudioContext=class{
    state='running'
    currentTime=0
    createGain(){return {gain:param(),connect(){}}}
    createOscillator(){return {frequency:param(),connect(){},start(){started.push(this.type)},stop(){}}}
  }
  let clock=6*3600000
  t.mock.method(Date,'now',()=>clock)
  const env=atmosphere({
    player:{x:2480,y:770},objects:[],read:(k,d)=>d,local:(k,d)=>d,save:(k,v)=>saved.set(k,v),
    skin:{records:{3:{name:'Check',beat:120,notes:'1'.repeat(16),bass:'1'.repeat(16)}}}
  })
  env.step()
  assert.equal(started.length,0)
  window.dispatchEvent(new Event('pointerdown'))
  env.step()
  assert.ok(started.includes('triangle')&&started.includes('sine'))
  const count=started.length
  env.step()
  assert.equal(started.length,count)
  env.mute()
  clock+=500
  env.step()
  assert.equal(saved.get('muted'),true)
  assert.equal(started.length,count)
  env.mute()
  env.step()
  assert.ok(started.length>count)
})

test('trajectory fuzz oracle • NaN/Infinity/null sanitize cleanly and extreme velocity clamps fast',()=>{
  const bad=trajectory({x:NaN,y:Infinity,z:-9,vx:NaN,vy:Infinity,vz:Infinity},[null,{x:NaN,y:0,w:10,h:10}])
  assert.ok(bad.frames.every(f=>Number.isFinite(f.x)&&Number.isFinite(f.y)&&Number.isFinite(f.z)&&f.z>=0))
  const t0=performance.now()
  const extreme=trajectory({x:0,y:0,z:0,vx:1e6,vy:1e6,vz:0},[])
  const ms=performance.now()-t0
  assert.ok(ms<25,'extreme trajectory too slow: '+ms+'ms')
  assert.ok(Math.hypot(extreme.frames[0].vx,extreme.frames[0].vy)<=MAX_BALL_SPEED+1e-6)
  // Normal kick speeds (480 / 620) must never be clamped.
  assert.equal(trajectory({x:0,y:0,z:0,vx:620,vy:0,vz:54},[]).frames[0].vx,620)
})

test('barrier cache oracle (#27766) • matches uncached scan, invalidates on gate toggle, computes <1ms per step',()=>{
  const state={}
  const model=floor({catalog:[{id:'rally',title:'Rally'}],read:(k,d)=>state[k]??d})
  const cache=createBarrierCache(model.objects)
  const sources=model.objects.filter(o=>['music','jukebox','fire','desk','fridge','window'].includes(o.kind))
  const rawBarriers=cache.all()
  const listener={x:2470,y:1900}
  const cached=soundField(listener,sources,cache)
  const uncached=soundField(listener,sources,rawBarriers)
  assert.equal(cached.size,uncached.size)
  for(const [src,val] of uncached)assert.ok(Math.abs(cached.get(src)-val)<1e-12)
  const v0=cache.version()
  state.gate1s=false
  const v1=cache.version()
  assert.ok(v1>v0)
  // Verify attenuation changes across an open gate vs closed gate.
  const srcBehind={kind:'jukebox',x:2470,y:2200,w:40,h:40}
  const gateOpen=audible({x:2470,y:1900},srcBehind,cache)
  state.gate1s=true
  const gateClosed=audible({x:2470,y:1900},srcBehind,cache)
  assert.ok(gateOpen>gateClosed)
  const t0=performance.now()
  for(let i=0;i<200;i++)soundField(listener,sources,cache)
  const perStep=(performance.now()-t0)/200
  assert.ok(perStep<1,'cached soundField exceeded 1ms: '+perStep)
})

test('reducedMotionIndicator & server clockOffset oracle (S8.14, S9.5)',t=>{
  assert.equal(reducedMotionIndicator(0.8,false),null)
  assert.equal(reducedMotionIndicator(0.01,true),null)
  assert.equal(reducedMotionIndicator(NaN,true),null)
  assert.equal(reducedMotionIndicator(Infinity,true),null,'non-finite Infinity intentionally returns null')
  assert.deepEqual(reducedMotionIndicator(0.1,true),{level:0.1,label:'mild',tellLevel:1})
  assert.deepEqual(reducedMotionIndicator(0.4,true),{level:0.4,label:'tipsy',tellLevel:2})
  assert.deepEqual(reducedMotionIndicator(0.8,true),{level:0.8,label:'heavy_intoxication',tellLevel:3})
  const noon=18*3600000
  t.mock.method(Date,'now',()=>noon)
  const writes=[]
  const env=atmosphere({player:{x:pitches[0].x-30,y:pitches[0].y},objects:[],read:(k,d)=>d,local:(k,d)=>d,write:(...a)=>writes.push(a),clockOffsetMs:0})
  env.step()
  assert.equal(env.night(),false)
  env.setClockOffset(12*3600000)
  env.setClockOffset(NaN)
  assert.equal(env.clockOffset(),12*3600000)
  env.step()
  assert.equal(env.night(),true)
  assert.equal(env.kick(),true)
  assert.equal(writes[0][1].t,noon+12*3600000)
})

test('Warehouse ball draw oracle (#27723) • atmo.draw renders loose ball north of y=220 while atmo.effects stays silent',()=>{
  let draws=0
  const c=new Proxy({
    save(){},restore(){},
    fillRect(...args){assert.ok(args.every(Number.isFinite));draws++},
    createRadialGradient(){return {addColorStop(){}}}
  },{get:(o,key)=>o[key]??(()=>{})})
  const env=atmosphere({
    player:{x:0,y:120},objects:[],local:(k,d)=>d,
    read:(k,d)=>k==='ball0'?{x:0,y:120,z:0,vx:0,vy:0,vz:0,t:0}:d,
  })
  env.step()
  env.effects(c,0,-100,320,500)
  assert.equal(draws,0)
  env.effects(c,0,100,320,500)
  assert.ok(draws>0,'overlapping viewport with y+h/2>=220 must keep hotel effects active')
  draws=0
  env.draw(c,0,120,320,240)
  assert.ok(draws>0)
})

test('barrier cache hardening oracle • tracks rails1 with open gates, detects push/move/solid/swap, isolates caller mutations, handles Infinity/NaN/±1e9',()=>{
  const state={gate1w:false,gate1s:false,gate1e:false,rails1:true}
  const model=floor({catalog:[{id:'rally',title:'Rally'}],read:(k,d)=>state[k]??d})
  const railCache=createBarrierCache(model.objects)
  const railSrc={kind:'jukebox',x:1450,y:2150,w:40,h:40}
  const rListener={x:1450,y:1900}
  const railObj=model.objects.find(o=>o.kind==='rail'&&o.gateKey==='rails1'&&o.w>500)
  const throughRail=audible({x:railObj.x,y:railObj.y-50},{x:railObj.x,y:railObj.y+50},railCache)
  state.rails1=false
  const railDown=audible({x:railObj.x,y:railObj.y-50},{x:railObj.x,y:railObj.y+50},railCache)
  assert.ok(railDown>throughRail,'rails1 toggle with all gates open must invalidate cache')
  // In-place push, wall.solid flip, wall.x move, ref swap, caller mutation.
  const list=[]
  const mc=createBarrierCache(list)
  const open=audible({x:0,y:0},{x:400,y:0},mc)
  const wall={kind:'wall',x:1000,y:0,w:20,h:100,solid:false}
  list.push(wall)
  assert.equal(audible({x:0,y:0},{x:400,y:0},mc),open)
  wall.x=200
  assert.equal(audible({x:0,y:0},{x:400,y:0},mc),open)
  wall.solid=true
  assert.ok(audible({x:0,y:0},{x:400,y:0},mc)<open,'non-gate wall.solid flip & move must invalidate cache')
  const leaked=mc.candidates({x:0,y:0},{x:400,y:0})
  assert.equal(leaked.length,1)
  leaked.length=0
  assert.equal(mc.candidates({x:0,y:0},{x:400,y:0}).length,1,'caller mutation must not corrupt cache')
  const swapped=mc.candidates({x:0,y:0},{x:400,y:0},[])
  assert.equal(swapped.length,0,'ref swap passed to candidates() must rebuild')
  // Non-finite & huge spans must return promptly without NaN or hang.
  assert.deepEqual(mc.candidates({x:Infinity,y:0},{x:0,y:0}),[])
  assert.deepEqual(mc.candidates({x:NaN,y:0},{x:0,y:0}),[])
  const huge=mc.candidates({x:-1e9,y:0},{x:1e9,y:0})
  assert.ok(Array.isArray(huge))
  assert.equal(audible({x:NaN,y:0},{x:0,y:0},mc),0)
  assert.equal(audible({x:Infinity,y:0},{x:Infinity,y:0},mc),0)
  assert.equal(soundField({x:Infinity,y:0},[{x:Infinity,y:0}],mc).size,0)
  assert.equal(soundField({x:0,y:0},[{x:Infinity,y:0}],mc).size,0)
  assert.ok(railSrc&&rListener)
})

test('atmosphere dispose oracle • removes pointerdown and keydown audio unlock listeners',t=>{
  let audioCtorCalls=0
  for(const key of ['window','AudioContext']){
    const old=Object.getOwnPropertyDescriptor(globalThis,key)
    t.after(()=>{if(old)Object.defineProperty(globalThis,key,old);else delete globalThis[key]})
  }
  globalThis.window=new EventTarget()
  globalThis.AudioContext=class{constructor(){audioCtorCalls++};state='running'}
  const env=atmosphere({player:{x:0,y:0},objects:[],read:(k,d)=>d,local:(k,d)=>d})
  env.dispose()
  window.dispatchEvent(new Event('pointerdown'))
  window.dispatchEvent(new Event('keydown'))
  assert.equal(audioCtorCalls,0)
})

test('barrier cache & soundField iter3 oracle • standalone rail toggle, non-barrier kind->wall mutation, gain clamping 1e200 & -10',()=>{
  let railSolid=true
  const standaloneRail={kind:'rail',x:200,y:0,w:20,h:100}
  Object.defineProperty(standaloneRail,'solid',{enumerable:true,get:()=>railSolid})
  const rc=createBarrierCache([standaloneRail])
  const through=audible({x:0,y:0},{x:400,y:0},rc)
  railSolid=false
  const open=audible({x:0,y:0},{x:400,y:0},rc)
  assert.ok(open>through,'standalone rail toggle with no sibling gate must invalidate cache')
  // Non-barrier object mutated in-place to 'wall' and back to 'plant'.
  const plant={kind:'plant',x:200,y:0,w:20,h:100,solid:true}
  const kc=createBarrierCache([plant])
  const clearAud=audible({x:0,y:0},{x:400,y:0},kc)
  plant.kind='wall'
  const blockedAud=audible({x:0,y:0},{x:400,y:0},kc)
  assert.ok(blockedAud<clearAud,'in-place plant->wall .kind mutation must invalidate cache')
  plant.kind='plant'
  assert.equal(audible({x:0,y:0},{x:400,y:0},kc),clearAud,'in-place wall->plant .kind mutation must invalidate cache')
  // soundField gain clamping prevents Infinity - Infinity = NaN and negative-gain attenuation.
  const srcs=[{kind:'jukebox',x:50,y:0},{kind:'fire',x:80,y:0}]
  const huge=soundField({x:0,y:0},srcs,createBarrierCache([]),()=>1e200)
  for(const v of huge.values())assert.ok(Number.isFinite(v),'1e200 gain must stay finite, not NaN')
  const neg=soundField({x:0,y:0},srcs,createBarrierCache([]),()=>-10)
  const zero=soundField({x:0,y:0},srcs,createBarrierCache([]),()=>0)
  for(const s of srcs){
    assert.ok(Number.isFinite(neg.get(s)))
    assert.equal(neg.get(s),zero.get(s),'negative gain must clamp to 0')
  }
})

test('ballSignature & weather oracle • exposes rounded live ball coords and moving state while in flight',t=>{
  let clock=1000
  t.mock.method(Date,'now',()=>clock)
  const launch={x:pitches[0].x,y:pitches[0].y,z:0,vx:400,vy:0,vz:120,t:clock,mask:0}
  const env=atmosphere({
    player:{x:pitches[0].x,y:pitches[0].y},objects:[],local:(k,d)=>d,
    read:(k,d)=>k==='ball0'?launch:d,
  })
  env.step()
  const sig0=env.ballSignature()
  assert.ok(sig0.startsWith('1:'),'expected moving flag 1 while ball0 is in flight: '+sig0)
  clock+=150
  env.step()
  const sig1=env.ballSignature()
  assert.ok(sig1.startsWith('1:'))
  assert.notEqual(sig1,sig0,'ballSignature must advance with live ball.b coords during flight')
  clock+=10000
  env.step()
  const sigRest=env.ballSignature()
  assert.ok(sigRest.startsWith('0:'),'expected moving flag 0 once ball0 comes to rest: '+sigRest)
  const w=env.weather()
  for(const k of ['night','storm','rain','cloud','light','sun'])assert.ok(k in w,'missing weather field: '+k)
  assert.equal(typeof w.night,'boolean')
  assert.equal(typeof w.storm,'boolean')
  assert.ok(Number.isFinite(w.light)&&Number.isFinite(w.sun))
})

test('audio cues & live setSkin oracle • click/key exist in defaultCues and setSkin swaps cues without recreating AudioContext',t=>{
  const played=[]
  let ctxCount=0
  class FakeAudioContext{
    constructor(){ctxCount++;this.currentTime=0;this.state='running';this.destination={}}
    createGain(){return {gain:{value:1,setValueAtTime(){},exponentialRampToValueAtTime(){},setTargetAtTime(){}},connect(){}}}
    createOscillator(){
      const osc={type:'triangle',frequency:{setValueAtTime(hz){played.push(hz)},exponentialRampToValueAtTime(){}},connect(){},start(){},stop(){}}
      return osc
    }
    resume(){return Promise.resolve()}
  }
  const listeners=new Map()
  const prevWin=globalThis.window,prevCtx=globalThis.AudioContext
  globalThis.AudioContext=FakeAudioContext
  globalThis.window={addEventListener:(k,fn)=>listeners.set(k,fn),removeEventListener:k=>listeners.delete(k)}
  t.after(()=>{
    if(prevWin===undefined)delete globalThis.window;else globalThis.window=prevWin
    if(prevCtx===undefined)delete globalThis.AudioContext;else globalThis.AudioContext=prevCtx
  })
  const env=atmosphere({player:{x:0,y:300},objects:[],read:(_k,d)=>d,local:(_k,d)=>d,save(){},skin:{cues:{}}})
  listeners.get('pointerdown')()
  assert.equal(ctxCount,1)
  env.sound('click')
  const clickHz=played.splice(0)
  env.sound('key')
  const keyHz=played.splice(0)
  assert.ok(clickHz.length>=1&&clickHz.every(f=>f>=20&&f<=12000),'click cue frequencies must be in [20,12000] Hz')
  assert.ok(keyHz.length>=1&&keyHz.every(f=>f>=20&&f<=12000),'key cue frequencies must be in [20,12000] Hz')
  assert.notDeepEqual(clickHz,[392],'click must not fall back to generic [392]')
  assert.notDeepEqual(keyHz,[392],'key must not fall back to generic [392]')
  assert.notDeepEqual(clickHz,keyHz,'click and key cues should be distinct')
  env.setSkin({cues:{click:[784,1046]}})
  env.sound('click')
  assert.deepEqual(played,[784,1046],'setSkin must update cues live')
  assert.equal(ctxCount,1,'setSkin must preserve AudioContext')
  env.setSkin({cues:{}})
  played.length=0
  env.sound('click')
  assert.deepEqual(played,clickHz,'switching back to empty cues must restore default click cue')
  env.dispose()
})

test('Warehouse ball western boundary oracle (#27723) • kicking west north of y=220 clamps at x >= -1088 and rebounds east',()=>{
  const path=trajectory({x:-1060,y:120,z:0,vx:-620,vy:0,vz:54},[])
  assert.ok(path.frames.length>1)
  assert.ok(path.frames.every(f=>f.y>=220||f.x>=-1088),'every Warehouse frame must satisfy x >= -1088')
  assert.ok(path.frames.some(f=>f.x===-1088&&f.vx>0),'ball hitting western Warehouse bound must rebound east')
  // Legal lobbed Arcade kick flying north over the Arcade wall clears y < 220 smoothly without teleporting east (R1).
  const objects=floor({catalog:[],read:(_k,d)=>d}).objects
  const lob=trajectory({x:-780,y:320,z:59,vx:0,vy:-480,vz:325},objects)
  assert.ok(lob.frames.some(f=>f.y<220),'expected legal Arcade lob to clear y < 220')
  for(let i=1;i<lob.frames.length;i++){
    const prev=lob.frames[i-1],cur=lob.frames[i]
    assert.ok(Math.abs(cur.x-prev.x)<20,`unexpected x jump at frame ${i}: ${prev.x} -> ${cur.x}`)
  }
  assert.ok(lob.frames.filter(f=>f.y<220).every(f=>f.x<-700),'airborne Arcade lob must stay on Arcade x lane')
  // Diagonal NW exit from inside Warehouse still clamps at x >= -1088 north of y=220 and rebounds east.
  const diag=trajectory({x:-1060,y:225,z:0,vx:-300,vy:-100,vz:0},[])
  assert.ok(diag.frames.some(f=>f.y<220),'expected diagonal NW kick to enter y < 220')
  assert.ok(diag.frames.every(f=>f.y>=220||f.x>=-1088),'diagonal NW exit from Warehouse must clamp x >= -1088')
  assert.ok(diag.frames.some(f=>f.x===-1088&&f.vx>0),'diagonal NW exit must rebound east at x=-1088')
  // Open doorway lobby at x=0, y=120 remains playable without distortion.
  const open=trajectory({x:0,y:120,z:0,vx:0,vy:-200,vz:0},[])
  assert.equal(open.frames[0].x,0)
  assert.equal(open.frames[0].y,120)
  assert.ok(open.frames.at(-1).y<120)
})

test('auto-close oracle (#28270) • open breakroom door and soccer gate close after ~1s once threshold is clear',()=>{
  const state={breakroom:false,rails1:true,gate1s:false}
  const writes=[]
  const nowRef={t:1_000_000}
  const origNow=Date.now
  Date.now=()=>nowRef.t
  try{
    const hotel=floor({read:(k,f)=>state[k]??f,catalog:[]})
    const player={x:-72,y:1310} // standing directly inside breakroom doorway threshold
    const env=atmosphere({
      player,
      people:()=>[],
      objects:hotel.objects,
      room:hotel.room,
      online:()=>false,
      read:(k,f)=>state[k]??f,
      local:(_k,d)=>d,
      save(){},
      say(){},
      write:(k,v)=>{state[k]=v;writes.push([k,v]);return true},
    })
    env.step(0.05)
    nowRef.t+=1500
    env.step(0.05)
    assert.deepEqual(writes,[['gate1s',true]],'clear gate1s closes after 1s while occupied breakroom stays open')
    assert.equal(state.breakroom,false)
    // Move actor clear of breakroom threshold; breakroom now auto-closes after ~1s.
    player.x=0;player.y=1310
    env.step(0.05)
    assert.equal(state.breakroom,false,'timer starts on first clear step')
    nowRef.t+=900
    env.step(0.05)
    assert.equal(state.breakroom,false,'must stay open before 1000ms')
    nowRef.t+=150
    env.step(0.05)
    assert.equal(state.breakroom,true,'breakroom closes after 1000ms clear')
  }finally{
    Date.now=origNow
  }
})

test('gate alarm & lockout oracle (#28270) • closing occupied Arcade escalates alarm, locks breakroom from Backroom side, allows exit from Arcade, dims to black, and fires onRoomEmptyReload',()=>{
  const state={arcade:false,den:false,breakroom:true}
  const notices=[],reloads=[],writes=[]
  const hotel=floor({read:(k,f)=>state[k]??f,catalog:[]})
  const player={x:0,y:1310} // inside Backroom
  const occupant={x:-400,y:1200} // inside Arcade
  const env=atmosphere({
    player,
    people:()=>[occupant],
    objects:hotel.objects,
    room:hotel.room,
    online:()=>false,
    read:(k,f)=>state[k]??f,
    local:(_k,d)=>d,
    save(){},
    say:msg=>notices.push(msg),
    onRoomEmptyReload:room=>reloads.push(room),
    write:(k,v)=>{state[k]=v;writes.push([k,v]);return true},
  })
  const arcadeBtn=hotel.objects.find(o=>o.kind==='button'&&o.key==='arcade')
  const breakroomDoor=hotel.objects.find(o=>o.kind==='shutter'&&o.key==='breakroom')
  assert.equal(env.act(arcadeBtn),true)
  assert.equal(env.alarmState().active,true)
  assert.equal(env.alarmState().arcade.active,true)
  const initialIntensity=env.alarmState().intensity
  env.step(2)
  assert.ok(env.alarmState().intensity>initialIntensity,'alarm intensity must escalate while occupied')
  assert.equal(state.arcade,false,'arcade must remain open while occupied')

  // Breakroom side cannot open breakroom door while alarm is active
  env.act(breakroomDoor)
  assert.equal(state.breakroom,true,'breakroom door must stay locked from Backroom side during alarm')
  assert.ok(notices.some(n=>/locked/i.test(n)))

  // Exiting from inside Arcade side IS allowed during alarm
  player.x=-200;player.y=1310
  env.act(breakroomDoor)
  assert.equal(state.breakroom,false,'breakroom door must allow exiting from Arcade side during alarm')

  // Clear Arcade (both player and occupant exit) -> gate shuts, lights dim smoothly to pitch black, onRoomEmptyReload fires once
  player.x=0;player.y=1310
  occupant.x=-550;occupant.y=2950
  env.step(0.05)
  assert.equal(state.arcade,true,'arcade gate shuts once empty')
  assert.equal(env.alarmState().active,false)
  env.step(0.15)
  assert.ok(env.roomLightLevel('arcade')<1,'lights must begin dimming')
  for(let i=0;i<10;i++)env.step(0.15)
  assert.equal(env.roomLightLevel('arcade'),0,'room lights must reach pitch black')
  assert.deepEqual(reloads,['Arcade'])
})

test('sound timing oracle (#28327) • stepAutoClose and act defer gate cue until confirmed and suppress rejected optimistic writes',t=>{
  const played=[]
  class FakeAudioContext{
    constructor(){this.currentTime=0;this.state='running';this.destination={}}
    createGain(){return {gain:{value:1,setValueAtTime(){},exponentialRampToValueAtTime(){},setTargetAtTime(){}},connect(){}}}
    createOscillator(){
      return {type:'triangle',frequency:{setValueAtTime(hz){played.push(hz)},exponentialRampToValueAtTime(){}},connect(){},start(){},stop(){}}
    }
    resume(){return Promise.resolve()}
  }
  const listeners=new Map()
  const prevWin=globalThis.window,prevCtx=globalThis.AudioContext,prevNow=Date.now
  let fakeNow=1_700_000_000_000
  Date.now=()=>fakeNow
  globalThis.AudioContext=FakeAudioContext
  globalThis.window={addEventListener:(k,fn)=>listeners.set(k,fn),removeEventListener:k=>listeners.delete(k)}
  t.after(()=>{
    Date.now=prevNow
    if(prevWin===undefined)delete globalThis.window;else globalThis.window=prevWin
    if(prevCtx===undefined)delete globalThis.AudioContext;else globalThis.AudioContext=prevCtx
  })

  const confirmed={breakroom:false,rails1:true,gate1s:false}
  const optimistic={}
  const hotel=floor({read:(k,f)=>optimistic[k]??confirmed[k]??f,catalog:[]})
  const door=hotel.objects.find(o=>o.kind==='shutter'&&o.key==='breakroom')
  const env=atmosphere({
    player:{x:door.x+80,y:door.y},
    people:()=>[],
    objects:hotel.objects,
    room:hotel.room,
    online:()=>true,
    read:(k,f)=>optimistic[k]??confirmed[k]??f,
    confirmed:(k,f)=>confirmed[k]??f,
    local:(_k,d)=>d,
    save(){},
    say(){},
    write:(k,v)=>{optimistic[k]=v;return true},
  })
  listeners.get('pointerdown')()
  const gatePlays=()=>played.filter(hz=>hz===196||hz===247)
  // Clear any ambient oscillator started by pointerdown/initial step.
  played.length=0

  // 1. stepAutoClose optimistic write must not fire gate sound before confirmation.
  env.step(0.1)
  fakeNow+=1100
  env.step(0.1)
  assert.equal(optimistic.breakroom,true,'auto-close wrote optimistic true')
  assert.deepEqual(gatePlays(),[],'unconfirmed auto-close must not fire gate sound prematurely')

  // Server rejects optimistic write -> reverts without firing any gate sound.
  delete optimistic.breakroom
  env.step(0.1)
  assert.deepEqual(gatePlays(),[],'rejected auto-close must never fire gate sound')

  // After retry backoff, optimistic write succeeds and server confirms -> fires gate cue once.
  fakeNow+=2600
  env.step(0.1)
  fakeNow+=1100
  env.step(0.1)
  assert.equal(optimistic.breakroom,true)
  assert.deepEqual(gatePlays(),[],'still waiting for server confirmation')
  delete optimistic.breakroom
  confirmed.breakroom=true
  env.step(0.1)
  assert.deepEqual(gatePlays(),[196,247],'confirmed auto-close must fire gate sound cue')
  env.step(0.1)
  assert.deepEqual(gatePlays(),[196,247],'gate sound cue must fire exactly once')

  // 2. act() opening breakroom also waits for confirmation before firing gate cue.
  played.length=0
  assert.equal(env.act(door),true)
  assert.equal(optimistic.breakroom,false)
  assert.deepEqual(gatePlays(),[],'unconfirmed act() open must not fire gate sound prematurely')
  delete optimistic.breakroom
  confirmed.breakroom=false
  env.step(0.1)
  assert.deepEqual(gatePlays(),[196,247],'confirmed act() open must fire gate sound cue once')
  env.dispose()
})



test('kick echo oracle • server restamping never replays the start and converges to a spectator',t=>{
  let now=10000
  t.mock.method(Date,'now',()=>now)
  const {x,y}=pitches[0]
  const position=env=>Number(env.ballSignature().split(':')[1].split(',')[0])
  for(const lob of [false,true])for(const latency of [35,110,240]){
    let live
    const api={player:{x:x-25,y},objects:[],local:(k,d)=>d,
      read:(k,d)=>k==='ball0'?live:d,write:(_,shot)=>{live=shot;return true}}
    const local=atmosphere(api)
    assert.ok(local.kick(lob))
    now+=latency*2
    local.step()
    const predicted=position(local)
    assert.ok(predicted>x)
    live={...live,t:live.t+latency}
    local.step()
    assert.equal(position(local),predicted,'receipt must not rewind a moving shot')
    const spectator=atmosphere(api)
    spectator.step()
    assert.ok(position(spectator)<predicted)
    let previous=predicted
    for(let elapsed=0;elapsed<latency*4;elapsed+=20){
      now+=20
      local.step()
      assert.ok(position(local)>previous,'catch-up must not freeze or reverse the ball')
      previous=position(local)
    }
    spectator.step()
    assert.equal(local.ballSignature(),spectator.ballSignature())
  }
})

test('kick correction oracle • remote changes and rejected predictions take effect immediately',t=>{
  let now=10000,live
  t.mock.method(Date,'now',()=>now)
  const {x,y}=pitches[0]
  const api={player:{x:x-25,y},objects:[],local:(k,d)=>d,
    read:(k,d)=>k==='ball0'?live:d,write:(_,shot)=>{live=shot;return true}}
  const env=atmosphere(api)
  const home=env.ballSignature()
  assert.ok(env.kick())
  now+=160
  env.step()
  live={...live,t:now,vx:-620}
  env.step()
  const peer=atmosphere(api)
  peer.step()
  assert.equal(env.ballSignature(),peer.ballSignature())
  assert.ok(env.kick())
  now+=100
  env.step()
  live=null
  env.step()
  assert.equal(env.ballSignature(),home)
})

test('Stage oracle • effects increase by degree, still mode suppresses motion, color changes and storm shadows',async()=>{
  const {alcoholStage}=await import('./atmosphere.mjs')
  let prev=alcoholStage(0)
  for(let i=0;i<=100;i++){
    const fx=alcoholStage(i/100),still=alcoholStage(i/100,true)
    for(const key of ['blurPx','swayX','swayY','brightness','saturate']){
      assert.ok(fx[key]>=prev[key])
      assert.equal(still[key],key==='brightness'||key==='saturate'?1:0)
    }
    prev=fx
  }
  assert.ok(prev.blurPx>0&&prev.swayX>0&&prev.swayY>0)
  const storm={night:true,storm:true}
  for(let i=0;i<3;i++){
    const start=(367-i*37)*1000
    assert.equal(overflight(start-1,i,storm),null)
    assert.equal(overflight(start+599,i,storm).kind,'shadow')
    assert.equal(overflight(start+601,i,storm),null)
    assert.equal(overflight(start+300,i,storm,true),null)
  }
})

test('Android id.audio/v1 bridge oracle • handshake, setPrefs, mute, haptics, channel preservation, and clean detach',t=>{
  const saved=new Map(),oscillators=[]
  const gainNodes=[]
  for(const key of ['window','AudioContext','__idAudioPort','__idAudioPortStringMode']){
    const old=Object.getOwnPropertyDescriptor(globalThis,key)
    t.after(()=>{if(old)Object.defineProperty(globalThis,key,old);else delete globalThis[key]})
  }
  const win=new EventTarget()
  globalThis.window=win
  const mkParam=v=>{
    const p={value:v,targets:[],setValueAtTime(x){p.value=x},exponentialRampToValueAtTime(){},setTargetAtTime(x){p.value=x;p.targets.push(x)}}
    return p
  }
  globalThis.AudioContext=class{
    state='running'
    currentTime=0
    createGain(){const g={gain:mkParam(1),connect(){}};gainNodes.push(g);return g}
    createOscillator(){return {frequency:mkParam(440),connect(){},start(){oscillators.push(this.type)},stop(){}}}
  }

  const sent=[]
  let portListener=null
  const fakePort={
    postMessage(msg){sent.push(msg)},
    addEventListener(type,fn){if(type==='message')portListener=fn},
    removeEventListener(type,fn){if(type==='message'&&portListener===fn)portListener=null},
    start(){},
  }

  const env=atmosphere({
    player:{x:0,y:0},objects:[],read:(k,d)=>d,local:(k,d)=>d,save:(k,v)=>saved.set(k,v),
  })
  assert.equal(env.androidStatus().attached,false)

  // Window MessageEvent handshake in string JSON mode (matches Android WebView.postWebMessage).
  const evt=new Event('message')
  evt.data='id.audio/v1'
  evt.ports=[fakePort]
  win.dispatchEvent(evt)

  assert.equal(env.androidStatus().attached,true)
  assert.equal(env.androidStatus().stringMode,true)
  assert.equal(JSON.parse(sent[0]).type,'prefs')
  assert.equal(JSON.parse(sent[0]).userInitiated,undefined)

  // Unlock AudioContext via pointerdown -> gainNodes: [0]=master, [1]=music, [2]=ambience, [3]=actions
  win.dispatchEvent(new Event('pointerdown'))
  assert.equal(gainNodes.length,4)

  // Malformed and oversized messages are safely ignored.
  portListener({data:'{not json'})
  portListener({data:'x'.repeat(5000)})
  assert.equal(env.muted(),false)

  // hello with handlesSfx skips duplicate Web Audio oscillators and forwards cue + haptic.
  portListener({data:JSON.stringify({type:'hello',handlesSfx:true,handlesMusic:false})})
  assert.equal(env.androidStatus().handlesSfx,true)
  env.sound('goal',0.8)
  assert.equal(oscillators.length,0)
  const sentMsgs=sent.map(s=>JSON.parse(s))
  assert.ok(sentMsgs.some(m=>m.type==='cue'&&m.name==='goal'))
  assert.ok(sentMsgs.some(m=>m.type==='haptic'&&m.style==='medium'))

  // Android setPrefs updates gains, mutes SFX while keeping music, clamps NaN/out-of-range.
  portListener({data:JSON.stringify({type:'setPrefs',prefs:{sfx:false,music:true,sfxVolume:2,musicVolume:0.5,haptics:false}})})
  assert.equal(env.androidStatus().sfx,false)
  assert.equal(env.androidStatus().music,true)
  assert.equal(env.androidStatus().sfxVolume,1)
  assert.equal(env.androidStatus().musicVolume,0.5)
  assert.equal(env.androidStatus().haptics,false)
  assert.equal(gainNodes[1].gain.value,env.prefs.music*0.5)
  assert.equal(gainNodes[3].gain.value,0)
  assert.equal(env.muted(),false)

  // Local sound() is suppressed while SFX is muted by Android; local mute() syncs userInitiated: true back to Android.
  env.sound('kick')
  const prevSentLen=sent.length
  env.mute()
  assert.equal(env.muted(),true)
  assert.equal(JSON.parse(sent[prevSentLen]).type,'prefs')
  assert.equal(JSON.parse(sent[prevSentLen]).userInitiated,true)
  env.mute()
  assert.equal(env.muted(),false)

  // Android mute message silences master gain.
  portListener({data:JSON.stringify({type:'mute'})})
  assert.equal(env.muted(),true)
  assert.equal(gainNodes[0].gain.value,0)

  // Clean detach restores un-scaled local channel gains and removes message listener.
  env.detachAndroidPort()
  assert.equal(env.androidStatus().attached,false)
  assert.equal(portListener,null)
  assert.equal(gainNodes[1].gain.value,env.prefs.music)
  env.dispose()
})

test('regression: Android adapter preserves channel mute/reducedMotion, rejects null/empty volumes, guards malformed/huge messages, clears onmessage, and skips muted/handled oscillators',t=>{
  // The sky follows the real clock. Stay between thunderclaps, which add their own sound.
  t.mock.method(Date,'now',()=>38000*46_000_000+20_000)
  const oscillators=[]
  const gainNodes=[]
  for(const key of ['window','AudioContext','__idAudioPort','__idAudioPortStringMode']){
    const old=Object.getOwnPropertyDescriptor(globalThis,key)
    t.after(()=>{if(old)Object.defineProperty(globalThis,key,old);else delete globalThis[key]})
  }
  const win=new EventTarget()
  globalThis.window=win
  const mkParam=v=>({value:v,setValueAtTime(x){this.value=x},exponentialRampToValueAtTime(){},setTargetAtTime(x){this.value=x}})
  globalThis.AudioContext=class{
    state='running'
    currentTime=0
    createGain(){const g={gain:mkParam(1),connect(){}};gainNodes.push(g);return g}
    createOscillator(){return {frequency:mkParam(440),connect(){},start(){oscillators.push(this.type)},stop(){}}}
  }

  // onWindowMessage must ignore >4096-char strings.
  const env=atmosphere({player:{x:2480,y:770},objects:[],read:(k,d)=>d,local:(k,d)=>d,save(){}})
  const ignoredPort={postMessage(){throw new Error('should not attach')},addEventListener(){},start(){}}
  const hugeEvt=new Event('message')
  hugeEvt.data=JSON.stringify({channel:'id.audio/v1',pad:'x'.repeat(4200)})
  hugeEvt.ports=[ignoredPort]
  win.dispatchEvent(hugeEvt)
  assert.equal(env.androidStatus().attached,false)

  // Attach object-mode onmessage-only port.
  const sent=[]
  const omPort={postMessage(m){sent.push(m)},onmessage:null}
  env.attachAndroidPort(omPort,{stringMode:false})
  assert.equal(env.androidStatus().stringMode,false)
  assert.equal(typeof omPort.onmessage,'function')

  // Malformed string must NOT flip stringMode.
  omPort.onmessage({data:'{not json'})
  assert.equal(env.androidStatus().stringMode,false)

  // Unlock AudioContext.
  win.dispatchEvent(new Event('pointerdown'))

  // setPrefs with null / empty-string volumes preserves prior values.
  omPort.onmessage({data:{type:'setPrefs',prefs:{sfx:false,music:true,sfxVolume:0.72,musicVolume:0.42,reducedMotion:true}}})
  omPort.onmessage({data:{type:'setPrefs',prefs:{sfxVolume:null,musicVolume:''}}})
  assert.equal(env.androidStatus().sfxVolume,0.72)
  assert.equal(env.androidStatus().musicVolume,0.42)
  assert.equal(env.androidStatus().sfx,false)
  assert.equal(env.androidStatus().music,true)
  assert.equal(env.androidStatus().reducedMotion,true)

  // Local mute() double-toggle preserves Android sfx:false and reducedMotion:true.
  env.mute()
  assert.equal(env.muted(),true)
  env.mute()
  assert.equal(env.muted(),false)
  assert.equal(env.androidStatus().sfx,false)
  assert.equal(env.androidStatus().music,true)
  const lastPrefs=sent.filter(m=>m.type==='prefs').at(-1)
  assert.equal(lastPrefs.type,'prefs')
  assert.equal(lastPrefs.prefs.sfx,false)
  assert.equal(lastPrefs.prefs.music,true)
  assert.equal(lastPrefs.prefs.reducedMotion,true)

  // handlesSfx=true with android.sfx=false must allocate 0 wasted oscillators.
  omPort.onmessage({data:{type:'hello',handlesSfx:true,handlesMusic:true}})
  oscillators.length=0
  env.sound('goal',1)
  assert.equal(oscillators.length,0)

  // handlesMusic=true suppresses music-bus oscillators in play() (den source at player x/y).
  env.step(1/60)
  assert.equal(oscillators.length,0)

  // Detach clears onmessage and prevents post-detach mutation.
  env.detachAndroidPort()
  assert.equal(omPort.onmessage,null)
  assert.equal(env.androidStatus().attached,false)
  env.dispose()
})

test('regression (r3): savedAndroidMute syncs setPrefs while muted, detach resets haptics/captions, stringMode checks type, and clampUnit rejects arrays',t=>{
  for(const key of ['window','AudioContext']){
    const old=Object.getOwnPropertyDescriptor(globalThis,key)
    t.after(()=>{if(old)Object.defineProperty(globalThis,key,old);else delete globalThis[key]})
  }
  globalThis.window=new EventTarget()
  const mkParam=v=>({value:v,setValueAtTime(x){this.value=x},exponentialRampToValueAtTime(){},setTargetAtTime(x){this.value=x}})
  globalThis.AudioContext=class{
    state='running'
    currentTime=0
    createGain(){return {gain:mkParam(1),connect(){}}}
    createOscillator(){return {frequency:mkParam(440),connect(){},start(){},stop(){}}}
  }

  const sent1=[]
  const port1={postMessage(m){sent1.push(m)},onmessage:null}
  const env=atmosphere({player:{x:2480,y:770},objects:[],read:(k,d)=>d,local:(k,d)=>d,save(){}})
  env.attachAndroidPort(port1,{stringMode:false})

  // Arrays and objects without string type must NOT flip stringMode.
  for(const payload of ['[]',JSON.stringify([{type:'hello'}]),'{}',JSON.stringify({foo:1})]){
    port1.onmessage({data:payload})
    assert.equal(env.androidStatus().stringMode,false,`payload ${payload} must not flip stringMode`)
  }

  // Valid protocol JSON message flips stringMode.
  port1.onmessage({data:JSON.stringify({type:'hello',handlesSfx:false,handlesMusic:false})})
  assert.equal(env.androidStatus().stringMode,true)

  // clampUnit must reject arrays ([] -> 0, [0.4] -> 0.4).
  port1.onmessage({data:{type:'setPrefs',prefs:{sfxVolume:0.72,musicVolume:0.42}}})
  port1.onmessage({data:{type:'setPrefs',prefs:{sfxVolume:[],musicVolume:[0.4]}}})
  assert.equal(env.androidStatus().sfxVolume,0.72)
  assert.equal(env.androidStatus().musicVolume,0.42)

  // savedAndroidMute must reflect Android setPrefs({sfx:false,music:false}) sent while locally muted.
  port1.onmessage({data:{type:'setPrefs',prefs:{sfx:false,music:true,haptics:false,captions:true,reducedMotion:true}}})
  env.mute()
  assert.equal(env.muted(),true)
  port1.onmessage({data:{type:'setPrefs',prefs:{sfx:false,music:false}}})
  env.mute()
  assert.equal(env.androidStatus().sfx,false)
  assert.equal(env.androidStatus().music,false)

  // Detach resets haptics, captions, and reducedMotion so the next port receives defaults.
  env.detachAndroidPort()
  assert.equal(env.androidStatus().haptics,true)
  assert.equal(env.androidStatus().captions,false)
  assert.equal(env.androidStatus().reducedMotion,false)

  const sent2=[]
  const port2={postMessage(m){sent2.push(m)},onmessage:null}
  env.attachAndroidPort(port2,{stringMode:false})
  assert.equal(sent2[0].type,'prefs')
  assert.equal(sent2[0].prefs.haptics,true)
  assert.equal(sent2[0].prefs.captions,false)
  assert.equal(sent2[0].prefs.reducedMotion,false)

  env.detachAndroidPort()
  env.dispose()
})


test('Alarm, steady-state dim-out, adminFlags, and hideBackroom oracle',()=>{
  const state=new Map([['arcade',false],['arcadeAlarm',false],['den',true]])
  const confirmed=new Map([['arcade',false],['den',true]])
  const player={x:-304,y:1880}
  const occupants=[{id:'occ',x:-700,y:1000}]
  const h=floor({catalog:[],read:(k,f)=>state.has(k)?state.get(k):f})
  const reloaded=[]
  const api={
    player,objects:h.objects,room:h.room,palette:{},
    people:()=>occupants,
    online:()=>false,
    read:(k,f)=>state.has(k)?state.get(k):f,
    confirmed:(k,f)=>confirmed.has(k)?confirmed.get(k):f,
    write:(k,v)=>{state.set(k,v);return true},
    local:(_k,f)=>f,save:()=>{},
    say:()=>{},
    onRoomEmptyReload:r=>reloaded.push(r),
  }
  const atmo=atmosphere(api)
  // Step 1: already-locked empty Den dims smoothly to 0 even with no triggerAlarm call.
  for(let i=0;i<20;i++) atmo.step(0.1)
  assert.equal(atmo.roomLightLevel('Den'),0,'locked empty Den must dim out to 0')
  assert.ok(reloaded.includes('Den'))
  // Unlocking Den restores lights to 1.
  state.set('den',false)
  for(let i=0;i<15;i++) atmo.step(0.1)
  assert.equal(atmo.roomLightLevel('Den'),1)

  // Step 2: offline alarm closes Arcade even though api.confirmed('arcade') stays false.
  const shutterBtn=h.objects.find(o=>o.kind==='button'&&o.key==='arcade')
  atmo.act(shutterBtn)
  assert.equal(atmo.alarmState().active,true)
  assert.match(atmo.alarmState().banner,/Arcade closing/)
  atmo.step(0.1)
  assert.equal(atmo.alarmState().active,true,'warning stays active while user is inside')
  // Occupant leaves Arcade -> offline auto-close fires immediately and clears alarm.
  occupants.length=0
  atmo.step(0.1)
  assert.equal(state.get('arcade'),true,'offline Arcade shutter must close when room empties')
  assert.equal(atmo.alarmState().active,false)
  for(let i=0;i<20;i++) atmo.step(0.1)
  assert.equal(atmo.roomLightLevel('Arcade'),0)

  // Step 3: adminFlags overrides weather/time and hotel lighting.
  state.set('adminFlags',{timeOverride:'night',weatherOverride:'storm',lightsOff:{hotel:'off',arcade:'on'}})
  for(let i=0;i<20;i++) atmo.step(0.1)
  assert.equal(atmo.weather().night,true)
  assert.equal(atmo.weather().storm,true)
  assert.equal(atmo.roomLightLevel('Reception'),0)
  assert.equal(atmo.roomLightLevel('Arcade'),1)

  // Step 4: effects() with hideBackroom skips Backroom pool glows and uses evenodd clip.
  const clips=[],poolGrads=[]
  const ctx=new Proxy({
    fillStyle:'',globalCompositeOperation:'source-over',globalAlpha:1,
    clip(rule){clips.push(rule)},
    createRadialGradient(x,y){poolGrads.push([x,y]);return {addColorStop(){}}},
  },{get:(o,k)=>o[k]??(()=>{})})
  atmo.setHideBackroom(true)
  atmo.effects(ctx,538,1200,1200,900)
  assert.ok(clips.includes('evenodd'),'hideBackroom must clip out Backroom with evenodd')
  assert.ok(!poolGrads.some(([x,y])=>x===538&&y===1170),'Backroom pool lamp must not glow through shroud')
})

test('Alarm clear, shrouded Backroom ball culling, and hotel blackout blending oracle',()=>{
  const state=new Map([['arcade',false],['arcadeAlarm',true]])
  const occupants=[{id:'p1',x:-764,y:1200}]
  const atmo=atmosphere({
    player:occupants[0],
    people:()=>occupants,
    online:()=>true,
    objects:[
      {kind:'shutter',key:'arcade',x:-764,y:1840,w:832,h:20,solid:false},
      {kind:'button',key:'arcade',x:-304,y:1880,w:32,h:24},
    ],
    room:(x,y)=>x>=-1460&&x<-72&&y>=220&&y<1840?'Arcade':'Atrium',
    read:(k,d)=>k==='ball0'?{x:400,y:1200,z:0,vx:0,vy:0,vz:0,t:0}:(state.has(k)?state.get(k):d),
    confirmed:(k,d)=>state.has(k)?state.get(k):d,
    write:(k,v)=>state.set(k,v),
    local:(_k,d)=>d,
  })
  atmo.step(0.1)
  assert.equal(atmo.alarmState().active,true)
  // Server clears arcadeAlarm back to false -> client clears local alarm cleanly.
  state.set('arcadeAlarm',false)
  atmo.step(0.1)
  assert.equal(atmo.alarmState().active,false)

  // Shrouded Backroom hides soccer balls inside (-72..840, 220..1840).
  let ballDraws=0
  const drawCtx=new Proxy({
    fillRect(){ballDraws++},
    createRadialGradient(){return {addColorStop(){}}},
  },{get:(o,k)=>o[k]??(()=>{})})
  atmo.setHideBackroom(true)
  atmo.draw(drawCtx,400,1200,800,600)
  assert.equal(ballDraws,0,'soccer ball inside shrouded Backroom must not render')

  // Hotel blackout blends smoothly and honors explicit arcade='on' override.
  occupants[0].x=-550; occupants[0].y=2240
  occupants.length=0
  state.set('arcade',true)
  for(let i=0;i<20;i++) atmo.step(0.1)
  assert.equal(atmo.roomLightLevel('Arcade'),0)
  state.set('adminFlags',{lightsOff:{hotel:'off',arcade:'on'}})
  atmo.step(0.1)
  const fills=[]
  const fxCtx=new Proxy({
    fillStyle:'',globalCompositeOperation:'source-over',globalAlpha:1,
    fillRect(x,y,w,h){fills.push({x,y,w,h,style:this.fillStyle})},
    createRadialGradient(){return {addColorStop(){}}},
  },{get:(o,k)=>o[k]??(()=>{})})
  atmo.effects(fxCtx,0,1600,2400,2000)
  assert.ok(fills.some(f=>typeof f.style==='string'&&f.style.startsWith('rgba(0,0,0,')),'hotel blackout draws dimming overlay')
})

test('regression: manual gate toggle and offline triggerAlarm clear synced so subsequent offline alarm survives step()',()=>{
  const state=new Map([['arcade',false],['arcadeAlarm',false]])
  let isOnline=true
  const occupants=[{id:'occ',x:-764,y:1200}]
  const arcadeBtn={kind:'button',key:'arcade',x:-304,y:1880,w:32,h:24}
  const atmo=atmosphere({
    player:{x:-304,y:1880},
    people:()=>occupants,
    online:()=>isOnline,
    objects:[
      {kind:'shutter',key:'arcade',x:-764,y:1840,w:832,h:20,solid:false},
      arcadeBtn,
    ],
    room:(x,y)=>x>=-1460&&x<-72&&y>=220&&y<1840?'Arcade':'Atrium',
    read:(k,d)=>state.has(k)?state.get(k):d,
    confirmed:(k,d)=>state.has(k)?state.get(k):d,
    write:(k,v)=>{state.set(k,v);return true},
    local:(_k,d)=>d,
    say:()=>{},
  })

  // 1. Trigger online alarm while Arcade is occupied (sets st.synced = true).
  atmo.act(arcadeBtn)
  assert.equal(atmo.alarmState().arcade.active,true)

  // 2. Room empties and alarm cleared via manual gate toggle (close then re-open).
  occupants.length=0
  state.set('arcadeAlarm',false)
  atmo.act(arcadeBtn)
  assert.equal(state.get('arcade'),true)
  assert.equal(atmo.alarmState().arcade.active,false)
  atmo.act(arcadeBtn)
  assert.equal(state.get('arcade'),false)
  assert.equal(atmo.alarmState().arcade.active,false)

  // 3. Go offline, re-occupy Arcade, call triggerAlarm('arcade'), then step(0.1).
  isOnline=false
  occupants.push({id:'occ2',x:-764,y:1200})
  assert.equal(atmo.triggerAlarm('arcade'),true)
  assert.equal(atmo.alarmState().arcade.active,true)
  atmo.step(0.1)
  assert.equal(atmo.alarmState().arcade.active,true,'stale synced=true from earlier online alarm must not cancel offline alarm on step()')
})

test('cabinet ambience ducking oracle • ducks unmuted atmosphere on open, restores on close, preserves user mute, and stays idempotent',()=>{
  let isMuted=false
  let muteCalls=0
  const fakeAtmo={
    muted:()=>isMuted,
    mute(){
      muteCalls+=1
      isMuted=!isMuted
    },
  }
  const events=[]
  const onEvent=(ev)=>events.push(ev.detail)
  globalThis.addEventListener?.('id-super-cabinet-audio',onEvent)
  try{
    // 1. Unmuted user: opening cabinet ducks (mutes) ambience; closing restores it.
    const ducker=createCabinetAmbienceDucker({atmo:fakeAtmo},null,{id:'nes'})
    assert.equal(ducker.isDucked(),false)
    assert.equal(ducker.duck(),true)
    assert.equal(ducker.isDucked(),true)
    assert.equal(isMuted,true)
    assert.equal(muteCalls,1)
    // Repeated duck() is a no-op (never double-toggles mute).
    assert.equal(ducker.duck(),false)
    assert.equal(isMuted,true)
    assert.equal(muteCalls,1)
    // Restore unmutes once; repeated restore() is a no-op.
    assert.equal(ducker.restore(),true)
    assert.equal(ducker.isDucked(),false)
    assert.equal(isMuted,false)
    assert.equal(muteCalls,2)
    assert.equal(ducker.restore(),false)
    assert.equal(isMuted,false)
    assert.equal(muteCalls,2)

    // 2. Already-muted user: opening & closing cabinet must NEVER unmute user's preference.
    isMuted=true
    muteCalls=0
    const mutedDucker=createCabinetAmbienceDucker({atmo:fakeAtmo},null,{id:'gb'})
    assert.equal(mutedDucker.duck(),true)
    assert.equal(isMuted,true)
    assert.equal(muteCalls,0)
    assert.equal(mutedDucker.restore(),true)
    assert.equal(isMuted,true)
    assert.equal(muteCalls,0)

    // 3. Direct duckAmbience(bool) host hook takes precedence when provided.
    const calls=[]
    const directDucker=createCabinetAmbienceDucker({duckAmbience:(v)=>calls.push(v)},null,{id:'snes'})
    assert.equal(directDucker.duck(),true)
    assert.equal(directDucker.restore(),true)
    assert.equal(directDucker.restore(),false)
    assert.deepEqual(calls,[true,false])
  }finally{
    globalThis.removeEventListener?.('id-super-cabinet-audio',onEvent)
  }
})

test('atmosphere setDucked oracle • real atmosphere(api) ducks gain without persisting muted, ref-counts nested duckers, and preserves explicit user mute',t=>{
  const saved=new Map()
  const gainNodes=[]
  const oscillators=[]
  for(const key of ['window','AudioContext']){
    const old=Object.getOwnPropertyDescriptor(globalThis,key)
    t.after(()=>{if(old)Object.defineProperty(globalThis,key,old);else delete globalThis[key]})
  }
  const win=new EventTarget()
  globalThis.window=win
  const mkParam=v=>{
    const p={value:v,targets:[],setValueAtTime(x){p.value=x},exponentialRampToValueAtTime(){},setTargetAtTime(x){p.value=x;p.targets.push(x)}}
    return p
  }
  globalThis.AudioContext=class{
    state='running'
    currentTime=0
    createGain(){const g={gain:mkParam(1),connect(){}};gainNodes.push(g);return g}
    createOscillator(){return {frequency:mkParam(440),connect(){},start(){oscillators.push(this.type)},stop(){}}}
  }

  const env=atmosphere({
    player:{x:0,y:0},objects:[],read:(_k,d)=>d,local:(_k,d)=>d,save:(k,v)=>saved.set(k,v),
  })
  t.after(()=>env.dispose())

  // Unlock AudioContext via pointerdown -> gainNodes[0] is master gain (0.6).
  win.dispatchEvent(new Event('pointerdown'))
  assert.equal(gainNodes.length,4)
  assert.equal(gainNodes[0].gain.value,0.6)
  assert.equal(env.ducked(),false)
  assert.equal(env.muted(),false)

  // Production api shape from super/main.mjs.
  const prodApi={duckAmbience:ducked=>env.setDucked(Boolean(ducked))}

  // 1. Nested/overlapping duckers ref-count cleanly without calling api.save('muted', ...).
  const d1=createCabinetAmbienceDucker(prodApi,null,{id:'nes'})
  const d2=createCabinetAmbienceDucker(prodApi,null,{id:'snes'})
  assert.equal(d1.duck(),true)
  assert.equal(env.ducked(),true)
  assert.equal(env.muted(),false)
  assert.equal(gainNodes[0].gain.value,0)
  assert.equal(saved.has('muted'),false,'ducking must not persist muted to storage')
  // Voices are suppressed while ducked.
  env.sound('click',1)
  assert.equal(oscillators.length,0)

  assert.equal(d2.duck(),true)
  assert.equal(env.ducked(),true)
  assert.equal(gainNodes[0].gain.value,0)

  // Closing d1 while d2 is still open keeps ambience ducked.
  assert.equal(d1.restore(),true)
  assert.equal(env.ducked(),true)
  assert.equal(gainNodes[0].gain.value,0)

  // Closing d2 restores master gain cleanly without touching persisted muted state.
  assert.equal(d2.restore(),true)
  assert.equal(env.ducked(),false)
  assert.equal(gainNodes[0].gain.value,0.6)
  assert.equal(saved.has('muted'),false)

  // Extra setDucked(false) clamps at 0 so the next setDucked(true) still ducks immediately.
  assert.equal(env.setDucked(false),false)
  assert.equal(env.setDucked(true),true)
  assert.equal(gainNodes[0].gain.value,0)
  assert.equal(env.setDucked(false),false)
  assert.equal(gainNodes[0].gain.value,0.6)

  // 2. Explicit user mute while ducked is preserved after cabinet closes.
  const d3=createCabinetAmbienceDucker(prodApi,null,{id:'gb'})
  assert.equal(d3.duck(),true)
  assert.equal(gainNodes[0].gain.value,0)
  env.mute()
  assert.equal(env.muted(),true)
  assert.equal(saved.get('muted'),true)
  assert.equal(gainNodes[0].gain.value,0)
  assert.equal(d3.restore(),true)
  assert.equal(env.ducked(),false)
  assert.equal(env.muted(),true)
  assert.equal(gainNodes[0].gain.value,0,'closing cabinet must not unmute an explicit user mute')

  // 3. Explicit user unmute while ducked stays silent until cabinet closes, then restores gain.
  const d4=createCabinetAmbienceDucker(prodApi,null,{id:'gba'})
  assert.equal(d4.duck(),true)
  assert.equal(gainNodes[0].gain.value,0)
  env.mute()
  assert.equal(env.muted(),false)
  assert.equal(saved.get('muted'),false)
  assert.equal(gainNodes[0].gain.value,0,'must stay ducked while cabinet remains open')
  assert.equal(d4.restore(),true)
  assert.equal(env.ducked(),false)
  assert.equal(gainNodes[0].gain.value,0.6)
})

test('super/main.mjs production ducking wiring oracle • api exposes duckAmbience forwarding to atmo.setDucked',()=>{
  const src=readFileSync(new URL('./main.mjs',import.meta.url),'utf8')
  assert.match(src,/duckAmbience\s*:\s*ducked\s*=>\s*atmo\?\.\s*setDucked\?\.\(\s*Boolean\(\s*ducked\s*\)\s*\)/)
  const cabinetCalls=src.match(/cabinetView\(\s*api\s*,\s*dialog\s*,/g)||[]
  assert.ok(cabinetCalls.length>=2,'both cabinetView call sites must pass api')
})




