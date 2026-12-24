import assert from 'node:assert/strict'
import test from 'node:test'
import {record,personal,resultArchive,signedStandings,isPoolGame,createBoardSource,resolveBoardSource} from './boards.mjs'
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
  api.save('records.enabled.v1',false)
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
    'pool','super-backroom-pool','backroom-pool','super-pool','pool-table','backroom-pool-table','super-pool-table','super-backroom-pool-table',
    '  Super-Backroom-Pool  ','BACKROOM_POOL','super/backroom/pool','pool.table','super\\backroom\\pool','\uff50\uff4f\uff4f\uff4c',
    'pool\u200b','\u202esuper-backroom-pool\u202c','%70%6f%6f%6c','%2570%256f%256f%256c','%252570%25256f%25256f%25256c',
    'po\u0301ol','p\u034fool','p\u3164ool','p\uffa0ool','\u00adpool',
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
    {...tainted,game:'backroom-pool-table'},
    {...tainted,game:'super-pool-table'},
    {...tainted,game:'constructor'},
    {...tainted,game:'__proto__'},
    {...tainted,game:'prototype'},
    tainted,
  ])
  assert.deepEqual(personal(api).flat().map(r=>r.game),['pool-chemistry'])
})

test('Signed standings hardening oracle • rejects Pool aliases, UTF-8 >64KB, deep/proto keys, BiDi names, -0 and invalid trust/avatarP2/nextTickAssisted',async()=>{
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
  for(const badGame of ['pool','super-backroom-pool','backroom-pool-table','super-pool-table','SUPER_BACKROOM_POOL','\uff50\uff4f\uff4f\uff4c','constructor']){
    const b=JSON.stringify({...base,game:badGame,issued:1000,expires:2000,rows:[]})
    await assert.rejects(signedStandings({...base,game:badGame,key:pair.publicKey},await signRaw(b),1500))
  }
  const multiByte=JSON.stringify({...base,issued:1000,expires:2000,rows:[],pad:'\u{1F600}'.repeat(17000)})
  assert.ok(multiByte.length<65536)
  assert.ok(new TextEncoder().encode(multiByte).byteLength>65536)
  await assert.rejects(signedStandings(src,await signRaw(multiByte),1500))
  const protoBody='{"game":"pool-chemistry","build":"a","mode":"easy","season":"winter","issued":1000,"expires":2000,"rows":[],"__proto__":{"evil":true}}'
  await assert.rejects(signedStandings(src,await signRaw(protoBody),1500))
  // Depth > 32 fails closed (even without a proto key; and with a proto key at depth 34).
  const deepProtoBody='{"game":"pool-chemistry","build":"a","mode":"easy","season":"winter","issued":1000,"expires":2000,"rows":[],"pad":'+
    '{"a":'.repeat(34)+'{"__proto__":{"evil":true}}'+'}'.repeat(34)+'}'
  await assert.rejects(signedStandings(src,await signRaw(deepProtoBody),1500))
  // Raw -0 score must be rejected.
  const negZeroBody='{"game":"pool-chemistry","build":"a","mode":"easy","season":"winter","issued":1000,"expires":2000,"rows":[{"id":"a","name":"NegZero","score":-0}]}'
  await assert.rejects(signedStandings(src,await signRaw(negZeroBody),1500))
  for(const bad of [
    {avatarP2:'p2:zzzzzzzz'},
    {avatarP2:'p2:0000000g'},
    {avatarP2:'fox'},
    {trust:'official'},
    {trust:'personal'},
    {nextTickAssisted:'false'},
    {trust:'verified',nextTickAssisted:true},
    {trust:'audited',nextTickAssisted:true},
    {name:'\u200b'},
    {name:'a\u200b'},
    {name:'\u200fspoof'},
    {name:'\u061cspoof'},
    {name:'\ufeffAlice'},
    {name:'line\u2028break'},
    {name:'p\u3164layer'},
    {name:'p\uffa0layer'},
    {name:'ok\u00adb'},
    {name:'a\u115fb'},
    {name:'\u1160'},
    {name:'a\u034fb'},
    {name:'\u2800'},
    {name:'a\u17b4b'},
    {name:'\u17b5'},
  ]){
    const b=JSON.stringify({...base,issued:1000,expires:2000,rows:[{...goodRow,...bad}]})
    await assert.rejects(signedStandings(src,await signRaw(b),1500),`expected rejection for ${JSON.stringify(bad)}`)
  }
  // Real 6x and 8x full-hex percent-encoding of "pool" (RFC 3986 leaves ASCII letters unencoded).
  const enc6='%252525252570%25252525256f%25252525256f%25252525256c'
  const enc8='%2525252525252570%252525252525256f%252525252525256f%252525252525256c'
  assert.equal(isPoolGame(enc6),true)
  assert.equal(isPoolGame(enc8),true)
  assert.equal(isPoolGame('p\u2800ool'),true)
})

test('Boards UI oracle • Pool hides save & boardSource (incl. M23 non-pool game + pool source), labels Self-reported/Offline *, and renders View official scores DOM',async()=>{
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
  const closers=[]
  try {
    const collect=el=>[el,...el.children.flatMap(collect)]
    let loaded=0
    const makeApi=source=>{
      const api=device()
      api.save('records.enabled.v1',true)
      const root=makeEl('div')
      api.panel=()=>root
      api.onClose=fn=>closers.push(fn)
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

    // M23 kill: non-pool game (and omitted game) paired with Pool api.boardSource MUST NOT render or load.
    const m23Env=makeApi(poolSrc)
    boards(m23Env.api,{...game,id:'pool-chemistry'},run(5))
    assert.equal(collect(m23Env.root).some(n=>n.textContent==='View official scores'),false)
    assert.equal(loaded,0)
    const m23UndefEnv=makeApi(poolSrc)
    boards(m23UndefEnv.api,undefined,undefined)
    assert.equal(collect(m23UndefEnv.root).some(n=>n.textContent==='View official scores'),false)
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

    // Click 'View official scores' with valid signed payload and verify DOM rendering (textContent + dataset.avatarP2).
    const pair=await crypto.subtle.generateKey('Ed25519',false,['sign','verify'])
    const now=Date.now()
    const bodyObj={
      game:'pool-chemistry',build:'a',mode:'easy',season:'winter',
      issued:now-1000,expires:now+60000,
      rows:[
        {id:'u1',name:'<img src=x onerror=1>',score:77,avatarP2:'p2:00000000',trust:'offline',nextTickAssisted:true},
        {id:'u2',name:'Clean',score:50,avatarP2:'p2:01234567',trust:'verified',nextTickAssisted:false},
      ],
    }
    const body=JSON.stringify(bodyObj)
    const sig=new Uint8Array(await crypto.subtle.sign('Ed25519',pair.privateKey,new TextEncoder().encode('super-board/v1\n'+body)))
    let officialLoaded=0
    const officialEnv=makeApi({
      game:'pool-chemistry',build:'a',mode:'easy',season:'winter',key:pair.publicKey,
      load:async()=>{officialLoaded++;return {body,signature:sig}},
    })
    boards(officialEnv.api,chemGame,runFor(chemGame,10,false))
    const btn=collect(officialEnv.root).find(n=>n.textContent==='View official scores')
    assert.ok(btn)
    await btn.onclick()
    assert.equal(officialLoaded,1)
    const pNodes=collect(officialEnv.root).filter(n=>n.tagName==='P')
    const offLine=pNodes.find(n=>n.textContent.includes('offline *'))
    const verLine=pNodes.find(n=>n.textContent.includes('verified'))
    assert.ok(offLine)
    assert.equal(offLine.textContent,'1. <img src=x onerror=1> · 77 · offline * · step-assisted')
    assert.equal(offLine.dataset.avatarP2,'p2:00000000')
    assert.ok(verLine)
    assert.equal(verLine.textContent,'2. Clean · 50 · verified')
    assert.equal(verLine.dataset.avatarP2,'p2:01234567')
  } finally {
    for(const close of closers)close()
    globalThis.document=prevDoc
  }
})

const toBase64=bytes=>Buffer.from(bytes).toString('base64')
const toBase64Url=bytes=>Buffer.from(bytes).toString('base64').replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'')

test('createBoardSource oracle • rejects Pool, bad keys/metadata, non-same-origin/non-HTTPS URLs, unsigned feeds, non-canonical sigs and oversized streams',async()=>{
  const pair=await crypto.subtle.generateKey('Ed25519',false,['sign','verify'])
  const ecPair=await crypto.subtle.generateKey({name:'ECDSA',namedCurve:'P-256'},false,['sign','verify'])
  const origin='https://id.example'
  const base={game:'rally',build:'v1',mode:'standard',season:'2026-w1',key:pair.publicKey,url:'/try/boards/rally'}
  const noopFetch=async()=>{throw Error('should not fetch')}

  for(const poolId of ['pool','super-backroom-pool','pool\u200btable','%70%6f%6f%6c']){
    assert.throws(()=>createBoardSource({...base,game:poolId},{origin,fetchImpl:noopFetch}))
  }
  for(const badCfg of [
    null,
    [],
    {...base,game:''},
    {...base,game:'constructor'},
    {...base,build:''},
    {...base,mode:''},
    {...base,season:''},
    {...base,key:null},
    {...base,key:pair.privateKey},
    {...base,key:ecPair.publicKey},
    {...base,key:{type:'public',algorithm:{name:'Ed25519'},usages:['verify']}},
    {...base,url:'https://evil.example/try/boards/rally'},
    {...base,url:'//evil.example/try/boards/rally'},
    {...base,url:'http://id.example/try/boards/rally'},
    {...base,url:'https://user:pass@id.example/try/boards/rally'},
    {...base,url:'https://id.example/try/boards/rally#frag'},
    {...base,url:'/\\evil.example/rally'},
    {...base,url:' /try/boards/rally'},
    {...base,url:'javascript:alert(1)'},
  ]){
    assert.throws(()=>createBoardSource(badCfg,{origin,fetchImpl:noopFetch}),`expected config rejection: ${String(badCfg?.url??badCfg?.game??badCfg)}`)
  }
  // Missing or non-HTTPS origin fails closed.
  assert.throws(()=>createBoardSource(base,{origin:undefined,fetchImpl:noopFetch}))
  assert.throws(()=>createBoardSource(base,{origin:'http://localhost:8787',fetchImpl:noopFetch}))

  const body='{"game":"rally","build":"v1","mode":"standard","season":"2026-w1","issued":1000,"expires":2000,"rows":[]}'
  const sig=new Uint8Array(await crypto.subtle.sign('Ed25519',pair.privateKey,new TextEncoder().encode('super-board/v1\n'+body)))
  const sigB64=toBase64(sig)

  // Unsigned Launchpad /try/league/api JSON response is rejected.
  const unsignedSrc=createBoardSource(base,{
    origin,
    fetchImpl:async()=>new Response(JSON.stringify({format:'id.leaderboard/v1',scope:'rally',rows:[{score:99}]}),{
      status:200,
      headers:{'content-type':'application/json'},
    }),
  })
  await assert.rejects(unsignedSrc.load())

  // Envelope smuggling extra fields (key/url) is rejected.
  const smuggleSrc=createBoardSource(base,{
    origin,
    fetchImpl:async()=>new Response(JSON.stringify({body,signature:sigB64,key:'evil',url:'https://evil.example'}),{
      status:200,
      headers:{'content-type':'application/json'},
    }),
  })
  await assert.rejects(smuggleSrc.load())

  // Non-canonical base64 signature (non-zero trailing padding bit) is rejected.
  const lastZeroBytes=new Uint8Array(sig)
  lastZeroBytes[63]=0
  const canon=toBase64(lastZeroBytes)
  const badPad=canon.slice(0,85)+'B=='
  assert.notEqual(badPad,canon)
  const nonCanonSrc=createBoardSource(base,{
    origin,
    fetchImpl:async()=>new Response(body,{
      status:200,
      headers:{'content-type':'application/json','x-board-signature':badPad},
    }),
  })
  await assert.rejects(nonCanonSrc.load())

  // Redirected / wrong-URL / non-200 / wrong content-type responses are rejected.
  const redirSrc=createBoardSource(base,{
    origin,
    fetchImpl:async()=>({
      status:200,
      redirected:true,
      url:'https://id.example/try/boards/rally',
      headers:new Headers({'content-type':'application/json','x-board-signature':sigB64}),
      body:null,
    }),
  })
  await assert.rejects(redirSrc.load())

  const wrongUrlSrc=createBoardSource(base,{
    origin,
    fetchImpl:async()=>({
      status:200,
      redirected:false,
      url:'https://evil.example/try/boards/rally',
      headers:new Headers({'content-type':'application/json','x-board-signature':sigB64}),
      body:null,
    }),
  })
  await assert.rejects(wrongUrlSrc.load())

  const htmlSrc=createBoardSource(base,{
    origin,
    fetchImpl:async()=>new Response('<html></html>',{status:200,headers:{'content-type':'text/html'}}),
  })
  await assert.rejects(htmlSrc.load())

  // Oversized Content-Length cancels stream without buffering.
  let cancelledLen=false
  const bigLenSrc=createBoardSource(base,{
    origin,
    fetchImpl:async()=>({
      status:200,
      redirected:false,
      url:'https://id.example/try/boards/rally',
      headers:new Headers({'content-type':'application/json','x-board-signature':sigB64,'content-length':'65537'}),
      body:{cancel:async()=>{cancelledLen=true},getReader:()=>{throw Error('must not read')}},
    }),
  })
  await assert.rejects(bigLenSrc.load())
  assert.equal(cancelledLen,true)

  // Lying Content-Length with chunked stream > 65536 cancels reader mid-stream before buffering all chunks.
  let pulled=0
  let cancelledStream=false
  const streamSrc=createBoardSource(base,{
    origin,
    fetchImpl:async()=>({
      status:200,
      redirected:false,
      url:'https://id.example/try/boards/rally',
      headers:new Headers({'content-type':'application/json','x-board-signature':sigB64,'content-length':'10'}),
      body:new ReadableStream({
        pull(controller){
          pulled++
          controller.enqueue(new Uint8Array(32768))
        },
        cancel(){cancelledStream=true},
      },{highWaterMark:0}),
    }),
  })
  await assert.rejects(streamSrc.load())
  assert.equal(cancelledStream,true)
  assert.equal(pulled,3,`expected stream abort on 3rd chunk, pulled=${pulled}`)

  // Oversized JSON envelope (> 81920 bytes) rejected.
  const bigEnvSrc=createBoardSource(base,{
    origin,
    fetchImpl:async()=>new Response(JSON.stringify({body:'a'.repeat(90000),signature:sigB64}),{
      status:200,
      headers:{'content-type':'application/json'},
    }),
  })
  await assert.rejects(bigEnvSrc.load())
})

test('createBoardSource oracle • enforces safe fetch options, passes AbortSignal, supports header and envelope formats, and integrates with signedStandings',async()=>{
  const pair=await crypto.subtle.generateKey('Ed25519',false,['sign','verify'])
  const origin='https://id.example'
  const board={game:'rally',build:'v1',mode:'standard',season:'2026-w1'}
  const now=Date.now()
  const body=JSON.stringify({...board,issued:now-1000,expires:now+60000,rows:[{id:'p1',name:'Ada',score:120},{id:'p2',name:'Bo',score:120},{id:'p3',name:'Cy',score:80}]})
  const sig=new Uint8Array(await crypto.subtle.sign('Ed25519',pair.privateKey,new TextEncoder().encode('super-board/v1\n'+body)))
  const ctrl=new AbortController()
  const seen=[]

  // 1. Relative URL + X-Board-Signature (unpadded base64url).
  const headerSrc=createBoardSource({...board,key:pair.publicKey,url:'/try/boards/rally'},{
    origin,
    fetchImpl:async(url,init)=>{
      seen.push({url,init})
      return new Response(body,{
        status:200,
        headers:{'content-type':'application/json','x-board-signature':toBase64Url(sig)},
      })
    },
  })
  assert.equal(Object.isFrozen(headerSrc),true)
  assert.equal(headerSrc.url,'https://id.example/try/boards/rally')
  const env1=await headerSrc.load(ctrl.signal)
  assert.equal(seen[0].url,'https://id.example/try/boards/rally')
  assert.equal(seen[0].init.method,'GET')
  assert.equal(seen[0].init.credentials,'omit')
  assert.equal(seen[0].init.cache,'no-store')
  assert.equal(seen[0].init.redirect,'error')
  assert.equal(seen[0].init.referrerPolicy,'no-referrer')
  assert.equal(seen[0].init.signal,ctrl.signal)
  const verified1=await signedStandings(headerSrc,env1,now)
  assert.deepEqual(verified1.rows.map(r=>r.place),[1,1,3])

  // 2. Same-origin HTTPS URL + JSON envelope { body, signature } (standard base64).
  const envelopeSrc=createBoardSource({...board,key:pair.publicKey,url:'https://id.example/try/boards/rally.json'},{
    origin,
    fetchImpl:async()=>new Response(JSON.stringify({body,signature:toBase64(sig)}),{
      status:200,
      headers:{'content-type':'application/json; charset=utf-8'},
    }),
  })
  const verified2=await signedStandings(envelopeSrc,await envelopeSrc.load(ctrl.signal),now)
  assert.deepEqual(verified2.rows.map(r=>r.name),['Ada','Bo','Cy'])
})

test('resolveBoardSource oracle • fails closed when unconfigured/Pool/mismatched/proto, returns validated source for pinned cabinet',async()=>{
  const pair=await crypto.subtle.generateKey('Ed25519',false,['sign','verify'])
  const origin='https://id.example'
  const fetchImpl=async()=>new Response('',{status:503})
  const opts={origin,fetchImpl}

  assert.equal(resolveBoardSource('rally',undefined,opts),undefined)
  assert.equal(resolveBoardSource('rally',null,opts),undefined)
  assert.equal(resolveBoardSource(undefined,{rally:{}},opts),undefined)

  const registry={
    rally:{game:'rally',build:'v1',mode:'standard',season:'s1',key:pair.publicKey,url:'/try/boards/rally'},
    'pool-chemistry':{game:'pool-chemistry',build:'v1',mode:'standard',season:'s1',key:pair.publicKey,url:'/try/boards/chem'},
    'super-backroom-pool':{game:'super-backroom-pool',build:'v1',mode:'standard',season:'s1',key:pair.publicKey,url:'/try/boards/pool'},
    mismatched:{game:'rally',build:'v1',mode:'standard',season:'s1',key:pair.publicKey,url:'/try/boards/rally'},
    invalid:{game:'invalid',build:'v1',mode:'standard',season:'s1',key:null,url:'http://evil.example/x'},
  }
  assert.equal(resolveBoardSource('super-backroom-pool',registry,opts),undefined)
  assert.equal(resolveBoardSource('pool',registry,opts),undefined)
  assert.equal(resolveBoardSource('mismatched',registry,opts),undefined)
  assert.equal(resolveBoardSource('invalid',registry,opts),undefined)
  assert.equal(resolveBoardSource('constructor',registry,opts),undefined)
  assert.equal(resolveBoardSource('toString',registry,opts),undefined)
  assert.equal(resolveBoardSource('missing',registry,opts),undefined)

  const chem=resolveBoardSource('pool-chemistry',registry,opts)
  assert.ok(chem)
  assert.equal(chem.game,'pool-chemistry')
  assert.equal(chem.url,'https://id.example/try/boards/chem')
  assert.equal(Object.isFrozen(chem),true)

  const rally=resolveBoardSource('rally',registry,opts)
  assert.ok(rally)
  assert.equal(rally.game,'rally')
})

test('main.mjs wiring oracle • wires fail-closed boardSource getter and never passes invalid &app= param to /try/league/api',async()=>{
  const {readFileSync}=await import('node:fs')
  const main=readFileSync(new URL('./main.mjs',import.meta.url),'utf8')
  assert.match(main,/import\s+\{[^}]*resolveBoardSource[^}]*\}\s+from\s+'\.\/boards\.mjs'/)
  assert.match(main,/get boardSource\(\)\{return resolveBoardSource\(api\.currentGame\?\.id\)\}/)
  assert.doesNotMatch(main,/\/try\/league\/api[^'"`]*[?&]app=/)
  assert.match(main,/Launchpad league feed \(unsigned JSON\)/)
})


function fixtureStore(){
  const map=new Map()
  return {
    get length(){return map.size},key:i=>[...map.keys()][i],
    getItem:key=>map.get(key)??null,setItem:(k,v)=>map.set(k,v),removeItem:key=>map.delete(key),
  }
}

test('Archive oracle • non-best scores persist, offline retry survives reload, only private summaries leave this profile',async t=>{
  const owner='u-'+'a'.repeat(64), storage=fixtureStore(), api=device(), cloud=new Map()
  let current=owner,online=false,calls=0
  const page=async(id,command,bytes)=>{
    calls++
    assert.equal(id,owner)
    if(command.op==='list')return {items:[...cloud.keys()].map(name=>({name,rev:'r1'}))}
    if(command.op==='read')return cloud.get(command.name)
    assert.equal(command.op,'write')
    assert.equal(command.base,null)
    assert.match(command.name,/^super\/results\/v1\/hotel\/counter\/run-/)
    const row=JSON.parse(new TextDecoder().decode(bytes))
    assert.equal(row.trust,'personal')
    assert.equal(row.frames,undefined)
    assert.equal(row.rank,undefined)
    cloud.set(command.name,bytes)
    return {item:{name:command.name,rev:'r1'}}
  }
  const open=()=>resultArchive({storage,owner,prefix:'self.',current:()=>current,ready:()=>online,page})
  api.results=open()
  t.after(()=>api.results.stop())
  for(let i=0;i<15;i++)assert.ok(record(api,game,run(i)).archived)
  assert.equal(record(api,game,run(3)).duplicate,true)
  assert.equal(personal(api)[0].length,10)
  assert.equal(api.results.rows().length,15)
  const first=api.results.rows()[0]
  assert.equal(api.results.receipt(first.game,first.id),'pending')
  assert.equal(calls,0)
  api.results.stop()
  api.results=open()
  current='guest';online=true
  await api.results.sync()
  assert.equal(calls,0)
  assert.deepEqual(api.results.rows(),[])
  assert.equal(api.results.receipt(first.game,first.id),null)
  current=owner
  await api.results.sync()
  assert.equal(cloud.size,15)
  assert.equal(api.results.receipt(first.game,first.id),'private')
  await api.results.sync()
  assert.equal(calls,15)
  assert.ok(api.results.clear())
  assert.equal(await api.results.restore(),15)
  assert.equal(await api.results.restore(),0)
  assert.equal(api.results.rows().length,15)
  assert.equal(personal(api)[0][0].score,14)
})

test('Receipt oracle • missing or lost receipt stays pending, clearing during upload never recreates a round',async t=>{
  const api=device(), storage=fixtureStore(), names=[]
  const owner='u-'+'b'.repeat(64)
  const page=async(_,command)=>{
    names.push(command.name)
    if(names.length===1)throw Error('Lost receipt')
    if(names.length===2)return {item:{name:'wrong',rev:'wrong'}}
    api.results.clear()
    return {item:{name:command.name,rev:'r1'}}
  }
  api.results=resultArchive({storage,owner,prefix:'test.',current:()=>owner,ready:()=>true,page})
  t.after(()=>api.results.stop())
  assert.ok(record(api,game,run(21)).ok)
  await api.results.sync()
  assert.match(api.results.status(),/pending/)
  await api.results.sync()
  assert.match(api.results.status(),/pending/)
  await api.results.sync()
  assert.equal(names.length,3)
  assert.equal(new Set(names).size,1)
  assert.equal(storage.length,0)
})
