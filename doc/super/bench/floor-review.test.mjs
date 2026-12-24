// S7 and S10.5. Exercise the shipped floor, controls, synth and room handler.
// Seed only arrival coordinates. SQLite and the room protocol own every edit.
import test from 'node:test'
import assert from 'node:assert/strict'
import {DatabaseSync} from 'node:sqlite'
import {floor,pitches,spawn} from '../../../pkgs/id-explorer/super/floor.mjs'
import {catalog,gap,movement,near} from '../../../pkgs/id-explorer/super/play.mjs'
import {atmosphere,trajectory} from '../../../pkgs/id-explorer/super/atmosphere.mjs'
import {wardrobe,visit,stitch,skin} from '../../../pkgs/id-explorer/super/wardrobe.mjs'
import {SuperWorld} from '../../../pkgs/id-explorer/super/world.mjs'

function client(point=spawn,state={}) {
  const local=new Map(),pending=[]
  const api={
    player:{x:point.x,y:point.y},catalog:catalog([]),night:()=>false,
    read:(k,f)=>state[k]?.value??f,people:()=>[],sound(){},say(){},
    local:(k,f)=>local.get(k)??f,save:(k,v)=>local.set(k,structuredClone(v)),
    write(key,value){pending.push({type:'edit',key,rev:state[key]?.rev??0,value})}
  }
  const model=floor(api)
  Object.assign(api,model)
  const env=atmosphere(api)
  const objects=(room,kind)=>api.objects.filter(o=>o.kind===kind&&api.room(o.x,o.y)===room)
  function approach(o) {
    for(const [dx,dy] of [[0,1],[0,-1],[1,0],[-1,0]]) {
      const p={x:o.x+dx*(o.w/2+18),y:o.y+dy*(o.h/2+18)}
      if(api.objects.some(q=>q.solid&&gap(p,q)<10)||near(p,api.objects)!==o)continue
      return p
    }
    assert.fail('No free, first-priority interaction for '+[o.kind,o.x,o.y])
  }
  return {api,pending,objects,approach,env}
}

// Durable Object substitution is restricted to SQL transport and sockets.
// Journal, CAS, proximity, collision, kick times and observer packets are real.
async function hotel(t) {
  const db=new DatabaseSync(':memory:'),sockets=[]
  t.after(()=>db.close())
  const exec=(sql,...params)=>db.prepare(sql).all(...params)
  const ctx={getWebSockets:()=>sockets,storage:{sql:{exec},transactionSync(fn){
    db.exec('BEGIN')
    try {const result=fn();db.exec('COMMIT');return result}
    catch(error){db.exec('ROLLBACK');throw error}
  }}}
  let world=new SuperWorld(ctx)
  const post=(ws,m)=>world.webSocketMessage(ws,JSON.stringify(m))
  async function arrive(id,p) {
    exec('INSERT INTO anchors VALUES(?,?,?,?,?)',id,p.x,p.y,0,Date.now())
    let saved={user:id,at:Date.now(),tokens:35}
    const ws={readyState:1,inbox:[],send:m=>ws.inbox.push(JSON.parse(m)),
      serializeAttachment:a=>{saved=structuredClone(a)},deserializeAttachment:()=>structuredClone(saved),
      close:()=>{ws.readyState=3}}
    sockets.push(ws)
    await post(ws,{type:'hi',name:id,expected:id,key:'a'.repeat(36)})
    const welcome=ws.inbox[0]
    assert.equal(welcome.type,'welcome')
    assert.deepEqual([welcome.player.x,welcome.player.y],[p.x,p.y])
    return {...client(p,world.state),ws,id}
  }
  const observer=await arrive('observer',spawn)
  async function send(c,key) {
    assert.equal(c.pending.length,1)
    const m=c.pending.shift()
    assert.equal(m.key,key)
    await post(c.ws,m)
    const reply=c.ws.inbox.at(-1)
    assert.ifError(reply.error)
    assert.equal(reply.type,'edit')
    assert.equal(reply.rev,m.rev+1)
    assert.equal(reply.key,key)
    assert.deepEqual(observer.ws.inbox.at(-1),reply)
    const row=exec("SELECT actor,payload FROM events WHERE kind='edit' ORDER BY seq DESC LIMIT 1")[0]
    assert.equal(row.actor,c.id)
    assert.deepEqual({type:'edit',...JSON.parse(row.payload)},reply)
    return reply.value
  }
  function recover() {
    const expected=structuredClone(world.state)
    world=new SuperWorld(ctx)
    for(const key of Object.keys(expected))assert.deepEqual(world.state[key],expected[key],key)
    return world.state
  }
  return {arrive,send,recover}
}

function seat(c,o) {
  Object.assign(c.api.player,c.approach(o))
  const walker=movement(c.api.player,c.api)
  walker.sit(near(c.api.player,c.api.objects))
  assert.equal(walker.seat(),o)
  assert.equal(c.api.player.emote,'sit')
  walker.step(1/60,{x:1,y:0},c.api.objects)
  assert.equal(walker.seat(),null)
  assert.equal(c.api.player.emote,'')
}

test('S7.5, S7.7 placement • six south-bar booths, usable tables, counter and west-wall shop',()=>{
  const c=client(),shop=c.objects('Bar','shop')[0]
  assert.ok(shop.y>spawn.y)
  assert.ok(shop.x-shop.w/2-c.api.bounds(shop.x,shop.y).left<80)
  c.approach(shop)
  c.approach(c.objects('Bar','bar')[0])
  const tables=c.objects('Bar','table'),cards=c.objects('Bar','cards')
  assert.equal(tables.length,3)
  assert.equal(cards.length,3)
  assert.equal(new Set([...tables,...cards].map(o=>o.booth)).size,6)
  for(const table of [...tables,...cards]) {
    c.approach(table)
    const seats=c.objects('Bar','chair').filter(o=>o.booth===table.booth)
    assert.equal(seats.filter(s=>s.y<table.y).length,3)
    assert.equal(seats.filter(s=>s.y>table.y).length,2)
    for(const s of seats)seat(c,s)
  }
})

test('S7.12, S7.14 • east and south seating, three islands, open cross-aisles below pitches',()=>{
  const c=client(),chairs=c.objects('Hall','chair'),bounds=c.api.bounds(spawn.x,spawn.y)
  const east=chairs.filter(o=>bounds.right-o.x<=280),south=chairs.filter(o=>bounds.bottom-o.y<=240)
  assert.ok(east.length>=9&&south.length>=9)
  for(const s of [...east,...south])seat(c,s)
  const tables=c.objects('Hall','table')
  assert.equal(tables.length,3)
  for(const o of tables) {
    assert.ok(o.y>(bounds.top+bounds.bottom)/2)
    const seats=chairs.filter(s=>s.booth===o.booth)
    assert.equal(seats.length,5)
    for(const s of seats)seat(c,s)
    for(const p of pitches)for(const part of [o,...seats])assert.ok(gap(part,p)>200)
  }
  // Walk two full routes with the live collision model, including both axes.
  for(const [x,y,dx,dy,length] of [[1900,2190,0,1,2760],[905,3500,1,0,1820]]) {
    const p={x,y},walker=movement(p,c.api)
    for(let i=0;i<length;i+=5)walker.step(5/155,{x:dx,y:dy},c.api.objects)
    assert.ok(Math.hypot(p.x-x,p.y-y)>=length-1)
  }
})

test('S7.15, S7.17 • two independent simultaneous kickoffs score all four Hall nets',async t=>{
  const now=Date.now()
  t.mock.method(Date,'now',()=>now)
  const map=client(),nets=map.objects('Hall','net')
  assert.equal(nets.length,4)
  assert.equal(pitches.filter(p=>map.api.room(p.x,p.y)==='Hall').length,2)
  const {top,bottom}=map.api.bounds(spawn.x,spawn.y)
  for(const direction of [-1,1]) {
    const h=await hotel(t),players=[]
    for(const [i,p] of pitches.slice(0,2).entries()) {
      assert.equal(map.api.room(p.x,p.y),'Hall')
      assert.ok(p.y+p.h/2<(top+bottom)/2)
      const c=await h.arrive('striker'+i,{x:p.x-30*direction,y:p.y})
      c.env.step()
      assert.ok(c.env.kick(false))
      players.push(c)
    }
    const starts=[await h.send(players[0],'ball0'),await h.send(players[1],'ball1')]
    assert.equal(starts[0].t,starts[1].t)
    const recovered=h.recover()
    for(const [i,p] of pitches.slice(0,2).entries()) {
      const shot=trajectory(starts[i],map.api.objects)
      assert.ok(shot.goal>0)
      const impact=shot.frames[shot.goal]
      const net=nets.find(o=>o.y===p.y&&Math.abs(o.x-p.x-direction*p.w/2)<30)
      assert.ok(net&&gap(impact,net)<9)
      assert.ok(impact.z<58)
      assert.ok(shot.frames.slice(shot.goal).some(f=>direction*f.vx<0))
      assert.deepEqual(trajectory(recovered['ball'+i].value,map.api.objects),shot)
    }
  }
})

test('S7.18 • far field wall control is recorded, reversible and refuses closure on a guest',async t=>{
  const map=client(),buttons=map.objects('Hall','button').filter(o=>o.key.startsWith('rails'))
  assert.deepEqual(buttons.map(o=>o.key),['rails1'])
  assert.ok(buttons[0].x>pitches[0].x+pitches[0].w/2)
  const h=await hotel(t),c=await h.arrive('operator',map.approach(buttons[0]))
  const button=near(c.api.player,c.api.objects)
  const barriers=c.api.objects.filter(o=>o.gateKey==='rails1')
  assert.equal(barriers.filter(o=>o.kind==='gate').length,3)
  assert.ok(barriers.every(o=>o.solid))
  for(const expected of [false,true,false]) {
    assert.equal(c.env.act(button),true)
    assert.equal(await h.send(c,'rails1'),expected)
    assert.ok(barriers.every(o=>o.solid===expected))
  }
  const guest=await h.arrive('guest',barriers[0])
  c.api.people=()=>[guest.api.player]
  c.env.act(button)
  assert.equal(c.pending.length,0)
  assert.equal(h.recover().rails1.value,false)
})

test('S7.16 • two recorded strikes carry a ball continuously across the Hall–Den threshold',async t=>{
  let clock=Date.now()
  t.mock.method(Date,'now',()=>clock)
  const h=await hotel(t),map=client(),p=pitches[1]
  const button=map.objects('Hall','button').find(o=>o.key==='rails1')
  const operator=await h.arrive('operator',map.approach(button))
  operator.env.act(button)
  assert.equal(await h.send(operator,'rails1'),false)
  let last={x:p.x,y:p.y,z:0}
  const rooms=new Set()
  for(let i=0;i<2;i++) {
    const c=await h.arrive('runner'+i,{x:last.x,y:last.y+30})
    c.env.step()
    assert.ok(c.env.kick(false))
    const kick=await h.send(c,'ball1')
    assert.deepEqual([kick.x,kick.y,kick.z],[last.x,last.y,last.z])
    const {frames}=trajectory(kick,c.api.objects)
    for(const f of frames) {
      rooms.add(c.api.room(f.x,f.y))
      assert.ok(Math.hypot(f.x-last.x,f.y-last.y)<6)
      last=f
    }
    clock+=7000
  }
  assert.deepEqual([...rooms],['Hall','Den'])
  const second=h.recover().ball1
  assert.equal(second.rev,2)
  assert.deepEqual(trajectory(second.value,map.api.objects).frames.at(-1),last)
})

test('S7.19, S10.5 • actual Hall and Arcade bumpers stop rolls, let lobs clear and respect lowered rails',()=>{
  const state={},c=client(spawn,state)
  for(const [i,p] of pitches.entries()){
    const group=c.api.objects.filter(o=>o.gateKey==='rails'+i)
    assert.equal(group.filter(o=>o.kind==='gate').length,i?3:0)
    const shot=(lob=false)=>trajectory({x:p.x,y:p.y-p.h/2+115,z:0,vx:0,vy:lob?-480:-620,vz:lob?325:54},c.api.objects).frames
    const line=p.y-p.h/2
    if(i){
      const roll=shot()
      assert.ok(roll.every(f=>f.y>line)&&roll.some(f=>f.vy>0))
      assert.ok(shot(true).some(f=>f.y<line-15&&f.z>28))
      state['rails'+i]={value:false}
    }
    assert.ok(shot().some(f=>f.y<line-25))
  }
})

// Minimal scene for the actual panel callbacks. No emulation of layout or focus.
function panel(t,api) {
  function element(tag){
    return {tag,style:{},children:[],attrs:{},focus(){},
      append(...nodes){this.children.push(...nodes)},
      prepend(node){this.children.unshift(node)},
      replaceChildren(){this.children=[]},
      setAttribute(k,v){this.attrs[k]=v}}
  }
  const old=globalThis.document
  globalThis.document={createElement:element}
  t.after(()=>{if(old===undefined)delete globalThis.document;else globalThis.document=old})
  let root
  Object.assign(api,{panel:()=>root=element('section'),watch(){},onClose(){},close(){}})
  function button(label){
    function find(node) {
      if(node.tag==='button'&&node.textContent===label)return node
      for(const child of node.children??[]){
        const result=find(child)
        if(result)return result
      }
    }
    const result=find(root)
    assert.ok(result,label)
    return result
  }
  return {button,click(label){const b=button(label);assert.ok(!b.disabled,label);b.onclick()}}
}

test('S7.9 • craft and wear every documented pattern at the counter in all three festivals',t=>{
  const c=client(),shop=c.objects('Bar','shop')[0]
  Object.assign(c.api.player,c.approach(shop))
  const ui=panel(t,c.api)
  wardrobe(c.api)
  assert.equal(ui.button('First round').disabled,true)
  for(const [x,y] of [[spawn.x,spawn.y],[shop.x,shop.y],[-966,2030],[-780,560],[1450,1830],[2480,770],[538,1310],[0,0]]) {
    assert.ok(visit(c.api,c.api.room(x,y)))
  }
  const colors=new Set()
  wardrobe(c.api)
  for(const theme of ['House lights','Winter glass','Lantern parade']) {
    ui.click(theme)
    const recipes=['First round','Garden club','High score','After hours','House regular']
    for(const [i,recipe] of recipes.entries()){
      ui.click('Sew '+recipe)
      assert.equal(ui.button('✓ '+recipe).disabled,true)
      const thread=skin(c.api).threads[i]
      ui.click(thread+' · '+recipe)
      assert.equal(c.api.local('color'),c.api.player.color)
      const pixels=[]
      assert.ok(stitch({fillRect:(...rect)=>pixels.push(rect)},c.api.player.color))
      assert.ok(pixels.length>5)
      colors.add(c.api.player.color)
    }
  }
  assert.equal(colors.size,15)
  assert.equal(c.api.local('wardrobe.v1').sewn.length,15)
  assert.equal(c.pending.length,0)
})

// Record the oscillator that reached start(), not a sound name or a UI notice.
function listen(p,state) {
  const heard=[],listeners=new EventTarget(),old=globalThis.window,context=globalThis.AudioContext
  globalThis.window=listeners
  const param=()=>({setValueAtTime(v){this.value=v},exponentialRampToValueAtTime(){}})
  globalThis.AudioContext=class {
    state='running'
    currentTime=0
    createGain(){return {gain:param(),connect(){}}}
    createOscillator(){
      return {frequency:param(),connect(){},start(){heard.push([this.type,this.frequency.value])},stop(){}}
    }
  }
  try{
    const peer=client(p,state)
    listeners.dispatchEvent(new Event('pointerdown'))
    peer.env.step()
  }finally{
    if(old===undefined)delete globalThis.window
    else globalThis.window=old
    if(context===undefined)delete globalThis.AudioContext
    else globalThis.AudioContext=context
  }
  return heard.filter(([type])=>type==='triangle').map(([,hz])=>hz)
}

for(const [room,kind,key,note] of [['Bar','jukebox','music',12],['Atrium','music','tune',14]]) {
  test((key==='music'?'S7.11':'S7.27')+' • '+room+' music reaches a second listener after a room restart',async t=>{
    // First beat on every integer-tempo 16-step loop.
    const clock=Math.floor(Date.now()/240000)*240000
    t.mock.method(Date,'now',()=>clock)
    const map=client(),o=map.objects(room,kind)[0]
    if(key==='tune'){
      assert.ok(map.objects('Atrium','plant').length>15)
      assert.equal(map.api.room(o.x,o.y-100),'Arcade')
    }
    const h=await hotel(t),c=await h.arrive('performer',map.approach(o))
    const ui=panel(t,c.api)
    assert.ok(c.env.act(near(c.api.player,c.api.objects)))
    if(key==='music')ui.click('Cherry soda · 124 bpm')
    else {
      ui.click('E⁺')
      ui.click('Rest')
      assert.equal(c.pending.length,0)
      ui.click('Play in garden')
    }
    const value=await h.send(c,key)
    if(key==='music')assert.equal(value,1)
    else assert.match(value,/^9\.[.1-9]{14}$/)
    const state=h.recover()
    const heard=listen({x:o.x+30,y:o.y+100},state)
    const expected=293.66*2**(note/12)
    assert.ok(heard.some(hz=>Math.abs(hz-expected)<.01))
    assert.ok(!listen({x:2400,y:4900},state).some(hz=>Math.abs(hz-expected)<.01))
  })
}
