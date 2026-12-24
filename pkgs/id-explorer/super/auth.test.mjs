import assert from 'node:assert/strict'
import test from 'node:test'
import {createHash} from 'node:crypto'
import {hotelScope} from './places.mjs'
import {connect} from './sync.mjs'
import {SuperWorld} from './world.mjs'

const account='u-'+'7'.repeat(64),other='u-'+'8'.repeat(64)
const settle=()=>new Promise(done=>setImmediate(done))

const room={owner:'u-'+'a'.repeat(32),invite:'c'.repeat(64)}
const changed=()=>Object.assign(new Event('storage'),{key:'id.launchpad.auth-changed'})

async function browser(t,route=null,scope=account,storage=new Map()){
  const sockets=[],timers=new Map(),tab=new EventTarget(),doc=new EventTarget()
  const events={id:scope==='guest'?null:scope,requests:0,revoked:0,denied:0,concealed:0,ms:0}
  const player={x:0,y:0}
  let sync
  const restore=[]
  t.after(()=>{
    try {sync?.stop()} finally {for(const fn of restore)fn()}
  })
  function bind(k,value){
    const old=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{configurable:true,value})
    restore.push(()=>{if(old)Object.defineProperty(globalThis,k,old);else delete globalThis[k]})
  }
  let opened
  const opening=new Promise(resolve=>{opened=resolve})
  class Socket {
    constructor(url){this.url=url;this.sent=[];this.readyState=0;sockets.push(this);opened(this)}
    send(raw){this.sent.push(JSON.parse(raw))}
    receive(m){this.onmessage({data:JSON.stringify(m)})}
    async welcome(){
      this.readyState=1
      await this.onopen()
      const place=route?{owner:route.owner,name:'Friends',public:false,rev:0}:undefined
      this.receive({type:'welcome',place,state:{},people:[],n:0,freight:{actor:this.sent[0].expected,entries:[]},player:{id:this.sent[0].expected,x:0,y:0}})
    }
    close(code=1000){
      if(this.readyState===3)return
      this.code=code
      this.readyState=3
      this.onclose({code})
    }
  }
  bind('setInterval',(fn,ms)=>{timers.set(ms,fn);return fn})
  bind('clearInterval',()=>{})
  bind('window',tab)
  bind('document',doc)
  bind('location',{href:'https://hotel.example/try/super/'})
  bind('navigator',{onLine:true})
  bind('performance',{now:()=>events.ms})
  bind('WebSocket',Socket)
  bind('fetch',async(path,opts)=>{
    events.requests++
    events.path=path
    events.cache=opts.cache
    if(events.outage)throw Error('Temporary outage')
    return {ok:true,json:async()=>({id:events.id})}
  })
  sync=connect({owner:()=>scope,local:(k,v)=>storage.get(k)??v,save:(k,v)=>storage.set(k,v),say(){},player,roomDenied:()=>events.denied++,
    accountChanged:()=>events.revoked++,concealPrivate:()=>events.concealed++},route)
  await (await opening).welcome()
  return {sockets,sync,events,tab,doc,player,heartbeat:()=>timers.get(15000)()}
}

test('official hotel • returning profiles arrive twice with the identity expected by the room',async t=>{
  for(const actor of [{id:account,admin:false},{id:account,guest:true,admin:false}]){
    const storage=new Map()
    let first
    for(let load=0;load<2;load++)await t.test((actor.guest?"guest":"account")+" load "+load,async t=>{
      const {sync,sockets,events}=await browser(t,null,hotelScope(actor),storage)
      const hello=sockets[0].sent[0]
      const input=actor.guest?'guest:'+hello.key:'super:'+actor.id
      const expected=(actor.guest?'g-':'u-')+createHash('sha256').update(input).digest('hex').slice(0,32)
      assert.equal(hello.expected,expected)
      first??=expected
      assert.equal(expected,first)
      assert.equal(sync.online(),true)
      assert.equal(events.revoked,0)
    })
  }
})

test('official hotel • absent or malformed catalog actors cannot select an account',()=>{
  for(const actor of [null,{}, {id:'invalid'}, {id:account,guest:null}, {id:'u-'+'0'.repeat(64)}])
    assert.equal(hotelScope(actor),'guest')
  assert.equal(hotelScope({id:account,guest:false}),account)
})

test('room logout • a storage hint shuts the socket before checking the account even in a hidden tab',async t=>{
  const {tab,doc,sockets,sync,events}=await browser(t,room)
  assert.equal(await sync.rooms.ready,true)
  assert.equal(sockets[0].url.search,'?place='+room.owner)
  assert.equal(sockets[0].sent[0].invite,room.invite)
  doc.hidden=true
  events.id=null
  tab.dispatchEvent(changed())
  assert.equal(sockets[0].readyState,3)
  assert.equal(events.concealed,1)
  await settle()
  assert.equal(events.revoked,1)
  assert.equal(sync.online(),false)
})

test('room reconnect • failed upgrade after confirmed logout locks a previously admitted room',async t=>{
  const {sockets,events}=await browser(t,room)
  events.id=null
  sockets[0].close(1006)
  await settle()
  assert.equal(events.revoked,1)
})

test('room restore • network failure is not logout, a later pageshow detects the switch while disconnected',async t=>{
  const {tab,sockets,events}=await browser(t,room)
  events.outage=true
  sockets[0].close(1006)
  await settle()
  assert.equal(events.revoked+events.denied,0)
  events.outage=false
  events.id=other
  tab.dispatchEvent(new Event('pageshow'))
  await settle()
  assert.equal(events.revoked,1)
})

test('room eviction • a duplicate window cannot keep a detached private room visible',async t=>{
  const {sockets,events}=await browser(t,room)
  sockets[0].close(4001)
  assert.equal(events.denied,1)
})

test('official hotel • a guest signs in from a second tab',async t=>{
  const {tab,events,sync,sockets}=await browser(t,null,'guest')
  assert.equal(sockets[0].url.search,'')
  events.id=account
  tab.dispatchEvent(changed())
  assert.equal(sync.online(),false)
  await settle()
  assert.equal(events.revoked,1)
})

test('account oracle • mail preflight fails closed on outage, actual logout closes the stale transport',async t=>{
  const {events,sync,sockets}=await browser(t)
  events.outage=true
  assert.ok((await sync.postcard({op:'list'})).error)
  assert.equal(events.path,'/try/player/profile')
  assert.equal(events.cache,'no-store')
  assert.equal(sync.online(),true)
  events.outage=false
  const request=sync.postcard({op:'list'})
  await settle()
  const ws=sockets[0],packet=ws.sent.at(-1)
  assert.equal(packet.type,'postcard')
  ws.receive({type:'postcard',request:packet.request,cards:[]})
  assert.deepEqual((await request).cards,[])
  events.id=null
  assert.ok((await sync.postcard({op:'list'})).error)
  assert.equal(events.revoked,1)
  assert.equal(ws.readyState,3)
  assert.equal(ws.sent.filter(m=>m.type==='postcard').length,1)
  assert.equal(sync.online(),false)
})

test('tab oracle • storage hint cancels pending mail synchronously, stale frames and future storage values are ignored after stop',async t=>{
  const {tab,sockets,sync,events}=await browser(t)
  const pending=sync.postcard({op:'list'})
  await settle()
  const notice=()=>Object.assign(new Event('storage'),{key:'id.launchpad.auth-changed',newValue:'never-trust-this'})
  tab.dispatchEvent(notice())
  assert.equal(sockets[0].readyState,3)
  assert.equal(events.concealed,1)
  assert.equal(sync.online(),false)
  sockets[0].receive({type:'postcard',request:1,cards:[{body:'stale'}]})
  assert.ok((await pending).error)
  assert.equal(events.revoked,0)
  sync.stop()
  tab.dispatchEvent(notice())
  assert.equal(events.concealed,1)
})

test('visibility oracle • focus, page restore and becoming visible use live cookie identity',async t=>{
  const {tab,doc,sync,events}=await browser(t)
  doc.hidden=true
  doc.dispatchEvent(new Event('visibilitychange'))
  assert.equal(events.requests,0)
  doc.hidden=false
  doc.dispatchEvent(new Event('visibilitychange'))
  await settle()
  tab.dispatchEvent(new Event('pageshow'))
  await settle()
  events.id=other
  tab.dispatchEvent(new Event('focus'))
  await settle()
  assert.equal(events.requests,3)
  assert.equal(sync.online(),false)
  assert.equal(events.revoked,1)
})

test('renewal oracle • defer busy renewal, rejoin at idle, preserve unconfirmed movement through a forced renewal',async t=>{
  const {events,heartbeat,player,sockets,sync}=await browser(t)
  const first=sockets[0]
  events.ms=12*60000
  first.receive({type:'pong'})
  player.game='rally'
  heartbeat()
  assert.equal(first.readyState,1)
  player.game=''
  heartbeat()
  assert.equal(first.code,4003)
  const second=sockets[1]
  await second.welcome()
  player.x=2
  sync.pose()
  second.close(4003)
  const third=sockets[2]
  await third.welcome()
  assert.equal(sync.validating(),true)
  const point=third.sent.at(-1).points[0]
  assert.equal(point.x,2)
  third.receive({type:'ack',...point})
  assert.ok(sync.online())
})

test('server lease oracle • pings do not extend a signed session, expired private read is never dispatched',async t=>{
  let now=1000000
  t.mock.method(Date,'now',()=>now)
  let a={user:'u-user',at:now,tokens:35,player:{id:'u-user'}}
  const ws={readyState:1,deserializeAttachment:()=>structuredClone(a),serializeAttachment:data=>{a=data},
    close:code=>{ws.code=code;ws.readyState=3},send:raw=>{ws.last=JSON.parse(raw)}}
  const world=Object.create(SuperWorld.prototype)
  world.postcards={dispatch(){assert.fail('Expired request reached the post office')}}
  now+=14*60000
  await world.webSocketMessage(ws,'{"type":"ping"}')
  assert.equal(ws.last.type,'pong')
  now+=60000
  await world.webSocketMessage(ws,'{"type":"postcard","op":"list","request":1}')
  assert.equal(ws.code,4003)
  assert.equal(ws.last.type,'pong')
})

test('private-renewal oracle (#27781) • idle renewal waits for in-flight private shop request and storage hint clears pending shop/friends',async t=>{
  const {tab,events,heartbeat,sockets,sync}=await browser(t)
  const first=sockets[0]
  events.ms=12*60000
  first.receive({type:'pong'})
  const pending=sync.shop({op:'catalog'})
  await settle()
  heartbeat()
  assert.equal(first.readyState,1)
  tab.dispatchEvent(changed())
  assert.equal(first.readyState,3)
  assert.ok((await pending).error)
})

test('#27760 station pages • ignore mismatched replies and cancel outstanding reads on account change',async t=>{
  const {sync,sockets,player,tab}=await browser(t)
  const ws=sockets[0]
  const pending=sync.stationPage(88)
  await settle()
  const sent=ws.sent.at(-1)
  assert.equal(sent.type,'freight-page')
  assert.equal(sent.actor,player.id)
  assert.equal(sent.cursor,88)
  ws.receive({...sent,actor:other,entries:[{x:8,y:0}]})
  ws.receive({...sent,request:sent.request+1,entries:[{x:12,y:0}]})
  ws.receive({...sent,entries:[{x:4,y:0}]})
  assert.deepEqual((await pending).entries,[{x:4,y:0}])
  const stale=sync.stationPage(44)
  await settle()
  tab.dispatchEvent(changed())
  assert.ok((await stale).error)
  assert.equal(sync.freight(),null)
})
