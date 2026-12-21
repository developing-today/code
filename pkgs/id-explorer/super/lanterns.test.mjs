import test from 'node:test'
import assert from 'node:assert/strict'
import {chart,windowTicks,strike,finished,lanternGame,lanternGameV1} from './lanterns.mjs'
import {createRun,verifyRun,replay} from './sdk.mjs'
import {personal,record} from './boards.mjs'

const init=(mode='drift',seed=0)=>lanternGame.init(seed,{mode,hz:60})
const options=(mode='drift')=>({id:'song-'+mode,clock:()=>1000,online:()=>true,settings:{mode,hz:60},seed:0})
const play=(run,manual=false)=>{
  let s=run.state
  const events=chart(s.mode,s.seed)
  while(!finished(s)){
    const n=events[s.next]
    if(n?.at===s.tick+1)run.input({at:n.at,lane:n.lane,count:1})
    s=manual?run.nextTick():run.tick()
  }
  run.end()
  return run.export()
}

test('Chart oracle • three phrases, no overlapping judgments, no simultaneous notes and a bounded duration',()=>{
  for(const mode of ['drift','rush']){
    const notes=chart(mode),mirror=chart(mode,1)
    assert.deepEqual([...new Set(notes.map(n=>n.section))],[0,1,2])
    assert.ok(notes.length>=36&&notes.at(-1).at+42<2000)
    for(const [i,n] of notes.entries()){
      if(i)assert.ok(n.at-notes[i-1].at>2*windowTicks(mode))
      assert.deepEqual(mirror[i],{...n,lane:1-n.lane})
    }
    assert.equal(new Set(notes.map(n=>n.lane)).size,2)
  }
  assert.ok(chart('rush').at(-1).at<chart('drift').at(-1).at)
  assert.throws(()=>chart('unknown'))
})

test('Judgment oracle • exact, early edge, late edge, wrong pad, duplicate, expired and held input',()=>{
  for(const mode of ['drift','rush']){
    const s=init(mode),n=chart(mode)[0],w=windowTicks(mode)
    function tap(offset,lane=n.lane,count=1) {
      const at=n.at+offset
      return strike({...s,tick:at-1},{at,lane,count})
    }
    assert.equal(tap(0).score,100)
    assert.equal(tap(-w).score,55)
    assert.equal(tap(w).score,55)
    assert.equal(tap(-w-1).next,0)
    assert.equal(tap(w+1).miss,1)
    assert.equal(tap(0,1-n.lane).faults,1)
    assert.equal(tap(0,n.lane,2).score,0)
    const held={at:n.at,lane:n.lane,count:1}
    let result=s
    while(!finished(result))result=strike(result,held)
    assert.equal(result.perfect,1)
    assert.equal(result.miss,chart(mode).length-1)
    assert.equal(result.score,100)
    assert.equal(strike(result),result)
  }
})

test('One missed pad can coincide with a good tap on the next pad',()=>{
  for(const mode of ['drift','rush']){
    const notes=chart(mode),w=windowTicks(mode)
    const j=notes.findIndex((n,i)=>i>0&&n.at-notes[i-1].at===2*w+1)
    assert.ok(j>0)
    const at=notes[j].at-w
    const state={...init(mode),tick:at-1,next:j-1,chain:5}
    const input={lane:notes[j].lane,count:1,at}
    const result=strike(state,input)
    assert.deepEqual([result.next,result.miss,result.good,result.chain,result.score],[j+1,1,1,1,55])
    assert.equal(lanternGameV1.step(state,input).next,j)
    assert.equal(verifyRun(lanternGameV1,play(createRun(lanternGameV1,options(mode)))).ok,true)
  }
})

test('Score oracle • perfect play attains the analytical maximum, idle play scores zero',()=>{
  for(const mode of ['drift','rush']){
    let s=init(mode),idle=init(mode)
    const sequence=chart(mode)
    const maximum=sequence.reduce((sum,_,i)=>sum+100+5*Math.min(i,10),0)
    while(!finished(s)){
      const n=sequence[s.next],at=s.tick+1
      s=strike(s,n?.at===at?{at,lane:n.lane,count:1}:{})
      idle=strike(idle)
    }
    assert.equal(s.score,maximum)
    assert.equal(s.perfect,sequence.length)
    assert.equal(s.best,sequence.length)
    assert.equal(idle.score,0)
    assert.equal(idle.miss,sequence.length)
  }
})

test('SDK oracle • manual and offline replay stays separate, restarts preserve input and cannot rank publicly',()=>{
  let connected=true
  const run=createRun(lanternGame,{...options('rush'),online:()=>connected})
  assert.throws(()=>run.input({at:1,lane:2,count:1}))
  assert.throws(()=>run.input({at:1,lane:0,count:1,text:'private'}))
  run.pause()
  run.nextTick()
  run.resume()
  run.restart()
  run.pause()
  connected=false
  const saved=play(run,true)
  const result=verifyRun(lanternGame,saved)
  assert.equal(result.ok,true)
  assert.ok(result.offline&&result.adjusted&&result.assisted&&result.finished)
  assert.equal(result.eligible,false)
  assert.equal(saved.frames.filter(f=>f.type==='input').length,chart('rush').length)
  const viewer=replay(lanternGame,saved)
  const first=saved.frames.findIndex(f=>f.state.perfect===1)
  assert.equal(viewer.seek(first).state.score,100)
  assert.equal(viewer.seek(viewer.length-1).state.score,result.score)
  viewer.close()
  saved.frames.at(-1).state.score++
  assert.equal(verifyRun(lanternGame,saved).ok,false)
})

test('Personal records oracle • opt-in only, separate tempo groups, no records from an abandoned song',()=>{
  const data=new Map()
  const api={save:(key,v)=>data.set(key,v),local:(key,f)=>data.get(key)??f}
  const full=play(createRun(lanternGame,options()))
  assert.equal(record(api,lanternGame,full).ok,false)
  assert.equal(data.size,0)
  api.save('records.enabled.v1',true)
  const partial=createRun(lanternGame,options())
  partial.tick();partial.end()
  assert.equal(record(api,lanternGame,partial.export()).ok,false)
  assert.ok(record(api,lanternGame,full).retained)
  assert.ok(record(api,lanternGame,play(createRun(lanternGame,options('rush')))).retained)
  assert.deepEqual(personal(api).map(group=>group[0].mode).sort(),['drift','rush'])
})

function rng(seed) {
  let a=seed>>>0
  return ()=>{
    a=(a+0x6d2b79f5)>>>0
    let t=Math.imul(a^a>>>15,1|a)
    t=(t+Math.imul(t^t>>>7,61|t))^t
    return ((t^t>>>14)>>>0)/4294967296
  }
}

test('ORA-LANTERNS-ADJACENT • #27724 all 5 adjacent pairs for drift (w=9) and rush (w=6), mirror seed=1, and faults on miss tick',()=>{
  for(const mode of ['drift','rush']){
    const w=windowTicks(mode)
    for(const seed of [0,1]){
      const notes=chart(mode,seed)
      const pairs=[]
      for(let j=1;j<notes.length;j++){
        if(notes[j].at-notes[j-1].at===2*w+1) pairs.push(j)
      }
      assert.equal(pairs.length,5,`${mode} seed=${seed} should have 5 adjacent pairs`)
      for(const j of pairs){
        const at=notes[j].at-w
        const state={...init(mode,seed),tick:at-1,next:j-1,chain:5,best:5}
        const okInput={lane:notes[j].lane,count:1,at}
        const ok=strike(state,okInput)
        assert.deepEqual([ok.next,ok.miss,ok.good,ok.chain,ok.best,ok.score],[j+1,1,1,1,5,55])
        assert.equal(lanternGameV1.step(state,okInput).next,j,'v1 preserves legacy miss-only behavior')
        const wrongLane=strike(state,{lane:1-notes[j].lane,count:1,at})
        assert.deepEqual([wrongLane.next,wrongLane.miss,wrongLane.faults,wrongLane.score],[j,1,1,0])
        const dup=strike(state,{lane:notes[j].lane,count:2,at})
        assert.deepEqual([dup.next,dup.miss,dup.faults,dup.score],[j,1,1,0])
      }
    }
  }
})

test('ORA-LANTERNS-DIFF-PBT • 200 seeded runs match v1 and v2 identically except on adjacent miss+tap ticks',()=>{
  const rand=rng(0x1a47e245)
  let divergences=0
  for(let trial=0;trial<200;trial++){
    const mode=trial%2?'rush':'drift'
    const seed=(trial>>1)&1
    const notes=chart(mode,seed),w=windowTicks(mode)
    let v1=init(mode,seed),v2=init(mode,seed)
    while(!finished(v2)){
      const tick=v2.tick+1
      const nextNote=notes[v2.next]
      let input={}
      if(nextNote&&rand()<0.25){
        input={at:tick,lane:rand()<0.85?nextNote.lane:1-nextNote.lane,count:rand()<0.95?1:2}
      }
      const n1=lanternGameV1.step(v1,input)
      const n2=lanternGame.step(v2,input)
      const coincided=notes[v2.next]&&tick-notes[v2.next].at>w&&notes[v2.next+1]&&notes[v2.next+1].at-tick<=w
      if(coincided&&input.at===tick){
        divergences++
        assert.equal(n1.next,v2.next+1)
        v1=n2
      } else {
        assert.deepEqual(n2,n1)
        v1=n1
      }
      v2=n2
    }
  }
  assert.ok(divergences>0,'PBT should exercise adjacent miss+tap divergence ticks')
})

import {lanterns} from './lanterns.mjs'

test('ORA-LANTERNS-RAF • idle boot pauses 60 Hz RAF, play starts RAF, pause stops it and resume wakes it',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const makeEl=()=>{
    const el={style:{},textContent:'',hidden:false,children:[],className:'',innerHTML:'',
      append(...a){this.children.push(...a)},focus(){},getBoundingClientRect:()=>({left:0,top:0,width:480,height:480}),
      getContext:()=>new Proxy({createLinearGradient:()=>({addColorStop(){}}),createRadialGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})}
    return el
  }
  const slots={}
  const root=makeEl()
  const startBtn={dataset:{start:'drift'},hidden:false}
  root.querySelector=s=>slots[s]??=(s==='.pair'?{hidden:false,children:[]}:makeEl())
  root.querySelectorAll=s=>s==='[data-start]'?[startBtn]:[]
  const rafQueue=[]
  let nextId=1,closeFn
  Object.defineProperty(globalThis,'document',{value:{hidden:false,createElement:()=>slots.__rootUsed?makeEl():(slots.__rootUsed=1,root),addEventListener(){},removeEventListener(){}},configurable:true})
  Object.defineProperty(globalThis,'window',{value:{addEventListener(){},removeEventListener(){}},configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:true}),configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:fn=>{rafQueue.push(fn);return nextId++},configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })
  const api={player:{game:''},online:()=>true,local:(_,f)=>f,save(){},panel:()=>makeEl(),onClose:fn=>{closeFn=fn}}
  lanterns(api,false)
  assert.equal(rafQueue.length,0,'idle boot schedules zero RAF ticks')
  startBtn.onclick()
  assert.equal(rafQueue.length,1,'playing schedules RAF')
  // Pause via pause button stops rescheduling on next frame.
  slots['[data-pause]'].onclick()
  rafQueue.shift()(performance.now())
  assert.equal(rafQueue.length,0,'paused stops RAF')
  // Resume wakes RAF immediately.
  slots['[data-pause]'].onclick()
  assert.equal(rafQueue.length,1,'resume restarts RAF')
  closeFn?.()
})
