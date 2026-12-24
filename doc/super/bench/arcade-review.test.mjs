// Node 24. Run from the repo root with node --test doc/super/bench/arcade-review.test.mjs.
// Production geometry, rules and room handler. The visitors and catalog additions
// are fixtures. No browser rendering or production transport is exercised here.
import test from 'node:test'
import assert from 'node:assert/strict'
import {DatabaseSync} from 'node:sqlite'
import {floor,pitches,spawn} from '../../../pkgs/id-explorer/super/floor.mjs'
import {catalog,movement,near,gap} from '../../../pkgs/id-explorer/super/play.mjs'
import {arcadeRefresh,lineupKey} from '../../../pkgs/id-explorer/super/curation.mjs'
import {atmosphere,blocked,trajectory} from '../../../pkgs/id-explorer/super/atmosphere.mjs'
import {SuperWorld,allowedEdit,controls,validateTrace} from '../../../pkgs/id-explorer/super/world.mjs'
import {idle,serve,advance,over,snapshot} from '../../../pkgs/id-explorer/super/scores.mjs'

const pick=id=>({id,namespace:'id',title:id,launch:'/try/player/?app='+id})
const front=['rally','driftline','aurora-reach','sky-courier','asteroids','comet-rally','lanterns']
function model(extra=[],featured=[]){
  const state={},writes=[],visitors=[],player={...spawn}
  const api={player,catalog:[...catalog([]),{id:'lanterns',title:'Lanterns'},...extra],
    read:(k,d)=>state[k]??d,local:(k,d)=>d,people:()=>visitors,sound(){},say(){},
    write:(k,v)=>{writes.push([k,v]);state[k]=v;return true}}
  Object.assign(api,floor(api))
  const refresh=arcadeRefresh(api,featured)
  assert.ok(refresh())
  const inside=o=>api.room(o.x,o.y)==='Arcade'
  const select=kind=>api.objects.filter(o=>o.kind===kind&&inside(o))
  return {api,player,state,writes,visitors,refresh,cabs:select('cabinet'),seats:select('chair'),select}
}

// Walk in short cardinal steps using the same collision and interaction logic
// as the live client. No teleport between reception and any tested stop.
function walker(api,start=spawn){
  const p={x:start.x,y:start.y},walk=movement(p,api)
  function to(axis,end){
    const direction=Math.sign(end-p[axis])
    while(Math.abs(end-p[axis])>1e-6){
      const step=Math.min(4,Math.abs(end-p[axis]))
      const before=p[axis]
      walk.step(step/155,{x:0,y:0,[axis]:direction},api.objects)
      assert.ok(Math.abs((p[axis]-before)*direction-step)<1e-5,'blocked at '+JSON.stringify(p))
    }
    return route
  }
  const route={p,walk,x:v=>to('x',v),y:v=>to('y',v),target:()=>near(p,api.objects)}
  return route
}
const entry=api=>walker(api).x(-790).y(1710).x(-785)
function approach(api,o){
  const lane=o.y>1500?1710:o.y<1050?850:1310
  return entry(api).y(lane).x(o.x).y(o.y+(o.facing==='north'?-60:60))
}
const groups=row=>{
  const banks=[]
  for(const c of row.sort((a,b)=>a.x-b.x)){
    if(!banks.length||c.x-banks.at(-1).at(-1).x>180)banks.push([])
    banks.at(-1).push(c)
  }
  return banks
}

test('S10.1–3/10/11 · five paired banks, every face reachable and individually selectable from reception',()=>{
  const {api,cabs}=model()
  assert.equal(cabs.length,24)
  assert.equal(new Set(cabs.map(o=>o.game.id)).size,24)
  assert.deepEqual(cabs.map(o=>o.slot),Array.from({length:24},(_,i)=>i))
  const rows=[...new Set(cabs.map(o=>o.y))].sort((a,b)=>b-a)
  assert.equal(rows.length,4)
  for(const [i,y] of rows.entries()){
    const banks=groups(cabs.filter(o=>o.y===y))
    assert.deepEqual(banks.map(b=>b.length),i<2?[3,3]:[2,2,2])
    assert.ok(banks.flat().every(o=>o.facing===(i%2?'north':'south')))
  }
  for(const c of cabs){
    const route=approach(api,c)
    assert.equal(route.target(),c)
    assert.ok(gap(route.p,c)>=10)
    if(!['rally','lanterns'].includes(c.game.id)){
      const origin='https://hotel.invalid',url=new URL(c.game.launch,origin)
      assert.equal(url.origin,origin)
      if(url.pathname==='/try/player/')assert.equal(url.searchParams.get('app'),c.game.id)
      else assert.equal(url.pathname,({driftline:'/try/live/', 'aurora-reach':'/try/reach/', 'sky-courier':'/try/haven/'})[c.game.id])
    }
  }
})

test('S10.3 · two walking lanes at every side gap and three lanes along both rows of backs',()=>{
  const {api,cabs}=model()
  const north=[...new Set(cabs.filter(c=>c.facing==='north').map(c=>c.y))]
  let lanes=0
  for(const y of north){
    const row=cabs.filter(o=>o.y===y).sort((a,b)=>a.x-b.x)
    const backs=cabs.filter(o=>o.y>y&&o.facing==='south').sort((a,b)=>a.y-b.y)
    const other=backs[0].y
    assert.deepEqual(backs.filter(o=>o.y===other).map(o=>o.x).sort((a,b)=>a-b),row.map(o=>o.x))
    for(const [i,b] of row.entries()){
      const a=row[i-1]
      if(!a)continue
      assert.ok(b.x-a.x-(a.w+b.w)/2>=2*32)
      for(const dx of [-16,16]){
        walker(api,{x:(a.x+b.x)/2+dx,y:y-56}).y(other+56)
        lanes++
      }
    }
    assert.ok(other-y-(row[0].h+backs[0].h)/2>=3*32)
    for(const dy of [-32,0,32]){
      walker(api,{x:row[0].x-62,y:(other+y)/2+dy}).x(row.at(-1).x+62)
      lanes++
    }
  }
  assert.equal(lanes,26)
})

test('S10.4/16/17 · sit, stand and return from every rear seat, cross the backroom before reaching the warehouse',()=>{
  const {api,cabs,seats}=model()
  assert.equal(seats.length,6)
  const mini=pitches[2]
  assert.equal(seats.filter(s=>s.x<mini.x).length,3)
  for(const seat of seats){
    assert.ok(cabs.every(c=>seat.y<c.y))
    const r=entry(api).y(850).x(seat.x).y(seat.y+48)
    assert.equal(r.target(),seat)
    r.walk.sit(r.target())
    assert.equal(r.walk.seat(),seat)
    r.y(850).x(-785).y(1710)
    assert.equal(r.walk.seat(),null)
  }
  const r=entry(api).y(1310)
  const regions=[api.room(r.p.x,r.p.y)]
  for(const position of [()=>r.x(0),()=>r.y(210)]){
    position()
    regions.push(api.room(r.p.x,r.p.y))
  }
  assert.deepEqual(regions,['Arcade','Backroom','Warehouse'])
  for(let x=-1420;x<=-110;x+=10){
    const trace=validateTrace({x,y:270,n:0},[{x,y:190,n:1,ms:500}],500,()=>false)
    assert.equal(trace,null)
  }
})

test('S10.5 · three functional gates, foot traffic, bumper rebounds, lofted escapes and two scoring nets',()=>{
  const {api,player,state,visitors,select,writes}=model()
  const pitch=pitches[2],env=atmosphere(api),gates=select('gate')
  assert.equal(gates.length,3)
  assert.equal(select('net').length,2)
  assert.ok(select('rail').length>0)
  for(const gate of gates){
    const axis=gate.h>gate.w?'x':'y',sign=Math.sign(gate[axis]-pitch[axis])
    const inside=distance=>({x:gate.x,y:gate.y,[axis]:gate[axis]-sign*distance})
    const shot=vz=>trajectory({...inside(110),z:0,vz,vx:0,vy:0,[axis==='x'?'vx':'vy']:480*sign},api.objects)
    const passed=f=>(f[axis]-gate[axis])*sign>18
    assert.ok(gate.solid)
    const low=shot(0)
    assert.ok(!low.frames.some(passed))
    assert.ok(low.frames.some(f=>sign*(axis==='x'?f.vx:f.vy)<0))
    assert.ok(shot(325).frames.some(passed))
    Object.assign(player,inside(38))
    assert.equal(near(player,api.objects),gate)
    const m=movement(player,api)
    const step=()=>m.step(.02,{x:0,y:0,[axis]:sign},api.objects)
    for(let i=0;i<14;i++)step()
    assert.ok((player[axis]-gate[axis])*sign<0)
    env.act(gate)
    assert.equal(gate.solid,false)
    assert.ok(shot(0).frames.some(passed))
    for(let i=0;i<18;i++)step()
    assert.ok(passed(player))
    visitors.push(inside(0))
    env.act(gate)
    assert.equal(gate.solid,false)
    visitors.pop()
    env.act(gate)
    assert.ok(gate.solid)
  }
  const rails=select('button').find(o=>o.key==='rails2')
  Object.assign(player,{x:rails.x,y:rails.y+35})
  for(const solid of [false,true]){
    env.act(rails)
    assert.ok([...select('rail'),...gates].every(o=>o.solid===solid))
  }
  for(const dir of [-1,1]){
    Object.assign(player,{x:pitch.x-24*dir,y:pitch.y})
    assert.ok(env.kick())
    const [key,input]=writes.at(-1)
    assert.equal(key,'ball2')
    const accepted=controls(api.read).interaction(key,player,input,null,input.t).value
    const attempt=trajectory(accepted,api.objects)
    assert.ok(attempt.goal>0)
    assert.ok(dir*(attempt.frames[attempt.goal].x-pitch.x)>=pitch.w/2)
    assert.ok(attempt.frames.some(f=>dir*f.vx<0))
    delete state.ball2
  }
})

test('S10.6/7 · aisle, occupied cabinet, seat, pitch and both threshold edges veto closure on client and server',()=>{
  const {api,cabs,seats,state,player,visitors,writes}=model()
  const key='arcade',shutters=api.objects.filter(o=>o.key===key&&o.kind==='shutter')
  const switchAt=api.objects.find(o=>o.key===key&&o.kind==='button')
  const host=controls(api.read),env=atmosphere(api)
  Object.assign(player,{x:switchAt.x,y:switchAt.y+25})
  assert.equal(shutters.length,2)
  assert.equal(near(player,api.objects),switchAt)
  const occupants=[...cabs.map(o=>approach(api,o).p),...seats.map(o=>({x:o.x,y:o.y+48})),
    {x:pitches[2].x,y:pitches[2].y},{x:-785,y:1310}]
  for(const door of shutters){
    const axis=door.w>door.h?'y':'x'
    for(const offset of [-21,-10,0,10,21])occupants.push({x:door.x,y:door.y,[axis]:door[axis]+offset})
  }
  for(const p of occupants){
    const frozen={...p}
    visitors.push(p)
    assert.ok(blocked(switchAt,api.objects,visitors,api.room))
    env.act(switchAt)
    assert.equal(writes.length,0)
    assert.ok(allowedEdit(key,true,0,0,visitors)||host.check(key,true,player,visitors))
    assert.deepEqual(p,frozen)
    visitors.pop()
  }
  function crossing(closed){
    for(const door of shutters){
      assert.equal(door.solid,closed)
      const axis=door.w>door.h?'y':'x'
      const p={x:door.x,y:door.y,[axis]:door[axis]+40,n:0}
      const target={...p,[axis]:door[axis]-40,n:1,ms:500}
      assert.equal(!!validateTrace(p,[target],500,host.blocked),!closed)
      const walk=movement(p,api)
      for(let i=0;i<24;i++)walk.step(.02,{x:0,y:0,[axis]:-1},api.objects)
      assert.equal(p[axis]<door[axis],!closed)
    }
  }
  crossing(false)
  for(const value of [true,false]){
    env.act(switchAt)
    assert.equal(state.arcade,value)
    crossing(value)
  }
  assert.equal(writes.length,2)
})

// Use the real SQLite transactions and WebSocket handler. Only the socket
// boundary and initial positions are fixtures. No room records are preseeded.
function authority(t){
  const db=new DatabaseSync(':memory:')
  t.after(()=>db.close())
  let now=500000
  t.mock.method(Date,'now',()=>now)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  function transactionSync(f){
    db.exec('BEGIN')
    try{const value=f();db.exec('COMMIT');return value}
    catch(error){db.exec('ROLLBACK');throw error}
  }
  const sockets=[]
  const ctx={storage:{sql,transactionSync},getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
  let world=new SuperWorld(ctx)
  function visitor(index,at){
    const id='u-'+index.toString(16).padStart(32,'0')
    let attachment={user:id,player:{id,x:at.x,y:at.y,name:'Visitor '+index},at:now,tokens:35,time:now,n:0,credit:500}
    const packets=[]
    const ws={id,packets,readyState:1,send:raw=>packets.push(JSON.parse(raw)),
      deserializeAttachment:()=>structuredClone(attachment),
      serializeAttachment:a=>{attachment=structuredClone(a)},
      close(){this.readyState=3},
      async post(data,delay=320){
        now+=delay
        await world.webSocketMessage(ws,JSON.stringify(data))
        assert.equal(ws.readyState,1)
        return packets.at(-1)
      },
      pose(game){return ws.post({type:'pose',points:[],game})},
      edit(key,rev,value){return ws.post({type:'edit',key,rev,value})}}
    sockets.push(ws)
    return ws
  }
  return {visitor,get state(){return world.state},restart(){world=new SuperWorld(ctx)}}
}

test('S10.6/7/10/15 · vacancy before a durable rotation, bounded audience, local featured priorities and fallback',async t=>{
  const featured=['pick-d','pick-c','pick-a','pick-b']
  const additions=[...featured.map(pick),pick('popular'),pick('repeat'),pick('quiet'),
    {...pick('foreign'),namespace:'other'},{...pick('unsafe'),launch:'/try/live/../super/'},
    {...pick('hidden'),hidden:true}]
  const {api,cabs,state,refresh}=model(additions,featured)
  const original=structuredClone(api.catalog)
  const geometry=cabs.map(({x,y,facing,slot})=>[x,y,facing,slot])
  const ids=()=>cabs.map(o=>o.game.id)
  assert.deepEqual(ids().slice(0,7),front)
  assert.ok(!ids().includes('popular'))
  const room=authority(t)
  const operator=room.visitor(1,{x:-304,y:1905})
  const observer=room.visitor(2,spawn)
  const player=room.visitor(3,approach(api,cabs[0]).p)
  const peer=room.visitor(4,approach(api,cabs[1]).p)
  for(let i=0;i<15;i++)await player.pose('repeat')
  for(const who of [operator,peer])await who.pose('popular')
  for(const id of ['quiet','hidden','unsafe','foreign'])await observer.pose(id)
  assert.ok((await operator.edit(lineupKey,0,['forged'])).error)
  assert.ok((await operator.edit('arcade',0,true)).error)
  player.close()
  assert.ok((await operator.edit('arcade',0,true)).error)
  peer.close()
  assert.ok((await observer.edit('arcade',0,true)).error)
  assert.ok((await operator.edit('arcade',8,true)).error)
  assert.equal(room.state[lineupKey],undefined)
  assert.equal(room.state.arcade,undefined)
  await operator.edit('arcade',0,true)
  assert.deepEqual(room.state.arcade,{rev:1,value:true})
  const lineup=structuredClone(room.state[lineupKey])
  assert.equal(lineup.rev,1)
  assert.deepEqual(lineup.value,['popular','foreign','hidden','quiet','repeat','unsafe'])
  const sent=observer.packets.filter(m=>m.key===lineupKey)
  assert.equal(sent.length,1)
  assert.deepEqual(sent[0].value,lineup.value)
  state[lineupKey]=sent[0].value
  assert.ok(refresh())
  assert.equal(refresh(),false)
  assert.deepEqual(ids().slice(0,13),[...front,'pick-a','pick-b','pick-c','popular','quiet','repeat'])
  assert.equal(new Set(ids()).size,24)
  for(const id of ['super','forged','pick-d','hidden','unsafe','foreign'])assert.ok(!ids().includes(id))
  assert.deepEqual(api.catalog,original)
  assert.deepEqual(cabs.map(({x,y,facing,slot})=>[x,y,facing,slot]),geometry)
  for(const c of cabs)assert.equal(approach(api,c).target(),c)
  await operator.edit('arcade',1,false)
  assert.deepEqual(room.state.arcade,{rev:2,value:false})
  room.restart()
  assert.deepEqual(room.state[lineupKey],lineup)
  assert.equal(observer.packets.filter(m=>m.key===lineupKey).length,1)
})

test('S10.13/14 · six alternating Rally turns, spectator-only input denied, observed server state and durable totals',async t=>{
  const {api,cabs}=model(),spot=approach(api,cabs.find(c=>c.game.id==='rally')).p
  const room=authority(t)
  const team=[room.visitor(1,spot),room.visitor(2,{x:spot.x+24,y:spot.y})]
  const watch=room.visitor(3,{x:spot.x-24,y:spot.y})
  const totals={a:0,b:0}
  for(let round=0;round<6;round++){
    const player=team[round%2],other=team[1-round%2]
    const seat=round%2?'b':'a',rev=round*2,until=Date.now()+38000
    const claim={...idle(),...totals,round,turn:player.id,side:seat,until}
    assert.ok(!(await player.edit('rally',rev,claim)).error)
    assert.equal(room.state.rally.value.turn,player.id)
    assert.ok((await other.edit('rally',rev+1,{...claim,turn:other.id})).error)
    let simulated=serve(17+Math.floor(round/2))
    while(!over(simulated)){
      const tick=simulated.tick,controls=[]
      while(!over(simulated)&&controls.length<15){
        const target=Math.round(simulated.x)
        controls.push(target)
        simulated=advance(simulated,{target})
      }
      const packet={type:'rally-input',until,tick,controls,share:false,paused:false}
      if(!tick)assert.equal((await watch.post(packet,0)).type,'rally-error')
      await player.post(packet,Math.ceil(controls.length*1000/60))
      if(!tick||over(simulated)){
        await player.post({type:'pose',game:'rally',points:[],view:'[999]'},0)
        const peer=watch.packets.at(-1).player
        assert.equal(peer.id,player.id)
        assert.deepEqual(JSON.parse(peer.view),JSON.parse(snapshot(simulated,false)))
      }
    }
    totals[seat]+=simulated.score
    const release={...claim,turn:'',until:0,round:round+1,side:seat==='a'?'b':'a',[seat]:999999}
    await player.edit('rally',rev+1,release)
    assert.deepEqual(room.state.rally.value,{...release,...totals})
    assert.deepEqual(watch.packets.at(-1).value,room.state.rally.value)
    room.restart()
    assert.deepEqual(room.state.rally.value,{...release,...totals})
  }
  assert.ok(totals.a>0&&totals.b>0)
  assert.equal(room.state.rallyScores.value.length,0)
})
