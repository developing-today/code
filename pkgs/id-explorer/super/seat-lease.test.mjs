import {test} from 'node:test'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {SuperWorld} from './world.mjs'
import {movement} from './play.mjs'
import {connect} from './sync.mjs'

const origin={x:-1130,y:2980}
const cushion={x:-1130,y:3036}
const next={x:-1084,y:3036}
const hi={type:'hi',key:'a'.repeat(36),batch:1,commit:1}
const stand={type:'pose',emote:'',points:[]}
const sit={...stand,emote:'sit',seat:cushion,seatRequest:7}

test('one winner per cushion across pending batches, worker restart, stands, reconnects and expired owners',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)},sockets=[]
  const ctx={getWebSockets:()=>sockets,storage:{sql,transactionSync:fn=>fn()}}
  let room=new SuperWorld(ctx)
  const post=(ws,m)=>room.webSocketMessage(ws,JSON.stringify(m))
  const enter=async(user,claim={})=>{
    let saved={user,at:Date.now(),tokens:35}
    const ws={readyState:1,packets:[],send:s=>ws.packets.push(JSON.parse(s)),
      serializeAttachment:a=>saved=structuredClone(a),deserializeAttachment:()=>structuredClone(saved),
      close(){ws.readyState=3}}
    sockets.push(ws)
    sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',user,origin.x,origin.y,0,Date.now())
    await post(ws,{...hi,...claim})
    return ws
  }
  const a=await enter('a'),b=await enter('b'),c=await enter('c'),watch=await enter('watch')
  const peer=ws=>ws.deserializeAttachment().player
  const denied=s=>s.packets.filter(m=>m.type==='seat-denied')
  // Warm up 4 distinct active movers (#27744 ACTIVE_MOVER_THRESHOLD = 4) so the
  // simultaneous sit burst enters the 2ms batched commit queue.
  await Promise.all([post(watch,stand),post(a,stand),post(b,stand),post(c,stand)])
  room.flushPoses()
  const beforeSitSeq=sql.exec('SELECT COALESCE(MAX(seq),0) AS seq FROM events')[0].seq
  await Promise.all([post(a,sit),post(b,sit),post(c,{...sit,seat:next})])
  assert.equal(room.commits.moves.size,3)
  room.flushPoses()
  assert.deepEqual(peer(a).seat,cushion)
  assert.equal(peer(b).seat,undefined)
  assert.deepEqual(peer(c).seat,next)
  assert.deepEqual(denied(b),[{type:'seat-denied',request:7,reason:'occupied'}])
  assert.equal(denied(watch).length,0)
  const frame=watch.packets.at(-1)
  assert.equal(frame.type,'poses')
  assert.deepEqual(frame.players.map(p=>p.emote),['sit','','sit'])
  assert.ok(frame.players.every(p=>!('seatRequest' in p)))
  assert.deepEqual(sql.exec("SELECT payload FROM events WHERE kind='pose' AND seq>? ORDER BY seq",beforeSitSeq)
    .map(row=>JSON.parse(row.payload).player.emote),['sit','','sit'])

  room=new SuperWorld(ctx)
  const late=await enter('late',{emote:'sit',seat:cushion,seatRequest:2})
  assert.equal(peer(late).seat,undefined)
  assert.equal(denied(late)[0].reason,'occupied')
  assert.equal(late.packets[0].people.filter(p=>p.seat?.x===cushion.x).length,1)
  // Re-warm 4 unseated movers after worker restart so the queued stand+sit
  // pair exercises pending-batch arbitration (a stays seated during warmup).
  await Promise.all([post(watch,stand),post(c,stand),post(late,stand),post(b,stand)])
  room.flushPoses()
  await Promise.all([post(a,stand),post(b,sit)])
  assert.equal(room.commits.moves.size,2)
  room.flushPoses()
  assert.equal(peer(a).seat,undefined)
  assert.deepEqual(peer(b).seat,cushion)
  assert.equal(denied(b).length,1)
  room.webSocketClose(b,1000)
  await post(late,{...sit,seat:undefined})
  room.flushPoses()
  assert.deepEqual(peer(late).seat,cushion)
  const stale=late.deserializeAttachment()
  stale.at-=91000
  late.serializeAttachment(stale)
  await post(a,sit)
  room.flushPoses()
  assert.equal(late.readyState,3)
  assert.deepEqual(peer(a).seat,cushion)
  assert.equal(denied(a).length,0)
})

test('sparse seat arbitration executes immediately with zero double-booking (< ACTIVE_MOVER_THRESHOLD)',async t=>{
  // Oracle: #27744 sparse-movement bypass (ACTIVE_MOVER_THRESHOLD = 4) + single-owner seat invariant.
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)},sockets=[]
  const ctx={getWebSockets:()=>sockets,storage:{sql,transactionSync:fn=>fn()}}
  const room=new SuperWorld(ctx)
  const post=(ws,m)=>room.webSocketMessage(ws,JSON.stringify(m))
  const enter=async(user)=>{
    let saved={user,at:Date.now(),tokens:35}
    const ws={readyState:1,packets:[],send:s=>ws.packets.push(JSON.parse(s)),
      serializeAttachment:a=>saved=structuredClone(a),deserializeAttachment:()=>structuredClone(saved),
      close(){ws.readyState=3}}
    sockets.push(ws)
    sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',user,origin.x,origin.y,0,Date.now())
    await post(ws,hi)
    return ws
  }
  const a=await enter('a'),b=await enter('b'),c=await enter('c'),watch=await enter('watch')
  const peer=ws=>ws.deserializeAttachment().player
  const denied=s=>s.packets.filter(m=>m.type==='seat-denied')
  await Promise.all([post(a,sit),post(b,sit),post(c,{...sit,seat:next})])
  assert.equal(room.commits??null,null)
  assert.deepEqual(peer(a).seat,cushion)
  assert.equal(peer(b).seat,undefined)
  assert.deepEqual(peer(c).seat,next)
  assert.deepEqual(denied(b),[{type:'seat-denied',request:7,reason:'occupied'}])
  assert.equal(denied(watch).length,0)
  const poseFrames=watch.packets.filter(m=>m.type==='poses')
  assert.equal(poseFrames.length,3)
  assert.deepEqual(poseFrames.flatMap(f=>f.players.map(p=>p.emote)),['sit','','sit'])
  assert.ok(poseFrames.every(f=>f.players.every(p=>!('seatRequest' in p))))
  assert.deepEqual(sql.exec("SELECT payload FROM events WHERE kind='pose' ORDER BY seq")
    .map(row=>JSON.parse(row.payload).player.emote),['sit','','sit'])
})

test('the browser only stands on denial of its current attempt, including a same-seat retry',async t=>{
  const originals={}
  let socket,sync
  class Socket {
    constructor(){socket=this;this.readyState=1;this.sent=[]}
    send(s){this.sent.push(JSON.parse(s))}
    receive(m){this.onmessage({data:JSON.stringify(m)})}
    close(){this.readyState=3}
  }
  for(const [k,value] of Object.entries({window:new EventTarget(),navigator:{onLine:true},WebSocket:Socket,
    location:{href:'https://hotel.example/try/super/'}})){
    originals[k]=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{value,configurable:true})
  }
  t.after(()=>{
    sync?.stop()
    for(const [k,d] of Object.entries(originals)){
      if(d)Object.defineProperty(globalThis,k,d)
      else delete globalThis[k]
    }
  })
  const player={...origin},motion=movement(player,{}),messages=[]
  const chair={kind:'chair',w:46,h:38,...cushion}
  sync=connect({player,stand:motion.stand,local:(k,d)=>k==='visitor.v1'?hi.key:d,save(){},say:s=>messages.push(s)})
  await socket.onopen()
  socket.receive({type:'welcome',player:{...origin,id:socket.sent[0].expected},people:[],state:{},n:0})
  const claim=()=>{
    motion.sit(chair)
    sync.pose()
    return socket.sent.at(-1).seatRequest
  }
  const first=claim()
  motion.stand()
  const second=claim()
  assert.notEqual(first,second)
  socket.receive({type:'seat-denied',request:first,reason:'occupied'})
  assert.equal(motion.seat(),chair)
  assert.deepEqual(messages,[])
  socket.receive({type:'seat-denied',request:second,reason:'occupied'})
  assert.equal(motion.seat(),null)
  assert.equal(player.emote,'')
  assert.equal(player.seat,undefined)
  assert.deepEqual(messages,['Seat taken · try the next one'])
})

test('N1 & N2 oracle • receive guards malformed/cross-actor/chat packets and resets claimedSeat on seat-denied and deferred hi seatRequest',async t=>{
  const originals={}
  let socket,sync
  class Socket {
    constructor(){socket=this;this.readyState=1;this.sent=[]}
    send(s){this.sent.push(JSON.parse(s))}
    receive(m){this.onmessage({data:JSON.stringify(m)})}
    close(){this.readyState=3}
  }
  for(const [k,value] of Object.entries({window:new EventTarget(),navigator:{onLine:true},WebSocket:Socket,
    location:{href:'https://hotel.example/try/super/'}})){
    originals[k]=Object.getOwnPropertyDescriptor(globalThis,k)
    Object.defineProperty(globalThis,k,{value,configurable:true})
  }
  t.after(()=>{
    sync?.stop()
    for(const [k,d] of Object.entries(originals)){
      if(d)Object.defineProperty(globalThis,k,d)
      else delete globalThis[k]
    }
  })
  const player={...origin},motion=movement(player,{}),messages=[],chats=[]
  const chair={kind:'chair',w:46,h:38,...cushion}
  // N2 case 1: pending offline walk at ws.onopen drops seatRequest from hi and must allocate a fresh seatRequest on post-verification pose().
  const store=new Map()
  const save=(k,v)=>store.set(k,JSON.stringify(v))
  const local=(k,d)=>k==='visitor.v1'?hi.key:(store.has(k)?JSON.parse(store.get(k)):d)
  const actor='g-'+createHash('sha256').update('guest:'+hi.key).digest('hex').slice(0,32)
  // Seed room.v1 with 1 pending sample so ws.onopen triggers the deferred seatRequest deletion branch.
  store.set('room.v1',JSON.stringify({anchor:{...origin,n:0},motion:{actor,points:[{x:origin.x+2,y:origin.y,n:1,ms:150}],hold:false}}))
  motion.sit(chair)
  const sharedSeatObj=player.seat
  sync=connect({player,stand:motion.stand,local,save,say:s=>messages.push(s),message:(...a)=>chats.push(a)})
  for(let i=0;i<20&&!socket;i++)await new Promise(r=>setTimeout(r,5))
  assert.ok(socket,'expected socket after restoring room.v1')
  await socket.onopen()
  assert.equal(socket.sent[0].seatRequest,undefined,'hi with pending walk must strip seatRequest')
  socket.receive({type:'welcome',player:{...origin,id:socket.sent[0].expected},people:[],state:{},n:0})
  // Complete verification ack for pending sample, then pose while seated.
  socket.receive({type:'ack',x:origin.x+2,y:origin.y,n:1})
  sync.pose()
  const firstPoseReq=socket.sent.filter(m=>m.type==='pose').at(-1)?.seatRequest
  // profile() during ws.onopen consumed seatRequest=1 before hi stripped it; resetting claimedSeat=undefined must bump it to >1 (kills M8).
  const preVerifyReq=1
  assert.ok(Number.isInteger(firstPoseReq)&&firstPoseReq>preVerifyReq,'post-verification pose must allocate a fresh seatRequest > preVerifyReq')

  // N2 case 2: same-object retry after seat-denied must allocate a NEW seatRequest.
  socket.receive({type:'seat-denied',request:firstPoseReq,reason:'occupied'})
  assert.equal(player.emote,'')
  player.emote='sit'
  player.seat=sharedSeatObj
  sync.pose()
  const retryReq=socket.sent.filter(m=>m.type==='pose').at(-1)?.seatRequest
  assert.notEqual(retryReq,firstPoseReq,'same-object seat retry after seat-denied must bump seatRequest')

  // N1 & R4: non-object payloads, malformed JSON, empty/missing chat.player.id, and mismatched optional m.actor are safely ignored.
  assert.doesNotThrow(()=>{
    socket.onmessage({data:'{not-valid-json'})
    socket.receive(null)
    socket.receive('str')
    socket.receive(42)
    socket.receive({type:'chat',text:'ghost'})
    socket.receive({type:'chat',player:null,text:'ghost2'})
    socket.receive({type:'chat',player:{},text:'ghost3'})
    socket.receive({type:'chat',player:{id:''},text:'ghost4'})
    socket.receive({type:'shop',actor:'u-'+'f'.repeat(32),request:1,ok:true})
    socket.receive({type:'friends',actor:'u-'+'f'.repeat(32),request:1,ok:true})
    socket.receive({type:'postcard',actor:'u-'+'f'.repeat(32),request:1,ok:true})
    socket.receive({type:'place',actor:'u-'+'f'.repeat(32),request:1,ok:true})
    socket.receive({type:'safety',actor:'u-'+'f'.repeat(32),request:1,blocks:[]})
  })
  assert.equal(chats.length,0)
})

