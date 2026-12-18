import test from 'node:test'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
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
  const digest=bytes=>'content/raw-blake3-256.'+createHash('sha256').update(bytes).digest('hex')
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
  const transport=async(id,{op,name,base,rev,cursor},bytes)=>{
    assert.equal(id,owner)
    if(op==='list')return {items:[...files.values()].map(f=>f.item).filter(i=>i.name>=cursor).sort((a,b)=>a.name.localeCompare(b.name))}
    const old=files.get(name)
    if(op==='write'){
      assert.equal(base,null)
      assert.ok(bytes.length<=512*1024)
      const item={name,rev:'r'+(++seq)}
      files.set(name,{item,bytes})
      return {item}
    }
    if(!old)throw Error('Missing page')
    if(op==='read'){assert.equal(rev,old.item.rev);return old.bytes}
    assert.equal(op,'remove')
    assert.equal(base,old.item.rev)
    files.delete(name)
  }
  return {owner,files,graph,transport,archive:archiveStore(owner,graph,transport)}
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
