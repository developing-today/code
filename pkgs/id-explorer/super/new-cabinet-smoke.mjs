// Run with Node 24 and CHROME_BIN from the same Fleet job as smoke.mjs.
import {chromium} from 'playwright-core'
import {execFileSync} from 'node:child_process'
import {mkdtemp,copyFile,readFile,rm,mkdir} from 'node:fs/promises'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import assert from 'node:assert/strict'

const dir=await mkdtemp(join(tmpdir(),'id-cabinet-check-'))
let browser,server
try {
  for(const f of ['new-cabinet.mjs','boards.mjs','sdk.mjs'])await copyFile(new URL(f,import.meta.url),join(dir,f))
  execFileSync(process.execPath,[join(dir,'new-cabinet.mjs'),'moonmail'],{cwd:dir})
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
  await page.getByRole('button',{name:/Lane 1/}).tap()
  assert.equal(await page.locator('section button').first().getAttribute('aria-pressed'),'true')
  const mail=page.locator('i')
  const before=await mail.evaluate(el=>el.style.top)
  await tap('Next tick')
  assert.notEqual(await mail.evaluate(el=>el.style.top),before)
  assert.equal(await page.locator('section button').first().getAttribute('aria-pressed'),'true')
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
