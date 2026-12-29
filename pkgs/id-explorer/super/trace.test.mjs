import test from 'node:test'
import assert from 'node:assert/strict'
import {setTimeout as wait} from 'node:timers/promises'
import {connect,movementOnly} from './sync.mjs'
import {validateTrace,SuperWorld} from './world.mjs'
import {spawn} from './floor.mjs'

const home={...spawn,n:0}
const actor=hex=>'u-'+hex.repeat(64)

// One JSON store survives simulated reloads. Reusing a store for two actors
// is intentional. The client must also check the actor inside the snapshot.
function device(t) {
  const store=new Map(),browser=new EventTarget(),sockets=[]
  class Socket {
    constructor(){this.readyState=0;this.sent=[];sockets.push(this)}
    send(raw){this.sent.push(JSON.parse(raw))}
    receive(packet){this.onmessage({data:JSON.stringify(packet)})}
    close(){this.readyState=3;this.onclose?.({code:1000})}
  }
  const originals={}
  for(const [k,value] of Object.entries({window:browser,navigator:{onLine:false},
    location:{href:'https://hotel.example/try/super/'},WebSocket:Socket})){
    originals[k]=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{value,configurable:true})
  }
  let session,frameAt
  const save=(k,value)=>store.set(k,JSON.stringify(value))
  const local=(k,f)=>store.has(k)?JSON.parse(store.get(k)):f
  const emit=type=>browser.dispatchEvent(new Event(type))
  const offline=()=>{navigator.onLine=false;emit('offline')}
  const cache=()=>local('room.v1')
  async function start(owner='guest') {
    session?.stop()
    const player={...spawn,name:'Cedar',jump:0}
    const tab={player}
    session=tab.sync=connect({player,frameTime:()=>frameAt,owner:()=>owner,local,save,log(){},say(){},onClose(){},
      recover(fn){tab.confirm=fn}})
    // Restoration is gated on the same asynchronous digest as socket hello.
    for(let i=0;i<1000&&session.validating();i++)await wait(2)
    assert.equal(session.validating(),false)
    return tab
  }
  t.after(()=>{
    session?.stop()
    for(const [k,old] of Object.entries(originals)){
      if(old)Object.defineProperty(globalThis,k,old)
      else delete globalThis[k]
    }
  })
  async function join(point=home){
    navigator.onLine=true
    emit('online')
    const ws=sockets.at(-1)
    assert.equal(ws.readyState,0)
    ws.readyState=1
    await ws.onopen()
    const hi=ws.sent[0]
    assert.ok(hi.expected)
    ws.receive({type:'welcome',player:{x:point.x,y:point.y,id:hi.expected},n:point.n,people:[],state:{}})
    return ws
  }
  async function walk(owner='guest',count=2){
    const {player,sync}=await start(owner)
    await join()
    offline()
    for(let i=0;i<count;i++){player.x++;sync.pose()}
    emit('pagehide')
    return {player,sync}
  }
  return {cache,save,local,join,walk,start,offline,emit,frameTime(at){frameAt=at}}
}

test('Reload oracle • resume a provisional offline tail, extend it and gate writes until exact server acceptance',async t=>{
  const d=device(t)
  const a=await d.walk()
  assert.deepEqual(d.cache().anchor,home)
  assert.equal(d.cache().motion.points.length,2)
  a.player.x++ // between the last sampled pose and suspension
  d.emit('visibilitychange')
  assert.equal(d.cache().motion.points.length,3)
  const {player,sync}=await d.start()
  assert.equal(player.x,home.x+3)
  assert.equal(sync.online(),false)
  player.x++
  sync.pose()
  const ws=await d.join()
  assert.equal(ws.sent[0].points,undefined)
  const trace=ws.sent[1].points
  assert.deepEqual(trace.map(p=>p.n),[1,2,3,4])
  assert.ok(validateTrace(home,trace,1000))
  ws.receive({type:'ack',...home})
  assert.equal(sync.validating(),true)
  assert.equal(sync.chat('not yet'),false)
  assert.equal(sync.writable('fridge'),false)
  ws.receive({type:'ack',...trace.at(-1)})
  assert.equal(sync.online(),true)
  assert.deepEqual(d.cache().anchor,{...home,x:home.x+4,n:4})
  assert.deepEqual(d.cache().motion.points,[])
  d.offline()
  const next=await d.start()
  assert.equal(next.player.x,home.x+4)
  assert.equal((await d.join(d.cache().anchor)).sent.length,1)
})

test('Lost receipt oracle • a matching authoritative prefix is retired once and only the remaining suffix is sent',async t=>{
  const d=device(t)
  await d.walk()
  const [one,two]=d.cache().motion.points
  const tab=await d.start()
  const ws=await d.join(one)
  assert.deepEqual(ws.sent[1].points,[two])
  ws.receive({type:'ack',...one})
  assert.equal(tab.sync.online(),false)
  ws.receive({type:'ack',...two})
  assert.equal(tab.sync.online(),true)
})

test('Terminal receipt oracle • a reconnect proving the final saved sample retires it without another submission',async t=>{
  const d=device(t)
  await d.walk()
  const last=d.cache().motion.points.at(-1)
  const tab=await d.start()
  const ws=await d.join(last)
  assert.equal(ws.sent.length,1)
  assert.equal(tab.sync.online(),true)
  assert.deepEqual(d.cache().motion.points,[])
  assert.equal(d.cache().anchor.n,last.n)
})

test('Refusal oracle • disputed paths stay offline across reload until confirmation, without resending an invalid prefix',async t=>{
  const d=device(t)
  await d.walk()
  const a=await d.start()
  const ws=await d.join()
  ws.receive({type:'recover',...home})
  assert.equal(a.sync.online(),false)
  assert.equal(d.cache().motion.hold,true)
  assert.deepEqual(d.cache().motion.points,[])
  assert.equal(d.cache().motion.review.at(-1).x,home.x+2)
  d.offline()
  const b=await d.start()
  assert.equal(b.player.x,home.x+2)
  assert.equal(b.confirm(),false)
  assert.equal(b.sync.writable('fridge'),false)
  const newest={...home,x:home.x-15,n:4}
  const returned=await d.join(newest)
  assert.equal(returned.sent.length,1)
  assert.equal(b.sync.online(),false)
  assert.equal(b.player.x,home.x+2)
  assert.deepEqual(d.cache().anchor,home)
  assert.equal(b.confirm(),true)
  assert.equal(d.cache().motion.review,undefined)
  assert.equal(b.player.x,newest.x)
  assert.deepEqual(d.cache().anchor,newest)
  assert.equal(d.cache().motion.hold,false)
})

test('Review oracle • swapped owner and malformed review tails cannot restore a rejected prediction',async t=>{
  const d=device(t)
  const first=actor('a')
  await d.walk(first)
  await d.start(first)
  const ws=await d.join()
  ws.receive({type:'recover',...home})
  d.offline()
  const held=d.cache()
  assert.equal(held.motion.review.length,2)
  assert.equal((await d.start(actor('b'))).player.x,home.x)
  held.motion.review.at(-1).n+=1
  d.save('room.v1',held)
  const tab=await d.start(first)
  assert.equal(tab.player.x,home.x)
  assert.equal((await d.join()).sent.length,1)
  assert.equal(tab.sync.online(),false)
  assert.ok(tab.confirm())
})

for(const [kind,a,b] of [['account change',actor('a'),actor('b')],['anonymous fallback',actor('a'),'guest'],['rotated guest key','guest','guest']]){
  test('Profile oracle • '+kind+' cannot inherit another trace',async t=>{
    const d=device(t)
    const first=await d.walk(a)
    first.sync.stop()
    if(a==='guest')d.save('visitor.v1',crypto.randomUUID())
    const second=await d.start(b)
    assert.equal(second.player.x,home.x)
    const ws=await d.join()
    assert.equal(ws.sent.length,1)
    assert.equal(second.sync.online(),true)
    d.offline()
    second.sync.stop()
  })
}

test('Journal boundary oracle • all 1024 samples survive reload and eight exact receipts gate writes',async t=>{
  const d=device(t)
  await d.walk('guest',1024)
  const {motion}=d.cache()
  assert.equal(motion.hold,false)
  assert.equal(motion.points.length,1024)
  const {sync,player}=await d.start()
  assert.equal(player.x,home.x+1024)
  const ws=await d.join()
  for(let i=0;i<8;i++){
    assert.equal(ws.sent.length,i+2)
    const batch=ws.sent.at(-1)
    assert.equal(batch.catchUp,true)
    assert.equal(batch.more,i<7)
    assert.deepEqual(batch.points,motion.points.slice(i*128,(i+1)*128))
    assert.ok(Buffer.byteLength(JSON.stringify(batch))<=24576)
    assert.equal(sync.validating(),true)
    assert.equal(sync.writable('fridge'),false)
    ws.receive({type:'ack',...batch.points.at(-1)})
  }
  assert.equal(sync.online(),true)
  assert.equal(sync.validating(),false)
  assert.equal(d.cache().anchor.n,1024)
  assert.deepEqual(d.cache().motion.points,[])
})

test('Capacity oracle • no partial acceptance after exceeding the wider journal or an oversized cached array',async t=>{
  const d=device(t)
  await d.walk('guest',3073)
  assert.deepEqual(d.cache().motion.points,[])
  assert.equal(d.cache().motion.hold,true)
  const held=await d.start()
  assert.equal((await d.join()).sent.length,1)
  assert.equal(held.sync.online(),false)
  assert.ok(held.confirm())
  d.offline()
  held.sync.stop()
  const snapshot=d.cache()
  // Exercise the length check independently of the rejected route's hold.
  snapshot.motion.hold=false
  snapshot.motion.points=Array.from({length:3073},(_,i)=>({...snapshot.anchor,n:snapshot.anchor.n+i+1,ms:150}))
  d.save('room.v1',snapshot)
  const malformed=await d.start()
  assert.equal((await d.join()).sent.length,1)
  assert.equal(malformed.sync.online(),false)
  assert.ok(malformed.confirm())
})

test('Cache boundary oracle • reject broken sequences, impossible positions and timings, and strip non-motion data',async t=>{
  const d=device(t)
  const first=await d.walk()
  first.sync.stop()
  const original=d.cache()
  for(const patch of [{n:9},{ms:-1},{x:1e100},{y:null},{x:home.x+450}]){
    const snapshot=structuredClone(original)
    Object.assign(snapshot.motion.points[0],patch)
    d.save('room.v1',snapshot)
    const tab=await d.start()
    assert.equal(tab.player.x,home.x)
    assert.equal((await d.join()).sent.length,1)
    assert.equal(tab.sync.online(),false)
    d.offline()
    tab.sync.stop()
  }
  original.motion.points[0].secret='untrusted'
  d.save('room.v1',original)
  await d.start()
  const ws=await d.join()
  assert.deepEqual(Object.keys(ws.sent[1].points[0]).sort(),['ms','n','x','y'])
})

test('Transit oracle • a predicted tube arrival never replaces the confirmed checkpoint on disk',async t=>{
  const d=device(t)
  const {sync,player}=await d.start()
  const origin={x:0,y:0,n:9}
  await d.join(origin)
  sync.transit({phase:'start'})
  player.x=2176
  sync.transit({phase:'finish'})
  d.emit('pagehide')
  assert.deepEqual(d.cache().anchor,origin)
  d.offline()
  const tab=await d.start()
  assert.equal(tab.player.x,0)
})


test('Locked account oracle • only movement for the same actor can update the frozen room',()=>{
  const old={state:{door:false},people:[{id:'A'}],anchor:home,motion:{actor:'A',points:[]}}
  const update={state:{door:true},people:[],anchor:{x:0,y:-1800,n:4},motion:{actor:'A',points:[{x:0,y:-1801,n:5,ms:150}]}}
  assert.deepEqual(movementOnly(old,update),{...old,anchor:update.anchor,motion:update.motion})
  assert.equal(movementOnly({...old,motion:{actor:'B'}},update),null)
})

test('Warehouse path oracle • preserve turns, unsampled last step and minutes of continuous walking across reload',async t=>{
  const d=device(t)
  const begin={x:4352,y:-3584,n:10}
  const {sync,player}=await d.start(actor('a'))
  await d.join(begin)
  d.offline()
  for(let i=0;i<6000;i++){
    player.x+=10
    sync.pose(.04)
  }
  const turn=player.x
  for(let i=0;i<4;i++){
    player.y-=8
    sync.pose(.04)
  }
  d.emit('pagehide')
  const path=d.cache().motion.points
  assert.ok(path.length>128&&path.length<1024)
  assert.equal(path.at(-2).x,turn)
  assert.equal(path.at(-2).y,begin.y)
  const tab=await d.start(actor('a'))
  assert.equal(tab.player.x,turn)
  const ws=await d.join(begin)
  let start=begin,credit=240000
  for(let i=1;i<16&&!tab.sync.online();i++){
    const packet=ws.sent[i]
    const result=validateTrace(start,packet.points,credit,()=>false,packet.more,true)
    assert.ok(result)
    start=result
    credit=result.credit
    ws.receive({...result,type:'ack'})
  }
  assert.equal(tab.sync.online(),true)
  assert.equal(start.x,turn)
  assert.equal(start.y,begin.y-32)
  d.offline()
  tab.player.y--
  const joined=await d.join(start)
  assert.equal(joined.sent[1].points.at(-1).y,begin.y-33)
  assert.equal(tab.player.y,begin.y-33)
  assert.equal(validateTrace(begin,path.slice(0,128),1,()=>false,true,true),null)
})

test('Warehouse collision oracle • an offline right angle stays out of the blocked chord',async t=>{
  const d=device(t)
  const begin={x:0,y:-100,n:2}
  const {sync,player}=await d.start()
  await d.join(begin)
  d.offline()
  for(let i=0;i<4;i++){player.x+=10;sync.pose(.04)}
  for(let i=0;i<4;i++){player.y-=10;sync.pose(.04)}
  const ws=await d.join(begin)
  const points=ws.sent[1].points
  const blocked=p=>p.x>12&&p.x<28&&p.y< -112&&p.y> -128
  assert.equal(validateTrace(begin,[{...points.at(-1),ms:320}],320,blocked),null)
  assert.deepEqual(points.map(p=>[p.x,p.y]),[[40,-100],[40,-140]])
  assert.ok(validateTrace(begin,points,320,blocked))
})

test('Durable anchor oracle • legal tabletop support survives rejoin and a solo Warehouse replay spends only real elapsed time',async t=>{
  const {DatabaseSync}=await import('node:sqlite')
  const db=new DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const world=new SuperWorld({storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>[]})
  async function join(id,x,y,elapsed){
    const now=Date.now()
    sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',id,x,y,5,now-elapsed)
    let att={user:id,tokens:35,at:now}
    const packets=[]
    const ws={readyState:1,close(){this.readyState=3},send:raw=>packets.push(JSON.parse(raw)),
      serializeAttachment:v=>att=structuredClone(v),deserializeAttachment:()=>structuredClone(att)}
    const post=m=>world.webSocketMessage(ws,JSON.stringify(m))
    await post({type:'hi',key:'a'.repeat(36)})
    return {post,packets}
  }
  const table=await join('table',-1130,3120,5000)
  assert.equal(table.packets[0].player.x,-1130)
  assert.equal(table.packets[0].player.jump,25)
  assert.equal(table.packets[0].n,5)
  const origin={x:2176,y:-1792}
  const run=async (id,time)=>{
    const {post,packets}=await join(id,origin.x,origin.y,time)
    for(let i=0;i<2;i++){
      const points=Array.from({length:128},(_,j)=>({...origin,x:origin.x+(i*128+j+1)*250,n:6+i*128+j,ms:700}))
      await post({type:'pose',points,catchUp:true,more:i===0})
      if(packets.at(-1).type==='recover')break
    }
    return packets.at(-1)
  }
  const end=await run('solo',180000)
  assert.equal(end.type,'ack')
  assert.equal(end.x,origin.x+64000)
  assert.equal(end.n,261)
  assert.equal((await run('too-fast',119000)).type,'recover')
})

test('Sprint oracle • a pose sent late after its frame does not shorten the next step below the speed limit',async t=>{
  const d=device(t),clock=t.mock.method(performance,'now')
  const {player,sync}=await d.start()
  const ws=await d.join()
  const poses=()=>ws.sent.filter(m=>m.type==='pose'&&m.points.length)
  // Sprint at 380 px/s. Frames are on time, but the first pose leaves 25 ms
  // after its frame, as when that frame was slow to draw.
  const step=(frame,sent,seconds)=>{
    player.x+=380*seconds
    d.frameTime(frame)
    clock.mock.mockImplementation(()=>sent)
    sync.pose()
  }
  const t0=performance.now()+1000
  step(t0,t0,0.15)
  step(t0+150,t0+175,0.15)
  step(t0+300,t0+300,0.15)
  const points=poses().flatMap(m=>m.points)
  assert.equal(points.length,3)
  assert.ok(validateTrace(home,points,5000),'every honest sprint step passes the server check')
})

test('Warehouse reconnect oracle • a second drop retains only the unspent server time at the exact receipt',async t=>{
  const {DatabaseSync}=await import('node:sqlite')
  const db=new DatabaseSync(':memory:')
  t.after(()=>db.close())
  const clock=1800000000000
  t.mock.method(Date,'now',()=>clock)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const ctx={storage:{sql,transactionSync:fn=>{
    db.exec('BEGIN')
    try{const result=fn();db.exec('COMMIT');return result}
    catch(e){db.exec('ROLLBACK');throw e}
  }},getWebSockets:()=>[]}
  const origin={x:2176,y:-1792,n:5}
  const steps=(offset,count)=>Array.from({length:count},(_,i)=>({
    x:origin.x+(offset+i+1)*250,y:origin.y,n:origin.n+offset+i+1,ms:700
  }))
  const replay=(offset,count,more=false)=>({type:'pose',points:steps(offset,count),catchUp:true,more})
  // Reconstruct the authority, socket and attachment each time. Only SQLite
  // survives a dropped receipt or eviction between batches.
  async function join(id,elapsed){
    const world=new SuperWorld(ctx)
    if(elapsed!==undefined)sql.exec('INSERT INTO anchors VALUES(?,?,?,?,?)',id,origin.x,origin.y,origin.n,clock-elapsed)
    let a={user:id,tokens:35,at:clock}
    const packets=[]
    const ws={readyState:1,close(){this.readyState=3},send:raw=>packets.push(JSON.parse(raw)),
      serializeAttachment:v=>a=structuredClone(v),deserializeAttachment:()=>structuredClone(a)}
    const post=async packet=>{
      await world.webSocketMessage(ws,JSON.stringify(packet))
      return packets.at(-1)
    }
    await post({type:'hi',key:'a'.repeat(36),batch:1,commit:1})
    return {world,post,welcome:packets[0]}
  }
  async function first(id,elapsed=180000){
    const {post}=await join(id,elapsed)
    const ack=await post(replay(0,128,true))
    assert.equal(ack.type,'ack')
    assert.equal(ack.n,133)
  }

  await first('walk')
  const next=await join('walk')
  assert.equal(next.welcome.n,133)
  assert.equal(next.welcome.player.x,origin.x+32000)
  assert.equal((await next.post(replay(128,128,true))).type,'ack')
  const final=await join('walk')
  assert.equal(final.welcome.n,261)
  const end=await final.post(replay(256,16))
  assert.equal(end.type,'ack')
  assert.equal(end.x,origin.x+68000)
  assert.equal(end.n,277)
  assert.equal(sql.exec('SELECT count(*) AS n FROM replay_balances')[0].n,0)

  // 32,000 px consumes exactly 80,000 ms including the ordinary 500 ms.
  // Joining again, even twice, must not manufacture a fresh allowance.
  await first('spent',79500)
  await join('spent')
  const spent=await join('spent')
  const tiny={...steps(128,1)[0],x:origin.x+32040}
  assert.equal((await spent.post({type:'pose',points:[tiny],catchUp:true})).type,'recover')

  await first('live')
  const live=await join('live')
  assert.equal((await live.post({type:'pose',points:steps(128,1)})).type,'recover')
  await first('stale')
  sql.exec("UPDATE anchors SET x=x+10 WHERE id='stale'")
  const stale=await join('stale')
  assert.equal((await stale.post(replay(128,1))).type,'recover')
  await first('closed')
  const closed=await join('closed')
  closed.world.blocked=p=>p.x>origin.x+32100
  assert.equal((await closed.post(replay(128,1))).type,'recover')
})
