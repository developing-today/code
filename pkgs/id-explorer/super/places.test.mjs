import test from 'node:test'
import assert from 'node:assert/strict'
import {connect} from './sync.mjs'
import {account,roomURL,takeRoom,storageKey,settings,roomLink} from './places.mjs'

const scope='u-'+'a'.repeat(64),owner='u-'+'3'.repeat(32),visitor='u-'+'4'.repeat(32)
const invite='e'.repeat(64),origin='https://hotel.example'
const view={owner,name:'Side room',rev:0,public:false}
const mine={...view,allow:[visitor],block:[],invited:false}

test('Route oracle • preserve the destination while removing the invite from the current history entry',()=>{
  const location=new URL(roomURL(origin,owner,invite))
  let entry
  const history={replaceState(state,title,url){entry=new URL(url,origin)}}
  assert.equal(location.search,'')
  assert.equal(location.pathname,'/try/super/')
  assert.equal(location.hash,'#place='+owner+'&invite='+invite)
  assert.deepEqual(takeRoom({location,history}),{owner,invite})
  assert.equal(entry.href,roomURL(origin,owner))
  assert.deepEqual(takeRoom({location:entry,history}),{owner,invite:undefined})
  assert.equal(takeRoom({location:{hash:''}}),null)
  for(const hash of ['#place','#place=no','#invite='+invite,location.hash+'&invite='+invite,'#place='+owner+'&invite=bad']){
    assert.deepEqual(takeRoom({location:{origin,hash},history}),{invalid:true})
    assert.equal(entry.hash,'#place')
  }
  assert.throws(()=>roomURL(origin,owner,'password'))
})

test('Isolation oracle • distinct hotel, room and profile storage except explicitly selected profile contacts',()=>{
  const other='u-'+'b'.repeat(64)
  for(const key of ['room.v1','visitor.v1','transit.v1','seed','rally.latest','lanterns.latest','events.v1','records.personal.v1','name']){
    const keys=[storageKey(scope,null,key),storageKey(scope,owner,key),storageKey(scope,visitor,key),storageKey(other,owner,key)]
    assert.equal(keys[0],'super.'+scope+'.'+key)
    assert.equal(new Set(keys).size,4)
    assert.equal(keys[1],'super.places.'+scope+'.'+owner+'.'+key)
  }
  assert.equal(storageKey(scope,owner,'contacts.v1'),storageKey(scope,null,'contacts.v1'))
  assert.notEqual(storageKey(scope,owner,'contacts.v1'),storageKey(other,owner,'contacts.v1'))
  assert.equal(account('u-'+'0'.repeat(64)),false)
  assert.throws(()=>storageKey('guest',owner,'room.v1'))
  assert.throws(()=>storageKey(scope,'bad','room.v1'))
})

test('Access oracle • allow only distinct signed hotel IDs and bounded printable names',()=>{
  const ids=Array.from({length:65},(_,i)=>'u-'+i.toString(16).padStart(32,'0'))
  const first=ids.slice(0,64)
  assert.deepEqual(settings(owner,' Evening ',false,visitor+', '+visitor,''),{
    op:'configure',name:'Evening',public:false,allow:[visitor],block:[]})
  assert.deepEqual(settings(owner,'x'.repeat(40),true,first.join('\n'),'').allow,first)
  for(const args of [['',visitor,''],['x'.repeat(41),'',''],['a\u202eb','',''],['R',owner,''],
    ['R','',owner],['R','g-'+visitor.slice(2),''],['R',visitor,visitor],['R','',ids.join(',')],['R',ids.join(','),'']]){
    assert.throws(()=>settings(owner,args[0],true,args[1],args[2]))
  }
})

test('Transport oracle • official wire unchanged and a visitor cannot manage the room or receive policy lists',async()=>{
  const url=new URL('/api/super/world',origin)
  const hotel=roomLink(null,'guest',()=>true,()=>assert.fail())
  hotel.endpoint(url)
  assert.equal(url.search,'')
  assert.deepEqual(hotel.hello(),{})
  assert.equal(hotel.welcome({player:{id:visitor}}),true)
  assert.equal(hotel.welcome({place:view}),false)
  assert.throws(()=>roomLink({owner},'guest'))
  assert.throws(()=>roomLink({owner,invite:'x'},scope))
  const link=roomLink({owner,invite},scope,()=>true,()=>assert.fail())
  link.endpoint(url)
  assert.equal(url.search,'?place='+owner)
  assert.deepEqual(link.hello(),{place:owner,invite})
  assert.equal(link.welcome({player:{id:visitor}}),false)
  assert.equal(link.welcome({player:{id:visitor},place:{...mine,invite}}),true)
  assert.deepEqual(link.current(),view)
  assert.ok((await link.request({op:'rotate',rev:0})).error)
  link.receive({place:{...mine,rev:1,name:'Evening'}})
  link.receive({place:mine})
  assert.deepEqual(link.current(),{...view,rev:1,name:'Evening'})
})

test('Receipt oracle • require the reviewed revision and matching operation, no private labels or credentials forwarded',async t=>{
  const sent=[]
  const link=roomLink({owner},scope,()=>true,m=>sent.push(m))
  t.after(()=>link.clear())
  assert.equal(link.welcome({player:{id:owner},place:mine}),true)
  const setup=settings(owner,'Evening',false,visitor,'')
  const saving=link.request({...setup,rev:0,petname:'Secret friend',invite})
  assert.deepEqual(sent,[{type:'place',request:1,rev:0,...setup}])
  assert.ok((await link.request({op:'rotate',rev:0})).error)
  link.receive({request:1,place:{...mine,rev:1,name:'Evening'}})
  assert.deepEqual(await saving,{ok:true})
  assert.ok((await link.request({op:'rotate',rev:0})).error)
  const rotating=link.request({op:'rotate',rev:1,other:invite})
  assert.deepEqual(sent[1],{type:'place',request:2,rev:1,op:'rotate'})
  link.receive({request:1,place:{...mine,rev:1},invite:'a'.repeat(64)})
  link.receive({request:2,place:{...mine,rev:2,invited:true},invite})
  assert.deepEqual(await rotating,{invite})
  assert.equal(JSON.stringify(link.current()).includes(invite),false)
  const revoked=link.request({op:'revoke',rev:2})
  link.receive({request:3,place:{...mine,rev:3}})
  assert.deepEqual(await revoked,{ok:true})
  assert.equal(link.current().invited,false)
  const stale=link.request({op:'rotate',rev:3})
  link.receive({request:4,place:{...mine,rev:3},invite})
  assert.ok((await stale).error)
  const interrupted=link.request({op:'rotate',rev:3})
  link.clear()
  assert.ok((await interrupted).error)
  assert.equal(sent.length,5)
})

for(const valid of [true,false])test('Socket oracle • '+(valid?'revocation':'mismatched welcome')+' never falls back to the hotel',async t=>{
  const browser=new EventTarget(),sockets=[],store=new Map()
  class Socket{
    constructor(url){this.url=url.href;this.readyState=0;this.sent=[];sockets.push(this)}
    send(raw){this.sent.push(JSON.parse(raw))}
    receive(data){this.onmessage({data:JSON.stringify(data)})}
    close(code=1000){if(this.readyState===3)return;this.readyState=3;this.onclose?.({code})}
  }
  const originals={}
  let sync,denied=0
  t.after(()=>{
    sync?.stop()
    for(const [k,old] of Object.entries(originals)){
      if(old)Object.defineProperty(globalThis,k,old)
      else delete globalThis[k]
    }
  })
  for(const [k,value] of Object.entries({window:browser,location:{href:roomURL(origin,owner)},
    navigator:{onLine:true},WebSocket:Socket})){
    originals[k]=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{value,configurable:true})
  }
  const player={x:-550,y:2950}
  sync=connect({owner:()=>scope,player,local:(k,f)=>store.get(k)??f,save:(k,v)=>store.set(k,v),
    say(){},roomDenied(){denied++}},{owner,invite})
  const ws=sockets[0]
  assert.equal(ws.url,'wss://hotel.example/api/super/world?place='+owner)
  ws.readyState=1
  await ws.onopen()
  const hi=ws.sent[0]
  assert.equal(hi.invite,invite)
  assert.equal(hi.place,owner)
  assert.match(hi.expected,/^u-[a-f0-9]{32}$/)
  ws.receive({type:'welcome',player:{...player,id:hi.expected},state:{},people:[],n:0,
    place:valid?view:{...view,owner:visitor}})
  assert.equal(await sync.rooms.ready,valid)
  assert.equal(sync.online(),valid)
  if(valid){
    browser.dispatchEvent(new Event('pagehide'))
    assert.ok(store.has('room.v1'))
    ws.close(4004)
  }
  assert.equal(denied,1)
  assert.equal(sync.online(),false)
  assert.equal(JSON.stringify([...store]).includes(invite),false)
  browser.dispatchEvent(new Event('online'))
  assert.equal(sockets.length,1)
})

import {recordRecentRoom,listRecentRooms,pickRandomRoom} from './places.mjs'
test('Room select & randomizer oracle • records recent rooms and picks a different room uniformly',()=>{
  const store=new Map()
  const api={local:(k,f)=>store.has(k)?store.get(k):f,save:(k,v)=>store.set(k,v)}
  const roomA='u-'+'1'.repeat(32),roomB='u-'+'2'.repeat(32)
  recordRecentRoom(api,roomA,'Alpha')
  recordRecentRoom(api,roomB,'Beta')
  recordRecentRoom(api,roomA,'Alpha 2')
  assert.deepEqual(listRecentRooms(api),[{id:roomA,name:'Alpha 2'},{id:roomB,name:'Beta'}])
  const all=[{id:'',name:'Super Hotel (Main)'},{id:roomA,name:'Alpha 2'},{id:roomB,name:'Beta'}]
  assert.equal(pickRandomRoom(all,roomA,()=>0).id,'')
  assert.equal(pickRandomRoom(all,roomA,()=>0.99).id,roomB)
  assert.equal(pickRandomRoom([{id:'',name:'Main'}],'',()=>0.5),null)
})
