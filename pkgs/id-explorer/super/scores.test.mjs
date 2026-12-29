import test from 'node:test'
import assert from 'node:assert/strict'
import {advance,applyBatch,finishTurn,idle,openScores,over,serve,startTurn,streamTurn} from './scores.mjs'
import {SuperWorld} from './world.mjs'

const actor='u-'+'b'.repeat(32),player={id:actor,name:'Blue'}
const room={...idle(),turn:actor,until:39000}
const batch={until:room.until,tick:0,paused:false,share:true,controls:Array(15).fill(-2)}
function court(play,share=true) {
  let state=serve(17)
  const stream=streamTurn({rallyInput:data=>{play(data,state);return true}},room,share)
  while(!over(state)) {
    const input={target:Math.round(state.x)}
    state=advance(state,input)
    stream.frame(input)
  }
  stream.flush()
  assert.ok(state.score>0)
  return state
}

test('Authority oracle • signed turn must end naturally, hold the lease and share every batch',()=>{
  for(const sharing of [false,true]) {
    let turn=startTurn(room,1000)
    const received=[]
    const state=court((packet,s)=>{
      const now=1000+Math.round(s.tick*1000/60)
      turn=applyBatch(turn,room,actor,packet,now)
      assert.deepEqual(turn.state,s)
      received.push(packet)
    },sharing)
    assert.ok(received.length>=10&&received.length<=96)
    const result=finishTurn(turn,room,player,actor,turn.last)
    assert.equal(result.value.a,state.score)
    assert.equal(result.value.b,0)
    assert.equal(result.value.side,'b')
    assert.equal(result.best?.points,sharing?state.score:undefined)
    assert.equal(finishTurn(turn,room,player,null,turn.last).best,null)
    assert.equal(finishTurn(turn,room,player,actor,turn.last+1251).best,null)
    assert.equal(finishTurn(turn,room,player,actor,room.until).value.a,0)
    assert.equal(finishTurn(null,room,player,actor,turn.last).value.a,0)
  }
})

test('Rally authority keeps the same score across 50–600 ms of fixed packet delay',()=>{
  const start=1000
  const batches=[]
  const expected=court((packet,state)=>batches.push({packet,state,arrival:start+Math.round(state.tick*1000/60)}))
  assert.ok(batches.length>10)
  for(const delay of [50,150,300,600]) {
    let turn=startTurn(room,start)
    for(const {packet,state,arrival} of batches) {
      const at=arrival+delay
      turn=applyBatch(turn,room,actor,packet,at)
      assert.ok(turn,`accepted packet at ${delay} ms delay and tick ${packet.tick}`)
      assert.equal(turn.last,at)
      assert.deepEqual(turn.state,state)
      assert.equal(turn.eligible,true)
    }
    const settled=finishTurn(turn,room,player,actor,turn.last)
    assert.equal(settled.best?.points,expected.score)
    assert.equal(settled.value.a,expected.score)
    assert.equal(settled.value.round,1)
  }
})

test('Stream oracle • stale, malformed, spectator, duplicate, premature and expired batches fail closed',()=>{
  const s=startTurn(room,1000)
  const apply=(m,at=1250,id=actor)=>applyBatch(s,room,id,m,at)
  for(const changes of [{tick:1},{controls:[1.5]},{controls:[481]},{controls:[-4]},
    {controls:Array(16).fill(0)},{controls:[]},{controls:null},{share:1},{until:40000}])
    assert.equal(apply({...batch,...changes}),null)
  assert.equal(apply(batch,1250,'spectator'),null)
  assert.equal(apply(batch,room.until),null)
  const next=apply(batch,1000)
  assert.equal(applyBatch(next,room,actor,batch,1250),null)
  assert.equal(applyBatch(next,room,actor,{...batch,tick:15},1001),null)
  assert.equal(apply(batch,2300).eligible,false)
  const paused=apply({...batch,controls:[],paused:true})
  const resumed=applyBatch(paused,room,actor,batch,1500)
  assert.equal(resumed.state.tick,15)
  assert.equal(resumed.eligible,false)
  assert.equal(finishTurn(resumed,room,player,actor,1500).best,null)
  assert.equal(s.state.tick,0)
})

async function database(t) {
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires built-in node:sqlite');return}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  return {exec:(q,...args)=>db.prepare(q).all(...args)}
}
test('Ranking oracle • one personal best per actor, deterministic ties, bounded rows after restart',async t=>{
  const sql=await database(t)
  if(!sql)return
  const scores=openScores(sql)
  for(let i=1;i<=25;i++){
    scores.credit({actor:'u-'+String(i).padStart(32,'0'),name:'Player '+i,points:i,at:i})
  }
  scores.credit({actor,name:'Blue',points:25,at:27})
  scores.credit({actor,name:'Changed',points:3,at:28})
  const rows=openScores(sql).read()
  assert.equal(rows.length,10)
  assert.deepEqual(rows.map(r=>r.points),[25,25,24,23,22,21,20,19,18,17])
  assert.equal(scores.has(actor),true)
  assert.equal(scores.has('u-'+'0'.repeat(26)+'bbbbbb'),false)
  assert.equal(rows[0].name,'Player 25')
  assert.equal(rows[1].name,'Blue')
  assert.equal(rows[1].tag,'bbbbbb')
  assert.equal(rows[1].actor,undefined)
  assert.deepEqual(Object.keys(rows[0]).sort(),['at','name','points','tag'])
  assert.equal(sql.exec('SELECT count(*) AS n FROM rally_best_v1')[0].n,10)
})

test('Worker oracle • the real edit path replaces forged points and commits one persistent best across hibernation',async t=>{
  const sql=await database(t)
  if(!sql)return
  let clock=1000, saved={user:actor,at:clock,tokens:35}
  t.mock.method(Date,'now',()=>clock)
  const packets=[]
  const ws={readyState:1,send:s=>packets.push(JSON.parse(s)),close:()=>{ws.readyState=3},
    serializeAttachment:a=>{saved=structuredClone(a)},deserializeAttachment:()=>structuredClone(saved)}
  const ctx={storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>[ws]}
  let world=new SuperWorld(ctx)
  const post=packet=>world.webSocketMessage(ws,JSON.stringify(packet))
  await post({type:'hi',key:'a'.repeat(36),name:player.name})
  await post({type:'edit',key:'rally',rev:0,value:room})
  const batches=[]
  const state=court((data,s)=>batches.push({data,at:1000+Math.round(s.tick*1000/60)}))
  for(const {data,at} of batches) {
    clock=at
    await post({type:'rally-input',...data})
    if(data.tick===45)world=new SuperWorld(ctx)
  }
  const release={type:'edit',key:'rally',rev:1,value:{a:999999,b:0,turn:'',side:'b',until:0,round:1}}
  await post(release)
  assert.equal(ws.readyState,1)
  assert.equal(packets.at(-1).value.a,state.score)
  await post(release)
  assert.ok(packets.at(-1).error)
  await post({type:'edit',key:'rallyScores',rev:2,value:[{name:'fake',points:999999}]})
  assert.ok(packets.at(-1).error)
  const replay=new SuperWorld(ctx)
  assert.equal(replay.state.rally.value.a,state.score)
  assert.deepEqual(replay.state.rallyScores.value.map(r=>r.points),[state.score])
  assert.equal(sql.exec("SELECT count(*) AS n FROM events WHERE kind='rally-input'")[0].n,batches.length)
  world=replay
  await post({type:'pose',points:[],emote:'trophy'})
  assert.equal(saved.player.emote,'trophy')
  await post({type:'withdraw-score',actor:'other'})
  assert.deepEqual(new SuperWorld(ctx).state.rallyScores.value,[])
  await post({type:'pose',points:[],emote:'trophy'})
  assert.equal(saved.player.emote,'')
})
