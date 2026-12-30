import test from 'node:test'
import assert from 'node:assert/strict'
import {arcadeRefresh,lineupKey,rankFrontArcade,recentGames,rotateArcade,selectGames} from './curation.mjs'
import {catalog} from './play.mjs'
import {SuperWorld} from './world.mjs'

const vote=(actor,game)=>({actor,game})
const entry=id=>({namespace:'id',surface:'screen',category:'game',id,title:id,launch:'/try/player/?app='+id})
test('Audience oracle • count distinct visitors, cap per visitor, deterministic ties and bounded payload',()=>{
  const poses=[vote('A','bricks'),vote('B','bricks'),vote('A','darts'),vote('A','darts'),
    vote('C','chess'),vote('A','rally'),vote('D','<script>'),vote('D','super'),vote('E','__proto__')]
  assert.deepEqual(recentGames(poses),['bricks','chess','darts'])
  assert.deepEqual(recentGames(poses.toReversed()),['bricks','chess','darts'])
  assert.deepEqual(recentGames('abcdef'.split('').map(id=>vote('A',id))),['a','b','c','d'])
  const many=Array.from({length:600},(_,i)=>vote('visitor-'+i,('test-'+i).padEnd(100,'-')))
  const result=recentGames(many)
  assert.equal(result.length,48)
  assert.ok(JSON.stringify(result).length<=8192)
  assert.deepEqual(recentGames([...Array(512).fill(vote('a','')),vote('b','late')]),[])
})

test('Catalog oracle • preserve front bank, include safe web-published games and reject hidden or unsafe routes',()=>{
  const source=[...catalog([]),entry('hot'),entry('pick'),entry('third'),
    {...entry('hidden'),hidden:true},{...entry('escape'),launch:'/try/player/../super/'},
    {...entry('cross'),launch:'https://example.org/'},{...entry('other'),namespace:'u-author',launch:'https://games.example.org/play'},
    {...entry('tool'),launch:'/try/services/timer/'},{...entry('bad'),launch:'javascript:void(0)'}]
  const ids=games=>games.map(g=>g.id)
  const before=ids(selectGames(source,null,['pick']))
  assert.deepEqual(before.slice(0,6),ids(catalog([])).slice(0,6))
  assert.ok(!before.includes('ant-colony-sim'))
  const order=['hidden','escape','cross','other','tool','bad','gone','hot','hot','rally','third']
  const after=ids(selectGames(source,order,['pick']))
  assert.equal(new Set(after).size,24)
  assert.deepEqual(after.slice(0,6),before.slice(0,6))
  assert.deepEqual(after.slice(6,10),['pick','other','hot','third'])
  assert.deepEqual(ids(selectGames([entry('third'),{id:'rally'},entry('pick')],order)),['rally','third','pick'])
  assert.equal(selectGames([{...entry('tile'),title:'<Title>\u0000'}],['tile'])[0].title,'Title')
})

test('Front arcade oracle • shipped games only, including offline, votes, featured picks and stale caches',async()=>{
  const {readFile}=await import('node:fs/promises')
  const packaged=JSON.parse(await readFile(new URL('../src/packaged.json',import.meta.url),'utf8'))
  const listings=packaged.map(row=>({...entry(row.id),...row}))
  const games=new Set(packaged.filter(row=>row.category==='game').map(row=>row.id))
  const tools=packaged.filter(row=>row.category==='utility').map(row=>row.id)
  const promoted=['awg-wire-drop',...tools.slice(0,12)]
  for(const rows of [listings,listings.map(({id,namespace,title,launch})=>({id,namespace,title,launch}))]){
    const source=catalog([...rows,entry('driftline')])
    source.push({id:'lanterns'})
    const selected=selectGames(source,promoted,promoted).map(g=>g.id)
    assert.equal(new Set(selected).size,24)
    assert.ok(selected.every(id=>games.has(id)||['rally','lanterns','driftline'].includes(id)))
    assert.deepEqual(selected.slice(7,12),['pacifism','space-invaders','orbit','cloud-cobbler','copper-current'])
    assert.ok(source.some(g=>g.id==='awg-wire-drop'))
  }
  const bad=[{...entry('bricks'),category:'utility'},{...entry('pacifism'),playable:false},
    {...entry('chess'),degraded:true},{...entry('orbit'),launch:'/try/player/?app=awg-wire-drop'},
    {...entry('asteroids'),launch:'/try/player/?app=asteroids&app=awg-wire-drop'}]
  assert.deepEqual(selectGames(bad,bad.map(g=>g.id)),[])
})

test('Projection oracle • refresh cached and live selections in place without renumbering warehouse games',()=>{
  const games=[...catalog([]),entry('hot')]
  const original=structuredClone(games)
  const objects=Array.from({length:24},(_,slot)=>({kind:'cabinet',slot}))
  const same=objects[6]
  let rotation=null
  const apply=arcadeRefresh({catalog:games,objects,read:()=>rotation},[])
  assert.equal(apply(),true)
  assert.equal(apply(),false)
  rotation=['hot']
  assert.equal(apply(),true)
  assert.equal(same.game.id,'hot')
  assert.equal(same.label,'hot')
  assert.equal(objects[0].game.id,'rally')
  assert.equal(apply(),false)
  assert.deepEqual(games,original)
})

test('Shutter oracle • no database work on opening, another switch, or a redundant closure',()=>{
  const db={exec(){assert.fail('unexpected usage query')}}
  for(const [k,b,n] of [['arcade',true,false],['arcade',true,true],['den',false,true]])
    assert.equal(rotateArcade(db,k,{value:b},{value:n}),null)
})

test('SQLite authority oracle • vacancy before rotation, rejected writes, tail seek, durable publish and reconnect',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite) return t.skip('Requires built-in sqlite')
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  let reads=0
  const sql={exec:(query,...args)=>{
    if(query.includes('json_extract')&&query.includes('$.player.game')) { // tail-seek reads only; chat-log backfill also uses json_extract
      reads++
      const plan=db.prepare('EXPLAIN QUERY PLAN '+query).all(...args)
      assert.ok(plan.some(r=>/SEARCH events USING INTEGER PRIMARY KEY.*rowid>/.test(r.detail)))
      assert.ok(!plan.some(r=>r.detail.startsWith('SCAN events')))
    }
    return db.prepare(query).all(...args)
  }}
  const visitors=[]
  const ctx={storage:{sql,transactionSync:fn=>fn()},getWebSockets:()=>visitors}
  const world=new SuperWorld(ctx)
  function visitor(player){
    let data={player,tokens:35,at:Date.now()}
    const ws={packets:[],readyState:1,deserializeAttachment:()=>structuredClone(data),
      serializeAttachment:x=>data=structuredClone(x),send:x=>ws.packets.push(JSON.parse(x))}
    visitors.push(ws)
    return ws
  }
  const user=visitor({x:-304,y:1905,id:'outside'})
  const other=visitor({x:-900,y:1350,id:'inside'})
  const edit=(key,value,rev=0)=>world.webSocketMessage(user,JSON.stringify({type:'edit',key,value,rev}))
  world.record('past','pose',{player:{game:'old'}})
  db.prepare("INSERT INTO events(seq,kind,payload) VALUES(3000,'chat','{}')").run()
  for(const [actor,game] of [['a','popular'],['b','popular'],['c','bricks'],['c','bricks']])
    world.record(actor,'pose',{player:{game}})
  await edit(lineupKey,['forged'])
  assert.equal(user.packets.at(-1).error,'Invalid fixture')
  await edit('arcade',true)
  assert.equal(user.packets.at(-1).error,'Room in use')
  other.readyState=3
  await edit('arcade',true,8)
  assert.equal(user.packets.at(-1).error,'Changed by another player')
  assert.equal(reads,0)
  await edit('arcade',true)
  assert.equal(reads,1)
  const next={rev:1,value:['popular','bricks']}
  assert.deepEqual(world.state[lineupKey],next)
  assert.ok(user.packets.some(m=>m.key===lineupKey&&m.rev===1&&m.value[0]==='popular'))
  await edit('arcade',false,1)
  assert.equal(reads,1)
  assert.deepEqual(new SuperWorld(ctx).state[lineupKey],next)
})

function rng(seed) {
  let a=seed>>>0
  return ()=>{
    a=(a+0x6d2b79f5)>>>0
    let t=Math.imul(a^a>>>15,1|a)
    t=(t+Math.imul(t^t>>>7,61|t))^t
    return ((t^t>>>14)>>>0)/4294967296
  }
}

test('ORA-CURATION-EQ • arcadeRefresh compares order by content, skips cloned duplicates, detects in-place mutations and treats NaN via Object.is',()=>{
  const games=[...catalog([]),entry('alpha'),entry('beta')]
  const objects=Array.from({length:24},(_,slot)=>({kind:'cabinet',slot}))
  let order=['alpha']
  const apply=arcadeRefresh({catalog:games,objects,read:()=>order},[])
  assert.equal(apply(),true)
  order=['alpha'] // fresh array reference with identical contents
  assert.equal(apply(),false)
  order[0]='beta' // in-place mutation of same reference
  assert.equal(apply(),true)
  assert.equal(objects[6].game.id,'beta')
  assert.equal(apply(),false)
  order=[NaN]
  assert.equal(apply(),true)
  order=[NaN]
  assert.equal(apply(),false,'Object.is treats [NaN] as equal to [NaN]')
  order=NaN
  assert.equal(apply(),true)
  order=NaN
  assert.equal(apply(),false,'Object.is treats scalar NaN as equal to NaN')
})

test('ORA-CURATION-PBT • permutation invariance (<=4 titles/visitor), strict per-visitor cap=4, pinned exclusion and maxRows=512 boundary',()=>{
  // 1. Strict per-visitor cap = 4 (kills perVisitor=99 mutation).
  const solo=[
    ...Array.from({length:10},(_,k)=>vote('solo','g'+k)),
    vote('solo','rally'),
    vote('solo','lanterns')
  ]
  assert.deepEqual(recentGames(solo),['g0','g1','g2','g3'])

  // 2. Permutation invariance when each visitor has <=4 distinct non-pinned titles (plus duplicates & pinned titles).
  const rand=rng(0xc02a710a)
  const base=[]
  for(let v=0;v<40;v++){
    for(let k=0;k<4;k++) base.push(vote('v'+v,'g'+((v+k)%15)))
    base.push(vote('v'+v,'g'+(v%15))) // duplicate vote from same visitor
    base.push(vote('v'+v,v%2===0?'rally':'lanterns')) // pinned games must be excluded non-vacuously
  }
  assert.equal(base.length,240)
  assert.ok(base.some(r=>r.game==='rally')&&base.some(r=>r.game==='lanterns'))
  const expected=recentGames(base)
  assert.equal(expected.length,15)
  assert.ok(expected.every(id=>id!=='rally'&&id!=='lanterns'))
  for(let t=0;t<25;t++){
    const copy=base.slice()
    for(let i=copy.length-1;i>0;i--){
      const j=Math.floor(rand()*(i+1))
      ;[copy[i],copy[j]]=[copy[j],copy[i]]
    }
    const res=recentGames(copy)
    assert.deepEqual(res,expected,'shuffle #'+t+' must preserve exact ranking')
    assert.ok(res.length<=48)
    assert.ok(JSON.stringify(res).length<=8192)
    assert.ok(res.every(id=>id!=='rally'&&id!=='lanterns'))
  }

  // 3. Strict maxRows=512 boundary: row #512 included, row #513 excluded.
  const atBoundary=[...Array(511).fill(vote('a','')),vote('b','included'),vote('c','excluded')]
  assert.deepEqual(recentGames(atBoundary),['included'])
  const padded=[...Array(512).fill(vote('a','')),vote('b','after')]
  assert.deepEqual(recentGames(padded),[])
})

test('Live store and cached listings put real race controls in the arcade, never bare terminals',async t=>{
  const {storeResponse,storeActor}=await import('../src/store.mjs')
  const {catalogDb}=await import('../test/catalog-db.mjs')
  const {cabinetPreviewMeta,cabinetURL}=await import('./cabinet.mjs')
  const {raceIds,hasArcadeControls}=await import('./arcade-games.mjs')
  const {events}=await import('../live/races/course.mjs')
  assert.deepEqual([...raceIds].sort(),Object.keys(events).sort())
  assert.equal(cabinetPreviewMeta({id:'new-game',surface:'canvas'}).kind,'gui')
  const db=catalogDb()
  t.after(db.close)
  const actor=await storeActor('fixture','user@example.org','user@example.org')
  const response=await storeResponse(new Request('https://id.test/try/store/api'),db,actor)
  const {listings}=await response.json()
  const raw=catalog(listings)
  const terminal={...entry('terminal-game'),surface:'text',qualityTier:'featured',verified:true}
  const votes=[terminal.id,...raw.map(g=>g.id)]
  for(const source of [raw,raw.map(({id,title,launch})=>({id,title,launch}))]){
    const games=[...source,terminal,{id:'lanterns'}]
    for(const order of [null,votes]) {
      const chosen=selectGames(games,order,[terminal.id])
      assert.equal(chosen.length,24)
      assert.ok(!chosen.some(g=>g.id===terminal.id))
      for(const id of raceIds) {
        const machine=chosen.find(g=>g.id===id)
        assert.ok(machine,id)
        assert.equal(cabinetPreviewMeta(machine).kind,'gui')
        const route=cabinetURL(machine,'https://id.test')
        assert.equal(route.pathname,'/try/live/races/')
        assert.deepEqual(route.searchParams.getAll('game'),[id])
        assert.equal(route.searchParams.get('cabinet'),'1')
      }
    }
  }
  const starting=selectGames([...raw,{id:'lanterns'}],null)
  for(const id of ['river-crossing','chomper-maze','tunnel-digger','chess']){
    assert.ok(starting.some(g=>g.id===id),id)
  }
  const {midway}=await import('../../id/examples/roc-web-wasm/web/midway.mjs')
  const {classics}=await import('../player/club/classics.mjs')
  for(const item of raw){
    if(item.category==='game'&&(midway.has(item.id)||classics.has(item.id)))
      assert.ok(hasArcadeControls(item),item.id)
  }
  const bad=['/try/live/races/','/try/live/races/?game=powder-gates',
    '/try/live/races/?game=windward&game=windward','/try/player/?app=windward']
  for(const launch of bad)assert.deepEqual(selectGames([{...entry('windward'),launch}],null),[])
  assert.ok(!selectGames(catalog([]),null).some(g=>raceIds.includes(g.id)),
    'the offline shell must not invent a race page without a listing')
})

test('Pass 6 M3 oracle • all packaged category=game titles pass hasArcadeControls, arcade tier outranks warehouse, and bare terminals stay blocked',async()=>{
  const {readFile}=await import('node:fs/promises')
  const {hasArcadeControls}=await import('./arcade-games.mjs')
  const {richnessScore}=await import('./curation.mjs')
  const {layoutForStation}=await import('./tube.mjs')
  const packaged=JSON.parse(await readFile(new URL('../src/packaged.json',import.meta.url),'utf8'))
  const games=packaged.filter(row=>row.category==='game')
  assert.ok(games.length>=223,`expected >=223 packaged games, got ${games.length}`)
  const missing=games.filter(row=>!hasArcadeControls(row)).map(row=>row.id)
  assert.deepEqual(missing,[],'every packaged category=game title must pass hasArcadeControls')
  assert.equal(hasArcadeControls({id:'unknown-terminal-game',surface:'text'}),false)
  assert.equal(hasArcadeControls({id:'tetromino-well',mode:'cli'}),false)
  const featured=richnessScore({id:'a',surface:'text',category:'game',qualityTier:'featured'})
  const arcade=richnessScore({id:'b',surface:'text',category:'game',qualityTier:'arcade'})
  const warehouse=richnessScore({id:'c',surface:'text',category:'game',qualityTier:'warehouse'})
  assert.ok(featured.total>arcade.total&&arcade.total>warehouse.total,'qualityTier must order featured > arcade > warehouse')
  const picks=['tetromino-well','missile-command','street-brawler','deck-delver','joust-flap']
  const pool=picks.map(id=>entry(id))
  const chosen=selectGames(pool,picks)
  for(const id of picks) assert.ok(chosen.some(g=>g.id===id),`expected ${id} eligible for front arcade`)
  for(let x=0;x<32;x++){
    for(const [dx,dy] of layoutForStation({x,y:0})){
      assert.ok(Math.abs(dy)>=180,`row-zero station (${x},0) cabinet dy=${dy} encroaches on dashed lane y=-132`)
      assert.ok(Math.abs(dy)<=815,`row-zero station (${x},0) cabinet dy=${dy} exceeds north wall`)
      assert.ok(Math.abs(dx)>=150&&Math.abs(dx)<=825)
    }
  }
})

test('Data-driven category oracle • selectGames accepts data-driven game slugs and game-tagged simulations while excluding tools and non-game sims',()=>{
  const pool=[
    {...entry('arcade-hit'),category:'arcade-action'},
    {...entry('puzzle-hit'),category:'puzzle-logic'},
    {...entry('tabletop-hit'),category:'tabletop-cards'},
    {...entry('strat-hit'),category:'strategy-roguelikes'},
    {...entry('sand-factory'),category:'simulations',tags:['game','sandbox']},
    {...entry('ant-colony-sim'),category:'simulations',tags:['simulation','science']},
    {...entry('bill-split'),category:'finance',tags:['finance']},
    {...entry('trip-cost'),category:'home-everyday',tags:['travel']},
  ]
  const chosen=selectGames(pool,pool.map(g=>g.id)).map(g=>g.id)
  for(const id of ['arcade-hit','puzzle-hit','tabletop-hit','strat-hit','sand-factory']){
    assert.ok(chosen.includes(id),`expected data-driven game ${id} to be accepted`)
  }
  for(const id of ['ant-colony-sim','bill-split','trip-cost']){
    assert.ok(!chosen.includes(id),`expected non-game ${id} to be excluded`)
  }
})

test('Production pipeline oracle • live /try/store/api -> super/play.mjs:catalog() preserves tags for game-tagged simulations and maps data-driven category fallbacks',async t=>{
  const {storeResponse,storeActor}=await import('../src/store.mjs')
  const {catalogDb}=await import('../test/catalog-db.mjs')
  const {resolvePrimaryGenre}=await import('./cabinet.mjs')
  const db=catalogDb()
  t.after(db.close)
  const actor=await storeActor('fixture','user@example.org','user@example.org')
  const response=await storeResponse(new Request('https://id.test/try/store/api'),db,actor)
  assert.equal(response.status,200)
  const {listings}=await response.json()

  // Pipe live data-driven API listings through the exact production catalog() normalization step.
  const built=catalog(listings)
  const byId=new Map(built.map(item=>[item.id,item]))

  const gameSimIds=['sand-factory','boids-flock','wireworld-lab']
  for(const id of gameSimIds){
    const item=byId.get(id)
    assert.ok(item,`expected ${id} in super catalog() output`)
    assert.equal(item.category,'simulations',`expected live API category='simulations' for ${id}`)
    assert.ok(Array.isArray(item.tags)&&item.tags.includes('game'),`expected catalog() to preserve tags including 'game' on ${id}`)
  }

  const rankedIds=new Set(rankFrontArcade(built,[],{limit:1000}).map(r=>r.id))
  const promotedIds=new Set(selectGames(built,gameSimIds,gameSimIds).map(g=>g.id))
  for(const id of gameSimIds){
    assert.ok(rankedIds.has(id),`expected ${id} to survive catalog() -> rankFrontArcade()`)
    assert.ok(promotedIds.has(id),`expected ${id} to survive catalog() -> selectGames()`)
  }

  const excludedIds=['ant-colony-sim','bill-split','trip-cost','awg-wire-drop']
  const promotedExcluded=new Set(selectGames(built,excludedIds,excludedIds).map(g=>g.id))
  for(const id of excludedIds){
    assert.ok(!rankedIds.has(id),`expected non-game ${id} excluded from rankFrontArcade()`)
    assert.ok(!promotedExcluded.has(id),`expected non-game ${id} excluded from selectGames()`)
  }

  // Verify data-driven category fallback genre derivation when primaryGenre/genres are omitted.
  const fallbackCases=[
    ['finance','calculator'],
    ['home-everyday','everyday-tool'],
    ['dev-electronics','dev-tool'],
    ['notes-productivity','productivity'],
    ['reference-tools','utility'],
    ['viewers-media','utility'],
    ['arcade-action','arcade'],
    ['puzzle-logic','puzzle'],
    ['tabletop-cards','tabletop'],
    ['simulations','simulation'],
    ['strategy-roguelikes','strategy'],
    ['platforms','platform'],
    ['cartridge-machines','programming'],
    ['examples-fixtures','simulation'],
    ['tools','productivity'],
    ['community','social'],
  ]
  const fallbackBuilt=catalog(fallbackCases.map(([cat],i)=>({
    namespace:'id',
    id:`cat-fallback-${i}`,
    title:`Fallback ${cat}`,
    launch:`/try/player/?app=cat-fallback-${i}`,
    category:cat,
  })))
  const fallbackById=new Map(fallbackBuilt.map(item=>[item.id,item]))
  for(let i=0;i<fallbackCases.length;i++){
    const [cat,expectedGenre]=fallbackCases[i]
    assert.equal(fallbackById.get(`cat-fallback-${i}`).primaryGenre,expectedGenre,`play.mjs fallback primaryGenre for ${cat}`)
    assert.equal(resolvePrimaryGenre({category:cat}),expectedGenre,`cabinet.mjs fallback primaryGenre for ${cat}`)
  }
})


