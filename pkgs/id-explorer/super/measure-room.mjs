// Usage from pkgs/id-explorer: node super/measure-room.mjs [--legacy|--group].
// Fixed-size loopback benchmark. No remote URL, credentials, user records or
// production namespace. Emit one machine-readable JSON report on stdout.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {mkdtemp,rm} from 'node:fs/promises'
import {createRequire} from 'node:module'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {performance} from 'node:perf_hooks'
import {setTimeout as sleep} from 'node:timers/promises'
import {fileURLToPath} from 'node:url'

const legacy=process.argv[2]==='--legacy'
const grouped=process.argv[2]==='--group'
if(process.argv.length!==(legacy||grouped?3:2))throw Error('Usage: node super/measure-room.mjs [--legacy|--group]')
const load=createRequire(import.meta.url)
function dependency(name) {
  try {return load(name)}
  catch(error) {
    if(error.code!=='MODULE_NOT_FOUND')throw error
    return createRequire(load.resolve('wrangler'))(name)
  }
}
const {build}=dependency('esbuild')
const {Miniflare,convertV4MiniflareOptions}=dependency('miniflare')
const {spawn}=await import('./floor.mjs')
const {outputFiles}=await build({
  stdin:{contents:`
    import {superRequest,SuperWorld} from './world.mjs'
    export {SuperWorld}
    export default {fetch(request,env){return superRequest(request,env)}}
  `,sourcefile:'room-entry.mjs',resolveDir:fileURLToPath(new URL('.',import.meta.url))},
  bundle:true,write:false,format:'esm',target:'es2022',platform:'browser'
})

const now=()=>performance.now()
const round=n=>Math.round(n*1000)/1000
const interval=150,quietMs=1700,sizes=[8,32,96],guests=[]
const report={scope:'Isolated local workerd, one SQLite SuperWorld, Node WebSocket clients',
  node:process.version,protocol:legacy?'legacy':grouped?'group-1':'batch-1',minimumIntervalMs:interval,quietMs,levels:[]}
const storage=await mkdtemp(join(tmpdir(),'super-load-'))
const options={
  cf:{},resourcePersistencePath:storage,isolatedResourcePersistencePath:storage,durableObjectsPersist:storage,
  workers:[{
    name:'super-worker',modules:[{type:'ESModule',path:'room-entry.mjs',contents:outputFiles[0].text}],
    compatibilityDate:'2026-10-01',
    durableObjects:{SUPER_WORLD:{className:'SuperWorld',useSQLite:true}}
  }]
}
let mf,fault,active,closing=false
const upgrade=()=>mf.dispatchFetch('http://localhost/api/super/world',{
  headers:{Origin:'http://localhost',Upgrade:'websocket'}
})
function summary(samples) {
  assert.ok(samples.length)
  const sorted=samples.sort((a,b)=>a-b)
  const percentile=p=>round(sorted[Math.ceil(sorted.length*p/100)-1])
  return {samples:sorted.length,p50:percentile(50),p95:percentile(95),p99:percentile(99),
    max:round(sorted.at(-1)),under1ms:sorted.filter(x=>x<1).length,under10ms:sorted.filter(x=>x<10).length}
}
async function until(label,check) {
  const end=now()+20000
  while(!check()){
    if(fault)throw fault
    if(now()>end)throw Error('Timeout on '+label+' with '+guests.length+' guests and '+(active?.left??0)+' pending moves')
    await sleep(2)
  }
  if(fault)throw fault
}
function receive(guest,raw) {
  const m=JSON.parse(raw)
  if(m.type==='welcome') {
    assert.equal(m.commit,grouped?1:undefined)
    assert.equal(guest.id,undefined)
    assert.match(m.player.id,/^g-[a-f0-9]{32}$/)
    assert.equal(m.player.x,spawn.x)
    assert.equal(m.player.y,spawn.y)
    assert.equal(m.n,0)
    guest.id=m.player.id
    guest.seen=new Map(m.people.map(p=>[p.id,p.x]))
    assert.equal(guest.seen.size,guests.length-1)
    return
  }
  if(m.type==='ack'&&m.n===0&&!guest.joined){
    assert.ok(guest.id)
    guest.joined=true
    return
  }
  if(m.type==='pose'&&!active) {
    // A joining visitor has no prior coordinate in any existing client.
    assert.ok(!guest.seen.has(m.player.id))
    assert.equal(m.player.x,spawn.x)
    guest.seen.set(m.player.id,m.player.x)
    return
  }
  if(m.type==='recover'&&guest.reject) {
    assert.equal(m.n,guest.n)
    assert.equal(m.x,guest.x)
    assert.equal(m.y,spawn.y)
    guest.reject=false
    return
  }
  if(!active)throw Error('Unexpected event '+m.type)
  const arrived=now()
  const stats=active.stats
  const bytes=Buffer.byteLength(raw)
  if(m.type==='ack'){
    stats.ackBytes+=bytes
    return receipt(guest,null,m,arrived)
  }
  // Count the actual received UTF-8 envelope once, including shared self
  // entries and separators, independently of the number of peer receipts.
  stats.peerFrames++
  stats.peerBytes+=bytes
  stats.maxPeerFrameBytes=Math.max(stats.maxPeerFrameBytes,bytes)
  if(legacy&&m.type==='pose')return receipt(guest,m.player,null,arrived)
  if(legacy||m.type!=='poses'||!Array.isArray(m.players)||!m.players.length||m.players.length>96)
    throw Error('Unexpected motion frame '+m.type)
  let peers=0
  for(const player of m.players){
    if(player.id===guest.id){
      const own=active.moves.get(guest.id)
      if(!own||own.echo||player.x!==own.x||player.y!==spawn.y)throw Error('Invalid self echo')
      own.echo=true
      stats.selfRecords++
      continue
    }
    receipt(guest,player,null,arrived)
    peers++
  }
  if(!peers)throw Error('Empty peer frame')
}
function receipt(guest,player,ack,arrived) {
  const move=active.moves.get(ack?guest.id:player.id)
  if(!move)throw Error('Unexpected sender')
  const stats=active.stats
  const latency=arrived-move.sent
  if(ack) {
    assert.equal(move.ack,false)
    assert.equal(ack.n,guest.n)
    assert.equal(ack.x,guest.x)
    assert.equal(ack.y,spawn.y)
    move.ack=true
    stats.ack.push(latency)
  } else {
    // The one-pixel step is unique per sender and sequence. This independent
    // per-recipient oracle catches a duplicate even if another peer is missing.
    if(player.id===guest.id||player.y!==spawn.y||player.x!==move.x||
      guest.seen.get(player.id)!==player.x-1)throw Error('Missing, duplicate, misdirected or unordered pose')
    guest.seen.set(player.id,player.x)
    stats.delivery.push(latency)
    if(--move.left===0)stats.slowestPeer.push(latency)
  }
  if(move.ack&&move.left===0){
    stats.confirmed.push(latency)
    active.left--
    active.finished=arrived
  }
}
async function addGuest() {
  const start=now()
  const response=await upgrade()
  if(response.status!==101)throw Error('Admission failed at '+(guests.length+1)+' with HTTP '+response.status)
  const ws=response.webSocket
  const guest={ws,n:0,x:spawn.x,name:'Walker '+(guests.length+1)}
  guests.push(guest)
  ws.addEventListener('message',event=>{
    if(closing||fault)return
    try {receive(guest,event.data)} catch(error){fault=error}
  })
  ws.addEventListener('close',event=>{
    if(!closing)fault??=Error('Unexpected socket close '+event.code)
  })
  ws.addEventListener('error',()=>{if(!closing)fault??=Error('Guest socket error')})
  ws.accept()
  ws.send(JSON.stringify({type:'hi',batch:legacy?undefined:1,commit:grouped?1:undefined,key:randomUUID(),name:guest.name,color:'#82b6f5'}))
  await until('admission',()=>guest.joined&&guests.every(g=>g===guest||
    (g.seen.has(guest.id)&&guest.seen.get(g.id)===g.x)))
  return now()-start
}
async function sample(mode,rounds) {
  const count=guests.length
  const writers=mode==='all'?count:1
  const senders=new Set()
  const stats={ack:[],delivery:[],slowestPeer:[],confirmed:[],burst:[],peerBytes:0,ackBytes:0,inputBytes:0,
    peerFrames:0,selfRecords:0,maxPeerFrameBytes:0}
  const start=now()
  for(let i=0;i<rounds;i++) {
    // Closed loop with no catch-up: a slow burst cannot overload the next one.
    const opened=now()
    active={moves:new Map(),left:writers,stats}
    for(let j=0;j<writers;j++) {
      const g=mode==='sustained'?guests.at(-1):guests[(i+j)%count]
      senders.add(g.id)
      const point={x:++g.x,y:spawn.y,n:++g.n,ms:interval}
      const data=JSON.stringify({type:'pose',name:g.name,color:'#82b6f5',moving:true,face:1,points:[point]})
      stats.inputBytes+=Buffer.byteLength(data)
      active.moves.set(g.id,{x:g.x,ack:false,left:count-1,sent:now()})
      g.ws.send(data)
    }
    await until(mode+' burst '+i,()=>active.left===0)
    stats.burst.push(active.finished-opened)
    active=null
    const cooldown=interval-(now()-opened)
    if(cooldown>0)await sleep(Math.ceil(cooldown))
    if(fault)throw fault
  }
  const ms=now()-start
  const moves=rounds*writers,peerDeliveries=moves*(count-1)
  const {peerFrames,selfRecords,maxPeerFrameBytes}=stats
  assert.equal(stats.ack.length,moves)
  assert.equal(stats.delivery.length,peerDeliveries)
  assert.ok(peerFrames>0&&peerFrames<=peerDeliveries)
  if(legacy)assert.equal(peerFrames,peerDeliveries)
  assert.equal(stats.slowestPeer.length,moves)
  assert.equal(stats.confirmed.length,moves)
  // Detect a rotating writer accidentally passing for a sustained one.
  const expected=mode==='sustained'?1:mode==='single'?Math.min(count,rounds):count
  assert.equal(senders.size,expected)
  return {rounds,writersPerBurst:writers,distinctWriters:senders.size,moves,peerFrames,peerDeliveries,selfRecords,maxPeerFrameBytes,
    deliveriesPerFrame:round(peerDeliveries/peerFrames),ackFrames:moves,windowMs:round(ms),
    peerDeliveriesPerSecond:round(peerDeliveries*1000/ms),
    movesPerSecond:round(moves*1000/ms),peerFramesPerSecond:round(peerFrames*1000/ms),
    outboundMbitPerSecond:round((stats.peerBytes+stats.ackBytes)*.008/ms),
    jsonBytes:{input:stats.inputBytes,ack:stats.ackBytes,peers:stats.peerBytes},
    milliseconds:{authorityAck:summary(stats.ack),peerDelivery:summary(stats.delivery),
      slowestPeerPerMove:summary(stats.slowestPeer),allReceiptsPerMove:summary(stats.confirmed),
      allReceiptsPerBurst:summary(stats.burst)},
    burstsOverInterval:stats.burst.filter(n=>n>interval).length}
}
try {
  mf=new Miniflare(convertV4MiniflareOptions?convertV4MiniflareOptions(options):options)
  for(const count of sizes) {
    const joins=[]
    while(guests.length<count)joins.push(await addGuest())
    assert.equal(new Set(guests.map(g=>g.id)).size,count)
    assert.ok(guests.every(g=>g.seen.size===count-1))
    if(count===96){
      const extra=await upgrade()
      if(extra.status===101){
        extra.webSocket.accept()
        extra.webSocket.close(1000,'capacity check')
        throw Error('Expected the 97th admission to be refused')
      }
      assert.equal(extra.status,503)
      assert.equal(await extra.text(),'Full')
      report.overflowStatus=extra.status
      // Impossible displacement must leave the anchor and sequence untouched.
      // The ordinary warm-up below then uses the next legal sequence.
      const g=guests[0]
      g.reject=true
      g.ws.send(JSON.stringify({type:'pose',points:[{x:g.x+1000,y:spawn.y,n:g.n+1,ms:interval}]}))
      await until('movement correction',()=>!g.reject)
      report.rejectedMovePreservedAnchor=true
    }
    await sample('all',1)
    const single=await sample('single',8)
    // Preserve the original load series above. The rotating sample runs
    // while the all-mover warmup still counts toward the 1500ms window.
    // Wait beyond it, then exercise one fixed writer for the entire series.
    const quietStart=now()
    await sleep(quietMs)
    const quietElapsedMs=round(now()-quietStart)
    assert.ok(quietElapsedMs>1500)
    const sustained=await sample('sustained',16)
    await sample('all',1)
    const all=await sample('all',16)
    report.levels.push({guests:count,incrementalAdmissionMs:summary(joins),single,quietElapsedMs,sustained,all})
    console.error('Room guests',count,report.protocol,'all-mover deliveries/s',all.peerDeliveriesPerSecond,
      'peer frames/s',all.peerFramesPerSecond,'peer p95 ms',all.milliseconds.peerDelivery.p95,
      'ack p95 ms',all.milliseconds.authorityAck.p95,'slowest peer p95 ms',all.milliseconds.slowestPeerPerMove.p95)
  }
  if(fault)throw fault
} finally {
  closing=true
  for(const guest of guests)try{guest.ws.close(1000,'finished')}catch{}
  await mf?.dispose()
  await rm(storage,{recursive:true,force:true})
}
console.log(JSON.stringify(report,null,2))
