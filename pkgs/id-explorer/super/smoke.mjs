// Usage from pkgs/id-explorer: node super/smoke.mjs [--startup-only].
// Oracle: the real offline client receives pointer and keyboard input, draws the
// floor, crosses the plant passage and opens a cabinet from a standing position.
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { once } from 'node:events'
import { mkdir, readFile } from 'node:fs/promises'
import { resolve, sep, extname } from 'node:path'
import { chromium } from 'playwright-core'

const args=process.argv.slice(2)
const startupOnly=args.length===1&&args[0]==='--startup-only'
if(args.length&&!startupOnly)throw new Error('Usage: node super/smoke.mjs [--startup-only]')
const root=process.cwd()
const out=resolve(root,'../../target/fleet-output')
const contentTypes={
  '.mjs':'text/javascript','.js':'text/javascript','.css':'text/css',
  '.html':'text/html','.svg':'image/svg+xml','.png':'image/png','.json':'application/json',
}
const server=createServer(async(req,res)=>{
  const path=new URL(req.url,'http://localhost').pathname
  if (path==='/try/store/api') {
    res.writeHead(200,{'content-type':'application/json','cache-control':'private, no-store'})
    return res.end(JSON.stringify({actor:{guest:true},listings:[]}))
  }
  const file=resolve(root,path==='/try/super/'?'super/index.html':path.slice('/try/'.length))
  const type=contentTypes[extname(file)]
  if(req.method==='GET'&&path.startsWith('/try/')&&file.startsWith(root+sep)&&type) {
    try {
      // Make overlap observable even on loopback. No real network or user data.
      if(path==='/try/super/main.mjs')await new Promise(resolve=>setTimeout(resolve,120))
      const bytes=await readFile(file)
      res.writeHead(200,{'content-type':type})
      return res.end(bytes)
    } catch {}
  }
  res.writeHead(404)
  res.end()
})

async function check(browser,url,mobile) {
  const viewport=mobile?{width:390,height:844}:{width:1240,height:780}
  const context=await browser.newContext({viewport,hasTouch:mobile,isMobile:mobile,serviceWorkers:'block'})
  const page=await context.newPage()
  const errors=[]
  let apiRequests=0
  page.on('request',req=>{if(new URL(req.url()).pathname==='/try/store/api')apiRequests++})
  const capture=name=>page.screenshot({path:resolve(out,'super-'+name+'.png'),timeout:10000})
  page.on('pageerror',error=>{errors.push(error.message); console.error(error)})
  page.on('response',response=>{
    if(response.status()>=400 && response.request().resourceType()==='script')errors.push('Missing '+response.url())
  })
  await page.addInitScript(()=>{
    // This exercise covers disconnected play. Server integration has its own tests.
    Object.defineProperty(navigator,'onLine',{value:false})
    window.WebSocket=class { constructor(){throw new Error('Socket disabled in smoke test')} }
  })
  const world=page.locator('#world')
  const panel=page.locator('#panel')
  const report=()=>world.evaluate(c=>({x:Number(c.dataset.x),y:Number(c.dataset.y),room:document.querySelector('#room').textContent}))
  const route=async(key,axis,threshold)=>{
    const direction=key==='ArrowDown'||key==='ArrowRight'?1:-1
    await page.keyboard.down(key)
    try {
      await page.waitForFunction(([a,t,d])=>d*(Number(document.querySelector('#world').dataset[a])-t)>=0,[axis,threshold,direction],{timeout:30000})
    } finally {await page.keyboard.up(key)}
    console.log(key,await report())
  }
  async function controls() {
    const touchControls=['#act','#jump','#stick']
    if(mobile) {
      const mode=await page.locator('#controls').getAttribute('data-mode')
      assert.ok(['hold','toggle','edge'].includes(mode), 'Unknown Run mode')
      if(mode==='edge') {
        assert.equal(await page.locator('#run').isHidden(),true,'Edge sprint must not show a redundant Run button')
        assert.match(await page.locator('#stick').getAttribute('aria-label')??'',/outer rim to run/i)
      } else touchControls.push('#run')
    }
    for(const selector of ['#world','#talk','#menu',...(mobile?touchControls:['#keys'])]) {
      const box=await page.locator(selector).boundingBox()
      assert.ok(box && box.width>0 && box.height>0 && box.x+box.width/2>0 && box.y+box.height/2>0 &&
        box.x+box.width/2<page.viewportSize().width && box.y+box.height/2<page.viewportSize().height,selector+' outside viewport')
    }
    assert.match(await page.locator(mobile?'#act':'#keys').innerText(),/X/i)
  }
  try {
    await page.goto(url,{waitUntil:'load'})
    await page.waitForFunction(()=>document.querySelector('#room')?.textContent.includes('Reception') &&
      document.querySelector('#world')?.dataset.x==='-550',{},{timeout:10000})
    const start=await page.evaluate(()=>{
      const timing=path=>performance.getEntriesByName(location.origin+path,'resource')[0]
      const started=performance.getEntriesByName('super:first-frame','mark')[0]?.startTime
      // Count only same-origin transfers which completed by the first draw.
      // Paint entries describe document paint, not when the game drew.
      const entries=[...performance.getEntriesByType('navigation'),...performance.getEntriesByType('resource')]
        .filter(entry=>new URL(entry.name).origin===location.origin&&entry.responseEnd>0&&entry.responseEnd<=started)
      return {
        apiStart:timing('/try/store/api')?.startTime,
        moduleEnd:timing('/try/super/main.mjs')?.responseEnd,
        firstFrame:started,
        firstPaint:performance.getEntriesByName('first-paint','paint')[0]?.startTime ?? null,
        firstContentfulPaint:performance.getEntriesByName('first-contentful-paint','paint')[0]?.startTime ?? null,
        completedByFirstFrame:entries.length,
        transferredByFirstFrameBytes:entries.reduce((total,entry)=>total+entry.transferSize,0),
      }
    })
    assert.equal(apiRequests,1,'Catalog requested more than once')
    assert.ok(start.apiStart<start.moduleEnd,'Catalog did not overlap entry module')
    assert.ok(start.firstFrame>=start.moduleEnd,'Missing first rendered frame')
    assert.ok(start.completedByFirstFrame>0,'No same-origin request finished by the first rendered frame')
    assert.ok(start.transferredByFirstFrameBytes>0,'Missing same-origin transfer sizes')
    console.log('SUPER_STARTUP_SAMPLE',JSON.stringify({fixture:'cold-loopback-offline',viewport:mobile?'phone':'desktop',catalogRequests:apiRequests,...start}))
    if(startupOnly){
      assert.deepEqual(errors,[])
      return
    }
    await controls()
    assert.equal((await report()).y,2950)
    const colors=await world.evaluate(c=>{
      const ctx=c.getContext('2d')
      const {data}=ctx.getImageData(0,0,c.width,c.height)
      const colors=new Set()
      for(let i=0;i<data.length;i+=4*59)colors.add((data[i]<<16)+(data[i+1]<<8)+data[i+2])
      return colors.size
    })
    assert.ok(colors>20,'Canvas lacks floor and furniture detail')
    if(mobile) {
      await capture('portrait')
      await page.locator('#talk').tap()
      await page.locator('#compose input').fill('draft')
      await page.locator('#cancel').tap()
      assert.equal(await page.locator('#compose').isVisible(),false)
      await page.locator('#jump').tap()
      const pad=await page.locator('#stick').boundingBox()
      const cdp=await context.newCDPSession(page)
      const x=pad.x+pad.width/2,y=pad.y+pad.height/2
      const send=(type,touchPoints)=>cdp.send('Input.dispatchTouchEvent',{type,touchPoints})
      await send('touchStart',[{x,y,id:1}])
      await send('touchMove',[{x:x+pad.width*.38,y,id:1}])
      try {
        await page.waitForFunction(()=>Number(document.querySelector('#world').dataset.x)>-520,null,{timeout:5000})
      } finally {await send('touchEnd',[])}
      await page.setViewportSize({width:844,height:390})
      await page.waitForFunction(()=>innerWidth>innerHeight)
      await controls()
      await capture('landscape')
      await page.locator('#menu').tap()
      await panel.waitFor({state:'visible',timeout:5000})
      await capture('menu')
      // Touch playback exercises an IndexedDB write, a page read, offline
      // attribution and the two-step local deletion flow in the guest profile.
      const tap=label=>panel.getByRole('button',{name:label,exact:true}).tap({timeout:5000})
      await tap('Route journal')
      const position=panel.getByRole('slider',{name:'Event number'})
      await position.waitFor({state:'visible',timeout:8000})
      assert.match(await panel.innerText(),/\* Offline/)
      await tap('Next event')
      assert.equal(Number(await position.inputValue()),Math.min(1,Number(await position.getAttribute('max'))))
      await tap('Play')
      await capture('journal')
      await tap('Around me')
      const frameSlider=panel.getByRole('slider',{name:'Room frame'})
      await frameSlider.waitFor({state:'visible',timeout:5000})
      await tap('Next frame')
      assert.equal(Number(await frameSlider.inputValue()),Math.min(1,Number(await frameSlider.getAttribute('max'))))
      await capture('nearby')
      await tap('Back to journal')
      await tap('Clear local journal')
      await tap('Confirm local clear')
      await panel.getByText(/No more cached pages/).waitFor({state:'visible',timeout:5000})
      assert.equal(await position.count(),0,'Clearing the journal leaves no playable local page')
    }else{
      await capture('reception')
      // Reception-to-Atrium wall at y=2640 is solid; bypass east through Hall.
      await route('ArrowDown','y',3250)
      await route('ArrowRight','x',928)
      await route('ArrowUp','y',2230)
      await route('ArrowLeft','x',-710)
      assert.match((await report()).room,/Atrium/)
      await capture('atrium')
      await route('ArrowUp','y',1310)
      assert.match((await report()).room,/Arcade/)
      // Reach the first cabinet on its front side. This plays the bundled
      // game without depending on an unrelated app or a simulated endpoint.
      await route('ArrowLeft','x',-1266)
      await route('ArrowDown','y',1388)
      await capture('arcade')
      await page.keyboard.press('x')
      await panel.waitFor({state:'visible',timeout:5000})
      assert.equal(await panel.locator('#title').innerText(),'Rally')
      const click=selector=>panel.locator(selector).click({timeout:5000})
      await click('[data-practice]')
      assert.match(await panel.locator('.rally output').innerText(),/Practice \*/)
      await page.keyboard.down('ArrowRight')
      await page.waitForTimeout(180)
      await page.keyboard.up('ArrowRight')
      await click('[data-pause]')
      await click('[data-tick]')
      assert.equal(await panel.locator('[data-pause]').innerText(),'Resume')
      await capture('cabinet')
      await click('[data-pause]')
      await click('[data-end]')
      await click('[data-replay]')
      await panel.locator('[aria-label="Replay position"]').waitFor({state:'visible',timeout:5000})
      await click('#exit')
      await route('ArrowUp','y',1310)
      // Slot seven is the original rhythm cabinet across the main aisle.
      await route('ArrowRight','x',-601)
      await route('ArrowDown','y',1388)
      await page.keyboard.press('x')
      await panel.waitFor({state:'visible',timeout:5000})
      assert.equal(await panel.locator('#title').innerText(),'Lanterns')
      await click('[data-start="rush"]')
      await page.keyboard.press('f')
      await click('[data-pause]')
      await click('[data-lane="1"]')
      await click('[data-step]')
      assert.match(await panel.locator('output').innerText(),/Paused.*Offline/)
      await click('[data-retry]')
      await page.waitForTimeout(1600)
      await capture('lanterns')
      await panel.locator('[data-watch]').waitFor({state:'visible',timeout:45000})
      await click('[data-watch]')
      await panel.locator('input[type=range]').waitFor({state:'visible',timeout:4000})
      assert.match(await panel.locator('output').innerText(),/Watching/)
      await click('#exit')
      await route('ArrowUp','y',1310)
      await route('ArrowRight','x',424)
      assert.match((await report()).room,/Backroom/)
      await capture('backroom')
      await page.keyboard.press('x')
      await panel.locator('[data-hit]').waitFor({state:'visible',timeout:5000})
      assert.equal(await panel.locator('#title').innerText(),'Pool')
      await click('[data-edit]')
      assert.equal(await panel.locator('[data-edit]').getAttribute('aria-pressed'),'true')
      await capture('pool')
    }
    assert.deepEqual(errors,[])
    console.log('PASS',mobile?'Touch input and two phone orientations':'Reception → Atrium → Rally practice and replay → Lanterns replay → Pool')
  }catch(error){
    console.error('Smoke failure',await report().catch(()=>null),errors)
    await capture(mobile?'touch-failure':'keyboard-failure').catch(()=>{})
    throw error
  }finally{await context.close()}
}

async function checkText(browser,url) {
  const context=await browser.newContext({viewport:{width:320,height:600},serviceWorkers:'block'})
  try{
    const page=await context.newPage(),errors=[]
    page.on('pageerror',error=>errors.push(error.message))
    // Simulate only the unavailable world renderer. All real hotel code,
    // keyboard events and modal behavior run normally.
    await page.addInitScript(()=>{
      const get=HTMLCanvasElement.prototype.getContext
      HTMLCanvasElement.prototype.getContext=function(...args){
        return this.id==='world'?null:get.apply(this,args)
      }
    })
    await page.goto(url)
    const title=page.locator('#title')
    const room=page.locator('#content p').first()
    await page.getByRole('heading',{name:'Read the room'}).waitFor({timeout:10000})
    assert.match(await room.innerText(),/Reception.*Offline.*Press X.*Reception desk.*North/s)
    assert.ok(await room.evaluate(p=>p===document.activeElement))
    await page.getByLabel('Include nearby guest count').check()
    await page.getByRole('button',{name:'Refresh',exact:true}).click()
    assert.doesNotMatch(await room.innerText(),/guest/i)
    await page.keyboard.press('Escape')
    await page.locator('#panel').waitFor({state:'hidden'})
    assert.ok(await page.locator('#world').evaluate(c=>c===document.activeElement))
    await page.keyboard.press('r')
    await page.getByRole('heading',{name:'Read the room'}).waitFor({timeout:3000})
    assert.equal(await page.getByLabel('Include nearby guest count').isChecked(),false)
    await page.keyboard.press('Escape')
    await page.keyboard.press('x')
    await page.getByRole('heading',{name:'Reception',exact:true}).waitFor({timeout:3000})
    assert.equal(await title.innerText(),'Reception')
    assert.deepEqual(errors,[])
    console.log('PASS No-canvas room, focus, refresh, offline privacy, R and X')
  }finally{await context.close()}
}

await mkdir(out,{recursive:true})
server.listen(0,'127.0.0.1')
await once(server,'listening')
let browser
try{
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',headless:true})
  const url='http://127.0.0.1:'+server.address().port+'/try/super/'
  if(!startupOnly)await checkText(browser,url)
  const results=await Promise.allSettled([check(browser,url,false),check(browser,url,true)])
  for(const result of results)if(result.status==='rejected')throw result.reason
}finally{
  await browser?.close()
  server.close()
}
