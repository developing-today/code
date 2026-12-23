// Run with Node 24 and CHROME_BIN from the same Fleet job as smoke.mjs.
import {createRun} from './sdk.mjs'
import {rallyGame} from './rally.mjs'
import {lanternGame} from './lanterns.mjs'
import {chromium} from 'playwright-core'
import {execFileSync} from 'node:child_process'
import {mkdtemp,copyFile,readFile,rm,mkdir} from 'node:fs/promises'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import assert from 'node:assert/strict'

if(process.argv.length!==2)throw Error('Unexpected argument: '+process.argv[2])
// #27776: paused input is observable before the next simulation step
// for both a held direction and a discrete pad event.
for(const [game,settings,input] of [
  [rallyGame,{hz:60,duration:1440,mode:'practice'},{direction:1}],
  [lanternGame,{hz:60,mode:'drift'},{at:1,lane:1,count:1}],
]){
  const run=createRun(game,{settings,seed:42})
  run.pause()
  const before=run.state
  run.input(input)
  assert.deepEqual(run.frame.input,input)
  assert.deepEqual(run.state,before)
  assert.equal(run.frame.tick,0)
  run.nextTick()
  assert.deepEqual(run.state,game.step(before,input,settings))
  assert.equal(run.frame.tick,1)
}
const dir=await mkdtemp(join(tmpdir(),'id-cabinet-check-'))
let browser,server
try {
  for(const f of ['new-cabinet.mjs','boards.mjs','sdk.mjs'])await copyFile(new URL(f,import.meta.url),join(dir,f))
  execFileSync(process.execPath,[join(dir,'new-cabinet.mjs'),'moonmail'],{cwd:dir})
  execFileSync(process.execPath,['--test',join(dir,'moonmail/game.test.mjs')],{cwd:dir,stdio:'inherit'})
  const files=new Map()
  for(const file of ['sdk.mjs','boards.mjs','moonmail/index.html','moonmail/style.css','moonmail/game.mjs','moonmail/play.mjs'])
    files.set('/'+file,await readFile(join(dir,file)))
  server=createServer((req,res)=>{
    const file=req.url==='/moonmail/'?'/moonmail/index.html':req.url
    if(!files.has(file))return res.writeHead(404).end()
    res.writeHead(200,{'content-type':file.endsWith('.html')?'text/html':file.endsWith('.css')?'text/css':'text/javascript'})
    res.end(files.get(file))
  })
  server.listen(0,'127.0.0.1')
  await once(server,'listening')
  browser=await chromium.launch({headless:true,executablePath:process.env.CHROME_BIN})
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.goto('http://127.0.0.1:'+server.address().port+'/moonmail/')
  page.setDefaultTimeout(6000)
  const tap=name=>page.getByRole('button',{name,exact:true}).tap()
  await tap('Start')
  await tap('Pause')
  await page.locator('select').selectOption('rush')
  const mail=page.locator('i')
  const snapshot=()=>mail.evaluate(el=>[el.style.top,document.querySelector('#score').textContent])
  const selected=()=>page.locator('section button').evaluateAll(nodes=>nodes.map(b=>b.getAttribute('aria-pressed')))
  for(const lane of [1,3]){
    const before=await snapshot()
    if(lane===1)await page.getByRole('button',{name:/Lane 1/}).tap()
    else await page.keyboard.press(String(lane))
    const expected=[1,2,3].map(n=>String(n===lane))
    assert.deepEqual(await selected(),expected)
    assert.deepEqual(await snapshot(),before,'preview did not advance the clock or score')
    await tap('Next tick')
    assert.notEqual((await snapshot())[0],before[0])
    assert.deepEqual(await selected(),expected)
  }
  await tap('Resume')
  await tap('Restart')
  await page.keyboard.press('2')
  await mkdir('../../target/fleet-output',{recursive:true})
  await page.screenshot({path:'../../target/fleet-output/super-moonmail.png'})
  await page.locator('#status').filter({hasText:'Final'}).waitFor({timeout:20000})
  await tap('Replay')
  await page.locator('#status').filter({hasText:'Replay'}).waitFor()
  await tap('Close replay')
  await tap('Personal records')
  await tap('Save future results')
  await tap('Add last round')
  await page.getByText('Personal result saved',{exact:true}).waitFor()
  await tap('Clear records')
  await tap('Confirm clear')
  await page.getByText(/Personal scores cleared/).waitFor()
  assert.deepEqual(errors,[])
  console.log('PASS · generated cabinet, tap and keyboard, pace, pause, manual step, retry, finish, replay, save and clear')
} finally {
  await browser?.close()
  server?.close()
  await rm(dir,{recursive:true,force:true})
}
