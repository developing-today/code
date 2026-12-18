// Anonymous, read-only production check. No room connection or game writes.
// From pkgs/id-explorer run node super/cabinets-smoke.mjs with CHROME_BIN.
import {chromium} from 'playwright-core'
import assert from 'node:assert/strict'
import {catalog} from './play.mjs'
import {selectGames} from './curation.mjs'

const origin='https://id-launchpad.developing-today.workers.dev'
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN,headless:true})
const failed=[]
try{
  const context=await browser.newContext({serviceWorkers:'block',viewport:{width:960,height:720}})
  const api=await context.request.get(origin+'/try/store/api')
  assert.ok(api.ok())
  const {listings,actor}=await api.json()
  assert.equal(actor.guest,true)
  const available=catalog(listings.filter(o=>o.id!=='lanterns'))
  assert.ok(available.length>24)
  available.push({id:'lanterns',title:'Lanterns'})
  const titles=selectGames(available,[])
  assert.equal(new Set(titles.map(g=>g.id)).size,24)
  const home=origin+'/try/super/'
  const policy=(await context.request.get(home)).headers()['content-security-policy']
  assert.ok(policy)
  // Isolate the cabinet frame and preserve the hotel's actual embedding policy.
  // Deny writes, live activity, cross-site redirects and unrelated endpoints.
  await context.route('**/*',route=>{
    const req=route.request(),url=new URL(req.url())
    if(req.method()!=='GET'||url.origin!==origin)return route.abort()
    if(url.href===home)return route.fulfill({body:'<!doctype html><title>Frame test</title><body></body>',
      headers:{'content-type':'text/html','content-security-policy':policy}})
    if(url.pathname!=='/try/garden/api'&&!/^\/try\/(?:player|community|reach|haven|live|graph|media|assets|shared)\//.test(url.pathname))return route.abort()
    return route.continue()
  })
  await context.routeWebSocket('**/*',socket=>socket.close())
  const games=titles.filter(g=>g.launch)
  assert.equal(games.length,22)
  let passed=0
  for(const game of games){
    const page=await context.newPage()
    page.setDefaultTimeout(18000)
    let errors=0,phase='load'
    page.on('pageerror',()=>errors++)
    const url=new URL(game.launch,origin)
    assert.equal(url.origin,origin)
    const player=url.pathname==='/try/player/'
    if(player)assert.equal(url.searchParams.get('app'),game.id)
    else assert.ok(['/try/live/','/try/reach/','/try/haven/'].includes(url.pathname))
    try{
      await page.goto(home)
      await page.evaluate(src=>{
        const frame=document.createElement('iframe')
        frame.src=src
        frame.title='Game'
        frame.width=890
        frame.height=640
        frame.allow='fullscreen; gamepad'
        document.body.appendChild(frame)
      },url.href)
      const child=page.frameLocator('iframe')
      phase='ready'
      if(player){
        await child.locator('body[data-state="ready"]').waitFor({state:'attached'})
        if(game.id==='garden'){
          // Bloom Commons replaces the standard player surface with its live plot.
          await child.locator('main.bc #garden-board').waitFor({state:'visible'})
          assert.equal(errors,0)
          console.log('PASS frame garden shared board, read only')
          passed++
          continue
        }
        const surface=child.locator('#surface')
        await surface.waitFor({state:'visible'})
        phase='render'
        const report=await surface.evaluate(el=>({
          id:document.body.dataset.midway,kind:el.dataset.kind,drawn:!!el.textContent.trim()||!!el.querySelector('canvas,svg,img')
        }))
        assert.ok(report.drawn)
        if(report.id)assert.equal(report.id,game.id)
        const step=child.locator('#step')
        phase='manual tick'
        let stepped=false
        if(await step.isVisible()&&await step.isEnabled()){
          const before=await surface.textContent()
          await step.click()
          const match=before.match(/T=(\d+)/)
          if(match){
            await surface.filter({hasText:new RegExp('T='+(Number(match[1])+1)+'(?![0-9])')}).waitFor()
            stepped=true
          }
        }
        assert.equal(errors,0)
        console.log('PASS frame',game.id,report.kind||'rendered',stepped?'advanced':'boot')
      }else{
        const body=child.locator('body')
        await body.waitFor({state:'visible'})
        phase='shell'
        assert.ok((await body.innerText()).trim().length>16||await body.locator('canvas').count()>0)
        console.log('PASS shell',game.id,'no live session')
      }
      passed++
    }catch{
      failed.push(game.id)
      console.log('FAIL frame',game.id,phase,'page errors',errors)
    }finally{await page.close()}
  }
  console.log('Cabinet checks',passed,'of',games.length,'external frames. Check the two native games with super/smoke.mjs.')
  assert.equal(failed.length,0,failed.join(', '))
}finally{await browser.close()}
