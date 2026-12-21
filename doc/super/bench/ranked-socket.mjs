// S4.14. Local workerd only. No account, network target or CLI input.
import assert from 'node:assert/strict'
import {createHash,randomBytes,randomUUID} from 'node:crypto'
import {mkdtemp,rm} from 'node:fs/promises'
import {createRequire} from 'node:module'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as sleep} from 'node:timers/promises'
import {fileURLToPath} from 'node:url'
import {advance,duration,idle,over,serve,snapshot,streamTurn} from '../../../pkgs/id-explorer/super/scores.mjs'

if(process.argv.length!==2)throw Error('Usage: node doc/super/bench/ranked-socket.mjs')
const explorer=new URL('../../../pkgs/id-explorer/',import.meta.url)
const load=createRequire(new URL('package.json',explorer))
const {build}=load('esbuild')
function miniflare(){
  try{return load('miniflare')}
  catch(error){
    if(error.code!=='MODULE_NOT_FOUND')throw error
    return createRequire(load.resolve('wrangler'))('miniflare')
  }
}
const {Miniflare,convertV4MiniflareOptions}=miniflare()
const rtc=['RTCPeerConnection','webkitRTCPeerConnection','RTCDataChannel']
for(const key of rtc)assert.equal(typeof globalThis[key],'undefined','Unexpected WebRTC API '+key)

// Only the account lookup is synthetic. No caller can specify an account ID.
// The two random session handles live only for this isolated fixture.
const profiles=['Piper','Robin'].map(name=>{
  const id='u-'+randomBytes(32).toString('hex')
  const actor='u-'+createHash('sha256').update('super:'+id).digest('hex').slice(0,32)
  return {name,id,actor,ticket:randomUUID()}
})
const sessions=profiles.map(({ticket,id})=>[ticket,id])
const {outputFiles}=await build({
  stdin:{contents:`
    import {superRequest,SuperWorld} from './world.mjs'
    export {SuperWorld}
    const sessions=new Map(${JSON.stringify(sessions)})
    export default {fetch(request,env){
      const actor=sessions.get(request.headers.get('X-Fixture-Session'))
      if(!actor||new URL(request.url).pathname!=='/api/super/world')return new Response(null,{status:403})
      if(${JSON.stringify(rtc)}.some(key=>typeof globalThis[key]!=='undefined'))
        return new Response(null,{status:500})
      return superRequest(request,env,actor)
    }}
  `,sourcefile:'ranked-entry.mjs',resolveDir:fileURLToPath(new URL('super/',explorer))},
  bundle:true,write:false,format:'esm',target:'es2022',platform:'browser'
})
const storage=await mkdtemp(join(tmpdir(),'super-ranked-'))
const sockets=new Set()
let mf
function start(){
  const options={
    host:'127.0.0.1',cf:{},resourcePersistencePath:storage,isolatedResourcePersistencePath:storage,
    durableObjectsPersist:storage,
    workers:[{name:'ranked-test',compatibilityDate:'2026-10-01',
      modules:[{type:'ESModule',path:'ranked-entry.mjs',contents:outputFiles[0].text}],
      durableObjects:{SUPER_WORLD:{className:'SuperWorld',useSQLite:true}}}]
  }
  mf=new Miniflare(convertV4MiniflareOptions?convertV4MiniflareOptions(options):options)
}
async function stop(){
  for(const ws of sockets)try{ws.close(1000,'finished')}catch{}
  sockets.clear()
  await mf?.dispose()
  mf=null
}
async function connect({name,actor,ticket}){
  const origin='http://localhost'
  const res=await mf.dispatchFetch(origin+'/api/super/world',{
    headers:{Origin:origin,Upgrade:'websocket','X-Fixture-Session':ticket}
  })
  assert.equal(res.status,101)
  const ws=res.webSocket
  assert.ok(ws)
  sockets.add(ws)
  const inbox=[]
  let failure
  ws.addEventListener('close',e=>{failure=Error(name+' socket closed '+e.code)})
  ws.addEventListener('message',e=>{
    const packet=JSON.parse(e.data)
    if(packet.error||packet.type==='rally-error')failure=Error(name+' received '+JSON.stringify(packet))
    else inbox.push(packet)
  })
  function send(packet){
    if(failure)throw failure
    ws.send(JSON.stringify(packet))
  }
  async function next(type,key){
    const end=performance.now()+5000
    while(!inbox.length){
      if(failure)throw failure
      if(performance.now()>end)throw Error(name+' timed out awaiting '+type)
      await sleep(5)
    }
    const packet=inbox.shift()
    assert.equal(packet.type,type,name+' received unexpected frame '+packet.type)
    if(key)assert.equal(packet.key,key)
    return packet
  }
  ws.accept()
  send({type:'hi',key:randomUUID(),expected:actor,name})
  const welcome=await next('welcome')
  assert.equal(welcome.player.id,actor)
  await next('ack')
  return {send,next,welcome}
}

try{
  start()
  const [player,observer]=profiles
  const a=await connect(player),b=await connect(observer)
  assert.deepEqual(a.welcome.state.rallyScores.value,[])
  assert.equal((await a.next('pose')).player.id,observer.actor)
  assert.equal(b.welcome.people[0].id,player.actor)
  const room={...idle(),turn:player.actor,until:Date.now()+38000}
  a.send({type:'edit',key:'rally',rev:0,value:room})
  const claim=await a.next('edit','rally')
  assert.deepEqual(claim.value,room)
  assert.equal(claim.rev,1)
  assert.deepEqual(await b.next('edit','rally'),claim)

  // Round zero uses seed 17. Drive the same input encoder as the cabinet.
  // Send real 15-tick batches against a monotonic clock, never a mocked clock.
  let state=serve(17),batch,batches=0,views=0
  const stream=streamTurn({rallyInput(packet){batch=packet;return true}},room,true)
  const startTime=performance.now()
  while(!over(state)){
    const input={target:Math.round(state.x)}
    state=advance(state,input)
    stream.frame(input)
    if(over(state))stream.flush()
    if(!batch)continue
    await sleep(Math.max(0,startTime+state.tick*1000/60-performance.now()))
    a.send({type:'rally-input',...batch})
    batch=null
    batches++
    if(batches===1||state.tick===duration/2||over(state)){
      // No view or ball state is supplied by the sender.
      a.send({type:'pose',points:[],game:'rally',name:player.name})
      await a.next('ack')
      const {player:peer}=await b.next('pose')
      assert.equal(peer.id,player.actor)
      assert.equal(peer.view,snapshot(state,false))
      views++
    }
  }
  const elapsedMs=Math.round(performance.now()-startTime)
  assert.equal(state.tick,duration)
  assert.equal(batches,Math.ceil(duration/15))
  assert.equal(views,3)
  assert.ok(state.score>0)

  // Submit zero. The credited points must come from the server simulation.
  const end={...idle(),side:'b',round:1}
  a.send({type:'edit',key:'rally',rev:claim.rev,value:end})
  const board=await a.next('edit','rallyScores')
  assert.deepEqual(await b.next('edit','rallyScores'),board)
  assert.equal(board.value.length,1)
  const [best]=board.value
  assert.deepEqual(best,{name:player.name,points:state.score,tag:player.actor.slice(-6),at:best.at})
  assert.ok(Number.isSafeInteger(best.at))
  const release=await a.next('edit','rally')
  assert.deepEqual(await b.next('edit','rally'),release)
  assert.deepEqual(release.value,{...end,a:state.score})
  assert.equal(release.rev,2)

  // Reconstruct the board from SQLite in another workerd instance.
  await stop()
  start()
  const restored=(await connect(observer)).welcome.state
  assert.deepEqual(restored.rallyScores.value,board.value)
  assert.deepEqual(restored.rally.value,release.value)
  console.log(JSON.stringify({gate:'S4.14',scope:'local workerd, synthetic signed profiles',
    transport:'WebSocket',webRTC:'absent',ticks:state.tick,batches,views,elapsedMs,
    points:state.score,observerBoard:true,restart:true}))
}finally{
  try{await stop()}finally{await rm(storage,{recursive:true,force:true})}
}
