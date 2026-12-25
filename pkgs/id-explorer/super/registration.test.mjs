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
  assert.deepEqual(rejoined.welcome.freight,{actor:one,entries:[origin],warned:true,total:1,hasMore:false,nextCursor:null})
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
  assert.equal((await ws.post(arrive)).x,101*2176)
  r.restart()
  const otherDevice=await r.join(one)
  assert.equal((await otherDevice.post({...depart(far,other,true),entries:[other]})).type,'recover')
  assert.equal((await otherDevice.post(depart(far,origin,true))).type,'ack')
  r.wait()
  const home=await otherDevice.post(arrive)
  assert.equal(home.x,0)
  assert.equal(home.y,0)
  r.anchor(one,4*2176,0)
  const next=await r.join(one)
  assert.equal((await next.post(request(other))).greeting,'REGISTERED')
  assert.equal((await next.post(request(other))).greeting,'WELCOME')
})

test('S12 compatibility • observed legacy outbound, retained receipts and narrow origin rescue',async t=>{
  const r=await room(t)
  if(!r)return
  r.anchor(one,4*2176,0)
  const old=await r.join(one,true)
  assert.equal(old.welcome.freight,undefined)
  assert.equal((await old.post(depart(other,far))).type,'ack')
  r.wait();await old.post(arrive)
  assert.equal((await old.post(depart(far,origin,true))).type,'recover')
  r.sql.exec('DELETE FROM super_stop_rows')
  r.sql.exec('DELETE FROM super_stops_meta')
  r.sql.exec('DELETE FROM super_stops')
  r.restart()
  const known=await r.join(one)
  assert.deepEqual(known.welcome.freight.entries,[other])
  assert.equal(known.welcome.freight.warned,true)
  r.anchor(two,101*2176,-2*1792)
  const lost=await r.join(two)
  assert.ok(lost.welcome.freight.rescue)
  assert.deepEqual(lost.welcome.freight.entries,[])
  assert.equal((await lost.post(depart(far,other,true))).type,'recover')
  assert.equal((await lost.post(depart(far,origin,true))).type,'ack')
})

test('ORA-REG-HISTORY • #27760 1,280+ durable stops, O(log N) permits, keyset paging with pinned origin, legacy migration and deleteActor',async t=>{
  const r=await room(t)
  if(!r)return
  const store=openRegistration(r.sql)
  const expected=new Map()
  for(let i=0;i<1285;i++){
    const point={x:4*i,y:0}
    const res=store.register({id:one,x:point.x*2176,y:0},point,i===1?far:undefined,1000+i)
    assert.equal(res.greeting,i===0?'INITIALIZED':'REGISTERED')
    assert.equal(res.warning,i===1)
    expected.set(point.x+','+point.y,point)
  }
  // Revisit origin/stop #1 -> WELCOME, stop_count unchanged, warning never repeats.
  const revisit=store.register({id:one,x:4*2176,y:0},other,far,5000)
  assert.equal(revisit.greeting,'WELCOME')
  assert.equal(revisit.warning,false)
  assert.equal(store.count(one),1285)
  assert.deepEqual(store.flags(one),{initialized:true,warned:true,total:1285})
  // Hot snapshot stays bounded to 128 with origin pinned even though origin was stop #0.
  const saved=store.restore(one,null,6000)
  assert.equal(saved.entries.length,128)
  assert.equal(saved.warned,true)
  assert.equal(saved.total,1285)
  assert.equal(saved.hasMore,true)
  assert.ok(Number.isInteger(saved.nextCursor)&&saved.nextCursor>0)
  assert.ok(saved.entries.some(p=>p.x===0&&p.y===0),'origin pinned in hot snapshot')
  // Every single stop #0..#1284 remains permitted (no silent 128-stop eviction!).
  for(let i=0;i<1285;i++) assert.equal(store.permits(one,{x:4*i,y:0}),true,'stop #'+i)
  assert.equal(store.permits(two,origin),false)
  // Strict keyset pagination traverses all 1,285 stops with zero duplicates and zero gaps.
  const seen=new Set()
  let cursor=null,pages=0
  while(true){
    const page=store.listPage(one,cursor,100)
    assert.equal(page.total,1285)
    for(const p of page.entries){
      const k=p.x+','+p.y
      assert.equal(seen.has(k),false,'duplicate keyset stop '+k)
      assert.equal(expected.has(k),true,'unexpected keyset stop '+k)
      seen.add(k)
    }
    pages++
    if(!page.hasMore){assert.equal(page.nextCursor,null);break}
    assert.ok(cursor===null||page.nextCursor<cursor,'cursor must strictly decrease')
    cursor=page.nextCursor
    assert.ok(pages<=20)
  }
  assert.equal(seen.size,1285)
  // Verify restore() -> listPage(nextCursor) covers every remaining stop without skipping any non-origin stop.
  const merged=new Set(saved.entries.map(p=>p.x+','+p.y))
  let tailCursor=saved.nextCursor
  while(tailCursor!==null){
    const page=store.listPage(one,tailCursor,200)
    for(const p of page.entries) merged.add(p.x+','+p.y)
    tailCursor=page.nextCursor
  }
  assert.equal(merged.size,1285)
  // Verify lazy migration from legacy super_stops table preserves recency and permanent flags.
  const legacyActor='u-'+'9'.repeat(32)
  const legacyData={entries:[{x:8,y:0},{x:4,y:0},{x:0,y:0}],warned:true}
  r.sql.exec('INSERT INTO super_stops(actor,guest,touched,data) VALUES(?,?,?,?)',legacyActor,0,777,JSON.stringify(legacyData))
  const migrated=store.restore(legacyActor,null,999)
  assert.deepEqual(migrated.entries,[{x:8,y:0},{x:4,y:0},{x:0,y:0}])
  assert.equal(migrated.warned,true)
  assert.equal(store.flags(legacyActor).initialized,true)
  assert.equal(r.sql.exec('SELECT count(*) AS n FROM super_stops WHERE actor=?',legacyActor)[0].n,0)
  // deleteActor removes only the targeted actor, never peers.
  assert.deepEqual(store.deleteActor(one),{deletedStops:1285,deletedMeta:1})
  assert.equal(store.count(one),0)
  assert.equal(store.permits(one,origin),false)
  assert.equal(store.count(legacyActor),3)
  assert.equal(store.permits(legacyActor,{x:8,y:0}),true)
})

test('ORA-REG-WARN-ONCE • S12.28 permanent >100 warning fires at most once across reloads, devices and >100 repeat inputs',async t=>{
  const r=await room(t)
  if(!r)return
  const store=openRegistration(r.sql)
  const actors=[one,two]
  const warnedCount=new Map(actors.map(id=>[id,0]))
  for(let i=0;i<150;i++){
    const id=actors[i%2]
    const target=i%3===0?{x:101+i,y:2}:undefined
    const res=store.register({id,x:0,y:0},origin,target,100+i)
    assert.ok(res)
    if(res.warning) warnedCount.set(id,warnedCount.get(id)+1)
    // Simulate cold restore on a second device after clearing stop rows directly (meta stays).
    if(i===40) r.sql.exec('DELETE FROM super_stop_rows WHERE actor=?',one)
    if(i===80) openRegistration(r.sql).restore(id,origin,200+i)
  }
  assert.equal(warnedCount.get(one),1)
  assert.equal(warnedCount.get(two),1)
  assert.equal(store.flags(one).warned,true)
  assert.equal(store.flags(one).initialized,true)
  assert.equal(store.flags(two).warned,true)
})

test('ORA-REG-EVICT • #27760 never evicts signed-in accounts or an active guest sole return route, evicts stale guests cleanly',async t=>{
  const r=await room(t)
  if(!r)return
  const activeGuest='g-active'
  const store=openRegistration(r.sql,{
    maxGuestProfiles:4,
    maxSignedProfiles:2,
    guestStaleMs:1000,
    isActiveGuest:id=>id===activeGuest
  })
  // Signed-in accounts exceed advisory cap: never auto-evicted.
  for(const id of ['u-'+'a'.repeat(32),'u-'+'b'.repeat(32),'u-'+'c'.repeat(32)]){
    store.register({id,x:0,y:0},origin,far,500)
  }
  // Seed active guest with sole return route + stale zero-stop guest + stale guest + multi-stop guest.
  store.register({id:activeGuest,x:0,y:0},origin,undefined,2000)
  r.sql.exec('INSERT INTO super_stops_meta(actor,guest,initialized,warned,next_seq,stop_count,touched) VALUES(?,?,?,?,?,?,?)','g-empty-stale',1,0,0,0,0,100)
  store.register({id:'g-stale',x:0,y:0},origin,undefined,200)
  store.register({id:'g-multi',x:0,y:0},origin,undefined,2100)
  store.register({id:'g-multi',x:4*2176,y:0},other,undefined,2101)
  // Flood 20 fresh guests; activeGuest's sole route and all signed-in accounts survive.
  for(let i=0;i<20;i++){
    const gid='g-flood-'+i
    store.register({id:gid,x:0,y:0},origin,undefined,3000+i)
  }
  assert.equal(store.permits(activeGuest,origin),true,'active guest sole return route must survive')
  assert.equal(store.count('g-empty-stale'),0)
  assert.equal(store.flags('g-empty-stale').initialized,false)
  assert.equal(store.flags('g-stale').initialized,false,'stale guest evicted')
  for(const id of ['u-'+'a'.repeat(32),'u-'+'b'.repeat(32),'u-'+'c'.repeat(32)]){
    assert.equal(store.permits(id,origin),true,'signed-in account must never be evicted')
    assert.equal(store.flags(id).warned,true)
  }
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

test('S12 fresh device • welcome restores registration, prior notice and an authorized return without local data',async t=>{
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
  // The tube only dispatches. Registration happens at the map terminal.
  use('tube')
  assert.equal(requests.length,0)
  use('terminal')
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
  close()
  remote.nextCursor=5
  api.stationPage=async cursor=>{
    assert.equal(cursor,5)
    return {actor:one,entries:[other],hasMore:false,nextCursor:null}
  }
  use('iris')
  const click=label=>rows.find(b=>b.textContent.includes(label)).onclick()
  await click('Older stops')
  assert.equal(rows.length,3,'older page contains pinned origin and Recent stops')
  click('Recent stops')
  assert.equal(rows.length,2)
  await click('Older stops')
  click('4,0')
  form.onsubmit({preventDefault(){}})
  assert.deepEqual(calls.at(-1).target,other)
  assert.equal(calls.at(-1).returning,true)
})

function cursorSql(db) {
  const wrap=rows=>{
    let used=false
    const check=()=>{if(used)throw new Error('SqlStorageCursor already consumed');used=true}
    return {
      [Symbol.iterator](){check();return rows[Symbol.iterator]()},
      toArray(){check();return rows.slice()},
      one(){check();if(!rows.length)throw new Error('no rows');return rows[0]},
      raw(){check();return rows.map(r=>Object.values(r))}
    }
  }
  return {exec:(q,...values)=>wrap(db.prepare(q).all(...values))}
}

test('ORA-REG-CURSOR • Cloudflare DO SqlStorageCursor (iterable only, no Array methods, single-consumption) works across register, restore, listPage, permits and eviction',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires node:sqlite');return}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql=cursorSql(db)
  db.exec('CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER, actor TEXT, kind TEXT, payload TEXT)')
  const activeGuest='g-cursor-active'
  const store=openRegistration(sql,{maxGuestProfiles:3,guestStaleMs:100,isActiveGuest:id=>id===activeGuest})
  for(let i=0;i<140;i++){
    const pt={x:4*i,y:0}
    const r=store.register({id:one,x:pt.x*2176,y:0},pt,i===2?far:undefined,1000+i)
    assert.ok(r)
    assert.equal(r.warning,i===2)
  }
  const snap=store.restore(one,origin,2000)
  assert.equal(snap.entries.length,128)
  assert.equal(snap.total,140)
  assert.equal(snap.hasMore,true)
  assert.ok(snap.entries.some(p=>p.x===0&&p.y===0))
  const seen=new Set()
  let cursor=null
  while(true){
    const page=store.listPage(one,cursor,32)
    for(const p of page.entries) seen.add(p.x+','+p.y)
    if(!page.hasMore)break
    cursor=page.nextCursor
  }
  assert.equal(seen.size,140)
  assert.equal(store.permits(one,{x:0,y:0}),true)
  assert.equal(store.permits(one,{x:4*139,y:0}),true)
  // Exercise >64-row eviction cursor batching under strict cursor wrapper.
  store.register({id:activeGuest,x:0,y:0},origin,undefined,2000)
  for(let i=0;i<70;i++){
    const gid='g-cur-'+String(i).padStart(3,'0')
    store.register({id:gid,x:0,y:0},origin,undefined,2000)
    if(i%2===0)store.register({id:gid,x:4*2176,y:0},other,undefined,2000)
  }
  assert.equal(store.permits(activeGuest,origin),true)
  assert.ok(store.count('g-cur-000')===0||db.prepare('SELECT count(*) AS n FROM super_stops_meta WHERE guest=1').get().n<71)
})

test('ORA-REG-HARDEN • F1 meta wipe reconciliation, F2 finite player guard, F4 freight recovery + trip coord validation, F5 legacy.guest, partial row wipe and now=NaN',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires node:sqlite');return}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql=cursorSql(db)
  db.exec('CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER, actor TEXT, kind TEXT, payload TEXT)')
  const store=openRegistration(sql)

  // F2: NaN, undefined, null, "", non-finite player coords must be rejected; now=NaN/undefined sanitized.
  for(const bad of [
    {id:one,x:NaN,y:0},{id:one,x:undefined,y:0},{id:one,x:0,y:NaN},{id:one,x:0,y:undefined},
    {id:one,x:null,y:0},{id:one,x:'',y:0},{id:one,x:'0',y:0},{id:one,x:Infinity,y:0},{id:one,x:0,y:-Infinity}
  ]){
    assert.equal(store.register(bad,origin,undefined,1000),null,'bad player '+JSON.stringify(bad))
  }
  assert.ok(store.register({id:one,x:0,y:0},origin,undefined,NaN))
  assert.ok(store.register({id:one,x:4*2176,y:0},other,undefined,undefined))
  assert.equal(store.count(one),2)

  // F1: partial super_stops_meta wipe with intact super_stop_rows must NOT cause seq collisions or dropped rows.
  const f1='u-'+'f'.repeat(32)
  for(let i=0;i<5;i++){
    const pt={x:4*i,y:0}
    store.register({id:f1,x:pt.x*2176,y:0},pt,undefined,100+i)
  }
  db.prepare('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)').run(100,f1,'trip',JSON.stringify({phase:'start',trip:[100,0,0,4*2176,0,0]}))
  db.prepare('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)').run(101,f1,'trip',JSON.stringify({phase:'start',trip:[101,4*2176,0,8*2176,0,0]}))
  db.prepare('DELETE FROM super_stops_meta WHERE actor=?').run(f1)
  const restoredF1=store.restore(f1,{x:0,y:0},500)
  assert.equal(restoredF1.total,5)
  assert.equal(restoredF1.entries.length,5)
  assert.equal(db.prepare('SELECT next_seq FROM super_stops_meta WHERE actor=?').get(f1).next_seq,5,'recoverFromEvents must preserve MAX(seq)')
  store.register({id:f1,x:20*2176,y:0},{x:20,y:0},undefined,501)
  const seqRows=db.prepare('SELECT seq FROM super_stop_rows WHERE actor=? ORDER BY seq DESC').all(f1).map(r=>r.seq)
  assert.equal(new Set(seqRows).size,6,'zero duplicate seq after meta wipe')
  const f1Seen=new Set()
  let cur=null
  while(true){
    const page=store.listPage(f1,cur,1)
    assert.equal(page.total,6)
    for(const p of page.entries) f1Seen.add(p.x+','+p.y)
    if(!page.hasMore)break
    cur=page.nextCursor
  }
  assert.equal(f1Seen.size,6,'keyset paging sees all 6 rows after meta wipe')

  // F4: freight-only recovery restores entries + warning; malformed huge/fractional trip coords do NOT warn.
  const f4a='u-'+'4'.repeat(32)
  db.prepare('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)').run(200,f4a,'freight',JSON.stringify({x:0,y:0,greeting:'INITIALIZED',warning:true}))
  const r4a=store.restore(f4a,{x:0,y:0},300)
  assert.deepEqual(r4a.entries,[origin])
  assert.equal(r4a.warned,true)
  assert.equal(r4a.total,1)
  const f4b='u-'+'5'.repeat(32)
  db.prepare('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)').run(200,f4b,'trip','not-json')
  db.prepare('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)').run(201,f4b,'trip',JSON.stringify({phase:'start',trip:[201,0,0,1e308,0,0]}))
  db.prepare('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)').run(202,f4b,'trip',JSON.stringify({phase:'start',trip:[202,0,0,100.6*2176,0,0]}))
  const r4b=store.restore(f4b,{x:0,y:0},300)
  assert.deepEqual(r4b.entries,[origin])
  assert.equal(r4b.warned,false,'non-grid/infinite trip targets must not set warned=1')

  // F5: legacy.guest column preserved during migrate().
  const f5u='u-'+'8'.repeat(32), f5g='g-legacy-signed'
  db.prepare('INSERT INTO super_stops(actor,guest,touched,data) VALUES(?,?,?,?)').run(f5u,1,100,JSON.stringify({entries:[origin],warned:false}))
  db.prepare('INSERT INTO super_stops(actor,guest,touched,data) VALUES(?,?,?,?)').run(f5g,0,100,JSON.stringify({entries:[origin],warned:true}))
  store.restore(f5u,origin,200)
  store.restore(f5g,origin,200)
  assert.equal(db.prepare('SELECT guest FROM super_stops_meta WHERE actor=?').get(f5u).guest,1)
  assert.equal(db.prepare('SELECT guest FROM super_stops_meta WHERE actor=?').get(f5g).guest,0)

  const f1b='u-'+'e'.repeat(32)
  for(let i=0;i<5;i++){
    const pt={x:4*i,y:0}
    store.register({id:f1b,x:pt.x*2176,y:0},pt,undefined,100+i)
  }
  db.prepare('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)').run(102,f1b,'trip',JSON.stringify({phase:'start',trip:[102,24*2176,0,28*2176,0,0]}))
  db.prepare('DELETE FROM super_stops_meta WHERE actor=?').run(f1b)
  const restoredF1b=store.restore(f1b,{x:0,y:0},500)
  assert.equal(restoredF1b.total,6)
  assert.equal(db.prepare('SELECT next_seq FROM super_stops_meta WHERE actor=?').get(f1b).next_seq,6,'3rd uninserted event row advances next_seq past existing MAX(seq)')
  const f1bSeqs=db.prepare('SELECT seq FROM super_stop_rows WHERE actor=? ORDER BY seq DESC').all(f1b).map(r=>r.seq)
  assert.equal(new Set(f1bSeqs).size,6)

  // R2-3: recoverFromEvents rejects string/null/empty/boolean trip array coercion.
  const f4c='u-'+'6'.repeat(32)
  for(const [idx,trip] of [
    [1,0,0,'109888',0,0],
    [1,0,0,null,-90496,0],
    [1,null,null,0,0,0],
    [1,'','',0,0,0],
    [1,false,false,0,0,0]
  ].entries()){
    db.prepare('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)').run(300+idx,f4c,'trip',JSON.stringify({phase:'start',trip}))
  }
  const r4c=store.restore(f4c,{x:0,y:0},400)
  assert.deepEqual(r4c,{entries:[],warned:false,total:0,hasMore:false,nextCursor:null})
  assert.equal(store.permits(f4c,origin),false)

  // R2-2: migrated g-legacy-signed-vip with guest=0 retains guest=0 across register() and survives guest eviction flood.
  const evictDb=new sqlite.DatabaseSync(':memory:')
  t.after(()=>evictDb.close())
  evictDb.exec('CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER, actor TEXT, kind TEXT, payload TEXT)')
  const evictStore=openRegistration(cursorSql(evictDb),{maxGuestProfiles:2,guestStaleMs:10})
  const vip='g-legacy-signed-vip'
  evictDb.prepare('INSERT INTO super_stops(actor,guest,touched,data) VALUES(?,?,?,?)').run(vip,0,100,JSON.stringify({entries:[origin],warned:true}))
  evictStore.restore(vip,origin,200)
  assert.equal(evictDb.prepare('SELECT guest FROM super_stops_meta WHERE actor=?').get(vip).guest,0)
  evictStore.register({id:vip,x:4*2176,y:0},other,undefined,201)
  assert.equal(evictDb.prepare('SELECT guest FROM super_stops_meta WHERE actor=?').get(vip).guest,0,'register() must preserve existing guest=0')
  for(let i=0;i<10;i++){
    const gid='g-vip-flood-'+i
    evictStore.register({id:gid,x:0,y:0},origin,undefined,1000+i)
    evictStore.register({id:gid,x:4*2176,y:0},other,undefined,1000+i)
  }
  assert.equal(evictStore.permits(vip,origin),true,'VIP with guest=0 must not be evicted by guest flood')
  assert.equal(evictStore.permits(vip,other),true)

  // REG-PARTIAL-WIPE-ROWS: clearing super_stop_rows reconciles stop_count=0 while keeping permanent flags.
  db.prepare('DELETE FROM super_stop_rows WHERE actor=?').run(f4a)
  const wiped=store.restore(f4a,origin,400)
  assert.deepEqual(wiped,{entries:[],warned:true,total:0,hasMore:false,nextCursor:null})
  assert.equal(store.count(f4a),0)
  assert.deepEqual(store.flags(f4a),{initialized:true,warned:true,total:0})
})


test('#27760 private pages • cold restart, owner binding, valid cursors and deletion without resurrection',async t=>{
  const r=await room(t)
  if(!r)return
  const store=openRegistration(r.sql)
  for(let i=0;i<260;i++)store.register({id:one,x:i*4*2176,y:0},{x:i*4,y:0},undefined,i)
  r.restart()
  const peer=await r.join(two),a=await r.join(one)
  const before=peer.packets.length
  const ask=(cursor,actor=one)=>({type:'freight-page',actor,request:4,cursor})
  for(const bad of [null,0,-1,'3',0.5])assert.ok((await a.post(ask(bad))).error)
  const hot=a.welcome.freight
  assert.equal(hot.entries.length,128)
  const older=await a.post(ask(hot.nextCursor))
  assert.equal(older.entries.length,128)
  assert.equal(older.actor,one)
  assert.equal(older.request,4)
  assert.equal(peer.packets.length,before)
  r.wait()
  const oldest=await a.post(ask(older.nextCursor))
  assert.equal(oldest.hasMore,false)
  assert.equal(new Set([...hot.entries,...older.entries,...oldest.entries].map(p=>p.x)).size,260)
  assert.ok((await peer.post(ask(hot.nextCursor))).error)
  assert.deepEqual((await peer.post(ask(hot.nextCursor,two))).entries,[])
  for(const actor of [one,two])r.sql.exec('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)',10,actor,'freight',JSON.stringify({...other,warning:true}))
  store.deleteActor(one)
  const fresh=openRegistration(r.sql)
  assert.deepEqual(fresh.restore(one,origin,200).entries,[])
  assert.deepEqual(fresh.restore(two,origin,200).entries,[other])
})
