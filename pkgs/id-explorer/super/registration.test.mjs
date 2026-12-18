import test from 'node:test'
import assert from 'node:assert/strict'
import {SuperWorld} from './world.mjs'
import {openRegistration} from './registration.mjs'
import {warehouse} from './tube.mjs'

const one='u-'+'1'.repeat(32),two='u-'+'2'.repeat(32)
const origin={x:0,y:0},far={x:101,y:2},other={x:4,y:0}
async function room(t) {
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires node:sqlite');return}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  let clock=10000
  t.mock.method(Date,'now',()=>clock)
  const sql={exec:(q,...values)=>db.prepare(q).all(...values)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:f=>f()},getWebSockets:()=>sockets}
  let world=new SuperWorld(ctx)
  async function join(id,legacy=false) {
    let data={user:id,tokens:35,at:clock}
    const ws={readyState:1,packets:[],send:msg=>ws.packets.push(JSON.parse(msg)),close:()=>{ws.readyState=3},
      serializeAttachment:a=>{data=structuredClone(a)},deserializeAttachment:()=>structuredClone(data)}
    sockets.push(ws)
    ws.post=async m=>{await world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}
    await ws.post({type:'hi',expected:id,key:'c'.repeat(36),registry:legacy?undefined:1})
    ws.welcome=ws.packets[0]
    return ws
  }
  return {sql,join,
    anchor:(id,x,y)=>sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',id,x,y,0,clock),
    restart:()=>{world=new SuperWorld(ctx)},
    wait:()=>{clock+=5500}}
}
const request=(point=origin,target)=>({type:'freight',actor:one,point,target,request:1})
const depart=(source,target,returning=false)=>({type:'trip',phase:'start',source,target,returning})
const arrive={type:'trip',phase:'finish'}

test('S12 authority • authentic openings, one distance warning, private snapshots and cold restart',async t=>{
  const r=await room(t)
  if(!r)return
  r.anchor(one,114,35)
  const a=await r.join(one),b=await r.join(two)
  assert.equal(a.welcome.freight.actor,one)
  assert.deepEqual(a.welcome.freight.entries,[])
  assert.ok((await b.post(request())).error,'actor mismatch')
  assert.ok((await b.post({...request(),actor:two})).error,'too far from map')
  assert.ok((await a.post(request(other))).error,'remote activation')
  assert.ok((await a.post(request(origin,{x:103,y:3}))).error,'service void')
  const before=b.packets.length
  assert.equal((await a.post(request())).greeting,'INITIALIZED')
  assert.equal((await a.post(request())).greeting,'WELCOME')
  assert.equal((await a.post(request(origin,far))).warning,true)
  assert.equal((await a.post(request(origin,{x:0,y:101}))).warning,false)
  assert.equal(b.packets.length,before,'never broadcast the station list')
  r.restart()
  const rejoined=await r.join(one)
  assert.deepEqual(rejoined.welcome.freight,{actor:one,entries:[origin],warned:true})
  assert.equal((await rejoined.post(request())).greeting,'WELCOME')
  const unrelated=await r.join(two)
  assert.deepEqual(unrelated.welcome.freight.entries,[])
  assert.equal(unrelated.welcome.freight.warned,false)
})

test('S12 return oracle • an unopened target is rejected even if supplied in a client bookmark list',async t=>{
  const r=await room(t)
  if(!r)return
  r.anchor(one,0,0)
  const ws=await r.join(one)
  assert.equal((await ws.post(depart(origin,far))).type,'recover')
  await ws.post(request(origin,far))
  assert.equal((await ws.post(depart(origin,far))).type,'ack')
  r.wait()
  assert.equal((await ws.post(arrive)).x,101*1088)
  r.restart()
  const otherDevice=await r.join(one)
  assert.equal((await otherDevice.post({...depart(far,other,true),entries:[other]})).type,'recover')
  assert.equal((await otherDevice.post(depart(far,origin,true))).type,'ack')
  r.wait()
  const home=await otherDevice.post(arrive)
  assert.equal(home.x,0)
  assert.equal(home.y,0)
  r.anchor(one,4*1088,0)
  const next=await r.join(one)
  assert.equal((await next.post(request(other))).greeting,'REGISTERED')
  assert.equal((await next.post(request(other))).greeting,'WELCOME')
})

test('S12 compatibility • observed legacy outbound, retained receipts and narrow origin rescue',async t=>{
  const r=await room(t)
  if(!r)return
  r.anchor(one,4*1088,0)
  const old=await r.join(one,true)
  assert.equal(old.welcome.freight,undefined)
  assert.equal((await old.post(depart(other,far))).type,'ack')
  r.wait();await old.post(arrive)
  assert.equal((await old.post(depart(far,origin,true))).type,'recover')
  r.sql.exec('DELETE FROM super_stops')
  r.restart()
  const known=await r.join(one)
  assert.deepEqual(known.welcome.freight.entries,[other])
  assert.equal(known.welcome.freight.warned,true)
  r.anchor(two,101*1088,-2*896)
  const lost=await r.join(two)
  assert.ok(lost.welcome.freight.rescue)
  assert.deepEqual(lost.welcome.freight.entries,[])
  assert.equal((await lost.post(depart(far,other,true))).type,'recover')
  assert.equal((await lost.post(depart(far,origin,true))).type,'ack')
})

test('S12 retention • cache stays bounded, oldest non-origin falls out, original home remains available',async t=>{
  const r=await room(t)
  if(!r)return
  const store=openRegistration(r.sql)
  for(let i=0;i<160;i++){
    const point={x:4*i,y:0}
    store.register({id:one,x:point.x*1088,y:0},point,i===1?far:undefined,i)
  }
  const saved=store.restore(one,null,500)
  assert.equal(saved.entries.length,128)
  assert.equal(saved.warned,true)
  assert.equal(store.permits(one,origin),true)
  assert.equal(store.permits(one,other),false)
  assert.equal(store.permits(one,{x:4*159,y:0}),true)
  assert.equal(store.permits(two,origin),false)
})

test('S12 browser oracle • different actors cannot inherit locally cached rights or warning history',()=>{
  let local={actor:one,entries:{'0,0':origin},visited:{'4,0':true},marks:{'4,0':other},warned:true}
  let opened=0
  const api={player:{id:two,x:-112,y:0},catalog:[],online:()=>true,local:()=>local,save:(k,v)=>{local=v},
    panel:()=>{opened++;throw Error('Private route leaked')},
    freight:()=>({actor:two,entries:[],warned:false,legacy:true})}
  const floor=warehouse(api)
  floor.act(floor.objects(0,0).find(o=>o.kind==='iris'))
  assert.equal(opened,0)
  assert.deepEqual(local,{actor:two,entries:{},marks:{},visited:{},warned:false})
})

test('S12 fresh device • welcome restores registration, prior notice and an authorized return without local data',t=>{
  const old=Object.getOwnPropertyDescriptor(globalThis,'document')
  Object.defineProperty(globalThis,'document',{value:{createElement:()=>({})},configurable:true})
  const closer=[],calls=[],messages=[],requests=[]
  const close=()=>{for(const stop of closer.splice(0))stop()}
  t.after(()=>{close();if(old)Object.defineProperty(globalThis,'document',old);else delete globalThis.document})
  const form={elements:[{},{},{},{},{}]},ask={children:[{},{}]},status={}
  const rows=[]
  const slots={form,aside:ask,div:status,nav:{append:o=>rows.push(o),replaceChildren:()=>{rows.length=0}},
    canvas:{getContext:()=>new Proxy({},{get:()=>()=>{}})},'[type=search]':{value:''}}
  const player={id:one,x:0,y:0}
  const remote={actor:one,entries:[origin],warned:true}
  const api={player,catalog:[],people:()=>[],online:()=>true,local:(k,d)=>d,save(){},
    panel:()=>({querySelector:s=>slots[s.slice(9)]}),onClose:f=>closer.push(f),close,
    sound(){},say:s=>messages.push(s),transit:p=>calls.push(p),freight:()=>remote,
    registerStation:(point,target,done)=>{requests.push({point,target});done?.({greeting:'WELCOME'})}}
  const floor=warehouse(api)
  function use(kind){floor.act(floor.objects(player.x,player.y).find(o=>o.kind===kind))}
  use('tube')
  assert.equal(status.textContent,'WELCOME')
  assert.equal(requests.length,1)
  form.elements[0].value='101'
  form.elements[1].value='2'
  form.onsubmit({preventDefault(){}})
  assert.equal(ask.hidden,true)
  assert.deepEqual(messages,['Alrighty'])
  assert.deepEqual(calls[0].target,far)
  for(let i=0;i<360;i++)floor.step(1/60)
  use('iris')
  assert.equal(rows.length,1)
  rows[0].onclick()
  form.onsubmit({preventDefault(){}})
  assert.deepEqual(calls.at(-1).target,origin)
  assert.equal(calls.at(-1).returning,true)
})
