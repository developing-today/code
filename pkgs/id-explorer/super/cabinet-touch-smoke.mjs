// Run in pkgs/id-explorer with the staged Aurora Reach guest.
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
import {chromium} from 'playwright-core'
import {WebWasmApp} from '../../id/examples/roc-web-wasm/web/runtime.mjs'
import {createSurf,stepSurf,storeSurf} from '../reach/surf-world.mjs'
import {bayCursor} from '../reach/surf-viewer.mjs'

const wasm=await readFile('built/try/player/apps/aurora-reach-web.wasm')
const guest=await WebWasmApp.instantiate(wasm)
const s=createSurf(guest)
for(let n=0;n<3000&&s.status==='playing';n++)stepSurf(s,{x:0,y:0,dash:false})
assert.equal(s.status,'lost')
const saved=storeSurf(s)
const cursor=bayCursor(await WebWasmApp.instantiate(wasm),saved)
while(cursor.step()){}
assert.deepEqual(storeSurf(cursor.s),saved)
console.log('PASS Wake Rush bay replays to the same terminal snapshot without earlier input logs')

const browser=await chromium.launch({executablePath:process.env.CHROME_BIN})
try{
  const page=await browser.newPage({viewport:{width:360,height:720},hasTouch:true})
  page.setDefaultTimeout(8000)
  const errors=[]
  page.on('pageerror',e=>{errors.push(e.message);console.error(e.message)})
  await page.route('https://id.test/**',async r=>{
    const u=new URL(r.request().url()),path=u.pathname
    if(path==='/try/')return r.fulfill({contentType:'text/html',body:'<!doctype html><meta name="viewport" content="width=device-width"><link rel="stylesheet" href="./super/hotel.css"><dialog id="panel"><header><h2>Game</h2><button id="exit">×</button></header><div id="content"></div></dialog>'})
    if(path==='/try/league/api')return r.fulfill({json:{scope:u.searchParams.get('scope'),rows:[{name:'Moss',score:83,rank:1}]}})
    if(path==='/try/runs')return r.fulfill({json:{items:[{runId:'turn12345',appId:'asteroids',endedAt:98,score:83}]}})
    if(path==='/try/reach/')return r.fulfill({path:'reach/index.html',contentType:'text/html'})
    if(path==='/try/player/apps/aurora-reach-web.wasm')return r.fulfill({body:wasm,contentType:'application/wasm'})
    if(path==='/try/live/session.mjs')return r.fulfill({path:'../id/examples/roc-web-wasm/web/live-session.mjs',contentType:'text/javascript'})
    if(path==='/try/live/run-replay.mjs')return r.fulfill({path:'../id/examples/roc-web-wasm/web/run-replay.mjs',contentType:'text/javascript'})
    if(path==='/try/runtime.mjs')return r.fulfill({path:'../id/examples/roc-web-wasm/web/runtime.mjs',contentType:'text/javascript'})
    if(/^\/try\/(reach|super|live|community)\/[a-z.-]+\.(css|mjs)$/.test(path))
      return r.fulfill({path:path.slice(5),contentType:path.endsWith('css')?'text/css':'text/javascript'})
    return r.fulfill({status:404,body:''})
  })
  for(const id of ['asteroids','aurora-reach']){
    await page.goto('https://id.test/try/')
    await page.evaluate(async ({id,saved})=>{
      const {cabinetView}=await import('./super/cabinet.mjs')
      const frame=document.createElement('iframe'),panel=document.querySelector('#panel')
      document.querySelector('#content').append(frame)
      panel.showModal()
      localStorage.setItem('aurora.wake.v1',JSON.stringify({run:saved}))
      cabinetView({onClose(){},close(){}},panel,frame,{fullScreen:false},{id})
      if(id==='aurora-reach')frame.src='/try/reach/?cabinet=1'
    },{id,saved})
    const frame=page.frameLocator('iframe')
    if(id==='aurora-reach'){
      await frame.locator('#surfBayReplay').waitFor()
      await frame.locator('#surfBayReplay').tap()
      await frame.locator('#surfReplay canvas').waitFor()
      await frame.locator('#surfReplay').getByRole('button',{name:'Close',exact:true}).click()
    }
    for(const [width,height] of [[360,720],[740,360]]){
      await page.setViewportSize({width,height})
      const rect=await page.locator('iframe').boundingBox()
      assert.ok(rect.width>=width-1&&rect.height>=height-1,JSON.stringify(rect))
    }
    await page.locator('.cabinet-tools').tap()
    await page.getByRole('button',{name:'Toggle leaderboard and replays'}).tap()
    if(id==='aurora-reach')await frame.locator('#wakeScores[open]').waitFor()
    else{
      await page.getByText('1. Moss · 83').waitFor()
      await page.getByRole('button',{name:'Replays',exact:true}).tap()
      assert.equal(await page.locator('a.cabinet-score-row').getAttribute('href'),'/try/runs/turn12345?format=html')
    }
    console.log('PASS full viewport, touch menu and score routing',id)
  }
  assert.deepEqual(errors,[])
}finally{await browser.close()}
