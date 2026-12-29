// Usage from pkgs/id-explorer: node super/resume-smoke.mjs
// A fresh guest, real Chromium service worker and SQLite-backed SuperWorld.
// Only the isolated profile's offline motion points are changed by this test.
// All socket frames come from the real client and the local authority.
import {validateTrace,obstacleMap} from './world.mjs'
import assert from 'node:assert/strict'
import {mkdir,mkdtemp,readFile,rm} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {extname,join,resolve,sep} from 'node:path'
import {createRequire} from 'node:module'
import {fileURLToPath} from 'node:url'
import {setTimeout as sleep} from 'node:timers/promises'
import {chromium} from 'playwright-core'

if(process.argv.length!==2)throw Error('Usage: node super/resume-smoke.mjs')
const load=createRequire(import.meta.url)
function dependency(name) {
  try {return load(name)}
  catch(err) {
    if(err.code!=='MODULE_NOT_FOUND')throw err
    return createRequire(load.resolve('wrangler'))(name)
  }
}
const {build}=dependency('esbuild')
const {Miniflare,convertV4MiniflareOptions}=dependency('miniflare')
const root=fileURLToPath(new URL('../',import.meta.url)),output=resolve(root,'../../target/fleet-output')
const files=Object.create(null)
const types={'.mjs':'text/javascript','.js':'text/javascript','.css':'text/css','.html':'text/html'}
// Match release staging for both bundled modules and use the shipping cache
// manifest. Missing shell assets must fail the service worker installation.
// The store and account APIs are absent, exercising the real guest fallback.
async function asset(path) {
  if(Object.hasOwn(files,path))return
  const local=resolve(root,path.slice('/try/'.length))
  const type=types[extname(local)]
  if(!path.startsWith('/try/')||!local.startsWith(resolve(root)+sep)||!type)
    throw Error('Outside browser asset tree: '+path)
  if(path==='/try/super/marks.mjs'||path==='/try/graph/pack.mjs'){
    const result=await build({entryPoints:[local],bundle:true,minify:true,format:'esm',write:false})
    files[path]=[type,result.outputFiles[0].text]
    return
  }
  const source=await readFile(local,'utf8')
  files[path]=[type,source]
  if(type!=='text/javascript')return
  for(const match of source.matchAll(/(?:\bfrom\s*|\bimport\s*\(?\s*)['"](\.\.?\/[^'"]+?\.m?js)['"]/g)){
    await asset(new URL(match[1],'http://localhost'+path).pathname)
  }
}
for(const file of ['index.html','hotel.css','fixtures.css','main.mjs','sw.mjs'])await asset('/try/super/'+file)
const {outputFiles}=await build({
  stdin:{contents:`
    import {superRequest,SuperWorld} from './world.mjs'
    export {SuperWorld}
    const files=${JSON.stringify(files)}
    export default {
      fetch(request,env) {
        const path=new URL(request.url).pathname
        if(path==='/api/super/world')return superRequest(request,env)
        const pair=files[path==='/try/super/'?path+'index.html':path]
        if(!pair)return new Response('Unavailable',{status:404})
        return new Response(pair[1],{headers:{'Content-Type':pair[0]+'; charset=utf-8','Cache-Control':'no-store'}})
      }
    }
  `,sourcefile:'resume-entry.mjs',resolveDir:resolve(root,'super')},
  bundle:true,write:false,format:'esm',target:'es2022',platform:'browser'
})
await mkdir(output,{recursive:true})
const storage=await mkdtemp(join(tmpdir(),'super-resume-'))
const options={
  cf:{},resourcePersistencePath:storage,isolatedResourcePersistencePath:storage,durableObjectsPersist:storage,
  workers:[{
    name:'super-worker',
    modules:[{type:'ESModule',path:'resume-entry.mjs',contents:outputFiles[0].text}],
    compatibilityDate:'2026-10-01',
    durableObjects:{SUPER_WORLD:{className:'SuperWorld',useSQLite:true}}
  }]
}
const snapshot='super.guest.room.v1'
let mf,browser,page,context,stage='launch'
const sent=[],received=[],errors=[]
const position=()=>page.locator('#world').evaluate(el=>({x:+el.dataset.x,y:+el.dataset.y}))
const rounded=p=>({x:Math.round(p.x),y:Math.round(p.y)})
const endpoint=p=>({x:p.x,y:p.y,n:p.n})
const same=(a,b)=>a?.x===b.x&&a.y===b.y&&a.n===b.n
const read=()=>page.evaluate(k=>JSON.parse(localStorage.getItem(k)),snapshot)
const capture=name=>page.screenshot({path:join(output,'super-resume-'+name+'.png'),timeout:10000})
const press=name=>page.getByRole('button',{name,exact:true}).click()
const status=text=>page.locator('#status').filter({hasText:text}).waitFor()
const online=()=>status('Online · 1')
const offline=()=>status('Offline *')
const showRecovery=()=>page.getByRole('button',{name:'Go back online',exact:true}).waitFor()
const writes=()=>sent.filter(m=>m.type==='edit')
const traces=()=>sent.filter(m=>m.type==='pose'&&m.points.length)
const welcomeCount=()=>received.filter(m=>m.type==='welcome').length
const lastAck=()=>received.findLast(m=>m.type==='ack')
async function until(name,read,timeout=12000){
  const deadline=Date.now()+timeout
  while(Date.now()<deadline){
    assert.deepEqual(errors,[])
    const value=await read()
    if(value)return value
    await sleep(45)
  }
  throw Error('Timed out waiting for '+name)
}

async function walk(axis,target,tolerance=9) {
  // Stop in two stages. Keep the sprint away from doors and the final
  // handful of pixels to tolerate both 60 Hz and busy software rendering.
  for(let attempt=0;attempt<6;attempt++){
    const delta=target-(await position())[axis]
    if(Math.abs(delta)<=tolerance)return
    const d=Math.sign(delta),sprint=Math.abs(delta)>200
    const key=axis==='x'?(d<0?'ArrowLeft':'ArrowRight'):(d<0?'ArrowUp':'ArrowDown')
    const stop=target-d*(sprint?85:Math.floor(tolerance/2))
    if(sprint)await page.keyboard.down('Shift')
    await page.keyboard.down(key)
    try{
      await page.waitForFunction(([field,d,stop])=>{
        if(!document.querySelector('#recover').hidden)throw Error('Server rejected movement')
        return d*(Number(document.querySelector('#world').dataset[field])-stop)>=0
      },[axis,d,stop],{timeout:20000})
    }finally{
      await page.keyboard.up(key)
      if(sprint)await page.keyboard.up('Shift')
    }
  }
  throw Error('Guest missed '+axis+'='+target+' at '+JSON.stringify(await position()))
}

async function disconnect(){
  await context.setOffline(true)
  await offline()
  await page.waitForFunction(()=>!navigator.onLine)
}
async function reloadOffline(stop){
  const n=welcomeCount()
  const response=await page.reload({waitUntil:'domcontentloaded'})
  assert.ok(response?.fromServiceWorker()&&response.status()===200,'Offline shell did not come from Super worker')
  await offline()
  await page.waitForFunction(({x,y})=>{
    const p=document.querySelector('#world').dataset
    return !navigator.onLine&&+p.x===x&&+p.y===y
  },rounded(stop))
  assert.equal(welcomeCount(),n)
}
async function openDeck(){
  await page.locator('#hint').filter({hasText:'Cards'}).waitFor()
  await page.keyboard.press('x')
  await page.locator('#title').filter({hasText:'Table deck'}).waitFor()
  assert.equal(await page.locator('#content .card').innerText(),'♠','Expected a fresh shared deck')
}
async function warning(){
  await press('Go back online')
  const message=await page.locator('#content p').first().textContent()
  assert.match(message,/could not verify your path/i)
  assert.match(message,/position may return to your last online stop/i)
  assert.match(message,/local changes to shared objects will be replaced/i)
}
try{
  mf=new Miniflare(convertV4MiniflareOptions?convertV4MiniflareOptions(options):options)
  const service=new URL(await mf.ready)
  if(service.hostname==='0.0.0.0')service.hostname='127.0.0.1'
  assert.ok(['127.0.0.1','localhost','[::1]'].includes(service.hostname),'Expected local workerd')
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN||undefined,headless:true})
  context=await browser.newContext({viewport:{width:1152,height:760},serviceWorkers:'allow'})
  page=await context.newPage()
  page.setDefaultTimeout(18000)
  page.on('pageerror',e=>errors.push(e.name))
  page.on('websocket',socket=>{
    if(socket.url()!==service.origin.replace(/^http/,'ws')+'/api/super/world')return errors.push('Unexpected socket')
    socket.on('framesent',({payload})=>{
      const frame=JSON.parse(String(payload))
      // Do not retain guest secrets, names or messages in the diagnostics.
      sent.push({type:frame.type,key:frame.type==='edit'?frame.key:null,points:frame.points})
    })
    socket.on('framereceived',({payload})=>{
      const m=JSON.parse(String(payload))
      if(m.error)errors.push('Rejected '+m.type)
      if(m.type==='welcome')received.push({type:m.type,id:m.player.id,x:m.player.x,y:m.player.y,n:m.n})
      if(['recover','ack','edit'].includes(m.type))received.push(m)
    })
  })
  stage='guest admission and shell installation'
  await page.goto(new URL('/try/super/',service).href)
  await online()
  const actor=(await until('first welcome',()=>received.find(m=>m.type==='welcome'))).id
  assert.match(actor,/^g-[a-f0-9]{32}$/)
  await page.waitForFunction(()=>navigator.serviceWorker.controller?.scriptURL===location.origin+'/try/super/sw.mjs')
  stage='walk toward the card table and confirm an online checkpoint'
  await walk('y',3118,6)
  await walk('x',-920,7)
  const stop=await position()
  const approved=await until('checkpoint acknowledgment',()=>{
    const ack=lastAck()
    return ack&&Math.round(ack.x)===stop.x&&Math.round(ack.y)===stop.y&&ack
  })
  assert.ok(approved.n>0)

  stage='persist a provisional walk and reload without connectivity'
  await disconnect()
  await walk('x',-1044,7)
  const predicted=await position()
  const cache=await until('provisional tail on disk',async()=>{
    const data=await read(),tail=data?.motion?.points?.at(-1)
    return tail&&Math.round(tail.x)===predicted.x&&Math.round(tail.y)===predicted.y&&data
  })
  assert.ok(same(cache.anchor,approved))
  assert.equal(cache.motion.actor,actor)
  assert.equal(cache.motion.hold,false)
  assert.ok(cache.motion.points.length>=2)
  const tail=cache.motion.points.at(-1)
  await reloadOffline(tail)
  await capture('offline')
  stage='accept a valid trace exactly once'
  const start=traces().length
  await context.setOffline(false)
  await until('approval of the exact offline endpoint',()=>same(lastAck(),tail))
  await online()
  assert.equal(await page.locator('#recover').isVisible(),false)
  assert.deepEqual(traces().slice(start).map(m=>m.points),[cache.motion.points])
  const accepted=await read()
  assert.deepEqual(accepted.anchor,endpoint(tail))
  assert.deepEqual(accepted.motion.points,[])
  assert.equal(accepted.motion.hold,false)
  console.log('PASS · offline reload and exact receipt for',cache.motion.points.length,'real samples')

  stage='cross the reception wall in a test-only device snapshot'
  await disconnect()
  const anchor=accepted.anchor
  // End just east of the real stop, still within card-table reach. The
  // intermediate points cross the solid partition at y=2640 twice.
  const points=[2800,2580,2820,anchor.y].map((y,i)=>({
    x:anchor.x+(i===3?6:0),y,n:anchor.n+i+1,ms:1000,
  }))
  assert.ok(validateTrace(anchor,points,3000),'Fixture must pass the speed and timing checks')
  assert.equal(validateTrace(anchor,points,3000,obstacleMap((k,f)=>f)),null)
  // Inject after pagehide has committed the final checkpoint and before boot
  // reads it. Otherwise the old page can legitimately overwrite this fixture.
  await page.addInitScript(({key,points})=>{
    if(window.top!==window||sessionStorage.getItem("motion-fixture"))return
    sessionStorage.setItem("motion-fixture","1")
    if(navigator.onLine||!['127.0.0.1','localhost','[::1]'].includes(location.hostname))
      throw Error('Only an isolated offline guest may edit this snapshot')
    const data=JSON.parse(localStorage.getItem(key))
    if(!data.motion.actor.startsWith('g-')||data.motion.hold||data.motion.points.length)
      throw Error('Expected an empty guest tail')
    data.motion.points=points
    localStorage.setItem(key,JSON.stringify(data))
  },{key:snapshot,points})
  const disputed=points.at(-1)
  await reloadOffline(disputed)
  // Let the normal arrival notice finish before reconnecting. The worker
  // then has sufficient elapsed time even for the full disputed distance.
  await page.locator('#hint').filter({hasText:'Cards'}).waitFor()
  const before=traces().length
  await context.setOffline(false)
  stage='server refuses the disputed path'
  const correction=await until('real recovery frame',()=>received.find(m=>m.type==='recover'))
  assert.deepEqual(endpoint(correction),anchor)
  await showRecovery()
  await offline()
  assert.deepEqual(traces().slice(before).map(m=>m.points),[points])
  const held=await read()
  assert.equal(held.motion.hold,true)
  assert.deepEqual(held.motion.points,[])
  assert.deepEqual(held.anchor,anchor)
  await warning()
  await capture('warning')
  stage='decline recovery and keep draft edits local'
  await press('Stay offline')
  await offline()
  await showRecovery()
  assert.deepEqual(await position(),rounded(disputed))
  // A replacement socket must stay local even after welcome. Check both
  // the live hold and the device snapshot before allowing local edits.
  const previous=welcomeCount()
  await disconnect()
  await context.setOffline(false)
  await until('new welcome while recovery is held',()=>welcomeCount()>previous)
  await offline()
  await showRecovery()
  assert.equal((await read()).motion.hold,true)
  assert.deepEqual(await position(),rounded(disputed))
  await openDeck()
  await press('Shuffle')
  await page.waitForFunction(()=>document.querySelector('#content .card')?.textContent.length>1)
  await capture('local-deck')
  await page.locator('#exit').click()
  await page.locator('#talk').click()
  await page.locator('#compose input').fill('Offline draft')
  await page.locator('#compose input').press('Enter')
  const sendError=page.locator('#compose [role=alert]')
  await sendError.filter({hasText:'message not sent'}).waitFor()
  assert.equal(await page.locator('#compose input').inputValue(),'Offline draft')
  await page.locator('#cancel').click()
  await page.locator('#talk').click()
  assert.equal(await page.locator('#compose input').inputValue(),'')
  assert.equal(await sendError.isVisible(),false)
  await page.locator('#cancel').click()
  assert.equal(sent.some(m=>m.type==='chat'),false)
  assert.equal(writes().length,0)
  assert.equal((await read()).motion.hold,true)
  assert.deepEqual(await position(),rounded(disputed))
  console.log('PASS · rejected wall crossing, warning, Stay offline and no public writes')

  stage='explicit consent restores the authoritative anchor and state'
  await warning()
  await press('Return online')
  await online()
  assert.equal(await page.locator('#recover').isVisible(),false)
  assert.deepEqual(await position(),rounded(anchor))
  const final=await read()
  assert.deepEqual(final.anchor,anchor)
  assert.equal(final.motion.hold,false)
  assert.deepEqual(final.motion.points,[])
  assert.equal(writes().length,0,'Do not upload the discarded local edit')
  assert.equal(traces().length,before+1,'Do not replay a disputed route')
  assert.equal(welcomeCount(),4)
  assert.ok(received.filter(m=>m.type==='welcome').every(m=>m.id===actor))
  await openDeck()
  await press('Shuffle')
  const commit=await until('new shared edit accepted',()=>received.find(m=>m.type==='edit'&&m.key==='cards'))
  assert.equal(commit.rev,1)
  assert.equal(commit.value.index,1)
  assert.deepEqual(writes().map(m=>m.key),['cards'])
  assert.equal(sent.some(m=>m.type==='chat'),false)
  assert.deepEqual(errors,[])
  await capture('confirmed')
  console.log('PASS · original checkpoint restored, draft discarded, first deliberate shared edit at revision 1')
}catch(error){
  console.error('FAIL ·',stage,{errors,welcomes:welcomeCount(),traces:traces().length,edits:writes().length})
  if(page&&!page.isClosed()){
    console.error('Last HUD',await page.evaluate(()=>['status','room','hint','title'].map(id=>document.getElementById(id)?.textContent)).catch(()=>null),
      await position().catch(()=>null))
    await capture('failure').catch(()=>{})
  }
  throw error
}finally{
  await browser?.close()
  await mf?.dispose()
  await rm(storage,{recursive:true,force:true})
}
