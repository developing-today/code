// Run from pkgs/id-explorer with Playwright, esbuild and CHROME_BIN on Fleet.
// A real browser can keep fetching from a worker after the page goes offline.
// Cut the local transport as well and exercise two generations of today's worker.
import {createRequire} from 'node:module'
import {resolve} from 'node:path'
import {createServer} from 'node:http'
import {readFile} from 'node:fs/promises'
import {once} from 'node:events'
import assert from 'node:assert/strict'
const require=createRequire(resolve('package.json'))
const {chromium}=require('playwright-core')
const {build}=require('esbuild')
const assets=new Map()
for(const path of ['super/marks.mjs','graph/pack.mjs']){
  const result=await build({entryPoints:[path],bundle:true,minify:true,format:'esm',write:false})
  assets.set('/try/'+path,result.outputFiles[0].contents)
}
const next=await readFile('super/sw.mjs','utf8')
const fresh=next.match(/id-super-shell-\d+/)[0]
const name=fresh.replace(/\d+$/,n=>String(Number(n)-1))
const old=next.replace(fresh,name)
assert.notEqual(name,fresh)
const manifest=new Set(JSON.parse(next.match(/const files=(\[.*\])/)[1].replaceAll("'",'"'))
  .map(file=>new URL(file,'http://localhost/try/super/').pathname))
let phase=0,bad=0,offline=false
const server=createServer(async(req,res)=>{
  if(offline){req.socket.destroy();return}
  const path=new URL(req.url,'http://localhost').pathname
  function send(data,type='text/javascript'){res.writeHead(200,{'Content-Type':type,'Cache-Control':'no-store'});res.end(data)}
  if(path==='/health')return send('<title>Observer</title>','text/html')
  if(path==='/try/store/api')return send('{"actor":{"guest":true},"listings":[]}', 'application/json')
  if(path==='/try/super/sw.mjs')return send(phase?next+'\n// build '+phase:old)
  if(phase===1&&path==='/try/super/walk.mjs'){bad++;return send('<title>Unrelated HTML response</title>','text/html')}
  if(manifest.has(path)){
    const file=path==='/try/super/'?'super/index.html':path.slice(5)
    try{
      const data=assets.get(path)??await readFile(file)
      const type=file.endsWith('html')?'text/html':file.endsWith('css')?'text/css':'text/javascript'
      return send(data,type)
    }catch{}
  }
  res.writeHead(404);res.end()
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
const base='http://127.0.0.1:'+server.address().port
const url=base+'/try/super/'
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN})
try{
  const c=await browser.newContext({viewport:{width:390,height:844},hasTouch:true,isMobile:true})
  c.setDefaultTimeout(14000)
  await c.addInitScript(()=>Object.defineProperty(navigator,'onLine',{value:false}))
  const obs=await c.newPage()
  await obs.goto(base+'/health')
  const page=await c.newPage()
  await page.goto(url)
  await page.waitForFunction(()=>!!navigator.serviceWorker.controller)
  const keys=()=>obs.evaluate(()=>caches.keys())
  assert.deepEqual(await keys(),[name])
  const attempt=()=>page.evaluate(async()=>{
    const r=await navigator.serviceWorker.getRegistration()
    let check
    const state=new Promise(resolve=>{
      r.addEventListener('updatefound',()=>{
        const w=r.installing
        check=()=>{if(['redundant','installed'].includes(w.state))resolve(w.state)}
        w.addEventListener('statechange',check);check()
      },{once:true})
    })
    await r.update()
    return Promise.race([state,new Promise(resolve=>setTimeout(()=>resolve('timeout'),12000))])
  })
  await page.locator('#world[data-motion=idle]').waitFor()
  phase=1
  assert.equal(await attempt(),'redundant')
  assert.ok(bad>0)
  assert.deepEqual(await keys(),[name])
  // An online failure must not replace a known-good cached module either.
  assert.match(await page.evaluate(()=>fetch('./walk.mjs').then(r=>r.text())),/Unrelated HTML/)
  offline=true
  await c.setOffline(true)
  const first=await page.reload()
  assert.equal(first.fromServiceWorker(),true)
  await page.locator('#world[data-motion=idle]').waitFor()
  console.log('PASS corrupted upgrade retained',name,'and playable offline reception')
  offline=false
  await c.setOffline(false)
  phase=2
  assert.equal(await attempt(),'installed')
  assert.deepEqual((await keys()).sort(),[name,fresh].sort())
  await page.close()
  await obs.waitForFunction(async name=>(await caches.keys()).length===1&&(await caches.keys())[0]===name,fresh)
  offline=true
  await c.setOffline(true)
  const p2=await c.newPage()
  const second=await p2.goto(url)
  assert.ok(second.fromServiceWorker())
  await p2.locator('#world[data-motion=idle]').waitFor()
  await p2.locator('#settings').tap()
  await p2.locator('#panel[open]').waitFor()
  console.log('PASS active page protected, valid upgrade activated',fresh,'and cached controls open')
}finally{await browser.close();server.close()}
