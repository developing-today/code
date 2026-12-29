// Use the isolated Miniflare and Chromium fixture in super/online-smoke.mjs.
// Observe real drawing calls. Do not replace coordinates, peers or packets.
import assert from 'node:assert/strict'

export async function checkFrozen({joinVisitor,until,capture,count,menu,close,move,errors}){
  const host=await joinVisitor('Pine')
  const viewer=await joinVisitor('Fern',true)
  const {page,context}=viewer
  await Promise.all([count(host.page,2),count(page,2)])
  await move(host.page,'ArrowLeft','x',-643)
  await until('peer step',()=>viewer.poses.some(p=>p.id===host.id&&p.x<=-630))
  await page.evaluate(()=>{
    const ctx=document.querySelector('#world').getContext('2d')
    const record=window.observation={self:0,live:0,stale:0,gray:0}
    const text=ctx.fillText,fill=ctx.fillRect
    ctx.fillText=function(t,x,y,...args){
      if(t.includes('Fern'))record.self++
      if(t.includes('Pine')){
        if(t.includes('stale')){record.stale++;record.position=[x,y]}
        else record.live++
      }
      return text.call(this,t,x,y,...args)
    }
    ctx.fillRect=function(...args){
      if(this.filter.includes('grayscale'))record.gray++
      return fill.apply(this,args)
    }
  })
  const state=()=>page.evaluate(()=>window.observation)
  const toggle=async verb=>{
    await menu(page)
    await page.getByRole('button',{name:verb+' frozen players',exact:true}).click()
    await close(page)
  }
  await menu(page)
  await close(page)
  await page.waitForFunction(()=>window.observation.live>0,null,{timeout:6000})
  await context.setOffline(true)
  await page.locator('#status').filter({hasText:'Offline'}).waitFor()
  await page.waitForFunction(()=>window.observation.stale>0,null,{timeout:6000})
  await count(host.page,1)
  await page.waitForTimeout(500)
  const before=await state()
  assert.ok(before.gray>0,'expected a grayscale draw while offline')
  await capture(page,'offline-frozen')
  await move(host.page,'ArrowLeft','x',-758)
  await toggle('Hide')
  await page.waitForTimeout(300)
  const hidden=await state()
  await menu(page)
  await close(page)
  await page.waitForFunction(n=>window.observation.self>n,hidden.self,{timeout:6000})
  const absent=await state()
  assert.equal(absent.stale,hidden.stale)
  assert.equal(absent.live,hidden.live)
  assert.equal(absent.gray,hidden.gray)
  await capture(page,'offline-hidden')
  await toggle('Show')
  await page.waitForFunction(n=>window.observation.stale>n,absent.stale,{timeout:6000})
  const again=await state()
  assert.deepEqual(again.position,before.position)
  assert.ok(again.gray>absent.gray)
  assert.equal(again.live,before.live)
  await capture(page,'offline-restored')
  await context.setOffline(false)
  await Promise.all([count(host.page,2),count(page,2)])
  await page.waitForFunction(n=>window.observation.live>n,again.live,{timeout:9000})
  assert.deepEqual(errors,[])
  console.log('PASS frozen guest, grayscale, hide, show at frozen position, live reconnect')
  await context.close()
  await host.context.close()
}
