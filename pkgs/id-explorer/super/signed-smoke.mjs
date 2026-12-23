// Run in pkgs/id-explorer. No remote target or existing browser is accepted.
// Cookie issuance, profile and catalog are fixtures. The browser app, WS
// handshake, messages, authorization, hibernating DO and SQLite are real.
import assert from 'node:assert/strict'
import {createHash,randomUUID} from 'node:crypto'
import {mkdtemp,readFile,rm} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {extname,join,resolve,sep} from 'node:path'
import {createRequire} from 'node:module'
import {fileURLToPath} from 'node:url'
import {setTimeout as sleep} from 'node:timers/promises'
import {chromium} from 'playwright-core'

const rooms=process.argv[2]==='--rooms'
if(process.argv.length!==(rooms?3:2))throw Error('Usage: node super/signed-smoke.mjs [--rooms]')

// Same browser module collector and workerd setup as online-smoke.mjs.
const load=createRequire(import.meta.url)
function dependency(name){
  try{return load(name)}
  catch(error){
    if(error.code!=='MODULE_NOT_FOUND')throw error
    return createRequire(load.resolve('wrangler'))(name)
  }
}
const {build}=dependency('esbuild')
const {Miniflare,convertV4MiniflareOptions}=dependency('miniflare')
const root=fileURLToPath(new URL('../',import.meta.url))
const files=Object.create(null)
const types={'.mjs':'text/javascript','.js':'text/javascript','.css':'text/css','.html':'text/html'}
async function asset(path){
  if(Object.hasOwn(files,path))return
  const local=resolve(root,path.slice('/try/'.length)),type=types[extname(local)]
  if(!path.startsWith('/try/')||!local.startsWith(resolve(root)+sep)||!type)throw Error('Invalid browser asset')
  if(path==='/try/graph/pack.mjs'||path==='/try/super/marks.mjs'){
    const {outputFiles}=await build({entryPoints:[local],bundle:true,write:false,format:'esm',platform:'browser'})
    files[path]=[type,outputFiles[0].text]
    return
  }
  const source=await readFile(local,'utf8')
  files[path]=[type,source]
  if(type==='text/javascript')for(const match of source.matchAll(/(?:\bfrom\s*|\bimport\s*\(?\s*)['"](\.\.?\/[^'"]+?\.m?js)['"]/g)){
    await asset(new URL(match[1],'http://localhost'+path).pathname)
  }
}
for(const file of ['index.html','hotel.css','fixtures.css','main.mjs'])await asset('/try/super/'+file)
const accounts={
  a:{id:'u-'+'1'.repeat(64),alias:'Rowan',guest:false},
  b:{id:'u-'+'2'.repeat(64),alias:'Kestrel',guest:false}
}
const actor=k=>'u-'+createHash('sha256').update('super:'+accounts[k].id).digest('hex').slice(0,32)
const control=`<!doctype html><button>Switch to Rowan</button>
<script>document.querySelector('button').onclick=async()=>{
  if(!(await fetch('/fixture/a',{method:'POST'})).ok)throw Error('Switch failed')
  localStorage.setItem('id.launchpad.auth-changed',crypto.randomUUID())
  document.querySelector('button').textContent='Switched'
}</script>`
const {outputFiles}=await build({
  stdin:{contents:`
    import {superRequest,SuperWorld} from './world.mjs'
    import {routeSaves,serveSaves,savePath} from '../src/save-objects.mjs'
    export {SuperWorld}
    export class LocalSaves {
      constructor(state,env){this.state=state;this.env=env}
      fetch(request){return serveSaves(this.state,this.env.STORE,request)}
    }
    const files=${JSON.stringify(files)},accounts=${JSON.stringify(accounts)}
    const noStore={'cache-control':'private, no-store'}
    export default {fetch(request,env){
      const path=new URL(request.url).pathname
      if(path==='/fixture')return new Response(${JSON.stringify(control)},{headers:{...noStore,'content-type':'text/html'}})
      if(request.method==='POST'&&['/fixture/a','/fixture/b','/fixture/out','/fixture/down','/fixture/up'].includes(path)){
        const value=path.split('/').pop(),key=value.length===1||value==='out'?'visitor':'profile'
        return new Response('ok',{headers:{...noStore,'set-cookie':key+'='+value+'; Path=/; HttpOnly; SameSite=Strict'}})
      }
      const cookies=(request.headers.get('cookie')||'').split(';').map(x=>x.trim())
      const account=cookies.includes('visitor=a')?accounts.a:cookies.includes('visitor=b')?accounts.b:null
      if(cookies.includes('visitor=out')){
        if(path==='/api/super/world')return superRequest(request,env,null)
        if(path==='/try/player/profile')return Response.json({id:null},{headers:noStore})
      }
      if(!account&&cookies.includes('visitor=out')){
        if(path==='/try/store/api')return Response.json({actor:{guest:true},listings:[]},{headers:noStore})
        const file=files[path==='/try/super/'?path+'index.html':path]
        if(file)return new Response(file[1],{headers:{'content-type':file[0]}})
      }
      if(path===savePath)return routeSaves(request,env.STORE,account)
      if(!account)return new Response('No local identity',{status:401})
      if(path==='/api/super/world')return superRequest(request,env,account.id)
      const json=data=>Response.json(data,{headers:noStore})
      if(path==='/try/store/api')return json({actor:account,listings:[]})
      if(path==='/try/store/save-session')return json({account:account.id})
      if(path==='/try/player/profile')return cookies.includes('profile=down')?
        new Response('Temporary interruption',{status:503,headers:noStore}):json({id:account.id})
      const pair=files[path==='/try/super/'?path+'index.html':path]
      if(!pair)return new Response('Unavailable',{status:404})
      return new Response(pair[1],{headers:{'content-type':pair[0]+'; charset=utf-8'}})
    }}
  `,sourcefile:'signed-entry.mjs',resolveDir:resolve(root,'super')},
  bundle:true,write:false,format:'esm',target:'es2022',platform:'browser'
})
const storage=await mkdtemp(join(tmpdir(),'super-signed-'))
const options={
  host:'127.0.0.1',cf:{},resourcePersistencePath:storage,isolatedResourcePersistencePath:storage,durableObjectsPersist:storage,
  workers:[{name:'super-signed-worker',
    modules:[{type:'ESModule',path:'signed-entry.mjs',contents:outputFiles[0].text}],
    compatibilityDate:'2026-10-01',
    durableObjects:{STORE:{className:'LocalSaves',useSQLite:true},SUPER_WORLD:{className:'SuperWorld',useSQLite:true}}}]
}
let mf,browser,origin,hotel
const errors=[],secret='Private delivery '+randomUUID(),draft='Discard '+randomUUID()
const button=(page,name)=>page.getByRole('button',{name,exact:true})
const press=(page,name)=>button(page,name).click()
const close=page=>page.locator('#exit').click()
const menu=page=>page.locator('#menu').click()
const online=(p,n)=>p.locator('#status').filter({hasText:'Online · '+n}).waitFor()
async function until(label,condition){
  const end=Date.now()+15000
  while(Date.now()<end){
    assert.deepEqual(errors,[])
    if(condition())return
    await sleep(40)
  }
  throw Error('Timed out awaiting '+label)
}
async function change(context,key){
  const response=await context.request.post(origin+'/fixture/'+key)
  assert.equal(response.status(),200)
  await response.dispose()
}
// Exercise a real cookie race before the first welcome. Delay the store
// response while a different tab changes the HttpOnly fixture cookie.
// The server must refuse the cached owner before publishing a player.
async function initialSwitch(from,to){
  const context=await browser.newContext({serviceWorkers:'block'})
  try{
    await change(context,from)
    const other=await context.newPage()
    await other.goto(origin+'/fixture')
    const page=await context.newPage(),sent=[],received=[]
    page.setDefaultTimeout(15000)
    page.on('pageerror',err=>errors.push(err.name+' during identity switch'))
    page.on('websocket',ws=>{
      ws.on('framesent',({payload})=>sent.push(JSON.parse(String(payload)).type))
      ws.on('framereceived',({payload})=>received.push(JSON.parse(String(payload)).type))
    })
    let delayed
    await page.route('**/try/store/api',async route=>{
      delayed??=(async()=>{
        const response=await route.fetch()
        assert.equal(response.status(),200)
        const status=await other.evaluate(async next=>(await fetch('/fixture/'+next,{method:'POST'})).status,to)
        assert.equal(status,200)
        return response
      })()
      await route.fulfill({response:await delayed})
    })
    await page.goto(hotel)
    await page.locator('#title').filter({hasText:'Account changed'}).waitFor()
    assert.ok(delayed)
    assert.deepEqual(sent,['hi'])
    assert.deepEqual(received,[])
    assert.deepEqual(errors,[])
    console.log('PASS · first admission refused across cookie change',from,'to',to)
  }finally{await context.close()}
}
async function visitor(key){
  const context=await browser.newContext({serviceWorkers:'block',viewport:{width:1120,height:780}})
  await context.route('**/*',route=>{
    if(new URL(route.request().url()).origin===origin)return route.continue()
    errors.push('Off-origin request')
    return route.abort()
  })
  await change(context,key)
  const page=await context.newPage()
  page.setDefaultTimeout(18000)
  const client={context,page,welcomes:[],sent:[],cards:[],closed:0}
  page.on('pageerror',error=>errors.push(error.name+' in hotel page'))
  page.on('websocket',ws=>{
    const url=new URL(ws.url())
    assert.equal(url.host,new URL(origin).host)
    assert.equal(url.pathname,'/api/super/world')
    assert.equal(url.searchParams.has('invite'),false)
    ws.on('close',()=>client.closed++)
    ws.on('framesent',({payload})=>{
      const m=JSON.parse(String(payload))
      client.sent.push(m.type)
      if(m.type!=='postcard'&&String(payload).includes(secret))errors.push('Card leaked into '+m.type)
      if(String(payload).includes(draft))errors.push('Draft leaked onto socket')
    })
    ws.on('framereceived',({payload})=>{
      const m=JSON.parse(String(payload))
      if(m.type==='welcome')client.welcomes.push(m.player.id)
      if(m.type==='postcard'&&m.cards?.some(c=>c.body===secret))client.cards.push(m.request)
      if(m.type!=='postcard'&&String(payload).includes(secret))errors.push('Card included in '+m.type)
    })
  })
  await page.goto(hotel)
  await until('signed-in welcome',()=>client.welcomes.length)
  assert.equal(client.welcomes.at(-1),actor(key))
  return client
}
async function inbox(page){
  await page.bringToFront()
  await page.keyboard.press('x')
  await press(page,'Postcards')
}
async function allow(page,key){
  await inbox(page)
  await press(page,'Allow '+accounts[key].alias+' · '+actor(key).slice(-8))
  await page.getByText('Allowed. Both people must choose Allow before exchanging mail.').waitFor()
}
async function absent(page){
  const leaked=await page.evaluate(values=>{
    const rendered=[document.body.textContent,...[...document.querySelectorAll('textarea,input')].map(el=>el.value)]
    const stored=Object.values(localStorage)
    return values.some(value=>[...rendered,...stored].some(s=>s?.includes(value)))
  },[secret,draft])
  assert.equal(leaked,false,'No card or draft in DOM, form controls or Web Storage')
}
async function reloadAs(client,key){
  const {page,welcomes}=client,n=welcomes.length
  await page.locator('#title').filter({hasText:'Account changed'}).waitFor()
  await absent(page)
  await press(page,'Reload Super')
  await until('fresh identity after reload',()=>welcomes.length>n)
  assert.equal(welcomes.at(-1),actor(key))
  await online(page,1)
  await menu(page)
  await page.locator('#title').filter({hasText:'Super · '+accounts[key].alias}).waitFor()
  await absent(page)
  await close(page)
}
async function accountSwitch(a,b){
  const {page,context}=a
  await allow(page,'b')
  await close(page)
  await allow(b.page,'a')
  await press(b.page,'Write')
  await b.page.getByLabel('Write a postcard').fill(secret)
  await press(b.page,'Send postcard')
  await b.page.getByText('Delivered.',{exact:true}).waitFor()
  await close(b.page)
  assert.equal(b.cards.length,0)

  // An unavailable profile cannot authorize an inbox read. The existing
  // socket stays signed in. A later deliberate retry must fetch the card.
  const mailCount=()=>a.sent.filter(type=>type==='postcard').length
  const before=mailCount()
  await change(context,'down')
  await inbox(page)
  await page.getByText(/Could not confirm this account/).waitFor()
  assert.equal(mailCount(),before)
  await online(page,2)
  await absent(page)
  await change(context,'up')
  await press(page,'Try again')
  const card=page.locator('#content article p').filter({hasText:secret})
  await card.waitFor()
  assert.equal(a.cards.length,1)
  await press(page,'Reply')
  await page.getByLabel('Write a postcard').fill(draft)

  // Real offline event and socket interruption. Chromium freezes then
  // restores the tab with the network still down, before the new handshake.
  const previous=a.welcomes.length,closed=a.closed
  await context.setOffline(true)
  await until('offline close',()=>a.closed>closed)
  await page.locator('#panel').waitFor({state:'hidden'})
  await absent(page)
  const cdp=await context.newCDPSession(page)
  await cdp.send('Page.setWebLifecycleState',{state:'frozen'})
  await cdp.send('Page.setWebLifecycleState',{state:'active'})
  await cdp.detach()
  await page.bringToFront()
  await page.locator('#status').filter({hasText:'Offline'}).waitFor()
  await context.setOffline(false)
  await until('rejoin after foreground interruption',()=>a.welcomes.length>previous)
  await online(page,2)
  assert.equal(a.welcomes.at(-1),actor('a'))
  assert.equal(mailCount(),before+1,'No automatic private retries')
  await absent(page)
  await inbox(page)
  await card.waitFor()
  assert.equal(a.cards.length,2)
  assert.equal(b.cards.length,0)
  await b.context.close()
  await online(page,1)

  // Account switch without a cross-tab hint. The old UI is visible at the
  // boundary. Refresh must fail its cookie check before issuing any frame.
  const sent=mailCount(),received=a.cards.length
  await change(context,'b')
  await press(page,'Refresh')
  await reloadAs(a,'b')
  assert.equal(mailCount(),sent)
  await inbox(page)
  await page.getByText('No postcards waiting.').waitFor()
  await page.getByText('Your address ends in '+actor('b').slice(-8)+'.').waitFor()
  await absent(page)
  assert.equal(a.cards.length,received)
  await close(page)

  // A real second document changes the HttpOnly cookie and emits Launchpad's
  // storage hint. The safety panel must close, even without pressing Submit.
  const other=await context.newPage()
  await other.goto(origin+'/fixture')
  await page.bringToFront()
  await menu(page)
  await press(page,'Room safety')
  await page.getByText('No room blocks.').waitFor()
  const disconnect=a.closed
  await press(other,'Switch to Rowan')
  await button(other,'Switched').waitFor()
  await page.bringToFront()
  await until('account-bound socket closed',()=>a.closed>disconnect)
  await reloadAs(a,'a')
  await inbox(page)
  await card.waitFor()
  assert.equal(a.cards.length,received+1)
  await press(page,'Delete')
  await press(page,'Confirm deletion')
  await page.getByText('Postcard deleted.').waitFor()
  await absent(page)
  await other.close()
  console.log('PASS · two signed-in identities, guarded mail, offline resume, cookie switch, second-tab safety dismissal, inbox isolation')
}

// #27757: keep one browser profile and one origin while switching HttpOnly
// cookies. Walk with the actual controls and publish via SuperWorld.
async function boothProfiles(client){
  const {page,context,welcomes}=client
  await close(page)
  const position=axis=>page.locator('#world').evaluate((el,axis)=>+el.dataset[axis],axis)
  async function walk(axis,target){
    for(let k=0;k<5;k++){
      const delta=target-await position(axis)
      if(Math.abs(delta)<=10)return
      const sign=Math.sign(delta)
      const key=axis==='x'?(sign>0?'ArrowRight':'ArrowLeft'):(sign>0?'ArrowDown':'ArrowUp')
      await page.keyboard.down(key)
      try{
        await page.waitForFunction(([axis,sign,dest])=>{
          const el=document.querySelector('#world')
          return (+el.dataset[axis]-dest)*sign>=-6
        },[axis,sign,target],{timeout:25000})
      }finally{await page.keyboard.up(key)}
    }
    assert.ok(Math.abs(target-await position(axis))<=10,'Missed hall table on '+axis)
  }
  async function table(){
    if(await position('x')<840){
      // Cross Reception below the low lounge, approach the table from the west.
      await walk('y',3210)
      await walk('x',1170)
      await walk('y',3060)
      await walk('x',1264)
    }
    await page.locator('#hint').filter({hasText:'Dress table'}).waitFor()
    await page.keyboard.press('x')
    await page.locator('#title').filter({hasText:'Hall table'}).waitFor()
    return page.getByRole('combobox',{name:'Seats',exact:true})
  }
  async function rejoin(key){
    const previous=welcomes.length
    await change(context,key)
    await page.reload()
    await until('new booth profile',()=>welcomes.length>previous)
    assert.equal(welcomes.at(-1),actor(key))
    await online(page,1)
  }
  const initial=await table()
  assert.equal(await initial.inputValue(),'0')
  await initial.selectOption('2')
  await press(page,'Share with room')
  await page.locator('#panel').waitFor({state:'hidden'})
  const personal=await table()
  assert.equal(await personal.inputValue(),'2')
  await personal.selectOption('4')
  await press(page,'Keep on device')
  await page.locator('#panel').waitFor({state:'hidden'})
  await rejoin('a')
  assert.equal(await (await table()).inputValue(),'4')
  await close(page)
  await rejoin('b')
  assert.equal(await (await table()).inputValue(),'2')
  await close(page)
  await rejoin('a')
  assert.equal(await (await table()).inputValue(),'4')
  console.log('PASS · same browser kept A’s personal booth through reload, showed B the shared design and restored A')
}

// #27943: use the actual archive endpoints and a new, empty browser profile.
// Only the two throwaway fixture identities can access this worker.
async function privateRoute(client){
  const {page,context}=client
  const openJournal=async page=>{await menu(page);await press(page,'Route journal')}
  const saveRequest=r=>new URL(r.url()).pathname==='/try/store/saves'
  const uploads=[]
  page.on('response',r=>{if(saveRequest(r))uploads.push(r)})
  await close(page)
  await openJournal(page)
  await button(page,'Private archive').waitFor()
  assert.equal(uploads.length,0,'Backup requires consent')
  await press(page,'Back up new routes privately')
  await button(page,'Pause private backup').waitFor()
  await close(page)
  await menu(page)
  await press(page,'Settings')
  const values={cameraZoom:'1.25',tapWalk:'false',leftHanded:'true',controlSize:'compact',showPad:'on',runMode:'hold',fullScreen:'false'}
  for(const [key,value] of Object.entries(values))await page.locator('#pref-'+key).selectOption(value)
  await press(page,'Done')

  // The east-facing chair is immediately below the table's west edge.
  await page.keyboard.down('ArrowDown')
  try{await page.locator('#hint').filter({hasText:'Sit'}).waitFor()}
  finally{await page.keyboard.up('ArrowDown')}
  await page.keyboard.press('x')
  await page.locator('#world[data-motion=seated]').waitFor()
  await openJournal(page)
  const end=async p=>{
    const slider=p.getByRole('slider',{name:'Event number'})
    await slider.press('End')
    await p.getByText(/Seated · square marks cushion, dot marks feet/).waitFor()
  }
  await end(page)
  // Let the normal 15-second journal sync upload the recorded page.
  const uploaded=uploads.at(-1)??await page.waitForResponse(saveRequest,{timeout:30000})
  assert.ok(uploaded.ok(),'SQLite archive accepted the journal page')
  await uploaded.finished()
  await context.close()

  const next=await visitor('a'),p=next.page
  await online(p,1)
  await openJournal(p)
  await button(p,'Back up new routes privately').waitFor()
  await press(p,'Private archive')
  await p.getByText('Private archive · select a route',{exact:true}).waitFor()
  const route=button(p,'Delete').first().locator('..').getByRole('button').first()
  const [read]=await Promise.all([p.waitForResponse(saveRequest),route.click()])
  assert.ok(read.ok())
  await end(p)
  const saved=p.locator('#content small').filter({hasText:'Camera Close'})
  const prefs=await saved.innerText()
  for(const label of ['Tap walking off','Move with right hand','compact buttons','Pad on','Run hold','Keep browser bars'])
    assert.ok(prefs.includes(label),label)

  // Cookie switches before the cross-tab notification. A stale read must be
  // refused by the archive even if the old page is still visible.
  await change(next.context,'b')
  const forbidden=await next.context.request.post(origin+'/try/store/saves',{
    headers:{origin,'content-type':'application/octet-stream','x-id-save':read.request().headers()['x-id-save']}
  })
  assert.equal(forbidden.status(),403)
  await forbidden.dispose()
  const other=await next.context.newPage()
  await other.goto(origin+'/fixture')
  await other.evaluate(()=>localStorage.setItem('id.launchpad.auth-changed',crypto.randomUUID()))
  await p.bringToFront()
  await p.locator('#title').filter({hasText:'Account changed'}).waitFor()
  assert.equal(await saved.count(),0)
  await reloadAs(next,'b')
  assert.equal(await saved.count(),0)
  await openJournal(p)
  await press(p,'Private archive')
  await p.getByText('No recordings here.',{exact:true}).waitFor()
  assert.equal(await saved.count(),0)
  console.log('PASS · opted-in signed route and seated control settings restored to a fresh session, denied after account change')
}

async function privateRoom(a,b){
  const owner=a.page,guest=b.page
  const open=async p=>{await p.bringToFront();await menu(p);await press(p,'Rooms')}
  const peer=actor('a')
  const previous=a.welcomes.length
  await open(owner)
  await press(owner,'My room')
  await until('owner joins personal room',()=>a.welcomes.length>previous)
  await online(owner,1)
  await open(owner)
  await owner.getByLabel('Room name',{exact:true}).fill('Night ferry')
  await press(owner,'Save access')
  await owner.getByText('Access saved.',{exact:true}).waitFor()
  await press(owner,'Create invite')
  const input=owner.getByLabel('Invite link',{exact:true})
  await input.waitFor()
  assert.equal(await input.inputValue(),'••••••••')
  await press(owner,'Show invite link')
  const link=new URL(await input.inputValue())
  const hash=new URLSearchParams(link.hash.slice(1))
  assert.equal(link.origin,origin)
  assert.equal(link.pathname,'/try/super/')
  assert.equal(link.search,'')
  assert.equal(hash.get('place'),peer)
  const invite=hash.get('invite')
  assert.ok(/^[a-f0-9]{64}$/.test(invite))
  await press(owner,'Done')
  await close(owner)
  // Navigate via a fresh document. A fragment alone is a same-document
  // navigation and would skip startup when opened over an existing hotel.
  const visit=async()=>{
    await guest.goto(origin+'/fixture')
    await guest.goto(link.href)
  }
  const before=b.welcomes.length
  await visit()
  await until('invite admission',()=>b.welcomes.length>before)
  await Promise.all([online(guest,2),online(owner,2)])
  assert.ok(!guest.url().includes(invite))
  for(const p of [owner,guest]){
    assert.equal(await p.evaluate(key=>JSON.stringify([localStorage,sessionStorage]).includes(key),invite),false)
  }
  const chat='Only in the side room '+randomUUID()
  await owner.locator('#talk').click()
  await owner.locator('#compose input').fill(chat)
  await press(owner,'Send')
  await guest.locator('#spoken').filter({hasText:chat}).waitFor()

  // Lose the socket, then rejoin after a cookie logout without a storage
  // event. A rejected upgrade has no WS close code identifying the cause.
  await guest.bringToFront()
  const had=b.welcomes.length,closed=b.closed
  await b.context.setOffline(true)
  await until('side room interruption',()=>b.closed>closed)
  await online(owner,1)
  await guest.locator('#status').filter({hasText:'Offline'}).waitFor()
  // BrowserContext.request shares cookies but has its own network transport.
  await change(b.context,'out')
  await b.context.setOffline(false)
  await guest.locator('#title').filter({hasText:'Account changed'}).waitFor()
  await guest.locator('#world').waitFor({state:'hidden'})
  assert.equal((await guest.locator('body').textContent()).includes(chat),false)
  assert.equal(b.welcomes.length,had)
  await change(b.context,'b')
  await visit()
  await until('readmission with original invite after signing in',()=>b.welcomes.length>had)
  await Promise.all([online(guest,2),online(owner,2)])
  assert.equal(b.welcomes.at(-1),actor('b'))
  console.log('PASS · disconnected room locks on confirmed logout, signed-in visitor rejoins via invite')
  await open(owner)
  await press(owner,'Revoke invite')
  await press(owner,'Confirm revoke')
  await owner.getByText('Invite revoked.',{exact:true}).waitFor()
  await guest.locator('#title').filter({hasText:'Room unavailable'}).waitFor()
  await button(guest,'Return to hotel').waitFor()
  assert.equal((await guest.locator('body').textContent()).includes(chat),false)
  await online(owner,1)
  const joined=b.welcomes.length
  await visit()
  await guest.locator('#title').filter({hasText:'Room unavailable'}).waitFor()
  await button(guest,'Return to hotel').waitFor()
  assert.equal((await guest.locator('body').textContent()).includes(chat),false)
  assert.equal(b.welcomes.length,joined,'Revoked invite was readmitted')
  await press(guest,'Return to hotel')
  await online(guest,1)
  await menu(guest)
  assert.equal((await guest.locator('body').textContent()).includes(chat),false)
  await close(guest)
  await owner.bringToFront()
  if(!await button(owner,'Leave room').isVisible())await open(owner)
  await press(owner,'Leave room')
  await Promise.all([online(owner,2),online(guest,2)])
  console.log('PASS · invitation, private chat, expulsion, revoked link denied and clean hotel return')
}

try{
  mf=new Miniflare(convertV4MiniflareOptions?convertV4MiniflareOptions(options):options)
  const service=new URL(await mf.ready)
  if(service.hostname==='0.0.0.0')service.hostname='127.0.0.1'
  assert.ok(['localhost','127.0.0.1','[::1]'].includes(service.hostname))
  origin=service.origin
  hotel=origin+'/try/super/'
  browser=await chromium.launch({headless:true,executablePath:process.env.CHROME_BIN||undefined})
  await initialSwitch('out','a')
  await initialSwitch('a','out')
  const a=await visitor('a'),b=await visitor('b')
  await Promise.all([online(a.page,2),online(b.page,2)])
  if(rooms)await privateRoom(a,b)
  await accountSwitch(a,b)
  await boothProfiles(a)
  await privateRoute(a)
  assert.deepEqual(errors,[])
}finally{
  await browser?.close()
  await mf?.dispose()
  await rm(storage,{recursive:true,force:true})
}
