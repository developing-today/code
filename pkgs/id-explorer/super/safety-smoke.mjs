// Usage: node super/safety-smoke.mjs (no arguments; optional CHROME_BIN).
// #27783 oracle: change presence while the dialog stays open, then check
// the actual request against the SQLite-backed room safety implementation.
import {DatabaseSync} from 'node:sqlite'
import {readFile} from 'node:fs/promises'
import assert from 'node:assert/strict'
import {chromium} from 'playwright-core'
import {openSafety} from './safety.mjs'

if(process.argv.length!==2)throw Error('Unexpected argument: '+process.argv[2])
const owner='u-'+'a'.repeat(32),id='u-'+'b'.repeat(32)
const message={id,name:'Bob',seq:5,proof:crypto.randomUUID(),at:Date.now(),text:'Hello'}
const db=new DatabaseSync(':memory:')
db.exec('CREATE TABLE events(seq INTEGER PRIMARY KEY,actor TEXT,at INTEGER,kind TEXT,payload TEXT)')
db.prepare('INSERT INTO events VALUES(?,?,?,?,?)').run(message.seq,id,message.at,'chat',
  JSON.stringify({proof:message.proof,text:message.text,alias:message.name}))
const safety=openSafety({exec:(q,...args)=>db.prepare(q).all(...args)})
const requests=[]
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN})
try{
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  page.setDefaultTimeout(6000)
  const script=await readFile(new URL('./safety.mjs',import.meta.url))
  await page.route('**/*',route=>route.fulfill(route.request().url().endsWith('safety.mjs')
    ?{contentType:'text/javascript',body:script}
    :{contentType:'text/html',body:'<main></main>'}))
  await page.exposeFunction('request',command=>{
    requests.push(command)
    return safety.handle({user:owner,player:{id:owner}},command,Date.now(),()=>[])
  })
  await page.goto('https://room.invalid/')
  await page.evaluate(async({owner,message})=>{
    const {roomSafety}=await import('./safety.mjs')
    const root=document.querySelector('main')
    let cleanup
    window.present=true
    const api={
      player:{id:owner},people:()=>window.present?[message]:[],
      panel(){cleanup?.();root.replaceChildren();return root},
      onClose:fn=>{cleanup=fn},
      safety:{request:window.request,hidden:()=>false}
    }
    window.openBlock=()=>roomSafety(api,()=>{},{id:message.id,name:message.name})
    window.openReport=()=>roomSafety(api,()=>{},null,message)
    window.openBlock()
  },{owner,message})
  const button=name=>page.getByRole('button',{name,exact:true})
  const depart=()=>page.evaluate(()=>{window.present=false})
  // No receipt. A departure even in the click task must suppress the request.
  await page.evaluate(()=>{
    window.present=false
    document.querySelector('button').click()
  })
  assert.ok(await button('Confirm block').isDisabled())
  assert.equal(requests.length,0)
  await page.evaluate(()=>{window.present=true})
  await page.getByText(/currently in the room/).waitFor()
  assert.ok(await button('Confirm block').isEnabled())
  await depart()
  await page.getByText(/unavailable or expired/).waitFor()
  assert.ok(await button('Confirm block').isDisabled())

  // A signed-in report remains available after departure. A matching fresh
  // receipt also authorizes a block on the server without a live visitor.
  await page.evaluate(()=>{window.present=true;window.openReport()})
  await depart()
  await page.getByText(/receipt-backed block available/).waitFor()
  await button('Submit report').tap()
  await page.getByText('Report stored privately.').waitFor()
  await page.evaluate(()=>{window.present=true})
  await button('Block sender').tap()
  await button('Confirm block').waitFor()
  await depart()
  await button('Confirm receipt-backed block').tap()
  await page.getByText('Room block saved.').waitFor()
  assert.deepEqual(requests.map(r=>r.op),['report','block'])
  assert.equal(safety.list(owner,Date.now())[0].peer,id)
  assert.equal(db.prepare('SELECT peer FROM room_reports').get().peer,id)

  // Expiry changes the open report without another button press.
  await page.evaluate(()=>{window.openReport();Date.now=()=>Number.MAX_SAFE_INTEGER})
  await page.getByText(/unavailable or expired/).waitFor()
  assert.ok(await button('Block sender').isDisabled())
  assert.deepEqual(errors,[])
  console.log('PASS · departure during confirmation, report, receipt-backed block and expiry')
}finally{
  await browser.close()
  db.close()
}
