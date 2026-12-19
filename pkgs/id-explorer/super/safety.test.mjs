import assert from 'node:assert/strict'
import test from 'node:test'
import {SuperWorld} from './world.mjs'
import {safetyLink} from './safety.mjs'

const alice='u-'+'a'.repeat(32),bob='u-'+'b'.repeat(32),eve='u-'+'e'.repeat(32)
const day=86400000
async function hotel(t){
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires built-in SQLite');return}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>fn(),setAlarm:async n=>{clock.next=n}},
    getWebSockets:()=>sockets.filter(ws=>ws.readyState===1)}
  let world=new SuperWorld(ctx),serial=0
  const post=(ws,m)=>world.webSocketMessage(ws,JSON.stringify(m))
  async function join(user,name){
    let a={user,tokens:35,at:clock.now}
    const ws={packets:[],readyState:1,close:()=>{ws.readyState=3},
      send:v=>ws.packets.push(JSON.parse(v)),serializeAttachment:v=>a=structuredClone(v),
      deserializeAttachment:()=>structuredClone(a)}
    sockets.push(ws)
    await post(ws,{type:'hi',key:'a'.repeat(36),name})
    assert.equal(ws.packets[0].type,'welcome')
    return ws
  }
  async function request(ws,command){
    const sizes=sockets.map(s=>s.packets.length)
    clock.now+=500
    await post(ws,{type:'safety',request:++serial,...command})
    sockets.forEach((s,i)=>assert.equal(s.packets.length,sizes[i]+Number(ws===s)))
    assert.equal(ws.packets.at(-1).request,serial)
    return ws.packets.at(-1)
  }
  const chat=(ws,text)=>post(ws,{type:'chat',text})
  const a=await join(alice,'Alice'),b=await join(bob,'Bob'),guest=await join(null,'Guest')
  return {a,b,guest,sql,clock,chat,join,request,restart:()=>world=new SuperWorld(ctx),alarm:()=>world.alarm()}
}

test('block oracle • chat suppressed in both directions across restarts, own list private, unblock and expiry',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,guest,chat,request,join,sql,clock}=h
  const count=ws=>ws.packets.filter(m=>m.type==='chat').length
  assert.ok((await request(a,{op:'block',peer:alice})).error)
  assert.ok((await request(a,{op:'block',peer:eve})).error)
  const blocked=await request(a,{op:'block',peer:bob})
  assert.equal(blocked.blocks[0].alias,'Bob')
  h.restart()
  const again=await join(alice,'A')
  assert.deepEqual(again.packets[0].blocks,blocked.blocks)
  assert.equal(JSON.stringify(again.packets[0].state).includes(bob),false)
  await chat(again,'north')
  await chat(b,'south')
  assert.deepEqual([count(again),count(b),count(guest)],[1,1,2])
  assert.equal((await request(again,{op:'unblock',peer:bob})).blocks.length,0)
  clock.now+=1000
  await chat(b,'west')
  assert.equal(count(again),2)
  assert.equal((await request(guest,{op:'block',peer:bob})).blocks.length,1)
  clock.now+=30*day
  await h.alarm()
  assert.equal(sql.exec('SELECT count(*) n FROM room_blocks')[0].n,0)
})

test('report oracle • exact sanitized evidence even after departure, spoofing, duplicates, cold cooldown, expiry',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,guest,sql,chat,request,clock}=h
  await chat(b,'  hello\u202e there  ')
  const {seq,proof}=a.packets.at(-1)
  const report={op:'report',seq,proof,reason:'Harassment'}
  assert.match((await request(guest,report)).error,/Sign in/)
  assert.ok((await request(b,report)).error)
  for(const bad of [{seq:1},{proof:'x'.repeat(36)},{reason:'free-form'},{peer:eve},{body:'fake'}])
    assert.ok((await request(a,{...report,...bad})).error)
  await chat(b,'second')
  const another=a.packets.at(-1)
  b.close()
  assert.equal((await request(a,report)).filed,true)
  h.restart()
  assert.match((await request(a,report)).error,/Already/)
  const next={...report,seq:another.seq,proof:another.proof}
  assert.match((await request(a,next)).error,/limit/)
  const [row]=sql.exec('SELECT * FROM room_reports')
  assert.equal(row.owner,alice)
  assert.equal(row.peer,bob)
  assert.equal(row.body,'hello there')
  assert.equal(row.reason,report.reason)
  assert.equal(sql.exec("SELECT count(*) n FROM events WHERE payload LIKE '%Harassment%'")[0].n,0)
  assert.ok((await request(a,{op:'block',peer:eve,seq,proof})).error)
  assert.ok((await request(a,{op:'block',peer:bob,seq,proof:'x'.repeat(36)})).error)
  const result=await request(a,{op:'block',peer:bob,seq,proof})
  assert.equal(result.blocks[0].alias,'Bob')
  assert.equal(result.blocks[0].peer,bob)
  clock.now+=16*60000
  const renewed=await h.join(alice,'Alice')
  assert.match((await request(renewed,next)).error,/expired/)
  clock.now+=7*day
  await h.alarm()
  assert.equal(sql.exec('SELECT count(*) n FROM room_reports')[0].n,0)
})

test('spam oracle • reconnect, case, spacing and invisible characters cannot bypass the journal cooldown',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,chat,clock,join,sql}=h
  await chat(a,'Slow Down')
  h.restart()
  const again=await join(alice,'Renamed')
  await chat(again,'Other')
  assert.equal(again.packets.at(-1).type,'safety')
  clock.now+=2000
  await chat(again,'sLoW\u200bDown')
  assert.equal(again.packets.at(-1).type,'safety')
  clock.now+=10000
  await chat(again,'slowdown')
  assert.equal(again.packets.at(-1).type,'chat')
  for(let n=0;n<23;n++)sql.exec("INSERT INTO events(at,actor,kind,payload) VALUES(?,?,'chat',?)",clock.now,'other'+n,'{"text":"A"}')
  await chat(h.b,'Twenty-five')
  assert.equal(h.b.packets.at(-1).type,'safety')
  assert.equal(sql.exec("SELECT count(*) n FROM events WHERE kind='chat' AND actor=?",alice)[0].n,2)
})

test('private link oracle • no offline queue, no stale reply, no peer alias in outgoing requests',async()=>{
  const sent=[]
  let online=false
  const link=safetyLink(()=>online,m=>sent.push(m),()=>{})
  assert.ok((await link.request({op:'block',peer:bob})).error)
  assert.equal(sent.length,0)
  online=true
  const first=link.request({op:'block',peer:bob})
  link.clear()
  assert.ok((await first).error)
  const second=link.request({op:'block',peer:bob})
  const reply={blocks:[{peer:bob,alias:'Bobby',expires:100000}],at:10}
  link.receive({...reply,request:1})
  assert.equal(link.hidden(bob),false)
  link.receive({...reply,request:2})
  assert.ok((await second).blocks)
  assert.ok(link.hidden(bob))
  assert.equal(JSON.stringify(sent).includes('Bobby'),false)
  link.restore([],100)
  assert.equal(link.hidden(bob),false)
})

test('quota oracle • per-owner and global report caps, bounded physical cleanup',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,chat,clock,sql,request}=h
  await chat(b,'one')
  const {seq,proof}=a.packets.at(-1)
  const command={op:'report',reason:'Other',proof,seq}
  for(let i=0;i<5;i++)sql.exec('INSERT INTO room_reports VALUES(?,?,?,?,?,?,?,?)',alice,100+i,bob,'Other','one',clock.now,clock.now-120000,clock.now+day)
  assert.match((await request(a,command)).error,/limit/)
  sql.exec("UPDATE room_reports SET owner='other'")
  sql.exec("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1019) INSERT INTO room_reports SELECT 'seed',x,'peer','Other','one',0,0,? FROM n",clock.now+day)
  assert.match((await request(a,command)).error,/full/)
  for(let i=0;i<48;i++)sql.exec("INSERT INTO room_blocks VALUES(?,?,'peer',?)",alice,'peer'+i,clock.now+day)
  assert.match((await request(a,{op:'block',peer:bob})).error,/full/)
  clock.now+=day
  await h.alarm()
  assert.equal(sql.exec('SELECT count(*) n FROM room_reports')[0].n,768)
  assert.equal(clock.next,clock.now+100)
})

test('departure block availability oracle (#27783) • live vs receipt-backed vs departed-without-receipt states',async()=>{
  const {blockAvailability}=await import('./safety.mjs')
  const now=1800000000000
  const proof='11111111-1111-4111-8111-111111111111'
  assert.equal(blockAvailability({people:()=>[{id:bob}]},{id:bob},now).mode,'live')
  assert.equal(blockAvailability({people:()=>[]},{id:bob},now).canBlock,false)
  assert.equal(blockAvailability({people:()=>[]},{id:bob,seq:7,proof,at:now-60000},now).mode,'receipt')
  assert.equal(blockAvailability({people:()=>[]},{id:bob,seq:7,proof,at:now-899999},now).canBlock,true)
  assert.equal(blockAvailability({people:()=>[]},{id:bob,seq:7,proof,at:now-900000},now).canBlock,false)
  assert.equal(blockAvailability({people:()=>[]},{id:bob,seq:7,proof,at:now-900001},now).canBlock,false)
  assert.equal(blockAvailability({people:()=>[]},{id:bob,seq:7,proof},now).canBlock,false)
  assert.equal(blockAvailability({people:()=>[]},{id:bob,seq:7,proof,at:NaN},now).canBlock,false)
  assert.equal(blockAvailability({people:()=>[]},{id:bob,seq:7,proof,at:now+1000},now).canBlock,false)
})

test('server evidence negative-age parity oracle (#27783) • future-timestamped chat rejected identically to client blockAvailability',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,chat,request,clock}=h
  await chat(b,'clock skew')
  const {seq,proof}=a.packets.at(-1)
  b.close()
  clock.now-=2000
  assert.match((await request(a,{op:'report',seq,proof,reason:'Other'})).error,/unavailable or expired/)
  assert.match((await request(a,{op:'block',peer:bob,seq,proof})).error,/unavailable/)
  clock.now+=500
  assert.equal((await request(a,{op:'report',seq,proof,reason:'Other'})).filed,true)
})
