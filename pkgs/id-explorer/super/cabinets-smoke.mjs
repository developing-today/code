// Anonymous, read-only production check. No room connection or game writes.
// From pkgs/id-explorer run node super/cabinets-smoke.mjs with CHROME_BIN.
import {chromium} from 'playwright-core'
import assert from 'node:assert/strict'
import {cabinetURL} from './cabinet.mjs'
import {catalog} from './play.mjs'
import {selectGames} from './curation.mjs'

if(process.argv.length>3||(process.argv.length===3&&process.argv[2]!=='--immersive')){
  console.error('Unexpected argument:',process.argv[2]==='--immersive'?process.argv[3]:process.argv[2])
  process.exit(2)
}
const immersive=process.argv[2]==='--immersive'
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
  let gardenBlockedWrites=0
  await context.route('**/*',route=>{
    const req=route.request(),url=new URL(req.url())
    if(url.origin===origin&&url.pathname==='/try/garden/api'&&req.method()!=='GET'){
      gardenBlockedWrites++
      return route.abort()
    }
    if(req.method()!=='GET'||url.origin!==origin)return route.abort()
    if(url.href===home)return route.fulfill({body:'<!doctype html><title>Frame test</title><body></body>',
      headers:{'content-type':'text/html','content-security-policy':policy}})
    if(url.pathname!=='/try/garden/api'&&!/^\/try\/(?:player|community|reach|haven|live|realms|tables|flight|crew|signal|graph|media|assets|shared)\//.test(url.pathname))return route.abort()
    return route.continue()
  })
  await context.routeWebSocket('**/*',socket=>socket.close())
  const games=titles.filter(g=>g.launch)
  assert.equal(games.length,22)
  // Rotation can remove Garden from the front bank. Keep all 22 selected
  // surfaces and exercise the shared live plot even on those rotations.
  if(!games.some(g=>g.id==='garden')){
    const garden=available.find(g=>g.id==='garden')
    assert.ok(garden?.launch,'Garden is missing from the public catalog')
    games.push(garden)
  }
  let passed=0,playerFrames=0,gardenLivePlot=0,hostedShells=0
  const hostedPaths=['/try/live/','/try/live/races/','/try/reach/','/try/haven/','/try/realms/','/try/tables/','/try/flight/','/try/crew/','/try/signal/']
  for(const game of games){
    const page=await context.newPage()
    page.setDefaultTimeout(18000)
    let errors=0,phase='load'
    const gardenResponses=[]
    const writesBefore=gardenBlockedWrites
    page.on('pageerror',()=>errors++)
    page.on('response',res=>{
      if(game.id!=='garden')return
      const resUrl=new URL(res.url())
      if(resUrl.origin!==origin||resUrl.pathname!=='/try/garden/api'||res.request().method()!=='GET'||!resUrl.searchParams.has('plot'))return
      gardenResponses.push(res.json().then(
        body=>({status:res.status(),revision:Number.isInteger(body?.revision)&&body.revision>=0?body.revision:null}),
        ()=>({status:res.status(),revision:null})
      ))
    })
    const url=immersive?cabinetURL(game,origin):new URL(game.launch,origin)
    if(immersive)assert.equal(url.searchParams.get('cabinet'),'1')
    assert.equal(url.origin,origin)
    const player=url.pathname==='/try/player/'
    if(player)assert.equal(url.searchParams.get('app'),game.id)
    else assert.ok(hostedPaths.includes(url.pathname),game.id+" "+url.pathname)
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
      if(immersive){
        phase='cabinet presentation'
        const body=child.locator(player?'body[data-cabinet="play"]':'body[data-cabinet="1"]')
        await body.waitFor({state:'attached'})
        assert.equal(await child.locator('script[src="/try/community/dock.mjs"], script[src="/try/community/palette.mjs"], script[src="/try/community/panel.mjs"]').count(),0)
        assert.equal(await child.locator('a[href="/try/store/"]:visible').count(),0)
      }
      phase='ready'
      if(player){
        await child.locator('body[data-state="ready"]').waitFor({state:'attached'})
        if(game.id==='garden'){
          // Bloom Commons replaces #surface with its live shared plot (#garden-board).
          phase='garden snapshot'
          const board=child.locator('main.bc #garden-board[aria-busy="false"][data-revision]')
          await board.waitFor({state:'visible'})
          const sync=child.locator('main.bc .bc-sync')
          assert.equal((await sync.innerText()).trim(),'Shared plot · Up to date')
          assert.equal(await sync.evaluate(el=>el.classList.contains('bc-warning')),false)
          let resTimer
          const parsed=await Promise.race([
            Promise.all(gardenResponses),
            new Promise((_,reject)=>{resTimer=setTimeout(()=>reject(new Error('Garden API response body timed out')),15000)})
          ]).finally(()=>clearTimeout(resTimer))
          const rawRev=await board.getAttribute('data-revision')
          const domRev=rawRev!==null&&/^\d+$/.test(rawRev)?Number(rawRev):-1
          const gardenMeta=parsed.find(r=>r.status===200&&r.revision===domRev)
          assert.ok(gardenMeta&&domRev>=0,'GET /try/garden/api did not return 200 matching data-revision')
          assert.equal(gardenBlockedWrites,writesBefore,'Non-GET writes attempted against /try/garden/api')
          phase='garden canvas'
          await board.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))))
          const canvasInfo=await board.evaluate(el=>{
            const rect=el.getBoundingClientRect()
            const canvas=el.tagName==='CANVAS'?el:el.querySelector('canvas')
            if(!canvas)return {w:rect.width,h:rect.height,colors:0}
            const ctx=canvas.getContext('2d')
            if(!ctx||!canvas.width||!canvas.height)return {w:rect.width,h:rect.height,colors:0}
            const seen=new Set()
            const sx=Math.max(1,Math.floor(canvas.width/16)),sy=Math.max(1,Math.floor(canvas.height/16))
            outer: for(let x=0;x<canvas.width;x+=sx)for(let y=0;y<canvas.height;y+=sy){
              const d=ctx.getImageData(x,y,1,1).data
              seen.add(`${d[0]},${d[1]},${d[2]},${d[3]}`)
              if(seen.size>1)break outer
            }
            return {w:rect.width,h:rect.height,colors:seen.size}
          })
          assert.ok(canvasInfo.w>0&&canvasInfo.h>0,'Garden board has zero bounding box')
          assert.ok(canvasInfo.colors>1,'Garden canvas appears blank')
          assert.equal(errors,0)
          console.log('PASS live-plot garden revision',gardenMeta.revision,'read-only')
          gardenLivePlot++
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
        playerFrames++
        console.log('PASS frame',game.id,report.kind||'rendered',stepped?'advanced':'boot')
      }else{
        const body=child.locator('body')
        await body.waitFor({state:'visible'})
        phase='shell'
        assert.ok((await body.innerText()).trim().length>16||await body.locator('canvas').count()>0)
        hostedShells++
        console.log('PASS shell',game.id,'no live session')
      }
      passed++
    }catch(err){
      console.log(String(err).slice(0,230))
      failed.push(game.id)
      console.log('FAIL frame',game.id,phase,'page errors',errors)
    }finally{await page.close()}
  }
  console.log(`Cabinet checks ${passed}/${games.length}: player frames=${playerFrames}, garden live plot=${gardenLivePlot} (read-only), hosted shells=${hostedShells} (no live session). Play, scoring, peer activity, returning to the same cabinet, and the two native games are verified separately.`)
  assert.equal(failed.length,0,failed.join(', '))
  assert.equal(gardenLivePlot,1,'Garden live plot must run exactly once')
}finally{await browser.close()}
