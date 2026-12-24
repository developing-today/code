// Usage: SUPER_STAGE=/absolute/path/to/staged/try node super/offline-shell-smoke.mjs
// No arguments. CHROME_BIN optionally selects a Chromium installation.
// #28175 oracle: an invalid update cannot evict the playable release. Cut
// the origin itself so the worker has no separate online transport.
import assert from 'node:assert/strict'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {readFile} from 'node:fs/promises'
import {extname,isAbsolute,resolve,sep} from 'node:path'
import {chromium} from 'playwright-core'

if(process.argv.length!==2){
  console.error('Unexpected argument:',process.argv[2])
  process.exit(2)
}
const root=process.env.SUPER_STAGE
if(!root||!isAbsolute(root))throw Error('Set SUPER_STAGE to the absolute staged try directory')
const types={'.css':'text/css','.html':'text/html','.mjs':'text/javascript'}
const script=await readFile(resolve(root,'super/sw.mjs'),'utf8')
const cache=/const cacheName='(id-super-shell-\d+)'/.exec(script)[1]
const next=cache.replace(/\d+$/,v=>String(Number(v)+1))
let phase='initial',brokenResponses=0
const server=createServer(async(req,res)=>{
  const path=req.url.split('?')[0]
  const file=resolve(root,path==='/try/super/'?'super/index.html':path.slice(5))
  const type=types[extname(file)]
  if(req.method==='GET'&&path.startsWith('/try/')&&file.startsWith(resolve(root)+sep)&&type){
    if(phase==='broken'&&path==='/try/super/walk.mjs'){
      brokenResponses++
      res.writeHead(200,{'content-type':'text/html','cache-control':'no-store'})
      return res.end('<html>fallback</html>')
    }
    try{
      const body=path==='/try/super/sw.mjs'&&phase!=='initial'
        ?script.replace(cache,next)+'\n// '+phase:await readFile(file)
      res.writeHead(200,{'content-type':type,'cache-control':'no-store'})
      return res.end(body)
    }catch{}
  }
  res.writeHead(404)
  res.end()
})

const browser=await chromium.launch({executablePath:process.env.CHROME_BIN||undefined})
try{
  server.listen(0,'127.0.0.1')
  await once(server,'listening')
  const url='http://127.0.0.1:'+server.address().port+'/try/super/'
  const context=await browser.newContext({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
  const errors=[]
  context.on('page',page=>page.on('pageerror',e=>errors.push(e.message)))
  const page=await context.newPage()
  await page.goto(url)
  await page.waitForFunction(()=>navigator.serviceWorker.controller!==null)
  const generations=p=>p.evaluate(async()=> (await caches.keys()).filter(k=>k.startsWith('id-super-shell-')))
  assert.deepEqual(await generations(page),[cache])
  async function update(){
    return page.evaluate(async()=>{
      const reg=await navigator.serviceWorker.ready
      const found=new Promise(done=>reg.addEventListener('updatefound',()=>{
        const worker=reg.installing
        worker.addEventListener('statechange',()=>{
          if(['redundant','installed'].includes(worker.state))done(worker.state)
        })
      },{once:true}))
      await reg.update()
      return Promise.race([found,new Promise((_,reject)=>setTimeout(()=>reject(Error('No worker update')),20000))])
    })
  }
  phase='broken'
  assert.equal(await update(),'redundant')
  assert.ok(brokenResponses>0)
  assert.deepEqual(await generations(page),[cache])
  async function playable(p,response){
    assert.equal(response.status(),200)
    assert.ok(response.fromServiceWorker())
    await p.locator('#settings').tap({timeout:10000})
    await p.locator('#panel[open]').waitFor({timeout:10000})
    assert.equal(await p.locator('#room').textContent(),'Reception')
    assert.ok(await p.evaluate(()=>[...document.styleSheets].some(s=>s.href?.endsWith('/fixtures.css')&&s.cssRules.length)))
    await p.locator('#exit').tap()
    assert.deepEqual(errors,[])
  }
  async function stop(){
    const closed=once(server,'close')
    server.close()
    server.closeAllConnections()
    await closed
  }
  const port=server.address().port
  await stop()
  await playable(page,await page.reload())
  console.log('Previous shell survived the malformed update and offline reload')
  phase='repaired'
  server.listen(port,'127.0.0.1')
  await once(server,'listening')
  assert.equal(await update(),'installed')
  await page.close()
  const fresh=await context.newPage()
  await fresh.goto(url)
  await fresh.waitForFunction(async old=>!(await caches.keys()).includes(old),cache)
  assert.deepEqual(await generations(fresh),[next])
  await fresh.close()
  await stop()
  const cold=await context.newPage()
  await playable(cold,await cold.goto(url))
  console.log('Repaired shell opened Reception and Settings in a new offline tab')
}finally{
  server.close()
  server.closeAllConnections()
  await browser.close()
}

