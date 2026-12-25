// Usage from pkgs/id-explorer: node super/places-workerd.mjs (no arguments).
// Exercise the bundled Worker and SQLite DO locally inside workerd on a Fleet runner.
// The synthetic signed-in visitors can never connect to a public world.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {setTimeout as sleep} from 'node:timers/promises'
import {mkdtemp,rm} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {createRequire} from 'node:module'
import {fileURLToPath} from 'node:url'

if(process.argv.length!==2) throw new Error('Usage: node super/places-workerd.mjs')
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
    export default {fetch(request,env) {return superRequest(request,env,request.headers.get("X-Fixture-Profile"))}}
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
const {createHash}=await import('node:crypto')
const id=n=>'u-'+String(n).repeat(64)
const actor=n=>'u-'+createHash('sha256').update('super:'+id(n)).digest('hex').slice(0,32)
const home=actor(1)
const sockets=new Set()
let mf=create()
async function wait(label,ready){
  const end=performance.now()+8000
  while(performance.now()<end) {
    if(ready())return
    await sleep(5)
  }
  throw Error('Timeout waiting for '+label)
}
// The synthetic identity header exists only in the in-process fixture above.
// Every connected visitor is a legitimate owner, allow-listed or invited guest.
async function connect(n,place,invite){
  const response=await mf.dispatchFetch(origin+'/api/super/world'+(place?'?place='+place:''),{
    headers:{Origin:origin,Upgrade:'websocket','X-Fixture-Profile':id(n),'X-Super-Actor':'untrusted'}
  })
  assert.equal(response.status,101)
  const ws=response.webSocket
  const packets=[]
  const send=m=>ws.send(JSON.stringify(m))
  const result={ws,send,packets}
  sockets.add(ws)
  ws.addEventListener('message',e=>packets.push(JSON.parse(e.data)))
  ws.addEventListener('close',e=>{result.code=e.code;sockets.delete(ws)})
  ws.accept()
  send({type:'hi',expected:actor(n),key:randomUUID(),place,invite,batch:1,name:'Scout '+n})
  await wait('admission',()=>packets.some(m=>m.type==='ack'))
  const welcome=result.welcome=packets[0]
  assert.equal(welcome.type,'welcome')
  assert.equal(welcome.player.id,actor(n))
  assert.equal(welcome.place?.owner,place)
  return result
}
async function dispose(){
  for(const ws of sockets)try{ws.close(1000,'finished')}catch{}
  sockets.clear()
  await mf?.dispose()
}
try{
  const official=await connect(1)
  const room=await connect(1,home)
  assert.equal(room.welcome.place.public,false)
  assert.equal(room.welcome.place.rev,0)
  const command=async(op,rev,fields={})=>{
    const request=rev+1
    room.send({type:'place',op,request,rev,...fields})
    const reply=()=>room.packets.find(m=>m.type==='place'&&m.request===request)
    await wait(op,reply)
    assert.equal(reply().error,undefined)
    assert.equal(reply().place.rev,request)
    return reply()
  }
  await command('configure',0,{public:false,name:'The Loft',allow:[actor(2)],block:[]})
  const friend=await connect(2,home)
  const rotated=await command('rotate',1)
  assert.match(rotated.invite,/^[a-f0-9]{64}$/)
  const guest=await connect(3,home,rotated.invite)
  assert.equal(guest.welcome.people.length,2)
  const {x,y}=room.welcome.player
  room.send({type:'pose',points:[{x:x+1,y,n:1,ms:150}]})
  await wait('position receipt',()=>room.packets.some(p=>p.type==='ack'&&p.n===1))
  await command('revoke',2)
  await wait('expired invitation',()=>guest.code===4004)
  room.send({type:'chat',text:'The kettle is on'})
  await wait('member chat',()=>friend.packets.some(p=>p.type==='chat'))
  assert.ok(!guest.packets.some(m=>m.type==='chat'))
  assert.ok(!official.packets.some(m=>['pose','poses','place','chat'].includes(m.type)))
  for(const client of [guest,friend]){
    for(const packet of client.packets) {
      assert.ok(!JSON.stringify(packet).includes(rotated.invite))
      if(packet.place)assert.deepEqual(Object.keys(packet.place).sort(),['name','owner','public','rev'])
    }
  }
  await dispose()
  mf=create()
  const recovered=await connect(1,home)
  assert.equal(recovered.welcome.player.x,x+1)
  assert.equal(recovered.welcome.place.name,'The Loft')
  assert.equal(recovered.welcome.place.invited,false)
  assert.deepEqual(recovered.welcome.place.allow,[actor(2)])
  const fresh=await connect(1)
  assert.equal(fresh.welcome.player.x,x)
  console.log('PASS · official isolation, ownership, allow, invite, rotation, eviction, private metadata and durable restart')
}finally{
  await dispose()
  await rm(storage,{recursive:true,force:true})
}
