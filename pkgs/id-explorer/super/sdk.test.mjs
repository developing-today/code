import test from 'node:test'
import assert from 'node:assert/strict'
import {blake3Hex} from '../graph/blake3.mjs'
import {archiveStore,createRun,verifyRun,assessScore,replay} from './sdk.mjs'
import {rallyGame,serve,advance,over} from './rally.mjs'

const options={id:'fixture',clock:()=>500,seed:3,online:()=>true,settings:{speed:2}}
const game={
  id:'roller',build:'demo-1',version:1,ranked:true,
  init:seed=>({n:seed,steps:0}),
  step:(s,input,settings)=>({n:s.n+settings.speed*(input.d??1),steps:s.steps+1}),
  validInput:i=>[-1,1].includes(i.d),
  validSettings:s=>[1,2].includes(s.speed),
  finished:s=>s.steps>=2,
  score:s=>s.n
}
function session(overrides={}) {
  const r=createRun(game,{...options,...overrides})
  r.tick();r.input({d:-1});r.tick();r.end()
  return r.export()
}

test('Lifecycle oracle isolates watchers and distinguishes manual steps and restarted rounds',()=>{
  const events=[]
  const r=createRun(game,{...options,onFrame:f=>events.push(f)})
  const seen=[]
  const detach=r.watch(f=>{seen.push(f.seq);f.state.n=200})
  assert.throws(()=>r.nextTick(),/tick mode/)
  assert.throws(()=>r.input({d:2}),/control/)
  assert.throws(()=>r.settings({speed:4}),/settings/)
  r.pause()
  assert.throws(()=>r.tick(),/tick mode/)
  r.nextTick()
  assert.equal(r.mode,'paused')
  assert.equal(r.state.n,5)
  detach()
  r.resume()
  r.settings({speed:1})
  r.restart(7)
  assert.deepEqual(seen,[0,1,2])
  assert.deepEqual(events.map(f=>f.type),['start','pause','nextTick','resume','settings','restart'])
  assert.deepEqual([r.frame.round,r.frame.rev,r.frame.tick,r.state.n],[1,1,0,7])
  r.tick();r.tick();r.end()
  assert.throws(()=>r.resume(),/lifecycle/)
  const result=verifyRun(game,r.export())
  assert.equal(result.ok,true)
  assert.equal(result.assisted,true)
  assert.equal(result.adjusted,true)
  assert.equal(result.score,9)
  assert.equal(result.candidate,false)
})

test('Replay oracle rejects edits to any state, build, event sequence and time reversal',()=>{
  const {frames}=session()
  for(const f of frames){
    const m=session()
    m.frames[f.seq].state.n++
    const result=verifyRun(game,m)
    assert.equal(result.ok,false)
    assert.equal(result.seq,f.seq)
  }
  for(const change of [
    m=>m.head.version++,
    m=>m.head.build='unknown',
    m=>m.frames.splice(1,1),
    m=>m.frames[3].at=42,
    m=>m.frames[2].data.d=4,
    m=>m.frames[1].type='nextTick',
    m=>m.frames[1].state.n=Infinity,
  ]){
    const m=session()
    change(m)
    assert.equal(verifyRun(game,m).ok,false)
    assert.throws(()=>replay(game,m),/Invalid replay/)
  }
})

test('Scoring oracle requires explicit authority, rejects incomplete, offline, assisted and unscored runs',async()=>{
  const trusted=session()
  assert.equal(verifyRun(game,trusted).candidate,true)
  assert.equal((await assessScore(game,trusted)).eligible,false)
  assert.equal((await assessScore(game,trusted,async(record,score)=>record.head.id==='fixture'&&score===3)).eligible,true)
  const incomplete=session()
  incomplete.frames.pop()
  const forbid=()=>{throw Error('Authority should never receive this attempt')}
  assert.equal((await assessScore(game,incomplete,forbid)).eligible,false)
  assert.equal((await assessScore({...game,score:undefined},trusted,forbid)).eligible,false)
  const disconnected=session({online:()=>false})
  const result=await assessScore(game,disconnected,forbid)
  assert.equal(result.ok,true)
  assert.equal(result.offline,true)
  assert.equal(result.eligible,false)
})

test('Viewer oracle steps events, scrubs, follows timestamps and detaches without touching original state',async()=>{
  const record=session()
  const viewer=replay(game,record)
  const seen=[]
  const detach=viewer.watch(f=>seen.push(f.seq))
  assert.equal(viewer.next().state.n,5)
  viewer.seek(0)
  assert.throws(()=>viewer.seek(10),/position/)
  await new Promise(resolve=>{
    viewer.watch(f=>{if(f.type==='end')resolve()})
    viewer.play()
  })
  assert.deepEqual(seen,[0,1,0,1,2,3,4])
  assert.equal(viewer.playing,false)
  detach()
  record.frames[0].state.n=5000
  assert.equal(viewer.seek(0).state.n,3)
  assert.equal(seen.length,7)
  viewer.close()
})

test('Rally oracle compares each captured state with the independent cabinet simulation',()=>{
  for(const seed of [0,3,52,99]){
    const r=createRun(rallyGame,{...options,seed,settings:{hz:60,duration:1440,mode:'practice'}})
    let state=serve(seed)
    for(let i=0;i<120&&!over(state);i++){
      const controls=i%2?{direction:i%3-1}:{target:(17*i)%481}
      r.input(controls)
      state=advance(state,controls)
      assert.deepEqual(r.tick(),state)
    }
    r.end()
    const result=verifyRun(rallyGame,r.export())
    assert.equal(result.ok,true)
    assert.equal(result.score,state.score)
    assert.equal(result.eligible,false)
  }
})

// Stand-in only for the transport and graph envelopes. The game, replay,
// private archive and streaming tree logic are the production modules.
function fixture() {
  const owner='u-'+'9'.repeat(64)
  const files=new Map()
  const enc=new TextEncoder()
  const digest=bytes=>'content/raw-blake3-256.'+blake3Hex(bytes instanceof Uint8Array?bytes:enc.encode(String(bytes)))
  const graph={
    digest,descriptor:o=>digest(JSON.stringify(o)),
    pack:({objects,blobs})=>Buffer.concat([
      Buffer.from(JSON.stringify([...objects])+'\n'),Buffer.from(blobs.values().next().value)
    ]),
    unpack:body=>{
      const n=body.indexOf(10)
      const data=body.subarray(n+1)
      return {objects:new Map(JSON.parse(body.subarray(0,n).toString())),blobs:new Map([[digest(data),data]])}
    }
  }
  let seq=0
  const tombstones=new Map()
  const transport=async(id,{op,name,base,rev,cursor},bytes)=>{
    assert.equal(id,owner)
    if(op==='list'){
      // Use short pages to force cursors between children, including deleted names.
      const rows=[...tombstones.values(),...[...files.values()].map(f=>f.item)]
        .filter(i=>i.name>cursor).sort((a,b)=>a.name<b.name?-1:1)
      return {items:rows.slice(0,2),cursor:rows.length>2?rows[1].name:null,serverTime:Date.now()}
    }
    const old=files.get(name),current=old?.item??tombstones.get(name)
    if(op==='read'){
      assert.equal(rev,old?.item.rev)
      return old.bytes
    }
    if(base!==(current?.rev??null))throw Error('Revision changed')
    const item={name,rev:'r'+(++seq),updated:Date.now(),size:bytes?.length??0,deleted:op==='remove'}
    if(op==='write'){
      assert.ok(bytes.length<=512*1024)
      tombstones.delete(name)
      files.set(name,{item,bytes})
    }else{
      assert.equal(op,'remove')
      files.delete(name)
      tombstones.set(name,item)
    }
    return {item}
  }
  return {owner,files,tombstones,graph,transport,archive:archiveStore(owner,graph,transport)}
}

test('Private archive oracle isolates owners, reconstructs split recordings and removes only their pages',async()=>{
  const {archive,files,graph,transport}=fixture()
  assert.throws(()=>archiveStore('guest',graph,transport),/Account/)
  assert.equal(await archive.latest(game),null)
  const small=session()
  await archive.save(game,small)
  assert.equal(files.size,1)
  assert.deepEqual(await archive.latest(game),small)
  const large=session({clock:()=>600,settings:{speed:2,stage:'x'.repeat(125000)}})
  await archive.save(game,large)
  assert.ok(files.size>=5)
  assert.deepEqual(await archive.latest(game),large)
  assert.equal(await archive.removeLatest(game),true)
  assert.equal(files.size,1)
  assert.deepEqual(await archive.latest(game),small)
  assert.equal(await archive.removeLatest(game),true)
  assert.equal(await archive.removeLatest(game),false)
})

test('Archive failure oracle hides partial uploads and detects corrupt chunks before replay',async()=>{
  const {owner,files,graph,transport,archive}=fixture()
  const interrupted=archiveStore(owner,graph,(id,cmd,body)=>{
    if(cmd.name?.startsWith('super/r1/')) throw Error('Quota')
    return transport(id,cmd,body)
  })
  const large=session({settings:{speed:1,stage:'z'.repeat(125000)}})
  await assert.rejects(interrupted.save(game,large),/Quota/)
  assert.equal(await archive.latest(game),null)
  await archive.save(game,large)
  const leaf=[...files.values()].find(f=>f.item.name.startsWith('super/c1/'))
  leaf.bytes[leaf.bytes.length-1]^=1
  await assert.rejects(archive.latest(game))
})

const split=()=>session({clock:()=>600,settings:{speed:1,stage:'z'.repeat(125000)}})
const store=(f,send=f.transport)=>archiveStore(f.owner,f.graph,send)
const child=cmd=>cmd.name?.startsWith('super/c1/')
const head=cmd=>cmd.name?.startsWith('super/r1/')
const intent=cmd=>cmd.name?.startsWith('super/d1/')

test('Archive cleanup • interrupted writes, quota, tombstone reuse and lost publication receipt',async()=>{
  for(const fault of ['write','receipt','quota','published']){
    const f=fixture(),large=split()
    let failed=false
    const archive=store(f,async(id,c,b)=>{
      const fail=!failed&&c.op==='write'&&(
        (['write','receipt'].includes(fault)&&child(c)&&c.name.endsWith('/1'))||
        (['quota','published'].includes(fault)&&head(c)&&c.base!==null))
      if(!fail)return f.transport(id,c,b)
      failed=true
      if(['receipt','published'].includes(fault))await f.transport(id,c,b)
      throw Error(fault)
    })
    if(fault==='published'){
      await archive.save(game,large)
    }else{
      await assert.rejects(archive.save(game,large),new RegExp(fault))
      assert.equal(f.files.size,0)
      assert.equal(await store(f).latest(game),null)
      await store(f).save(game,large)
    }
    assert.ok(failed)
    assert.deepEqual(await store(f).latest(game),large)
  }
})

test('Archive cleanup • process loss leaves a recoverable lease, an abort is resumable immediately',async()=>{
  for(const offline of [true,false]){
    const f=fixture(),small=session(),large=split()
    await f.archive.save(game,small)
    let down=false
    const archive=store(f,async(id,c,b)=>{
      if(down)throw Error('Offline')
      if(c.op==='write'&&child(c)&&c.name.endsWith('/1')){
        down=offline
        throw Error('Disconnected')
      }
      if(c.op==='remove'&&child(c))throw Error('Retry later')
      return f.transport(id,c,b)
    })
    await assert.rejects(archive.save(game,large),/Offline|Retry later/)
    assert.ok([...f.files.values()].some(({item})=>child(item)))
    const fresh=store(f)
    assert.deepEqual(await fresh.latest(game),small)
    if(offline){
      assert.equal(await fresh.recover(game),0)
      const pending=[...f.files.values()].find(({item})=>head(item)&&item.size>7000)
      pending.item.updated-=31*60000
    }
    assert.equal(await fresh.recover(game),1)
    assert.equal(await fresh.recover(game),0)
    assert.equal(f.files.size,1)
    assert.deepEqual(await fresh.latest(game),small)
    await fresh.save(game,large)
    assert.deepEqual(await fresh.latest(game),large)
  }
})

test('Archive deletion • retries after reload stay pinned across newer saves, missing children and lost receipts',async()=>{
  for(const fault of ['child','head','ack','pin']){
    const f=fixture(),small=session(),large=split(),newer=session({clock:()=>700})
    await f.archive.save(game,small)
    const target=await f.archive.save(game,large)
    let down=false
    const archive=store(f,async(id,c,b)=>{
      if(down)throw Error('Offline')
      if(c.op==='remove'&&(
        (fault==='child'&&child(c)&&c.name.endsWith('/1'))||
        (['head','ack'].includes(fault)&&head(c))||
        (fault==='pin'&&intent(c)))){
        if(fault==='ack')await f.transport(id,c,b)
        down=true
        throw Error('Offline')
      }
      return f.transport(id,c,b)
    })
    if(fault==='pin')assert.equal(await archive.removeLatest(game),true)
    else await assert.rejects(archive.removeLatest(game),/Offline/)
    assert.ok(down)
    assert.ok([...f.files.values()].some(({item})=>intent(item)))
    if(fault==='child'||fault==='head'){
      assert.ok(f.files.has(target.name))
      await assert.rejects(store(f).latest(game),/deletion pending/)
    }
    await store(f).save(game,newer)
    assert.equal(await store(f).removeLatest(game),true)
    assert.equal(f.files.size,2)
    assert.deepEqual(await store(f).latest(game),newer)
    assert.equal(await store(f).removeLatest(game),true)
    assert.deepEqual(await store(f).latest(game),small)
  }
})

test('Archive deletion • fail closed on full storage and changed child revisions',async()=>{
  const f=fixture(),target=await f.archive.save(game,split()),n=f.files.size
  const full=store(f,(id,c,b)=>{
    if(c.op==='write'&&intent(c))throw Error('Quota')
    return f.transport(id,c,b)
  })
  await assert.rejects(full.removeLatest(game),/Quota/)
  assert.equal(f.files.size,n)
  const page=[...f.files.values()].find(({item})=>child(item)&&item.name.endsWith('/0'))
  page.item.rev='unrelated'
  await assert.rejects(store(f).removeLatest(game),/segment changed/)
  await assert.rejects(store(f).removeLatest(game),/segment changed/)
  assert.ok(f.files.has(target.name))
  assert.equal(f.files.get(page.item.name).item.rev,'unrelated')
})

test('Archive cleanup • late delivery of a timed-out segment cannot orphan a private page',async()=>{
  const f=fixture()
  let late
  const archive=store(f,async(id,c,b)=>{
    if(!late&&c.op==='write'&&child(c)){
      late=()=>f.transport(id,c,b)
      throw Error('Timeout')
    }
    return f.transport(id,c,b)
  })
  await assert.rejects(archive.save(game,split()),/Timeout/)
  assert.equal(f.files.size,0)
  await assert.rejects(late(),/Revision changed/)
  assert.equal(f.files.size,0)
})

test('Pool exclusion oracle • verifyRun keeps replay valid but disables scoring and assessScore never calls authorize',async()=>{
  const forbid=()=>{throw Error('Authority must not be called for Pool')}
  const excluded=[
    'pool',
    'super-backroom-pool',
    'backroom-pool-table',
    'super-pool-table',
    '  BACKROOM_POOL  ',
    '\uff50\uff4f\uff4f\uff4c',
    'super/backroom/pool',
    'pool.table',
    'super\\backroom\\pool',
    'super\\backroom\\pool\\table',
    'pool\u200btable',
    '  _super - backroom - pool_  ',
    '%252570%25256f%25256f%25256c',
    'po\u0301ol',
    'p\u034fool',
    'p\u3164ool',
    'p\uffa0ool',
    '\u00adpool',
    'p\u2800ool',
    '%252525252570%25252525256f%25252525256f%25252525256c',
  ]
  for(const id of excluded){
    const poolGame={...game,id}
    const r=createRun(poolGame,{...options,id:'pool-run'})
    r.tick();r.input({d:-1});r.tick();r.end()
    const out=r.export()
    const checked=verifyRun(poolGame,out)
    assert.equal(checked.ok,true,`replay stays valid for ${JSON.stringify(id)}`)
    assert.equal(checked.candidate,false,`candidate must be false for ${JSON.stringify(id)}`)
    assert.equal(checked.eligible,false,`eligible must be false for ${JSON.stringify(id)}`)
    assert.deepEqual(checked.leaderboard,{disabled:true,reason:'pool_has_no_score'})
    assert.equal((await assessScore(poolGame,out,forbid)).eligible,false)
  }
  const chemGame={...game,id:'pool-chemistry'}
  const chemRun=createRun(chemGame,{...options,id:'chem-run'})
  chemRun.tick();chemRun.input({d:-1});chemRun.tick();chemRun.end()
  const chemChecked=verifyRun(chemGame,chemRun.export())
  assert.equal(chemChecked.ok,true)
  assert.equal(chemChecked.candidate,true)
  assert.equal(Object.hasOwn(chemChecked,'leaderboard'),false)
  assert.equal((await assessScore(chemGame,chemRun.export(),async()=>true)).eligible,true)
})

test('#27784 recovery clock oracle • preserve active reservations regardless of client skew',async()=>{
  const f=fixture(),small=session()
  await f.archive.save(game,small)
  let down=false
  const writer=store(f,async(id,c,b)=>{
    if(down)throw Error('Offline')
    if(c.op==='write'&&child(c)&&c.name.endsWith('/1')){
      down=true
      throw Error('Disconnected')
    }
    return f.transport(id,c,b)
  })
  await assert.rejects(writer.save(game,split()),/Offline|Disconnected/)
  const pending=[...f.files.values()].find(({item})=>head(item)&&item.size>7000)
  const stamp=1000000
  pending.item.updated=stamp
  let now
  const client=store(f,async(id,c,b)=>{
    const result=await f.transport(id,c,b)
    if(c.op==='list'&&c.cursor.startsWith('super/r1/')){
      assert.equal(c.includeServerTime,true)
      result.serverTime=now
    }
    return result
  })
  for(const value of [undefined,null,NaN,'9000000',stamp-1,stamp,stamp+1800000]){
    now=value
    assert.equal(await client.recover(game),0)
    assert.ok(f.files.has(pending.item.name))
  }
  // The server's lease can expire even when a client is years behind.
  pending.item.updated=Date.now()+10*365*86400000
  now=pending.item.updated+1800001
  assert.equal(await client.recover(game),1)
  assert.equal(f.files.size,1)
  assert.deepEqual(await f.archive.latest(game),small)
})

test('#27784 recovery bound oracle • stop after 32 distinct pages and refuse repeated cursors',async()=>{
  for(const repeated of [false,true]){
    const f=fixture()
    let reads=0
    const client=store(f,async(id,c)=>{
      assert.equal(id,f.owner)
      assert.equal(c.op,'list')
      reads++
      return {items:[],cursor:repeated?c.cursor:c.cursor+'x'}
    })
    await assert.rejects(client.recover(game),repeated?/Repeated page/:/compaction/)
    assert.equal(reads,repeated?1:32)
  }
})
