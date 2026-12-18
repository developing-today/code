import test from 'node:test'
import assert from 'node:assert/strict'
import {SuperWorld,superRequest,validateTrace,destination,allowedEdit,obstacleMap} from './world.mjs'
import {spawn} from './floor.mjs'

test('origin and upgrade oracle • no cross-site or HTTP admission',async()=>{
  const url='https://hotel.example/api/super/world'
  assert.equal((await superRequest(new Request(url),{})).status,426)
  const req=origin=>new Request(url,{headers:{Upgrade:'websocket',Origin:origin}})
  assert.equal((await superRequest(req('https://other.example'),{})).status,403)
  assert.equal((await superRequest(req('https://hotel.example'),{})).status,503)
  const headers=await superRequest(req('https://hotel.example'),{SUPER_WORLD:{
    idFromName:name=>name,get:id=>({fetch:r=>r.headers})
  }})
  assert.equal(headers.get('X-Super-Actor'),null)
})

test('time and sequence oracle • bounded walk succeeds, malformed or impossible trace fails',()=>{
  const p={...spawn,n:0},points=[]
  for(let n=1;n<=50;n++) {
    points.push({n,x:p.x+n*30,y:p.y,ms:150})
    assert.equal(validateTrace(p,points,150*n).n,n)
  }
  assert.equal(validateTrace(p,points,300),null)
  for(const change of [{x:Infinity},{n:0},{y:5000},{ms:-1},{ms:NaN}])
    assert.equal(validateTrace(p,[{...points[0],...change}],500),null)
  assert.equal(validateTrace(p,Array(257).fill(points[0]),10000),null)
  assert.equal(validateTrace({x:200,y:260,n:0},[{x:200,y:180,n:1,ms:300}],300),null)
})

test('floor oracle • cannot cross walls, service door remains walkable, closing arcade locks both routes',()=>{
  const room={},blocked=obstacleMap((k,f)=>room[k]??f)
  assert.equal(blocked(spawn),false)
  const cross=y=>validateTrace({x:-100,y,n:0},[{x:-40,y,n:1,ms:200}],300,blocked)
  assert.equal(cross(1190),null)
  assert.ok(cross(1310))
  room.arcade=true
  assert.equal(cross(1310),null)
  assert.ok(blocked({x:2700,y:480}))
  assert.ok(!blocked({x:0,y:225}))
})

test('compare-and-swap and shutter oracle • every occupant protects a room, only valid fixtures can mutate',()=>{
  const p=[spawn,{x:-400,y:1200},{x:2000,y:700}]
  for(const key of ['arcade','den']) {
    assert.equal(allowedEdit(key,true,1,1,p),'Room in use')
    assert.equal(allowedEdit(key,false,1,1,p),'')
    assert.equal(allowedEdit(key,true,1,1,[spawn]),'')
  }
  assert.equal(allowedEdit('fridge',{open:true},1,2,p),'Changed by another player')
  assert.ok(allowedEdit('cards',{deck:Array(52).fill(0),index:1},0,0,p))
  assert.ok(allowedEdit('admin',{enabled:true},0,0,p))
  assert.ok(allowedEdit('pool',{balls:[null]},0,0,p))
  assert.ok(allowedEdit('chess',{board:'K'},0,0,p))
})

test('warehouse address oracle • 4×4 district rules and source proximity agree both ways',()=>{
  const home={x:0,y:0}
  for(let x=0;x<10;x++) for(let y=0;y<10;y++){
    const target={x,y},out=destination(home,{source:home,target})
    if(x%4===3&&y%4===3) {assert.equal(out,null);continue}
    assert.equal(out.x,x*1088-(x%4||y%4?0:112))
    assert.equal(out.y,-y*896)
    assert.equal(destination(out,{source:target,target:home,returning:true}).x,0)
    assert.equal(destination({...out,y:out.y+310},{source:target,target:home,returning:true}),null)
  }
  assert.equal(destination(home,{source:home,target:{x:-1,y:4}}),null)
})

test('SQLite recovery oracle • two visitors, one revision, chat, restart, stale write, unchanged durable state',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite) return t.skip('Requires Node with built-in sqlite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>sockets}
  const visitor=user=>{
    let saved={user,at:Date.now(),tokens:35}
    const ws={readyState:1,packets:[],serializeAttachment:a=>saved=structuredClone(a),
      deserializeAttachment:()=>structuredClone(saved),send:v=>ws.packets.push(JSON.parse(v)),
      close:()=>{ws.readyState=3}}
    sockets.push(ws)
    return ws
  }
  let world=new SuperWorld(ctx)
  const post=(s,m)=>world.webSocketMessage(s,JSON.stringify(m))
  const a=visitor('alpha'),b=visitor('beta')
  const hi={type:'hi',key:'a'.repeat(36),name:'Row',id:'forged'}
  await post(a,hi)
  await post(b,hi)
  assert.equal(a.packets[0].player.id,'alpha')
  assert.equal(b.packets[0].people[0].id,'alpha')
  await post(a,{type:'edit',key:'fridge',rev:0,value:{open:true}})
  assert.equal(b.packets.at(-1).rev,1)
  await post(b,{type:'edit',key:'fridge',rev:0,value:{open:false}})
  assert.equal(b.packets.at(-1).error,'Changed by another player')
  await post(b,{type:'chat',text:'hello'})
  assert.equal(a.packets.at(-1).text,'hello')
  await post(a,{type:'pose',points:[{...spawn,x:spawn.x+15,n:1,ms:150}]})
  assert.equal(b.packets.at(-1).player.x,spawn.x+15)
  world.webSocketClose(a,1000)
  world.webSocketClose(b,1000)
  world=new SuperWorld(ctx)
  const c=visitor('alpha')
  await post(c,hi)
  assert.equal(c.packets[0].state.fridge.value.open,true)
  assert.equal(c.packets[0].player.x,spawn.x+15)
  assert.equal(sql.exec("SELECT count(*) AS n FROM events WHERE kind='edit'")[0].n,1)
})
