// Usage from pkgs/id-explorer: node super/prop-smoke.mjs (no arguments).
// Oracle: two actual Chromium contexts exercise the shipping UI and the
// SQLite-backed SuperWorld over browser WebSockets. Observe frames only.
// Never inject network responses, synthetic sessions, poses, or game state.
import assert from 'node:assert/strict'
import {mkdir,mkdtemp,readFile,rm} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {extname,join,resolve,sep} from 'node:path'
import {createRequire} from 'node:module'
import {fileURLToPath} from 'node:url'
import {setTimeout as sleep} from 'node:timers/promises'
import {chromium} from 'playwright-core'

if(process.argv.length!==2)throw Error('Usage: node super/prop-smoke.mjs')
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
// Collect only the browser entrypoint and its local imports. Serve the original
// ES modules directly. The store and private account APIs are absent, so the
// normal guest fallback runs. The shared world route is live in this process.
async function asset(path) {
  if(Object.hasOwn(files,path))return
  const local=resolve(root,path.slice('/try/'.length))
  const type=types[extname(local)]
  if(!path.startsWith('/try/')||!local.startsWith(resolve(root)+sep)||!type)
    throw Error('Outside browser asset tree: '+path)
  const source=await readFile(local,'utf8')
  files[path]=[type,source]
  if(type!=='text/javascript')return
  for(const match of source.matchAll(/(?:\bfrom\s*|\bimport\s*\(?\s*)['"](\.\.?\/[^'"]+?\.m?js)['"]/g)){
    await asset(new URL(match[1],'http://localhost'+path).pathname)
  }
}
for(const file of ['index.html','hotel.css','fixtures.css','main.mjs'])await asset('/try/super/'+file)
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
        return new Response(pair[1],{headers:{'Content-Type':pair[0]+'; charset=utf-8'}})
      }
    }
  `,sourcefile:'online-entry.mjs',resolveDir:resolve(root,'super')},
  bundle:true,write:false,format:'esm',target:'es2022',platform:'browser'
})
await mkdir(output,{recursive:true})
const storage=await mkdtemp(join(tmpdir(),'super-props-'))
const options={
  cf:{},resourcePersistencePath:storage,isolatedResourcePersistencePath:storage,durableObjectsPersist:storage,
  workers:[{
    name:'super-worker',
    modules:[{type:'ESModule',path:'online-entry.mjs',contents:outputFiles[0].text}],
    compatibilityDate:'2026-10-01',
    durableObjects:{SUPER_WORLD:{className:'SuperWorld',useSQLite:true}}
  }]
}
let mf,browser,url
const clients=[],errors=[]
const position=page=>page.locator('#world').evaluate(el=>({x:+el.dataset.x,y:+el.dataset.y}))
const capture=(page,name)=>page.screenshot({path:join(output,'super-props-'+name+'.png'),timeout:10000})
const count=(page,n)=>page.locator('#status').filter({hasText:'Online · '+n}).waitFor()
async function until(description,read,timeout=8000) {
  const end=Date.now()+timeout
  while(Date.now()<end) {
    assert.deepEqual(errors,[])
    const data=read()
    if(data)return data
    await sleep(40)
  }
  throw Error('Timed out waiting for '+description)
}

// Observe independent copies of each accepted revision, then check the
// receiving UI. A local optimistic draw alone cannot satisfy these oracles.
async function visitor(name,mobile) {
  const context=await browser.newContext({
    viewport:mobile?{width:390,height:844}:{width:1152,height:760},
    hasTouch:mobile,isMobile:mobile,serviceWorkers:'block',reducedMotion:'no-preference'
  })
  const page=await context.newPage()
  page.setDefaultTimeout(15000)
  const user={name,page,mobile,poolWrites:0,welcomes:[],edits:[],positions:new Map()}
  clients.push(user)
  page.on('pageerror',e=>errors.push(name+' '+e.message))
  page.on('websocket',ws=>{
    if(!ws.url().endsWith('/api/super/world'))return
    ws.on('framesent',({payload})=>{
      const m=JSON.parse(String(payload))
      if(m.type==='edit'&&m.key==='pool')user.poolWrites++
      if(m.type==='edit')console.log(name,'sent',m.key,m.value?.shot?'shot':m.value?.history?.at(-1)?.kind??'edit')
    })
    ws.on('framereceived',({payload})=>{
      const m=JSON.parse(String(payload))
      if(m.type==='welcome')user.welcomes.push(m)
      if(m.type==='ack')user.ack=m
      if(m.type==='edit')user.edits.push(m)
      if(m.type==='pose')user.positions.set(m.player.id,m.player)
      if(m.type==='poses')for(const p of m.players)user.positions.set(p.id,p)
      if(m.type==='recover'||m.error)errors.push(name+' '+JSON.stringify(m))
    })
  })
  await page.goto(url)
  user.id=(await until(name+' guest welcome',()=>user.welcomes[0])).player.id
  assert.match(user.id,/^g-[a-f0-9]{32}$/)
  await page.locator('#status').filter({hasText:'Online'}).waitFor()
  assert.deepEqual(await position(page),{x:-550,y:2950})
  return user
}
const both=fn=>Promise.all(clients.map(fn))
const button=(u,label)=>u.page.locator('#panel').getByRole('button',{name:label,exact:true})
const press=(u,target)=>u.mobile?target.tap():target.click()
const click=(u,label)=>press(u,button(u,label))
const hint=(u,text)=>u.page.locator('#hint').filter({hasText:text}).waitFor()
const close=u=>press(u,u.page.locator('#exit'))
async function enter(u,label,title) {
  await hint(u,label)
  const {page}=u,stop=await position(page)
  await until(u.name+' authoritative stop near '+title,()=>u.ack&&
    Math.round(u.ack.x)===stop.x&&Math.round(u.ack.y)===stop.y)
  if(u.mobile)await page.locator('#act').tap()
  else await page.keyboard.press('x')
  await page.locator('#panel[open]').waitFor()
  assert.equal(await page.locator('#title').innerText(),title)
  assert.equal(await page.locator('#panel').evaluate(el=>el.scrollWidth<=el.clientWidth+1),true,'Overflow at '+title)
  console.log(u.name,title,stop)
}
async function walk(u,axis,target,tolerance=9) {
  // Walk without sprint momentum to stop reliably near seats and props.
  const {page}=u
  for(let attempt=0;attempt<6;attempt++){
    const delta=target-(await position(page))[axis]
    if(Math.abs(delta)<=tolerance)return
    const d=Math.sign(delta)
    const key=axis==='x'?(d<0?'ArrowLeft':'ArrowRight'):(d<0?'ArrowUp':'ArrowDown')
    const stop=target-d*Math.floor(tolerance/2)
    await page.keyboard.down(key)
    try{
      await page.waitForFunction(([field,d,stop])=>{
        if(!document.querySelector('#recover').hidden)throw Error('Server rejected movement')
        return d*(Number(document.querySelector('#world').dataset[field])-stop)>=0
      },[axis,d,stop],{timeout:30000})
    }finally{
      await page.keyboard.up(key)
    }
  }
  throw Error(u.name+' missed '+axis+'='+target+' at '+JSON.stringify(await position(page)))
}
const route=async(u,steps)=>{for(const args of steps)await walk(u,...args)}
const latest=new Map()
async function edit(key,action){
  const rev=(latest.get(key)?.rev??0)+1
  await action()
  const [first,second]=await both(u=>until(u.name+' '+key+' revision '+rev,
    ()=>u.edits.find(m=>m.key===key&&m.rev===rev)))
  assert.deepEqual(first,second)
  latest.set(key,first)
  return first.value
}
async function deck(desktop,phone) {
  await both(async u=>{
    await route(u,[['y',3118,6],['x',-1044,7]])
    await enter(u,'Cards','Table deck')
    assert.equal(await u.page.locator('#content .card').innerText(),'♠')
  })
  const card=n=>'A23456789TJQK'[n%13]+'♠♥♦♣'[Math.floor(n/13)]
  const first=await edit('cards',()=>click(phone,'Shuffle'))
  assert.equal(first.index,1)
  assert.deepEqual([...first.deck].sort((a,b)=>a-b),Array.from({length:52},(_,i)=>i))
  await both(u=>u.page.locator('.card').filter({hasText:card(first.deck[0])}).waitFor())
  const second=await edit('cards',()=>click(desktop,'Draw'))
  assert.deepEqual(second,{deck:first.deck,index:2})
  await both(u=>u.page.locator('.card').filter({hasText:card(first.deck[1])}).waitFor())
  await capture(phone.page,'deck')
  await both(close)
}
const table=u=>u.page.locator('.br-pool canvas')
async function ballVisible(u,[x,y]){
  await u.page.waitForFunction(([x,y])=>{
    const c=document.querySelector('.br-pool canvas')
    const [u,v]=c.height>c.width?[424-y,x]:[x,y]
    const [r,g,b]=c.getContext('2d').getImageData(Math.round(u*2),Math.round(v*2),1,1).data
    return r>200&&g>200&&b>180
  },[x,y])
}
async function pool(desktop,phone){
  await both(async u=>{
    // Clear the card chairs, then use Hall east of the reception partition.
    await route(u,[['x',-788,6],['y',3250],['x',928],['y',2230],['x',-788,6],['y',1310,14],['x',426,10]])
    await enter(u,'Pool','Pool')
    // In portrait the action button overlaps Strike in the new dialog.
    // One tap to open the table must leave the starting layout intact.
    assert.equal(u.poolWrites,0,'opening pool must not strike the cue')
    assert.equal(u.edits.filter(m=>m.key==='pool').length,0)
    await ballVisible(u,[190,190])
  })
  await click(phone,'Edit')
  assert.equal(await button(phone,'Done').getAttribute('aria-pressed'),'true')
  assert.equal(await phone.page.locator('[data-hit]').isVisible(),false)
  const selector=phone.page.getByLabel('Ball',{exact:true})
  assert.equal(await selector.locator('option').count(),16)
  const felt=table(phone), box=await felt.boundingBox()
  assert.ok(box.height>box.width)
  // A tap on empty felt relocates the selected cue in portrait coordinates.
  const point={x:box.width*(1-126/424),y:box.height*240/680}
  let state=await edit('pool',()=>felt.tap({position:point}))
  const [x,y]=state.balls[0]
  assert.ok(Math.hypot(x-240,y-126)<4)
  await ballVisible(desktop,state.balls[0])
  state=await edit('pool',()=>felt.press('ArrowDown'))
  assert.deepEqual(state.balls[0],[x+6,y])
  await ballVisible(desktop,state.balls[0])
  await selector.selectOption('1')
  state=await edit('pool',()=>felt.tap({position:{x:box.width/2,y:box.height/2}}))
  assert.ok(Math.hypot(state.balls[1][0]-340,state.balls[1][1]-212)<4)
  await capture(phone.page,'edit')
  const rack=await edit('pool',()=>click(phone,'Rack'))
  assert.equal(rack.racked,true)
  assert.deepEqual(rack.balls[0],[190,190])
  assert.deepEqual(rack.balls[1],[470,190])
  await both(u=>u.page.locator('[data-rack]:enabled').waitFor())
  await click(phone,'Done')
  const power=desktop.page.getByRole('slider',{name:'Power'})
  await power.press('ArrowLeft')
  assert.equal(await power.inputValue(),'84')
  const shot=await edit('pool',()=>click(desktop,'Strike'))
  assert.equal(shot.shot.power,.84)
  assert.deepEqual(shot.shot.from,rack.balls)
  assert.notDeepEqual(shot.balls,rack.balls)
  // Close while the other person continues watching, then re-enter.
  await close(desktop)
  await enter(desktop,'Pool','Pool')
  await ballVisible(desktop,shot.balls[0])
  await phone.page.locator('[data-hit]:enabled').waitFor()
  await ballVisible(phone,shot.balls[0])
  await capture(desktop.page,'break')
  await both(close)
}
const tile=(u,coord)=>u.page.locator('.br-board [data-coord="'+coord+'"]')
async function seated(u,other,title){
  await enter(u,'Sit',title)
  await until(u.name+' sitting at '+title,()=>other.positions.get(u.id)?.emote==='sit')
}
async function stand(u) {
  await close(u)
  await hint(u,'Stand')
  // X reopens the activity. Leave the chair by moving into the west aisle.
  await walk(u,'x',(await position(u.page)).x-12,5)
  await hint(u,'Sit')
}
async function chess(desktop,phone) {
  await both(async u=>{
    // One guest sits at each side. The table itself also opens chess, so
    // verify that the other browser actually saw the guest sit.
    await route(u,[['y',u.mobile?1612:1468,5],['x',507,5]])
    await seated(u,u.mobile?desktop:phone,'Chess')
    assert.equal(await u.page.locator('.br-board button').count(),64)
    assert.equal(await u.page.locator('.br-board button').first().getAttribute('data-coord'),u.mobile?'a8':'h1')
  })
  const page=desktop.page
  await tile(desktop,'e2').press('Enter')
  assert.equal(await tile(desktop,'e2').getAttribute('aria-pressed'),'true')
  assert.match(await tile(desktop,'e4').getAttribute('aria-label'),/move here/)
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('ArrowDown')
  assert.equal(await page.locator('.br-board button:focus').getAttribute('data-coord'),'e4')
  const first=await edit('chess',()=>page.keyboard.press('Enter'))
  assert.deepEqual(first.chess.last,[52,36])
  assert.equal(first.chess.turn,'b')
  await phone.page.locator('.br-chess output').filter({hasText:'Black to play'}).waitFor()
  // Each seat keeps its viewpoint when the shared table switches games.
  const checkers=await edit('chess',()=>click(phone,'Flip table to checkers'))
  assert.equal(checkers.mode,'checkers')
  assert.deepEqual(checkers.chess,first.chess)
  await both(u=>button(u,'Flip table to chess').waitFor())
  const restored=await edit('chess',()=>click(desktop,'Flip table to chess'))
  assert.equal(restored.mode,'chess')
  assert.deepEqual(restored.chess,first.chess)
  await both(async u=>{
    await button(u,'Flip table to checkers').waitFor()
    await u.page.waitForFunction(()=>!document.querySelector('.br-board').getAnimations().length)
    assert.equal(await u.page.locator('.br-board button').first().getAttribute('data-coord'),u.mobile?'a8':'h1')
    assert.equal(await tile(u,'e4').getAttribute('aria-label'),'e4 White Pawn')
    assert.equal(await tile(u,'e2').getAttribute('aria-label'),'e2 empty')
  })
  await click(phone,'New game')
  await button(phone,'Reset board?').waitFor()
  // Selecting a piece cancels reset and keeps the seat orientation.
  await tile(phone,'e7').tap()
  await button(phone,'New game').waitFor()
  const reply=await edit('chess',()=>tile(phone,'e5').tap())
  assert.deepEqual(reply.chess.last,[12,28])
  assert.equal(reply.mode,'chess')
  await page.locator('.br-chess output').filter({hasText:'White to play'}).waitFor()
  assert.equal(await tile(desktop,'e5').getAttribute('aria-label'),'e5 Black Pawn')
  await capture(phone.page,'chess')
  await both(stand)
}
async function kitchen(desktop,phone) {
  await both(async u=>{
    await route(u,[['x',450],['y',1680],['x',446],['y',1715]])
    await enter(u,'Fridge','Fridge')
    assert.equal(await button(u,'Refrigerator').getAttribute('aria-expanded'),'false')
  })
  assert.deepEqual(await edit('fridge',()=>click(desktop,'Refrigerator')),{open:true})
  await both(async u=>{
    await button(u,'Close fridge').waitFor()
    assert.equal(await button(u,'Refrigerator').getAttribute('aria-expanded'),'true')
    await u.page.waitForFunction(()=>!document.querySelector('.br-door').getAnimations().length)
  })
  await capture(phone.page,'fridge')
  await desktop.page.reload()
  const returned=await until('guest restoration',()=>desktop.welcomes[1])
  assert.equal(returned.player.id,desktop.id)
  for(const [key,{rev,value}] of latest){
    assert.equal(returned.state[key].rev,rev,key+' revision not restored')
    assert.deepEqual(returned.state[key].value,value,key+' not restored')
  }
  await count(desktop.page,2)
  await enter(desktop,'Fridge','Fridge')
  await button(desktop,'Close fridge').waitFor()
  assert.deepEqual(await edit('fridge',()=>click(phone,'Close fridge')),{open:false})
  await button(desktop,'Open fridge').waitFor()
  await both(close)
  await route(desktop,[['y',1680],['x',552],['y',1735]])
  await hint(desktop,'Sink')
  await desktop.page.keyboard.press('x')
  await hint(desktop,'The tap drips.')
  assert.equal(await desktop.page.locator('#panel').isVisible(),false)
  await both(u=>route(u,[['y',1680],['x',702]]))
}
async function desk(desktop,phone){
  const before=clients.map(u=>u.edits.length)
  // Approach the north-facing seat from the side, clear of its backrest.
  await both(u=>route(u,[['y',994],['x',688,4],['y',946,4]]))
  // The desk has one chair. Wait for the peer to see it vacated between turns.
  async function takeSeat(u,other){
    await seated(u,other,'Computer')
    await u.page.getByRole('img',{name:/Dark CRT.*loose plug.*wall socket.*steel wastebasket/}).waitFor()
    assert.equal(await u.page.locator('.br-keys button').count(),71)
  }
  await takeSeat(desktop,phone)
  const page=desktop.page,monitor=page.locator('.br-monitor svg')
  const dark=await monitor.innerHTML()
  const controls=await page.locator('.br-desk button').evaluateAll(all=>all.map(el=>{
    const b=el.getBoundingClientRect()
    return {key:el.getAttribute('aria-label')||el.textContent,x:b.x+b.width/2,y:b.y+b.height/2}
  }))
  assert.equal(controls.length,72)
  // Real pointer-down on every hit target. Check the exact active key in
  // the middle of the press and the release after the animation completes.
  for(const [i,{key,x,y}] of controls.entries()){
    await page.mouse.move(x,y)
    await page.mouse.down()
    try{
      const active=await page.evaluate(i=>{
        const button=document.querySelectorAll('.br-desk button')[i]
        const transform=getComputedStyle(button).transform
        return button.matches(':active')&&transform!=='none'&&new DOMMatrix(transform).m42===2
      },i)
      assert.ok(active,'Press did not depress '+key)
    }finally{await page.mouse.up()}
  }
  await page.waitForFunction(()=>Array.from(document.querySelectorAll('.br-desk button'))
    .every(el=>!el.matches(':active')&&getComputedStyle(el).transform==='none'))
  assert.equal(await monitor.innerHTML(),dark)
  await page.locator('[data-prop="cord"]').press('Enter')
  assert.match(await page.locator('.br-prop-note').innerText(),/Unplugged/)
  await capture(page,'computer')
  await stand(desktop)
  await until('computer seat released',()=>phone.positions.get(desktop.id)?.emote!=='sit')
  await takeSeat(phone,desktop)
  await phone.page.locator('[data-prop="outlet"]').tap()
  assert.match(await phone.page.locator('.br-prop-note').innerText(),/Empty/)
  await click(phone,'Enlarge keyboard')
  const zoom=button(phone,'Restore keyboard')
  assert.equal(await zoom.getAttribute('aria-pressed'),'true')
  const keys=phone.page.locator('.br-keys')
  assert.ok(await keys.evaluate(el=>el.scrollWidth>el.clientWidth))
  for(const key of ['Esc','Space','F12','Enter'])await keys.getByRole('button',{name:key,exact:true}).tap()
  await capture(phone.page,'keyboard')
  await zoom.tap()
  await click(phone,'Ball mouse')
  assert.equal(await phone.page.locator('.br-monitor svg').innerHTML(),dark)
  await stand(phone)
  assert.deepEqual(clients.map(u=>u.edits.length),before,'Unplugged desk wrote a fixture')
}
try {
  mf=new Miniflare(convertV4MiniflareOptions?convertV4MiniflareOptions(options):options)
  const service=new URL(await mf.ready)
  if(service.hostname==='0.0.0.0')service.hostname='127.0.0.1'
  assert.ok(['localhost','127.0.0.1','[::1]'].includes(service.hostname),'Expected local workerd')
  url=new URL('/try/super/',service).href
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',headless:true})
  const desktop=await visitor('desktop',false),phone=await visitor('phone',true)
  assert.notEqual(desktop.id,phone.id)
  await both(u=>count(u.page,2))
  for(const check of [deck,pool,chess,kitchen,desk]){
    await check(desktop,phone)
    assert.deepEqual(errors,[])
    console.log('PASS •',check.name)
  }
  for(const u of clients)for(const [key,{rev}] of latest){
    assert.deepEqual(u.edits.filter(m=>m.key===key).map(m=>m.rev),
      Array.from({length:rev},(_,i)=>i+1),u.name+' expected one receipt per '+key+' edit')
  }
  assert.equal(desktop.welcomes.length,2)
  assert.equal(phone.welcomes.length,1)
  console.log('PASS • two guests, matching edits and restored fixture revisions',
    Object.fromEntries([...latest].map(([key,row])=>[key,row.rev])))
}catch(error){
  for(const {name,page,ack,edits} of clients){
    if(page.isClosed())continue
    console.error(name,{ack,edits:edits.map(m=>[m.key,m.rev]),errors},
      await page.evaluate(()=>['status','room','hint','title'].map(id=>document.getElementById(id)?.textContent)).catch(()=>null),
      await position(page).catch(()=>null))
    await capture(page,'failure-'+name).catch(()=>{})
  }
  throw error
}finally{
  await browser?.close()
  await mf?.dispose()
  await rm(storage,{recursive:true,force:true})
}
