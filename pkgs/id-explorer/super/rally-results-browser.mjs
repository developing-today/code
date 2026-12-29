// Run in Fleet with playwright-core. Serve real code from this checkout.
// Exercise the score reducer and the delayed second packet without touching
// a live room or publishing a score.
import assert from 'node:assert/strict'
import {chromium} from 'playwright-core'

async function mount(game='rally'){
  const {cabinetView}=await import('./cabinet.mjs')
  const {lanterns}=await import('./lanterns.mjs')
  const {rally}=await import('./rally.mjs')
  const {resultArchive}=await import('./boards.mjs')
  const {idle,startTurn,applyBatch,finishTurn}=await import('./scores.mjs')
  const owner='u-'+'f'.repeat(64)
  const player={id:'u-'+'b'.repeat(32),name:'River'}
  const callbacks=new Map()
  let room=idle(),turn,rows=[],best,online=false
  const results=resultArchive({storage:localStorage,prefix:'test.scores.',owner,
    current:()=>owner,ready:()=>online,page:async(_,command,body)=>{
      const row=JSON.parse(new TextDecoder().decode(body))
      if('frames' in row||row.game!==game)throw Error('Unexpected private data')
      return {item:{name:command.name,rev:'test-'+row.id}}
    }})
  window.receipt=async()=>{online=true;await results.sync()}
  window.publish=()=>{
    if(!best)throw Error('The server did not accept the completed turn')
    rows=[{points:best.points,at:best.at,name:best.name,tag:best.actor.slice(-6)}]
    callbacks.get('rallyScores')(rows)
    return best.points
  }
  const log=[]
  window.controls=log
  const api={
    player,place:true,results,people:()=>[],online:()=>true,
    panel:title=>{
      document.querySelector('h2').textContent=title
      const root=document.querySelector('#content')
      root.replaceChildren()
      return root
    },
    watch:(key,fn)=>callbacks.set(key,fn),onClose(){},
    local:(key,empty)=>key==='muted'||(JSON.parse(localStorage.getItem(key))??empty),
    save:(key,value)=>localStorage.setItem(key,JSON.stringify(value)),
    log:(_,event)=>{if(event.action==='input')log.push(event)},say(){},sound(){},
    read:()=>room,write(_,value){
      if(value.turn){
        room=value
        turn=startTurn(value,Date.now())
      }else{
        const finished=finishTurn(turn,room,player,player.id,turn.last)
        room=finished.value
        best=finished.best
      }
      callbacks.get('rally')(room)
      return true
    },
    rallyInput(batch){
      const at=turn.start+Math.round((batch.tick+batch.controls.length)*1000/60)
      turn=applyBatch(turn,room,player.id,batch,at)
      if(!turn)throw Error('Server rejected Rally input')
      return true
    },
    rallyScores:()=>rows
  }
  const dialog=document.querySelector('dialog')
  dialog.showModal()
  if(game==='rally')rally(api)
  else lanterns(api)
  cabinetView(api,dialog,null,{fullScreen:false},{id:game})
}

async function exercise(browser,mobile){
  const page=await browser.newPage({hasTouch:mobile,isMobile:mobile,
    viewport:mobile?{width:342,height:690}:{width:1152,height:780}})
  page.setDefaultTimeout(8000)
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.route('**/*',route=>{
    const url=new URL(route.request().url())
    if(url.origin!=='https://rally.test')return route.abort()
    if(url.pathname==='/')return route.fulfill({contentType:'text/html',body:`
      <meta name="viewport" content="width=device-width,initial-scale=1">
      <link rel="stylesheet" href="fixtures.css"><link rel="stylesheet" href="hotel.css">
      <dialog id="panel"><header><h2></h2><button id="exit">×</button></header><div id="content"></div></dialog>`})
    if(!/^\/[a-z-]+\.(css|mjs)$/.test(url.pathname))return route.abort()
    return route.fulfill({path:'super'+url.pathname,
      contentType:url.pathname.endsWith('.css')?'text/css':'text/javascript'})
  })
  const take=selector=>mobile?page.tap(selector):page.click(selector)
  const text=selector=>page.locator(selector).innerText()
  const fit=()=>page.locator('#content').evaluate(c=>c.scrollWidth<=c.clientWidth+1)
  try{
    await page.goto('https://rally.test/')
    await page.evaluate(mount)
    assert.equal(await page.locator('.cabinet-watch-runs').count(),0)
    const scores='header [aria-label="View Rally scores"]'
    await take(scores)
    assert.equal(await page.locator('[data-ranks]').evaluate(d=>d.open),true)
    assert.equal(await page.locator('.cabinet-scores').count(),0)
    assert.ok(await fit())
    assert.equal(await page.locator('[data-share]').isChecked(),false)
    assert.ok(await page.locator('[data-share]').isVisible())
    await take('[data-share]')
    await take('[data-play]')
    assert.equal(await page.locator(scores).isDisabled(),true)
    assert.match(await text('output'),/Jade.*Turn 1\/6/)
    const court=await page.locator('canvas').boundingBox()
    if(mobile){
      await page.touchscreen.tap(court.x+court.width*.18,court.y+court.height*.75)
      await page.waitForFunction(()=>controls.some(e=>e.control==='pointer'&&e.power<100))
    }else{
      await page.keyboard.down('ArrowLeft')
      await page.waitForFunction(()=>controls.some(e=>e.control==='keys'&&e.angle===-1))
      await page.keyboard.up('ArrowLeft')
    }
    await page.locator('[data-result]').filter({hasText:'Queued offline · syncing to Cloudflare'}).waitFor({timeout:32000})
    assert.equal(await page.locator('[data-share]').isChecked(),false)
    assert.match(await text('[data-own]'),/Last \d+ · Best \d+ pts/)
    assert.equal(await text('ol'),'No public turns yet')
    const points=await page.evaluate(()=>window.publish())
    assert.equal(await text('ol .r-mine'),'You · River · bbbbbb — '+points+' pts')
    await page.evaluate(()=>window.receipt())
    assert.match(await text('[data-result]'),/Synced to Cloudflare/)
    assert.ok(await fit())
    await take('[data-replay]')
    await page.getByRole('button',{name:'Replay again'}).waitFor({timeout:32000})
    await take('[data-end]')
    assert.equal(await text('[data-end]'),'Pause replay')
    await take('[data-replay]')
    assert.match(await text('[data-play]'),/Rose/)
    if(mobile){
      await page.setViewportSize({width:720,height:340})
      assert.ok(await fit())
    }
    await take('[data-practice]')
    await take('[data-pause]')
    await take('[data-tick]')
    await take('[data-end]')
    assert.match(await text('[data-result]'),/ended early/)
    assert.match(await text('[data-own]'),new RegExp('Best '+points+' pts'))
    assert.deepEqual(errors,[])
    console.log('PASS Rally',mobile?'phone portrait and landscape':'desktop','late board, receipt, controls, replay, pause')
    await page.goto('https://rally.test/')
    await page.evaluate(mount,'lanterns')
    const records='header [aria-label="View Lanterns records"]'
    assert.equal(await page.locator('.cabinet-watch-runs').count(),0)
    await take('[data-start="rush"]')
    assert.equal(await page.locator(records).isDisabled(),true)
    await page.locator('output').filter({hasText:'Queued offline · syncing to Cloudflare'}).waitFor({timeout:33000})
    await page.evaluate(()=>window.receipt())
    assert.match(await text('output'),/Synced to Cloudflare/)
    await take(records)
    assert.equal(await text('h2'),'Personal records')
    assert.equal(await page.locator('.cabinet-scores').count(),0)
    assert.deepEqual(errors,[])
    console.log('PASS Lanterns',mobile?'landscape':'desktop','receipt and personal records')
  }finally{
    if(errors.length)console.error(errors)
    await page.close()
  }
}

const browser=await chromium.launch({executablePath:process.env.CHROME_BIN})
try{await Promise.all([exercise(browser,true),exercise(browser,false)])}
finally{await browser.close()}
