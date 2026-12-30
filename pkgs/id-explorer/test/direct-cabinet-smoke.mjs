// Run on Fleet from pkgs/id-explorer with CHROME_BIN and Playwright installed.
// The frame host and guest JS/CSS come from this checkout. Only three public
// static WASM binaries are fetched. All saves stay in fresh browser profiles.
import assert from 'node:assert/strict'
import {mkdir, readFile} from 'node:fs/promises'
import {chromium} from 'playwright-core'

if(process.argv.length!==2) throw Error('Usage: node test/direct-cabinet-smoke.mjs')
const mock='https://cabinet.test'
const root=new URL('../',import.meta.url)
const runtime='../id/examples/roc-web-wasm/web/'
const example='../id/examples/roc-kit-live/web/'
const output=new URL('../../target/fleet-output/',root)
const web=path=>readFile(new URL(path,root),'utf8')
const binaries=['live/driftline.wasm','player/apps/sky-courier-web.wasm','player/apps/aurora-reach-web.wasm']
const cache=new Map()
async function binary(path) {
  if(!cache.has(path)){
    const url='https://id-launchpad.developing-today.workers.dev/try/'+path
    const res=await fetch(url,{redirect:'error',signal:AbortSignal.timeout(20000)})
    assert.ok(res.ok,'static GET '+path+' returned '+res.status)
    cache.set(path,Buffer.from(await res.arrayBuffer()))
  }
  return cache.get(path)
}
async function fixture(route){
  const req=route.request(), url=new URL(req.url())
  if(req.method()!=='GET'||url.origin!==mock||!url.pathname.startsWith('/try/'))return route.abort()
  const path=url.pathname.slice(5)
  if(binaries.includes(path))return route.fulfill({body:await binary(path),contentType:'application/wasm'})
  if(path==='fixture')return route.fulfill({contentType:'text/html',body:
    '<meta name=viewport content="width=device-width,initial-scale=1"><iframe title="Cabinet" style="position:fixed;inset:0;width:100%;height:100%;border:0"></iframe>'})
  if(['live/','haven/','reach/'].includes(path)){
    const html=await web((path==='live/'?example:path)+'index.html')
    return route.fulfill({contentType:'text/html',body:html.replace(/<body[^>]*>/,tag=>tag+'<button id="id-save-status">Private saves</button>')})
  }
  const css=path.endsWith('.css')
  if(!/^(?:(?:reach|live|haven|community)\/)?[a-z0-9-]+\.(?:mjs|css)$/.test(path))return route.abort()
  let body
  switch(path){
    case 'runtime.mjs':body=await web(runtime+path);break
    case 'live/live.mjs':body=await web('live/cabinet.mjs')+await web(example+'live.mjs');break
    case 'live/live.css':body=await web(example+'live.css')+await web('live/cabinet.css');break
    case 'live/river.mjs':body=await web(example+'river.mjs');break
    case 'live/controls.mjs':body=await web(runtime+'live-controls.mjs');break
    case 'live/run-replay.mjs':body=await web(runtime+'run-replay.mjs');break
    case 'live/session.mjs':body=await web(runtime+'live-session.mjs');break
    case 'haven/account.mjs':body='export function accountDialog(){} export function signOut(){}';break
    default:
      try{body=await web(path)}catch{return route.abort()}
  }
  return route.fulfill({body,contentType:css?'text/css':'text/javascript'})
}

const browser=await chromium.launch({headless:true,executablePath:process.env.CHROME_BIN})
await mkdir(output,{recursive:true})
let failed=0
try {
  for(const viewport of [{width:320,height:490},{width:740,height:275},{width:390,height:800}]){
    for(const name of ['live','reach','haven']){
      const ctx=await browser.newContext({viewport,isMobile:true,hasTouch:true,serviceWorkers:'block'})
      const page=await ctx.newPage()
      const id='cabinet-'+name+'-'+viewport.width
      const errors=[]
      page.on('pageerror',e=>errors.push(e.message))
      page.setDefaultTimeout(15000)
      try{
        await ctx.route('**/*',fixture)
        await ctx.routeWebSocket('**/*',s=>s.close())
        await page.goto(mock+'/try/fixture')
        const frame=page.frames()[1]
        const base=mock+'/try/'+name+'/'
        const ready={live:'#start:enabled',reach:'#surf[data-mode=ready]',haven:'body[data-ready=true]'}[name]
        const nav={live:'#home',reach:'.wakeModes',haven:'.wordmark'}[name]
        if(viewport.width===390){
          await frame.goto(base)
          await frame.waitForSelector(ready)
          assert.ok(await frame.locator(nav).isVisible())
          assert.equal(await frame.locator('body').getAttribute('data-cabinet'),null)
        }
        await frame.goto(base+'?cabinet=1')
        await frame.waitForSelector(ready)
        assert.equal(await frame.locator('body').getAttribute('data-cabinet'),'1')
        assert.equal(await frame.locator('a[href="/try/store/"]:visible').count(),0)
        const fits=async (...selectors)=>{
          for(const selector of selectors){
            const box=await frame.locator(selector).boundingBox()
            assert.ok(box&&box.x>=-1&&box.y>=-1&&box.x+box.width<=viewport.width+1&&box.y+box.height<=viewport.height+1,
              selector+' outside frame '+JSON.stringify(box))
          }
          assert.ok(await frame.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1),'horizontal overflow')
        }
        if(name==='live'){
          await fits('#course','#start')
          await frame.tap('#start')
          await frame.waitForFunction(()=>+document.querySelector('#course').dataset.tick>2)
          await fits('#course','#dash','#pause','#leave')
          await frame.tap('#dash')
          await frame.tap('#pause')
          await frame.waitForSelector('#course[data-phase=paused]')
          await fits('#step','#pause')
          await frame.tap('#step')
        }else if(name==='reach'){
          await fits('#surfBoard','#surfStart')
          await frame.tap('#surfStart')
          await frame.waitForFunction(()=>+document.querySelector('#surf').dataset.frame>2)
          await fits('#surfBoard','#stick','#surfDash','#surfPause')
          await frame.tap('#surfDash')
          await frame.tap('#surfPause')
          await frame.waitForSelector('#surfDialog[open] #surfResume')
          await frame.tap('#surfResume')
          await frame.waitForSelector('#surf[data-mode=playing]')
        }else{
          await fits('#routes','#market button:enabled >> nth=0')
          await frame.tap('#market button:enabled >> nth=0')
          assert.match(await frame.locator('#pack').innerText(),/Cargo 1\//)
          await frame.tap('#routes button:enabled >> nth=0')
          assert.match(await frame.locator('#flights').innerText(),/^1 /)
          assert.equal(await frame.locator('.elsewhere:visible,footer:visible').count(),0)
        }
        assert.deepEqual(errors,[])
        console.log('PASS',id)
      }catch(e){
        failed++
        console.error('FAIL',id,e.message,errors)
      }finally{
        await page.screenshot({path:new URL(id+'.png',output).pathname})
        await ctx.close()
      }
    }
  }
  assert.equal(failed,0)
}finally{await browser.close()}
