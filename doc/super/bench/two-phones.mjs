// Extra scenario using the isolated Miniflare server of online-smoke.mjs.
// See the Fleet command in doc/super/phone.md. The scenario drives UI only.
import assert from 'node:assert/strict'

export async function phones({joinVisitor,until,capture,count,errors}){
  const a=await joinVisitor('Fern',true)
  const b=await joinVisitor('Lilac',true)
  const pair=[a,b]
  assert.notEqual(a.id,b.id)
  const state=(p,s)=>p.page.locator('#world[data-motion="'+s+'"]').waitFor({timeout:6500})
  async function tap(p,x,y){
    await p.page.waitForTimeout(480)
    const [u,v]=await p.page.locator('#world').evaluate((c,[x,y])=>{
      const m=c.getContext('2d').getTransform()
      const X=(m.a*x+m.e)*c.clientWidth/c.width,Y=(m.d*y+m.f)*c.clientHeight/c.height
      if(document.elementFromPoint(X,Y)!==c)throw Error('Target behind HUD')
      return [X,Y]
    },[x,y])
    await p.page.touchscreen.tap(u,v)
  }
  async function approach(p){
    await count(p.page,2)
    await p.page.locator('#settings').tap()
    await p.page.locator('#pref-tapWalk').selectOption('true')
    await p.page.locator('#pref-cameraZoom').selectOption('0.8')
    await p.page.locator('#exit').tap()
    for(const [x,y] of [[-725,3050],[-920,3040]]){
      await tap(p,x,y)
      await p.page.waitForFunction(([x,y])=>{
        const d=document.querySelector('#world').dataset
        if(!document.querySelector('#recover').hidden)throw Error('Route rejected')
        return d.motion==='idle'&&Math.hypot(+d.x-x,+d.y-y)<4
      },[x,y],{timeout:6500})
    }
  }
  const claim=p=>tap(p,-1084,3036)
  const sitting=p=>p?.emote==='sit'&&p.seat?.x===-1084&&p.seat?.y===3036
  try{
    await Promise.all(pair.map(approach))
    await Promise.all(pair.map(claim))
    const loser=await until('one visitor sees the selected seat occupied',()=>pair.find(p=>p.poses.some(sitting)))
    const winner=loser===a?b:a
    await loser.page.locator('#hint').filter({hasText:'Seat taken'}).waitFor({timeout:4000})
    await state(winner,'seated')
    await state(loser,'idle')
    assert.ok(!winner.poses.some(sitting),'losing claim was broadcast')
    const claimPose=loser.poses.find(sitting)
    assert.equal(claimPose.id,winner.id)
    assert.ok(Math.hypot(claimPose.x+1084,claimPose.y-3036)>25,'standing anchor moved onto a solid cushion')
    await capture(loser.page,'seat-taken')
    await winner.page.locator('#act').tap()
    await state(winner,'idle')
    await until('observer sees release',()=>loser.poses.at(-1)?.emote!=='sit')
    await claim(loser)
    await state(loser,'seated')
    await until('observer sees next occupant',()=>winner.poses.some(sitting))
    await capture(winner.page,'seat-transfer')
    // Start at the final local event. A live observer has already confirmed
    // this seat, and the replay must show its pose without moving the anchor.
    const page=loser.page
    await page.waitForTimeout(320)
    await page.locator('#menu').tap()
    await page.getByRole('button',{name:'Route journal',exact:true}).click()
    const timeline=page.getByLabel('Event number',{exact:true})
    await timeline.press('End')
    await page.locator('#content').filter({hasText:'Seated'}).waitFor({timeout:5000})
    assert.match(await page.locator('#content').innerText(),/Tap walking on/)
    await capture(page,'route-seat')
    await page.getByRole('button',{name:'Around me',exact:true}).click()
    await page.getByLabel('Room frame',{exact:true}).press('End')
    assert.match(await page.locator('#content').innerText(),/Tap walking on/)
    await capture(page,'around-seat')
    console.log('PASS • seated route replay and nearby visitor history with tap settings')
    await winner.context.close()
    await count(loser.page,1)
    await loser.context.close()
    assert.deepEqual(errors,[])
    console.log('PASS two phone guests, concurrent tap, single winner, occupied message, stand and transfer')
  }catch(err){
    for(const p of pair)if(!p.page.isClosed()){
      await capture(p.page,'seat-failure-'+p.name)
      console.error(p.name,p.poses.at(-1),await p.page.locator('#hint').textContent())
    }
    throw err
  }
}
