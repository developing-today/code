// From pkgs/id-explorer run node super/release-smoke.mjs (no arguments).
// CHROME_BIN selects Chromium. SUPER_ORIGIN can select an HTTPS deployment
// or a loopback HTTP preview with the Worker and Durable Object enabled.
// Two new guest contexts join and leave normally. The room records presence.
// No chat, movement, fixture edits, gesture, leaderboard or game actions.
// Oracle: the published shell, catalog, CSP, module types, rendered hotel and
// bidirectional presence must all agree, even when other guests are online.
import { chromium } from 'playwright-core'
import { mkdir } from 'node:fs/promises'
import { resolve } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'

if(process.argv.length!==2)throw Error('Usage: node super/release-smoke.mjs')
const official='https://id-launchpad.developing-today.workers.dev'
function target(raw) {
  let u
  try {u=new URL(raw)} catch {throw Error('Invalid SUPER_ORIGIN')}
  const local=u.protocol==='http:' && ['localhost','127.0.0.1','[::1]'].includes(u.hostname)
  if((!local&&u.protocol!=='https:')||u.username||u.password||u.pathname!=='/'||u.search||u.hash)
    throw Error('Expected only an HTTPS or HTTP loopback origin')
  return u.origin
}
const origin=target(process.env.SUPER_ORIGIN||official)
const out=resolve('../../target/fleet-output')
const app='/try/super/', world='/api/super/world'
const js=/^(application|text)\/(javascript|ecmascript)(;|$)/i
const probes=[], faults=new Set()
let stage='launching Chromium',browser
function requireCheck(ok,reason) {
  if(!ok){faults.add(reason);throw Error('Release check failed')}
}
async function checkSoon(fn,reason) {
  const end=Date.now()+18000
  while(!fn()&&!faults.size&&Date.now()<end)await wait(75)
  requireCheck(!faults.size&&fn(),reason)
}
async function get(path,source,status=200) {
  const before=performance.now()
  const response=await browserRequest.get(origin+path,{maxRedirects:0,timeout:18000})
  const elapsed=Math.round(performance.now()-before)
  console.log('GET',path,response.status(),elapsed+'ms')
  requireCheck(response.status()===status,'HTTP '+response.status()+' on '+path)
  if(source)requireCheck(source.test(response.headers()['content-type']||''),'MIME type on '+path)
  return response
}
async function preflight(){
  stage='checking public shell'
  const shell=await get(app,/^text\/html\b/i)
  const html=await shell.text()
  requireCheck(html.includes('id="world"')&&html.includes('src="./main.mjs"')&&html.includes('href="./hotel.css"')&&html.includes('href="./fixtures.css"'),'Unexpected HTML')
  const policy=shell.headers()['content-security-policy']||''
  requireCheck(/(?:^|;)\s*(?:default-src|script-src)\s/i.test(policy),'No enforcing script policy')
  const sources=new Map()
  for(const clause of policy.split(';')){
    const [name,...tokens]=clause.trim().split(/\s+/)
    if(name&&!sources.has(name))sources.set(name,new Set(tokens))
  }
  const rules=(...names)=>[...names,'default-src'].map(k=>sources.get(k)).find(Boolean)??new Set()
  const scripts=rules('script-src'), connect=rules('connect-src')
  requireCheck(scripts.has("'self'")&&!scripts.has('*'),'Missing or unrestricted script policy')
  requireCheck(rules('frame-src','child-src').has("'self'"),'No same-origin cabinet frames')
  requireCheck(rules('worker-src','child-src','script-src').has("'self'"),'No same-origin workers')
  requireCheck(rules('style-src').has("'self'")&&!rules('style-src').has("'unsafe-inline'"),'Unexpected inline style policy')
  requireCheck(connect.has("'self'")&&(connect.has('wss:')||connect.has('wss://'+new URL(origin).host)||connect.has(origin.replace(/^http/,'ws')+world)),'Missing WebSocket policy')
  stage='checking modules and stylesheet'
  const main=await get(app+'main.mjs',js)
  requireCheck((await main.text()).includes('./sync.mjs'),'Wrong entry module')
  const worker=await get(app+'sw.mjs',js)
  requireCheck((await worker.text()).includes('caches.open'),'Shell worker missing')
  await get(app+'hotel.css',/^text\/css\b/i)
  await get(app+'fixtures.css',/^text\/css\b/i)
  stage='checking catalog'
  const catalog=await (await get('/try/store/api',/^application\/json\b/i)).json()
  requireCheck(catalog.actor?.guest===true,'Not a guest session')
  requireCheck(catalog.listings?.some(g=>g.id==='super'&&g.namespace==='id'&&!g.hidden&&g.launch===app),'No public Super listing')
  stage='checking HTTP upgrade guard'
  await get(world,null,426)
}

async function join(mobile) {
  const context=await browser.newContext({viewport:mobile?{width:390,height:844}:{width:1152,height:768},
    isMobile:mobile,hasTouch:mobile,serviceWorkers:'allow'})
  const page=await context.newPage()
  const probe={context,page,peers:new Set(),left:new Set(),id:null,welcome:false,ack:false,connections:0}
  probes.push(probe)
  // Keep all production output free of profile data, packet contents, cookies,
  // query strings, page source, console messages and third-party URLs.
  page.on('pageerror',()=>faults.add('Unhandled browser error'))
  page.on('response',r=>{
    const type=r.request().resourceType()
    if(type==='script' && (!r.ok()||!js.test(r.headers()['content-type']||'')))faults.add('Unusable script response')
    if(type==='stylesheet' && !r.ok())faults.add('Unusable stylesheet')
  })
  await page.addInitScript(()=>{
    window.__releasePolicyViolations=0
    addEventListener('securitypolicyviolation',event=>{
      if(event.disposition==='enforce')window.__releasePolicyViolations++
    })
  })
  await context.route('**/*',route=>{
    // Chromium may keep the service worker online after setOffline(true).
    // Cut the entire context before switching the page and its socket.
    if(probe.goingOffline)return route.abort('internetdisconnected')
    const request=route.request(), url=new URL(request.url())
    const readonly=request.method()==='GET'||request.method()==='HEAD'||
      (request.method()==='POST'&&url.pathname==='/try/store/save-session'&&request.postData()==='{"op":"status"}')
    if(url.origin===origin&&readonly)return route.continue()
    faults.add('Unexpected external or mutating HTTP request')
    return route.abort()
  })
  page.on('websocket',socket=>{
    const url=new URL(socket.url())
    if(url.pathname!==world||url.host!==new URL(origin).host||url.protocol!==(origin.startsWith('https:')?'wss:':'ws:')){
      faults.add('Unexpected socket endpoint')
      return
    }
    probe.connections++
    socket.on('socketerror',()=>{if(!probe.goingOffline)faults.add('Socket error')})
    socket.on('framesent',({payload})=>{
      try{
        const packet=JSON.parse(payload)
        if(!['hi','ping','pose'].includes(packet.type)||packet.points?.length)faults.add('Unexpected outgoing action')
      }catch{faults.add('Unexpected client frame')}
    })
    socket.on('framereceived',({payload})=>{
      try{
        const m=JSON.parse(payload)
        if(m.type==='welcome'){
          probe.id=m.player.id
          probe.welcome=/^g-[a-f0-9]{32}$/.test(probe.id)&&m.player.x===-550&&m.player.y===2950
          for(const p of m.people)probe.peers.add(p.id)
        }
        if(m.type==='ack'&&m.x===-550&&m.y===2950)probe.ack=true
        if(m.type==='pose')probe.peers.add(m.player.id)
        if(m.type==='poses')for(const p of m.players)if(p.id!==probe.id)probe.peers.add(p.id)
        if(m.type==='leave'){probe.peers.delete(m.id);probe.left.add(m.id)}
        if(m.type==='recover')faults.add('Unexpected position correction')
      }catch{faults.add('Unexpected server frame')}
    })
  })
  const before=performance.now()
  const res=await page.goto(origin+app,{waitUntil:'domcontentloaded',timeout:25000})
  requireCheck(res?.status()===200&&page.url()===origin+app,'Shell navigation failed')
  await checkSoon(()=>probe.welcome&&probe.ack,'Missing guest welcome or acknowledgement')
  await page.waitForFunction(()=>document.querySelector('#status')?.textContent.includes('Online')&&
    document.querySelector('#world')?.dataset.x==='-550'&&document.querySelector('#world')?.dataset.y==='2950',
    null,{timeout:12000})
  const rendered=await page.evaluate(()=>{
    const canvas=document.querySelector('#world'),ctx=canvas.getContext('2d')
    const data=ctx.getImageData(0,0,canvas.width,canvas.height).data
    const colors=new Set()
    for(let i=0;i<data.length;i+=4*131)colors.add((data[i]<<16)+(data[i+1]<<8)+data[i+2])
    return colors.size>20 && document.getElementById('room').textContent==='Reception'
  })
  requireCheck(rendered,'Reception did not render')
  console.log(mobile?'Phone':'Desktop','online, acknowledged and rendered in',Math.round(performance.now()-before)+'ms')
  return probe
}
let browserRequest
try{
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',headless:true})
  console.log('Target',origin===official?'public Launchpad':'configured preview')
  browserRequest=(await browser.newContext()).request
  await preflight()
  stage='opening first guest'
  const first=await join(false)
  stage='opening second guest'
  const second=await join(true)
  stage='verifying two-way presence'
  requireCheck(first.id!==second.id,'Guest identity collision')
  await checkSoon(()=>first.peers.has(second.id)&&second.peers.has(first.id),'Peer visibility mismatch')
  await mkdir(out,{recursive:true})
  for(const [i,{page,connections}] of probes.entries()){
    requireCheck(connections===1,'Socket unexpectedly reconnected')
    await page.waitForFunction(()=>Number(document.querySelector('#status').textContent.split('·').at(-1))>=2,null,{timeout:8000})
    requireCheck(await page.evaluate(()=>window.__releasePolicyViolations===0),'Enforced CSP violation')
    // The sign is the only capture. Hide the entire world including chat.
    await page.locator('#hud .sign').screenshot({path:resolve(out,'super-release-'+(i?'phone':'desktop')+'.png'),
      style:'#world { visibility: hidden !important }',timeout:8000})
  }
  stage='waiting for the fresh shell worker'
  await second.page.waitForFunction(()=>navigator.serviceWorker?.controller?.scriptURL===location.origin+'/try/super/sw.mjs')
  // No movement while connected. Only change local control preferences in
  // this new guest profile and check that the cached shell can restore them.
  stage='setting up mobile controls'
  const phone=second.page
  await phone.locator('#settings').tap()
  for(const [key,value] of [['runMode','toggle'],['cameraZoom','0.8'],['tapWalk','true']])
    await phone.locator('#pref-'+key).selectOption(value)
  await phone.locator('#exit').tap()
  stage='verifying offline departure'
  second.goingOffline=true
  await second.context.setOffline(true)
  second.context.on('response',response=>{
    if(!response.fromServiceWorker())faults.add('Network response during offline probe')
  })
  await checkSoon(()=>first.left.has(second.id)&&!first.peers.has(second.id),'Missing leave notification')
  requireCheck(await first.page.locator('#status').innerText().then(t=>t.includes('Online')),'Remaining visitor disconnected')
  // The initial offline reload and a warm one share the same fresh guest.
  // Keep just counters. Error text, DOM, raw input and storage may be private.
  await phone.addInitScript(()=>{
    const counts=window.__controlEvents={down:0,up:0,cancel:0,blur:0,resize:0}
    for(const type of ['blur','resize'])addEventListener(type,()=>counts[type]++)
    for(const type of ['down','up','cancel'])addEventListener('pointer'+type,e=>{
      if(e.target?.closest?.('#run'))counts[type]++
    },true)
  })
  for(const pass of ['first','warm']){
    stage=pass+' offline reload'
    const reload=await phone.reload({waitUntil:'domcontentloaded',timeout:18000})
    requireCheck(reload?.fromServiceWorker()&&reload.status()===200,'No offline shell response')
    stage=pass+' offline reception'
    await phone.waitForFunction(()=>document.getElementById('status')?.textContent.includes('Offline')&&
      document.querySelector('#world')?.dataset.x==='-550'&&document.getElementById('room')?.textContent==='Reception',
      null,{timeout:12000})
    stage=pass+' saved controls'
    requireCheck(await phone.evaluate(()=>{
      const prefs=JSON.parse(localStorage.getItem('super.guest.controls'))
      return prefs?.tapWalk===true&&prefs.runMode==='toggle'&&prefs.cameraZoom===0.8
    }),'Unexpected guest preferences')
    stage=pass+' visible controls'
    await phone.locator('#controls[data-mode=toggle]').waitFor()
    for(const active of [true,false]){
      stage=pass+' run tap '+active
      await phone.locator('#run').tap()
      stage=pass+' run latch '+active
      await phone.locator('#run[aria-pressed="'+active+'"]').waitFor()
    }
    console.log('PASS •',pass,'offline reload, saved settings and Run')
  }
  for(const [x,y,seated] of [[-725,3050,false],[-920,3040,false],[-1084,3036,true]]){
    stage='locating offline target '+x
    await phone.waitForTimeout(450)
    const point=await phone.locator('#world').evaluate((c,[x,y])=>{
      const m=c.getContext('2d').getTransform()
      const X=(m.a*x+m.e)*c.clientWidth/c.width,Y=(m.d*y+m.f)*c.clientHeight/c.height
      if(document.elementFromPoint(X,Y)!==c)return null
      // Observe the next tap without waiting for a particular camera frame.
      // Keep only counts and error ranges, never a position or page content.
      const trace=window.__walkTrace={down:0,up:0,cancel:0,loss:0,started:false}
      const range=n=>n<2?'near':n<4?'within':'outside'
      const abort=new AbortController()
      for(const [name,key] of [['pointerdown','down'],['pointerup','up'],['pointercancel','cancel'],['lostpointercapture','loss']]){
        c.addEventListener(name,e=>{
          trace[key]++
          if(key==='down'||key==='up'){
            const t=c.getContext('2d').getTransform()
            const dx=(e.clientX*c.width/c.clientWidth-t.e)/t.a-x
            const dy=(e.clientY*c.height/c.clientHeight-t.f)/t.d-y
            trace[key+'Error']=range(Math.hypot(dx,dy))
          }
        },{capture:true,signal:abort.signal})
      }
      window.__endWalkObservation=()=>abort.abort()
      return [X,Y]
    },[x,y])
    requireCheck(point,'Target behind phone controls')
    stage='offline approach '+x
    await phone.touchscreen.tap(...point)
    await phone.waitForFunction(([x,y,seated])=>{
      const state=document.querySelector('#world').dataset
      if(state.motion==='walking'||state.motion==='moving')window.__walkTrace.started=true
      return seated?state.motion==='seated':state.motion==='idle'&&Math.hypot(+state.x-x,+state.y-y)<4
    },[x,y,seated],{timeout:9000})
    await phone.evaluate(()=>window.__endWalkObservation())
  }
  stage='standing from reception seat'
  await phone.locator('#act').tap()
  await phone.locator('#world[data-motion=idle]').waitFor()
  console.log('PASS • public settings, offline reload, sprint toggle, tap walking, sit and stand')
  requireCheck(second.connections===1,'Unexpected reconnect while offline')
  await second.context.close()
  requireCheck(!faults.size,'Client errors during release check')
  console.log('PASS • Super release, two distinct online guests, reciprocal presence, departure and offline worker reload')
}catch{
  if(probes[1]?.goingOffline){
    const snapshot=await probes[1].page.evaluate(()=>{
      const run=document.getElementById('run'), events=window.__controlEvents
      const box=run?.getBoundingClientRect()
      return {
        floor:['down','up','cancel','loss','downError','upError','started'].map(k=>{
          const v=window.__walkTrace?.[k]
          return Number.isSafeInteger(v)||[true,false,'near','within','outside'].includes(v)?v:null
        }),
        visible:!!(box?.width&&box.height),
        hit:!!box&&!!run.contains(document.elementFromPoint(box.x+box.width/2,box.y+box.height/2)),
        pressed:run?.getAttribute('aria-pressed')==='true',
        toggle:document.getElementById('controls')?.dataset.mode==='toggle',
        seated:document.getElementById('world')?.dataset.motion==='seated',
        counts:['down','up','cancel','blur','resize'].map(k=>Number.isSafeInteger(events?.[k])?events[k]:null)
      }
    }).catch(()=>null)
    console.error('Offline phone (down/up/cancel/blur/resize)',snapshot)
  }
  console.error('FAIL •',stage,[...faults].join(', ')||'Timeout or transport failure')
  process.exitCode=1
}finally{
  await browser?.close().catch(()=>{})
}
