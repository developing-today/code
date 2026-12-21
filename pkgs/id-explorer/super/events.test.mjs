import test from 'node:test'
import assert from 'node:assert/strict'
import {barThemeDag,boothTone,decorate,design,keep,serves,themeHistory,validDecor} from './events.mjs'
import {createCardTable,dealCards,drawCard,flipTopPile,passTurn,playCard,publicCardView,resetCardTable,returnHandToDeck,shuffleDeck} from './cards.mjs'
import {appendJump,appendSave,appendUndo,canUndo,createThemeDag,currentTheme,listThemeHistory,resolveThemeNode,validThemeDag} from './theme-dag.mjs'
import {floor,spawn} from './floor.mjs'
import {near} from './play.mjs'
import {trajectory} from './atmosphere.mjs'
import {allowedEdit,controls,SuperWorld} from './world.mjs'
import {connect} from './sync.mjs'

const read=state=>(k,f)=>state[k]??f
const catalog=[{id:'birds',title:'Birds'}]
const make=(state={})=>floor({catalog,read:read(state),night:()=>false})
const decorated=make().objects.filter(o=>o.booth&&o.kind!=='chair')
const approach=o=>({x:o.x,y:o.y+56})

test('Wire oracle • three bounded hall indices or four booth indices, no extra coordinates, arbitrary colors or text',()=>{
  for(const [key,n,d] of [['festival',4,3],['booth0',5,4]]){
    for(let i=0;i<n**d;i++){
      const value=Array.from({length:d},(_,j)=>Math.floor(i/(n**j))%n)
      assert.equal(allowedEdit(key,value,0,0,[]),'')
      assert.equal(allowedEdit(key,value,0,1,[]),'Changed by another player')
    }
    for(const v of [null,{},true,[],Array(d),Array(d+1).fill(0),Array(d).fill('1'),Array(d).fill(-1),
      Array(d).fill(.1),Array(d).fill(n),Array(d).fill(Infinity),Array(d).fill(['x'])])assert.equal(validDecor(key,v),false)
  }
  for(const k of ['booth','booth00','booth9','booth0x','Festival','festival1','constructor'])assert.ok(allowedEdit(k,[0,0,0,0],0,0,[]))
})

test('Interaction oracle • each of nine reachable tables operates only its own setting, three hall anchors accept events',()=>{
  const {objects}=make()
  const world=controls(read({}))
  assert.equal(decorated.length,9)
  assert.equal(new Set(decorated.map(o=>o.booth)).size,9)
  for(const o of decorated){
    const actor=approach(o)
    assert.equal(near(actor,objects).booth,o.booth)
    assert.equal(objects.filter(q=>q.booth===o.booth&&q.kind==='chair').length,5)
    assert.ok(world.interaction(o.booth,spawn,[0,0,0,0]).error)
    assert.equal(serves(o,'festival'),o.x>840)
    assert.equal(!!world.interaction('festival',actor,[1,2,3]).error,o.x<=840)
    for(const target of decorated) {
      assert.equal(!!world.interaction(target.booth,actor,[1,2,3,4]).error,target.booth!==o.booth)
    }
  }
})

test('Spatial oracle • every festival combination preserves all collision footprints, chair anchors and a rebound into the hall couch',()=>{
  const geometry=objects=>objects.map(({x,y,w,h,kind,solid})=>[x,y,w,h,kind,solid])
  const ball={x:1350,y:2755,z:0,vx:0,vy:620,vz:0}
  const expected=make().objects, path=trajectory(ball,expected)
  assert.ok(path.frames.some(f=>f.vy<0))
  for(let plan=0;plan<4;plan++)for(let accent=0;accent<4;accent++)for(let center=0;center<4;center++){
    const state={festival:[plan,accent,center]}
    for(const o of decorated)state[o.booth]=[accent,4,center,plan]
    const {objects}=make(state)
    assert.deepEqual(geometry(objects),geometry(expected))
    assert.deepEqual(trajectory(ball,objects),path)
  }
})

test('Preference oracle • personal settings survive reload, stay separate from shared settings and fall back on cache corruption',()=>{
  const state={festival:[1,0,0],booth1:[1,3,1,1]}
  const local={}
  const viewer=(store=local)=>({read:read(state),local:(k,f)=>store[k]??f,save:(k,v)=>store[k]=structuredClone(v)})
  // The host scopes storage per profile. A reload of A reads A's edits,
  // while B reads the shared design even if its first access happens later.
  const a=viewer(),b=viewer({})
  const table=decorated.find(o=>o.booth==='booth6')
  assert.equal(boothTone(a,table,0,'plum'),'wine')
  assert.ok(keep(a,'festival',[2,1,0]))
  assert.equal(boothTone(a,table,0,'plum'),'teal')
  assert.equal(boothTone(b,table,0,'plum'),'wine')
  assert.deepEqual(design(viewer(),'festival'),[2,1,0])
  assert.ok(keep(a,'booth6',[3,4,4,1]))
  assert.equal(boothTone(a,table,0,'teal'),'plum')
  assert.ok(keep(a,'booth6',null))
  assert.ok(keep(a,'festival',null))
  assert.deepEqual(design(a,'festival'),[1,0,0])
  assert.equal(keep(a,'booth1',[999,1,3,4]),false)
  assert.equal(keep({...a,save:()=>{}},'festival',[2,1,2]),false)
  local['events.v1']={festival:'malformed'}
  assert.deepEqual(design(viewer(),'festival'),[1,0,0])
})

test('Room oracle • a nearby edit survives hibernation, stale and distant changes cannot overwrite it, house reset is shared',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires Node SQLite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const table=decorated.find(o=>o.booth==='booth7')
  function socket(id,p){
    let saved={tokens:35,at:Date.now(),player:{id,...p}}
    return {readyState:1,packets:[],deserializeAttachment:()=>structuredClone(saved),serializeAttachment:a=>{saved=structuredClone(a)},
      send(raw){this.packets.push(JSON.parse(raw))}}
  }
  const a=socket('A',approach(table)),b=socket('B',spawn)
  const ctx={storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>[a,b]}
  let world=new SuperWorld(ctx)
  const post=(ws,rev,value)=>world.webSocketMessage(ws,JSON.stringify({type:'edit',key:'festival',rev,value}))
  await post(a,0,[3,2,1])
  assert.deepEqual(b.packets.at(-1).value,[3,2,1])
  world=new SuperWorld(ctx)
  assert.deepEqual(world.state.festival,{rev:1,value:[3,2,1]})
  await post(a,0,[1,1,1])
  assert.match(a.packets.at(-1).error,/Changed/)
  await post(b,1,[1,2,3])
  assert.match(b.packets.at(-1).error,/closer/)
  await post(a,1,[0,0,0])
  assert.deepEqual(b.packets.at(-1).value,[0,0,0])
  assert.equal(new SuperWorld(ctx).state.festival.rev,2)
  assert.equal(sql.exec("SELECT COUNT(*) n FROM events WHERE kind='edit'")[0].n,2)
})

test('Editor oracle • preview is reversible, offline saves never mutate the public room, publication waits for an acknowledgement',t=>{
  const nodes=[]
  const previous=Object.getOwnPropertyDescriptor(globalThis,'document')
  t.after(()=>{if(previous)Object.defineProperty(globalThis,'document',previous);else delete globalThis.document})
  function element(tag){
    const node={tag,style:{},append(){},setAttribute(){},querySelectorAll:type=>nodes.filter(n=>n.tag===type),getContext:()=>null}
    nodes.push(node)
    return node
  }
  Object.defineProperty(globalThis,'document',{value:{createElement:element},configurable:true})
  let online=false,listener,pending,stored
  const closes=[],state={}
  const api={panel:()=>{nodes.length=0;return element('panel')},onClose:fn=>closes.push(fn),say:()=>{},
    close:()=>{for(const fn of closes.splice(0))fn()},online:()=>online,writable:()=>online&&!pending,
    local:(k,f)=>stored??f,save:(_,v)=>stored=v,read:read(state),watch:(_,fn)=>listener=fn,
    write:(key,value)=>{pending={key,value};return true}}
  const table=decorated.find(o=>o.booth==='booth8')
  const open=()=>decorate(api,table,make(),true)
  const btn=text=>nodes.find(n=>n.tag==='button'&&n.textContent===text)
  function choose(plan){
    const select=nodes.find(n=>n.tag==='select')
    select.value=String(plan)
    select.onchange()
  }
  open()
  choose(3)
  assert.equal(btn('Share with room').disabled,true)
  assert.deepEqual(design(api,'festival'),[3,0,0])
  api.close()
  assert.deepEqual(design(api,'festival'),[0,0,0])
  open()
  choose(2)
  btn('Keep on device').onclick()
  assert.equal(pending,undefined)
  assert.deepEqual(design(api,'festival'),[2,0,0])
  online=true
  open()
  choose(1)
  btn('Share with room').onclick()
  assert.deepEqual(pending,{key:'festival',value:[1,0,0]})
  assert.deepEqual(stored.festival,[2,0,0])
  state.festival=pending.value
  pending=null
  listener(state.festival)
  assert.equal(stored.festival,undefined)
  assert.deepEqual(design(api,'festival'),[1,0,0])
})

test('Canvas oracle • each layout has a distinct static footprint and restores the world transform',()=>{
  const signatures=new Set()
  for(let plan=0;plan<4;plan++){
    const model=make({festival:[plan,1,3],booth1:[3,1,2,4]})
    let depth=0
    const calls=[]
    const canvas=new Proxy({
      save(){depth++},
      restore(){depth--;assert.ok(depth>=0)},
      fillRect(...args){
        assert.ok(args.every(Number.isFinite))
        assert.equal(typeof this.fillStyle,'string')
        calls.push([this.fillStyle,...args])
      }
    },{get:(o,k)=>o[k]??(()=>{})})
    model.draw(canvas,1880,3900,1100,1800)
    signatures.add(JSON.stringify(calls))
    for(const o of model.objects)if(o.booth)model.paint(canvas,o)
    assert.equal(depth,0)
  }
  assert.equal(signatures.size,4)
})

test('ORA-EVENTS-ISOLATION • #27757 symmetric A/B stores, independent reloads, latest-shared reveal and storage errors',()=>{
  const state={festival:[1,0,0],booth0:[0,1,2,3],booth1:[1,1,1,1],booth2:[2,2,2,2],booth3:[3,3,3,3],booth4:[4,4,0,1],booth5:[0,2,1,2]}
  const storeA={},storeB={}
  const mk=(store,fail=false)=>({
    read:read(state),
    local:(k,f)=>store[k]??f,
    save:(k,v)=>{if(!fail)store[k]=structuredClone(v)}
  })
  const a=mk(storeA),b=mk(storeB)
  // A edits every south booth and festival; B stays on shared design.
  for(const k of ['booth0','booth1','booth2','booth3','booth4','booth5']){
    assert.ok(keep(a,k,[3,4,2,1]))
    assert.deepEqual(design(a,k),[3,4,2,1])
    assert.deepEqual(design(b,k),state[k])
  }
  assert.ok(keep(a,'festival',[3,2,1]))
  assert.deepEqual(design(b,'festival'),[1,0,0])
  // B writes its own independent override; A keeps A's override after both reload.
  assert.ok(keep(b,'festival',[2,3,2]))
  assert.deepEqual(design(mk(storeA),'festival'),[3,2,1])
  assert.deepEqual(design(mk(storeB),'festival'),[2,3,2])
  // Shared design changes underneath while personal overrides are active; clearing A reveals the latest shared state.
  state.festival=[0,3,2]
  assert.deepEqual(design(mk(storeA),'festival'),[3,2,1])
  assert.ok(keep(mk(storeA),'festival',null))
  assert.deepEqual(design(mk(storeA),'festival'),[0,3,2])
  assert.deepEqual(design(mk(storeB),'festival'),[2,3,2])
  // Storage write drop/failure leaves previous state intact.
  assert.equal(keep(mk(storeB,true),'festival',[1,1,1]),false)
  assert.deepEqual(design(mk(storeB),'festival'),[2,3,2])
})

test('ORA-EVENTS-EDITOR • strict select validation (F1), keep() false/read-back error (F2), offline unlock (F3a), online optimistic lock, stale base lock (F4) and offline status (F5)',t=>{
  const nodes=[]
  const previous=Object.getOwnPropertyDescriptor(globalThis,'document')
  t.after(()=>{if(previous)Object.defineProperty(globalThis,'document',previous);else delete globalThis.document})
  function element(tag){
    const node={tag,style:{},disabled:false,append(){},setAttribute(){},querySelectorAll:type=>nodes.filter(n=>n.tag===type),getContext:()=>null}
    nodes.push(node)
    return node
  }
  Object.defineProperty(globalThis,'document',{value:{createElement:element},configurable:true})
  let online=true,writable=true,listener,failSave=false,saveResult=undefined,throwRead=false,stored={}
  const closes=[],state={festival:[0,0,0]}
  const api={
    panel:()=>{nodes.length=0;return element('panel')},
    onClose:fn=>closes.push(fn),say(){},close:()=>{for(const fn of closes.splice(0))fn()},
    online:()=>online,writable:()=>writable,
    local:(k,f)=>{if(throwRead)throw Error('SecurityError');return stored[k]??f},
    save:(k,v)=>{if(failSave)throw Error('quota');if(saveResult===false)return false;stored[k]=structuredClone(v)},
    read:read(state),watch:(_,fn)=>{listener=fn},write:()=>true
  }
  const table=decorated.find(o=>o.booth==='booth8')
  decorate(api,table,make(),true)
  const btn=text=>nodes.find(n=>n.tag==='button'&&n.textContent===text)
  const status=nodes.find(n=>n.tag==='p')
  const select=nodes.find(n=>n.tag==='select')
  // F1: Malformed and coerced select values rejected without corrupting preview.
  for(const bad of ['99','NaN','-1','','   ','0.0',' 1 ','1e0','0x1',null]){
    select.value=bad
    select.onchange()
    assert.deepEqual(design(api,'festival'),[0,0,0],'rejected '+String(bad))
    assert.equal(select.value,'0')
  }
  // F2: Throwing save, explicit false save (even if stored JSON matches), and throwing read-back all fail safely.
  failSave=true
  btn('Keep on device').onclick()
  assert.match(status.textContent,/Could not save on this device/)
  failSave=false
  const matchingData={festival:[0,0,0]}
  stored['events.v1']=structuredClone(matchingData)
  saveResult=false
  assert.equal(keep(api,'festival',[0,0,0]),false,'explicit api.save()===false must return false even when local matches')
  saveResult=undefined
  throwRead=true
  assert.equal(keep(api,'festival',[1,0,0]),false,'throwing api.local() read-back must return false')
  const uncachedApi={read:read(state),local:()=>{throw Error('SecurityError')},save:()=>true}
  assert.equal(keep(uncachedApi,'festival',[1,0,0]),false,'uncached throwing api.local() must return false')
  throwRead=false
  stored={}
  // F5: Idle + offline watch shows offline guidance instead of room-changed message.
  online=false;writable=false
  listener([0,0,0])
  assert.equal(btn('Share with room').disabled,true)
  assert.match(status.textContent,/Offline/)
  assert.doesNotMatch(status.textContent,/The room changed/)
  // R2-4: Idle offline -> back online with unchanged base restores ready state, not room-changed warning.
  online=true;writable=true
  listener([0,0,0])
  assert.equal(btn('Share with room').disabled,false)
  assert.equal(status.textContent,'You are seeing the shared look.')
  assert.doesNotMatch(status.textContent,/The room changed/)
  // External change while idle online makes base stale -> Share with room stays disabled.
  online=true;writable=true
  state.festival=[2,1,0]
  listener([2,1,0])
  assert.equal(btn('Share with room').disabled,true)
  assert.match(status.textContent,/Show shared to review/)
  // F3a: Submit, then connectivity drops while !writable -> unlocks immediately without waiting 10s.
  api.close()
  decorate(api,table,make(),true)
  const sel2=nodes.find(n=>n.tag==='select'),status2=nodes.find(n=>n.tag==='p')
  sel2.value='1';sel2.onchange()
  nodes.find(n=>n.tag==='button'&&n.textContent==='Share with room').onclick()
  assert.equal(sel2.disabled,true)
  online=false;writable=false
  listener([2,1,0])
  assert.equal(sel2.disabled,false)
  assert.match(status2.textContent,/Connection lost/)
  // F3b (updated to match sync.mjs optimistic-write contract): online && !writable during submit stays locked waiting for server ack.
  online=true;writable=true
  api.close()
  decorate(api,table,make(),true)
  const sel3=nodes.find(n=>n.tag==='select'),status3=nodes.find(n=>n.tag==='p')
  sel3.value='1';sel3.onchange()
  nodes.find(n=>n.tag==='button'&&n.textContent==='Share with room').onclick()
  assert.equal(sel3.disabled,true)
  online=true;writable=false
  listener([1,0,0])
  assert.equal(sel3.disabled,true,'online && !writable reflects in-flight optimistic write and must stay locked')
  assert.equal(status3.textContent,'Waiting for the room…')
  // F4: Submit conflict -> lock(false) leaves Share with room disabled because base is stale.
  online=true;writable=true
  api.close()
  decorate(api,table,make(),true)
  const sel4=nodes.find(n=>n.tag==='select'),status4=nodes.find(n=>n.tag==='p')
  const pub4=nodes.find(n=>n.tag==='button'&&n.textContent==='Share with room')
  sel4.value='1';sel4.onchange()
  pub4.onclick()
  assert.equal(sel4.disabled,true)
  state.festival=[3,0,0]
  listener([3,0,0])
  assert.equal(sel4.disabled,false)
  assert.equal(pub4.disabled,true,'Share with room must stay disabled after conflict during submit')
  assert.match(status4.textContent,/Show shared to review/)
  api.close()
})

test('ORA-EVENTS-SYNC-OPTIMISTIC • real sync.mjs connect() keeps Share locked during optimistic flight, settles ack/conflict cleanly, and never overwrites synchronous terminal watch callbacks',async t=>{
  const nodes=[]
  const savedProps=new Map()
  const setGlobal=(k,v)=>{
    savedProps.set(k,Object.getOwnPropertyDescriptor(globalThis,k))
    Object.defineProperty(globalThis,k,{value:v,configurable:true,writable:true})
  }
  const timers=new Map(),cleared=new Set()
  let nextTimer=1
  const origSetTimeout=globalThis.setTimeout,origClearTimeout=globalThis.clearTimeout
  const sockets=[]
  class FakeWS {
    constructor(url){this.url=String(url);this.readyState=0;this.bufferedAmount=0;this.sent=[];sockets.push(this)}
    send(raw){this.sent.push(JSON.parse(raw))}
    close(){this.readyState=3;this.onclose?.({code:1000})}
  }
  setGlobal('document',{hidden:false,createElement(tag){
    const node={tag,style:{},disabled:false,append(){},setAttribute(){},querySelectorAll:type=>nodes.filter(n=>n.tag===type),getContext:()=>null}
    nodes.push(node)
    return node
  }})
  setGlobal('window',{addEventListener(){},removeEventListener(){}})
  setGlobal('location',{href:'https://super.invalid/super/'})
  setGlobal('navigator',{onLine:true})
  setGlobal('WebSocket',FakeWS)
  setGlobal('setTimeout',(fn,ms,...args)=>{
    if(ms===10000){const id=nextTimer++;timers.set(id,{fn,ms});return id}
    return origSetTimeout(fn,ms,...args)
  })
  setGlobal('clearTimeout',id=>{
    if(timers.has(id)){cleared.add(id);return}
    return origClearTimeout(id)
  })
  const closes=[],said=[],store={'events.v1':{festival:[2,0,0]}}
  let conn,closedCount=0
  t.after(()=>{
    conn?.stop()
    for(const fn of closes.splice(0))fn()
    for(const [k,desc] of savedProps){
      if(desc)Object.defineProperty(globalThis,k,desc)
      else delete globalThis[k]
    }
  })
  const player={id:undefined,x:1880,y:3900,name:'Tester',color:'#fff',moving:false}
  const local=(k,f)=>Object.hasOwn(store,k)?structuredClone(store[k]):f
  const save=(k,v)=>{store[k]=structuredClone(v)}
  conn=connect({player,owner:()=>'guest',local,save,onClose:fn=>closes.push(fn),say:m=>said.push(m),message(){},recover(){}})
  const ws=sockets[0]
  assert.ok(ws,'expected connect() to open WebSocket')
  ws.readyState=1
  await ws.onopen()
  const hi=ws.sent.find(m=>m.type==='hi')
  assert.ok(hi,'expected hi packet')
  ws.onmessage({data:JSON.stringify({type:'welcome',player:{id:hi.expected,x:1880,y:3900},n:0,at:1000,state:{festival:{rev:0,value:[0,0,0]}},people:[]})})
  const api={
    panel:()=>{nodes.length=0;const p={tag:'panel',style:{},disabled:false,append(){},setAttribute(){},querySelectorAll:type=>nodes.filter(n=>n.tag===type),getContext:()=>null};return p},
    onClose:fn=>closes.push(fn),
    close:()=>{closedCount++;for(const fn of closes.splice(0))fn()},
    say:m=>said.push(m),
    online:conn.online,writable:conn.writable,local,save,read:conn.read,watch:conn.watch,write:conn.write
  }
  const table=decorated.find(o=>o.booth==='booth8')
  decorate(api,table,make(),true)
  const sel=nodes.find(n=>n.tag==='select'),status=nodes.find(n=>n.tag==='p')
  const pub=nodes.find(n=>n.tag==='button'&&n.textContent==='Share with room')
  sel.value='1';sel.onchange()
  pub.onclick()
  // Real sync.mjs marks optimistic write in-flight (online=true, writable=false) and fires watch synchronously.
  assert.equal(conn.online(),true)
  assert.equal(conn.writable('festival'),false)
  assert.equal(sel.disabled,true,'select must remain locked during in-flight optimistic write')
  assert.equal(pub.disabled,true)
  assert.equal(status.textContent,'Waiting for the room…')
  assert.equal(closedCount,0)
  assert.deepEqual(said,[])
  assert.deepEqual(store['events.v1'],{festival:[2,0,0]})
  assert.equal(timers.size,1)
  const waitTimer=[...timers.keys()][0]
  assert.equal(cleared.has(waitTimer),false)
  const edit=ws.sent.find(m=>m.type==='edit')
  assert.deepEqual(edit,{type:'edit',key:'festival',rev:0,value:[1,0,0]})
  // Server ack arrives: timer cleared, personal override removed, panel closed, confirmation spoken.
  ws.onmessage({data:JSON.stringify({type:'edit',key:'festival',rev:1,value:[1,0,0]})})
  assert.equal(cleared.has(waitTimer),true,'ack must clear the 10s confirmation timer')
  assert.equal(closedCount,1)
  assert.deepEqual(said,['Shared look updated'])
  assert.equal(store['events.v1'].festival,undefined)
  assert.doesNotMatch(status.textContent,/The room changed|Cannot share right now/)

  // Real sync.mjs conflict path: server rejects with another player's value.
  timers.clear();cleared.clear()
  decorate(api,table,make(),true)
  const selC=nodes.find(n=>n.tag==='select'),statusC=nodes.find(n=>n.tag==='p')
  const pubC=nodes.find(n=>n.tag==='button'&&n.textContent==='Share with room')
  selC.value='2';selC.onchange()
  pubC.onclick()
  assert.equal(selC.disabled,true)
  assert.equal(timers.size,1)
  const conflictTimer=[...timers.keys()][0]
  ws.onmessage({data:JSON.stringify({type:'edit',key:'festival',rev:2,value:[3,0,0],error:'Changed by another player'})})
  assert.equal(cleared.has(conflictTimer),true)
  assert.equal(selC.disabled,false)
  assert.equal(pubC.disabled,true)
  assert.equal(statusC.textContent,'The room changed. Show shared to review.')
  api.close()

  // Synchronous terminal watch callbacks fired inside api.write() must never be overwritten or leak a 10s timer.
  for(const scenario of [
    {name:'sync-ack',nextOnline:true,nextWritable:true,nextValue:[1,0,0],expectClosed:1,expectSaid:['Shared look updated'],avoid:/Waiting for the room/},
    {name:'sync-offline',nextOnline:false,nextWritable:false,nextValue:[0,0,0],expectClosed:0,expectSaid:[],expectStatus:/Connection lost/},
    {name:'sync-conflict',nextOnline:true,nextWritable:true,nextValue:[3,0,0],expectClosed:0,expectSaid:[],expectStatus:/Show shared to review/}
  ]){
    timers.clear();cleared.clear()
    let sOnline=true,sWritable=true,sListener,sClosed=0
    const sSaid=[],sState={festival:[0,0,0]},sCloses=[],sStore={}
    const sApi={
      panel:()=>{nodes.length=0;return {tag:'panel',style:{},disabled:false,append(){},setAttribute(){},querySelectorAll:type=>nodes.filter(n=>n.tag===type),getContext:()=>null}},
      onClose:fn=>sCloses.push(fn),
      close:()=>{sClosed++;for(const fn of sCloses.splice(0))fn()},
      say:m=>sSaid.push(m),
      online:()=>sOnline,writable:()=>sWritable,
      local:(k,f)=>sStore[k]??f,save:(k,v)=>{sStore[k]=structuredClone(v)},
      read:read(sState),watch:(_,fn)=>{sListener=fn},
      write:()=>{sOnline=scenario.nextOnline;sWritable=scenario.nextWritable;sState.festival=scenario.nextValue;sListener(scenario.nextValue);return true}
    }
    decorate(sApi,table,make(),true)
    const sSel=nodes.find(n=>n.tag==='select'),sStatus=nodes.find(n=>n.tag==='p')
    const sPub=nodes.find(n=>n.tag==='button'&&n.textContent==='Share with room')
    sSel.value='1';sSel.onchange()
    sPub.onclick()
    assert.equal(timers.size,0,scenario.name+' must not arm a 10s timer after synchronous terminal watch')
    assert.equal(sClosed,scenario.expectClosed,scenario.name+' close count')
    assert.deepEqual(sSaid,scenario.expectSaid,scenario.name+' spoken text')
    assert.doesNotMatch(sStatus.textContent,/Waiting for the room/,scenario.name+' must not overwrite terminal status')
    if(scenario.expectStatus)assert.match(sStatus.textContent,scenario.expectStatus,scenario.name)
    if(scenario.expectClosed===0)assert.equal(sSel.disabled,false,scenario.name+' must remain unlocked')
    sApi.close()
  }
})

test('oracle: cards.mjs • shared 52-card conservation, deal/draw/play/flip/pass/return/reset, and strict per-actor hand privacy',()=>{
  let seed=0x12345678
  const rng=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/4294967296}
  const countAllCards=s=>{
    const all=[...s.deck,...s.pile.map(p=>p.card),...Object.values(s.hands).flat()]
    assert.equal(all.length,52,'deck + pile + hands must always equal 52')
    assert.equal(new Set(all).size,52,'all 52 cards must remain unique')
  }
  let s=createCardTable({players:['alice','bob'],rng})
  countAllCards(s)
  assert.equal(s.turn,'alice')

  const dealt=dealCards(s,5,'alice')
  countAllCards(dealt)
  assert.equal(dealt.hands.alice.length,5)
  assert.equal(dealt.hands.bob.length,5)
  assert.equal(dealt.deck.length,42)
  assert.equal(s.deck.length,52,'dealCards must not mutate input state')

  // Privacy: Alice sees her own hand and only Bob's card count.
  const aliceView=publicCardView(dealt,'alice')
  const bobView=publicCardView(dealt,'bob')
  assert.deepEqual(aliceView.hands.alice,dealt.hands.alice)
  assert.equal(aliceView.hands.bob,undefined)
  assert.equal(aliceView.handCounts.bob,5)
  for(const bCard of dealt.hands.bob){
    assert.equal(aliceView.hands.alice.includes(bCard),false)
  }
  assert.deepEqual(bobView.hands.bob,dealt.hands.bob)
  assert.equal(bobView.hands.alice,undefined)
  assert.equal(bobView.handCounts.alice,5)

  // Draw, play face-down (masked), flip face-up (revealed), pass turn, return hand, reset.
  s=drawCard(dealt,'alice')
  countAllCards(s)
  assert.equal(s.hands.alice.length,6)
  const hiddenCard=s.hands.alice[0]
  s=playCard(s,'alice',0,{faceUp:false})
  countAllCards(s)
  assert.equal(s.pile.length,1)
  assert.equal(s.turn,'bob')
  assert.equal(publicCardView(s,'bob').topCard.card,null,'face-down pile card must be masked')
  assert.equal(publicCardView(s,'bob').topCard.label,'🂠')
  assert.equal(JSON.stringify(publicCardView(s,'bob')).includes('"card":'+hiddenCard),false)

  s=flipTopPile(s,'bob')
  assert.equal(publicCardView(s,'bob').topCard.faceUp,true)
  assert.equal(publicCardView(s,'bob').topCard.card,hiddenCard)

  s=passTurn(s,'bob')
  assert.equal(s.turn,'alice')

  s=returnHandToDeck(s,'alice',{rng})
  countAllCards(s)
  assert.equal(s.hands.alice.length,0)

  s=shuffleDeck(s,'alice',rng)
  countAllCards(s)

  const reset=resetCardTable(s,null,rng)
  countAllCards(reset)
  assert.equal(reset.deck.length,52)
  assert.equal(reset.pile.length,0)
  assert.equal(reset.hands.alice.length,0)
  assert.equal(reset.hands.bob.length,0)
})

test('oracle: theme-dag.mjs • immutable pointer-DAG undo without payload duplication, double undo, undo->save->undo, cycle guard, direct jump, and events.mjs UI integration',t=>{
  let dag=createThemeDag({payload:[0,0,0,0],actor:'house',at:1})
  const s0=dag.head
  dag=appendSave(dag,{payload:[1,1,1,1],actor:'alice',at:2})
  const s1=dag.head
  dag=appendSave(dag,{payload:[2,2,2,2],actor:'alice',at:3})
  const s2=dag.head
  dag=appendSave(dag,{payload:[3,3,3,3],actor:'bob',at:4})
  const s3=dag.head
  assert.ok(validThemeDag(dag))
  assert.deepEqual(currentTheme(dag),[3,3,3,3])
  assert.equal(Object.isFrozen(dag.nodes[s3]),true)

  // Invariant 1: Undo twice in a row steps back 2 versions with NO payload duplication.
  dag=appendUndo(dag,{actor:'alice',at:5})
  const u1=dag.head
  assert.equal(dag.nodes[u1].kind,'undo')
  assert.equal(Object.hasOwn(dag.nodes[u1],'payload'),false,'undo node must not duplicate payload')
  assert.equal(dag.nodes[u1].revertTo,s2)
  assert.deepEqual(currentTheme(dag),[2,2,2,2])

  dag=appendUndo(dag,{actor:'alice',at:6})
  const u2=dag.head
  assert.equal(dag.nodes[u2].kind,'undo')
  assert.equal(Object.hasOwn(dag.nodes[u2],'payload'),false)
  assert.equal(dag.nodes[u2].revertTo,s1)
  assert.deepEqual(currentTheme(dag),[1,1,1,1])

  // Invariant 2: Undo -> Save -> Undo undoes the undo (restores the pre-undo state/node!).
  let uDag=createThemeDag({payload:[0,0,0,0],actor:'house',at:1})
  uDag=appendSave(uDag,{payload:[1,0,0,0],actor:'alice',at:2})
  const preUndo=uDag.head
  uDag=appendUndo(uDag,{actor:'alice',at:3})
  assert.deepEqual(currentTheme(uDag),[0,0,0,0])
  uDag=appendSave(uDag,{payload:[4,4,4,4],actor:'bob',at:4})
  assert.deepEqual(currentTheme(uDag),[4,4,4,4])
  uDag=appendUndo(uDag,{actor:'alice',at:5})
  const afterUndoUndo=resolveThemeNode(uDag)
  assert.equal(afterUndoUndo.ok,true)
  assert.equal(afterUndoUndo.nodeId,preUndo,'undo -> save -> undo must restore the pre-undo node')
  assert.deepEqual(afterUndoUndo.payload,[1,0,0,0])

  // Invariant 3: Direct jump selects ANY historical version without stepping through Undo.
  const jumped=appendJump(dag,{targetId:s0,actor:'carol',at:7})
  const jId=jumped.head
  assert.equal(jumped.nodes[jId].kind,'jump')
  assert.equal(Object.hasOwn(jumped.nodes[jId],'payload'),false,'jump node must not duplicate payload')
  assert.equal(jumped.nodes[jId].revertTo,s0)
  assert.deepEqual(currentTheme(jumped),[0,0,0,0])
  const history=listThemeHistory(jumped)
  assert.ok(history.some(h=>h.id===s3&&h.hasPayload))
  assert.ok(history.some(h=>h.id===jId&&!h.hasPayload&&h.isHead))
  assert.ok(canUndo(jumped))

  // Invariant 4: Cycle guard stops cleanly instead of looping.
  const cyclic={
    head:'c1',
    nodes:{
      c1:Object.freeze({id:'c1',prev:null,actor:'x',at:1,kind:'undo',revertTo:'c2'}),
      c2:Object.freeze({id:'c2',prev:'c1',actor:'x',at:2,kind:'jump',revertTo:'c1'}),
    },
  }
  const cycRes=resolveThemeNode(cyclic,'c1')
  assert.equal(cycRes.ok,false)
  assert.equal(cycRes.error,'cycle')

  // Integration check: events.mjs decorate() exposes Undo button and records DAG history on Keep on device.
  const nodes=[]
  const previous=Object.getOwnPropertyDescriptor(globalThis,'document')
  t.after(()=>{if(previous)Object.defineProperty(globalThis,'document',previous);else delete globalThis.document})
  function element(tag){
    const node={tag,style:{},disabled:false,append(){},setAttribute(){},querySelectorAll:type=>nodes.filter(n=>n.tag===type),getContext:()=>null}
    nodes.push(node)
    return node
  }
  Object.defineProperty(globalThis,'document',{value:{createElement:element},configurable:true})
  const store={},closes=[]
  const api={
    panel:()=>{nodes.length=0;return element('panel')},
    onClose:fn=>closes.push(fn),say(){},close:()=>{for(const fn of closes.splice(0))fn()},
    online:()=>false,writable:()=>false,
    local:(k,f)=>store[k]??f,save:(k,v)=>{store[k]=structuredClone(v)},
    read:read({}),watch(){},write:()=>false
  }
  const table=decorated.find(o=>o.booth==='booth0')
  decorate(api,table,make(),false)
  const sel=nodes.find(n=>n.tag==='select')
  sel.value='2';sel.onchange()
  nodes.find(n=>n.tag==='button'&&n.textContent==='Keep on device').onclick()
  assert.equal(themeHistory(api,'booth0').length,2)
  assert.equal(canUndo(barThemeDag(api,'booth0')),true)
  decorate(api,table,make(),false)
  const undoBtn=nodes.find(n=>n.tag==='button'&&n.textContent==='Undo')
  assert.ok(undoBtn,'decorate() must render an Undo button')
  assert.equal(undoBtn.disabled,false)
  undoBtn.onclick()
  assert.equal(barThemeDag(api,'booth0').nodes[barThemeDag(api,'booth0').head].kind,'undo')
  assert.deepEqual(design(api,'booth0'),[0,0,0,0])
  api.close()
})
