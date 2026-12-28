import assert from 'node:assert/strict'
import {chromium} from 'playwright-core'
import {events} from '../live/races/course.mjs'
const browser=await chromium.launch()
try {
  for(const [i,id] of Object.keys(events).entries()){
    const page=await browser.newPage({viewport:i%2?{width:760,height:360}:{width:360,height:760},hasTouch:true})
    const errors=[]
    page.on('pageerror',e=>errors.push(e.message))
    await page.route('https://id.test/**',r=>{
      const p=new URL(r.request().url()).pathname
      const local=p.startsWith('/try/player/')?p.slice('/try/'.length):'live/races/'+(p.split('/').pop()||'index.html')
      return r.fulfill({path:local,contentType:local.endsWith('mjs')?'text/javascript':local.endsWith('css')?'text/css':'text/html'})
    })
    await page.goto('https://id.test/try/live/races/?game='+id)
    await page.evaluate(id=>{
      const key='id.summit.v1.'+id
      localStorage.setItem(key,JSON.stringify([{stage:1,time:94}]))
      dispatchEvent(new CustomEvent('id-saves-restored',{detail:{names:[key]}}))
    },id)
    assert.match(await page.locator('#best').innerText(),/94.00/)
    await page.locator('#go').tap()
    await page.locator('#action').tap()
    await page.keyboard.down('ArrowLeft')
    await page.waitForFunction(()=>document.querySelector('#left').classList.contains('down'))
    await page.keyboard.up('ArrowLeft')
    await page.locator('#pause').tap()
    assert.equal(await page.locator('h1').innerText(),'Paused')
    await page.locator('#go').tap()
    await page.waitForFunction(()=>parseFloat(document.querySelector('#time').textContent)>0.2)
    assert.deepEqual(errors,[])
    console.log('PASS',id)
    await page.close()
  }
}finally{await browser.close()}
