import test from 'node:test'
import assert from 'node:assert/strict'
import {setTimeout as wait} from 'node:timers/promises'
import {connect} from './sync.mjs'
import {validateTrace} from './world.mjs'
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
  let session
  const save=(k,value)=>store.set(k,JSON.stringify(value))
  const local=(k,f)=>store.has(k)?JSON.parse(store.get(k)):f
  const emit=type=>browser.dispatchEvent(new Event(type))
  const offline=()=>{navigator.onLine=false;emit('offline')}
  const cache=()=>local('room.v1')
  async function start(owner='guest') {
    session?.stop()
    const player={...spawn,name:'Cedar',jump:0}
    const tab={player}
    session=tab.sync=connect({player,owner:()=>owner,local,save,log(){},say(){},onClose(){},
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
  return {cache,save,local,join,walk,start,offline,emit}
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
  d.offline()
  const b=await d.start()
  const newest={...home,x:home.x-15,n:4}
  const returned=await d.join(newest)
  assert.equal(returned.sent.length,1)
  assert.equal(b.sync.online(),false)
  assert.equal(b.confirm(),true)
  assert.equal(b.player.x,newest.x)
  assert.deepEqual(d.cache().anchor,newest)
  assert.equal(d.cache().motion.hold,false)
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

test('Capacity oracle • no partial acceptance after movement 1025 or an oversized cached array',async t=>{
  const d=device(t)
  await d.walk('guest',1025)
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
  snapshot.motion.points=Array.from({length:1025},(_,i)=>({...snapshot.anchor,n:snapshot.anchor.n+i+1,ms:150}))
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
