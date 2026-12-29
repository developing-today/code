import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import {courtExplanation,advance,claim,decode,hoop,idle,over,passTurn,rallyGame,release,replayRally,serve,snapshot} from './rally.mjs'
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

import {rally} from './rally.mjs'

function rng(seed) {
  let a=seed>>>0
  return ()=>{
    a=(a+0x6d2b79f5)>>>0
    let t=Math.imul(a^a>>>15,1|a)
    t=(t+Math.imul(t^t>>>7,61|t))^t
    return ((t^t>>>14)>>>0)/4294967296
  }
}

test('ORA-RALLY-HANDOFF • passTurn wakes immediately on api.watch (<10ms), calls unsub once with zero leaks, and falls back to 10ms delay',()=>{
  const lease=claim(idle(),'player',100)
  let writable=false,room=lease,unsubs=0,watchCb=null,delays=[]
  const sent=[]
  const host={
    player:{id:'player'},online:()=>true,read:()=>room,writable:()=>writable,
    write:(k,v)=>sent.push([k,v]),
    watch:(k,fn)=>{assert.equal(k,'rally');watchCb=fn;return ()=>{unsubs++;watchCb=null}}
  }
  passTurn(host,lease,12,()=>105,(fn,ms)=>delays.push([fn,ms]))
  assert.equal(sent.length,0)
  assert.equal(delays.length,1)
  assert.equal(delays[0][1],10,'fallback delay lowered from 100ms to 10ms')
  assert.equal(unsubs,0)
  // Immediate wake via watch before fallback timer runs!
  writable=true
  watchCb()
  assert.deepEqual(sent,[['rally',release(lease,'player',105,12)]])
  assert.equal(unsubs,1,'unsubscribe must run explicitly even without onClose')
  assert.equal(watchCb,null)
  // Lease expiry unsubscribes cleanly without writing.
  writable=false;delays=[]
  passTurn(host,lease,7,()=>lease.until+1,(fn,ms)=>delays.push([fn,ms]))
  assert.equal(sent.length,1)
  assert.equal(delays.length,0)
  // Expired while waiting on watch.
  let clock=105
  passTurn(host,lease,7,()=>clock,(fn,ms)=>delays.push([fn,ms]))
  assert.equal(unsubs,1)
  clock=lease.until
  watchCb()
  assert.equal(unsubs,2)
  assert.equal(sent.length,1)
})

test('ORA-RALLY-MBT • 200 seeded shared-turn operations preserve single owner, monotonic scores and valid snapshots',()=>{
  const rand=rng(0x2a117001)
  const actors=['p1','p2','p3']
  let room=idle(),clock=1000
  for(let i=0;i<200;i++){
    clock+=Math.floor(rand()*20000)
    const id=actors[Math.floor(rand()*actors.length)]
    const op=rand()
    if(op<0.4){
      const next=claim(room,id,clock)
      if(next){
        assert.ok(!room.turn||room.until<=clock,'no lease theft')
        assert.equal(next.turn,id)
        if(room.round===6) assert.equal(next.round,0)
        room=next
      } else {
        assert.ok(room.turn&&room.until>clock)
      }
    } else {
      const pts=Math.floor(rand()*20)
      const prevSum=room.a+room.b
      const next=release(room,id,clock,pts)
      if(next){
        assert.equal(id,room.turn)
        assert.ok(clock<room.until)
        assert.ok(next.a+next.b===prevSum+pts&&next.a+next.b>=prevSum)
        assert.ok(next.round>=0&&next.round<=6)
        assert.equal(next.turn,'')
        room=next
      }
    }
    const s=serve(i)
    const snap=snapshot(s,i%2===0)
    const decoded=decode(snap)
    assert.ok(decoded)
    assert.equal(decoded.seed,s.seed)
  }
})

test('ORA-RALLY-POINTER • real practice run exercises throwing setPointerCapture, activePointer steering, outside release, buttons===0, idle/offline RAF pause, replay-close repaint and throwing unsub (F6)',t=>{
  // F6a: Throwing unsub() inside cleanup() must NOT drop api.write('rally', next).
  const lease=claim(idle(),'player',100)
  let writable=false,watchCb=null
  const sent=[]
  passTurn({
    player:{id:'player'},online:()=>true,read:()=>lease,writable:()=>writable,
    write:(k,v)=>sent.push([k,v]),
    watch:(k,fn)=>{watchCb=fn;return ()=>{throw Error('unsub boom 2')}}
  },lease,15,()=>105,()=>{})
  writable=true
  assert.doesNotThrow(()=>watchCb())
  assert.deepEqual(sent,[['rally',release(lease,'player',105,15)]],'api.write must still run if unsub throws')

  // F6b: Synchronous watch callback + throwing returned unsub() must NOT throw out of passTurn().
  writable=false
  const sentSync=[]
  assert.doesNotThrow(()=>passTurn({
    player:{id:'player'},online:()=>true,read:()=>lease,writable:()=>writable,
    write:(k,v)=>sentSync.push([k,v]),
    watch:(k,fn)=>{writable=true;fn();return ()=>{throw Error('unsub boom')}}
  },lease,11,()=>106,()=>{}))
  assert.deepEqual(sentSync,[['rally',release(lease,'player',106,11)]])

  // DOM harness for viewer idle RAF pause, practice pointer capture/tracking, offline active pause and replay-close repaint.
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const winListeners=new Map()
  const addWin=(ev,fn)=>{if(!winListeners.has(ev))winListeners.set(ev,new Set());winListeners.get(ev).add(fn)}
  const rmWin=(ev,fn)=>{winListeners.get(ev)?.delete(fn)}
  const fireWin=(ev,e)=>{for(const fn of [...(winListeners.get(ev)||[])])fn(e)}
  let captureCalls=[],rafCalls=0,rafQueue=[],now=performance.now(),fillTexts=[]
  const makeEl=tag=>{
    return {tag,style:{},children:[],textContent:'',hidden:false,disabled:false,value:'0',checked:false,
      parentElement:{hidden:false},className:'',
      append(...a){this.children.push(...a)},appendChild(a){this.children.push(a);return a},
      replaceChildren(){this.children=[]},setAttribute(){},focus(){},
      getBoundingClientRect:()=>({left:0,top:0,width:480,height:360}),
      setPointerCapture(id){captureCalls.push(id);throw Error('synthetic pointer')},
      getContext:()=>new Proxy({
        createLinearGradient:()=>({addColorStop(){}}),
        fillText:(str)=>fillTexts.push(String(str))
      },{get:(o,k)=>o[k]??(()=>{})})}
  }
  const makeHarness=()=>{
    const map={},root=makeEl('div')
    root.querySelector=s=>{
      if(!map[s]){
        const tag=s==='canvas'?'canvas':s==='output'?'output':s==='strong'?'strong':s==='ol'?'ol':s==='small'?'small':s==='details'?'details':'button'
        map[s]=makeEl(tag)
      }
      return map[s]
    }
    return {map,root}
  }
  let currentRoot=null
  Object.defineProperty(globalThis,'document',{value:{hidden:false,createElement:t=>t==='div'&&currentRoot?(t=currentRoot,currentRoot=null,t):makeEl(t),addEventListener(){},removeEventListener(){}},configurable:true})
  Object.defineProperty(globalThis,'window',{value:{addEventListener:addWin,removeEventListener:rmWin},configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:true}),configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:cb=>{rafCalls++;rafQueue.push(cb);return rafCalls},configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })

  const pumpRaf=(stepMs=20)=>{
    const cb=rafQueue.shift()
    if(cb){now=Math.max(now,performance.now())+stepMs;cb(now)}
  }

  // 1. Separate watch=true idle viewer schedules zero RAF.
  {
    const h=makeHarness();currentRoot=h.root
    let closeFn
    rally({
      player:{id:'p1',game:'',view:''},people:()=>[],online:()=>true,read:()=>idle(),
      local:(_,f)=>f,save(){},log(){},say(){},sound(){},write:()=>true,
      panel:()=>({appendChild(){}}),watch:()=>()=>{},onClose:fn=>{closeFn=fn}
    },true)
    assert.equal(rafCalls,0,'idle viewer schedules zero 60 Hz RAF ticks')
    closeFn?.()
  }

  // 2. Offline active lease schedules zero follow-up RAF.
  {
    rafCalls=0;rafQueue=[]
    const activeLease=claim(idle(),'other',Date.now())
    const h=makeHarness();currentRoot=h.root
    let closeFn,watchCb=null
    rally({
      player:{id:'p1',game:'',view:''},people:()=>[],online:()=>false,read:()=>activeLease,
      local:(_,f)=>f,save(){},log(){},say(){},sound(){},write:()=>true,
      panel:()=>({appendChild(){}}),watch:(_,fn)=>{watchCb=fn;return ()=>{}},onClose:fn=>{closeFn=fn}
    },true)
    assert.equal(rafCalls,0,'offline active lease must not spin 60 Hz RAF')
    assert.equal(typeof watchCb,'function')
    watchCb(activeLease)
    assert.equal(rafCalls,1,'watch callback wakes one render for active lease')
    pumpRaf(20)
    assert.equal(rafCalls,1,'offline active lease must not schedule follow-up RAF at rally.mjs:502')
    assert.equal(rafQueue.length,0)
    closeFn?.()
  }

  // 3. Real practice run: setPointerCapture MUST be called (and throw), activePointer steers paddle,
  // outside release/buttons===0 stops steering, and closing replay while !active() repaints summary.
  {
    rafCalls=0;rafQueue=[];captureCalls=[];fillTexts=[]
    const logs=[],h=makeHarness();currentRoot=h.root
    let closeFn
    rally({
      player:{id:'p1',game:'',view:''},people:()=>[],online:()=>true,read:()=>idle(),
      local:(_,f)=>f,save(){},log:(_,e)=>logs.push(e),say(){},sound(){},write:()=>true,
      panel:()=>({appendChild(){}}),watch:()=>()=>{},onClose:fn=>{closeFn=fn}
    },false)
    now=performance.now()
    h.map['[data-practice]'].onclick()
    const canvas=h.map.canvas
    assert.doesNotThrow(()=>canvas.onpointerdown({isPrimary:true,button:0,pointerId:7,clientX:240,clientY:200,buttons:1}))
    assert.deepEqual(captureCalls,[7],'setPointerCapture must actually be invoked during playing()')
    pumpRaf(20)
    assert.ok(logs.some(e=>e.action==='input'&&e.control==='pointer'&&e.power===240))
    canvas.onpointermove({isPrimary:true,pointerId:7,clientX:120,clientY:200,buttons:1})
    pumpRaf(20)
    assert.ok(logs.some(e=>e.action==='input'&&e.control==='pointer'&&e.power===120),'activePointer move must steer')
    // Non-active pointer ignored.
    canvas.onpointermove({isPrimary:true,pointerId:99,clientX:400,clientY:200,buttons:1})
    pumpRaf(20)
    assert.equal(logs.some(e=>e.action==='input'&&e.control==='pointer'&&e.power===400),false,'non-active pointer must be ignored')
    // Release outside canvas via window pointerup stops steering.
    fireWin('pointerup',{pointerId:7})
    canvas.onpointermove({isPrimary:true,pointerId:7,clientX:360,clientY:200,buttons:1})
    pumpRaf(20)
    assert.equal(logs.some(e=>e.action==='input'&&e.control==='pointer'&&e.power===360),false,'after outside pointerup steering must stop')
    // buttons===0 stops steering cleanly.
    canvas.onpointerdown({isPrimary:true,button:0,pointerId:8,clientX:200,clientY:200,buttons:1})
    assert.deepEqual(captureCalls,[7,8])
    canvas.onpointermove({isPrimary:true,pointerId:8,clientX:300,clientY:200,buttons:0})
    canvas.onpointermove({isPrimary:true,pointerId:8,clientX:420,clientY:200,buttons:1})
    pumpRaf(20)
    assert.equal(logs.some(e=>e.action==='input'&&e.control==='pointer'&&e.power===420),false,'buttons===0 must release activePointer')
    // Finish practice -> open replay -> close replay while !active() repaints summary immediately.
    h.map['[data-end]'].onclick()
    assert.equal(h.map['[data-replay]'].hidden,false)
    h.map['[data-replay]'].onclick() // open replay
    const rafBeforeClose=rafCalls
    fillTexts.length=0
    h.map['[data-replay]'].onclick() // close replay while !active()
    assert.equal(rafCalls,rafBeforeClose,'closing replay while idle must not start 60 Hz RAF')
    assert.ok(fillTexts.some(s=>/^Score \d+$/.test(s)),'closing replay while idle must repaint summary frame synchronously: '+JSON.stringify(fillTexts))
    closeFn?.()
    for(const set of winListeners.values()) assert.equal(set.size,0,'window pointer listeners cleaned up on close')
  }
})

test('Court explanation oracle • guest totals, sharing, paused and practice turns never imply a public rank',()=>{
  const valid={team:'Rose',signed:true,shared:true}
  assert.match(courtExplanation({...valid,signed:false}),/Guest turn/)
  assert.match(courtExplanation({...valid,shared:false}),/Sharing was off/)
  assert.match(courtExplanation({...valid,team:''}),/Practice/)
  assert.match(courtExplanation({...valid,paused:true}),/Paused/)
  assert.match(courtExplanation({...valid,offline:true}),/Disconnected/)
  assert.match(courtExplanation(valid),/server checks/)
})

test('F20 Rally steer pad oracle • .r-pad buttons steer with valid direction -1/0/1 and stay hidden when idle',()=>{
  const src=readFileSync(new URL('./rally.mjs',import.meta.url),'utf8')
  assert.match(src,/class="r-pad" hidden/)
  assert.match(src,/data-steer-left/)
  assert.match(src,/data-steer-right/)
  assert.match(src,/data-steer-stick/)
  assert.match(src,/createVirtualStick/)
  assert.match(src,/steerStick\?\.destroy\(\)/)
  assert.equal(rallyGame.validInput({direction:-1}),true)
  assert.equal(rallyGame.validInput({direction:0}),true)
  assert.equal(rallyGame.validInput({direction:1}),true)
  assert.equal(rallyGame.validInput({direction:0.5}),false)
})

test('F20 Rally steer buttons release on off-button window pointerup after capture failure and leak zero listeners on close',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const winListeners=new Map()
  const addWin=(ev,fn)=>{if(!winListeners.has(ev))winListeners.set(ev,new Set());winListeners.get(ev).add(fn)}
  const rmWin=(ev,fn)=>{winListeners.get(ev)?.delete(fn)}
  const fireWin=(ev,e)=>{for(const fn of [...(winListeners.get(ev)||[])])fn(e)}
  let rafQueue=[],now=performance.now()
  const makeEl=tag=>({
    tag,style:{},children:[],textContent:'',hidden:false,disabled:false,value:'0',checked:false,
    parentElement:{hidden:false},className:'',
    append(...a){this.children.push(...a)},appendChild(a){this.children.push(a);return a},
    replaceChildren(){this.children=[]},setAttribute(){},focus(){},
    getBoundingClientRect:()=>({left:0,top:0,width:480,height:360}),
    setPointerCapture(){throw Error('synthetic capture fail')},
    getContext:()=>new Proxy({createLinearGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
  })
  const map={},root=makeEl('div')
  root.querySelector=s=>{
    if(!map[s]) map[s]=makeEl(s==='canvas'?'canvas':'button')
    return map[s]
  }
  let currentRoot=root
  Object.defineProperty(globalThis,'document',{value:{hidden:false,createElement:t=>t==='div'&&currentRoot?(t=currentRoot,currentRoot=null,t):makeEl(t),addEventListener(){},removeEventListener(){}},configurable:true})
  Object.defineProperty(globalThis,'window',{value:{addEventListener:addWin,removeEventListener:rmWin},configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:true}),configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:cb=>{rafQueue.push(cb);return rafQueue.length},configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })
  const logs=[]
  let closeFn=null
  rally({
    player:{id:'p1',game:'',view:''},people:()=>[],online:()=>true,read:()=>idle(),
    local:(_,f)=>f,save(){},log:(_,e)=>logs.push(e),say(){},sound(){},write:()=>true,
    panel:()=>({appendChild(){}}),watch:()=>()=>{},onClose:fn=>{closeFn=fn}
  },false)
  const pumpRaf=(stepMs=20)=>{const cb=rafQueue.shift();if(cb){now=Math.max(now,performance.now())+stepMs;cb(now)}}

  map['[data-practice]'].onclick()
  const leftBtn=map['[data-steer-left]']
  const rightBtn=map['[data-steer-right]']

  // Press left with throwing setPointerCapture -> steers -1 and attaches window fallback
  leftBtn.onpointerdown({button:0,pointerId:11,preventDefault(){}})
  assert.equal(winListeners.get('pointerup')?.size,1,'window pointerup fallback attached')
  pumpRaf(20)
  assert.equal(logs.filter(e=>e.action==='input').at(-1)?.angle,-1,'steerLeft steers -1')

  // Off-button window pointerup releases steer button cleanly
  fireWin('pointerup',{pointerId:11})
  assert.equal(winListeners.get('pointerup')?.size,0,'window pointerup fallback removed on release')
  pumpRaf(20)
  assert.equal(logs.filter(e=>e.action==='input').at(-1)?.angle,0,'off-button release returns steer to 0')

  // Closing mid-hold leaks zero window listeners
  rightBtn.onpointerdown({button:0,pointerId:12,preventDefault(){}})
  assert.equal(winListeners.get('pointerup')?.size,1)
  closeFn?.()
  for(const set of winListeners.values()) assert.equal(set.size,0,'zero window listeners leaked after close')
})

test('F20 Rally pause clears active steer buttons/keys, ignores steer pointerdown while paused/closed, and clears on pagehide',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const winListeners=new Map()
  const addWin=(ev,fn)=>{if(!winListeners.has(ev))winListeners.set(ev,new Set());winListeners.get(ev).add(fn)}
  const rmWin=(ev,fn)=>{winListeners.get(ev)?.delete(fn)}
  const fireWin=(ev,e)=>{for(const fn of [...(winListeners.get(ev)||[])])fn(e)}
  let rafQueue=[],now=performance.now()
  const makeEl=tag=>({
    tag,style:{},children:[],textContent:'',hidden:false,disabled:false,value:'0',checked:false,
    parentElement:{hidden:false},className:'',
    append(...a){this.children.push(...a)},appendChild(a){this.children.push(a);return a},
    replaceChildren(){this.children=[]},setAttribute(){},focus(){},
    getBoundingClientRect:()=>({left:0,top:0,width:480,height:360}),
    setPointerCapture(){throw Error('synthetic capture fail')},
    getContext:()=>new Proxy({createLinearGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
  })
  const map={},root=makeEl('div')
  root.querySelector=s=>{
    if(!map[s]) map[s]=makeEl(s==='canvas'?'canvas':'button')
    return map[s]
  }
  let currentRoot=root
  Object.defineProperty(globalThis,'document',{value:{hidden:false,createElement:t=>t==='div'&&currentRoot?(t=currentRoot,currentRoot=null,t):makeEl(t),addEventListener(){},removeEventListener(){}},configurable:true})
  Object.defineProperty(globalThis,'window',{value:{addEventListener:addWin,removeEventListener:rmWin},configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:true}),configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:cb=>{rafQueue.push(cb);return rafQueue.length},configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })

  const logs=[]
  let closeFn=null
  rally({
    player:{id:'p1',game:'',view:''},people:()=>[],online:()=>true,read:()=>idle(),
    local:(_,f)=>f,save(){},log:(_,e)=>logs.push(e),say(){},sound(){},write:()=>true,
    panel:()=>({appendChild(){}}),watch:()=>()=>{},onClose:fn=>{closeFn=fn}
  },false)
  const pumpRaf=(stepMs=20)=>{const cb=rafQueue.shift();if(cb){now=Math.max(now,performance.now())+stepMs;cb(now)}}

  assert.equal(winListeners.get('pagehide')?.size,1,'pagehide listener must be bound')

  map['[data-practice]'].onclick()
  const leftBtn=map['[data-steer-left]']
  const rightBtn=map['[data-steer-right]']
  const pauseBtn=map['[data-pause]']

  // 1. Hold steer button + keyboard key, then pause -> must clear steer buttons, keys, and window pointer listeners
  leftBtn.onpointerdown({button:0,pointerId:21,preventDefault(){}})
  fireWin('keydown',{type:'keydown',code:'ArrowLeft',target:map.canvas,preventDefault(){},stopPropagation(){}})
  assert.equal(winListeners.get('pointerup')?.size,1)
  pumpRaf(20)
  assert.equal(logs.filter(e=>e.action==='input').at(-1)?.angle,-1)

  pauseBtn.onclick()
  assert.equal(winListeners.get('pointerup')?.size,0,'pausing must detach steer button window pointerup fallback')
  assert.equal(winListeners.get('pointercancel')?.size,0,'pausing must detach steer button window pointercancel fallback')

  // 2. Pressing steer button while paused must be ignored (no listeners added, no steering on resume)
  rightBtn.onpointerdown({button:0,pointerId:22,preventDefault(){}})
  assert.equal(winListeners.get('pointerup')?.size,0,'steer button pointerdown while paused must be ignored')

  // Resume -> angle returns to 0 (no stuck left or paused right steering)
  pauseBtn.onclick()
  pumpRaf(20)
  assert.equal(logs.filter(e=>e.action==='input').at(-1)?.angle,0,'resuming after pause must have neutral angle 0')

  // 3. pagehide while holding steer button clears active steering and pauses cleanly
  rightBtn.onpointerdown({button:0,pointerId:23,preventDefault(){}})
  assert.equal(winListeners.get('pointerup')?.size,1)
  pumpRaf(20)
  assert.equal(logs.filter(e=>e.action==='input').at(-1)?.angle,1)

  fireWin('pagehide',{})
  assert.equal(winListeners.get('pointerup')?.size,0,'pagehide must clear active steer button fallback')
  assert.equal(logs.at(-1)?.action,'pause','pagehide must pause active rally run')

  // Resume and verify neutral angle after pagehide
  pauseBtn.onclick()
  pumpRaf(20)
  assert.equal(logs.filter(e=>e.action==='input').at(-1)?.angle,0,'resuming after pagehide must have neutral angle 0')

  // 4. After onClose, steer button pointerdown is ignored and pagehide is unbound
  closeFn?.()
  assert.equal(winListeners.get('pagehide')?.size,0,'onClose must unbind pagehide listener')
  leftBtn.onpointerdown({button:0,pointerId:24,preventDefault(){}})
  for(const set of winListeners.values()) assert.equal(set.size,0,'zero leaked listeners after close + stray pointerdown')
})

test('F20 Rally canvas/keyboard pause guards, finish()/start() activePointer cleanup, and real steerStick integration',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const makeTarget=()=>{
    const listeners=new Map()
    return {
      listeners,
      addEventListener(type,fn,opts){
        if(!listeners.has(type))listeners.set(type,new Set())
        const entry={fn}
        listeners.get(type).add(entry)
        if(opts?.signal){
          if(opts.signal.aborted)listeners.get(type).delete(entry)
          else opts.signal.addEventListener('abort',()=>listeners.get(type).delete(entry),{once:true})
        }
      },
      removeEventListener(type,fn){
        const set=listeners.get(type)
        if(set)for(const entry of [...set])if(entry.fn===fn)set.delete(entry)
      },
      dispatchEvent(ev){
        const set=listeners.get(ev.type)
        if(set)for(const entry of [...set])entry.fn(ev)
        return true
      }
    }
  }
  const win=makeTarget()
  const docTarget=makeTarget()
  let doc
  let rafQueue=[],now=performance.now()
  const makeEl=tag=>{
    const target=makeTarget()
    const classes=new Set()
    const attrs=new Map()
    const el={
      ...target,
      tag,tagName:tag.toUpperCase(),
      style:{setProperty(){},removeProperty(){}},
      dataset:{},
      children:[],childNodes:[],textContent:'',hidden:false,disabled:false,value:'0',checked:false,
      parentElement:{hidden:false},parentNode:null,isConnected:true,
      get ownerDocument(){return doc},
      get className(){return [...classes].join(' ')},
      set className(v){classes.clear();for(const c of String(v??'').split(/\s+/).filter(Boolean))classes.add(c)},
      classList:{
        add(...cs){for(const c of cs)classes.add(c)},
        remove(...cs){for(const c of cs)classes.delete(c)},
        contains:c=>classes.has(c),
      },
      append(...a){for(const n of a){n.parentNode=el;n.isConnected=true;el.children.push(n);el.childNodes.push(n)}},
      appendChild(a){a.parentNode=el;a.isConnected=true;el.children.push(a);el.childNodes.push(a);return a},
      remove(){el.isConnected=false;if(el.parentNode){el.parentNode.children=el.parentNode.children.filter(c=>c!==el);el.parentNode.childNodes=el.parentNode.childNodes.filter(c=>c!==el);el.parentNode=null}},
      replaceChildren(){el.children=[];el.childNodes=[]},
      setAttribute(k,v){attrs.set(k,String(v))},
      getAttribute(k){return attrs.get(k)??null},
      removeAttribute(k){attrs.delete(k)},
      focus(){},
      getBoundingClientRect:()=>({left:0,top:0,width:480,height:360}),
      setPointerCapture(){throw Error('synthetic capture fail')},
      releasePointerCapture(){},
      getContext:()=>new Proxy({createLinearGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
    }
    return el
  }
  const map={},root=makeEl('div')
  root.querySelector=s=>{
    if(!map[s]) map[s]=makeEl(s==='canvas'?'canvas':s==='[data-steer-stick]'?'div':'button')
    return map[s]
  }
  let currentRoot=root
  doc={
    ...docTarget,
    hidden:false,
    defaultView:win,
    createElement:t=>t==='div'&&currentRoot?(t=currentRoot,currentRoot=null,t):makeEl(t),
  }
  Object.defineProperty(globalThis,'document',{value:doc,configurable:true})
  Object.defineProperty(globalThis,'window',{value:win,configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:true}),configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:cb=>{rafQueue.push(cb);return rafQueue.length},configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })

  const logs=[]
  let closeFn=null
  rally({
    player:{id:'p1',game:'',view:''},people:()=>[],online:()=>true,read:()=>idle(),
    local:(_,f)=>f,save(){},log:(_,e)=>logs.push(e),say(){},sound(){},write:()=>true,
    panel:()=>({appendChild(){}}),watch:()=>()=>{},onClose:fn=>{closeFn=fn}
  },false)
  const pumpRaf=(stepMs=20)=>{const cb=rafQueue.shift();if(cb){now=Math.max(now,performance.now())+stepMs;cb(now)}}

  // 1. Real steerStick mounted inside [data-steer-stick]
  const stickEl=map['[data-steer-stick]'].children[0]
  assert.ok(stickEl && stickEl.classList.contains('virtual-stick'),'real steerStick must mount when steerSlot supports addEventListener')
  stickEl.getBoundingClientRect=()=>({left:0,top:0,width:100,height:100})

  map['[data-practice]'].onclick()
  const canvas=map.canvas
  const pauseBtn=map['[data-pause]']
  const endBtn=map['[data-end]']

  // Steer right via real virtual stick
  stickEl.dispatchEvent({type:'pointerdown',button:0,isPrimary:true,pointerId:51,clientX:90,clientY:50,preventDefault(){}})
  pumpRaf(20)
  assert.equal(logs.filter(e=>e.action==='input').at(-1)?.angle,1,'mounted steerStick steers right')

  // 2. Pause -> canvas click/drag & directional keydown while paused must NOT leak listeners or stale steer on resume
  pauseBtn.onclick()
  assert.equal(stickEl.dataset.held,undefined,'pause resets mounted steerStick')
  const ptrUpWhilePausedBefore=win.listeners.get('pointerup')?.size??0
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:60,clientX:400,clientY:200,buttons:1})
  assert.equal(win.listeners.get('pointerup')?.size??0,ptrUpWhilePausedBefore,'canvas pointerdown while paused must not attach window pointerup')
  assert.equal(win.listeners.get('pointercancel')?.size??0,0,'canvas pointerdown while paused must not attach window pointercancel')

  win.dispatchEvent({type:'keydown',code:'ArrowRight',target:canvas,preventDefault(){},stopPropagation(){}})
  // Space on canvas still resumes cleanly
  win.dispatchEvent({type:'keydown',code:'Space',repeat:false,target:canvas,preventDefault(){},stopPropagation(){}})
  pumpRaf(20)
  const resumedInput=logs.filter(e=>e.action==='input').at(-1)
  assert.equal(resumedInput?.control,'keys','resuming after paused canvas click must not emit stale pointer target')
  assert.equal(resumedInput?.angle,0,'resuming after paused ArrowRight keydown must stay neutral (0)')

  // 3. finish() mid-canvas-drag removes window pointer listeners & clears activePointer so next turn ignores stale pointermove
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:88,clientX:240,clientY:200,buttons:1})
  assert.equal(win.listeners.get('pointerup')?.size,1,'canvas drag attaches window pointerup fallback')
  endBtn.onclick()
  assert.equal(win.listeners.get('pointerup')?.size??0,0,'finish() mid-drag must detach window pointerup fallback')
  assert.equal(win.listeners.get('pointercancel')?.size??0,0,'finish() mid-drag must detach window pointercancel fallback')

  // Start new turn and send move for stale pointerId 88 -> must be ignored
  const beforeNewTurnLogs=logs.length
  map['[data-practice]'].onclick()
  canvas.onpointermove({isPrimary:true,pointerId:88,clientX:420,clientY:200,buttons:1})
  pumpRaf(20)
  const newTurnPointerInputs=logs.slice(beforeNewTurnLogs).filter(e=>e.action==='input'&&e.control==='pointer')
  assert.equal(newTurnPointerInputs.length,0,'stale activePointer from previous turn must not steer after finish()/start()')

  closeFn?.()
  for(const set of win.listeners.values()) assert.equal(set.size,0,'zero window listeners leaked after close')
  for(const set of doc.listeners.values()) assert.equal(set.size,0,'zero document listeners leaked after close')
})


