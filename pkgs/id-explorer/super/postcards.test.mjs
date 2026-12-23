import test from 'node:test'
import assert from 'node:assert/strict'
import {postcards,postcardLife,postcardLink} from './postcards.mjs'
import {SuperWorld} from './world.mjs'
import {connect} from './sync.mjs'

const alice='u-'+'a'.repeat(32),bob='u-'+'b'.repeat(32),eve='u-'+'e'.repeat(32)
const body='A private note at midnight 🌙'
async function hotel(t) {
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires Node with SQLite');return}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sockets=[]
  const clock={now:1800000000000,alarm:null}
  t.mock.method(Date,'now',()=>clock.now)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const storage={
    sql,
    setAlarm:async time=>{clock.alarm=time},
    transactionSync(fn){
      db.exec('BEGIN')
      try {
        const value=fn()
        db.exec('COMMIT')
        return value
      }catch(e){db.exec('ROLLBACK');throw e}
    }
  }
  const ctx={storage,getWebSockets:()=>sockets.filter(ws=>ws.readyState===1)}
  let world=new SuperWorld(ctx),serial=0
  async function join(user,name) {
    let data={user,at:clock.now,tokens:35}
    const ws={
      readyState:1,packets:[],
      send:v=>ws.packets.push(JSON.parse(v)),close:()=>{ws.readyState=3},
      serializeAttachment:a=>{data=structuredClone(a)},deserializeAttachment:()=>structuredClone(data)
    }
    sockets.push(ws)
    await world.webSocketMessage(ws,JSON.stringify({type:'hi',key:'a'.repeat(36),name,id:eve}))
    assert.equal(ws.packets[0].type,'welcome')
    return ws
  }
  async function mail(ws,op,params={},delta=500) {
    clock.now+=delta
    const request=++serial
    const counts=sockets.map(s=>s.packets.length)
    await world.webSocketMessage(ws,JSON.stringify({type:'postcard',request,op,...params}))
    // No notification, envelope metadata or card is ever pushed to another socket.
    sockets.forEach((s,i)=>assert.equal(s.packets.length,counts[i]+Number(s===ws)))
    const packet=ws.packets.at(-1)
    assert.equal(packet.type,'postcard')
    assert.equal(packet.request,request)
    return packet
  }
  const a=await join(alice,'A')
  const b=await join(bob,'B')
  const e=await join(eve,'E')
  const consent=async()=>{
    assert.equal((await mail(a,'allow',{peer:bob})).links[0].ready,0)
    assert.equal((await mail(b,'allow',{peer:alice})).links[0].ready,1)
  }
  return {clock,sql,a,b,e,join,mail,consent,restart:()=>{world=new SuperWorld(ctx)},alarm:()=>world.alarm()}
}

test('identity oracle • guests, forged addresses, traveler sockets and out-of-reach actors cannot open or alter the mailbox',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,join,mail}=h
  const guest=await join(null,'Guest')
  assert.match((await mail(guest,'list')).error,/Sign in/)
  assert.ok((await mail(a,'allow',{peer:guest.deserializeAttachment().player.id})).error)
  assert.ok((await mail(a,'allow',{peer:alice})).error)
  assert.ok((await mail(a,'allow',{peer:'u-'+'9'.repeat(32)})).error)
  assert.ok((await mail(a,'send',{peer:bob,sender:eve,body})).error)
  const old=a.deserializeAttachment()
  a.serializeAttachment({...old,user:bob})
  assert.match((await mail(a,'list')).error,/Sign in/)
  a.serializeAttachment({...old,trip:[1]})
  assert.match((await mail(a,'list')).error,/desk/)
  a.serializeAttachment({...old,player:{...old.player,x:800}})
  assert.match((await mail(a,'list')).error,/desk/)
})

test('consent oracle • each side must independently allow, and unblock never silently restores consent',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,mail}=h
  const send=()=>mail(a,'send',{peer:bob,body})
  assert.ok((await send()).error)
  assert.equal((await mail(a,'allow',{peer:bob})).links[0].ready,0)
  assert.deepEqual((await mail(b,'list')).links,[])
  const unavailable=(await send()).error
  assert.ok(unavailable)
  assert.equal((await mail(b,'allow',{peer:alice})).links[0].ready,1)
  assert.equal((await send()).error,undefined)
  assert.equal((await mail(b,'block',{peer:alice})).links[0].blocked,1)
  assert.equal((await send()).error,unavailable)
  assert.equal((await mail(b,'send',{peer:alice,body})).error,unavailable)
  assert.ok((await mail(b,'allow',{peer:alice})).error)
  assert.deepEqual((await mail(b,'remove',{peer:alice})).links,[])
  assert.equal((await send()).error,unavailable)
  assert.equal((await mail(b,'allow',{peer:alice})).links[0].ready,1)
  await mail(a,'remove',{peer:bob})
  assert.equal((await send()).error,unavailable)
})

test('privacy oracle • offline recipient can retrieve after restart, no sender copy or public trace, recipient alone can delete',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,e,join,mail,sql}=h
  await h.consent()
  b.close()
  const delivered=await mail(a,'send',{peer:bob,body})
  assert.deepEqual(delivered.cards,[])
  h.restart()
  const recipient=await join(bob,'B')
  assert.ok(!JSON.stringify(recipient.packets).includes(body))
  const [card]=(await mail(recipient,'list')).cards
  assert.equal(card.sender,alice)
  assert.equal(card.alias,'A')
  assert.equal(card.body,body)
  assert.equal(card.expires-card.sent,30*86400000)
  for(const intruder of [a,e]){
    assert.deepEqual((await mail(intruder,'delete',{id:card.id})).cards,[])
    assert.deepEqual((await mail(intruder,'list')).cards,[])
    assert.ok(!JSON.stringify(intruder.packets).includes(body))
  }
  assert.equal((await mail(recipient,'list')).cards.length,1)
  for(const table of ['events','fixtures','anchors'])assert.ok(!JSON.stringify(sql.exec('SELECT * FROM '+table)).includes(body))
  assert.ok(!JSON.stringify(recipient.deserializeAttachment()).includes(body))
  assert.ok(sql.exec("SELECT kind FROM events").every(row=>row.kind==='join'))
  assert.deepEqual((await mail(recipient,'delete',{id:card.id})).cards,[])
  assert.equal(sql.exec('SELECT count(*) n FROM postcards')[0].n,0)
})

test('expiry oracle • exact read boundary and empty-hotel alarm delete after thirty days',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,e,mail,sql,clock}=h
  await h.consent()
  await mail(a,'send',{peer:bob,body})
  const due=clock.now+postcardLife
  e.close()
  a.close()
  b.close()
  clock.now+=30000
  await h.alarm()
  assert.equal(clock.alarm,due)
  h.restart()
  clock.now=due-1
  const recipient=await h.join(bob,'B')
  assert.equal((await mail(recipient,'list',{},0)).cards.length,1)
  assert.equal((await mail(recipient,'list',{},1)).cards.length,0)
  recipient.close()
  clock.alarm=null
  await h.alarm()
  assert.equal(sql.exec('SELECT count(*) n FROM postcards')[0].n,0)
  assert.equal(clock.alarm,null)
})

test('quota oracle • malformed text fails closed, delay persists over restart, full inbox refuses new mail until a deletion',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,mail}=h
  await h.consent()
  for(const value of ['  ','a'.repeat(321),'hidden\u202e',{},42])assert.ok((await mail(a,'send',{peer:bob,body:value})).error)
  assert.equal((await mail(a,'send',{peer:bob,body})).error,undefined)
  h.restart()
  assert.match((await mail(a,'send',{peer:bob,body})).error,/ten seconds/)
  for(let i=1;i<24;i++)assert.equal((await mail(a,'send',{peer:bob,body},10000)).error,undefined)
  assert.ok((await mail(a,'send',{peer:bob,body},10000)).error)
  const {cards}=await mail(b,'list')
  assert.equal(cards.length,24)
  await mail(b,'delete',{id:cards[0].id})
  assert.equal((await mail(a,'send',{peer:bob,body})).error,undefined)
})

test('transport oracle • stale replies and disconnects do not replay requests or settle a new one',async()=>{
  const sent=[]
  const link=postcardLink(()=>true,m=>{sent.push(m);return true})
  const first=link.postcard({op:'send',peer:bob,body})
  link.clear()
  assert.ok((await first).error)
  const second=link.postcard({op:'list'})
  link.receive({type:'postcard',request:1,cards:[{body}]})
  link.receive({type:'postcard',request:2,cards:[]})
  assert.deepEqual((await second).cards,[])
  assert.equal(sent.length,2)
})

test('client privacy oracle • real sync routes private frames away from journals, local cache, chat and watcher callbacks',async t=>{
  let socket
  const saved=[]
  function replace(name,value) {
    const old=Object.getOwnPropertyDescriptor(globalThis,name)
    Object.defineProperty(globalThis,name,{value,configurable:true})
    t.after(()=>{if(old)Object.defineProperty(globalThis,name,old);else delete globalThis[name]})
  }
  replace('navigator',{onLine:true})
  replace('location',{href:'https://hotel.example/super/'})
  replace('window',new EventTarget())
  replace('WebSocket',class {
    constructor(){socket=this;this.readyState=1;this.bufferedAmount=0;this.packets=[]}
    send(value){this.packets.push(JSON.parse(value))}
    close(){this.readyState=3}
  })
  const capture=(...args)=>saved.push(args)
  const player={id:alice,x:-550,y:2950}
  const session=connect({player,local:(_,d)=>d,save:capture,log:capture,message:capture,onClose:()=>{},say:capture})
  try {
    const receive=packet=>socket.onmessage({data:JSON.stringify(packet)})
    receive({type:'welcome',player,n:0,state:{},people:[]})
    session.watch('postcard',capture)
    const pending=session.postcard({op:'list'})
    receive({type:'postcard',request:socket.packets.at(-1).request,cards:[{body}]})
    assert.equal((await pending).cards[0].body,body)
    assert.equal(session.read('postcard'),undefined)
    const send=session.postcard({op:'send',peer:bob,body})
    receive({type:'postcard',request:socket.packets.at(-1).request,cards:[]})
    await send
  } finally {session.stop()}
  assert.ok(!JSON.stringify(saved).includes(body))
})

test('transaction oracle • a failed second write rolls back the postcard and never reflects the database error',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,sql,mail}=h
  await h.consent()
  const query=sql.exec
  sql.exec=(statement,...args)=>{
    if(statement.includes('INSERT OR REPLACE INTO postcard_delay'))throw Error(body)
    return query(statement,...args)
  }
  const result=await mail(a,'send',{peer:bob,body})
  assert.equal(result.error,'Post office unavailable.')
  assert.ok(!JSON.stringify(result).includes(body))
  assert.deepEqual((await mail(b,'list')).cards,[])
  assert.equal(sql.exec('SELECT count(*) n FROM postcards')[0].n,0)
  sql.exec=query
  assert.equal((await mail(a,'send',{peer:bob,body})).error,undefined)
})

test('contact capacity oracle • a full contact list cannot prevent blocking a currently allowed sender',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,sql,mail}=h
  await h.consent()
  for(let i=0;i<63;i++)sql.exec('INSERT INTO postcard_links VALUES(?,?,?,?)',alice,'u-'+i.toString(16).padStart(32,'0'),'Friend',0)
  assert.ok((await mail(a,'allow',{peer:eve})).error)
  const {links}=await mail(a,'block',{peer:bob})
  assert.equal(links.length,64)
  assert.equal(links.find(o=>o.peer===bob).blocked,1)
  assert.equal((await mail(a,'remove',{peer:bob})).links.length,63)
  assert.equal((await mail(a,'allow',{peer:eve})).links.length,64)
})

test('idempotency & pagination oracle (#27709) • clientNonce deduplicates dropped-ack retries and cursor paging covers full inbox without gaps',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,mail,sql,clock}=h
  await h.consent()
  const r1=await mail(a,'send',{peer:bob,body:'Once only',clientNonce:'nonce-0001'})
  assert.ok(r1.receiptId)
  const r2=await mail(a,'send',{peer:bob,body:'Once only',clientNonce:'nonce-0001'},100)
  assert.equal(r2.duplicate,true)
  assert.equal(r2.receiptId,r1.receiptId)
  assert.equal(sql.exec('SELECT count(*) AS n FROM postcards')[0].n,1)
  for(let i=2;i<=5;i++){
    await mail(a,'send',{peer:bob,body:'Card '+i,clientNonce:'nonce-000'+i},10000)
  }
  const page1=await mail(b,'list',{cardLimit:2})
  const page2=await mail(b,'list',{cardLimit:2,cardCursor:page1.nextCardCursor})
  const page3=await mail(b,'list',{cardLimit:2,cardCursor:page2.nextCardCursor})
  assert.equal(page1.cards.length,2)
  assert.equal(page2.cards.length,2)
  assert.equal(page3.cards.length,1)
  assert.equal(page3.nextCardCursor,null)
  const seen=new Set([...page1.cards,...page2.cards,...page3.cards].map(c=>c.id))
  assert.equal(seen.size,5)
  for(const bad of [':abc','1802592000000:'+page1.cards[0].id+':extra','notacursor','1802592000000:',12345,{}]){
    assert.equal((await mail(b,'list',{cardCursor:bad,cardLimit:2})).error,'Invalid cursor.')
  }
  // Receipt expires cleanly on alarm
  clock.now+=postcardLife+1000
  await h.alarm()
  assert.equal(sql.exec('SELECT count(*) AS n FROM postcard_receipts')[0].n,0)
})

test('composer receipt oracle (#27709) • manual retry after a lost acknowledgment stores one postcard across restarts',async t=>{
  const h=await hotel(t)
  if(!h)return
  await h.consent()
  const element=tag=>({
    tag,value:'',style:{},children:[],append(child){this.children.push(child)},
    replaceChildren(){this.children=[]},focus(){},setAttribute(){},
    get childElementCount(){return this.children.length},
  })
  const root=element('main')
  function find(test,node=root){
    if(test(node))return node
    for(const child of node.children){
      const result=find(test,child)
      if(result)return result
    }
  }
  const button=label=>find(el=>el.tag==='button'&&el.textContent===label)
  const events={addEventListener(){},removeEventListener(){}}
  const prevDoc=globalThis.document,prevWin=globalThis.window
  let close
  const receipts=[]
  try{
    globalThis.window=events
    globalThis.document={...events,hidden:false,createElement:element}
    postcards({
      online:()=>true,owner:()=>alice,player:{id:alice},people:()=>[],
      panel:()=>root,onClose:fn=>{close=fn},
      async postcard({op,...params}){
        const reply=await h.mail(h.a,op,params,11000)
        if(op!=='send')return reply
        assert.ok(params.clientNonce)
        receipts.push(reply.receiptId)
        return receipts.length===1?{error:'Ack lost'}:reply
      },
    })
    await new Promise(resolve=>setImmediate(resolve))
    button('Write').onclick()
    const send=async text=>{
      const editor=find(el=>el.tag==='textarea')
      editor.value=text
      editor.oninput()
      await button('Send postcard').onclick()
    }
    await send(body)
    h.restart()
    await send(body)
    assert.ok(receipts[0])
    assert.equal(receipts[1],receipts[0])
    assert.equal(h.sql.exec('SELECT count(*) AS n FROM postcards')[0].n,1)
    button('Write').onclick()
    await send(body)
    assert.notEqual(receipts[2],receipts[0])
    assert.equal(h.sql.exec('SELECT count(*) AS n FROM postcards')[0].n,2)
  }finally{
    close?.()
    globalThis.window=prevWin
    globalThis.document=prevDoc
  }
})

test('10× inbox oracle (#27709) • 240 synthetic tied rows paginate once each without relaxing the live cap',async t=>{
  const h=await hotel(t)
  if(!h)return
  await h.consent()
  const ids=[]
  for(let i=0;i<240;i++){
    const id=crypto.randomUUID()
    ids.push(id)
    h.sql.exec('INSERT INTO postcards(id,recipient,sender,alias,body,sent,expires) VALUES(?,?,?,?,?,?,?)',
      id,bob,alice,'A','x'.repeat(320),h.clock.now,h.clock.now+postcardLife)
  }
  const latencies=[]
  for(let round=0;round<10;round++){
    const seen=[]
    let cursor=null
    do{
      const begin=performance.now()
      const page=await h.mail(h.b,'list',{cardCursor:cursor,cardLimit:24})
      latencies.push(performance.now()-begin)
      assert.equal(page.cards.length,24)
      seen.push(...page.cards.map(c=>c.id))
      assert.ok(seen.length<=240)
      cursor=page.nextCardCursor
    }while(cursor)
    assert.deepEqual(seen,ids.sort())
  }
  latencies.sort((a,b)=>a-b)
  t.diagnostic('Node SQLite 240-row inbox, 100 pages including WS handling, p95 '+latencies[94].toFixed(3)+' ms')
  assert.ok((await h.mail(h.a,'send',{peer:bob,body})).error)
  h.clock.now+=postcardLife
  await h.alarm()
  assert.equal(h.sql.exec('SELECT count(*) AS n FROM postcards')[0].n,0)
})
