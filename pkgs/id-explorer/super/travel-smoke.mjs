// From pkgs/id-explorer run node super/travel-smoke.mjs with no arguments.
// Oracle: real movement and UI produce an ordered outbound and return trip,
// two completed animations, the expected world addresses and a saved shortcut.
// The fixture hosts real modules. Only the network contract is simulated.
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { once } from 'node:events'
import { mkdir, readFile } from 'node:fs/promises'
import { resolve, sep, extname } from 'node:path'
import { chromium } from 'playwright-core'

if(process.argv.length!==2)throw Error('Usage: node super/travel-smoke.mjs')
const root=process.cwd(), output=resolve(root,'../../target/fleet-output')
const types={'.html':'text/html','.css':'text/css','.mjs':'text/javascript','.js':'text/javascript','.svg':'image/svg+xml'}
const server=createServer(async(req,res)=>{
  const path=new URL(req.url,'http://localhost').pathname
  if(path==='/try/store/api'){
    res.writeHead(200,{'content-type':'application/json'})
    return res.end(JSON.stringify({actor:{guest:true},listings:[]}))
  }
  const file=resolve(root,path==='/try/super/'?'super/index.html':path.slice(5))
  const type=types[extname(file)]
  if(path.startsWith('/try/') && req.method==='GET' && file.startsWith(root+sep) && type){
    try{
      const data=await readFile(file)
      res.writeHead(200,{'content-type':type})
      return res.end(data)
    }catch{}
  }
  res.writeHead(404)
  res.end()
})

await mkdir(output,{recursive:true})
server.listen(0,'127.0.0.1')
await once(server,'listening')
let browser,page
const errors=[], trips=[], positions=[]
const capture=name=>page.screenshot({path:resolve(output,'super-travel-'+name+'.png'),timeout:10000})
const position=()=>page.locator('#world').evaluate(c=>({x:+c.dataset.x,y:+c.dataset.y}))
try{
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN||'/usr/bin/google-chrome',headless:true})
  page=await browser.newPage({viewport:{width:1152,height:760},serviceWorkers:'block',reducedMotion:'no-preference'})
  page.setDefaultTimeout(20000)
  page.on('pageerror',e=>{errors.push(e.message);console.error(e)})
  await page.routeWebSocket(/\/api\/super\/world$/,socket=>{
    const send=packet=>socket.send(JSON.stringify(packet))
    socket.onMessage(raw=>{
      const packet=JSON.parse(raw)
      if(packet.type==='hi')send({type:'welcome',player:{id:packet.expected,x:-550,y:2950},people:[],n:0,state:{}})
      if(packet.type==='ping')send({type:'pong'})
      if(packet.type==='pose'&&packet.points.length){
        const {x,y,n}=packet.points.at(-1)
        positions.push({x,y,n})
        send({type:'ack',x,y,n})
      }
      if(packet.type==='trip')trips.push(packet)
    })
  })
  await page.goto('http://127.0.0.1:'+server.address().port+'/try/super/')
  await page.locator('#status').filter({hasText:'Online'}).waitFor()
  assert.deepEqual(await position(),{x:-550,y:2950})
  const move=async(key,coordinate,goal,run=false)=>{
    const sign=key==='ArrowUp'||key==='ArrowLeft'?-1:1
    if(run)await page.keyboard.down('Shift')
    await page.keyboard.down(key)
    try {
      await page.waitForFunction(([field,value,d])=>d*(+document.querySelector('#world').dataset[field]-value)>=0,[coordinate,goal,sign])
    } finally {
      await page.keyboard.up(key)
      if(run)await page.keyboard.up('Shift')
    }
    console.log(key,await position())
  }
  const action=()=>page.keyboard.press('x')
  const hint=name=>page.locator('#hint').filter({hasText:name}).waitFor({state:'visible'})
  const dialog=page.locator('#panel')
  const map=dialog.locator('.freight')
  const control=label=>map.getByRole('button',{name:label,exact:true})
  const address=async(x,y)=>{
    await map.getByLabel('X',{exact:true}).fill(String(x))
    await map.getByLabel('Y',{exact:true}).fill(String(y))
  }

  // The solid reception partition ends at x=840. Walk around it via Hall.
  await move('ArrowDown','y',3250,true)
  await move('ArrowRight','x',928,true)
  await move('ArrowUp','y',2230,true)
  await move('ArrowLeft','x',-786,true)
  await move('ArrowUp','y',1322,true)
  await move('ArrowRight','x',-12,true)
  await move('ArrowUp','y',16,true)
  await hint('Tube')
  assert.equal(await page.locator('#room').innerText(),'Warehouse')
  assert.ok(positions.some(p=>p.x< -750&&p.y<1800))
  assert.ok(positions.some(p=>Math.abs(p.x)<49&&p.y<1100&&p.y>300))
  // #27723: exercise the browser renderer on a detached canvas, without
  // changing any fixture or position in the running hotel.
  const ball=await page.evaluate(async()=>{
    const {atmosphere,trajectory}=await import('./atmosphere.mjs')
    const start={x:-1060,y:120,z:0,vx:-620,vy:0,vz:54,t:0}
    const frames=trajectory(start,[]).frames
    const c=document.createElement('canvas').getContext('2d')
    const env=atmosphere({
      player:{x:-1030,y:120},objects:[],local:(_,fallback)=>fallback,
      read:(k,d)=>k==='ball0'?{...start,vx:0,vz:0}:d
    })
    env.step()
    c.translate(1160,-20)
    env.draw(c,-1060,120,300,150)
    const visible=c.getImageData(100,91,1,1).data[3]>0
    const canKick=env.canKick()
    env.dispose()
    return {visible,canKick,rebound:frames.some(f=>f.x===-1088&&f.vx>0),
      inBounds:frames.every(f=>f.x>=-1088)}
  })
  assert.deepEqual(ball,{visible:true,canKick:true,rebound:true,inBounds:true})
  console.log('PASS • Warehouse ball rendering, kick range and west wall rebound')
  await capture('arrival')
  await action()
  assert.equal(await dialog.isVisible(),false,'First touch before registration must be inert')

  // Walk to the real map pedestal. Never set application state or skip frames.
  await move('ArrowRight','x',108)
  await move('ArrowDown','y',34)
  await hint('Map')
  await action()
  const status=map.getByRole('status')
  assert.equal(await status.innerText(),'INITIALIZED')
  await map.getByLabel('Find').fill('Rally')
  await map.locator('nav button').filter({hasText:'Rally'}).first().click()
  assert.equal(await status.innerText(),'Rally')
  await address(-1,0)
  await control('Go').click()
  assert.equal(await status.innerText(),'NOT FOUND')
  await address(101,2)
  await control('Bookmark').click()
  await control('Go').click()
  await map.locator('aside').waitFor({state:'visible'})
  assert.equal(trips.length,0)
  await capture('distance')
  await control('OK').click()
  // Check a real intermediate position, then wait for the arrival control.
  await page.waitForFunction(()=>+document.querySelector('#world').dataset.x>15000)
  const middle=await position()
  assert.ok(middle.x>0 && middle.x<101*2176)
  await capture('crossing')
  await hint('101. 2.')
  assert.deepEqual(await position(),{x:101*2176,y:-2*1792})
  await capture('iris')

  await action()
  const entries=map.locator('nav button')
  await entries.first().waitFor()
  assert.equal(await entries.count(),1)
  assert.match(await entries.first().innerText(),/0\. 0\./)
  await entries.first().click()
  await control('Go').click()
  await hint('Tube')
  assert.deepEqual(await position(),{x:0,y:0})
  await action()
  const shortcut=map.locator('nav button').filter({hasText:'101. 2.'})
  await shortcut.waitFor()
  assert.match(await shortcut.innerText(),/Go/)
  assert.equal(await map.locator('form').isVisible(),false)
  await capture('shortcut')
  const home={x:0,y:0},far={x:101,y:2}
  assert.deepEqual(trips.map(t=>[t.phase,t.source,t.target,t.returning]),[
    ['start',home,far,false],['finish',home,far,false],
    ['start',far,home,true],['finish',far,home,true],
  ])
  assert.deepEqual(errors,[])
  console.log('PASS • Reception → Warehouse → 101. 2. → Tube → saved shortcut',trips)
}catch(error){
  if(page){
    console.error('Travel failure',await position().catch(()=>null),trips,errors)
    await capture('failure').catch(()=>{})
  }
  throw error
}finally{
  await browser?.close()
  server.close()
}
