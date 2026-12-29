// Usage from pkgs/id-explorer: node super/online-smoke.mjs (no arguments).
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

if(process.argv.length!==2)throw Error('Usage: node super/online-smoke.mjs')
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
const storage=await mkdtemp(join(tmpdir(),'super-online-'))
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
const capture=(page,name)=>page.screenshot({path:join(output,'super-online-'+name+'.png'),timeout:10000})
const count=(page,n)=>page.locator('#status').filter({hasText:'Online · '+n}).waitFor()
const menu=page=>page.locator('#menu').click()
const close=page=>page.locator('#exit').click()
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
async function joinVisitor(name,mobile=false) {
  const context=await browser.newContext({
    viewport:mobile?{width:390,height:844}:{width:1152,height:760},
    hasTouch:mobile,isMobile:mobile,serviceWorkers:'block',reducedMotion:'no-preference'
  })
  const page=await context.newPage()
  page.setDefaultTimeout(30000)
  const visitor={name,context,page,welcomes:[],trips:[],catchUp:[],poses:[],chat:[],acks:[],departures:[]}
  clients.push(visitor)
  page.on('pageerror',error=>errors.push(name+' '+error.message))
  page.on('websocket',ws=>{
    if(!ws.url().endsWith('/api/super/world'))return
    ws.on('framesent',({payload})=>{
      if(String(payload).includes('FizzyPeach77'))errors.push('Private petname sent to server')
      const m=JSON.parse(String(payload))
      if(m.type==='trip')visitor.trips.push(m)
      if(m.type==='pose'&&m.catchUp)visitor.catchUp.push(...m.points)
    })
    ws.on('framereceived',({payload})=>{
      const m=JSON.parse(String(payload))
      if(m.type==='welcome')visitor.welcomes.push(m.player)
      if(m.type==='pose')visitor.poses.push(m.player)
      if(m.type==='poses')for(const p of m.players)if(p.id!==visitor.id)visitor.poses.push(p)
      if(m.type==='chat')visitor.chat.push(m)
      if(m.type==='ack')visitor.acks.push(m)
      if(m.type==='leave')visitor.departures.push(m.id)
      if(m.type==='recover'||m.error)errors.push(name+' '+JSON.stringify(m))
    })
  })
  await page.goto(url)
  visitor.id=(await until(name+' welcome',()=>visitor.welcomes[0])).id
  assert.match(visitor.id,/^g-[a-f0-9]{32}$/)
  await page.locator('#status').filter({hasText:'Online'}).waitFor()
  assert.deepEqual(await position(page),{x:-550,y:2950})
  await menu(page)
  await page.getByRole('button',{name:'Change name'}).click()
  await page.getByLabel('Display name').fill(name)
  await page.getByRole('button',{name:'Save',exact:true}).click()
  return visitor
}
async function chat(sender,receiver,text,global=false) {
  const page=sender.page
  const start=performance.now()
  await page.locator('#talk').click()
  if(global)await page.getByLabel('Chat channel').selectOption('global')
  await page.locator('#compose input').fill(text)
  await page.locator('#compose button[type=submit],#compose button:not([type])').click()
  const event=await until('peer chat',()=>receiver.chat.find(m=>m.text===(global?'/g ':'')+text))
  assert.equal(event.player.id,sender.id)
  assert.equal(event.player.name,sender.name)
  console.log('Chat UI to peer frame, including Playwright input (ms)',Math.round(performance.now()-start))
  await menu(receiver.page)
  await receiver.page.locator('#content p').filter({hasText:sender.name+(global?' [Global]':'')+' · '+text}).waitFor()
  await close(receiver.page)
}
async function move(page,key,field,goal) {
  const direction=['ArrowLeft','ArrowUp'].includes(key)?-1:1
  await page.keyboard.down(key)
  try {
    await page.waitForFunction(([axis,target,d])=>{
      if(!document.querySelector('#recover').hidden)throw Error('Unexpected correction while walking')
      return d*(+document.querySelector('#world').dataset[axis]-target)>=0
    },[field,goal,direction])
  } finally {
    await page.keyboard.up(key)
  }
  console.log(key,await position(page))
}
try {
  mf=new Miniflare(convertV4MiniflareOptions?convertV4MiniflareOptions(options):options)
  const service=new URL(await mf.ready)
  if(service.hostname==='0.0.0.0')service.hostname='127.0.0.1'
  assert.ok(['localhost','127.0.0.1','[::1]'].includes(service.hostname),'Expected local workerd')
  url=new URL('/try/super/',service).href
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',headless:true})
  const a=await joinVisitor('Juniper'),b=await joinVisitor('Marigold',true)
  const page=a.page
  assert.notEqual(a.id,b.id)
  await Promise.all([count(page,2),count(b.page,2)])
  await until('remote identity',()=>a.poses.some(p=>p.id===b.id&&p.name===b.name&&p.syncState==='live'))
  await page.keyboard.press('x')
  await page.getByRole('button',{name:'Public feedback',exact:true}).click()
  const target=new URL(await page.locator('#panel iframe').getAttribute('src'))
  assert.equal(target.origin,service.origin)
  assert.equal(target.pathname,'/try/player/')
  // Feedback retains the Super return route without entering cabinet mode.
  assert.deepEqual(Object.fromEntries(target.searchParams),{app:'irc',room:'links',target:'id:app/super',return:'super'})
  await close(page)
  // Stay inside the 96 px two-way Say radius, even while facing away.
  await move(page,'ArrowLeft','x',-600)
  await chat(a,b,'Meet me at the desk')
  await chat(b,a,'See you upstairs')
  await menu(page)
  await page.getByRole('button',{name:'wave',exact:true}).click()
  await until('peer wave',()=>b.poses.some(p=>p.id===a.id&&p.emote==='wave'))
  await capture(page,'greeting')
  assert.match(await b.page.locator('#spoken').textContent(),/See you upstairs|Meet me at the desk/)
  for(const [label,value] of [['Rave Dance','dance_rave'],['⚽','⚽']]){
    await menu(page)
    await page.getByRole('button',{name:label,exact:true}).click()
    await until('peer expression '+label,()=>b.poses.some(p=>p.id===a.id&&p.emote===value))
  }
  await capture(b.page,'sticker')
  // The solid reception partition ends at x=840. Walk around it via Hall.
  await move(page,'ArrowDown','y',3250)
  await move(page,'ArrowRight','x',928)
  await move(page,'ArrowUp','y',2230)
  await move(page,'ArrowLeft','x',-786)
  await move(page,'ArrowUp','y',1322)
  await move(page,'ArrowRight','x',-12)
  await move(page,'ArrowUp','y',16)
  const hint=text=>page.locator('#hint').filter({hasText:text}).waitFor()
  await hint('Tube')
  await until('peer sees warehouse arrival',()=>b.poses.some(p=>p.id===a.id&&p.y<220))
  assert.ok(b.poses.some(p=>p.id===a.id&&p.x< -750&&p.y<1800&&p.y>1320))
  assert.ok(b.poses.some(p=>p.id===a.id&&Math.abs(p.x)<49&&p.y>300&&p.y<1100))
  await menu(b.page)
  await b.page.locator('.people').filter({hasText:'Juniper · Warehouse'}).waitFor()
  await capture(b.page,'guest-list')
  await close(b.page)

  await move(page,'ArrowRight','x',108)
  await move(page,'ArrowDown','y',34)
  await hint('Map')
  await page.keyboard.press('x')
  const map=page.locator('.freight'),go=map.getByRole('button',{name:'Go',exact:true})
  assert.equal(await map.getByRole('status').innerText(),'INITIALIZED')
  await map.getByLabel('X',{exact:true}).fill('101')
  await map.getByLabel('Y',{exact:true}).fill('2')
  await map.getByRole('button',{name:'Bookmark'}).click()
  await go.click()
  await map.getByRole('button',{name:'OK',exact:true}).click()
  await page.waitForFunction(()=>+document.querySelector('#world').dataset.x>15000)
  const middle=await position(page)
  assert.ok(middle.x>0&&middle.x<101*2176)
  await capture(page,'crossing')
  const far={x:101*2176,y:-2*1792},home={x:0,y:0}
  const arrived=async(place,label)=>{
    await hint(label)
    assert.deepEqual(await position(page),place)
    const there=p=>p?.x===place.x&&p?.y===place.y
    await until('actor acknowledgment for '+label,()=>there(a.acks.at(-1)))
    await until('second browser sees '+label,()=>there(b.poses.at(-1))&&b.poses.at(-1).id===a.id)
    assert.equal(await page.locator('#recover').isVisible(),false)
  }
  await arrived(far,'101. 2.')
  await capture(page,'arrival')
  await page.keyboard.press('x')
  await map.locator('nav button').filter({hasText:'0,0'}).first().click()
  assert.equal(await map.locator('canvas').count(),0,'the return keypad has no map')
  await go.click()
  await arrived(home,'Tube')
  assert.deepEqual(a.trips.map(t=>[t.phase,t.returning]),[
    ['start',false],['finish',false],['start',true],['finish',true]
  ])
  assert.equal(b.poses.filter(p=>p.id===a.id&&Array.isArray(p.trip)).length,2,'one remote receipt per departure')
  assert.equal(a.welcomes.length,1)
  assert.equal(b.welcomes.length,1)
  await page.reload()
  const restored=await until('returning actor welcome',()=>a.welcomes[1])
  assert.equal(restored.id,a.id)
  assert.deepEqual({x:restored.x,y:restored.y},home)
  await count(page,2)
  await hint('Tube')
  await page.keyboard.press('x')
  await map.locator('nav button').filter({hasText:'101. 2.'}).waitFor()
  assert.equal(await map.locator('canvas').count(),0,'the walk-in keypad has no map')
  assert.equal(await map.getByLabel('X',{exact:true}).inputValue(),'101')
  assert.equal(await map.getByLabel('Y',{exact:true}).inputValue(),'2')
  await capture(page,'restored')
  await close(page)

  // Disconnect only this browser, walk a corner and rejoin. The two
  // endpoints are visible to the player, the Worker and a second visitor.
  await a.context.setOffline(true)
  await page.locator('#status').filter({hasText:'Offline'}).waitFor()
  await count(b.page,1)
  await page.keyboard.press('x')
  await hint('Maintenance')
  assert.equal(await page.locator('#panel').isVisible(),false)
  await move(page,'ArrowUp','y',-115)
  await move(page,'ArrowLeft','x',-90)
  await page.locator('#world[data-motion="idle"]').waitFor()
  const walked=await position(page)
  const atWalk=p=>p&&Math.round(p.x)===walked.x&&Math.round(p.y)===walked.y
  assert.ok(walked.y<=-115&&walked.x<=-90)
  await a.context.setOffline(false)
  await until('reconnected as original visitor',()=>a.welcomes[2]?.id===a.id)
  await until('Worker accepts the offline endpoint',()=>atWalk(a.acks.at(-1)))
  await until('peer sees the recovered visitor',()=>b.poses.some(p=>p.id===a.id&&atWalk(p)))
  assert.ok(a.catchUp.length>=2&&atWalk(a.catchUp.at(-1)))
  await count(page,2)
  assert.deepEqual(await position(page),walked)
  assert.equal(await page.locator('#recover').isVisible(),false)
  await capture(page,'reconnected')
  console.log('PASS · offline tube maintenance, walking around a corner and verified rejoin',walked)
  // A guest can block and later undo a block. They cannot file reports.
  const press=async (p,name)=>p.getByRole('button',{name,exact:true}).click()
  await menu(b.page)
  await press(b.page,'Private contact')
  await b.page.getByLabel('Petname',{exact:true}).fill('FizzyPeach77')
  await b.page.getByLabel('Add to my friends').check()
  await press(b.page,'Save contact')
  await b.page.locator('.people').filter({hasText:'★ “FizzyPeach77” · Juniper'}).waitFor()
  await press(b.page,'My friends')
  await b.page.getByText('Friends · 1',{exact:true}).waitFor()
  await capture(b.page,'friends')
  await press(b.page,'Back')
  await menu(page)
  assert.doesNotMatch(await page.locator('#content').textContent(),/FizzyPeach77/)
  await close(page)
  await press(b.page,'Report')
  await b.page.getByText(/Sign in to report/).waitFor()
  assert.equal(await b.page.getByRole('button',{name:'Submit report'}).count(),0)
  await press(b.page,'Block sender')
  await press(b.page,'Confirm block')
  await b.page.getByText('Room block saved.').waitFor()
  await count(b.page,1)
  await count(page,2)
  await b.page.reload()
  await until('restored block',()=>b.welcomes.length===2)
  await count(b.page,1)
  await count(page,2)
  await menu(b.page)
  await press(b.page,'My friends')
  await b.page.getByText('Friends · 0',{exact:true}).waitFor()
  assert.doesNotMatch(await b.page.locator('#content').textContent(),/FizzyPeach77/)
  await press(b.page,'Back')
  await press(b.page,'Room safety')
  await b.page.getByRole('button',{name:/^Unblock Juniper/}).click()
  await b.page.getByText('Room block removed.').waitFor()
  await close(b.page)
  await count(b.page,2)
  await menu(b.page)
  await b.page.locator('.people').filter({hasText:'★ “FizzyPeach77” · Juniper'}).waitFor()
  await press(b.page,'My friends')
  await press(b.page,'Clear all contacts')
  await press(b.page,'Confirm clear all')
  assert.doesNotMatch(await b.page.locator('#content').textContent(),/FizzyPeach77/)
  await close(b.page)
  // The speaker is in the Warehouse and the listener in Reception.
  await chat(a,b,'Back in the lobby',true)
  console.log('PASS · guest report boundary, room block, private restore, unblock and fresh chat')
  a.departures.length=0
  await b.context.close()
  await until('peer departure',()=>a.departures.includes(b.id))
  await count(page,1)
  assert.deepEqual(errors,[])
  console.log('PASS · live guests, chat, gesture, hotel walk, trip, return, identity, saved shortcut and departure',
    {peerPoses:b.poses.length,acknowledgments:a.acks.length,trips:a.trips.length})
} catch(error) {
  for(const visitor of clients) {
    const {page,name,poses,acks,trips,welcomes}=visitor
    if(page.isClosed())continue
    console.error(name,{lastPose:poses.at(-1),lastAck:acks.at(-1),trips,welcomes:welcomes.length,errors},
      await page.evaluate(()=>['status','room','hint','title'].map(id=>document.getElementById(id)?.textContent)).catch(()=>null),
      await position(page).catch(()=>null))
    await capture(page,'failure-'+name).catch(()=>{})
  }
  throw error
} finally {
  await browser?.close()
  await mf?.dispose()
  await rm(storage,{recursive:true,force:true})
}
