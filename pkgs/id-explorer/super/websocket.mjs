// Usage from pkgs/id-explorer: node super/websocket.mjs (no arguments).
// Exercise the bundled Worker and SQLite DO locally inside workerd on a Fleet runner.
// The two synthetic visitors can never connect to a public world.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {setTimeout as sleep} from 'node:timers/promises'
import {mkdtemp,rm} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {createRequire} from 'node:module'
import {fileURLToPath} from 'node:url'

if(process.argv.length!==2) throw new Error('Usage: node super/websocket.mjs')
const load=createRequire(import.meta.url)
function dependency(name) {
  try {return load(name)}
  catch(err) {
    if(err.code!=='MODULE_NOT_FOUND') throw err
    return createRequire(load.resolve('wrangler'))(name)
  }
}
const {build}=dependency('esbuild')
const {Miniflare,convertV4MiniflareOptions}=dependency('miniflare')
const {outputFiles}=await build({
  stdin:{contents:`
    import {superRequest,SuperWorld} from './world.mjs'
    export {SuperWorld}
    export default {fetch(request,env) {return superRequest(request,env)}}
  `,sourcefile:'world-entry.mjs',resolveDir:fileURLToPath(new URL('.',import.meta.url))},
  bundle:true,write:false,format:'esm',target:'es2022',platform:'browser'
})
const storage=await mkdtemp(join(tmpdir(),'super-room-'))
function create() {
  const options={
    cf:{},resourcePersistencePath:storage,isolatedResourcePersistencePath:storage,durableObjectsPersist:storage,
    workers:[{
      name:'super-worker',
      modules:[{type:'ESModule',path:'world-entry.mjs',contents:outputFiles[0].text}],
      compatibilityDate:'2026-10-01',
      durableObjects:{SUPER_WORLD:{className:'SuperWorld',useSQLite:true}}
    }]
  }
  return new Miniflare(convertV4MiniflareOptions?convertV4MiniflareOptions(options):options)
}
const origin='http://localhost'
const upgrade=(mf,from=origin)=>mf.dispatchFetch(origin+'/api/super/world',{
  headers:{Origin:from,Upgrade:'websocket','X-Super-Actor':'forged'}
})
const sockets=new Set()
async function joinGuest(mf,key,name) {
  const res=await upgrade(mf)
  if(res.status!==101) throw Error('Upgrade failed '+res.status+' '+await res.text())
  const ws=res.webSocket
  assert.ok(ws)
  sockets.add(ws)
  const queue=[],waiting=[]
  ws.addEventListener('message',event=>{
    const packet=JSON.parse(event.data)
    const i=waiting.findIndex(item=>item.type===packet.type)
    if(i<0) queue.push(packet)
    else waiting.splice(i,1)[0].receive(packet)
  })
  ws.addEventListener('close',event=>{
    sockets.delete(ws)
    for(const item of waiting.splice(0)) item.fail(Error(name+' closed '+event.code))
  })
  function next(type) {
    const i=queue.findIndex(packet=>packet.type===type)
    if(i>=0) return Promise.resolve(queue.splice(i,1)[0])
    return new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>reject(Error(name+' timed out awaiting '+type)),5000)
      waiting.push({type,receive(value){clearTimeout(timer);resolve(value)},fail(error){clearTimeout(timer);reject(error)}})
    })
  }
  const send=msg=>ws.send(JSON.stringify(msg))
  ws.accept()
  send({type:'hi',key,name,id:'forged',color:'#aabbcc'})
  const welcome=await next('welcome')
  await next('ack')
  assert.match(welcome.player.id,/^g-[a-f0-9]{32}$/)
  return {ws,send,next,welcome}
}

let mf
async function dispose() {
  for(const ws of sockets) {
    try {ws.close(1000,'finished')} catch { /* closing */ }
  }
  sockets.clear()
  await mf?.dispose()
  mf=null
}
try {
  mf=create()
  const cross=await upgrade(mf,'https://elsewhere.invalid')
  assert.equal(cross.status,403)
  await cross.text()
  const key=randomUUID()
  const a=await joinGuest(mf,key,'One')
  const b=await joinGuest(mf,randomUUID(),'Two')
  const id=a.welcome.player.id
  assert.notEqual(id,b.welcome.player.id)
  assert.equal(b.welcome.people[0].id,id)
  assert.equal((await a.next('pose')).player.id,b.welcome.player.id)

  // Oracle: server binds identity, echoes text and fans it out exactly once.
  a.send({type:'chat',text:'Meet at the desk'})
  const own=await a.next('chat')
  assert.equal(own.player.id,id)
  assert.equal(own.text,'Meet at the desk')
  assert.deepEqual(await b.next('chat'),own)

  // Oracle: the reception desk has no remote access to the service room.
  a.send({type:'edit',key:'fridge',rev:0,value:{open:true}})
  const denied=await a.next('edit')
  assert.equal(denied.rev,0)
  assert.equal(denied.error,'Move closer to the fixture')

  // Walk from (-550,2950) to the east edge of the reception card table.
  // Two seconds of real time fund the unmodified server's movement budget.
  const start=a.welcome.player
  const points=Array.from({length:12},(_,i)=>({
    x:start.x-40*(i+1),y:start.y+14*(i+1),n:i+1,ms:166
  }))
  await sleep(2000)
  for(const guest of [a,b])guest.send({type:'pose',name:guest.welcome.player.name,points})
  const {x,y,n}=points.at(-1)
  for(const guest of [a,b]){
    assert.equal((await guest.next('ack')).n,n)
    assert.equal((await guest.next('pose')).player.x,x)
  }
  // Oracle: one accepted revision, one conflict carrying the winning value.
  const deck=Array.from({length:52},(_,i)=>i)
  a.send({type:'edit',key:'cards',rev:0,value:{deck,index:1}})
  const edit=await a.next('edit')
  assert.equal(edit.rev,1)
  assert.deepEqual(await b.next('edit'),edit)
  b.send({type:'edit',key:'cards',rev:0,value:{deck,index:2}})
  const conflict=await b.next('edit')
  assert.equal(conflict.error,'Changed by another player')
  assert.equal(conflict.value.index,1)

  // Start a real server turn. Guests play but cannot claim public ranks.
  const until=Date.now()+38000
  const claim={a:0,b:0,side:'a',turn:id,until,round:0}
  a.send({type:'edit',key:'rally',rev:0,value:claim})
  const turn=await a.next('edit')
  assert.equal(turn.rev,1)
  assert.deepEqual(await b.next('edit'),turn)
  const input={type:'rally-input',tick:0,until,controls:Array(15).fill(-2),paused:false,share:true}
  b.send(input)
  await b.next('rally-error')
  a.send(input)
  // Oracle: peers see legal motion and the spectator view. Invalid motion returns
  // the last committed location and must leave the durable anchor unchanged.
  a.send({type:'pose',name:'One',game:'rally',view:'[1]',points:[{x:x+20,y,n:n+1,ms:150}]})
  const ack=await a.next('ack')
  assert.equal(ack.x,x+20)
  const peer=(await b.next('pose')).player
  assert.equal(peer.x,ack.x)
  assert.deepEqual(JSON.parse(peer.view).slice(0,3),[1,17,15])
  a.send({type:'edit',key:'rally',rev:1,value:{a:99999,b:0,turn:'',until:0,side:'b',round:1}})
  const handoff=await a.next('edit')
  assert.equal(handoff.value.a,0)
  assert.equal(handoff.value.side,'b')
  assert.deepEqual(await b.next('edit'),handoff)
  a.send({type:'pose',points:[{x:x+1000,y,n:n+2,ms:150}]})
  assert.equal((await a.next('recover')).x,ack.x)
  const samples=[]
  for(let i=0;i<16;i++) {
    const start=performance.now()
    b.send({type:'ping'})
    await b.next('pong')
    samples.push(performance.now()-start)
  }
  samples.sort((a,b)=>a-b)
  console.log(JSON.stringify({scope:'local workerd socket, ping/pong only',unit:'ms',
    samples:samples.length,p50:samples[7],p95:samples[15]}))
  b.ws.close(1000,'leaving')
  assert.equal((await a.next('leave')).id,b.welcome.player.id)

  // Oracle: storage survives a fresh workerd process over the same temp directory.
  await dispose()
  mf=create()
  const returning=await joinGuest(mf,key,'Return')
  assert.equal(returning.welcome.player.id,id)
  assert.equal(returning.welcome.player.x,ack.x)
  assert.equal(returning.welcome.state.fridge,undefined)
  assert.equal(returning.welcome.state.cards.value.index,1)
  assert.equal(returning.welcome.state.cards.rev,1)
  assert.deepEqual(returning.welcome.state.rallyScores.value,[])
  assert.equal(returning.welcome.state.rally.value.side,'b')
  assert.deepEqual(returning.welcome.people,[])
  console.log('PASS · two visitors, chat, spectator view, revision contention, rejected motion, departure and SQLite restart')
} finally {
  await dispose()
  await rm(storage,{recursive:true,force:true})
}
