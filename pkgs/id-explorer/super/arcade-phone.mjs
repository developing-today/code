// Run from pkgs/id-explorer with node super/arcade-phone.mjs and CHROME_BIN.
// For real Bricks play, set MIDWAY_STAGE=starter-stage.cabinet after running
// node player/fixture-midway.mjs.
// Isolated smoke server follows smoke.mjs. Exercise actual mobile input and
// hit testing with a guest profile, no live sockets and no privileged actions.
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { once } from 'node:events'
import { mkdir, readFile } from 'node:fs/promises'
import { resolve, sep, extname } from 'node:path'
import { chromium } from 'playwright-core'

if (process.argv.length !== 2) throw new Error('Usage: node super/arcade-phone.mjs')
const root=process.cwd()
const player=process.env.MIDWAY_STAGE&&resolve(process.env.MIDWAY_STAGE,'try')
const out=resolve(root,'../../target/fleet-output')
const contentTypes={
  '.mjs':'text/javascript','.js':'text/javascript','.css':'text/css',
  '.html':'text/html','.svg':'image/svg+xml','.wasm':'application/wasm','.png':'image/png','.json':'application/json',
}
const server=createServer(async(req,res)=>{
  const path=new URL(req.url,'http://localhost').pathname
  if (path==='/try/store/api') {
    res.writeHead(200,{'content-type':'application/json','cache-control':'private, no-store'})
    return res.end(JSON.stringify({actor:{guest:true},listings:[]}))
  }
  if(player&&/^\/try\/(player|community)\//.test(path)&&req.method==='GET'){
    if(path==='/try/player/profile'){
      res.writeHead(200,{'content-type':'application/json'})
      return res.end('{"id":null}')
    }
    const entry=path==='/try/player/'
    const file=resolve(player,entry?'player/index.html':path.slice(5))
    const type=contentTypes[extname(file)]
    if(type&&file.startsWith(player+sep))try{
      const data=await readFile(file)
      res.writeHead(200,{'content-type':type})
      return res.end(entry?data.toString().replace('<body>','<body data-launchpad>'):data)
    }catch{}
    res.writeHead(404);return res.end()
  }
  if(path==='/try/player/'){
    res.writeHead(200,{'content-type':'text/html'})
    res.end('<!doctype html><html><body><button>Fixture</button></body></html>');return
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
// Observe the transform after the camera settles and tap in screen space.
await mkdir(out,{recursive:true})
server.listen(0,'127.0.0.1')
await once(server,'listening')
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN,headless:true})
const context=await browser.newContext({viewport:{width:390,height:844},hasTouch:true,isMobile:true,serviceWorkers:'block'})
const page=await context.newPage(),errors=[]
page.setDefaultTimeout(12000)
page.on('pageerror',e=>errors.push(e.message))
await page.addInitScript(()=>{
  Object.defineProperty(navigator,'onLine',{value:false})
  window.WebSocket=class {constructor(){throw Error('Offline')}}
})
const capture=name=>page.screenshot({path:resolve(out,'super-'+name+'.png')})
const state=()=>page.locator('#world').evaluate(c=>[+c.dataset.x,+c.dataset.y,c.dataset.motion])
const motion=state=>page.locator('#world[data-motion="'+state+'"]').waitFor()
const tap=async(x,y,expected='idle')=>{
  await page.waitForTimeout(450)
  const where=await page.locator('#world').evaluate((c,[x,y])=>{
    const m=c.getContext('2d').getTransform()
    const X=(m.a*x+m.e)*c.clientWidth/c.width,Y=(m.d*y+m.f)*c.clientHeight/c.height
    return {X,Y,id:document.elementFromPoint(X,Y)?.id}
  },[x,y])
  console.log('Tap',x,y,where,await state())
  assert.equal(where.id,'world')
  await page.touchscreen.tap(where.X,where.Y)
  if(expected==='idle'){
    await page.waitForFunction(([x,y])=>{
      const p=document.getElementById('world').dataset
      return p.motion==='idle'&&Math.hypot(+p.x-x,+p.y-y)<4
    },[x,y])
  }else if(expected==='game')await page.locator('#panel.game-view').waitFor()
  else await motion(expected)
}
try{
  await page.goto('http://127.0.0.1:'+server.address().port+'/try/super/')
  await motion('idle')
  await page.locator('#settings').tap()
  for(const [k,v] of [['cameraZoom','0.8'],['tapWalk','true'],['fullScreen','false']])
    await page.locator('#pref-'+k).selectOption(v)
  await capture('settings')
  await page.locator('#exit').tap()
  await page.reload()
  await motion('idle')
  await tap(-725,3050)
  await tap(-920,3040)
  await tap(-1084,3036,'seated')
  await page.waitForTimeout(500)
  await capture('chair')
  await page.locator('#act').tap()
  await motion('idle')
  await tap(-720,3020,'walking')
  await page.keyboard.down('ArrowUp')
  await page.waitForTimeout(140)
  await page.keyboard.up('ArrowUp')
  await motion('idle')
  assert.ok((await state())[0]<-900)
  await page.reload()
  await motion('idle')
  // Walk around reception, through the corridor, into the arcade.
  for(const point of [[-740,2675],[-725,2360],[-725,2060],[-725,1760],[-725,1320],[-545,1310]])await tap(...point)
  if(player)await tap(-375,1310)
  await capture('arcade-approach')
  await tap(player?-289:-445,1450,'game')
  const iframe=page.locator('#panel iframe')
  const addr=new URL(await iframe.getAttribute('src'))
  assert.equal(addr.searchParams.get('cabinet'),'1')
  assert.equal(addr.searchParams.get('app'),player?'bricks':'cave-copter')
  const child=page.frameLocator('#panel iframe')
  if(player){
    await child.locator('body[data-state="ready"][data-midway="bricks"][data-cabinet="play"]').waitFor({state:'attached'})
    await child.locator('#pause').tap()
    assert.equal(await child.locator('#pause').textContent(),'Pause')
    await child.locator('#pause').tap()
    assert.equal(await child.locator('#pause').textContent(),'Resume')
    await child.locator('#step').tap()
  }
  const before=await state()
  for(const [width,height] of [[320,568],[390,844],[740,320]]){
    await page.setViewportSize({width,height})
    await page.waitForTimeout(180)
    const rect=await iframe.boundingBox()
    // Viewport oracle: a full-height iframe shifted down by even one row of
    // chrome clips its bottom controls. Check all four edges and hit testing.
    assert.ok(Math.abs(rect.x)<=1&&Math.abs(rect.y)<=1&&
      Math.abs(rect.x+rect.width-width)<=1&&Math.abs(rect.y+rect.height-height)<=1,JSON.stringify(rect))
    assert.equal(await iframe.evaluate(el=>document.elementFromPoint(innerWidth/2,innerHeight-2)===el),true)
    assert.equal(await page.locator('#content a, #content > button').count(),0)
    const menu=page.locator('.cabinet-tools')
    const chat=page.getByRole('button',{name:'Cabinet chat',exact:true})
    const scores=page.locator('.cabinet-scores-toggle')
    assert.equal(await chat.isVisible(),false)
    await menu.tap()
    await chat.waitFor()
    await page.getByRole('button',{name:/ forums$/i}).waitFor()
    assert.equal(await page.locator('#panel > header').evaluate(el=>el.scrollWidth<=el.clientWidth),true)
    await scores.tap()
    const drawer=page.locator('.cabinet-scores')
    await drawer.waitFor()
    assert.ok((await page.locator('#exit').boundingBox()).y+44<=(await drawer.boundingBox()).y)
    // Dismiss one layer at a time without unmounting or reloading the game.
    await page.keyboard.press('Escape')
    await drawer.waitFor({state:'detached'})
    assert.equal(await scores.evaluate(el=>el===document.activeElement),true)
    await page.keyboard.press('Escape')
    assert.equal(await menu.getAttribute('aria-expanded'),'false')
    assert.equal(await iframe.isVisible(),true)
    if(player){
      assert.equal(await child.locator('#session-tabs:visible,#midway:visible,#player-card:visible').count(),0)
      await capture('bricks-'+width)
    }
  }
  await page.locator('#exit').tap()
  await motion('idle')
  assert.equal(await page.locator('#panel > header button').count(),1)
  assert.deepEqual((await state()).slice(0,2),before.slice(0,2))
  assert.equal(await page.evaluate(()=>document.activeElement.id),'world')
  assert.deepEqual(errors,[])
  console.log('PASS touch walk, selected chair, stand, cancellation, walking arrival, full window, same position and focus')
} catch(error){
  console.log('Failed at',await state(),await page.locator('#hint').textContent(),errors)
  await capture('arcade-phone-failure')
  throw error
} finally {await browser.close();server.close()}
