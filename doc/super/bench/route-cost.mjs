// From pkgs/id-explorer on Fleet run node ../../doc/super/bench/route-cost.mjs.
// No arguments. Mobile viewport on host CPU. Times exclude painting, input delivery and transport.
import {createRequire} from 'node:module'
import {resolve} from 'node:path'
import {readFile} from 'node:fs/promises'
if(process.argv.length!==2)throw Error('Unexpected argument: '+process.argv[2])
const {chromium}=createRequire(resolve('package.json'))('playwright-core')
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN})
try {
  const viewport={width:390,height:844}
  const page=await browser.newPage({viewport,isMobile:true,hasTouch:true,deviceScaleFactor:2})
  const origin='https://route.test'
  await page.route('**/*',async route=>{
    const url=new URL(route.request().url())
    if(url.origin!==origin)return route.abort()
    if(url.pathname==='/')return route.fulfill({contentType:'text/html',headers:{
      'Cross-Origin-Opener-Policy':'same-origin','Cross-Origin-Embedder-Policy':'require-corp'
    },body:'<meta name="viewport" content="width=device-width,initial-scale=1">'})
    if(!/^\/[a-z-]+\.mjs$/.test(url.pathname))return route.abort()
    return route.fulfill({contentType:'text/javascript',body:await readFile('super'+url.pathname)})
  })
  await page.goto(origin)
  const cdp=await page.context().newCDPSession(page)
  const heap=async()=>{
    await cdp.send('HeapProfiler.collectGarbage')
    return (await cdp.send('Runtime.getHeapUsage')).usedSize
  }
  const samples=120,warmups=10,copies=64
  const report={chromium:browser.version(),viewport,samples,warmups,copies,
    memory:'Approximate retained V8 heap per active request after GC sharing one warm world. Excludes temporary grids and native memory.'}
  for(const name of ['receptionToShop','warehouse23040','warehouse230400']){
    report[name]=await page.evaluate(async({name,samples,warmups})=>{
      const {floor,spawn}=await import('/floor.mjs')
      const {catalog,movement}=await import('/play.mjs')
      const {warehouse,WAREHOUSE_W,WAREHOUSE_H}=await import('/tube.mjs')
      const {clickWalk}=await import('/walk.mjs')
      const far=name.startsWith('warehouse'),range=far?Number(name.slice(9)):0
      const start=far?{x:WAREHOUSE_W*2e9,y:-WAREHOUSE_H*2e9-112}:spawn
      const p={...start},api={player:p,catalog:catalog([]),read:(_,v)=>v,local:(_,v)=>v,
        validating:()=>false,online:()=>true,sound(){},say:s=>{throw Error(s)}}
      Object.assign(api,floor(api))
      const tube=warehouse(api),input={x:0,y:0,fast:true}
      const dest=far?{x:p.x+range,y:p.y}:api.objects.find(o=>o.kind==='shop')
      const setup=[],worst=[]
      for(let i=-warmups;i<samples;i++){
        Object.assign(p,start)
        const feet=movement(p,api),actions=[]
        const nav=clickWalk(api,tube,o=>actions.push(o))
        const t=performance.now()
        if(!nav.go(dest))throw Error('Route refused')
        const init=performance.now()-t
        let max=0
        for(let j=0;j<(range>23040?18000:2100)&&nav.active();j++){
          const before=performance.now()
          const controls=nav.steer(.05,input)
          max=Math.max(max,performance.now()-before)
          feet.step(.05,controls,far?tube.objects(p.x,p.y):api.objects)
        }
        if(nav.active()||(far?Math.hypot(p.x-dest.x,p.y-dest.y)>1||actions.length:actions.length!==1||actions[0]!==dest))
          throw Error('Wrong arrival')
        if(i>=0){setup.push(init);worst.push(max)}
      }
      Object.assign(p,start)
      window.hold=n=>Array.from({length:n},()=>{
        const nav=clickWalk(api,tube,()=>{})
        if(!nav.go(dest)||!nav.active())throw Error('Expected active route')
        return nav
      })
      function percentiles(values){
        values.sort((a,b)=>a-b)
        const at=f=>+values[Math.ceil(values.length*f)-1].toFixed(4)
        return {p50:at(.5),p95:at(.95),p99:at(.99),max:at(1)}
      }
      return {isolated:crossOriginIsolated,goMs:percentiles(setup),worstSteerMsPerWalk:percentiles(worst)}
    },{name,samples,warmups})
    const baseline=await heap()
    await page.evaluate(n=>{window.requests=window.hold(n)},copies)
    report[name].retainedBytesPerRequest=Math.round((await heap()-baseline)/copies)
    await page.evaluate(()=>{delete window.requests;delete window.hold})
  }
  console.log(JSON.stringify(report,null,2))
} finally {
  await browser.close()
}
