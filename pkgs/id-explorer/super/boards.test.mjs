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

test('Pool exclusion oracle • normalized aliases vetoed, pool-chemistry allowed, personal storage drops tainted aliases',()=>{
  const api=device()
  api.save('records.enabled.v1',true)
  const valid=run(7)
  const excluded=[
    'pool','super-backroom-pool','backroom-pool','super-pool','pool-table','super-backroom-pool-table',
    '  Super-Backroom-Pool  ','BACKROOM_POOL','super/backroom/pool','\uff50\uff4f\uff4f\uff4c',
    'pool\u200b','\u202esuper-backroom-pool\u202c','%70%6f%6f%6c','%2570%256f%256f%256c',
    '  _pool / table_  ',
    '  _super - backroom - pool_  ',
    'pool\u200btable',
    'super\u200bbackroom\u200bpool',
  ]
  for(const id of excluded){
    const res=record(api,{...game,id},valid)
    assert.equal(res.ok,false,`expected ${JSON.stringify(id)} rejected`)
    assert.equal(res.disabled,true)
    assert.equal(res.reason,'pool_has_no_score')
  }
  const runFor=(g,seed,opts={})=>{
    const r=createRun(g,{id:'run-'+g.id+'-'+seed,clock:()=>500,seed,settings:{mode:opts.mode??'easy'},online:()=>!opts.offline})
    r.tick();r.tick();r.end()
    return r.export()
  }
  const chemGame={...game,id:'pool-chemistry'}
  const chem=runFor(chemGame,9)
  assert.equal(record(api,chemGame,chem).ok,true)
  const tainted=personal(api)[0][0]
  api.save('records.personal.v1',[
    {...tainted,game:'pool'},
    {...tainted,game:'super-backroom-pool'},
    {...tainted,game:'backroom-pool'},
    tainted,
  ])
  assert.deepEqual(personal(api).flat().map(r=>r.game),['pool-chemistry'])
})

test('Signed standings hardening oracle • rejects Pool aliases, UTF-8 >64KB, proto keys and invalid trust/avatarP2/nextTickAssisted',async()=>{
  const pair=await crypto.subtle.generateKey('Ed25519',false,['sign','verify'])
  async function signRaw(body){
    const sig=await crypto.subtle.sign('Ed25519',pair.privateKey,new TextEncoder().encode('super-board/v1\n'+body))
    return {body,signature:new Uint8Array(sig)}
  }
  const base={game:'pool-chemistry',build:'a',mode:'easy',season:'winter'}
  const src={...base,key:pair.publicKey}
  const goodRow={id:'a',name:'Chem',score:42,avatarP2:'p2:00000000',trust:'verified',nextTickAssisted:false}
  const okBody=JSON.stringify({...base,issued:1000,expires:2000,rows:[goodRow]})
  const verified=await signedStandings(src,await signRaw(okBody),1500)
  assert.equal(verified.game,'pool-chemistry')
  assert.equal(verified.rows[0].avatarP2,'p2:00000000')
  assert.equal(verified.rows[0].trust,'verified')
  assert.equal(verified.rows[0].nextTickAssisted,false)
  for(const badGame of ['pool','super-backroom-pool','SUPER_BACKROOM_POOL','\uff50\uff4f\uff4f\uff4c']){
    const b=JSON.stringify({...base,game:badGame,issued:1000,expires:2000,rows:[]})
    await assert.rejects(signedStandings({...base,game:badGame,key:pair.publicKey},await signRaw(b),1500))
  }
  const multiByte=JSON.stringify({...base,issued:1000,expires:2000,rows:[],pad:'\u{1F600}'.repeat(17000)})
  assert.ok(multiByte.length<65536)
  assert.ok(new TextEncoder().encode(multiByte).byteLength>65536)
  await assert.rejects(signedStandings(src,await signRaw(multiByte),1500))
  const protoBody='{"game":"pool-chemistry","build":"a","mode":"easy","season":"winter","issued":1000,"expires":2000,"rows":[],"__proto__":{"evil":true}}'
  await assert.rejects(signedStandings(src,await signRaw(protoBody),1500))
  for(const bad of [
    {avatarP2:'p2:zzzzzzzz'},
    {avatarP2:'p2:0000000g'},
    {avatarP2:'fox'},
    {trust:'official'},
    {trust:'personal'},
    {nextTickAssisted:'false'},
  ]){
    const b=JSON.stringify({...base,issued:1000,expires:2000,rows:[{...goodRow,...bad}]})
    await assert.rejects(signedStandings(src,await signRaw(b),1500))
  }
})

test('Boards UI oracle • Pool hides save & boardSource, non-pool labels Self-reported/Offline *, and guards mismatched boardSource',async()=>{
  const {boards}=await import('./boards.mjs')
  function makeEl(tag){
    const el={
      tagName:tag.toUpperCase(),children:[],textContent:'',hidden:false,className:'',style:{},dataset:{},
      attributes:{},open:false,onclick:null,
      append(...nodes){this.children.push(...nodes)},
      replaceChildren(...nodes){this.children=[...nodes]},
      setAttribute(k,v){this.attributes[k]=v},
    }
    return el
  }
  const prevDoc=globalThis.document
  globalThis.document={createElement:makeEl}
  try {
    const collect=el=>[el,...el.children.flatMap(collect)]
    let loaded=0
    const makeApi=source=>{
      const api=device()
      api.save('records.enabled.v1',true)
      const root=makeEl('div')
      api.panel=()=>root
      api.onClose=()=>{}
      api.boardSource=source
      return {api,root}
    }
    const poolSrc={game:'super-backroom-pool',build:'a',mode:'easy',season:'s1',load:async()=>{loaded++;return {}}}
    const poolEnv=makeApi(poolSrc)
    boards(poolEnv.api,{...game,id:'super-backroom-pool'},run(5))
    const poolNodes=collect(poolEnv.root)
    assert.ok(poolNodes.some(n=>n.textContent==='Pool has no score or leaderboard.'))
    assert.equal(poolNodes.find(n=>n.textContent==='Add last round').hidden,true)
    assert.equal(poolNodes.some(n=>n.textContent==='View official scores'),false)
    assert.equal(loaded,0)

    const mismatchEnv=makeApi({game:'other',build:'a',mode:'easy',season:'s1',load:async()=>{loaded++;return {}}})
    boards(mismatchEnv.api,{...game,id:'pool-chemistry'},run(5))
    assert.equal(collect(mismatchEnv.root).some(n=>n.textContent==='View official scores'),false)

    const chemGame={...game,id:'pool-chemistry'}
    const runFor=(g,seed,offline)=>{
      const r=createRun(g,{id:'ui-'+seed,clock:()=>500,seed,settings:{mode:'easy'},online:()=>!offline})
      r.tick();r.tick();r.end()
      return r.export()
    }
    const normalEnv=makeApi(null)
    record(normalEnv.api,chemGame,runFor(chemGame,4,false))
    record(normalEnv.api,chemGame,runFor(chemGame,6,true))
    boards(normalEnv.api,chemGame,runFor(chemGame,8,false))
    const smallTexts=collect(normalEnv.root).filter(n=>n.tagName==='SMALL').map(n=>n.textContent)
    assert.ok(smallTexts.some(t=>t.includes('Self-reported')&&!t.includes('Online')))
    assert.ok(smallTexts.some(t=>t.includes('Offline *')))
  } finally {
    globalThis.document=prevDoc
  }
})

