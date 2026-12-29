import test from 'node:test'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {SuperWorld,rallyTurn,superRequest,validateTrace,destination,allowedEdit,obstacleMap,occluderMap,controls,safe} from './world.mjs'
import {floor,spawn} from './floor.mjs'
import {hasCapability} from './themes/roles.mjs'

test('origin and upgrade oracle • no cross-site or HTTP admission',async()=>{
  const url='https://hotel.example/api/super/world'
  assert.equal((await superRequest(new Request(url),{})).status,426)
  const req=origin=>new Request(url,{headers:{Upgrade:'websocket',Origin:origin}})
  assert.equal((await superRequest(req('https://other.example'),{})).status,403)
  assert.equal((await superRequest(req('https://hotel.example'),{})).status,503)
  const headers=await superRequest(req('https://hotel.example'),{SUPER_WORLD:{
    idFromName:name=>name,get:id=>({fetch:r=>r.headers})
  }})
  assert.equal(headers.get('X-Super-Actor'),null)
})

test('time and sequence oracle • bounded walk succeeds, malformed or impossible trace fails',()=>{
  const p={...spawn,n:0},points=[]
  for(let n=1;n<=50;n++) {
    points.push({n,x:p.x+n*30,y:p.y,ms:150})
    assert.equal(validateTrace(p,points,150*n).n,n)
  }
  assert.equal(validateTrace(p,points,300),null)
  for(const change of [{x:Infinity},{n:0},{y:5000},{ms:-1},{ms:NaN}])
    assert.equal(validateTrace(p,[{...points[0],...change}],500),null)
  assert.equal(validateTrace(p,Array(257).fill(points[0]),10000),null)
  assert.equal(validateTrace({x:200,y:260,n:0},[{x:200,y:180,n:1,ms:300}],300),null)
})

test('floor oracle • cannot cross walls, service door remains walkable, closing arcade locks both routes',()=>{
  const room={},blocked=obstacleMap((k,f)=>room[k]??f)
  assert.equal(blocked(spawn),false)
  const cross=y=>validateTrace({x:-100,y,n:0},[{x:-40,y,n:1,ms:200}],300,blocked)
  assert.equal(cross(1190),null)
  assert.ok(cross(1310))
  room.arcade=true
  assert.equal(cross(1310),null)
  assert.ok(blocked({x:470,y:480}))
  assert.ok(!blocked({x:2700,y:480}))
  assert.ok(!blocked({x:0,y:225}))
})

test('compare-and-swap and shutter oracle • every occupant protects a room, only valid fixtures can mutate',()=>{
  const p=[spawn,{x:-400,y:1200},{x:2000,y:700}]
  for(const key of ['arcade','den']) {
    assert.equal(allowedEdit(key,true,1,1,p),'Room in use')
    assert.equal(allowedEdit(key,false,1,1,p),'')
    assert.equal(allowedEdit(key,true,1,1,[spawn]),'')
  }
  assert.equal(allowedEdit('fridge',{open:true},1,2,p),'Changed by another player')
  assert.ok(allowedEdit('cards',{deck:Array(52).fill(0),index:1},0,0,p))
  assert.ok(allowedEdit('admin',{enabled:true},0,0,p))
  assert.ok(allowedEdit('pool',{balls:[null]},0,0,p))
  assert.ok(allowedEdit('chess',{board:'K'},0,0,p))
  assert.ok(allowedEdit('fridge',{open:true,privateNote:'ignored'},0,0,p))
  assert.equal(allowedEdit('pool',{balls:Array(16).fill(null),racked:true},0,0,p),'')
  // Ball fixture oracle (#30256 M3-NEG-13): the mask carries eleven
  // barrier bits, so 1024 (breakroom) and 2047 are valid shapes and
  // only 2048+ is an invalid fixture; out-of-bounds coordinates,
  // z-height, velocity and stale timestamps are invalid too.
  const ball={x:1450,y:1830,z:0,vx:620,vy:0,vz:54,t:Date.now(),mask:0}
  assert.equal(allowedEdit('ball0',{...ball,mask:1024},0,0,p),'')
  assert.equal(allowedEdit('ball0',{...ball,mask:2047},0,0,p),'')
  for(const bad of [{mask:2048},{x:-9999},{z:221},{vx:801},{t:ball.t-130000}])
    assert.equal(allowedEdit('ball0',{...ball,...bad},0,0,p),'Invalid fixture',JSON.stringify(bad))
})

test('control oracle • shutters require reach and pitch gates cannot close on a body',()=>{
  const control=controls((k,f)=>f)
  const visitor={x:-304,y:1905}
  assert.ok(control.check('arcade',true,spawn,[spawn]))
  assert.equal(control.check('arcade',true,visitor,[visitor]),'')
  const side={x:2020,y:1950},occupant={x:2070,y:1950}
  assert.equal(control.check('gate1w',true,side,[side]),'')
  assert.equal(control.check('gate1w',true,side,[side,occupant]),'Space occupied')
  assert.equal(control.check('gate1w',false,side,[side,occupant]),'')
})

test('interaction oracle • each shared prop requires proximity on the correct side of walls',()=>{
  const controlsHere=controls((k,f)=>f)
  for(const [key,x,y] of [
    ['cards',-1030,3118],['cards',-865,4530],['fridge',446,1715],
    ['pool',407,1310],['chess',550,1700],['music',-1010,3950],['tune',-1100,1980],
  ]) {
    assert.ok(controlsHere.interaction(key,spawn,{}).error,key)
    assert.equal(controlsHere.interaction(key,{x,y},{}).error,undefined,key)
  }
  assert.ok(controlsHere.interaction('fridge',{x:446,y:1870},{}).error)
  assert.ok(controlsHere.interaction('music',{x:-1100,y:1980},1).error)
  assert.ok(allowedEdit('crt',{key:'a'},0,0,[]))
})

test('kick oracle • real pitch and trajectory required, canonical time and rail mask win',()=>{
  const room=controls((k,f)=>f),now=Date.now()
  const player={x:1410,y:1830}
  const shot={x:1450,y:1830,z:0,vx:620,vy:0,vz:54,t:now-1000,mask:0}
  const check=(actor,v,previous,time=now)=>room.interaction('ball0',actor,v,previous,time)
  assert.ok(check(spawn,shot).error)
  assert.ok(check(spawn,{...shot,...spawn}).error)
  assert.ok(check(player,{...shot,vx:799}).error)
  const kick=check(player,shot).value
  assert.equal(kick.t,now)
  assert.equal(kick.mask,1020)
  assert.ok(check(player,shot,kick,now+500).error)
  assert.ok(check(player,{...shot,vz:325,vx:480},kick,now+100).value)
  const north={...shot,x:0,y:175,t:now}
  assert.equal(allowedEdit('ball0',north,0,0,[]),'')
  assert.ok(check({x:0,y:177},north,north).value)
  assert.ok(check(spawn,north,north).error)
  assert.ok(check({x:0,y:177},north,kick).error)
  assert.ok(allowedEdit('ball0',{...north,x:-1999},0,0,[]))
})

test('warehouse address oracle • 4×4 district rules and source proximity agree both ways',()=>{
  const home={x:0,y:0}
  for(let x=0;x<10;x++) for(let y=0;y<10;y++){
    const target={x,y},out=destination(home,{source:home,target})
    if(x%4===3&&y%4===3) {assert.equal(out,null);continue}
    assert.equal(out.x,x*2176-(x%4||y%4?0:112))
    assert.equal(out.y,-y*1792)
    assert.equal(destination(out,{source:target,target:home,returning:true}).x,0)
    assert.equal(destination({...out,y:out.y+310},{source:target,target:home,returning:true}),null)
  }
  assert.equal(destination(home,{source:home,target:{x:-1,y:4}}),null)
})

test('SQLite recovery oracle • two visitors, one revision, chat, restart, stale write, unchanged durable state',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite) return t.skip('Requires Node with built-in sqlite')
  let clock=Date.now()
  t.mock.method(Date,'now',()=>clock)
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>sockets}
  const visitor=user=>{
    let saved={user,at:Date.now(),tokens:35}
    const ws={readyState:1,packets:[],serializeAttachment:a=>saved=structuredClone(a),
      deserializeAttachment:()=>structuredClone(saved),send:v=>ws.packets.push(JSON.parse(v)),
      close:()=>{ws.readyState=3}}
    sockets.push(ws)
    return ws
  }
  let world=new SuperWorld(ctx)
  const post=(s,m)=>world.webSocketMessage(s,JSON.stringify(m))
  const a=visitor('alpha'),b=visitor('beta')
  const hi={type:'hi',syncState:1,key:'a'.repeat(36),name:'Row',id:'forged',avatar:{bad:true},face:-1,moving:true}
  const changed=visitor('beta')
  await post(changed,{...hi,expected:'alpha'})
  assert.equal(changed.readyState,3)
  assert.equal(changed.packets.length,0)
  await post(a,hi)
  await post(b,hi)
  assert.equal(a.packets[0].player.id,'alpha')
  assert.equal(a.packets[0].player.avatar,undefined)
  assert.equal(a.packets[0].player.face,-1)
  assert.equal(a.packets[0].player.moving,true)
  assert.equal(b.packets[0].people[0].id,'alpha')
  assert.equal(b.packets[0].people[0].syncState,'live')
  await post(a,{type:'edit',key:'fridge',rev:0,value:{open:true}})
  assert.equal(a.packets.at(-1).error,'Move closer to the fixture')
  const deck=Array.from({length:52},(_,i)=>i)
  await post(b,{type:'edit',key:'cards',rev:0,value:{deck,index:1}})
  assert.equal(b.packets.at(-1).error,'Move closer to the fixture')
  const points=Array.from({length:12},(_,i)=>({
    x:spawn.x-40*(i+1),y:spawn.y+14*(i+1),n:i+1,ms:166
  }))
  clock+=2000
  for(const ws of [a,b]) {
    await post(ws,{type:'pose',points,catchUp:ws===a,syncState:'stale'})
    assert.equal(ws.packets.at(-1).n,12)
    const observer=ws===a?b:a
    assert.equal(observer.packets.at(-1).player.syncState,ws===a?'offline-authored*':'live')
  }
  await post(a,{type:'pose',points:[],catchUp:true,syncState:'offline-authored*'})
  assert.equal(b.packets.at(-1).player.syncState,'live')
  await post(a,{type:'edit',key:'cards',rev:0,value:{deck,index:1}})
  assert.equal(b.packets.at(-1).rev,1)
  await post(b,{type:'edit',key:'cards',rev:0,value:{deck,index:2}})
  assert.equal(b.packets.at(-1).error,'Changed by another player')
  await post(b,{type:'chat',text:'hello'})
  assert.equal(a.packets.at(-1).text,'hello')
  const {x,y}=points.at(-1)
  await post(a,{type:'pose',points:[{x:x+15,y,n:13,ms:150}]})
  assert.equal(b.packets.at(-1).player.x,x+15)
  world.webSocketClose(a,1000)
  world.webSocketClose(b,1000)
  world=new SuperWorld(ctx)
  const c=visitor('alpha')
  await post(c,hi)
  assert.equal(c.packets[0].state.fridge,undefined)
  assert.equal(c.packets[0].state.cards.value.index,1)
  assert.equal(c.packets[0].player.x,x+15)
  assert.equal(sql.exec("SELECT count(*) AS n FROM events WHERE kind='edit'")[0].n,1)

  // Start from a persisted warehouse checkpoint. New connections join a
  // moving scene with a server time reference, never an invented endpoint.
  sql.exec('INSERT INTO anchors VALUES(?,?,?,?,?)','rider',0,0,0,clock)
  const rider=visitor('rider'),source={x:0,y:0},target={x:101,y:2}
  await post(rider,{...hi,trip:[1,2,3,4,5,6]})
  assert.equal(c.packets.at(-1).player.trip,undefined)
  await post(rider,{type:'trip',phase:'start',source,target,returning:false})
  const event=c.packets.at(-1)
  assert.deepEqual(event.player.trip,[clock,0,0,101*2176,-2*1792,0])
  assert.equal(event.at,clock)
  assert.ok(JSON.stringify(event.player.trip).length<100)
  assert.equal(rider.packets.at(-1).x,0)
  clock+=2000
  const newcomer=visitor('newcomer')
  await post(newcomer,hi)
  const late=newcomer.packets[0]
  assert.deepEqual(late.people.find(q=>q.id==='rider').trip,event.player.trip)
  assert.equal(late.at-event.at,2000)
  clock+=4000
  await post(rider,{type:'trip',phase:'finish'})
  assert.equal(rider.packets.at(-1).x,101*2176)
  assert.equal(c.packets.at(-1).player.trip,undefined)
  assert.equal(c.packets.at(-1).player.y,-2*1792)
  await post(rider,{type:'trip',phase:'start',source:target,target:source,returning:true})
  assert.equal(c.packets.at(-1).player.trip[5],1)
  await post(rider,{type:'trip',phase:'cancel'})
  assert.equal(c.packets.at(-1).player.trip,undefined)
  assert.equal(c.packets.at(-1).player.x,101*2176)
  const log=sql.exec("SELECT payload FROM events WHERE kind='trip' ORDER BY seq").map(row=>JSON.parse(row.payload))
  assert.deepEqual(log.map(e=>e.phase),['start','finish','start','cancel'])
  assert.deepEqual(log[0].trip,event.player.trip)

  // Adaptive sparse bypass oracle (#27718 / #27744): a single mover in a room
  // of >=4 sockets publishes immediately with zero timer delay (world.frame===null).
  const mover=visitor('walker')
  await post(mover,{...hi,batch:1,syncState:1})
  for(const n of [1,2]){
    clock+=150
    await post(mover,{type:'pose',points:[{x:spawn.x+n,y:spawn.y,n,ms:150}]})
    assert.equal(mover.packets.at(-1).type,'ack')
    assert.equal(mover.packets.at(-1).n,n)
  }
  assert.equal(world.frame??null,null)
  assert.deepEqual(sql.exec("SELECT payload FROM events WHERE kind='pose' AND actor='walker' ORDER BY seq")
    .map(row=>JSON.parse(row.payload).player.x),[spawn.x+1,spawn.x+2])
  assert.equal(sql.exec("SELECT n FROM anchors WHERE id='walker'")[0].n,2)
  const observer=visitor('observer')
  await post(observer,{...hi,batch:1,syncState:1})
  assert.equal(world.frame??null,null)
  assert.deepEqual(observer.packets.map(m=>m.type),['welcome','ack'])
  assert.equal(observer.packets[0].people.find(q=>q.id==='walker').x,spawn.x+2)
  assert.equal(observer.packets[0].people.find(q=>q.id==='walker').syncState,'live')
  assert.deepEqual(c.packets.slice(-3).map(m=>m.player.id),['walker','walker','observer'])

  // Crowded burst grouping oracle (#27744): >=4 distinct active movers within
  // ACTIVE_MOVER_WINDOW_MS coalesce SQLite commits and peer frames cleanly.
  const g1=visitor('g1'),g2=visitor('g2'),g3=visitor('g3'),g4=visitor('g4')
  for(const g of [g1,g2,g3,g4])await post(g,{...hi,batch:1,commit:1,syncState:1})
  const move=(ws,n)=>post(ws,{type:'pose',points:[{x:spawn.x+n,y:spawn.y,n,ms:150}]})
  const acks=ws=>ws.packets.filter(m=>m.type==='ack').map(m=>m.n)
  const commits=()=>sql.exec("SELECT actor FROM events WHERE kind='pose' AND actor IN ('g1','g2','g3','g4') ORDER BY seq").map(row=>row.actor)
  // First 3 distinct movers stay below ACTIVE_MOVER_THRESHOLD=4 -> immediate commits
  // Advance past ACTIVE_MOVER_WINDOW_MS (1500 ms) so prior walker move has aged out.
  clock+=1600
  await move(g1,1)
  await move(g2,1)
  await move(g3,1)
  assert.deepEqual(acks(g1),[0,1])
  assert.deepEqual(commits(),['g1','g2','g3'])
  // 4th distinct mover crosses threshold -> opens grouped commit batch
  await move(g4,1)
  assert.equal(world.commits.moves.size,1)
  await move(g1,2)
  assert.equal(world.commits.moves.size,2)
  // Same-socket second move while g4 is in world.commits.moves flushes predecessor batch [g4, g1].
  await move(g4,2)
  assert.equal(world.commits.moves.size,1)
  assert.deepEqual(acks(g4),[0,1])
  assert.deepEqual(acks(g1),[0,1,2])
  assert.deepEqual(commits(),['g1','g2','g3','g4','g1'])
  await post(observer,{type:'chat',text:'ready'})
  assert.deepEqual(acks(g4),[0,1,2])
  assert.deepEqual(commits(),['g1','g2','g3','g4','g1','g4'])
  assert.equal(sql.exec("SELECT n FROM anchors WHERE id='g1'")[0].n,2)
  assert.deepEqual(observer.packets.slice(-2).map(m=>m.type),['poses','chat'])
  assert.deepEqual(observer.packets.at(-2).players.map(p=>p.id),['g4','g1','g4'])
  // Fault rollback oracle on grouped commits
  await move(g2,2)
  await move(g3,2)
  ctx.storage.transactionSync=()=>{throw Error('Storage unavailable')}
  assert.throws(()=>world.commitPoses(),/Storage unavailable/)
  assert.deepEqual(commits(),['g1','g2','g3','g4','g1','g4'])
  assert.deepEqual(acks(g2),[0,1])
  assert.equal(g2.readyState,3)
  assert.equal(g3.readyState,3)
})

test('motion frame oracle • adaptive sparse bypass, 5ms frame window, mixed protocols, barriers, stale timer, bounded order and idle peers',t=>{
  const timers=[],delays=[]
  t.mock.method(globalThis,'setTimeout',(fn,ms)=>{
    delays.push(ms)
    timers.push(fn)
    return timers.length
  })
  t.mock.method(globalThis,'clearTimeout',()=>{})
  const sockets=[]
  function add(id,batch=1){
    const player=id?{id,x:0}:null
    const ws={readyState:1,packets:[],deserializeAttachment:()=>({player,batch}),
      send:s=>ws.packets.push(JSON.parse(s)),close:()=>{ws.readyState=3}}
    sockets.push(ws)
    return ws
  }
  const world=Object.create(SuperWorld.prototype)
  world.ctx={getWebSockets:()=>sockets}
  world.record=()=>{}
  world.recentMovers=new Map()
  const a=add('a'),b=add('b')
  world.queuePose(a,{id:'a',x:1})
  const firstFrame=b.packets.pop()
  assert.equal(firstFrame.type,'poses')
  assert.equal(firstFrame.players[0].x,1)
  assert.equal(firstFrame.players[0].syncState,undefined)
  assert.equal(timers.length,0)
  const legacy=add('old',0),idle=add(null),c=add('c'),d=add('d')
  // Fewer than 4 distinct active movers still publish immediately (0 timers),
  // sending poses to batch:1 sockets and pose to legacy batch:0 sockets.
  world.queuePose(a,{id:'a',x:2})
  world.queuePose(b,{id:'b',x:10})
  world.queuePose(c,{id:'c',x:11})
  assert.equal(timers.length,0)
  assert.equal(d.packets.length,3)
  assert.ok(d.packets.every(m=>m.type==='poses'))
  assert.ok(legacy.packets.slice(-3).every(m=>m.type==='pose'))
  // 4th distinct active mover activates adaptive 5ms frame window (ADAPTIVE_FRAME_MIN_MS=5).
  d.packets.length=0
  world.queuePose(d,{id:'d',x:12})
  assert.equal(delays.at(-1),5)
  const first={id:'a',x:3}
  world.queuePose(a,first)
  first.x=4
  world.queuePose(b,{id:'b',x:20})
  world.queuePose(a,first)
  assert.equal(c.packets.length,2) // buffered while frame open
  world.publish({type:'chat',text:'hello'})
  assert.deepEqual(c.packets.slice(-2).map(m=>m.type),['poses','chat'])
  assert.deepEqual(c.packets.at(-2).players.map(p=>p.x),[12,3,20,4])
  assert.deepEqual(legacy.packets.slice(-4).map(m=>m.type),['pose','pose','pose','chat'])
  world.queuePose(a,{id:'a',x:5})
  timers[0]() // obsolete callback must not deliver a subsequent frame
  assert.equal(c.packets.at(-1).type,'chat')
  timers[1]()
  assert.equal(c.packets.at(-1).players[0].x,5)
  for(let x=6;x<=101;x++)world.queuePose(a,{id:'a',x})
  assert.equal(c.packets.at(-1).players.length,96)
  assert.equal(c.packets.at(-1).players.at(-1).x,101)
  assert.equal(world.frame,null)
  world.queuePose(a,{id:'a',x:102})
  world.webSocketClose(a,1000)
  assert.deepEqual(c.packets.slice(-2).map(m=>m.type),['poses','leave'])
  assert.equal(idle.packets.length,0)
  // >=32 active movers escalate adaptive window to 5ms.
  const now=Date.now()
  for(let i=0;i<32;i++)world.recentMovers.set('m'+i,now)
  world.queuePose(a,{id:'a',x:103})
  assert.equal(delays.at(-1),5)
})

async function browserRoom(t,owner='guest') {
  const {connect}=await import('./sync.mjs')
  const browser=new EventTarget(),sockets=[]
  class Socket {
    constructor(url){this.url=url;this.sent=[];this.readyState=0;sockets.push(this)}
    send(msg){this.sent.push(JSON.parse(msg))}
    close(){this.readyState=3;this.onclose?.({code:1000})}
    receive(data){this.onmessage({data:JSON.stringify(data)})}
    async join(overrides={}){
      this.readyState=1
      await this.onopen()
      this.receive({type:'welcome',player:{...spawn,id:this.sent[0].expected},n:0,state:{},people:[{...spawn,id:'other'}],...overrides})
    }
  }
  const originals={}
  for(const [key,value] of Object.entries({
    window:browser,location:{href:'https://hotel.example/super'},navigator:{onLine:true},WebSocket:Socket
  })) {
    originals[key]=Object.getOwnPropertyDescriptor(globalThis,key)
    Object.defineProperty(globalThis,key,{configurable:true,value})
  }
  let sync
  t.after(()=>{
    sync?.stop()
    for(const [key,desc] of Object.entries(originals)) {
      if(desc) Object.defineProperty(globalThis,key,desc)
      else delete globalThis[key]
    }
  })
  const player={...spawn,name:'Row'},events={}
  sync=connect({player,owner:()=>owner,local:(k,d)=>k==='visitor.v1'?'b'.repeat(36):d,save(){},say(text){events.notice=text},
    onClose(fn){events.unsubscribe=fn},recover(fn){events.corrected=fn}})
  return {browser,sockets,player,sync,events}
}

test('first hello oracle • browser scope matches the Worker actor and a different account cannot receive queued moves',async t=>{
  const owner='u-'+'7'.repeat(64)
  const {sockets,player,sync,events}=await browserRoom(t,owner)
  const req=new Request('https://hotel.example/api/super/world',{headers:{Upgrade:'websocket',Origin:'https://hotel.example'}})
  const headers=await superRequest(req,{SUPER_WORLD:{
    idFromName:name=>name,get:()=>({fetch:r=>r.headers})
  }},owner)
  const ws=sockets[0]
  player.x+=20
  sync.pose()
  await ws.join({player:{...spawn,id:'u-'+'9'.repeat(32)}})
  assert.equal(ws.sent[0].expected,headers.get('X-Super-Actor'))
  assert.ok(!JSON.stringify(ws.sent).includes(owner))
  assert.equal(ws.sent.length,1)
  assert.equal(ws.readyState,3)
  assert.match(events.notice,/Account changed/)
  assert.equal(sync.online(),false)
  assert.equal(player.x,spawn.x+20)
})

test('recovery consent oracle • a second connection cannot retry a rejected trace or discard local changes',async t=>{
  const {browser,sockets,player,sync,events}=await browserRoom(t)
  const first=sockets[0]
  await first.join()
  player.x+=32
  sync.pose()
  first.receive({type:'recover',...spawn,n:0})
  const confirm=events.corrected
  player.x+=48
  player.game='lanterns'
  sync.pose()
  sync.write('fridge',{open:true})
  navigator.onLine=false
  browser.dispatchEvent(new Event('offline'))
  assert.equal(confirm(),false)
  navigator.onLine=true
  browser.dispatchEvent(new Event('online'))
  const second=sockets[1]
  assert.equal(confirm(),false)
  await second.join()
  second.receive({type:'ack',...spawn,n:0})
  assert.equal(second.sent.length,1)
  assert.equal(second.sent[0].game,undefined)
  assert.equal(sync.validating(),false)
  assert.equal(sync.online(),false)
  assert.equal(sync.read('fridge').open,true)
  assert.equal(player.x,spawn.x+80)
  navigator.onLine=false
  browser.dispatchEvent(new Event('offline'))
  navigator.onLine=true
  browser.dispatchEvent(new Event('online'))
  const third=sockets[2]
  await third.join({player:{...spawn,x:spawn.x-15,id:player.id},n:7,state:{fridge:{rev:2,value:{open:false}}}})
  assert.equal(events.corrected,confirm)
  assert.equal(sync.online(),false)
  assert.equal(player.x,spawn.x+80)
  assert.equal(confirm(),true)
  assert.equal(player.x,spawn.x-15)
  assert.equal(sync.read('fridge').open,false)
  assert.equal(sync.online(),true)
  player.x++
  sync.pose()
  assert.equal(third.sent.at(-1).points[0].n,8)
  assert.equal(confirm(),false)
  assert.equal(player.x,spawn.x-14)
})

test('browser transport oracle • cached peers, observer teardown, offline trace and confirmation before correction',async t=>{
  const {browser,sockets,player,sync,events}=await browserRoom(t)
  const changes=[]
  const id='g-'+createHash('sha256').update('guest:'+'b'.repeat(36)).digest('hex').slice(0,32)
  let ws=sockets[0]
  assert.equal(ws.url.protocol,'wss:')
  await ws.join()
  assert.equal(ws.sent[0].expected,id)
  assert.equal(player.id,id)
  assert.equal(ws.sent[0].batch,1)
  ws.receive({type:'poses',players:[{id:'other',x:5},{id,x:-99},{id:'other',x:9}]})
  assert.deepEqual(sync.people(),[{id:'other',x:9}])
  assert.equal(player.x,spawn.x)
  sync.watch('fridge',v=>changes.push(v))
  sync.write('fridge',{open:true})
  assert.equal(changes[0].open,true)
  events.unsubscribe()
  ws.receive({type:'edit',key:'fridge',value:{open:false},rev:2})
  assert.equal(sync.read('fridge').open,false)
  assert.equal(changes.length,1)
  assert.equal(sync.writable('fridge'),true)
  sync.write('fridge',{open:true})
  assert.equal(sync.writable('fridge'),false)
  navigator.onLine=false
  browser.dispatchEvent(new Event('offline'))
  sync.write('fridge',{open:false})
  assert.equal(sync.read('fridge').open,false)
  assert.equal(sync.online(),false)
  assert.equal(sync.people()[0].id,'other')
  assert.equal(sync.people()[0].syncState,'stale')
  player.x+=400
  sync.pose()
  navigator.onLine=true
  browser.dispatchEvent(new Event('online'))
  ws=sockets[1]
  await ws.join()
  assert.equal(ws.sent[0].expected,id)
  assert.equal(ws.sent.at(-1).points[0].x,player.x)
  assert.equal(sync.validating(),true)
  assert.equal(sync.online(),false)
  assert.equal(sync.chat('hold'),false)
  assert.equal(sync.rallyInput({}),false)
  ws.receive({type:'ack',...spawn,n:0})
  assert.equal(sync.online(),false)
  ws.receive({type:'recover',...spawn,n:0})
  assert.equal(sync.validating(),false)
  assert.equal(sync.online(),false)
  assert.equal(player.x,spawn.x+400)
  sync.write('fridge',{open:true})
  ws.receive({type:'edit',key:'fridge',rev:3,value:{open:false}})
  ws.receive({type:'leave',id:'other'})
  assert.equal(sync.people().length,1)
  assert.equal(sync.read('fridge').open,true)
  events.corrected()
  assert.equal(sync.people().length,0)
  assert.equal(sync.read('fridge').open,false)
  assert.equal(sync.online(),true)
  assert.equal(player.x,spawn.x)

  // A valid path can rejoin silently, but only after the authority has
  // acknowledged both the original batch and any tail sampled while waiting.
  navigator.onLine=false
  browser.dispatchEvent(new Event('offline'))
  player.x+=1
  sync.pose()
  navigator.onLine=true
  browser.dispatchEvent(new Event('online'))
  ws=sockets[2]
  await ws.join()
  assert.equal(sync.online(),false)
  assert.equal(sync.writable('cards'),false)
  ws.receive({type:'ack',...spawn,n:0})
  assert.equal(ws.sent.at(-1).catchUp,true)
  const first=ws.sent.at(-1).points.at(-1)
  player.x+=2
  sync.pose()
  ws.receive({type:'ack',...first})
  assert.equal(sync.validating(),true)
  assert.equal(sync.online(),false)
  const last=ws.sent.at(-1).points.at(-1)
  assert.equal(ws.sent.at(-1).catchUp,true)
  assert.equal(last.x,player.x)
  assert.ok(last.n>first.n)
  ws.receive({type:'ack',...last})
  assert.equal(sync.validating(),false)
  assert.equal(sync.online(),true)
  ws.receive({type:'pose',at:20000,player:{id:'other',x:0,y:0,trip:[18000,0,0,2176,0,0]}})
  const passenger=sync.people()[0]
  assert.ok(passenger.x>0&&passenger.x<2176)
  assert.ok(passenger.ride.t>=2)
  navigator.onLine=false
  browser.dispatchEvent(new Event('offline'))
  assert.equal(sync.people()[0].trip,undefined)
  assert.equal(sync.people()[0].ride,undefined)
  assert.equal(sync.people()[0].syncState,'stale')
})

test('rally lease oracle • only the active player scores, a timeout releases the same side',()=>{
  const claim={side:'a',a:0,b:0,round:0,turn:'one',until:39000}
  assert.ok(rallyTurn(null,claim,'one',1000))
  assert.ok(!rallyTurn(null,claim,'two',1000))
  const next={side:'b',a:1,b:0,round:1,turn:'',until:0}
  assert.ok(!rallyTurn(claim,next,'two',2000))
  assert.ok(!rallyTurn(claim,{...next,b:5},'one',2000))
  assert.ok(rallyTurn(claim,next,'one',2000))
  assert.ok(!rallyTurn(claim,next,'one',40000))
  assert.ok(rallyTurn(claim,{...claim,turn:'two',until:78000},'two',40000))
})

test('warehouse passage oracle (#27723) • same visitor walks through [-60,60] and kicks north of y=220; sub-8px wall crossing denied',()=>{
  const blocked=obstacleMap(()=>false)
  assert.equal(blocked({x:200,y:215}),true)
  assert.equal(blocked({x:0,y:215}),false)
  assert.equal(blocked({x:200,y:100}),false)
  const ctrl=controls((k,f)=>f),now=Date.now()
  // Sub-8px crossing through y=220 divider outside [-60,60] MUST fail!
  assert.ok(ctrl.reachable({x:200,y:219},{x:200,y:221})===false)
  assert.equal(ctrl.reachable({x:0,y:219},{x:0,y:221}),true)
  // Same visitor kicks ball north past y=220, walks through passage, kicks again
  const ball0={x:0,y:230,z:0,vx:0,vy:-620,vz:54,t:now-100,mask:0}
  const southKick=ctrl.interaction('ball0',{x:0,y:260},ball0,ball0,now)
  assert.ok(southKick.value)
  const crossed=validateTrace({x:0,y:260,n:0},[{x:0,y:180,n:1,ms:300}],300,blocked)
  assert.ok(crossed)
  const ballNorth={x:0,y:175,z:0,vx:620,vy:0,vz:54,t:now,mask:0}
  assert.ok(ctrl.interaction('ball0',crossed,ballNorth,ballNorth,now).value)
  assert.ok(ctrl.interaction('ball0',{x:200,y:219},{...ballNorth,x:200,y:221},null,now).error)
})

test('S3.20/S3.22/S5.12/scaleClass oracle • interest filtering, warehouse AOI, wire syncState, achievements issuer & forged role/badge rejection',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
  const world=new SuperWorld(ctx)
  const mk=user=>{
    let a={user,tokens:35,at:clock}
    const ws={readyState:1,packets:[],close:code=>{ws.code=code;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),serializeAttachment:x=>a=structuredClone(x),
      deserializeAttachment:()=>structuredClone(a)}
    sockets.push(ws)
    return ws
  }
  const u1='u-'+'1'.repeat(32),u2='u-'+'2'.repeat(32),u3='u-'+'3'.repeat(32)
  const a=mk(u1),b=mk(u2),w=mk(u3)
  await world.webSocketMessage(a,JSON.stringify({type:'hi',key:'a'.repeat(36),syncState:1,batch:1,scaleClass:'large',role:'curator',badge:{id:'arcade_champion',title:'FORGED'}}))
  assert.equal(a.packets[0].player.scaleClass,'large')
  assert.equal(a.packets[0].player.role,undefined)
  assert.equal(a.packets[0].player.badge,undefined)
  assert.equal(a.packets[0].player.syncState,'live')
  assert.equal(a.packets[0].state.rallyScores.syncState,'live')

  // Subscribe b strictly to Warehouse AOI box [5000..6000, -6000..-5000]
  await world.webSocketMessage(b,JSON.stringify({type:'hi',key:'b'.repeat(36),syncState:1,batch:1,interest:{rooms:['Warehouse'],aoi:{x1:5000,y1:-6000,x2:6000,y2:-5000},topics:['pose','chat']}}))
  assert.equal(b.packets[0].people.length,0)
  // Place w in Warehouse inside b's AOI
  sql.exec('INSERT INTO anchors VALUES(?,?,?,?,?)',u3,5500,-5500,0,clock)
  await world.webSocketMessage(w,JSON.stringify({type:'hi',key:'c'.repeat(36),syncState:1,batch:1,scaleClass:'bogus'}))
  assert.equal(w.packets[0].player.scaleClass,'medium')
  const bSawW=b.packets.some(m=>m.type==='pose'&&m.player?.id===u3)
  const bSawA=b.packets.some(m=>m.type==='pose'&&m.player?.id===u1)
  assert.equal(bSawW,true)
  assert.equal(bSawA,false)
  // a's chat in Reception must NOT leak to b subscribed to Warehouse AOI
  const bBefore=b.packets.length
  await world.webSocketMessage(a,JSON.stringify({type:'chat',text:'reception only'}))
  assert.equal(b.packets.length,bBefore)
  // Server-issued reception_greeter achievement granted on accepted signed-in chat
  assert.equal(world.hasAchievement(u1,'reception_greeter',clock),true)
  assert.equal(world.issueAchievement(u1,'pool_master',{now:clock}),null)
  await world.webSocketMessage(a,JSON.stringify({type:'achievement-display',achievementId:'arcade_champion'}))
  assert.ok(a.packets.at(-1).error)
  await world.webSocketMessage(a,JSON.stringify({type:'achievement-display',achievementId:'reception_greeter'}))
  assert.equal(a.packets.at(-1).badge.id,'reception_greeter')
  // Verify occupancy checks remain UNFILTERED despite a subscribing only to Warehouse!
  await world.webSocketMessage(a,JSON.stringify({type:'subscribe',rooms:['Warehouse']}))
  const beforeShutter=a.packets.length
  await world.webSocketMessage(a,JSON.stringify({type:'edit',key:'arcade',rev:0,value:true}))
  assert.ok(a.packets.at(-1).error)
  assert.equal(a.packets.length>beforeShutter,true)
  // Reject invalid subscribe payload
  await world.webSocketMessage(a,JSON.stringify({type:'subscribe',aoi:{x:0,y:0,r:999999}}))
  assert.ok(a.packets.at(-1).error)
  // Unfiltered peer w (syncState:1, batch:1) receives valid pose syncState inside poses frame
  const bPose=await world.webSocketMessage(b,JSON.stringify({type:'pose',points:[{x:spawn.x+10,y:spawn.y,n:1,ms:150}]}))
  assert.equal(bPose,undefined)
  assert.ok(w.packets.some(m=>m.type==='poses'&&m.players?.some(p=>p.id===u2&&p.syncState==='live')))
})

test('real connect()+SuperWorld+SQLite oracle (#27721, #27722, #27782) • both-direction scope mismatch, reload shutter refusal, Stay offline across sockets, and valid suffix commit',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  const {connect}=await import('./sync.mjs')
  const {setTimeout:wait}=await import('node:timers/promises')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const serverSockets=[]
  const ctx={storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>serverSockets.filter(s=>s.readyState===1)}
  const world=new SuperWorld(ctx)
  let nextServerUser=null
  const browser=new EventTarget()
  const store=new Map()
  const sockets=[]
  class BridgedSocket{
    constructor(){
      this.readyState=1;this.bufferedAmount=0;this.sent=[];sockets.push(this)
      let att={user:nextServerUser,tokens:35,at:Date.now()}
      const serverWs={
        readyState:1,
        send:raw=>queueMicrotask(()=>{if(this.readyState===1)this.onmessage?.({data:raw})}),
        close:(code=1000,reason='')=>{
          if(serverWs.readyState===3)return
          serverWs.readyState=3;this.readyState=3
          queueMicrotask(()=>this.onclose?.({code,reason}))
        },
        serializeAttachment:x=>{att=structuredClone(x)},
        deserializeAttachment:()=>structuredClone(att),
      }
      this.serverWs=serverWs
      serverSockets.push(serverWs)
      queueMicrotask(()=>this.onopen?.())
    }
    send(raw){this.sent.push(JSON.parse(raw));void world.webSocketMessage(this.serverWs,raw)}
    close(code=1000){this.serverWs.close(code,'left')}
  }
  const originals={}
  for(const [k,v] of Object.entries({window:browser,location:{href:'https://hotel.example/try/super/'},navigator:{onLine:true},WebSocket:BridgedSocket})){
    originals[k]=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{configurable:true,value:v})
  }
  const until=async(fn,ms=1500)=>{
    const end=Date.now()+ms
    while(!fn()&&Date.now()<end)await wait(5)
  }
  const activeSyncs=[]
  t.after(()=>{
    for(const s of activeSyncs)s.stop()
    for(const [k,d] of Object.entries(originals))if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
  })

  const save=(k,v)=>store.set(k,JSON.stringify(v))
  const local=(k,f)=>store.has(k)?JSON.parse(store.get(k)):f
  const boot=async owner=>{
    let revoked=0,confirm=null
    const player={...spawn,name:'Cedar'}
    const sync=connect({player,owner:()=>owner,local,save,say(){},onClose(){},accountChanged(){revoked++},recover(fn){confirm=fn}})
    activeSyncs.push(sync)
    return {player,sync,get revoked(){return revoked},get confirm(){return confirm}}
  }

  // #27721 Direction 1: guest offline cache -> signed-in cookie before first welcome -> 4002, zero rows, revoke()
  nextServerUser='u-'+'1'.repeat(32)
  const d1=await boot('guest')
  await until(()=>d1.revoked===1)
  assert.equal(d1.revoked,1)
  assert.equal(d1.sync.online(),false)
  assert.equal(sql.exec('SELECT count(*) n FROM anchors')[0].n,0)
  assert.equal(sql.exec('SELECT count(*) n FROM events')[0].n,0)
  d1.sync.stop()

  // #27721 Direction 2: signed-in offline cache -> guest cookie before first welcome -> 4002, zero rows, revoke()
  store.clear()
  nextServerUser=null
  const d2=await boot('u-'+'7'.repeat(64))
  await until(()=>d2.revoked===1)
  assert.equal(d2.revoked,1)
  assert.equal(d2.sync.online(),false)
  assert.equal(sql.exec('SELECT count(*) n FROM anchors')[0].n,0)
  assert.equal(sql.exec('SELECT count(*) n FROM events')[0].n,0)
  d2.sync.stop()

  // #27782 + #27722: valid offline reload commits suffix into SQLite; Stay offline & hold===true persist across sockets & reload
  const acct='u-'+'8'.repeat(64)
  const matchActor='u-'+createHash('sha256').update('super:'+acct).digest('hex').slice(0,32)
  store.clear()
  nextServerUser=matchActor
  const live1=await boot(acct)
  await until(()=>live1.sync.online())
  assert.equal(live1.sync.online(),true)
  navigator.onLine=false;browser.dispatchEvent(new Event('offline'))
  await wait(40)
  live1.player.x+=3;live1.sync.pose()
  await wait(40)
  live1.player.x+=3;live1.sync.pose()
  browser.dispatchEvent(new Event('pagehide'))
  live1.sync.stop()
  // Reload from saved room.v1 and reconnect online -> suffix validates & commits!
  navigator.onLine=true
  const live2=await boot(acct)
  await until(()=>live2.sync.online())
  assert.equal(live2.sync.online(),true)
  assert.equal(sql.exec('SELECT x FROM anchors WHERE id=?',matchActor)[0].x,spawn.x+6)
  assert.equal(live2.sync.syncState('fridge'),'live')
  // Check Stay offline refusal across multiple sockets + hold===true reload
  navigator.onLine=false;browser.dispatchEvent(new Event('offline'))
  live2.player.x+=9999;live2.sync.pose()
  browser.dispatchEvent(new Event('pagehide'))
  live2.sync.stop()
  navigator.onLine=true
  const live3=await boot(acct)
  await until(()=>typeof live3.confirm==='function')
  assert.equal(live3.sync.online(),false)
  const holdConfirm=live3.confirm
  assert.equal(typeof holdConfirm,'function')
  // Drop Socket & reconnect after advancing server anchor -> Stay offline preserved, confirm resets to newest pose
  sql.exec('UPDATE anchors SET x=?,n=7 WHERE id=?',spawn.x-15,matchActor)
  navigator.onLine=false;browser.dispatchEvent(new Event('offline'))
  assert.equal(holdConfirm(),false)
  navigator.onLine=true;browser.dispatchEvent(new Event('online'))
  await until(()=>holdConfirm()===true)
  assert.equal(live3.confirm,holdConfirm)
  assert.equal(live3.player.x,spawn.x-15)
  assert.equal(live3.sync.online(),true)
  live3.sync.stop()
})

test('adaptive batching & hi.batch=1 protocol oracle (#27718/#27744) • 32-mover burst tracks all movers, escalates to 5ms, emits zero pose frames to batch:1',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  const timers=[],delays=[]
  t.mock.method(globalThis,'setTimeout',(fn,ms)=>{delays.push(ms);timers.push(fn);return timers.length})
  t.mock.method(globalThis,'clearTimeout',()=>{})
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>{db.exec('BEGIN');try{const r=fn();db.exec('COMMIT');return r}catch(e){db.exec('ROLLBACK');throw e}}},
    getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
  const world=new SuperWorld(ctx)
  const mk=i=>{
    let a={user:`u-${i.toString(16).padStart(32,'0')}`,tokens:35,at:clock}
    const ws={readyState:1,packets:[],close:()=>{ws.readyState=3},
      send:v=>ws.packets.push(JSON.parse(v)),
      serializeAttachment:v=>a=structuredClone(v),
      deserializeAttachment:()=>structuredClone(a)}
    sockets.push(ws)
    return ws
  }
  const peers=Array.from({length:32},(_,i)=>mk(i+1))
  for(let i=0;i<peers.length;i++){
    await world.webSocketMessage(peers[i],JSON.stringify({type:'hi',key:'d'.repeat(36),batch:1,commit:1}))
  }
  for(const ws of peers)ws.packets.length=0
  clock+=300
  for(let i=0;i<peers.length;i++){
    await world.webSocketMessage(peers[i],JSON.stringify({type:'pose',points:[{x:spawn.x+1,y:spawn.y,n:1,ms:150}]}))
  }
  world.flushPoses()
  assert.equal(world.recentMovers.size,32)
  assert.ok(delays.includes(2),`expected COMMIT_MS delay in ${JSON.stringify(delays)}`)
  assert.equal(delays.includes(3),false,`unexpected extra 3ms timer in ${JSON.stringify(delays)}`)
  // Round 1 (cold ramp): movers 1..3 flush immediately (3 frames), movers 4..32 (29) commit in one transaction and emit immediately (1 frame) -> 4 total poses, 0 pose!
  for(const ws of peers){
    const poseCount=ws.packets.filter(m=>m.type==='pose').length
    const posesCount=ws.packets.filter(m=>m.type==='poses').length
    assert.equal(poseCount,0)
    assert.ok(posesCount>=1&&posesCount<=4,`expected <=4 batched poses on cold ramp, got ${posesCount}`)
    for(const m of ws.packets.filter(p=>p.type==='poses')){
      assert.ok(m.players.every(p=>p.syncState===undefined))
    }
    ws.packets.length=0
  }
  // Round 2 (warm burst, active===32): all 32 movers coalesce into 1 batched poses frame with zero extra 3ms timer.
  clock+=150
  delays.length=0
  for(let i=0;i<peers.length;i++){
    await world.webSocketMessage(peers[i],JSON.stringify({type:'pose',points:[{x:spawn.x+2,y:spawn.y,n:2,ms:150}]}))
  }
  world.flushPoses()
  assert.deepEqual(delays,[2])
  for(const ws of peers){
    assert.equal(ws.packets.filter(m=>m.type==='pose').length,0)
    const posesCount=ws.packets.filter(m=>m.type==='poses').length
    assert.equal(posesCount,1,`expected 1 batched poses frame on warm round, got ${posesCount}`)
  }
})

test('S3.20 fixtureMeta, F1 reception_greeter, F5 revoked badge & #27723 non-finite reachable oracle',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>{db.exec('BEGIN');try{const r=fn();db.exec('COMMIT');return r}catch(e){db.exec('ROLLBACK');throw e}}},
    getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
  const world=new SuperWorld(ctx)
  const mk=user=>{
    let a={user,tokens:35,at:clock}
    const ws={readyState:1,packets:[],close:()=>{ws.readyState=3},
      send:v=>ws.packets.push(JSON.parse(v)),
      serializeAttachment:v=>a=structuredClone(v),
      deserializeAttachment:()=>structuredClone(a)}
    sockets.push(ws)
    return ws
  }
  const u1='u-'+'1'.repeat(32),u2='u-'+'2'.repeat(32),u3='u-'+'3'.repeat(32)
  const a=mk(u1),b=mk(u2),wh=mk(u3)
  await world.webSocketMessage(a,JSON.stringify({type:'hi',key:'a'.repeat(36),batch:1}))
  await world.webSocketMessage(b,JSON.stringify({type:'hi',key:'b'.repeat(36),batch:1}))
  await world.webSocketMessage(wh,JSON.stringify({type:'hi',key:'c'.repeat(36),batch:1,interest:{rooms:['Warehouse']}}))
  // F1: rejected postcard send must NOT grant reception_greeter
  await world.webSocketMessage(a,JSON.stringify({type:'postcard',request:1,op:'send',peer:'bad',body:''}))
  assert.ok(a.packets.at(-1).error)
  assert.equal(world.hasAchievement(u1,'reception_greeter',clock),false)
  // Valid postcard send at Reception desk DOES grant reception_greeter with real cardId worldProof
  await world.webSocketMessage(a,JSON.stringify({type:'postcard',request:2,op:'allow',peer:u2}))
  await world.webSocketMessage(b,JSON.stringify({type:'postcard',request:3,op:'allow',peer:u1}))
  await world.webSocketMessage(a,JSON.stringify({type:'postcard',request:4,op:'send',peer:u2,body:'Welcome!'}))
  assert.equal(world.hasAchievement(u1,'reception_greeter',clock),true)
  const [achRow]=sql.exec("SELECT world_proof FROM achievements WHERE actor=? AND achievement_id='reception_greeter'",u1)
  assert.match(achRow.world_proof,/^[0-9a-f-]{36}$/)
  // F5: equip badge, revoke in SQLite, send valid pose -> badge stops broadcasting immediately
  await world.webSocketMessage(a,JSON.stringify({type:'achievement-display',achievementId:'reception_greeter'}))
  assert.equal(a.packets.at(-1).badge.id,'reception_greeter')
  sql.exec("UPDATE achievements SET revoked=1 WHERE actor=? AND achievement_id='reception_greeter'",u1)
  b.packets.length=0
  clock+=200
  await world.webSocketMessage(a,JSON.stringify({type:'pose',points:[{x:spawn.x+4,y:spawn.y,n:1,ms:200}]}))
  const seenPose=b.packets.find(m=>m.type==='poses')
  assert.ok(seenPose)
  assert.equal(seenPose.players[0].badge,undefined)
  assert.equal(a.deserializeAttachment().player.badge,undefined)
  // S3.20: subscribed includes numeric `at`, rejected hi.interest echoes interest:null,
  // and room-localized edits (tune, cards, fridge, booth0, festival) never leak to Warehouse or far AOI.
  await world.webSocketMessage(wh,JSON.stringify({type:'subscribe',interest:{rooms:['Warehouse']}}))
  assert.equal(wh.packets.at(-1).type,'subscribed')
  assert.equal(wh.packets.at(-1).at,clock)
  const far=mk('u-'+'4'.repeat(32))
  await world.webSocketMessage(far,JSON.stringify({type:'hi',key:'e'.repeat(36),batch:1,interest:{aoi:{x:500000,y:-500000,r:100}}}))
  // Invalid hi.interest echoes interest:null instead of hiding rejection
  const badSub=mk('u-'+'5'.repeat(32))
  await world.webSocketMessage(badSub,JSON.stringify({type:'hi',key:'f'.repeat(36),batch:1,interest:{aoi:{x:0,y:0,r:999999}}}))
  assert.equal(badSub.packets[0].interest,null)
  // Test {interest:null, rooms:['Arcade']} clears interest
  await world.webSocketMessage(wh,JSON.stringify({type:'subscribe',interest:null,rooms:['Arcade']}))
  assert.equal(wh.packets.at(-1).interest,null)
  await world.webSocketMessage(wh,JSON.stringify({type:'subscribe',rooms:['Warehouse']}))
  const whBefore=wh.packets.length,farBefore=far.packets.length
  // Place a in Atrium to edit tune, then Bar for booth0/cards
  sql.exec('UPDATE anchors SET x=-1100,y=1980 WHERE id=?',u1)
  const a2=mk(u1);await world.webSocketMessage(a2,JSON.stringify({type:'hi',key:'a'.repeat(36),batch:1}))
  await world.webSocketMessage(a2,JSON.stringify({type:'edit',key:'tune',rev:0,value:'1...............'}))
  assert.equal(world.state.tune?.value,'1...............')
  sql.exec('UPDATE anchors SET x=446,y=1715 WHERE id=?',u1)
  const a3=mk(u1);await world.webSocketMessage(a3,JSON.stringify({type:'hi',key:'a'.repeat(36),batch:1}))
  await world.webSocketMessage(a3,JSON.stringify({type:'edit',key:'fridge',rev:0,value:{open:true}}))
  assert.equal(world.state.fridge?.value?.open,true)
  sql.exec('UPDATE anchors SET x=-865,y=4520 WHERE id=?',u1)
  const a4=mk(u1);await world.webSocketMessage(a4,JSON.stringify({type:'hi',key:'a'.repeat(36),batch:1}))
  await world.webSocketMessage(a4,JSON.stringify({type:'edit',key:'booth0',rev:0,value:[1,0,0,0]}))
  const deck=Array.from({length:52},(_,i)=>i)
  await world.webSocketMessage(a4,JSON.stringify({type:'edit',key:'cards',rev:0,value:{index:0,deck}}))
  assert.equal(wh.packets.slice(whBefore).filter(m=>m.type==='edit').length,0)
  assert.equal(far.packets.slice(farBefore).filter(m=>m.type==='edit').length,0)
  // #27723: non-finite guards + north wall target + solid fixture reachability preserved
  const ctl=controls((k,f)=>f)
  assert.equal(ctl.reachable({x:200,y:Infinity},{x:200,y:210}),false)
  assert.equal(ctl.reachable({x:200,y:NaN},{x:200,y:210}),false)
  assert.equal(ctl.reachable({x:59,y:215},{x:62,y:215}),false)
  assert.equal(ctl.blocked({x:NaN,y:215}),true)
  assert.equal(ctl.reachable({x:-1310,y:4670},{x:-1310,y:4580}),true)
})

test('mid-handshake welcome owner flip & syncState sanitization oracle (#27721, S3.22)',async t=>{
  const {connect}=await import('./sync.mjs')
  const browser=new EventTarget(),sockets=[]
  let currentOwner='guest'
  class Socket{
    constructor(){this.sent=[];this.readyState=1;sockets.push(this)}
    send(raw){this.sent.push(JSON.parse(raw))}
    close(){this.readyState=3;this.onclose?.({code:1000})}
    receive(data){this.onmessage({data:JSON.stringify(data)})}
  }
  const originals={}
  for(const [k,v] of Object.entries({window:browser,location:{href:'https://hotel.example/super'},navigator:{onLine:true},WebSocket:Socket})){
    originals[k]=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{configurable:true,value:v})
  }
  let revoked=0
  const player={...spawn,name:'Flip'}
  const sync=connect({player,owner:()=>currentOwner,local:(k,d)=>k==='visitor.v1'?'b'.repeat(36):d,save(){},say(){},onClose(){},accountChanged(){revoked++},recover(){}})
  t.after(()=>{
    sync.stop()
    for(const [k,d] of Object.entries(originals))if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
  })
  const ws=sockets[0]
  await ws.onopen()
  currentOwner='u-'+'9'.repeat(64)
  ws.receive({type:'welcome',player:{...spawn,id:ws.sent[0].expected},n:0,state:{},people:[{...spawn,id:'other',syncState:'bogus'}]})
  assert.equal(revoked,1)
  assert.equal(sync.online(),false)
  assert.equal(sync.people().length,0)

  // Verify incoming bogus syncState on pose/poses is stripped on a normal session
  currentOwner='guest'
  let revoked2=0
  const sync2=connect({player:{...spawn,name:'Ok'},owner:()=>currentOwner,local:(k,d)=>k==='visitor.v1'?'c'.repeat(36):d,save(){},say(){},onClose(){},accountChanged(){revoked2++},recover(){}})
  try{
    const ws2=sockets[1]
    await ws2.onopen()
    ws2.receive({type:'welcome',player:{...spawn,id:ws2.sent[0].expected},n:0,state:{},people:[]})
    ws2.receive({type:'pose',player:{...spawn,id:'p1',syncState:'bogus'}})
    ws2.receive({type:'poses',players:[null,'bad',{...spawn,id:'p2',syncState:'bogus'}]})
    assert.equal(revoked2,0)
    assert.equal(sync2.people().find(q=>q.id==='p1').syncState,undefined)
    assert.equal(sync2.people().find(q=>q.id==='p2').syncState,undefined)
  }finally{sync2.stop()}
})

test('R3 mixed batch:1+batch:0, arcadeLineup/music/arcade AOI & revoked chat badge oracle',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>{db.exec('BEGIN');try{const r=fn();db.exec('COMMIT');return r}catch(e){db.exec('ROLLBACK');throw e}}},
    getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
  const world=new SuperWorld(ctx)
  const mk=(i,user=null)=>{
    let a={user,tokens:35,at:clock}
    const ws={readyState:1,packets:[],close:()=>{ws.readyState=3},
      send:v=>ws.packets.push(JSON.parse(v)),
      serializeAttachment:v=>a=structuredClone(v),
      deserializeAttachment:()=>structuredClone(a)}
    sockets.push(ws)
    return ws
  }
  // Mixed 94 batch:1 + 2 batch:0 room (alternating syncState:1/0)
  const peers=Array.from({length:96},(_,i)=>mk(i+1))
  for(let i=0;i<96;i++){
    const batch=i<94?1:0
    const syncState=i%2===0?1:0
    await world.webSocketMessage(peers[i],JSON.stringify({type:'hi',key:i.toString(16).padStart(36,'0'),batch,commit:batch,syncState}))
  }
  for(const ws of peers)ws.packets.length=0
  clock+=2000
  for(let i=0;i<96;i++){
    await world.webSocketMessage(peers[i],JSON.stringify({type:'pose',points:[{x:spawn.x+1,y:spawn.y,n:1,ms:200}]}))
  }
  world.flushPoses()
  assert.equal(world.recentMovers.size,96)
  let batch1PoseFrames=0,syncLeak=0,syncMissing=0
  for(let i=0;i<94;i++){
    for(const m of peers[i].packets){
      if(m.type==='pose')batch1PoseFrames++
      if(m.type==='poses'){
        for(const p of m.players){
          if(i%2===0&&p.syncState!=='live')syncMissing++
          if(i%2===1&&p.syncState!==undefined)syncLeak++
        }
      }
    }
  }
  assert.equal(batch1PoseFrames,0)
  assert.equal(syncLeak,0)
  assert.equal(syncMissing,0)

  // Separate world for arcadeLineup, music/arcade/festival AOI & revoked chat badge checks
  const db2=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db2.close())
  const sql2={exec:(q,...args)=>db2.prepare(q).all(...args)}
  const socks2=[]
  const world2=new SuperWorld({storage:{sql:sql2,transactionSync:fn=>{db2.exec('BEGIN');try{const r=fn();db2.exec('COMMIT');return r}catch(e){db2.exec('ROLLBACK');throw e}}},getWebSockets:()=>socks2.filter(s=>s.readyState===1)})
  const mk2=user=>{
    let a={user,tokens:35,at:clock}
    const ws={readyState:1,packets:[],close:()=>{ws.readyState=3},
      send:v=>ws.packets.push(JSON.parse(v)),
      serializeAttachment:v=>a=structuredClone(v),
      deserializeAttachment:()=>structuredClone(a)}
    socks2.push(ws)
    return ws
  }
  const u1='u-'+'1'.repeat(32),u2='u-'+'2'.repeat(32),u3='u-'+'3'.repeat(32),u4='u-'+'4'.repeat(32),u5='u-'+'5'.repeat(32)
  const actor=mk2(u1),wh=mk2(u2),bar=mk2(u3),br=mk2(u4),arc=mk2(u5)
  sql2.exec('INSERT INTO anchors VALUES(?,?,?,?,?)',u1,-304,1905,0,clock)
  await world2.webSocketMessage(actor,JSON.stringify({type:'hi',key:'a'.repeat(36),batch:1}))
  await world2.webSocketMessage(wh,JSON.stringify({type:'hi',key:'b'.repeat(36),batch:1,interest:{rooms:['Warehouse']}}))
  await world2.webSocketMessage(bar,JSON.stringify({type:'hi',key:'c'.repeat(36),batch:1,interest:{rooms:['Bar']}}))
  await world2.webSocketMessage(br,JSON.stringify({type:'hi',key:'d'.repeat(36),batch:1,interest:{rooms:['Backroom']}}))
  await world2.webSocketMessage(arc,JSON.stringify({type:'hi',key:'e'.repeat(36),batch:1,interest:{rooms:['Arcade']}}))
  // Seed a game pose so closing arcade shutter triggers arcadeLineup rotation
  sql2.exec("INSERT INTO events(at,actor,kind,payload) VALUES(?,?,'pose',?)",clock,u2,JSON.stringify({player:{game:'nebula-pinball'}}))
  const whEditsBefore=wh.packets.length,brEditsBefore=br.packets.length,arcEditsBefore=arc.packets.length
  await world2.webSocketMessage(actor,JSON.stringify({type:'edit',key:'arcade',rev:0,value:true}))
  assert.equal(wh.packets.slice(whEditsBefore).filter(m=>m.type==='edit').length,0)
  assert.ok(br.packets.slice(brEditsBefore).some(m=>m.type==='edit'&&m.key==='arcade'))
  assert.ok(arc.packets.slice(arcEditsBefore).some(m=>m.type==='edit'&&m.key==='arcadeLineup'))
  assert.equal(wh.packets.slice(whEditsBefore).some(m=>m.key==='arcadeLineup'),false)
  // Music (jukebox) edit visible to Bar subscriber, not Warehouse
  sql2.exec('UPDATE anchors SET x=-1140,y=4020 WHERE id=?',u1)
  const actorBar=mk2(u1)
  await world2.webSocketMessage(actorBar,JSON.stringify({type:'hi',key:'a'.repeat(36),batch:1}))
  const barBefore=bar.packets.length,whBefore2=wh.packets.length
  await world2.webSocketMessage(actorBar,JSON.stringify({type:'edit',key:'music',rev:0,value:2}))
  assert.ok(bar.packets.slice(barBefore).some(m=>m.type==='edit'&&m.key==='music'))
  assert.equal(wh.packets.slice(whBefore2).filter(m=>m.type==='edit').length,0)
  // Revoked p.badge immediately omitted from chat broadcast before any pose
  world2.issueAchievement(u1,'shop_artisan',{worldProof:'rcp-test',now:clock})
  await world2.webSocketMessage(actorBar,JSON.stringify({type:'achievement-display',achievementId:'shop_artisan'}))
  assert.equal(actorBar.packets.at(-1).badge.id,'shop_artisan')
  sql2.exec("UPDATE achievements SET revoked=1 WHERE actor=? AND achievement_id='shop_artisan'",u1)
  await world2.webSocketMessage(actorBar,JSON.stringify({type:'chat',text:'after revoke'}))
  const chatMsg=actorBar.packets.find(m=>m.type==='chat'&&m.text==='after revoke')
  assert.ok(chatMsg)
  assert.equal(chatMsg.player.badge,undefined)
})

test('R4 revoked reception_greeter & malformed pose null-guard oracle',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const world=new SuperWorld({
    storage:{sql,transactionSync:fn=>{db.exec('BEGIN');try{const r=fn();db.exec('COMMIT');return r}catch(e){db.exec('ROLLBACK');throw e}}},
    getWebSockets:()=>sockets.filter(s=>s.readyState===1),
  })
  const u1='u-'+'a'.repeat(32)
  let att={user:u1,tokens:35,at:clock}
  const ws={readyState:1,packets:[],close:()=>{ws.readyState=3},
    send:v=>ws.packets.push(JSON.parse(v)),
    serializeAttachment:v=>att=structuredClone(v),
    deserializeAttachment:()=>structuredClone(att)}
  sockets.push(ws)
  await world.webSocketMessage(ws,JSON.stringify({type:'hi',key:'a'.repeat(36),batch:1}))
  // Oracle: the world uses the signer's normalized reference boundaries.
  assert.equal(world.issueAchievement(u1,'reception_greeter',{runId:'p%6Fol',now:clock}),null)
  assert.equal(world.issueAchievement(u1,'reception_greeter',{worldProof:'p%6Fol',now:clock}),null)
  const issued=world.issueAchievement(u1,'reception_greeter',{worldProof:'carpool:42',now:clock})
  assert.ok(issued?.proofId)
  await world.webSocketMessage(ws,JSON.stringify({type:'achievement-display',achievementId:'reception_greeter'}))
  assert.equal(ws.packets.at(-1).badge.id,'reception_greeter')
  sql.exec("UPDATE achievements SET revoked=1 WHERE actor=? AND achievement_id='reception_greeter'",u1)
  clock+=2000
  assert.equal(world.issueAchievement(u1,'reception_greeter',{worldProof:'chat:retry',now:clock}),null)
  await world.webSocketMessage(ws,JSON.stringify({type:'chat',text:'hello reception'}))
  assert.equal(world.hasAchievement(u1,'reception_greeter',clock),false)
  const [row]=sql.exec("SELECT proof_id,revoked FROM achievements WHERE actor=? AND achievement_id='reception_greeter'",u1)
  assert.equal(row.revoked,1)
  assert.equal(row.proof_id,issued.proofId)
  const chatMsg=ws.packets.find(m=>m.type==='chat'&&m.text==='hello reception')
  assert.ok(chatMsg)
  assert.equal(chatMsg.player.badge,undefined)
  assert.equal(att.player.badge,undefined)

  // sync.mjs:489 guards {type:'pose', player:null} and other malformed payloads without throwing TypeError
  const {connect}=await import('./sync.mjs')
  const browser=new EventTarget(),clientSockets=[]
  class Socket{
    constructor(){this.sent=[];this.readyState=1;clientSockets.push(this)}
    send(raw){this.sent.push(JSON.parse(raw))}
    close(){this.readyState=3;this.onclose?.({code:1000})}
    receive(data){this.onmessage({data:JSON.stringify(data)})}
  }
  const originals={}
  for(const [k,v] of Object.entries({window:browser,location:{href:'https://hotel.example/super'},navigator:{onLine:true},WebSocket:Socket})){
    originals[k]=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{configurable:true,value:v})
  }
  const sync=connect({player:{...spawn,name:'Guard'},owner:()=>'guest',local:(k,d)=>k==='visitor.v1'?'d'.repeat(36):d,save(){},say(){},onClose(){},accountChanged(){},recover(){}})
  t.after(()=>{
    sync.stop()
    for(const [k,d] of Object.entries(originals))if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
  })
  const cws=clientSockets[0]
  await cws.onopen()
  cws.receive({type:'welcome',player:{...spawn,id:cws.sent[0].expected},n:0,state:{},people:[]})
  assert.doesNotThrow(()=>{
    cws.receive({type:'pose',player:null})
    cws.receive({type:'pose'})
    cws.receive({type:'pose',player:'bad'})
    cws.receive({type:'pose',player:{}})
  })
  assert.equal(sync.people().length,0)
})

test('Wave 2 world hardening oracle (#27962) • openRegistration isActiveGuest, claimSeat throw resilience, and strictly monotonic rallyScores.rev',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  const {advance,idle,over,serve,streamTurn}=await import('./scores.mjs')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
  const world=new SuperWorld(ctx)

  // 1. Verify claimSeat survives a peer whose deserializeAttachment() throws.
  const u1='u-'+'1'.repeat(32)
  let a1={user:u1,tokens:35,at:clock}
  const ws1={readyState:1,packets:[],close:()=>{ws1.readyState=3},send:v=>ws1.packets.push(JSON.parse(v)),
    serializeAttachment:v=>{a1=structuredClone(v)},deserializeAttachment:()=>structuredClone(a1)}
  const badPeer={readyState:1,packets:[],close:()=>{badPeer.readyState=3},send(){},
    serializeAttachment(){},deserializeAttachment(){throw new Error('hibernated peer gone')}}
  sockets.push(ws1,badPeer)
  await world.webSocketMessage(ws1,JSON.stringify({type:'hi',key:'1'.repeat(36),batch:1}))
  const seat={x:-550,y:2950}
  assert.equal(world.claimSeat(ws1,{id:u1,seat,emote:'sit'},{emote:'sit'},clock),'')

  // 2. Verify SuperWorld's real openRegistration isActiveGuest closure protects live non-denied guests
  // while evicting denied/offline/closed guests and surviving throwing deserializeAttachment() peers.
  const activeGuest='g-'+'2'.repeat(32),deniedGuest='g-'+'3'.repeat(32),closedGuest='g-'+'4'.repeat(32),newGuest='g-'+'5'.repeat(32)
  const evictDb=new sqlite.DatabaseSync(':memory:')
  t.after(()=>evictDb.close())
  const evictSql={
    exec:(q,...args)=>{
      if(q==='SELECT count(*) AS n FROM super_stops_meta WHERE guest=1')return [{n:655360}]
      return evictDb.prepare(q).all(...args)
    },
  }
  const evictSockets=[
    badPeer,
    {readyState:1,deserializeAttachment:()=>({player:{id:activeGuest},denied:false})},
    {readyState:1,deserializeAttachment:()=>({player:{id:deniedGuest},denied:true})},
    {readyState:3,deserializeAttachment:()=>({player:{id:closedGuest},denied:false})},
  ]
  const evictWorld=new SuperWorld({storage:{sql:evictSql,transactionSync:fn=>fn()},getWebSockets:()=>evictSockets})
  const stale=clock-90*86400*1000
  for(const [id,touched] of [[activeGuest,stale-3000],[deniedGuest,stale-2000],[closedGuest,stale-1000]]){
    evictDb.prepare('INSERT INTO super_stops_meta(actor,guest,initialized,warned,next_seq,stop_count,touched) VALUES(?,1,1,0,0,0,?)').run(id,touched)
  }
  assert.ok(evictWorld.registry.register({id:newGuest,x:0,y:0},{x:0,y:0},undefined,clock))
  const remaining=new Set(evictDb.prepare('SELECT actor FROM super_stops_meta').all().map(r=>r.actor))
  assert.equal(remaining.has(activeGuest),true,'live non-denied guest must never be evicted')
  assert.equal(remaining.has(deniedGuest),false,'denied guest is inactive and should be evicted first')
  assert.equal(remaining.has(closedGuest),true)
  // Second eviction skips activeGuest again and evicts readyState=3 closedGuest.
  assert.ok(evictWorld.registry.register({id:'g-'+'6'.repeat(32),x:0,y:0},{x:0,y:0},undefined,clock))
  const remaining2=new Set(evictDb.prepare('SELECT actor FROM super_stops_meta').all().map(r=>r.actor))
  assert.equal(remaining2.has(activeGuest),true,'live non-denied guest must remain protected on subsequent evictions')
  assert.equal(remaining2.has(closedGuest),false,'closed socket guest must be eligible for eviction')

  // 3. rallyScores.rev must strictly increment (0 -> 1 -> 2 -> 3 -> 4) across interleaved rally edits + withdrawals.
  const playOneRound=async(ws,roundNum,expectedRallyRev,expectedBoardRev)=>{
    const prev=world.state.rally?.value??idle()
    const startRoom={...prev,turn:u1,side:prev.side??'a',round:roundNum,until:clock+38000}
    await world.webSocketMessage(ws,JSON.stringify({type:'edit',key:'rally',rev:expectedRallyRev,value:startRoom}))
    assert.equal(ws.packets.at(-1)?.error,undefined,'start rally edit failed')
    let state=serve(17+Math.floor(roundNum/2))
    const batches=[]
    const stream=streamTurn({rallyInput:data=>{batches.push({data,at:clock+Math.round(state.tick*1000/60)});return true}},startRoom,true)
    while(!over(state)){
      const input={target:Math.round(state.x)}
      state=advance(state,input)
      stream.frame(input)
    }
    stream.flush()
    for(const {data,at} of batches){
      clock=at
      await world.webSocketMessage(ws,JSON.stringify({type:'rally-input',...data}))
    }
    await world.webSocketMessage(ws,JSON.stringify({type:'edit',key:'rally',rev:expectedRallyRev+1,
      value:{...startRoom,a:startRoom.side==='a'?state.score:startRoom.a,b:startRoom.side==='b'?state.score:startRoom.b,
        side:startRoom.side==='a'?'b':'a',round:roundNum+1,turn:'',until:0}}))
    assert.equal(ws.packets.at(-1)?.error,undefined,'finish rally edit failed')
    assert.equal(world.state.rallyScores.rev,expectedBoardRev,`expected rallyScores.rev=${expectedBoardRev}, got ${world.state.rallyScores.rev}`)
  }

  assert.equal(world.state.rallyScores.rev,0)
  await playOneRound(ws1,0,0,1)
  // Withdraw score -> rev becomes 2 (rally rev is still 2).
  await world.webSocketMessage(ws1,JSON.stringify({type:'withdraw-score'}))
  assert.equal(world.state.rallyScores.rev,2)
  // Finish another round -> previously jumped from 2 to next.rev=4 (skipping 3), or regressed after multiple withdrawals!
  await playOneRound(ws1,1,2,3)
  // Withdraw twice? First withdraw moves rev to 4; another round moves rev to 5 (strictly +1, never jumping to rally next.rev=6).
  await world.webSocketMessage(ws1,JSON.stringify({type:'withdraw-score'}))
  assert.equal(world.state.rallyScores.rev,4)
  await playOneRound(ws1,2,4,5)
})

test('XSS neutralization oracle (#28235) • safe() and WS chat drop pure XSS, strip nested/encoded payloads, and preserve normal text',async t=>{
  // Oracle: decoded/stripped chat strings never contain raw angle brackets, script/style tags,
  // HTML-encoded tag remnants, inline event handler attributes, or dangerous URI schemes.
  const encodeLayers=(seed,layers,amp)=>{
    let p=seed
    for(let i=0;i<layers;i++)p=p.replaceAll('&',amp).replaceAll('<','&lt;').replaceAll('>','&gt;')
    return p
  }
  const buildDeepEntity=(code,depth,pad='')=>
    '&#'.repeat(depth)+`${pad}0;`.repeat(depth-1)+`${pad}${code};`
  const deepEntityDropVectors=[
    buildDeepEntity(109,64),
    buildDeepEntity(58,64),
    buildDeepEntity(61,64),
    buildDeepEntity(115,64),
    buildDeepEntity(97,64),
    buildDeepEntity(60,65),
    buildDeepEntity(60,66),
    buildDeepEntity(60,100),
    buildDeepEntity(60,66,'00'),
  ]
  const dropVectors=[
    '<script>alert(1)</script>',
    '<SCRIPT SRC=//evil.example/x.js></SCRIPT>',
    '<style>body{display:none}</style>',
    '<script>alert(1)',
    '<img src=x onerror=alert(1)>',
    '<svg/onload=alert(1)>',
    '<scr<script></script>ipt>alert(1)</scr<script></script>ipt>',
    '<scr<script>ipt>alert(1)</scr</script>ipt>',
    '&lt;script&gt;alert(1)&lt;/script&gt;',
    '&#60;img src=x onerror=alert(1)&#62;',
    '&#x3c;svg onload=alert(1)&#x3e;',
    '&amp;lt;script&amp;gt;alert(1)&amp;lt;/script&amp;gt;',
    encodeLayers('<script>alert(1)</script>',7,'&amp;'),
    encodeLayers('<script>alert(1)</script>',8,'&#38;'),
    encodeLayers('<script>alert(1)</script>',10,'&#38;'),
    encodeLayers('<script>alert(1)</script>',8,'&#x26;'),
    encodeLayers('<script>alert(1)</script>',10,'&#x26;'),
    (() => { let p='&#x3c;script&#x3e;alert(1)&#x3c;/script&#x3e;'; for(let i=0;i<7;i++)p=p.replaceAll('&','&#x26;'); return p })(),
    '&'+'amp;'.repeat(7)+'#38lt;script&'+'amp;'.repeat(7)+'#38gt;',
    '&'+'amp;'.repeat(7)+'#x26lt;script&'+'amp;'.repeat(7)+'#x26gt;',
    '&'+'amp;'.repeat(7)+'#00038lt;',
    '&'+'amp;'.repeat(7)+'#38#60;script#62;',
    '&'+'amp;'.repeat(7)+'#x26#x3c;script',
    '&a&'+'amp;'.repeat(7)+'#109;p;lt;script&gt;',
    '&a&#38;'+'#38;'.repeat(11)+'#109;p;lt;script&gt;',
    '&a&#38;'+'#38;'.repeat(12)+'#109;p;lt;script&gt;',
    '&a&#38;'+'#38;'.repeat(13)+'#109;p;lt;script&gt;',
    '&a&'+'amp;'.repeat(13)+'#109;p;lt;script&gt;',
    '&a&'+'amp;'.repeat(14)+'#109;p;lt;script&gt;',
    '&a&'+'amp;'.repeat(20)+'#109;p;lt;script&gt;',
    '&#&'+'amp;'.repeat(13)+'#54;&'+'amp;'.repeat(13)+'#48;;script',
    '&'+'amp;'.repeat(12)+'#38lt;script&'+'amp;'.repeat(12)+'#38gt;',
    '&'+'amp;'.repeat(20)+'#38lt;script&'+'amp;'.repeat(20)+'#38gt;',
    '<img src="x" onerror="alert(1)"',
    'javascript:',
    'vbscript:',
    'data:text/html',
    'data:text/javascript',
    'data:application/xhtml+xml',
    'data:application/javascript',
    'data:image/svg+xml',
    '&#x202e;',
    '\u061c\u200b\u200c\u200d\u200e\u200f\u2060\u00ad\ufeff',
    ' '.repeat(2000)+'<script>alert(1)</script>',
    ...deepEntityDropVectors,
  ]
  // Confirm buildDeepEntity hits the exact 64-pass convergence boundary (depth 63 converges).
  assert.equal(safe(buildDeepEntity(109,63),240),'m')
  for(const payload of dropVectors){
    const cleaned=safe(payload,240)
    assert.equal(cleaned,'','expected empty drop for '+payload.slice(0,80))
    assert.equal(safe(cleaned,240),cleaned,'expected idempotence for '+payload.slice(0,80))
  }
  const mixedVectors=[
    ['hi <script>alert(1)</script> world', s=>!s.includes('<')&&!s.includes('>')&&!s.includes('script')&&!s.includes('alert')],
    ['İ<script>alert(1)</script>ok', s=>s==='İok'],
    ['click javascript:alert(1)', s=>!/javascript\s*:/i.test(s)],
    ['run vbscript:msgbox(1)', s=>!/vbscript\s*:/i.test(s)],
    ['java\tscript:alert(1)', s=>!/javascript\s*:/i.test(s)],
    ['j&#x09;avascript&colon;alert(1)', s=>!/javascript\s*:/i.test(s)],
    ['java&NewLine;script&colon;alert(1)', s=>!/javascript\s*:/i.test(s)],
    ['java&Tab;script&colon;alert(1)', s=>!/javascript\s*:/i.test(s)],
    ['java\u200bscript:alert(1)', s=>!/javascript\s*:/i.test(s)],
    ['java\u00adscript:alert(1)', s=>!/javascript\s*:/i.test(s)],
    ['data:text/html,<script>alert(1)</script>', s=>!/data\s*:\s*text\/html/i.test(s)&&!s.includes('script')],
    ['data:image/svg+xml,<svg onload=alert(1)>', s=>!/data\s*:\s*image\/svg\+xml/i.test(s)&&!/onload/i.test(s)&&!s.includes('<')],
    ['data:image/svg + xml,<svg onload=alert(1)>', s=>!/data\s*:\s*image\/svg\s*\+\s*xml/i.test(s)&&!/onload/i.test(s)&&!s.includes('<')],
    ['data:application/xhtml + xml,<script>alert(1)</script>', s=>s===','],
    ['data:image/svg+xml;base64,PHN2Zz4=', s=>!/data\s*:\s*image\/svg\+xml/i.test(s)],
    ['data:text/javascript,alert(1)', s=>!/data\s*:\s*text\/javascript/i.test(s)],
    ['data&colon;image&sol;svg+xml,<svg onload=alert(1)>', s=>!/data\s*:\s*image\/svg\+xml/i.test(s)&&!/onload/i.test(s)],
    ['data&colon;image&sol;svg&plus;xml,<svg onload=alert(1)>', s=>!/data\s*:\s*image\/svg\s*\+\s*xml/i.test(s)&&!/onload/i.test(s)&&!/&plus;/i.test(s)],
    ['&l&'+'amp;'.repeat(13)+'#116;script&g&'+'amp;'.repeat(13)+'#116;', s=>s==='&ltscript'&&!s.includes('<')&&!s.includes('>')&&!/<script/i.test(s)],
    ['javascript&'+'amp;'.repeat(13)+'colon;alert(1)', s=>s==='alert(1)'],
    ['x onerror&'+'amp;'.repeat(13)+'#61;alert(1)', s=>s==='x alert(1)'],
    ['data&'+'amp;'.repeat(13)+'colon;image&'+'amp;'.repeat(13)+'sol;svg&'+'amp;'.repeat(13)+'plus;xml,<svg onload=alert(1)>', s=>s===','],
    ['a<script\nx>alert(1)</script\n>c', s=>s==='ac'],
    ['a<script\tx>alert(1)</script\t>c', s=>s==='ac'],
    ['a<script\rx>alert(1)</script\r>c', s=>s==='ac'],
    ['a<script\fx>alert(1)</script\f>c', s=>s==='ac'],
    ['a<script\vx>alert(1)</script\v>c', s=>s==='ac'],
    ['a<style\nx>body{display:none}</style\n>c', s=>s==='ac'],
    ['<script>alert(1)</script\tbar>ok', s=>s==='ok'],
    ['a<sc\x00ript>alert(1)</script>c', s=>s==='ac'],
    ['a<script&#10;x>alert(1)</script&#10;>c', s=>s==='ac'],
    ['a<sc&#x00;ript>alert(1)</script>c', s=>s==='ac'],
    ['note onerror=alert(1)', s=>!/\bonerror\s*=/i.test(s)],
    ['x srcdoc="<script>alert(1)</script>"', s=>!/\bsrcdoc\s*=/i.test(s)&&!s.includes('script')],
    ['x formaction="javascript:alert(1)"', s=>!/\bformaction\s*=/i.test(s)&&!/javascript\s*:/i.test(s)],
    ['x <img src="1>2" onerror=alert(1)> y', s=>!s.includes('<')&&!s.includes('>')&&!/\bonerror\s*=/i.test(s)],
    ['&#x202e;safe &#x26;#60;script&#x26;#62;bad&#x26;#60;/script&#x26;#62;', s=>s==='safe'],
    ['a\u061cb\u200ec\u200fd\u200be\u00adf\u2060g\ufeffh', s=>s==='abcdefgh'],
    ['a'.repeat(2000)+'<script>alert(1)</script>', s=>!s.includes('<')&&!s.includes('script')&&s.length===240],
  ]
  for(const attr of [
    'srcdoc','formaction','onanimationstart','onanimationend','onanimationiteration',
    'onanimationcancel','onbeforematch','onbegin','oncontentvisibilityautostatechange',
    'onend','onfullscreenchange','onfullscreenerror','onrejectionhandled','onrepeat',
    'onunhandledrejection','onvisibilitychange','onwebkitanimationstart',
    'onwebkitanimationend','onwebkitanimationiteration','onwebkittransitionend',
    'onpointerrawupdate',
  ]){
    mixedVectors.push([`x ${attr}=alert(1)`, s=>!new RegExp(`\\b${attr}\\s*=`,'i').test(s)])
  }
  for(const [payload,check] of mixedVectors){
    const cleaned=safe(payload,240)
    assert.ok(check(cleaned),'unexpected sanitized output for '+payload.slice(0,80)+': '+JSON.stringify(cleaned))
    assert.equal(safe(cleaned,240),cleaned,'expected idempotence for '+payload.slice(0,80))
  }
  // Normal text, URL query params, math inequalities, prose, punctuation, stickers, JSON, and portrait codes survive intact.
  assert.equal(safe('hello',240),'hello')
  assert.equal(safe('  hello\u202e there  ',240),'hello there')
  assert.equal(safe("Meet me at Jack's bar — 5:30! (a & b)",240),"Meet me at Jack's bar — 5:30! (a & b)")
  assert.equal(safe('https://example.com/x?a=1&copy=2&reg=3&lt=4',240),'https://example.com/x?a=1&copy=2&reg=3&lt=4')
  assert.equal(safe('https://example.com/x?a=1&plus=2',240),'https://example.com/x?a=1&plus=2')
  const ampLtEq='&'+'amp;'.repeat(7)+'lt='
  const cleanedAmpLtEq=safe(ampLtEq,240)
  assert.equal(cleanedAmpLtEq,'&lt=')
  assert.equal(safe(cleanedAmpLtEq,240),cleanedAmpLtEq)
  for(const [input,expected] of [
    ['&'+'amp;'.repeat(13)+'foo','&foo'],
    ['&'+'amp;'.repeat(13)+'lt=','&lt='],
    ['&'+'amp;'.repeat(512)+'lt;','&'],
    ['&'+'amp;'.repeat(2000)+'lt;','&'],
    ['&#380;','ż'],
    ['&#x26a;','ɪ'],
    ['a'.repeat(239)+' b','a'.repeat(239)],
    ['a'.repeat(239)+' <b>x</b>','a'.repeat(239)],
    ['a'.repeat(237)+'&lt=','a'.repeat(237)],
    ['a'.repeat(237)+'&amp;lt=','a'.repeat(237)],
    ['a'.repeat(237)+'&amp;gt=','a'.repeat(237)],
    ['https://example.com/'+'a'.repeat(217)+'&lt=4','https://example.com/'+'a'.repeat(217)],
  ]){
    const cleaned=safe(input,240)
    assert.equal(cleaned,expected,'unexpected output for '+input.slice(0,40))
    assert.equal(safe(cleaned,240),cleaned,'expected idempotence for '+input.slice(0,40))
  }
  const namedBoundaryCases=[
    ['&lt','a'.repeat(237)],
    ['&gt','a'.repeat(237)],
    ['&amp','a'.repeat(236)+'&'],
    ['&quot','a'.repeat(235)+'"'],
    ['&apos','a'.repeat(235)+"'"],
    ['&colon','a'.repeat(234)+':'],
    ['&tab','a'.repeat(236)],
    ['&newline','a'.repeat(232)],
    ['&sol','a'.repeat(236)+'/'],
    ['&plus','a'.repeat(235)+'+'],
  ]
  for(const [ent,expectedExact] of namedBoundaryCases){
    const exact='a'.repeat(240-ent.length)+ent+'='
    const outExact=safe(exact,240)
    assert.equal(outExact,expectedExact,'slice-boundary exact output for '+ent)
    assert.equal(safe(outExact,240),outExact,'slice-boundary exact idempotence for '+ent)
    const shifted='a'.repeat(240-ent.length+1)+ent+'='
    const outShifted=safe(shifted,240)
    assert.equal(safe(outShifted,240),outShifted,'slice-boundary +1 idempotence for '+ent)
  }
  {
    const fuzzIn='0lt&#0038;&</style>amp&#48;<style>'
    const fuzzOut=safe(fuzzIn,8)
    assert.equal(fuzzOut,'0lt&&')
    assert.equal(safe(fuzzOut,8),fuzzOut)
  }
  assert.equal(safe('2 < 3 and 5 > 4',240),'2  3 and 5  4')
  assert.equal(safe('I <3 you',240),'I 3 you')
  for(const prose of [
    'only = 1',
    'action = jump',
    'connection=ok',
    'once=1 and one=2 and onset=3',
    'online=true offline=false',
    'click=fast load=low',
  ]){
    assert.equal(safe(prose,240),prose,'harmless prose altered: '+prose)
  }
  for(const sticker of ['♥','★','☕','♫','⚽','🥂','✦']){
    assert.equal(safe(sticker,32),sticker)
  }
  assert.equal(safe(JSON.stringify([1,2,3]),200),'[1,2,3]')
  assert.equal(safe('p2:abc/def=123',192),'p2:abc/def=123')
  assert.equal(safe('<script>alert(1)</script>',32),'')

  // Linear-time O(n) ReDoS regression guard: pathological angle/tag/entity repetitions finish quickly.
  for(const [label,input,lim,expected] of [
    ['lt-2048','<'.repeat(2048),240,''],
    ['lt-10000','<'.repeat(10000),240,''],
    ['script-5000','<script>'.repeat(5000),5000,''],
    ['style-2000','<style>'.repeat(2000),2000,''],
    ['unclosed-a-5000','<a'.repeat(5000),5000,''],
    ['amp-5000','&amp;'.repeat(5000),240,'&'.repeat(240)],
    ['amp-chain-2000','&'+'amp;'.repeat(2000),240,'&'],
    ['dec38-chain-2000','&#38;'+'#38;'.repeat(2000),240,'&'],
    ['amp13-script-500',('&a&'+'amp;'.repeat(13)+'#109;p;lt;script&gt;').repeat(500),240,''],
    ['deep66',buildDeepEntity(60,66),240,''],
  ]){
    const start=performance.now()
    const out=safe(input,lim)
    const elapsed=performance.now()-start
    assert.equal(out,expected,label)
    assert.ok(elapsed<50,`${label} took ${elapsed.toFixed(2)}ms (expected <50ms)`)
  }

  // Verify profile() caches safe(p.emote, 32) instead of calling it twice per pose.
  const {readFileSync}=await import('node:fs')
  const worldSrc=readFileSync(new URL('./world.mjs',import.meta.url),'utf8')
  const profileBody=worldSrc.slice(worldSrc.indexOf('function profile('),worldSrc.indexOf('\nfunction parseInterest('))
  assert.equal((profileBody.match(/safe\(p\.emote/g)??[]).length,1,'profile() must call safe(p.emote, 32) only once')

  // Real SuperWorld WS chat drops pure XSS and never broadcasts/records it.
  const {DatabaseSync}=await import('node:sqlite')
  const db=new DatabaseSync(':memory:')
  t.after(()=>db.close())
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={getWebSockets:()=>sockets.filter(s=>s.readyState===1),storage:{sql,transactionSync:fn=>fn(),setAlarm:async()=>{}}}
  const world=new SuperWorld(ctx)
  const mkWs=(user)=>{
    let att={user,tokens:35,at:clock}
    const ws={readyState:1,packets:[],close:()=>{ws.readyState=3},send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:v=>att=structuredClone(v),deserializeAttachment:()=>structuredClone(att)}
    sockets.push(ws)
    return ws
  }
  const alice=mkWs('u-'+'1'.repeat(32)),bob=mkWs('u-'+'2'.repeat(32))
  await world.webSocketMessage(alice,JSON.stringify({type:'hi',key:'1'.repeat(36),name:'<script>x</script>'}))
  await world.webSocketMessage(bob,JSON.stringify({type:'hi',key:'2'.repeat(36),name:'Bob'}))
  assert.equal(alice.packets[0].player.name,'Visitor')
  const beforeBob=bob.packets.length
  const beforeEvents=sql.exec("SELECT count(*) AS n FROM events WHERE kind='chat'")[0].n
  for(const payload of dropVectors){
    clock+=1000
    await world.webSocketMessage(alice,JSON.stringify({type:'chat',text:payload}))
  }
  assert.equal(bob.packets.slice(beforeBob).filter(m=>m.type==='chat').length,0)
  assert.equal(sql.exec("SELECT count(*) AS n FROM events WHERE kind='chat'")[0].n,beforeEvents)
  // Valid plain chat still broadcasts intact.
  clock+=1000
  await world.webSocketMessage(alice,JSON.stringify({type:'chat',text:"Jack's bar — 5:30! (a & b)"}))
  const seen=bob.packets.find(m=>m.type==='chat')
  assert.equal(seen?.text,"Jack's bar — 5:30! (a & b)")
  // Pathological WS pose with '<'.repeat(2048) in all 5 text fields completes rapidly.
  const bomb='<'.repeat(2048)
  const poseStart=performance.now()
  await world.webSocketMessage(alice,JSON.stringify({
    type:'pose',points:[{x:spawn.x+2,y:spawn.y,n:1,ms:200}],
    name:bomb,view:bomb,game:bomb,emote:bomb,avatar:bomb,
  }))
  assert.ok(performance.now()-poseStart<50,'pathological WS pose took too long')
})

test('solid furniture obstacleMap & occluderMap oracle (#28236) • WS pose rejects solid props, allows chairs/open floor, reachable() reaches props',async t=>{
  // Oracle: obstacleMap blocks every non-jumpable solid fixture kind from floor.mjs while excluding chair/rail/gate/net;
  // occluderMap blocks only wall/shutter/locked so controls.reachable() continues to reach clickable solid props.
  const objects=floor({read:(_,d)=>d,catalog:[]}).objects
  const blocked=obstacleMap((_,d)=>d,objects)
  const occluded=occluderMap((_,d)=>d,objects)
  const solidTargets=[
    ['desk',-550,2840],
    ['cards',-1130,3120],
    ['pool',538,1200],
    ['fridge',446,1788],
    ['sink',552,1796],
    ['crt',730,870],
    ['bar',-100,4000],
    ['shelf',726,1796],
    ['cabinet',objects.find(o=>o.kind==='cabinet').x,objects.find(o=>o.kind==='cabinet').y],
  ]
  for(const [kind,x,y] of solidTargets){
    assert.equal(blocked({x,y}),true,kind+' footprint must be blocked in obstacleMap')
    assert.equal(occluded({x,y}),false,kind+' footprint must not occlude line-of-sight')
  }
  const chair=objects.find(o=>o.kind==='chair')
  const rail=objects.find(o=>o.kind==='rail'&&o.solid)
  const gate=objects.find(o=>o.kind==='gate'&&o.solid)
  const net=objects.find(o=>o.kind==='net')
  for(const [kind,o] of [['chair',chair],['rail',rail],['gate',gate],['net',net]]){
    assert.equal(blocked({x:o.x,y:o.y}),false,kind+' must remain excluded from obstacleMap')
  }
  // controls.reachable() still reaches clickable solid props from adjacent open floor.
  const ctl=controls((_,d)=>d)
  for(const [kind,dx,dy] of [
    ['shop',0,90],['desk',0,70],['cards',0,60],['pool',-95,0],
    ['chess',0,70],['fridge',0,-73],['jukebox',85,0],['music',100,70],
  ]){
    const o=objects.find(item=>item.kind===kind)
    assert.equal(ctl.reachable({x:o.x+dx,y:o.y+dy},{x:o.x,y:o.y}),true,'reachable must reach '+kind)
  }

  // Real SuperWorld WS pose onto Reception desk, card table, pool, fridge, sink, CRT, bar, cabinet returns recover.
  const {DatabaseSync}=await import('node:sqlite')
  const db=new DatabaseSync(':memory:')
  t.after(()=>db.close())
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={getWebSockets:()=>sockets.filter(s=>s.readyState===1),storage:{sql,transactionSync:fn=>fn(),setAlarm:async()=>{}}}
  const world=new SuperWorld(ctx)
  for(const [i,[kind,tx,ty]] of solidTargets.entries()){
    const id='u-'+String(i+10).padStart(32,'0')
    // Start on open floor near each prop so distance/time budgets pass and only obstacleMap rejects.
    const o=objects.find(item=>item.kind===kind&&item.x===tx&&item.y===ty)
    const sx=o.x, sy=kind==='crt'||kind==='fridge'||kind==='sink'||kind==='shelf'?o.y-o.h/2-20:o.y+o.h/2+20
    sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',id,sx,sy,0,clock)
    let att={user:id,tokens:35,at:clock}
    const ws={readyState:1,packets:[],close:()=>{ws.readyState=3},send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:v=>att=structuredClone(v),deserializeAttachment:()=>structuredClone(att)}
    sockets.push(ws)
    await world.webSocketMessage(ws,JSON.stringify({type:'hi',key:String(i+10).padStart(36,'0')}))
    clock+=500
    await world.webSocketMessage(ws,JSON.stringify({type:'pose',points:[{x:tx,y:ty,n:1,ms:500}]}))
    assert.equal(ws.packets.at(-1)?.type,'recover',kind+' WS pose must return recover')
    // Open-floor step beside the same prop is accepted without recover.
    const beforeLen=ws.packets.length
    clock+=500
    await world.webSocketMessage(ws,JSON.stringify({type:'pose',points:[{x:sx+10,y:sy,n:1,ms:500}]}))
    assert.equal(ws.packets.slice(beforeLen).some(m=>m.type==='recover'),false,kind+' open-floor WS pose must be accepted')
  }
  // Stepping onto a chair footprint is accepted (client allows jumping onto chairs).
  const chId='u-'+'c'.repeat(32)
  sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',chId,chair.x,chair.y+chair.h/2+15,0,clock)
  let cAtt={user:chId,tokens:35,at:clock}
  const cWs={readyState:1,packets:[],close:()=>{cWs.readyState=3},send:raw=>cWs.packets.push(JSON.parse(raw)),
    serializeAttachment:v=>cAtt=structuredClone(v),deserializeAttachment:()=>structuredClone(cAtt)}
  sockets.push(cWs)
  await world.webSocketMessage(cWs,JSON.stringify({type:'hi',key:'c'.repeat(36)}))
  const cBefore=cWs.packets.length
  clock+=500
  await world.webSocketMessage(cWs,JSON.stringify({type:'pose',points:[{x:chair.x,y:chair.y,n:1,ms:500}]}))
  assert.equal(cWs.packets.slice(cBefore).some(m=>m.type==='recover'),false,'chair WS pose must be accepted')
})

test('Wave 2A oracle (#28270) • breakroom shutter, dual chess + history trim, sprint speed (<=390), and directional chat channels',async t=>{
  // 1. breakroom boolean fixture accepted; malformed breakroom rejected
  assert.equal(allowedEdit('breakroom',true,0,0,[]),'')
  assert.equal(allowedEdit('breakroom',false,0,0,[]),'')
  assert.ok(allowedEdit('breakroom','open',0,0,[]))

  // 2. sprint speed <= 390 px/s validates cleanly; extreme teleport fails
  const start={x:-550,y:2950,n:0}
  const sprintTrace=[
    {x:-550+380*0.2,y:2950,n:1,ms:200},
    {x:-550+380*0.4,y:2950,n:2,ms:200},
  ]
  assert.ok(validateTrace(start,sprintTrace,400))
  assert.equal(validateTrace(start,[{x:-550+500*0.2,y:2950,n:1,ms:200}],200),null)

  // 3. dual chess/checkers accepted and oversized history trimmed cleanly
  const {tableStart}=await import('./backroom.mjs')
  const {trimChessHistory}=await import('./world.mjs')
  const dual=tableStart()
  assert.equal(allowedEdit('chess',dual,0,0,[]),'')
  const huge={...dual,history:Array.from({length:180},(_,i)=>({actor:'u-'+'a'.repeat(32),at:1700000000000+i,kind:'move',mode:'chess',move:[i%64,(i+1)%64]}))}
  const trimmed=trimChessHistory(huge,7500)
  assert.ok(new TextEncoder().encode(JSON.stringify(trimmed)).length<=7500)
  assert.equal(allowedEdit('chess',trimmed,0,0,[]),'')

  // 4. Server directional chat scoping (whisper/say/yell/room/global)
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const peers=[]
  const world=new SuperWorld({storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>peers})
  const makeSock=()=>{
    let att={user:null,at:Date.now(),tokens:35}
    const ws={readyState:1,packets:[],send:s=>ws.packets.push(JSON.parse(s)),
      serializeAttachment:a=>{att=structuredClone(a)},deserializeAttachment:()=>structuredClone(att)}
    peers.push(ws)
    return ws
  }
  const speaker=makeSock(), nearFront=makeSock(), farEast=makeSock()
  await world.webSocketMessage(speaker,JSON.stringify({type:'hi',key:'1'.repeat(36)}))
  await world.webSocketMessage(nearFront,JSON.stringify({type:'hi',key:'2'.repeat(36)}))
  await world.webSocketMessage(farEast,JSON.stringify({type:'hi',key:'3'.repeat(36)}))
  // Place nearFront 100px east (within whisper 140), farEast 700px east (yell only, not say/whisper).
  const spId=speaker.packets[0].player.id, nfId=nearFront.packets[0].player.id, feId=farEast.packets[0].player.id
  sql.exec('UPDATE anchors SET x=-550,y=2950 WHERE id=?',spId)
  const updatePos=(ws,x,y,face=1)=>{
    const att=ws.deserializeAttachment()
    att.player.x=x;att.player.y=y;att.player.face=face
    ws.serializeAttachment(att)
  }
  updatePos(speaker,-550,2950,1)
  updatePos(nearFront,-450,2950,1)
  updatePos(farEast,150,2950,1)
  await world.webSocketMessage(speaker,JSON.stringify({type:'chat',text:'/w secret'}))
  assert.ok(nearFront.packets.some(m=>m.type==='chat'&&m.channel==='whisper'&&m.text==='/w secret'))
  assert.equal(farEast.packets.some(m=>m.type==='chat'&&m.text==='/w secret'),false)
  sql.exec("UPDATE events SET at=at-1500 WHERE kind='chat'")
  await world.webSocketMessage(speaker,JSON.stringify({type:'chat',text:'/y hey far'}))
  assert.ok(farEast.packets.some(m=>m.type==='chat'&&m.channel==='yell'&&m.text==='/y hey far'))
  assert.ok(spId&&nfId&&feId)
})

test('96-guest single-transaction chunked commit oracle (#27692) • 1 transactionSync, <=80 bound params per statement, immediate burst emit',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  const delays=[],timers=[]
  t.mock.method(globalThis,'setTimeout',(fn,ms)=>{delays.push(ms);timers.push(fn);return timers.length})
  t.mock.method(globalThis,'clearTimeout',()=>{})
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  let txCount=0
  const insertParams=[]
  const sql={exec:(q,...args)=>{
    if(q.startsWith('INSERT INTO events(at,actor,kind,payload) VALUES ')||q.startsWith('INSERT OR REPLACE INTO anchors VALUES '))
      insertParams.push({kind:q.startsWith('INSERT INTO events')?'events':'anchors',count:args.length})
    return db.prepare(q).all(...args)
  }}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>{txCount++;db.exec('BEGIN');try{const r=fn();db.exec('COMMIT');return r}catch(e){db.exec('ROLLBACK');throw e}}},
    getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
  const world=new SuperWorld(ctx)
  const mk=i=>{
    let a={user:`u-${i.toString(16).padStart(32,'0')}`,tokens:35,at:clock}
    const ws={readyState:1,packets:[],close:code=>{ws.readyState=3;ws.closed=code},
      send:v=>ws.packets.push(JSON.parse(v)),
      serializeAttachment:v=>a=structuredClone(v),
      deserializeAttachment:()=>structuredClone(a)}
    sockets.push(ws)
    return ws
  }
  const peers=Array.from({length:96},(_,i)=>mk(i+1))
  for(const ws of peers){
    await world.webSocketMessage(ws,JSON.stringify({type:'hi',key:'e'.repeat(36),batch:1,commit:1}))
  }
  // Warm activeMoverCount so all 96 guests enter grouped commit immediately.
  for(const ws of peers)world.recentMovers.set(ws.deserializeAttachment().player.id,clock)
  for(const ws of peers)ws.packets.length=0
  txCount=0
  insertParams.length=0
  delays.length=0
  clock+=150
  for(let i=0;i<peers.length;i++){
    await world.webSocketMessage(peers[i],JSON.stringify({type:'pose',points:[{x:spawn.x+1,y:spawn.y,n:1,ms:150}]}))
  }
  assert.equal(txCount,1,`expected 96-guest burst to commit in 1 transactionSync, got ${txCount}`)
  assert.equal(world.commits,null)
  assert.equal(world.frame??null,null)
  assert.deepEqual(delays,[2])
  const eventInserts=insertParams.filter(p=>p.kind==='events')
  const anchorInserts=insertParams.filter(p=>p.kind==='anchors')
  assert.equal(eventInserts.length,6)
  assert.equal(anchorInserts.length,6)
  for(const stmt of insertParams){
    assert.ok(stmt.count<=80,`${stmt.kind} statement exceeded 80 bound params: ${stmt.count}`)
  }
  assert.equal(sql.exec("SELECT COUNT(*) AS c FROM events WHERE kind='pose'")[0].c,96)
  assert.equal(sql.exec('SELECT COUNT(*) AS c FROM anchors WHERE n=1')[0].c,96)
  for(const ws of peers){
    assert.equal(ws.packets.filter(m=>m.type==='ack'&&m.n===1).length,1)
    const frames=ws.packets.filter(m=>m.type==='poses')
    assert.equal(frames.length,1)
    assert.equal(frames[0].players.length,96)
    assert.equal(ws.packets.filter(m=>m.type==='pose').length,0)
  }
})

test('chunked commit rollback & duplicate coalescing oracle (#27692) • mid-chunk failure rolls back all chunks; duplicates coalesce to latest pose',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  const delays=[],timers=[]
  t.mock.method(globalThis,'setTimeout',(fn,ms)=>{delays.push(ms);timers.push(fn);return timers.length})
  t.mock.method(globalThis,'clearTimeout',()=>{})
  let clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  let failAtChunk=0,eventChunkSeen=0
  const sql={exec:(q,...args)=>{
    if(q.startsWith('INSERT INTO events(at,actor,kind,payload) VALUES ')){
      eventChunkSeen++
      if(failAtChunk&&eventChunkSeen===failAtChunk)throw Error('SQLITE_BUSY: mid-chunk')
    }
    return db.prepare(q).all(...args)
  }}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>{db.exec('BEGIN');try{const r=fn();db.exec('COMMIT');return r}catch(e){db.exec('ROLLBACK');throw e}}},
    getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
  const world=new SuperWorld(ctx)
  const mk=i=>{
    let a={user:`u-${i.toString(16).padStart(32,'0')}`,tokens:35,at:clock}
    const ws={readyState:1,packets:[],close:code=>{ws.readyState=3;ws.closed=code},
      send:v=>ws.packets.push(JSON.parse(v)),
      serializeAttachment:v=>a=structuredClone(v),
      deserializeAttachment:()=>structuredClone(a)}
    sockets.push(ws)
    return ws
  }
  const peers=Array.from({length:40},(_,i)=>mk(i+1))
  for(const ws of peers){
    await world.webSocketMessage(ws,JSON.stringify({type:'hi',key:'f'.repeat(36),batch:1,commit:1}))
    world.recentMovers.set(ws.deserializeAttachment().player.id,clock)
    ws.packets.length=0
  }
  // 1) Mid-chunk failure on chunk 3 of 3 rolls back chunks 1 & 2 completely.
  clock+=150
  failAtChunk=3
  eventChunkSeen=0
  for(const ws of peers){
    await world.webSocketMessage(ws,JSON.stringify({type:'pose',points:[{x:spawn.x+1,y:spawn.y,n:1,ms:150}]}))
  }
  assert.throws(()=>world.commitPoses(),/SQLITE_BUSY: mid-chunk/)
  assert.equal(eventChunkSeen,3)
  assert.equal(sql.exec("SELECT COUNT(*) AS c FROM events WHERE kind='pose'")[0].c,0)
  assert.equal(sql.exec('SELECT COUNT(*) AS c FROM anchors WHERE n=1')[0].c,0)
  for(const ws of peers){
    assert.equal(ws.closed,1011)
    assert.equal(ws.packets.filter(m=>m.type==='ack').length,0)
  }
  // 2) Duplicate actor IDs across queued sockets coalesce to latest pose in anchors; small batch keeps 3ms timer.
  failAtChunk=0
  const fresh=Array.from({length:4},(_,i)=>mk(100+i))
  for(const ws of fresh){
    await world.webSocketMessage(ws,JSON.stringify({type:'hi',key:'a'.repeat(36),batch:1,commit:1}))
    world.recentMovers.set(ws.deserializeAttachment().player.id,clock)
    ws.packets.length=0
  }
  const shared=fresh[0].deserializeAttachment()
  const dupA={...shared,n:5,time:clock,player:{...shared.player,x:spawn.x+5}}
  const dupB={...shared,n:6,time:clock+1,player:{...shared.player,x:spawn.x+6}}
  const anchorParams=[]
  const origExec=sql.exec
  sql.exec=(q,...args)=>{
    if(q.startsWith('INSERT OR REPLACE INTO anchors VALUES '))anchorParams.push(args.length)
    return origExec(q,...args)
  }
  delays.length=0
  world.queueCommit(fresh[0],dupA,{type:'pose',points:[]})
  world.queueCommit(fresh[1],dupB,{type:'pose',points:[]})
  world.commitPoses()
  // Both entries share the same actor ID -> anchors writes only 1 coalesced row (5 bound params) with latest x/n.
  assert.deepEqual(anchorParams,[5])
  const row=sql.exec('SELECT x,n FROM anchors WHERE id=?',shared.player.id)[0]
  assert.equal(row.x,spawn.x+6)
  assert.equal(row.n,6)
  // Quiet small batch (<16) preserves the 3ms frame coalescing timer instead of immediate emit.
  assert.deepEqual(delays,[2,3])
  assert.ok(world.frame!==null)
})



test('#27665 fixture status oracle • an old live snapshot stays stale until reconnected',async t=>{
  const {browser,sockets,sync}=await browserRoom(t)
  const state={
    fridge:{rev:1,value:{open:false},syncState:'live'},
    cards:{rev:1,value:{index:3},syncState:'stale'},
    chess:{rev:1,value:{},syncState:'offline-authored*'},
    rack:{rev:1,value:{}}
  }
  await sockets[0].join({state})
  assert.equal(sync.syncState('fridge'),'live')
  assert.equal(sync.syncState('cards'),'stale')
  navigator.onLine=false
  browser.dispatchEvent(new Event('offline'))
  assert.deepEqual(sync.fixtureStates(),{fridge:'stale',cards:'stale',chess:'offline-authored*',rack:'stale'})
  assert.equal(sync.read('fridge').open,false)
  sync.write('cards',{index:4})
  assert.equal(sync.syncState('cards'),'offline-authored*')
  navigator.onLine=true
  browser.dispatchEvent(new Event('online'))
  assert.equal(sync.syncState('fridge'),'stale')
  await sockets[1].join({state:{fridge:{rev:2,value:{open:true},syncState:'live'}}})
  assert.equal(sync.syncState('fridge'),'live')
  assert.equal(sync.read('fridge').open,true)
})

test('offline walk oracle: 450 samples reconnect in order, no correction or early writes',async t=>{
  const {browser,sockets,player,sync,events}=await browserRoom(t)
  await sockets[0].join()
  navigator.onLine=false
  browser.dispatchEvent(new Event('offline'))
  for(let i=0;i<450;i++){
    player.x+=i%20<10?1:-1
    sync.pose()
  }
  navigator.onLine=true
  browser.dispatchEvent(new Event('online'))
  const ws=sockets[1]
  await ws.join()
  let n=0
  for(const count of [128,128,128,66]){
    assert.equal(sync.online(),false)
    const batch=ws.sent.at(-1)
    assert.equal(batch.points.length,count)
    assert.equal(batch.points[0].n,n+1)
    assert.ok(JSON.stringify(batch).length<=24576)
    n+=count
    assert.equal(batch.more,n<450)
    ws.receive({type:'ack',...batch.points.at(-1)})
  }
  assert.equal(events.corrected,undefined)
  assert.equal(sync.online(),true)
  assert.equal(player.x,spawn.x+10)
})

test('replay budget oracle: remaining distance carries across batches but cannot be spent twice',()=>{
  let start={...spawn,n:0},credit=45000
  for(let i=0;i<3;i++){
    const points=Array.from({length:128},(_,j)=>({x:spawn.x+((j%2)?0:40),y:spawn.y,n:i*128+j+1,ms:150}))
    start=validateTrace(start,points,credit,()=>false,true)
    credit=start.credit
    assert.equal(credit,45000-12800*(i+1))
  }
  const next=Array.from({length:128},(_,j)=>({x:spawn.x+((j%2)?0:40),y:spawn.y,n:385+j,ms:150}))
  assert.equal(validateTrace(start,next,credit),null)
  assert.equal(validateTrace(start,next.slice(0,1),credit).credit,500)
  assert.equal(validateTrace(start,next.slice(0,1),credit,()=>true,true),null)
})

test('Peer pose oracle • a stationary drink change, fall and recovery reach a second player in order',async t=>{
  const {DatabaseSync}=await import('node:sqlite')
  const db=new DatabaseSync(':memory:')
  t.after(()=>db.close())
  const room=[]
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const world=new SuperWorld({storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>room})
  const visitor=user=>{
    let data={user,tokens:35,at:Date.now()}
    const socket={readyState:1,packets:[],send:line=>socket.packets.push(JSON.parse(line)),
      serializeAttachment:a=>data=structuredClone(a),deserializeAttachment:()=>structuredClone(data),
      close:code=>assert.fail('Unexpected room closure '+code)}
    room.push(socket)
    return socket
  }
  const {sockets,player,sync}=await browserRoom(t)
  const client=sockets[0]
  await client.join()
  const hello=client.sent[0],sender=visitor(hello.expected),observer=visitor('u-'+'1'.repeat(32))
  const post=(socket,msg)=>world.webSocketMessage(socket,JSON.stringify(msg))
  await post(sender,hello)
  await post(observer,{type:'hi',key:'c'.repeat(36),batch:1,syncState:1})
  assert.equal(observer.packets[0].people[0].drunk,0)
  for(const [degree,expected,emote] of [[.32,.3,''],[.87,.9,''],[.87,.9,'fall'],[0,0,'']]){
    player.drunk=degree
    player.emote=emote
    const before=client.sent.length
    sync.pose()
    sync.pose()
    assert.equal(client.sent.length,before+1,'only one packet per stationary change')
    const msg=client.sent.at(-1)
    assert.deepEqual(msg.points,[])
    assert.equal(msg.drunk,expected)
    await post(sender,msg)
    const packet=observer.packets.at(-1)
    assert.equal(packet.type,'poses')
    const peer=packet.players.find(p=>p.id===hello.expected)
    assert.equal(peer.syncState,'live')
    assert.equal(peer.drunk,expected)
    assert.equal(peer.emote,emote)
  }
})

test('Sparse receipt oracle • acknowledge only committed and checkpointed poses before peer delivery',()=>{
  for(const fail of ['', 'record', 'anchor', 'commit', 'checkpoint', 'receipt']){
    const events=[],packets=[]
    const mark=stage=>{
      events.push(stage)
      if(stage===fail)throw Error('simulated '+stage)
    }
    const world=Object.create(SuperWorld.prototype)
    world.ctx={storage:{transactionSync:fn=>{fn();mark('commit')}}}
    world.sql={exec:()=>mark('anchor')}
    world.record=()=>mark('record')
    world.queuePose=()=>mark('peers')
    const ws={serializeAttachment:()=>mark('checkpoint'),send:raw=>{mark('receipt');packets.push(JSON.parse(raw))}}
    const save=()=>world.save(ws,{player:{id:'player',x:15,y:38},n:7,time:500},'pose',{points:[]})
    if(fail&&fail!=='receipt'){
      assert.throws(save,/simulated/)
      assert.ok(!events.includes('receipt')&&!events.includes('peers'))
    }else{
      save()
      assert.deepEqual(events,['record','anchor','commit','checkpoint','receipt','peers'])
      assert.deepEqual(packets,fail?[]:[{type:'ack',x:15,y:38,n:7}])
    }
  }
})

test('QX #31089 oracle \u2022 SUPER_MOD_ACTORS bootstrap grants curator only to listed signed-in actors',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node with built-in sqlite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const ctx={storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>[]}
  const owner='u-'+'a'.repeat(32),other='u-'+'b'.repeat(32)
  const world=new SuperWorld(ctx,{SUPER_MOD_ACTORS:' '+owner+' , u-'+'c'.repeat(32)})
  assert.equal(world.getRole(owner),'curator')
  assert.equal(hasCapability(world.getRole(owner),'canModerate'),true)
  assert.equal(world.getRole(other),'guest')
  assert.equal(world.getRole('g-'+'a'.repeat(32)),'guest')
  const bare=new SuperWorld(ctx)
  assert.equal(bare.getRole(owner),'guest')
  // Table assignment still wins for non-bootstrap actors.
  bare.setRoleAssignment(other,'receptionist')
  assert.equal(bare.getRole(other),'receptionist')
})

test('Admin group, teleport, fixture override & server auto-close oracle',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const world=new SuperWorld({storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>sockets})
  const makeSock=(user,rootAdmin=false)=>{
    let data={user,tokens:35,at:Date.now(),...(rootAdmin?{rootAdmin:true}:{})}
    const ws={readyState:1,packets:[],send:s=>ws.packets.push(JSON.parse(s)),close:()=>{ws.readyState=3},
      serializeAttachment:a=>data=structuredClone(a),deserializeAttachment:()=>structuredClone(data)}
    sockets.push(ws)
    return ws
  }
  const send=(ws,msg)=>world.webSocketMessage(ws,JSON.stringify(msg))
  const rootId='u-'+'1'.repeat(32),guestId='u-'+'2'.repeat(32),memberId='u-'+'3'.repeat(32)
  const rootWs=makeSock(rootId,true),guestWs=makeSock(guestId,false),memberWs=makeSock(memberId,false)

  await send(rootWs,{type:'hi',key:'a'.repeat(36),name:'Drew'})
  await send(guestWs,{type:'hi',key:'b'.repeat(36),name:'Guest'})
  await send(memberWs,{type:'hi',key:'c'.repeat(36),name:'Mod'})

  assert.deepEqual(rootWs.packets[0].admin,{member:true,owner:true,group:'admins'})
  assert.deepEqual(guestWs.packets[0].admin,{member:false,owner:false,group:'admins'})

  // Non-admin is rejected on admin ops and adminFlags edits.
  await send(guestWs,{type:'admin',request:1,op:'teleport',target:'self',zone:'Arcade'})
  assert.equal(guestWs.packets.at(-1).error,'Admin access required')
  await send(guestWs,{type:'edit',key:'adminFlags',rev:0,value:{timeOverride:'night'}})
  assert.equal(guestWs.packets.at(-1).error,'Admin access required')

  // Root admin adds a member to admins group, who can teleport & edit fixtures.
  await send(rootWs,{type:'admin',request:2,op:'group-add',actor:memberId,role:'member'})
  assert.ok(rootWs.packets.at(-1).members.some(m=>m.actor===memberId&&m.role==='member'))
  await send(memberWs,{type:'admin',request:3,op:'group-add',actor:guestId,role:'admin'})
  assert.equal(memberWs.packets.at(-1).error,'Group admin role required')

  // Admin teleport moves target into Arcade, updates anchor, and sends recover.teleported.
  await send(memberWs,{type:'admin',request:4,op:'teleport',target:guestId,zone:'Arcade'})
  assert.equal(memberWs.packets.at(-1).ok,true)
  const tp=guestWs.packets.find(p=>p.type==='recover'&&p.teleported===true)
  assert.deepEqual({x:tp.x,y:tp.y},{x:-764,y:1200})

  // Admin sets arcadeAlarm while Guest is inside Arcade; server keeps Arcade open until Guest leaves.
  await send(rootWs,{type:'admin',request:5,op:'fixture',key:'arcadeAlarm',value:true})
  assert.equal(world.state.arcadeAlarm.value,true)
  assert.equal(world.state.arcade?.value??false,false)

  // Guest disconnects -> checkPendingRoomCloses closes Arcade and clears arcadeAlarm automatically!
  sockets.splice(sockets.indexOf(guestWs),1)
  world.webSocketClose(guestWs,1000)
  assert.equal(world.state.arcade.value,true,'Arcade must auto-close once last occupant leaves')
  assert.equal(world.state.arcadeAlarm.value,false,'arcadeAlarm must clear on close')

  // Admin toggles music and adminFlags without proximity checks.
  await send(rootWs,{type:'admin',request:6,op:'fixture',key:'music',value:3})
  assert.equal(world.state.music.value,3)
  await send(rootWs,{type:'admin',request:7,op:'fixture',key:'adminFlags',value:{lightsOff:{arcade:'off'},timeOverride:'night',weatherOverride:'rain'}})
  assert.equal(world.state.adminFlags.value.timeOverride,'night')

  // Root admin removes member from admins group.
  await send(rootWs,{type:'admin',request:8,op:'group-remove',actor:memberId})
  assert.ok(!rootWs.packets.at(-1).members.some(m=>m.actor===memberId))

  // Admin cannot teleport into a closed room or solid obstacle (Arcade is closed right now).
  await send(rootWs,{type:'admin',request:9,op:'teleport',target:'self',zone:'Arcade'})
  assert.match(rootWs.packets.at(-1).error??'',/blocked or closed/i)

  // Offline root admin cannot be removed by another group admin.
  const otherAdminId='u-'+'d'.repeat(32)
  await send(rootWs,{type:'admin',request:10,op:'group-add',actor:otherAdminId,role:'admin'})
  const otherWs=makeSock(otherAdminId,false)
  await send(otherWs,{type:'hi',key:'d'.repeat(36),name:'OtherAdmin'})
  sockets.splice(sockets.indexOf(rootWs),1)
  await send(otherWs,{type:'admin',request:11,op:'group-remove',actor:rootId})
  assert.match(otherWs.packets.at(-1).error??'',/root admin/i)
  sockets.push(rootWs)

  // Repeated rotate-arcade advances arcadeLineup rev monotonically.
  world.record(rootId,'pose',{player:{game:'bricks'}})
  await send(rootWs,{type:'admin',request:12,op:'rotate-arcade'})
  const rev1=world.state.arcadeLineup?.rev??0
  await send(rootWs,{type:'admin',request:13,op:'rotate-arcade'})
  const rev2=world.state.arcadeLineup?.rev??0
  assert.ok(rev1>0&&rev2>rev1,`expected rotate-arcade rev to increase (${rev1} -> ${rev2})`)
})

test('Admin rotate-arcade atomicity oracle • fixture write and admin-edit event commit inside one transactionSync and roll back together on failure',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  let txCount=0
  const world=new SuperWorld({
    storage:{
      sql,
      transactionSync:fn=>{
        txCount++
        db.exec('BEGIN')
        try{const r=fn();db.exec('COMMIT');return r}
        catch(e){db.exec('ROLLBACK');throw e}
      }
    },
    getWebSockets:()=>sockets.filter(s=>s.readyState===1)
  })
  const makeSock=(user,rootAdmin=false)=>{
    let data={user,tokens:35,at:Date.now(),...(rootAdmin?{rootAdmin:true}:{})}
    const ws={readyState:1,packets:[],send:s=>ws.packets.push(JSON.parse(s)),close:()=>{ws.readyState=3},
      serializeAttachment:a=>data=structuredClone(a),deserializeAttachment:()=>structuredClone(data)}
    sockets.push(ws)
    return ws
  }
  const send=(ws,msg)=>world.webSocketMessage(ws,JSON.stringify(msg))
  const rootId='u-'+'a'.repeat(32),peerId='u-'+'b'.repeat(32)
  const rootWs=makeSock(rootId,true),peerWs=makeSock(peerId,false)

  await send(rootWs,{type:'hi',key:'a'.repeat(36),name:'Root'})
  await send(peerWs,{type:'hi',key:'b'.repeat(36),name:'Peer'})
  rootWs.packets.length=0
  peerWs.packets.length=0

  // Seed a pose event so rotateArcade produces a non-null lineup, then commit inside one transactionSync.
  world.record(rootId,'pose',{player:{game:'bricks'}})
  txCount=0
  await send(rootWs,{type:'admin',request:1,op:'rotate-arcade'})

  assert.equal(txCount,1,'rotate-arcade must commit fixture write and admin-edit record in exactly one transactionSync')
  const rows=sql.exec("SELECT rev, value FROM fixtures WHERE key='arcadeLineup'")
  assert.equal(rows.length,1)
  assert.equal(rows[0].rev,world.state.arcadeLineup.rev)
  assert.deepEqual(JSON.parse(rows[0].value),world.state.arcadeLineup.value)
  const adminEvents=sql.exec("SELECT kind, payload FROM events WHERE kind='admin-edit'")
  assert.equal(adminEvents.length,1)
  assert.equal(JSON.parse(adminEvents[0].payload).key,'arcadeLineup')
  assert.ok(peerWs.packets.some(pkt=>pkt.type==='edit'&&pkt.key==='arcadeLineup'))
  const ack=rootWs.packets.find(pkt=>pkt.type==='admin'&&pkt.request===1)
  assert.equal(ack?.ok,true)
  assert.deepEqual(ack?.lineup,['bricks'])

  // Fault injection: if record() throws inside transactionSync, fixture write rolls back, state stays untouched, and no edit broadcasts.
  const prevState=structuredClone(world.state.arcadeLineup)
  const prevFixture={...sql.exec("SELECT rev, value FROM fixtures WHERE key='arcadeLineup'")[0]}
  const prevPeerCount=peerWs.packets.length
  const origRecord=world.record.bind(world)
  world.record=(actor,kind,payload)=>{
    if(kind==='admin-edit')throw new Error('Event log full')
    return origRecord(actor,kind,payload)
  }
  await assert.rejects(()=>send(rootWs,{type:'admin',request:2,op:'rotate-arcade'}),/Event log full/)
  assert.deepEqual({...sql.exec("SELECT rev, value FROM fixtures WHERE key='arcadeLineup'")[0]},prevFixture)
  assert.deepEqual(world.state.arcadeLineup,prevState)
  assert.equal(peerWs.packets.length,prevPeerCount)
})


