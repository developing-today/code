// Local scaffolding only. Production has an explicit allowlist.
import {mkdirSync,writeFileSync} from 'node:fs'
import {fileURLToPath} from 'node:url'

const [slug,...extra]=process.argv.slice(2)
if(!slug||extra.length||slug.length>24||!/^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/.test(slug)||
   /^(pool|con|prn|aux|nul|com\d|lpt\d)$/.test(slug)){
  console.error('Usage: node super/new-cabinet.mjs my-slug (1–24 lowercase letters, digits and single hyphens, starting with a letter. Reserved names include pool.)')
  process.exit(2)
}
const dir=new URL('./'+slug+'/',import.meta.url)
try {mkdirSync(dir)} catch(error) {
  if(error.code!=='EEXIST')throw error
  console.error('Already exists, left untouched: '+fileURLToPath(dir))
  process.exit(1)
}
function write(file,body){writeFileSync(new URL(file,dir),body.trim()+'\n',{flag:'wx'})}

write('game.mjs',`
// Moonmail. Pure rules only. Bump build whenever the rules change.
export const game={
  id:'${slug}',build:'moonmail-1',version:1,tickHz:10,
  validSettings:s=>Object.keys(s).length===1&&['orbit','rush'].includes(s.mode),
  validInput:i=>Object.keys(i).length===1&&[0,1,2].includes(i.lane),
  init:seed=>({lane:1,parcel:seed%3,seed,fall:0,delivered:0,streak:0,points:0}),
  step(s,input,settings){
    s.lane=input.lane??s.lane
    s.fall+=settings.mode==='rush'?2:1
    if(s.fall>=16){
      s.streak=s.lane===s.parcel?s.streak+1:0
      s.points+=s.streak
      s.delivered++
      s.fall=0
      s.seed=(Math.imul(s.seed,1664525)+1013904223)>>>0
      s.parcel=s.seed%3
    }
    return s
  },
  finished:s=>s.delivered===12,
  score:s=>s.points
}
`)

write('style.css',`*{box-sizing:border-box}
body{margin:0 auto;padding:14px;max-width:460px;color:#f6f4ff;background:#100e24;font:16px/1.4 system-ui}
h1{margin:0;color:#ffe398;letter-spacing:-.04em}p{margin:.6em 0}
button,select,dialog{color:inherit;font:inherit;background:#2e2651;border:1px solid #685b90;border-radius:.8em;padding:8px}
button,select{min-height:46px;cursor:pointer;touch-action:manipulation}
button:disabled,select:disabled{opacity:.55}
button:focus-visible,select:focus-visible{outline:3px solid #ffcf85}
section,nav,header{display:flex;gap:6px;align-items:center;flex-wrap:wrap}
header{justify-content:space-between}button{flex:1 auto}
section{margin:12px 0;height:clamp(180px,40svh,430px);background:radial-gradient(circle at 75% 19%,#fff1c4 0 6%,transparent 6.3%),linear-gradient(#322960,#993f74 80%,#201739);border-radius:18px;padding:6px}
section button{position:relative;height:100%;flex:1;display:flex;align-items:end;justify-content:center;background:repeating-radial-gradient(circle at 35% 20%,#fff6 0 1px,transparent 1px 20px) 0 0/42px 45px}
section button[aria-pressed=true]{border:2px solid #85ffd9;box-shadow:inset 0 -46px #145453}
b{color:#85ffd9}i{position:absolute;left:50%;transform:translateX(-50%);font:38px/1 system-ui;color:#fff1a3;text-shadow:0 3px #7b2549,0 0 8px #f77}
dialog{background:#17132c;width:min(94%,440px)}dialog::backdrop{background:#090526cf}
`)

write('index.html',`
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Moonmail · ${slug}</title>
<link rel="stylesheet" href="./style.css">
<header><h1>☾ Moonmail</h1><label>Pace <select><option value="orbit">Orbit</option><option value="rush">Rush</option></select></label></header>
<p>Catch 12 letters. Tap a lane or press 1, 2 or 3. Each catch in a row earns one more point.</p>
<b id="score"></b>
<section aria-label="Mail lanes">
  <button aria-label="Lane 1">1</button><button aria-label="Lane 2">2</button><button aria-label="Lane 3">3</button>
</section>
<nav>
  <button id="start">Start</button><button id="pause" disabled>Pause</button>
  <button id="step" disabled>Next tick</button><button id="replay" disabled>Replay</button>
  <button id="records">Personal records</button>
</nav>
<p id="status" role="status">Local practice * · No uploads</p>
<dialog aria-label="Personal records"><form method="dialog"><button>Back</button></form><div></div></dialog>
<script type="module" src="./play.mjs"></script>
</html>
`)

write('play.mjs',`
import {game} from './game.mjs'
import {createRun,replay,verifyRun} from '../sdk.mjs'
import {boards,record} from '../boards.mjs'

const el=id=>document.getElementById(id)
const lanes=[...document.querySelectorAll('section button')]
const pace=document.querySelector('select'),dialog=document.querySelector('dialog')
const mail=document.createElement('i')
mail.textContent='✉'
mail.setAttribute('aria-hidden','true')
const key=k=>'local-demo.'+game.id+'.'+k
const api={
  local(k,fallback){try{return JSON.parse(localStorage.getItem(key(k)))??fallback}catch{return fallback}},
  save(k,value){try{localStorage.setItem(key(k),JSON.stringify(value))}catch{}},
  panel(){const root=dialog.querySelector('div');root.replaceChildren();return root}
}
let run,viewer,last
const active=()=>run&&run.mode!=='ended'
function paint({state:s,settings,mode,input}){
  el('score').textContent=s.points+' pts · '+s.streak+' streak · '+s.delivered+'/12'
  for(const [i,lane] of lanes.entries()){
    lane.setAttribute('aria-pressed',String(i===(input?.lane??s.lane)))
    lane.setAttribute('aria-label','Lane '+(i+1)+(i===s.parcel&&mode!=='ended'?', letter':''))
    lane.disabled=mode==='ended'||!!viewer
  }
  lanes[s.parcel].append(mail)
  mail.hidden=mode==='ended'
  mail.style.top=s.fall*4.4+'%'
  pace.value=settings.mode
  pace.disabled=!!viewer
  el('start').textContent=mode==='ended'||viewer?'Start':'Restart'
  el('pause').textContent=mode==='paused'?'Resume':'Pause'
  el('pause').disabled=mode==='ended'||!!viewer
  el('step').disabled=mode!=='paused'||!!viewer
  el('replay').disabled=!last||!!active()
  el('replay').textContent=viewer?'Close replay':'Replay'
  const text=(viewer?'Replay · ':'')+mode+' · Local practice *'
  if(el('status').textContent!==text)el('status').textContent=text
}
paint({state:game.init(0),settings:{mode:'orbit'},mode:'ended'})
el('status').textContent='Local practice * · No uploads'

function closeReplay(){
  if(!viewer)return
  viewer.close()
  viewer=null
  if(run)paint(run.frame)
}
el('start').onclick=()=>{
  if(active())return run.restart()
  closeReplay()
  run=createRun(game,{id:crypto.getRandomValues(new Uint32Array(4)).join('-'),
    seed:crypto.getRandomValues(new Uint32Array(1))[0],settings:{mode:pace.value}})
  run.watch(frame=>{
    paint(frame)
    // Leave room for a final frame, even after thousands of restarts.
    if(frame.seq===4096)queueMicrotask(()=>{
      if(!active())return
      run.end()
      el('status').textContent='Practice limit reached · Start a fresh run'
    })
  })
}
el('pause').onclick=()=>run.mode==='playing'?run.pause():run.resume()
pace.onchange=()=>{if(active())run.settings({mode:pace.value})}
lanes.forEach((button,lane)=>{button.onclick=()=>run.input({lane})})
document.addEventListener('keydown',e=>{
  if(!dialog.open&&!e.repeat&&!e.metaKey&&!e.ctrlKey&&!e.altKey&&/^[123]$/.test(e.key))lanes[+e.key-1].click()
})
function pause(){
  if(run?.mode==='playing')run.pause()
}
document.addEventListener('visibilitychange',()=>{if(document.hidden)pause()})

function advance(manual){
  const state=manual?run.nextTick():run.tick()
  if(!game.finished(state))return
  run.end()
  last=run.export()
  paint(run.frame)
  const result=verifyRun(game,last)
  if(!result.ok)throw Error(result.error)
  const saved=record(api,game,last)
  el('status').textContent='Final · '+result.score+' pts * · '+(saved.ok?
    (saved.retained?'Personal score saved':'Outside your top scores'):saved.reason)
}
el('step').onclick=()=>advance(true)
// Intentional 10 Hz Moonmail simulation tick (game.tickHz === 10).
setInterval(()=>{if(run?.mode==='playing')advance(false)},1000/game.tickHz)
el('replay').onclick=()=>{
  if(viewer)return closeReplay()
  viewer=replay(game,last)
  viewer.watch(paint)
  viewer.play()
}
el('records').onclick=()=>{
  pause()
  if(viewer)closeReplay()
  boards(api,game,last)
  dialog.showModal()
}
`)

write('game.test.mjs',`
import test from 'node:test'
import assert from 'node:assert/strict'
import {game} from './game.mjs'
import {createRun,replay,verifyRun} from '../sdk.mjs'
import {personal,record} from '../boards.mjs'

test('12 perfect deliveries, single stepping, retry, playback and a private score',()=>{
  const run=createRun(game,{id:'demo-1',seed:42,settings:{mode:'orbit'}})
  assert.throws(()=>run.input({lane:3}))
  run.tick()
  run.restart()
  run.settings({mode:'rush'})
  run.pause()
  const frozen=run.state
  run.input({lane:0})
  assert.deepEqual(run.state,frozen)
  assert.equal(run.frame.input.lane,0)
  run.nextTick()
  assert.equal(run.state.lane,0)
  assert.equal(run.mode,'paused')
  assert.equal(run.state.fall,2)
  run.resume()
  for(let i=1;i<96;i++){
    run.input({lane:run.state.parcel})
    run.tick()
  }
  run.end()
  const saved=run.export(),result=verifyRun(game,saved)
  assert.ok(result.ok&&result.finished&&result.offline&&result.adjusted&&result.assisted)
  assert.equal(result.eligible,false)
  assert.equal(result.score,78)
  const viewer=replay(game,saved)
  assert.deepEqual(viewer.seek(viewer.length-1),run.frame)
  viewer.close()
  const data=new Map()
  const api={local:(k,d)=>data.get(k)??d,save:(k,v)=>data.set(k,v)}
  assert.equal(record(api,game,saved).ok,false)
  api.save('records.enabled.v1',true)
  assert.equal(record(api,game,saved).ok,true)
  assert.equal(personal(api)[0][0].score,78)
  saved.frames.at(-1).state.points++
  assert.equal(verifyRun(game,saved).ok,false)
  assert.equal(record(api,game,saved).ok,false)
})
`)

console.log('Created '+fileURLToPath(dir)+'\nFrom pkgs/id-explorer run\n  node --test super/'+slug+'/game.test.mjs\n  python3 -m http.server 8000 --bind 127.0.0.1 --directory super\nOpen http://127.0.0.1:8000/'+slug+'/')
