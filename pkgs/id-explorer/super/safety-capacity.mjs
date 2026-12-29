// From pkgs/id-explorer run node super/safety-capacity.mjs. No arguments.
// #27767 oracle: identical ceilings and expiry in SQLite and workerd.
// No public network or deployment. Timings describe only these fixtures.
import assert from 'node:assert/strict'
import {DatabaseSync} from 'node:sqlite'
import {createRequire} from 'node:module'
import {fileURLToPath} from 'node:url'
import {mkdtemp,rm} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {build} from 'esbuild'
import {capacityFixture} from './safety-capacity-fixture.mjs'

if(process.argv.length!==2)throw Error('Unexpected argument: '+process.argv[2])
const load=createRequire(import.meta.url)
const {Miniflare,convertV4MiniflareOptions}=createRequire(load.resolve('wrangler'))('miniflare')
function report(scope,samples){
  samples.sort((a,b)=>a-b)
  const p=q=>Number(samples[Math.ceil(samples.length*q)-1].toFixed(3))
  console.log(JSON.stringify({scope,unit:'ms',samples:samples.length,p50:p(.5),p95:p(.95),p99:p(.99)}))
}
const db=new DatabaseSync(':memory:')
try{
  const fixture=capacityFixture({exec:(q,...args)=>db.prepare(q).all(...args)})
  const samples=[]
  for(let i=0;i<1050;i++){
    const start=performance.now()
    assert.equal(fixture.read(),48)
    if(i>=50)samples.push(performance.now()-start)
  }
  report('node:sqlite list + reciprocal exclusion + spam gate',samples)
  assert.equal(fixture.expire(),'cleared')
}finally{db.close()}

const {outputFiles}=await build({
  stdin:{contents:`
    import {capacityFixture} from './safety-capacity-fixture.mjs'
    export class Room {
      constructor(ctx){this.fixture=capacityFixture(ctx.storage.sql)}
      fetch(req){return Response.json(new URL(req.url).pathname==='/expire'?this.fixture.expire():this.fixture.read())}
    }
    export default {fetch(req,env){
      const room=env.ROOMS.get(env.ROOMS.idFromName(new URL(req.url).searchParams.get('room')))
      return room.fetch(req)
    }}`,sourcefile:'safety-entry.mjs',resolveDir:fileURLToPath(new URL('.',import.meta.url))},
  bundle:true,write:false,format:'esm',target:'es2022',platform:'browser'
})
const storage=await mkdtemp(join(tmpdir(),'super-safety-'))
let mf
try{
  const options={
    cf:{},resourcePersistencePath:storage,isolatedResourcePersistencePath:storage,durableObjectsPersist:storage,
    workers:[{
      name:'safety-worker',modules:[{type:'ESModule',path:'safety-entry.mjs',contents:outputFiles[0].text}],
      compatibilityDate:'2026-10-01',durableObjects:{ROOMS:{className:'Room',useSQLite:true}}
    }]
  }
  mf=new Miniflare(convertV4MiniflareOptions?convertV4MiniflareOptions(options):options)
  async function invoke(room,op,expected){
    const response=await mf.dispatchFetch('http://localhost/'+op+'?room='+room)
    assert.equal(response.status,200)
    assert.equal(await response.json(),expected)
  }
  // Ten independent fixtures, not a single partitioned room.
  const rooms=Array.from({length:10},(_,i)=>i)
  for(const room of rooms)await invoke(room,'read',48)
  const samples=[]
  for(let i=0;i<100;i++){
    const start=performance.now()
    await invoke(i%rooms.length,'read',48)
    samples.push(performance.now()-start)
  }
  report('workerd loopback + DO list + reciprocal exclusion + spam gate',samples)
  for(const room of rooms)await invoke(room,'expire','cleared')
  console.log('PASS · 10 isolated rooms, 40960 blocks, 10240 reports, 256-row expiry batches')
}finally{
  await mf?.dispose()
  await rm(storage,{recursive:true,force:true})
}
