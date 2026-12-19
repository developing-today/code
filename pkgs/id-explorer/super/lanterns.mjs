// Lanterns · original two-pad rhythm cabinet. The reducer has no clock,
// browser or audio dependency. The score depends only on accepted game ticks.
import {createRun,replay} from './sdk.mjs'
import {boards,record} from './boards.mjs'

const patterns=[
  'L.R.L.R. R.L.R.L. L.L.R.R.',
  'L.R.LR.. R.L.RL.. L.R.RL.R',
  'LR..RL.. L.R.LR.L R.L.RL.R'
]
const tempos={drift:[46,42,38],rush:[34,30,26]}
const modes=['drift','rush']
const notes=new Map()
export function chart(mode,seed=0) {
  if(!modes.includes(mode))throw Error('Unknown chart')
  const id=mode+(seed&1)
  if(!notes.has(id)){
    const sequence=[]
    let at=84
    patterns.forEach((bar,section)=>{
      const beat=tempos[mode][section]
      for(const symbol of bar.replaceAll(' ','')){
        if(symbol!=='.') sequence.push(Object.freeze({at,lane:(Number(symbol==='R')^(seed&1)),section}))
        at+=beat/2
      }
    })
    notes.set(id,Object.freeze(sequence))
  }
  return notes.get(id)
}
export const windowTicks=mode=>mode==='drift'?9:6
const initial=(seed,{mode})=>({
  seed,mode,tick:0,next:0,score:0,chain:0,best:0,perfect:0,good:0,miss:0,
  faults:0,feedback:'',stamp:-50,lane:0
})
const song=s=>chart(s.mode,s.seed)
const endAt=s=>song(s).at(-1).at+42
export const finished=s=>s.tick>=endAt(s)
export function strike(state,input={},legacy=false) {
  if(finished(state))return state
  const s={...state,tick:state.tick+1}
  let note=song(s)[s.next]
  if(!note)return s
  const tolerance=windowTicks(s.mode)
  let gap=s.tick-note.at
  function feedback(text,lane){
    s.feedback=text
    s.lane=lane
    s.stamp=s.tick
  }
  if(gap>tolerance){
    s.next++
    s.chain=0
    s.miss++
    feedback('Miss',note.lane)
    // The final phrase has adjacent windows. The first tick after this
    // miss may also be a valid tap for the next note.
    note=song(s)[s.next]
    if(legacy===true||!note||note.at-s.tick>tolerance)return s
    gap=s.tick-note.at
  }
  // The SDK holds the last input between ticks. A tap is a single edge.
  if(input.at!==s.tick||gap>tolerance)return s
  if(input.count!==1||input.lane!==note.lane||gap< -tolerance){
    s.faults++
    s.score=Math.max(0,s.score-35)
    s.chain=0
    feedback(input.count>1?'One pad':gap< -tolerance?'Early':'Other side',input.lane)
    return s
  }
  const exact=Math.abs(gap)<=(s.mode==='drift'?3:2)
  s.next++
  s.chain++
  s.best=Math.max(s.chain,s.best)
  s[exact?'perfect':'good']++
  s.score+=(exact?100:55)+Math.min(10,s.chain-1)*5
  feedback(exact?'Perfect':gap<0?'Early +':'Late +',note.lane)
  return s
}
export const lanternGame={
  id:'lanterns',title:'Lanterns',build:'2',version:1,tickHz:60,ranked:false,
  validSettings:o=>Object.keys(o).length===2&&o.hz===60&&modes.includes(o.mode),
  validInput:i=>Object.keys(i).length===3&&[0,1].includes(i.lane)&&Number.isInteger(i.at)&&
    i.at>0&&i.at<=2000&&Number.isInteger(i.count)&&i.count>=1&&i.count<=8,
  init:initial,step:strike,finished,score:s=>s.score,
  configure(){throw Error('Start a new song to change tempo')}
}

export const lanternGameV1={...lanternGame,build:'1',step:(state,input)=>strike(state,input,true)}
const colors=['#63f5d3','#ffae5b'], ivory='#fff0c9',ink='#131530'
const xOf=lane=>lane?346:134
const tau=Math.PI*2
function disk(c,x,y,r,color) {
  c.fillStyle=color
  c.beginPath()
  c.arc(x,y,r,0,tau)
  c.fill()
}
function poly(c,color,...points){
  c.fillStyle=color
  c.beginPath()
  for(let i=0;i<points.length;i+=2)c.lineTo(points[i],points[i+1])
  c.closePath();c.fill()
}
function rect(c,x,y,w,h,color){c.fillStyle=color;c.fillRect(x,y,w,h)}
function word(c,text,x,y,size,color=ivory,width=460){
  c.fillStyle=color
  c.font='800 '+size+'px ui-rounded,system-ui,sans-serif'
  c.textAlign='center'
  c.textBaseline='middle'
  c.fillText(text,x,y,width)
}
function glow(c,x,y,r,color){
  const g=c.createRadialGradient(x,y,0,x,y,r)
  g.addColorStop(0,color+'8c')
  g.addColorStop(1,color+'00')
  rect(c,x-r,y-r,r*2,r*2,g)
}
function sky(c) {
  const g=c.createLinearGradient(0,0,0,363)
  ;['#10112f','#29276a','#884587','#ef7d74','#ffc27e'].forEach((color,i)=>g.addColorStop(i/4,color))
  rect(c,0,0,480,406,g)
  for(let i=0;i<78;i++){
    const x=(13+i*223)%480,y=(i*73)%211
    disk(c,x,y,i%8===0?1.9:.85,i%3===0?'#ffe599':'#fff8')
  }
  glow(c,240,150,146,'#ff9359')
  disk(c,240,150,53,'#ffe3a3')
  disk(c,225,138,9,'#ffd498')
  disk(c,257,172,15,'#ffda95')
  for(let i=0;i<14;i++) {
    const x=i*117%480,y=140+i*47%92
    rect(c,x-55,y,96,2,'#ffd6b94a')
    rect(c,x-22,y-4,56,4,'#ffd6b94a')
  }
  for(let j=0;j<3;j++) {
    c.beginPath();c.moveTo(0,348)
    for(let x=0;x<=480;x+=8) {
      const h=Math.sin(x/41+j)*21+Math.cos(x/24-j)*9+Math.sin(x/8)*4
      c.lineTo(x,242+j*32+h)
    }
    c.lineTo(480,348);c.fillStyle=['#794180','#44326a','#21264e'][j];c.fill()
  }
  for(let i=0;i<22;i++) {
    const x=i*24-10,h=23+i*17%38
    rect(c,x,350-h,24,h,ink)
    poly(c,ink,x-6,350-h,x+12,339-h,x+30,350-h)
    for(let j=0;j<(h-8)/10;j++)rect(c,x+5,355-h+j*10,4,4,(i+j)%3?'#ffb36a':'#794477')
  }
  for(const x of [29,452]){
    rect(c,x-12,206,24,143,ink)
    rect(c,x-1,149,2,72,ink)
    disk(c,x,158,4,'#ffd58e')
    for(let i=0;i<4;i++){
      const y=206+i*34,r=23+i*6
      poly(c,ink,x-r,y-6,x-r+9,y-3,x,y-24,x+r-9,y-3,x+r,y-6,x+r-4,y+3,x-r+4,y+3)
      for(let k=-1;k<=1;k++)rect(c,x-2+k*7,y+6,4,9,'#ffb667')
    }
  }
  const water=c.createLinearGradient(0,347,0,480)
  water.addColorStop(0,'#713f72');water.addColorStop(.45,'#242653');water.addColorStop(1,'#10172f')
  rect(c,0,347,480,133,water)
  for(let i=0;i<100;i++) {
    const x=i*131%480,y=349+i*43%127
    rect(c,x-14,y,8+i%31,1+i%2,Math.abs(x-240)<56?'#ffa07180':'#887ac64d')
  }
  for(const x of [80,294])rect(c,x,55,106,343,'#130d3542')
  for(const x of [80,186,294,400])rect(c,x,55,1,343,'#ffe2e234')
  for(let x=0;x<480;x+=8)rect(c,x,58+Math.sin(x*Math.PI/480)*15,8,2,ink)
  for(let x=12;x<480;x+=24){
    const y=60+Math.sin(x*Math.PI/480)*15
    poly(c,x%48===12?'#ffc069':'#ed7986',x-7,y,x+7,y,x,y+10)
  }
  for(const x of [134,346]){
    poly(c,ink,x-59,389,x+59,389,x+41,407,x-41,407)
    rect(c,x-53,392,106,4,'#db6652')
    rect(c,x-30,378,60,10,'#461c38')
    for(let i=-2;i<=2;i++)disk(c,x+i*12,383,3.5,'#ffcb6b')
  }
}
function lantern(c,x,y,lane,scale) {
  const color=colors[lane]
  c.save()
  c.translate(x,y)
  c.scale(scale,scale)
  glow(c,0,0,54,color)
  rect(c,-1,19,2,17,color)
  rect(c,-4,30,8,9,color)
  rect(c,-11,-25,22,50,ink)
  c.beginPath();c.ellipse(0,0,22,21,0,0,tau);c.fillStyle=color;c.fill()
  for(const dx of [-13,-8,8,13]){
    c.beginPath();c.moveTo(dx*.7,-18)
    c.quadraticCurveTo(1.7*dx,0,dx*.7,18)
    c.strokeStyle='#52264254';c.lineWidth=1.5;c.stroke()
  }
  disk(c,0,0,12,ivory)
  if(lane)poly(c,ink,0,-10,3,-3,10,0,3,3,0,10,-3,3,-10,0,-3,-3)
  else{disk(c,0,0,9,ink);disk(c,4,-3,8,ivory)}
  for(const j of [-20,20])rect(c,-12,j-1,24,3,'#bd693c')
  c.restore()
}

export function lanternScreen(c,t){
  rect(c,0,0,40,29,'#282052')
  disk(c,20,9,5,'#ffdfa5')
  for(let i=0;i<4;i++){
    const x=i%2?31:9,y=27-((i*7+t)%26)
    rect(c,x-2,y-1,5,5,colors[i%2])
    rect(c,x,y+4,1,2,ivory)
  }
  rect(c,0,26,40,3,'#743758')
}

function paint(c,back,s,title,gentle,offline) {
  c.drawImage(back,0,0,480,480)
  const sequence=song(s)
  const stage=(sequence[s.next]??sequence.at(-1)).section
  const beat=tempos[s.mode][stage]
  const origin=sequence.find(n=>n.section===stage).at
  const pulse=gentle?0:Math.pow(Math.cos((s.tick-origin)*Math.PI/beat),8)
  if(!gentle){
    for(let i=0;i<18;i++) {
      const x=i*97%480,y=339-(s.tick*.36+i*79)%266
      disk(c,x+6*Math.sin(i+s.tick/36),y,1.6,'#ffe79bd9')
    }
    for(let i=0;i<9;i++)rect(c,218+Math.sin(i*.8+s.tick/18)*18,354+i*5,46-i*3,2,'#ffc67caa')
  }
  rect(c,0,0,480,50,'#130e2ae6')
  rect(c,0,47,480*s.tick/endAt(s),3,colors[0])
  word(c,String(s.score).padStart(4,'0')+(offline?' *':''),61,24,27,ivory,105)
  word(c,['Dusk','Lantern tide','First light'][stage],240,23,19,ivory,220)
  word(c,'× '+s.chain,418,23,23,colors[1],96)
  for(const lane of [0,1]){
    const x=xOf(lane),color=colors[lane]
    disk(c,x,125,35,'#12122dbd')
    for(const r of [27,34+3*pulse]){
      c.beginPath();c.arc(x,125,r,0,tau)
      c.strokeStyle=color;c.lineWidth=r===27?4:1.5;c.stroke()
    }
    word(c,lane?'✦':'☾',x,125,27,color)
    for(const d of [-1,1])poly(c,ivory,x+d*40,125,x+d*50,120,x+d*50,130)
  }
  if(title==='Lanterns'){
    lantern(c,134,169,0,.84)
    lantern(c,346,345,1,.98)
    lantern(c,134,350,0,.72)
    lantern(c,346,153,1,.85)
  }
  for(let i=s.next;i<sequence.length;i++){
    const n=sequence[i],delta=n.at-s.tick
    if(delta>66)break
    const y=125+delta*4
    lantern(c,xOf(n.lane),y,n.lane,Math.min(1,(67-delta)/11))
  }
  const age=s.tick-s.stamp
  if(age<23) {
    const hit=s.feedback==='Perfect'||s.feedback.endsWith('+')
    const x=xOf(s.lane)
    if(hit&&!gentle)for(let i=0;i<9;i++) {
      const r=16+age*2
      disk(c,x+Math.sin(i*tau/9)*r,125+Math.cos(i*tau/9)*r,3-age/9,colors[s.lane])
    }
    rect(c,176,204,128,34,'#13152fea')
    word(c,s.feedback,240,221,20,hit?colors[s.lane]:'#ffacb6',119)
  }
  word(c,'☾  F',134,445,26,colors[0])
  word(c,'J  ✦',346,445,26,colors[1])
  word(c,s.next+' / '+sequence.length,240,445,16)
  if(title){
    c.save()
    if(!finished(s)&&title!=='Lanterns')c.translate(0,157)
    rect(c,43,196,394,121,'#110f2cef')
    rect(c,43,196,394,2,colors[1])
    rect(c,43,315,394,2,colors[0])
    word(c,title,240,237,34,ivory,372)
    word(c,finished(s)?s.perfect+' perfect  ·  '+s.good+' close  ·  '+s.miss+' missed':
      title==='Paused'?'Tap a side, then step or resume':title==='Replay'?'Scrub, step or resume':'Send the lights into the sky',240,282,19,colors[0],365)
    c.restore()
  }
}

function bells(api) {
  const music=api.local('sound-light',{})?.music
  const gain=Number.isFinite(music)?Math.min(1,Math.max(0,music)):.76
  let audio
  return {
    unlock(){
      if(!globalThis.AudioContext||api.local('muted',false)||!gain)return
      try{
        audio??=new AudioContext()
        if(audio.state==='suspended')audio.resume().catch(()=>{})
      }catch{ /* Visual pulses also mark every beat. */ }
    },
    play(hz,length,level) {
      if(audio?.state!=='running')return
      const start=audio.currentTime,o=audio.createOscillator(),g=audio.createGain()
      o.frequency.value=hz
      g.gain.setValueAtTime(.0001,start)
      g.gain.exponentialRampToValueAtTime(level*gain,start+.007)
      g.gain.exponentialRampToValueAtTime(.0001,start+length)
      o.connect(g);g.connect(audio.destination)
      o.start();o.stop(start+length+.01)
    },
    close(){audio?.close().catch(()=>{})}
  }
}
const melody=[392,440,523.25,587.33,659.25,783.99,659.25,587.33,523.25,440,392,329.63]
export function lanterns(api,mirror=false) {
  const root=document.createElement('div')
  root.className='lantern-game'
  api.panel(mirror?'Lanterns · Mirror':'Lanterns').append(root)
  root.innerHTML=`<style>
  .lantern-game{max-width:580px;margin:auto;text-align:center;color:#fff0c9;--jade:#63f5d3;--amber:#ffae5b}
  .lantern-game canvas{display:block;width:min(100%,60dvh);height:auto;aspect-ratio:1;margin:auto;border-radius:16px;touch-action:none;user-select:none;-webkit-touch-callout:none}
  .lantern-game button{margin:0;min-height:44px;padding:8px 13px;font-size:15px;touch-action:manipulation;user-select:none;-webkit-touch-callout:none}
  .lantern-game .pair,.lantern-game .bar{display:flex;justify-content:center;gap:9px;margin:10px auto;flex-wrap:wrap}
  .lantern-game .pair{width:min(100%,60dvh)}
  .lantern-game .pair button{flex:1;color:#16132c;background:var(--jade);min-height:56px;font-size:18px;touch-action:none}
  .lantern-game .pair button:last-child{background:var(--amber)}
  .lantern-game [data-start]{background:var(--jade);color:#16132c}
  .lantern-game [data-start="rush"]{background:var(--amber)}
  .lantern-game output{font-size:14px;display:block;padding:4px 0;color:#fff0c9}
  .lantern-game input{width:100%;accent-color:var(--jade)}
  @media(orientation:landscape) and (max-height:550px){
    .lantern-game{max-width:none;display:grid;grid-template-columns:min(56vw,66dvh) auto;gap:12px;align-items:center}
    .lantern-game canvas,.lantern-game .pair{width:100%}
    .lantern-game button{font-size:14px;padding:6px 9px}
  }
  </style>
  <canvas width="960" height="960" tabindex="0" aria-label="Lanterns rise to the rings. Press F for the left moon, J for the right star."></canvas>
  <div>
  <output role="status"></output>
  <div class="pair" hidden><button data-lane="0" aria-keyshortcuts="F ArrowLeft">☾ Moon</button><button data-lane="1" aria-keyshortcuts="J ArrowRight">✦ Star</button></div>
  <div class="bar">
    <button data-start="drift">Play Drift</button><button data-start="rush">Play Rush</button>
    <button data-pause>Pause</button><button data-step>Next tick</button><button data-retry>Retry</button>
    <button data-watch>Replay</button><button data-board>Records</button><button data-clear>Clear replay</button>
  </div>
  <input hidden type="range" min="0" aria-label="Recording position">
  <small>F / J or arrows · Space to pause · Personal scores</small>
  </div>`
  const q=s=>root.querySelector(s)
  const canvas=q('canvas'),c=canvas.getContext('2d')
  c.scale(2,2)
  const back=document.createElement('canvas')
  back.width=960;back.height=960
  const b=back.getContext('2d')
  b.scale(2,2)
  sky(b)
  const info=q('output'),pad=q('.pair'),pause=q('[data-pause]'),step=q('[data-step]')
  const retry=q('[data-retry]'),watch=q('[data-watch]'),list=q('[data-board]'),slider=q('input')
  const starters=root.querySelectorAll('[data-start]'),clear=q('[data-clear]')
  const audio=bells(api),gentle=api.local('sound-light',{})?.gentle||matchMedia('(prefers-reduced-motion: reduce)').matches
  const slot='lanterns.latest'
  let saved=api.local(slot,null),run,viewer,off=false,state=initial(0,{mode:'drift'})
  let frame,rafRunning=false,last=0,accumulator=0,pending=0,noteText='',closed=false,replayOffline=false
  const online=()=>api.online()
  api.player.game='lanterns'
  api.pose?.()
  const playing=()=>run?.mode==='playing'
  const held=()=>run?.mode==='paused'
  function show(){
    let title=''
    if(viewer){
      title=viewer.playing?'':'Replay'
      if(finished(state))title=state.score+' points'
    } else if(held())title='Paused'
    else if(!run)title='Lanterns'
    else if(finished(state))title=(state.perfect===song(state).length&&!state.faults?'Flawless · ':'')+state.score+' pts'
    paint(c,back,state,title,gentle,viewer?replayOffline:off)
  }
  function ui(){
    const active=playing()||held(),replaying=!!viewer
    for(const start of starters)start.hidden=active||replaying
    pad.hidden=!active
    pause.hidden=!active&&!viewer
    pause.textContent=(viewer?viewer.playing:playing())?'Pause':'Resume'
    step.hidden=!held()&&(!viewer||viewer.playing)
    step.textContent=viewer?'Next event':'Next tick'
    retry.hidden=!held()&&run?.mode!=='ended'||replaying
    watch.hidden=active||(!saved&&!replaying)
    watch.textContent=replaying?'Exit replay':'Replay'
    list.hidden=active||replaying
    clear.hidden=active||replaying||!saved
    slider.hidden=!viewer
    const prompt=viewer?'Watching · '+viewer.frame.type+(replayOffline?' · Offline *':''):active?
      (held()?'Paused · Queue a tap or step once':'Tap the matching side inside the ring')+(off?' · Offline *':''):
      noteText||'Tap the matching side as a lantern reaches its ring.'
    if(info.textContent!==prompt)info.textContent=prompt
    show()
  }
  function stopViewer(){
    viewer?.close();viewer=null
    state=run?.state??initial(0,{mode:'drift'})
    ui()
  }
  function finish(){
    run.end()
    saved=run.export()
    const result=record(api,lanternGame,saved)
    noteText='Best streak '+state.best+(off?' · Offline *':'')+(result.ok&&result.retained?' · Personal record saved':'')
    try {
      api.save(slot,saved)
      if(api.local(slot,null)?.head?.id!==run.id)throw Error('No space')
    } catch {noteText+=' · Replay in memory only'}
    ui()
  }
  function start(mode,restart=false){
    audio.unlock()
    clear.textContent='Clear replay'
    const seed=restart?state.seed:Number(mirror)
    if(restart&&held()&&run.frame.round<1)run.restart(seed)
    else{
      if(held())run.end()
      off=false
      run=createRun(lanternGame,{seed,settings:{mode,hz:60},online,onFrame:f=>{
        off||=f.offline
      }})
    }
    state=run.state
    last=performance.now()
    accumulator=pending=0
    noteText=''
    canvas.focus({preventScroll:true})
    ui()
    wake()
  }
  function hold(){
    if(viewer){viewer.pause();ui();return}
    if(playing()){run.pause();ui()}
  }
  function toggle(){
    if(viewer){
      if(viewer.playing)viewer.pause()
      else{if(+slider.value===viewer.length-1)viewer.seek(0);viewer.play()}
    } else if(held()){
      audio.unlock();run.resume()
      last=performance.now();accumulator=0
      ui()
      wake()
      return
    } else return hold()
    ui()
  }
  function tick(manual=false){
    const s=manual?run.nextTick():run.tick()
    pending=0
    if(s.next>state.next&&s.miss===state.miss){
      audio.play(melody[state.next%melody.length],.42,.13)
      if(s.perfect>state.perfect)audio.play(melody[state.next%melody.length]*2,.12,.04)
    } else if(s.faults>state.faults||s.miss>state.miss)audio.play(110,.15,.06)
    let beat=84
    for(const period of tempos[s.mode]){
      if(s.tick<beat+period*12){
        if((s.tick-beat)%period===0)audio.play(146.83,.19,.08)
        break
      }
      beat+=period*12
    }
    state=s
    if(finished(s))finish()
  }
  function wake() {
    if(closed||rafRunning)return
    rafRunning=true
    frame=requestAnimationFrame(draw)
  }
  function draw(t) {
    rafRunning=false
    if(closed)return
    if(playing()){
      const dt=t-last
      last=t
      if(dt>250)hold()
      else{
        accumulator+=Math.max(0,dt)
        while(accumulator>=1000/60&&playing()){
          accumulator-=1000/60
          tick()
        }
        if(off&&!info.textContent.includes('*'))ui()
        else show()
      }
      if(playing())wake()
    }
  }
  function tap(lane) {
    if((!playing()&&!held())||pending>=8)return
    run.input({at:state.tick+1,lane,count:++pending})
  }
  function pointer(e,lane){
    if(e.button!==0||(!playing()&&!held()))return
    e.preventDefault()
    tap(lane)
  }
  for(const button of pad.children){
    const lane=+button.dataset.lane
    button.onpointerdown=e=>pointer(e,lane)
    button.onclick=e=>{if(e.detail===0)tap(lane)}
    button.oncontextmenu=e=>e.preventDefault()
  }
  canvas.oncontextmenu=e=>e.preventDefault()
  canvas.onpointerdown=e=>{const r=canvas.getBoundingClientRect();pointer(e,Number(e.clientX>=r.left+r.width/2))}
  function keys(e){
    if(e.ctrlKey||e.altKey||e.metaKey||e.isComposing||e.target===slider)return
    const lane={KeyF:0,ArrowLeft:0,KeyJ:1,ArrowRight:1}[e.code]
    if((lane==null&&e.code!=='Space')||(!viewer&&!playing()&&!held()))return
    if(e.code==='Space'&&e.target.tagName==='BUTTON')return
    e.preventDefault()
    if(e.repeat)return
    if(lane!=null)tap(lane)
    else toggle()
  }
  for(const startButton of starters)startButton.onclick=()=>start(startButton.dataset.start)
  pause.onclick=toggle
  step.onclick=()=>{
    if(viewer)viewer.next()
    else if(held())tick(true)
    ui()
  }
  retry.onclick=()=>start(state.mode,true)
  list.onclick=()=>boards(api,lanternGame,saved)
  clear.onclick=()=>{
    if(clear.textContent==='Clear replay'){clear.textContent='Confirm clear';return}
    api.save(slot,null)
    saved=api.local(slot,null)
    noteText=saved?'Could not clear replay':'Replay cleared · Personal scores unchanged'
    clear.textContent='Clear replay'
    ui()
  }
  watch.onclick=()=>{
    if(viewer)return stopViewer()
    clear.textContent='Clear replay'
    try{
      viewer=replay(saved.head.build==='1'?lanternGameV1:lanternGame,saved)
      replayOffline=saved.frames.some(f=>f.offline)
      slider.max=String(viewer.length-1)
      viewer.watch(f=>{
        state=f.state
        slider.value=String(f.seq)
        if(f.mode==='ended')viewer.pause()
        ui()
      })
      viewer.play()
      ui()
    }catch{
      saved=null
      noteText='Replay failed verification'
      stopViewer()
    }
  }
  slider.oninput=()=>viewer?.seek(+slider.value)
  function hide(){if(document.hidden)hold()}
  window.addEventListener('keydown',keys)
  window.addEventListener('blur',hold)
  document.addEventListener('visibilitychange',hide)
  api.onClose(()=>{
    closed=true
    rafRunning=false
    if(playing()||held())run.end()
    viewer?.close()
    cancelAnimationFrame(frame)
    window.removeEventListener('keydown',keys)
    window.removeEventListener('blur',hold)
    document.removeEventListener('visibilitychange',hide)
    api.player.game=''
    api.pose?.()
    audio.close()
  })
  ui()
}
