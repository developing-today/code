import test from 'node:test'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {SuperWorld,rallyTurn,superRequest,validateTrace,destination,allowedEdit,obstacleMap,controls} from './world.mjs'
import {spawn} from './floor.mjs'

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
  assert.ok(blocked({x:2700,y:480}))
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
    ['cards',-1030,3118],['cards',-865,4530],['fridge',704,1540],
    ['pool',407,1310],['chess',550,1700],['music',-1010,3950],['tune',-1100,1980],
  ]) {
    assert.ok(controlsHere.interaction(key,spawn,{}).error,key)
    assert.equal(controlsHere.interaction(key,{x,y},{}).error,undefined,key)
  }
  assert.ok(controlsHere.interaction('fridge',{x:885,y:1540},{}).error)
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
  assert.ok(allowedEdit('ball0',{...north,x:-999},0,0,[]))
})

test('warehouse address oracle • 4×4 district rules and source proximity agree both ways',()=>{
  const home={x:0,y:0}
  for(let x=0;x<10;x++) for(let y=0;y<10;y++){
    const target={x,y},out=destination(home,{source:home,target})
    if(x%4===3&&y%4===3) {assert.equal(out,null);continue}
    assert.equal(out.x,x*1088-(x%4||y%4?0:112))
    assert.equal(out.y,-y*896)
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
  const hi={type:'hi',key:'a'.repeat(36),name:'Row',id:'forged',avatar:{bad:true},face:-1,moving:true}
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
  assert.deepEqual(event.player.trip,[clock,0,0,101*1088,-2*896,0])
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
  assert.equal(rider.packets.at(-1).x,101*1088)
  assert.equal(c.packets.at(-1).player.trip,undefined)
  assert.equal(c.packets.at(-1).player.y,-2*896)
  await post(rider,{type:'trip',phase:'start',source:target,target:source,returning:true})
  assert.equal(c.packets.at(-1).player.trip[5],1)
  await post(rider,{type:'trip',phase:'cancel'})
  assert.equal(c.packets.at(-1).player.trip,undefined)
  assert.equal(c.packets.at(-1).player.x,101*1088)
  const log=sql.exec("SELECT payload FROM events WHERE kind='trip' ORDER BY seq").map(row=>JSON.parse(row.payload))
  assert.deepEqual(log.map(e=>e.phase),['start','finish','start','cancel'])
  assert.deepEqual(log[0].trip,event.player.trip)

  // A pending frame is only a delivery optimization. Every receipt must have
  // its own log record, and a late join must not replay pre-welcome movement.
  const mover=visitor('walker')
  await post(mover,{...hi,batch:1})
  for(const n of [1,2]){
    clock+=150
    await post(mover,{type:'pose',points:[{x:spawn.x+n,y:spawn.y,n,ms:150}]})
    assert.equal(mover.packets.at(-1).type,'ack')
    assert.equal(mover.packets.at(-1).n,n)
  }
  assert.equal(world.frame.players.length,2)
  assert.deepEqual(sql.exec("SELECT payload FROM events WHERE kind='pose' AND actor='walker' ORDER BY seq")
    .map(row=>JSON.parse(row.payload).player.x),[spawn.x+1,spawn.x+2])
  assert.equal(sql.exec("SELECT n FROM anchors WHERE id='walker'")[0].n,2)
  const observer=visitor('observer')
  await post(observer,{...hi,batch:1})
  assert.equal(world.frame,null)
  assert.deepEqual(observer.packets.map(m=>m.type),['welcome','ack'])
  assert.equal(observer.packets[0].people.find(q=>q.id==='walker').x,spawn.x+2)
  assert.deepEqual(c.packets.slice(-3).map(m=>m.player.id),['walker','walker','observer'])

  const g1=visitor('g1'),g2=visitor('g2')
  for(const g of [g1,g2])await post(g,{...hi,batch:1,commit:1})
  const move=(ws,n)=>post(ws,{type:'pose',points:[{x:spawn.x+n,y:spawn.y,n,ms:150}]})
  const acks=ws=>ws.packets.filter(m=>m.type==='ack').map(m=>m.n)
  const commits=()=>sql.exec("SELECT actor FROM events WHERE kind='pose' AND actor IN ('g1','g2') ORDER BY seq").map(row=>row.actor)
  await move(g1,1)
  await move(g2,1)
  assert.deepEqual(acks(g1),[0])
  assert.deepEqual(commits(),[])
  assert.equal(world.commits.moves.size,2)
  await move(g1,2)
  assert.deepEqual(acks(g1),[0,1])
  assert.deepEqual(acks(g2),[0,1])
  assert.deepEqual(commits(),['g1','g2'])
  await post(observer,{type:'chat',text:'ready'})
  assert.deepEqual(acks(g1),[0,1,2])
  assert.deepEqual(commits(),['g1','g2','g1'])
  assert.equal(sql.exec("SELECT n FROM anchors WHERE id='g1'")[0].n,2)
  assert.deepEqual(observer.packets.slice(-2).map(m=>m.type),['poses','chat'])
  assert.deepEqual(observer.packets.at(-2).players.map(p=>p.id),['g1','g2','g1'])
  await move(g1,3)
  await move(g2,2)
  ctx.storage.transactionSync=()=>{throw Error('Storage unavailable')}
  assert.throws(()=>world.commitPoses(),/Storage unavailable/)
  assert.deepEqual(commits(),['g1','g2','g1'])
  assert.deepEqual(acks(g1),[0,1,2])
  assert.deepEqual(acks(g2),[0,1])
  assert.equal(g1.readyState,3)
  assert.equal(g2.readyState,3)
})

test('motion frame oracle • mixed protocols, barriers, stale timer, bounded order and idle peers',t=>{
  const timers=[]
  t.mock.method(globalThis,'setTimeout',(fn,ms)=>{
    assert.equal(ms,5)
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
  const a=add('a'),b=add('b')
  world.queuePose(a,{id:'a',x:1})
  assert.equal(b.packets.pop().type,'pose')
  assert.equal(timers.length,0)
  const legacy=add('old',0),idle=add(null),c=add('c')
  const first={id:'a',x:2}
  world.queuePose(a,first)
  first.x=3
  world.queuePose(b,{id:'b',x:10})
  world.queuePose(a,first)
  assert.equal(c.packets.length,0)
  world.publish({type:'chat',text:'hello'})
  assert.deepEqual(c.packets.map(m=>m.type),['poses','chat'])
  assert.deepEqual(c.packets[0].players.map(p=>p.x),[2,10,3])
  assert.deepEqual(a.packets,c.packets)
  assert.deepEqual(legacy.packets.map(m=>m.type),['pose','pose','pose','chat'])
  assert.deepEqual(legacy.packets.slice(0,3).map(m=>m.player.x),[2,10,3])
  world.queuePose(a,{id:'a',x:4})
  timers[0]() // an obsolete callback must not deliver a subsequent frame
  assert.equal(c.packets.length,2)
  timers[1]()
  assert.equal(c.packets.at(-1).players[0].x,4)
  assert.equal(a.packets.length,2) // no self-only frames
  for(let x=5;x<=100;x++)world.queuePose(a,{id:'a',x})
  assert.equal(c.packets.at(-1).players.length,96)
  assert.equal(c.packets.at(-1).players.at(-1).x,100)
  assert.equal(world.frame,null)
  world.queuePose(a,{id:'a',x:101})
  world.webSocketClose(a,1000)
  assert.deepEqual(c.packets.slice(-2).map(m=>m.type),['poses','leave'])
  assert.equal(idle.packets.length,0)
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
  ws.receive({type:'pose',at:20000,player:{id:'other',x:0,y:0,trip:[18000,0,0,1088,0,0]}})
  const passenger=sync.people()[0]
  assert.ok(passenger.x>0&&passenger.x<1088)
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
