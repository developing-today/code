// See weather-review.md for the S9 matrix. All clocks are local to a test.
// Inspect issued graphics and audio commands, without reading implementation text.
import {test} from 'node:test'
import assert from 'node:assert/strict'
import {DatabaseSync} from 'node:sqlite'
import {atmosphere,sky} from '../../../pkgs/id-explorer/super/atmosphere.mjs'
import {art} from '../../../pkgs/id-explorer/super/art.mjs'
import {floor,spawn} from '../../../pkgs/id-explorer/super/floor.mjs'
import {movement} from '../../../pkgs/id-explorer/super/play.mjs'
import {connect} from '../../../pkgs/id-explorer/super/sync.mjs'
import {SuperWorld} from '../../../pkgs/id-explorer/super/world.mjs'

const teardown=new WeakMap()
function defer(t,fn){
  if(!teardown.has(t)){
    const actions=[]
    teardown.set(t,actions)
    t.after(()=>{for(const undo of actions.reverse())undo()})
  }
  teardown.get(t).push(fn)
}
function replace(t,key,value){
  const old=Object.getOwnPropertyDescriptor(globalThis,key)
  Object.defineProperty(globalThis,key,{configurable:true,value})
  defer(t,()=>{if(old)Object.defineProperty(globalThis,key,old);else delete globalThis[key]})
}
function sample(hour,accept=s=>s.cloud<.15){
  for(let day=1;day<=300;day++){
    const at=((day*24+hour+6)*60+2)*60000
    if(accept(sky(at)))return at
  }
  assert.fail('No matching forecast at '+hour)
}
function recorder(){
  const rectangles=[],angles=[]
  let depth=0
  const c=new Proxy({
    save(){depth++},restore(){assert.ok(--depth>=0)},
    rotate(r){if(depth===1)angles.push(Math.abs(r))},
    createRadialGradient(x,y,r,u,v,radius){
      return {x,y,radius,addColorStop(offset,color){if(offset===0)this.inner=color;else this.outer=color}}
    },
    fillRect(x,y,w,h){
      assert.ok([x,y,w,h].every(Number.isFinite))
      const paint=this.fillStyle
      rectangles.push({x,y,w,h,paint:typeof paint==='object'?
        {x:paint.x,y:paint.y,radius:paint.radius,inner:paint.inner,outer:paint.outer}:paint})
    }
  },{get:(o,key)=>o[key]??(()=>{})})
  return {c,angles,rectangles,finish(){assert.equal(depth,0);return rectangles}}
}
function sink(t){
  const notes=[],clock={at:sample(12)}
  t.mock.method(Date,'now',()=>clock.at)
  replace(t,'window',new EventTarget())
  replace(t,'AudioContext',class {
    currentTime=0
    state='running'
    createGain(){
      const gain={setValueAtTime(){},exponentialRampToValueAtTime(v){this.peak=Math.max(this.peak??0,v)}}
      return {gain,connect(){}}
    }
    createOscillator(){
      const frequency={setValueAtTime(hz){this.hz=hz},exponentialRampToValueAtTime(end){this.end=end}}
      return {frequency,connect(node){this.env=node.gain},stop(){},
        start(delay){
          const {hz,end}=frequency
          assert.ok(Number.isFinite(hz)&&this.env.peak>0)
          notes.push({hz,delay,type:this.type,slide:end/hz,volume:this.env.peak})
        }}
    }
  })
  return {clock,notes}
}
function scene({clock,notes},x,y,options={}){
  const player={x,y},memory={...options.local}
  const api={player,catalog:[{id:'rally'}],skin:options.skin,read:(k,d)=>options.state?.[k]??d,
    local:(k,d)=>memory[k]??d,save:(k,v)=>{memory[k]=v},close(){},
    panel(){return api.menu=document.createElement('div')}}
  const hotel=floor(api)
  api.objects=hotel.objects
  const env=atmosphere(api)
  return {env,api,memory,room:hotel.room(x,y),
    listen(ms,duration=0){
      notes.length=0
      for(let n=0;n<=duration;n+=75){clock.at=ms+n;env.step()}
      return notes.slice()
    },
    paint(ms,w=840,h=680){
      clock.at=ms
      env.step()
      const r=recorder()
      env.draw(r.c,x,y,w,h)
      env.effects(r.c,x,y,w,h)
      return r.finish()
    }}
}
const rgba=(s,rgb)=>typeof s==='string'&&s.startsWith('rgba('+rgb+',')
const alpha=s=>Number(s.slice(s.lastIndexOf(',')+1,-1))
const tint=draw=>alpha(draw.find(r=>rgba(r.paint,'18,16,61')).paint)
const lit=(draw,color)=>draw.some(r=>r.paint===color||r.paint?.inner===color)
const near=(a,b)=>Math.abs(a-b)<1e-7
const note=hz=>n=>near(n.hz,hz)

test('S9.2 · Room matrix oracle — four times, seven hotel spaces and the distant warehouse',t=>{
  const io=sink(t)
  const matrix=[
    ['Reception',-550,2840,()=> '#ffae461e',night=>note(night?246.94:293.66)],
    ['Bar',-100,4000,()=> '#fe64471a',()=>note(293.66)],
    ['Atrium',-916,2316,night=>night?'#e7ff9c94':'#cdeea567',()=>n=>near(n.slide,1.47)],
    ['Hall',2940,3000,()=> '#ff71252b',()=>n=>near(n.slide,.22)],
    ['Arcade',-764,1390,()=> '#77fff1',()=>n=>n.type==='square'&&n.hz===880],
    ['Backroom',792,1540,()=> '#ffdc7130',()=>note(60)],
    ['Den',2480,770,night=>night?'#f52a9e30':'#7736dc1c',night=>night?note(148):note(293.66)]
  ]
  const rooms=matrix.map(([name,x,y,light,sound])=>({name,light,sound,...scene(io,x,y)}))
  const deep=scene(io,0,-4600)
  window.dispatchEvent(new Event('pointerdown'))
  for(const hour of [6,12,18,22]){
    const at=sample(hour),night=hour===22
    for(const r of rooms){
      const label=r.name+' at '+hour
      assert.equal(r.room,r.name)
      const frame=r.paint(at)
      assert.ok(near(tint(frame),.19*(1-sky(at).light)),label+' sky')
      assert.ok(lit(frame,r.light(night)),label+' lamps')
      const notes=r.listen(at+100,11000)
      assert.equal(notes.some(r.sound(night)),!(night&&r.name==='Atrium'),label+' room sound')
    }
    assert.equal(deep.room,'Warehouse')
    assert.deepEqual(deep.paint(at),[])
    assert.deepEqual(deep.listen(at,11000),[])
  }
})

test('S9.3–5 · Projection oracle — three skylights track the sun, clouds dim glass and rain reaches the sills',t=>{
  const io=sink(t)
  const view=scene(io,820,2730,{local:{'sound-light':{gentle:true}}})
  function frame(ms){
    const draw=view.paint(ms,5600,6000)
    const panes=draw.filter(r=>rgba(r.paint,'255,231,160'))
    const windows=draw.filter(r=>rgba(r.paint,'255,200,140'))
    assert.equal(panes.length,36)
    assert.equal(windows.length,21)
    const boxes=[0,12,24].map(i=>panes[i])
    assert.equal(new Set(boxes.map(r=>r.y)).size,3)
    return {boxes,roof:alpha(panes[0].paint),glass:alpha(windows[0].paint),shade:tint(draw),
      drops:draw.filter(r=>rgba(r.paint,'180,230,255')).length}
  }
  const dawn=frame(sample(6)),clear=frame(sample(12)),dusk=frame(sample(18)),night=frame(sample(22))
  const cloudy=frame(sample(12,s=>s.cloud>.55&&!s.rain))
  const wet=frame(sample(12,s=>s.rain>.25&&!s.storm))
  const stormAt=sample(12,s=>s.storm)
  const storm=frame(stormAt)
  for(const [i,box] of clear.boxes.entries()){
    assert.ok(dawn.boxes[i].x>box.x&&box.x>dusk.boxes[i].x)
    assert.ok(dawn.boxes[i].y>box.y&&dusk.boxes[i].y>box.y)
    assert.ok(near(cloudy.boxes[i].x,box.x)&&near(cloudy.boxes[i].y,box.y))
  }
  for(const k of ['roof','glass']){
    assert.ok(clear[k]>cloudy[k]&&cloudy[k]>wet[k]&&wet[k]>storm[k])
    assert.ok(clear[k]>dusk[k]&&dusk[k]>night[k])
    assert.equal(night[k],0)
  }
  assert.ok(storm.shade>cloudy.shade&&cloudy.shade>clear.shade)
  assert.equal(clear.drops+cloudy.drops,0)
  assert.ok(wet.drops>0&&storm.drops>0)
  const another=scene(io,820,2730,{local:{'sound-light':{gentle:true}}})
  assert.deepEqual(another.paint(stormAt,5600,6000),view.paint(stormAt,5600,6000))
})

test('S9.3 · Window oracle — rain taps replace clear sky near the southern glass',t=>{
  const io=sink(t)
  const sill=scene(io,2130,5230)
  window.dispatchEvent(new Event('pointerdown'))
  const taps=at=>sill.listen(at,8000).filter(n=>near(n.slide,.51))
  assert.equal(taps(sample(12)).length,0)
  assert.ok(taps(sample(12,s=>s.rain>.4&&!s.storm)).length>0)
  assert.ok(taps(sample(12,s=>s.storm)).length>0)
})

test('S9.6 · Storm oracle — local flash, delayed thunder, quieter away from openings, still lighting suppresses flash',t=>{
  const io=sink(t)
  let at=0
  for(let i=3;i<2000;i++){
    const ms=i*38000+450
    if(sky(ms).storm&&sky(ms+1800).storm){at=ms;break}
  }
  assert.ok(at)
  const nearGlass=scene(io,2150,2580),far=scene(io,-550,2950)
  const still=scene(io,2150,2580,{local:{'sound-light':{gentle:true}}})
  window.dispatchEvent(new Event('keydown'))
  const flash=draw=>draw.some(r=>rgba(r.paint?.inner,'150,190,255')&&alpha(r.paint.inner)>0)
  const rumble=s=>s.listen(at).filter(n=>n.hz===67||n.hz===104)
  const thunder=rumble(nearGlass)
  assert.deepEqual(thunder.map(n=>[n.hz,n.delay]),[[67,.35],[104,.62]])
  assert.ok(thunder[0].volume>rumble(far)[0].volume)
  assert.ok(thunder[0].volume>rumble(still)[0].volume)
  assert.ok(flash(nearGlass.paint(at)))
  assert.ok(!flash(nearGlass.paint(at+1800)))
  assert.ok(!flash(still.paint(at)))
  assert.equal(nearGlass.listen(at+600).filter(note(67)).length,0)
})

function bar(t){
  replace(t,'document',{createElement:tag=>({
    tag,style:{},children:[],append(...nodes){this.children.push(...nodes)},setAttribute(){}
  })})
  const io=sink(t)
  const here=scene(io,-100,4100)
  const fixture=here.api.objects.find(o=>o.kind==='bar')
  function choose(label){
    assert.ok(here.env.act(fixture))
    const button=here.api.menu.children.find(b=>b.tag==='button'&&b.textContent.endsWith(label))
    assert.ok(button,label)
    button.onclick()
    return here.env.drunk()
  }
  return {io,here,choose}
}

test('S9.10 · Bar oracle — the same right input drifts with dose, vignette grows, seltzer and expiry restore control',t=>{
  const {io,here,choose}=bar(t)
  replace(t,'performance',{now:()=>0})
  const edge=draw=>draw.find(r=>rgba(r.paint?.outer,'242,107,90'))?.paint.outer
  function measure(){
    const p={...spawn,drunk:here.env.drunk()}
    movement(p,here.api).step(.05,{x:1,y:0},here.api.objects)
    const paint=edge(here.paint(io.clock.at))
    return [p.y-spawn.y,paint?alpha(paint):0]
  }
  const sober=measure()
  assert.deepEqual(sober,[0,0])
  assert.ok(near(choose('mild'),.28))
  const mild=measure()
  choose('clear')
  assert.ok(near(choose('strong'),.65))
  const strong=measure()
  for(const i of [0,1])assert.ok(strong[i]>mild[i]&&mild[i]>0)
  assert.ok(strong[1]<.3)
  const still=scene(io,-100,4100,{local:{...here.memory,'sound-light':{gentle:true}}})
  assert.ok(near(still.env.drunk(),.65))
  assert.equal(edge(still.paint(io.clock.at)),undefined)
  assert.equal(choose('strong'),1)
  io.clock.at+=60000
  assert.ok(near(here.env.drunk(),.5))
  io.clock.at+=60000
  assert.deepEqual(measure(),sober)
  choose('strong')
  choose('clear')
  assert.deepEqual(measure(),sober)
})

// A pair of loopback socket adapters. Both hellos, pose rounding, the SQLite
// authority and the observer's public presence list are the shipping code.
async function guests(t){
  const db=new DatabaseSync(':memory:'),peers=[],pending=[],clients=[]
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const world=new SuperWorld({storage:{sql,transactionSync:f=>f()},getWebSockets:()=>peers})
  class Socket {
    constructor(){
      this.readyState=1
      let a={tokens:35,at:Date.now()}
      this.peer={readyState:1,serializeAttachment:v=>{a=structuredClone(v)},deserializeAttachment:()=>structuredClone(a),
        send:data=>this.onmessage({data}),close:()=>{this.readyState=3}}
      peers.push(this.peer)
      clients.push(this)
    }
    send(raw){pending.push(world.webSocketMessage(this.peer,raw))}
    close(){this.readyState=this.peer.readyState=3}
  }
  replace(t,'WebSocket',Socket)
  replace(t,'navigator',{onLine:true})
  replace(t,'location',{href:'https://hotel.example/try/super/'})
  const users=[]
  defer(t,()=>{for(const u of users)u.link.stop();db.close()})
  async function flush(){
    while(pending.length)await Promise.all(pending.splice(0))
    world.flushPoses()
  }
  for(const name of ['a','b']){
    const player={...spawn,name,avatar:'pixel'}
    const link=connect({player,local:(k,d)=>k==='visitor.v1'?name.repeat(36):d,save(){},say(){},onClose(){}})
    users.push({player,link})
    await clients.at(-1).onopen()
    await flush()
    assert.ok(link.online())
  }
  return {actor:users[0],viewer:users[1],flush}
}

test('S9.11 · Observer oracle — transmitted dose, flushed cheeks, strong glint and sway clear below threshold',async t=>{
  const {io,here,choose}=bar(t)
  const {actor,viewer,flush}=await guests(t)
  const {avatar}=art({player:viewer.player,profiles:{},online:viewer.link.online})
  async function observe(){
    actor.player.drunk=here.env.drunk()
    actor.link.pose()
    await flush()
    const other=viewer.link.people().find(p=>p.id===actor.player.id)
    assert.ok(other)
    const r=recorder(),start=io.clock.at
    for(let i=0;i<16;i++){io.clock.at=start+100*i;avatar(r.c,other)}
    io.clock.at=start
    const paints=r.finish()
    return {degree:other.drunk,cheeks:lit(paints,'#ff6e78'),spark:lit(paints,'#ffe883'),sway:Math.max(...r.angles)}
  }
  const sober=await observe()
  assert.deepEqual(sober,{degree:0,cheeks:false,spark:false,sway:0})
  choose('mild')
  const mild=await observe()
  assert.ok(mild.degree===.3&&mild.cheeks&&!mild.spark&&mild.sway>0)
  io.clock.at+=28800
  assert.ok(near(here.env.drunk(),.04))
  assert.deepEqual(await observe(),sober)
  choose('clear')
  choose('strong')
  const strong=await observe()
  assert.ok(strong.degree===.7&&strong.cheeks&&strong.spark&&strong.sway>mild.sway)
  choose('clear')
  assert.deepEqual(await observe(),sober)
})

test('S9.14 · Arrangement oracle — night instruments, selectable bar music and a published garden tune',t=>{
  const io=sink(t),at=sample(12)
  const den=scene(io,2480,770)
  const bar=scene(io,-1140,3950),second=scene(io,-1140,3950,{state:{music:1}})
  const tune=scene(io,-1200,1910,{state:{tune:'9'.repeat(16)}})
  const record={name:'Festival',beat:90,notes:'6'.repeat(16),bass:'.'.repeat(16)}
  const alt=scene(io,2480,770,{skin:{records:{2:record}}})
  window.dispatchEvent(new Event('keydown'))
  assert.ok(!bar.listen(at,3000).some(note(140)))
  assert.ok(second.listen(at,3000).some(note(140)))
  assert.ok(tune.listen(at,3000).some(n=>n.type==='triangle'&&near(n.hz,293.66*2**(14/12))))
  assert.ok(alt.listen(at,3000).some(note(293.66*2**(8/12))))
  const sets=new Map()
  const start=sample(22)
  for(let elapsed=0;elapsed<62000;elapsed+=75){
    const notes=den.listen(start+elapsed)
    const {style}=den.env.stage()
    if(!sets.has(style))sets.set(style,[])
    sets.get(style).push(...notes)
  }
  assert.equal(sets.size,4)
  assert.ok(sets.get('club').some(n=>n.hz===148&&near(n.slide,.24)))
  assert.ok(sets.get('half-time').some(n=>near(n.slide,.68)))
  assert.ok(sets.get('pop').some(n=>n.type==='sine'&&near(n.delay,.05)))
  assert.ok(sets.get('rock').some(n=>n.type==='sawtooth'))
})
