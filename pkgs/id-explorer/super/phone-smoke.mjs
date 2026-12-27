// Run from pkgs/id-explorer with node super/phone-smoke.mjs and CHROME_BIN.
// Isolated smoke server follows smoke.mjs. Exercise actual mobile input and
// hit testing with a guest profile, no live sockets and no privileged actions.
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { once } from 'node:events'
import { mkdir, readFile } from 'node:fs/promises'
import { resolve, sep, extname } from 'node:path'
import { chromium } from 'playwright-core'

if (process.argv.length !== 2) throw new Error('Usage: node super/phone-smoke.mjs')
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

async function verify(browser,url){
  const context=await browser.newContext({viewport:{width:320,height:568},hasTouch:true,isMobile:true,serviceWorkers:'block'})
  const page=await context.newPage(),errors=[]
  const cdp=await context.newCDPSession(page)
  page.setDefaultTimeout(8000)
  page.on('pageerror',e=>errors.push(e.message))
  await page.addInitScript(()=>{
    Object.defineProperty(navigator,'onLine',{value:false})
    window.controlEvents=[]
    for(const name of ['pointerdown','pointerup','pointercancel','lostpointercapture','click','resize','blur']){
      addEventListener(name,e=>{
        const button=document.getElementById('run')
        const r=button?.getBoundingClientRect()
        window.controlEvents.push([name,e.target.id||e.target.tagName,e.clientX,e.clientY,e.detail,e.pointerType,e.pointerId,e.button,r?.x,r?.y,button?.getAttribute('aria-pressed')])
        if(window.controlEvents.length>15)window.controlEvents.shift()
      },true)
    }
    window.WebSocket=class { constructor(){throw Error('Phone test offline')} }
  })
  const send=(type,...touchPoints)=>cdp.send('Input.dispatchTouchEvent',{type,touchPoints})
  const capture=name=>page.screenshot({path:resolve(out,'super-phone-'+name+'.png')})
  const tap=id=>page.locator('#'+id).tap()
  const select=(key,value)=>page.locator('#pref-'+key).selectOption(value)
  const value=key=>page.locator('#pref-'+key).inputValue()
  const done=async()=>{
    await page.getByRole('button',{name:'Done',exact:true}).tap()
    await page.locator('#panel').waitFor({state:'hidden'})
  }
  async function layout(left=false,pad=true,mode='edge'){
    assert.equal(await page.locator('#controls').getAttribute('data-mode'),mode)
    const names=['talk','settings','menu','jump','act']
    if(mode==='edge')assert.equal(await page.locator('#run').isVisible(),false)
    else names.push('run')
    if(pad)names.push('stick')
    const result=await page.evaluate(ids=>ids.map(id=>{
      const el=document.getElementById(id)
      const {x,y,width:w,height:h}=el.getBoundingClientRect()
      const top=document.elementFromPoint(x+w/2,y+h/2)
      return {id,x,y,w,h,hit:!!top&&el.contains(top),fit:x>=0&&y>=0&&x+w<=innerWidth+.1&&y+h<=innerHeight+.1}
    }),names)
    for(const r of result){
      assert.ok(r.fit&&r.hit&&r.w>=44&&r.h>=44,'Target '+JSON.stringify(r))
      for(const other of result){
        if(r===other)continue
        assert.ok(r.x+r.w<=other.x||other.x+other.w<=r.x||r.y+r.h<=other.y||other.y+other.h<=r.y,
          'Overlap '+r.id+' and '+other.id)
      }
    }
    const byId=Object.fromEntries(result.map(item=>[item.id,item]))
    if(pad)assert.equal(byId.stick.x>byId.act.x,left)
    else assert.equal(await page.locator('#stick').isVisible(),false)
    return byId
  }
  const center=(r,id)=>({x:r.x+r.w/2,y:r.y+r.h/2,id})
  const running=state=>page.locator('#run[aria-pressed="'+String(state)+'"]').waitFor({state:"attached"})
  const ready=()=>page.locator('#world[data-motion]').waitFor()
  try{
    await page.goto(url)
    await ready()
    await layout()
    assert.equal(await page.locator('#act span').innerText(),'Desk')
    await capture('320x568')
    await tap('act')
    await page.getByRole('heading',{name:'Reception',exact:true}).waitFor()
    await tap('exit')
    await page.setViewportSize({width:390,height:844})
    // Custom shortcuts and touch geometry persist through reload, then reset.
    const original=await layout()
    await tap('settings')
    await select('chatButton','top')
    await select('settingsButton','bottom')
    await select('menuButton','hidden')
    await select('showJump','false')
    await page.getByRole('button',{name:'Edit touch layout'}).tap()
    const editor=page.locator('#layout-editor')
    const dot=editor.locator('button').filter({hasText:'Joystick'})
    const box=await dot.boundingBox()
    const point={x:box.x+box.width/2,y:box.y+box.height/2,id:1}
    await send('touchStart',point)
    await send('touchMove',{...point,y:point.y-100})
    await send('touchEnd')
    await editor.locator('input[type=range]').press('End')
    await editor.getByRole('button',{name:'Save',exact:true}).tap()
    await done()
    await page.reload()
    await ready()
    assert.ok(await page.locator('#hud #talk').isVisible())
    assert.ok(await page.locator('#hud-bottom #settings').isVisible())
    assert.equal(await page.locator('#menu').isVisible(),false)
    assert.equal(await page.locator('#jump').isVisible(),false)
    const moved=await page.locator('#stick').boundingBox()
    assert.ok(moved.width>original.stick.w&&moved.y<original.stick.y-90)
    await tap('talk')
    assert.equal(await page.locator('#hud-bottom').isVisible(),false)
    await page.evaluate(()=>window.dispatchEvent(new Event('resize')))
    await tap('cancel')
    assert.deepEqual(await page.locator('#stick').boundingBox(),moved)
    assert.ok(await page.locator('#hud-bottom #settings').isVisible())
    await tap('settings')
    await page.getByRole('button',{name:'Reset controls',exact:true}).tap()
    await done()
    const first=await layout()
    assert.equal(first.stick.w,original.stick.w)
    await tap('settings')
    await select('leftHanded','true')
    await select('controlSize','compact')
    await select('runMode','toggle')
    await done()
    await page.setViewportSize({width:390,height:844})
    await page.reload()
    await ready()
    const mirrored=await layout(true,true,'toggle')
    assert.ok(mirrored.jump.w<first.jump.w)
    await tap('run')
    await running(true)
    await tap('run')
    await running(false)
    await capture('390x844')
    await tap('settings')
    assert.equal(await value('leftHanded'),'true')
    assert.equal(await value('controlSize'),'compact')
    assert.equal(await value('runMode'),'toggle')
    await select('showPad','off')
    assert.equal(await value('tapWalk'),'true')
    await done()
    await layout(true,false,'toggle')
    await tap('settings')
    await select('tapWalk','false')
    assert.equal(await value('showPad'),'auto')
    await page.getByRole('button',{name:'Reset controls',exact:true}).tap()
    assert.equal(await value('runMode'),'edge')
    assert.equal(await value('controlSize'),'normal')
    await done()
    // Measure all three presets at 390px before changing orientation.
    const reset=await layout()
    assert.equal(reset.jump.w,first.jump.w)
    await tap('settings')
    await select('controlSize','large')
    await done()
    const large=await layout()
    assert.ok(large.jump.w>reset.jump.w)
    await tap('settings')
    assert.equal(await value('controlSize'),'large')
    await page.getByRole('button',{name:'Reset controls',exact:true}).tap()
    assert.equal(await value('controlSize'),'normal')
    await select('runMode','hold')
    await done()
    await page.setViewportSize({width:740,height:320})
    const wide=await layout(false,true,'hold')
    await capture('740x320')
    const drag=center(wide.stick,1)
    drag.x+=wide.stick.w*.38
    const start=Number(await page.locator('#world').getAttribute('data-x'))
    await send('touchStart',drag,center(wide.run,2))
    try{
      await running(true)
      await page.waitForFunction(x=>Number(document.querySelector('#world').dataset.x)>x+25,start)
      await send('touchMove',drag,center(wide.jump,2))
      await page.locator('#world[data-motion="jumping"]').waitFor()
      await running(true)
    }finally{await send('touchCancel')}
    await running(false)
    await page.locator('#world[data-motion="idle"]').waitFor()
    assert.equal(await page.locator('#stick i').evaluate(k=>k.style.transform),'')
    await tap('settings')
    await select('runMode','edge')
    await done()
    const rim=await layout()
    const edge=center(rim.stick,1)
    edge.y+=rim.stick.h*.47
    await send('touchStart',edge)
    try{await running(true)}
    finally{await send('touchEnd')}
    await running(false)
    await tap('talk')
    assert.equal(await page.locator('#controls').isVisible(),false)
    await tap('cancel')
    await layout()
    assert.deepEqual(errors,[])
    console.log('PASS phone • 320, 390 and 740px, targets and hand swap, movement pad, toggle/hold/edge, simultaneous sprint jump and cancellation')
  }catch(error){
    console.error('Phone state',await page.evaluate(()=>({
      events:window.controlEvents,status:document.getElementById('status').innerText,
      controls:document.getElementById('controls')?.dataset,
      motion:document.getElementById('world')?.dataset,
      title:document.getElementById('title')?.textContent,
      run:document.getElementById('run')?.getAttribute('aria-pressed')
    })).catch(()=>null),errors)
    await capture('failure').catch(()=>{})
    throw error
  }finally{await context.close()}
}

// Keep a real finger down while the reception hint is up.
// The stationary camera and the original world point are independent oracles.
async function noticeWalk(browser,url){
  const context=await browser.newContext({viewport:{width:390,height:844},hasTouch:true,isMobile:true,serviceWorkers:'block'})
  try{
    const page=await context.newPage()
    const cdp=await context.newCDPSession(page)
    page.setDefaultTimeout(9000)
    await page.addInitScript(()=>{
      Object.defineProperty(navigator,'onLine',{value:false})
      localStorage.setItem('super.guest.controls',JSON.stringify({tapWalk:true,cameraZoom:.8,runMode:'toggle'}))
    })
    await page.goto(url)
    await page.locator('#world[data-motion="idle"]').waitFor()
    const point=()=>page.locator('#world').evaluate(c=>{
      const m=c.getContext('2d').getTransform()
      const x=(m.a*-725+m.e)*c.clientWidth/c.width,y=(m.d*3050+m.f)*c.clientHeight/c.height
      return {x,y,hit:document.elementFromPoint(x,y)===c,h:document.querySelector('#hint').offsetHeight}
    })
    const before=await point()
    assert.ok(before.hit)
    await cdp.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[{x:before.x,y:before.y,id:1}]})
    await page.waitForTimeout(600)
    const after=await point()
    await cdp.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
    await page.waitForFunction(()=>{
      const d=document.querySelector('#world').dataset
      return d.motion==='idle'&&+d.x< -690
    })
    const feet=await page.locator('#world').evaluate(c=>[+c.dataset.x,+c.dataset.y])
    console.log('NOTICE',JSON.stringify({before,after,feet}))
    assert.ok(Math.hypot(feet[0]+725,feet[1]-3050)<4,'tap missed the pressed tile')
    assert.ok(Math.hypot(before.x-after.x,before.y-after.y)<=1,'the notice moved the camera')
    console.log('PASS • steady reception through a held floor tap')
    await page.locator('#menu').tap()
    await page.getByRole('button',{name:'Walk to…',exact:true}).tap()
    const directory=page.locator('#content')
    assert.equal(await directory.locator('button').count(),29)
    await directory.getByRole('button',{name:'Shop',exact:true}).tap()
    await page.locator('#world[data-motion="walking"]').waitFor()
    await page.keyboard.down('ArrowRight')
    try{await page.locator('#world[data-motion="moving"]').waitFor()}
    finally{await page.keyboard.up('ArrowRight')}
    await page.locator('#world[data-motion="idle"]').waitFor()
    console.log('PASS • 29 public walk destinations and manual takeover')
    await page.locator('#talk').tap()
    const field=page.locator('#compose input')
    await field.fill('Unsent guest draft')
    await page.locator('#compose').getByRole('button',{name:'Send',exact:true}).tap()
    const error=page.locator('#compose [role=alert]')
    await error.filter({hasText:'Offline · message not sent'}).waitFor()
    assert.equal(await field.inputValue(),'Unsent guest draft')
    assert.equal(await page.locator('#compose small').first().isVisible(),true)
    await field.fill('Revised')
    assert.equal(await error.isVisible(),false)
    await page.locator('#cancel').tap()
    console.log('PASS • visible offline warning, preserved draft and editable phone chat')
  }finally{await context.close()}
}

await mkdir(out,{recursive:true})
server.listen(0,'127.0.0.1')
await once(server,'listening')
let browser
try{
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',headless:true})
  const url='http://127.0.0.1:'+server.address().port+'/try/super/'
  await noticeWalk(browser,url)
  await verify(browser,url)
}finally{
  await browser?.close()
  server.close()
}
