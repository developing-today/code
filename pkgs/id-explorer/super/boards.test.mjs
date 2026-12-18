import assert from 'node:assert/strict'
import test from 'node:test'
import {record,personal,signedStandings} from './boards.mjs'
import {createRun} from './sdk.mjs'
import {rallyGame,over} from './rally.mjs'

function device(){
  const values=new Map()
  return {local:(k,d)=>structuredClone(values.get(k)??d),save:(k,v)=>values.set(k,structuredClone(v))}
}
const game={id:'counter',build:'a',version:1,ranked:true,tickHz:60,
  init:seed=>({score:seed,n:0}),step:s=>({...s,n:s.n+1}),finished:s=>s.n===2,score:s=>s.score}
function run(seed=3,{mode='easy',offline=false,assist=false,adjust=false,early=false}={}){
  const r=createRun(game,{id:'run-'+seed,clock:()=>500,seed,settings:{mode},online:()=>!offline})
  if(adjust)r.restart(seed)
  r.tick()
  if(assist){r.pause();r.nextTick()}
  else if(!early)r.tick()
  r.end()
  return r.export()
}
test('Projection oracle • consent, no pool, replay integrity, completed rounds, profile isolation and no cached rank',()=>{
  const api=device(), other=device()
  const valid=run()
  assert.equal(record(api,game,valid).ok,false)
  api.save('records.enabled.v1',true)
  assert.equal(record(api,{...game,id:'pool'},valid).ok,false)
  assert.equal(record(api,game,run(3,{early:true})).ok,false)
  const fake=run()
  fake.frames.at(-1).state.score=999
  assert.equal(record(api,game,fake).ok,false)
  assert.deepEqual(personal(api),[])
  assert.equal(record(api,game,valid).trust,'personal')
  assert.equal(record(api,game,valid).duplicate,true)
  assert.deepEqual(personal(other),[])
  const row=personal(api)[0][0]
  api.save('records.personal.v1',[{...row,trust:'official',rank:1,eligible:true}])
  assert.deepEqual(personal(api),[[row]])
})
test('Top ten oracle • scores descend and mode, offline, assisted and adjusted attempts stay separate',()=>{
  const api=device()
  api.save('records.enabled.v1',true)
  for(let i=0;i<100;i++)record(api,game,run(i))
  assert.deepEqual(personal(api)[0].map(r=>r.score),[99,98,97,96,95,94,93,92,91,90])
  for(const spec of [{mode:'hard'},{offline:true},{assist:true},{adjust:true}])
    assert.equal(record(api,game,run(2,spec)).ok,true)
  const groups=personal(api)
  assert.equal(groups.length,5)
  assert.equal(groups[0][0].adjusted,true)
  assert.equal(groups[1][0].assisted,true)
  assert.equal(groups[2][0].offline,true)
  assert.equal(groups[3][0].mode,'hard')
})
test('Persistence oracle • a storage quota failure cannot produce a success notification',()=>{
  const api=device()
  api.save('records.enabled.v1',true)
  api.save=()=>{}
  const result=record(api,game,run(11))
  assert.equal(result.ok,false)
  assert.match(result.reason,/storage/)
  assert.deepEqual(personal(api),[])
})
test('Rally oracle • replay score and simulation time match a completed practice game',()=>{
  const api=device()
  api.save('records.enabled.v1',true)
  const r=createRun(rallyGame,{id:'rally-test',clock:()=>50,seed:12,settings:{mode:'practice',hz:60,duration:1440}})
  while(!over(r.state))r.tick()
  r.end()
  assert.equal(record(api,rallyGame,r.export()).ok,true)
  const best=personal(api)[0][0]
  assert.equal(best.score,r.state.score)
  assert.equal(best.ticks,r.state.tick)
  assert.equal(best.offline,true)
  assert.equal(best.hz,60)
})
test('Signature oracle • only a fresh issuer-bound page is admissible and ties share a place',async()=>{
  const pair=await crypto.subtle.generateKey('Ed25519',false,['sign','verify'])
  const board={game:'counter',build:'a',mode:'easy',season:'winter'}
  const source={...board,key:pair.publicKey}
  const rows=[{id:'a',name:'One',score:21},{id:'b',name:'Two',score:21},{id:'c',name:'Three',score:17}]
  async function sign(changes={}) {
    const body=JSON.stringify({...board,issued:1000,expires:2000,rows,...changes})
    const signature=await crypto.subtle.sign('Ed25519',pair.privateKey,new TextEncoder().encode('super-board/v1\n'+body))
    return {body,signature:new Uint8Array(signature)}
  }
  const envelope=await sign()
  const verified=await signedStandings(source,envelope,1500)
  assert.deepEqual(verified.rows.map(r=>r.place),[1,1,3])
  await assert.rejects(signedStandings(source,{...envelope,body:envelope.body.replace('21','88')},1500))
  await assert.rejects(signedStandings(source,envelope,2000))
  await assert.rejects(signedStandings(source,envelope,999))
  for(const changes of [{season:'summer'},{build:'b'},{mode:'hard'},{rows:rows.toReversed()},
    {rows:[rows[0],rows[0]]},{expires:302000}])
    await assert.rejects(signedStandings(source,await sign(changes),1500))
})
