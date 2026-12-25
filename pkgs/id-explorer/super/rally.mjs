// Rally • fixed-step simulation shared by the cabinet, run inspector and tests.
import * as sdk from './sdk.mjs'
import {boards,personal,record as savePersonal} from './boards.mjs'
import {createVirtualStick} from '../player/virtual-stick.mjs'
const clamp=(x,a,b)=>Math.max(a,Math.min(x,b))
import {line,arc,duration,speed,advance,serve,over,half,hoop,snapshot,idle,streamTurn} from './scores.mjs'
export {advance,serve,over,half,hoop,snapshot,idle}

export function replayRally(seed,sequence,until) {
  let s=serve(seed), input={}, i=0
  while (s.tick<until && !over(s)) {
    while (sequence[i]?.tick===s.tick) {
      const e=sequence[i++]
      input=e.control==='pointer' ? {target:e.power} : {direction:e.angle}
    }
    s=advance(s,input)
  }
  return s
}

export const rallyGame={
  id:'rally',build:'1',version:1,ranked:false,init:serve,step:advance,finished:over,score:s=>s.score,
  validInput:i=>Object.keys(i).length===1 && ([-1,0,1].includes(i.direction) ||
    (Number.isInteger(i.target)&&i.target>=0&&i.target<=480))
}

export function decode(text) {
  if (typeof text!=='string'||text.length>200) return null
  let row
  try { row=JSON.parse(text) } catch { return null }
  if (!Array.isArray(row)||row.length!==12||row[0]!==1||!row.every(Number.isSafeInteger)) return null
  const [,seed,tick,x,y,pad,score,lives,returns,chain,spark,paused]=row
  if (Math.min(seed,tick,x,y,pad,score,lives,returns,chain,paused)<0 ||
    tick>duration || x>480 || y>360 || pad>480 || lives>3 || paused>1 ||
    score>9999 || returns>100 || chain>returns || spark>tick) return null
  return {seed,tick,x,y,pad,score,lives,returns,chain,spark,paused:!!paused}
}

function draw(c,s,mode,reduced) {
  const neon='#70f8d9', apricot='#ffad65', pink='#ff6891'
  const box=(x,y,w,h,r,color)=>{
    c.beginPath()
    c.roundRect(x,y,w,h,r)
    c.fillStyle=color
    c.fill()
  }
  const ring=(x,y,r,color,stroke=0)=>{
    c.beginPath()
    c.arc(x,y,r,0,2*Math.PI)
    if (stroke) { c.lineWidth=stroke;c.strokeStyle=color;c.stroke() }
    else { c.fillStyle=color;c.fill() }
  }
  const text=(str,x,y,size,color,align='center')=>{
    c.fillStyle=color
    c.textAlign=align
    c.font='bold '+size+'px ui-monospace,monospace'
    c.fillText(str,x,y)
  }
  const bg=c.createLinearGradient(0,0,0,360)
  bg.addColorStop(0,'#151733')
  bg.addColorStop(.49,'#562d68')
  bg.addColorStop(.51,'#291e46')
  bg.addColorStop(1,'#10162f')
  box(0,0,480,360,0,bg)
  for (let i=0;i<54;i++) ring(22+i*71%441,55+i*59%116,i%3===0 ? 1.3 : .7,'#ffe2bc83')
  const sun=c.createLinearGradient(0,59,0,175)
  sun.addColorStop(0,'#ffcc83')
  sun.addColorStop(1,'#de5078')
  ring(240,132,61,sun)
  for (let y=132;y<185;y+=8) box(175,y,130,(y-127)/14,0,'#522c65')
  for (let j=0;j<2;j++) {
    c.beginPath()
    c.moveTo(0,182)
    for (let i=0;i<=24;i++) {
      const x=i*20, y=182-(.18+Math.abs(x-240)/350)*(22+((i+3*j)*43%83))*(1-j*.37)
      c.lineTo(x,y)
    }
    c.lineTo(480,182)
    c.fillStyle=j ? '#222449' : '#403163'
    c.fill()
  }
  c.beginPath()
  for (let dx=-220;dx<=220;dx+=22) { c.moveTo(240+dx,182); c.lineTo(240+dx*3.2,360) }
  for (let i=0;i<10;i++) { const y=182+i*i*2.18; c.moveTo(20,y);c.lineTo(460,y) }
  c.lineWidth=1
  c.strokeStyle='#75589f60'
  c.stroke()
  box(12,42,456,310,16,'#18152f35')
  for (let x of [14,461]) box(x,46,5,299,2,'#b88cf9')
  box(16,43,448,5,2,'#b88cf9')
  const gx=hoop(s), burst=s.tick-s.spark
  if (!reduced && burst>=0 && burst<24) ring(gx,arc,36+burst,neon,3-burst*.12)
  box(gx-37,arc-10,74,20,10,'#0e203c')
  box(gx-34,arc-7,68,14,7,'#228c92')
  box(gx-29,arc-4,58,8,4,neon)
  text('+4',gx,arc-16,14,'#fff6cf')
  box(s.pad-half(s),line+7,2*half(s),13,6,'#1a6875')
  box(s.pad-half(s),line+5,2*half(s),9,5,neon)
  for (const x of [-1,1]) box(s.pad+x*(half(s)-7)-3,line+5,6,9,2,'#fff4d4')
  if (!reduced) ring(s.x,s.y,16,'#ffac624b')
  ring(s.x,s.y,9,apricot)
  ring(s.x,s.y,6,'#fff4d5')
  text('●'.repeat(s.lives)+'○'.repeat(3-s.lives),20,28,19,pink,'left')
  text(String(s.score).padStart(4,'0'),240,30,26,'#fff4d5')
  text(Math.ceil((duration-s.tick)/60)+'s',458,29,20,neon,'right')
  if (s.chain>1) text('×'+Math.min(s.chain,5),240,345,15,apricot)
  if (mode) {
    box(75,169,330,55,12,'#12162bec')
    text(mode,240,203,19,'#fff4d5')
  }
}

export function drawRallyReplay(canvas,events) {
  for (let i=events.length-1;i>=0;i--) {
    const e=events[i]
    if (e.game!=='rally' || typeof e.button!=='string') continue
    const s=decode('['+e.button.replaceAll(':',',')+']')
    if (!s) continue
    canvas.width=960
    canvas.height=720
    const c=canvas.getContext('2d')
    c.scale(2,2)
    draw(c,s,over(s) ? 'Final · '+s.score : s.paused ? 'Paused' : '',true)
    return true
  }
  return false
}

export const claim=(room,id,now)=>{
  if (!id || room.turn && room.until>now) return null
  return {...(room.round===6 ? idle() : room),turn:id,until:now+38000}
}
export const release=(room,id,now,score)=>{
  if (!id || id!==room.turn || now>=room.until) return null
  return {...room,turn:'',until:0,[room.side]:room[room.side]+score,
    side:room.side==='a' ? 'b' : 'a',round:room.round+1}
}
// A rapid Pass or Close can occur while the initial claim is still in flight.
// Release only the exact original lease after its acknowledgement, even if the
// panel was dismissed. Losing connectivity or ownership cancels the release.
export function passTurn(api,lease,score,now=Date.now,delay=setTimeout) {
  const id=api.player.id
  let done=false,unsub=null,timer=null,watching=false
  const cleanup=()=>{
    done=true
    if(delay===setTimeout&&timer!==null){clearTimeout(timer);timer=null}
    if(typeof unsub==='function'){const off=unsub;unsub=null;try{off()}catch{}}
  }
  function attempt() {
    if(done)return
    if(!api.online()||api.player.id!==id){cleanup();return}
    const current=api.read('rally',idle())
    if(current.until!==lease.until||current.turn!==id||current.round!==lease.round){cleanup();return}
    const at=now()
    if(at>=lease.until){cleanup();return}
    const next=release(current,id,at,score)
    if(!next){cleanup();return}
    if(api.writable&&!api.writable('rally')){
      if(!watching&&typeof api.watch==='function'){
        watching=true
        // Always unsubscribe explicitly so calling passTurn inside onClose cannot leak.
        const off=api.watch('rally',()=>{if(!done)attempt()})
        if(done){if(typeof off==='function'){try{off()}catch{}}}
        else unsub=typeof off==='function'?off:null
      }
      if(done)return
      if(timer===null)timer=delay(()=>{timer=null;attempt()},10)
      return
    }
    cleanup()
    api.write('rally',next)
  }
  attempt()
}
function interpolate(prev,current,k) {
  if (!prev || current.tick<=prev.tick || prev.seed!==current.seed || current.lives!==prev.lives) return current
  const p={...current}
  for (const field of ['x','y','pad','tick']) p[field]=prev[field]+(current[field]-prev[field])*k
  return p
}

export function courtExplanation({team,signed,shared,paused,offline}){
  if(!team)return 'Practice turns do not enter the public list.'
  if(!signed)return 'Guest turn. Sign in to sync runs and enter the public list.'
  if(!shared)return 'Sharing was off for this turn.'
  if(paused)return 'Paused and single-step turns do not qualify.'
  if(offline)return 'Disconnected turns do not qualify.'
  return 'Only your best eligible turn can appear. The server checks timing and completion.'
}

export function rally(api,watch=false,deal) {
  const panel=api.panel(deal?'Rally · Practice serve '+deal:'Rally')
  const root=document.createElement('div')
  root.className='rally'
  root.innerHTML=`
  <div class="r-status"><strong></strong><output aria-live="polite"></output></div>
  <canvas width="960" height="720" tabindex="0" aria-label="Rally court. Drag or use left and right arrows. Space pauses and resumes."></canvas>
  <div class="r-pad" hidden>
    <button type="button" data-steer-left aria-label="Move paddle left">◀</button>
    <div class="r-stick-slot" data-steer-stick></div>
    <button type="button" data-steer-right aria-label="Move paddle right">▶</button>
  </div>
  <div class="r-tools"><button data-play>Take turn</button><button data-practice>Practice</button>
    <button data-pause>Pause</button><button data-tick>Next tick</button><button data-end>Pass</button>
    <button data-replay>Replay</button><input type="range" min="0" value="0" aria-label="Replay position" hidden></div>
  <p data-result role="status" hidden></p>
  <section class="r-overview" aria-label="Your Rally scores">
    <div class="r-record"><p data-own></p><button data-personal>My scores</button></div>
    <label class="r-entry" hidden><input type="checkbox" data-share>
      <span>Enter the public top ten <small>Share your name and ID suffix for this turn.</small></span></label>
  </section>
  <div class="r-guide">
    <p>Drag the paddle or use ← →. Each return earns 1–5 points. Hit the mint hoop for +4.</p>
    <p>Jade and Rose are teams. You can play for either as they alternate over six turns. A turn lasts 24 seconds or three misses.</p>
  </div>
  <details><summary>Recordings</summary>
  <button data-clear>Clear cached replay</button>
  <div data-cloud hidden><label><input type="checkbox"> Auto-sync replays to Cloudflare</label>
  <p>Includes controls, settings and game states. Eligible turns are ranked on Cloudflare automatically.</p>
  <button data-restore>Restore latest</button> <button data-delete>Delete latest backup</button></div>
  <small aria-live="polite">Full replay synced automatically to Cloudflare (cached locally for instant playback).</small></details>
  <details data-ranks><summary>Public top ten</summary>
  <p data-eligibility></p>
  <button data-withdraw hidden>Remove my public score</button>
  <small data-withdraw-note aria-live="polite"></small>
  <ol></ol></details>`
  panel.appendChild(root)
  const get=q=>root.querySelector(q)
  const canvas=get('canvas'),c=canvas.getContext('2d')
  c.scale(2,2)
  const steerPad=get('.r-pad'),steerLeft=get('[data-steer-left]'),steerRight=get('[data-steer-right]'),steerSlot=get('[data-steer-stick]')
  const status=get('output'),score=get('strong'),play=get('[data-play]'),practice=get('[data-practice]')
  const pause=get('[data-pause]'),tick=get('[data-tick]'),end=get('[data-end]')
  const review=get('[data-replay]'),seek=get('input[type=range]')
  const details=get('details'),consent=get('[data-cloud] input'),clear=get('[data-clear]')
  const message=get('details small'),restore=get('[data-restore]'),remove=get('[data-delete]')
  const reduced=matchMedia('(prefers-reduced-motion: reduce)').matches
  const p=api.player
  const ranks=get('[data-ranks]'),share=get('[data-share]'),leaders=get('ol')
  const withdraw=get('[data-withdraw]'),note=get('[data-withdraw-note]')
  withdraw.onclick=()=>{
    share.checked=false
    note.textContent=api.withdrawScore?.()?'Removal requested. Prior activity stays in the room log.':'Connect to remove your score.'
  }
  const own=get('[data-own]'),eligibility=get('[data-eligibility]'),resultLine=get('[data-result]')
  const overview=get('.r-overview'),guide=get('.r-guide')
  let savedTurn=null
  function showPersonal(){
    if(watch||!api.local)return
    const turns=(api.results?.rows()??personal(api).flat()).filter(row=>row.game==='rally')
    const latest=turns.reduce((a,b)=>!a||b.started>a.started?b:a,null)
    const best=turns.reduce((score,row)=>Math.max(score,row.score),0)
    own.textContent=latest?turns.length+(turns.length===1?' play':' plays')+' · Last '+latest.score+' · Best '+best+' pts':'Complete a turn to set your best'
  }
  function showReceipt(){
    if(!savedTurn)return
    const {label,id}=savedTurn
    const receipt=api.results?.receipt?.('rally',id)
    const status=receipt==='private'?'Synced to Cloudflare':
      receipt==='pending'?'Queued offline · syncing to Cloudflare':'Cached locally'
    resultLine.textContent=label+' · '+status
  }
  showPersonal()
  if(api.results?.watch)api.onClose(api.results.watch(showReceipt))
  let controls=null,shownRows=null,wasOnline,playedTeam='',signedAtStart=false,sharedAtStart=false,lastExplanation=''

  function updateRanks(online) {
    const signed=online&&/^u-[a-f0-9]{32}$/.test(p.id)
    eligibility.hidden=watch
    eligibility.textContent=lastExplanation||(!online?'Reconnect to play a public turn.':signed?
      'Best completed online turn per player. Pausing or stepping makes a turn unranked.':'A connected player ID is required for public scores.')
    share.parentElement.hidden=watch||!signed||playing()||!!viewer
    if(!signed)share.checked=false
    share.disabled=playing()
    withdraw.hidden=watch||!signed||playing()
    const rows=api.rallyScores?.()??[]
    if(rows===shownRows&&wasOnline===online)return
    shownRows=rows
    wasOnline=online
    leaders.replaceChildren()
    if(!rows.length)leaders.textContent=online?'No public turns yet':'Connect to see the court list'
    for(const row of rows){
      const item=document.createElement('li')
      const mine=signed&&row.tag===p.id.slice(-6)&&row.name===p.name
      if(mine)item.className='r-mine'
      item.textContent=(mine?'You · ':'')+row.name+' — '+row.points+' pts'
      leaders.append(item)
    }
  }
  // The host already prefixes this key with the Launchpad owner. Socket IDs
  // change at handshake and must not determine access to a local recording.
  const slot='rally.latest'
  let run=null, viewer=null, record=watch ? null : api.local?.(slot,null)
  let archive,closed=false,busy=false
  const preference=()=> 'rally.backup.'+archive.owner
  async function transfer(task) {
    if (busy || !archive) return
    busy=true
    restore.disabled=remove.disabled=true
    message.textContent='Checking private storage…'
    try {message.textContent=await task()}
    catch(error){message.textContent=error.message||'Backup unavailable'}
    finally {busy=restore.disabled=remove.disabled=false}
  }
  if (!api.place && !watch && sdk.replayArchive) sdk.replayArchive().then(a=>{
    if (closed||!a) return
    const scope=typeof api.owner==='function' ? api.owner() : api.owner
    if (!scope || scope!==a.owner) {
      message.textContent='Reload Super to use the signed-in account for backups.'
      return
    }
    archive=a
    consent.checked=api.local(preference(),true)!==false
    get('[data-cloud]').hidden=false
  }).catch(()=>{message.textContent='Cloud sync unavailable right now · queued locally to sync when online.'})
  consent.onchange=()=>api.save(preference(),consent.checked)
  get('[data-personal]').onclick=()=>boards(api,rallyGame,record)
  clear.onclick=()=>{
    record=null
    api.save(slot,null)
    message.textContent='Cached replay cleared'
    update()
  }
  restore.onclick=()=>transfer(async()=>{
    const restored=await archive.latest(rallyGame)
    if (!restored) return 'No backup available'
    if (closed||playing()||viewer) return 'Finish playing before restoring'
    record=restored
    api.save(slot,record)
    update()
    return 'Latest verified replay restored'
  })
  remove.onclick=()=>transfer(async()=>{
    if (!confirm('Delete the latest private Rally backup?')) return 'Backup kept'
    return await archive.removeLatest(rallyGame) ? 'Latest backup deleted' : 'No backup available'
  })
  p.game='rally'
  p.view=''
  api.pose?.()
  let room=api.read('rally',idle()),s=serve(),mode='idle',paused=false,dirty=true
  let last=performance.now(),elapsed=0,job,raf=false,offline=!api.online(),input={},priorInput=''
  let prev,remote,remoteAt=0,remoteId='',shown='',previousFrame='',summary=''
  const playing=()=>mode==='shared'||mode==='practice'
  const active=()=>!!room.turn && room.until>Date.now()
  const write=(action,extra={})=>{
    api.log('rally',{game:'rally',kind:'rally',version:'1',mode,action,tick:s.tick,seed:s.seed,
      score:s.score,paused,button:snapshot(s,paused).slice(1,-1).replaceAll(',',':'),...extra})
  }
  function update() {
    dirty=false
    const connected=api.online(), player=api.people().find(q=>q.id===room.turn)
    overview.hidden=watch||playing()||!!viewer
    guide.hidden=playing()||!!viewer
    resultLine.hidden=!resultLine.textContent||playing()||!!viewer
    ranks.hidden=playing()||!!viewer
    if (steerPad) steerPad.hidden=watch||!playing()||!!viewer
    if(!ranks.hidden)updateRanks(connected)
    const team=room.side==='a' ? 'Jade' : 'Rose'
    score.textContent='Teams · Jade '+room.a+' · Rose '+room.b
    const seconds=Math.max(0,Math.ceil((room.until-Date.now())/1000))
    const turn='Turn '+(room.round+1)+'/6'
    let text
    if (playing()) text=mode==='practice' ? 'Practice'+(offline ? ' *' : '') :
      team+' · '+turn+(paused?' · '+seconds+'s to pass':'')
    else if (!connected) text=summary||'Offline *'
    else if (active()) text=(api.contacts?.label(player) || player?.name || team)+' · '+seconds+'s'
    else if (room.round===6) text=room.a===room.b ? 'Draw' : (room.a>room.b ? 'Jade' : 'Rose')+' wins'
    else text=watch ? 'Waiting for players' : turn+' · Team '+team
    if (!viewer && status.textContent!==text) status.textContent=text
    play.hidden=watch||playing()||!!viewer
    play.disabled=!connected||active()
    play.textContent=room.round===6 ? 'New match' : 'Play '+team
    practice.hidden=watch||mode==='shared'||!!viewer
    practice.textContent=mode==='practice' ? 'Restart' : 'Practice'
    tick.hidden=!playing()||!paused
    pause.hidden=end.hidden=!playing()
    pause.textContent=paused ? 'Resume' : 'Pause'
    end.textContent=mode==='shared' ? 'Pass' : 'Finish'
    review.hidden=watch||playing()||!record
    details.hidden=watch||playing()||!!viewer
    clear.disabled=!record
    review.textContent=viewer ? 'Exit replay' : 'Replay'
    seek.hidden=!viewer
    if (viewer) {
      pause.hidden=tick.hidden=true
      end.hidden=false
      end.textContent=viewer.playing ? 'Pause replay' : +seek.value===viewer.length-1 ? 'Replay again' : 'Play replay'
      status.textContent='Replay · '+(viewer.frame.offline ? '* ' : '')+viewer.frame.type
    }
  }
  function finish(reason) {
    if (!playing()) return
    if (!api.online()) offline=true
    if (mode==='shared') {
      controls?.flush()
      passTurn(api,room,s.score)
    }
    controls=null
    write(reason)
    write('end')
    run.end()
    record=run.export()
    const personalResult=savePersonal(api,rallyGame,record)
    try {
      api.save?.(slot,record)
      const local=api.local?.(slot,null)
      if(local?.head?.id!==record.head.id)throw Error()
      message.textContent='Latest replay cached locally · syncing to Cloudflare.'
    } catch {
      message.textContent='Replay available until you leave. Check device storage.'
      api.say(message.textContent)
    }
    if (archive && consent.checked && api.local(preference(),true)!==false) {
      const completed=record
      if (busy) message.textContent='Sync busy · queued locally.'
      else transfer(async()=>{
        await archive.save(rallyGame,completed)
        return 'Synced to Cloudflare'
      })
    }
    summary='Score '+s.score+(offline ? ' *' : '')
    if(over(s)){
      const text=(playedTeam?'Your '+playedTeam+' turn':'Your practice turn')+' · '+s.score+' pts'
      savedTurn=personalResult.ok ? {label:text,id:record.head.id} : null
      if(savedTurn){
        showReceipt()
        showPersonal()
      }else resultLine.textContent=text+' · '+personalResult.reason
      if(sharedAtStart)ranks.open=true
      lastExplanation=courtExplanation({team:playedTeam,signed:signedAtStart,shared:sharedAtStart,
        paused:record.frames.some(f=>f.type==='pause'),offline})
    }else{
      savedTurn=null
      resultLine.textContent='Turn ended early. Finish 24 seconds or lose three balls to record a score.'
    }
    mode='done'
    paused=false
    stopPointer()
    clearSteer()
    keys.clear()
    input={}
    p.view=''
    dirty=true
    update()
  }
  function start(shared) {
    if (watch || mode==='shared') return
    const restarting=playing() && !shared && run.frame.round<1
    if (playing() && !restarting) finish('restart')
    if (shared) {
      const next=claim(room,p.id,Date.now())
      if (!api.online()||!next||api.write('rally',next)===false) return
      room=next
    }
    resultLine.hidden=true
    playedTeam=shared?(room.side==='a'?'Jade':'Rose'):''
    signedAtStart=/^u-[a-f0-9]{32}$/.test(p.id)
    lastExplanation=''
    sharedAtStart=shared&&signedAtStart&&share.checked
    share.checked=false
    controls=shared ? streamTurn(api,room,sharedAtStart) : null
    mode=shared ? 'shared' : 'practice'
    offline=!api.online()||(restarting&&offline)
    paused=false
    summary=''
    const seed=shared ? 17+Math.floor(room.round/2) : (deal??Math.floor(Math.random()*1000))
    if (restarting) {
      write('restart')
      run.restart(seed)
    } else {
      run=sdk.createRun(rallyGame,{seed,settings:{hz:60,duration,mode:!shared&&deal?'deal-'+deal:mode},online:api.online})
    }
    s=run.state
    stopPointer()
    keys.clear()
    clearSteer()
    input={}
    priorInput=''
    prev=remote=null
    previousFrame=''
    last=performance.now()
    elapsed=0
    write('start',{speed,ms:duration*1000/60})
    write('settings',{speed,reducedMotion:reduced})
    canvas.focus({preventScroll:true})
    update()
    wake()
  }
  function setPaused(next) {
    if (!playing()||next===paused) return
    paused=next
    if (paused) {
      stopPointer()
      clearSteer()
      keys.clear()
      input={}
    }
    controls?.pause(paused)
    if (paused) run.pause()
    else run.resume()
    elapsed=0
    write(paused ? 'pause' : 'resume')
    update()
  }
  function step(manual=false) {
    if (!playing()) return
    const signature=input.target==null ? 'k'+(input.direction||0) : 'p'+input.target
    if (signature!==priorInput) {
      write('input',input.target==null ? {control:'keys',angle:input.direction||0} : {control:'pointer',power:input.target})
      run.input(input.target==null ? {direction:input.direction||0} : {target:input.target})
      priorInput=signature
    }
    const prev=s
    s=manual ? run.nextTick() : run.tick()
    controls?.frame(input)
    if (manual || s.tick%15===0 || prev.score!==s.score || prev.lives!==s.lives)
      write(manual ? 'tick' : 'frame')
    if (prev.score!==s.score) api.sound(s.spark===s.tick ? 'goal' : 'kick')
    if (over(s)) finish(s.lives ? 'time' : 'miss')
  }
  function wake() {
    if (closed || raf || viewer) return
    raf=true
    job=requestAnimationFrame(render)
  }
  function render(t) {
    raf=false
    if (closed) return
    const dt=clamp(t-last,0,100)
    last=t
    const online=api.online()
    if (playing() && !online) offline=true
    if (mode==='shared' && (!online||!active()||room.turn!==p.id)) {
      controls=null
      mode='practice'
      playedTeam=''
      run.settings({hz:60,duration,mode})
      p.view=''
      write('lease-lost')
      api.say(online ? 'Turn ended · practice continues' : 'Offline · practice continues *')
      dirty=true
    }
    if (dirty || Math.floor(t/250)!==Math.floor((t-dt)/250)) update()
    if (viewer) return
    if (playing()) {
      if (!paused) elapsed+=dt
      while (playing() && elapsed>=1000/60) { elapsed-=1000/60; step() }
      if (mode==='shared') p.view=snapshot(s,paused)
      draw(c,s,paused ? 'Paused · '+s.tick : '',reduced)
    } else if (active() && online) {
      const q=api.people().find(q=>q.id===room.turn && q.game==='rally')
      if (room.turn!==remoteId) {
        remoteId=room.turn
        previousFrame=''
        prev=remote=null
      }
      if (!q?.view) {
        previousFrame=''
        prev=remote=null
      } else if (previousFrame!==q.view) {
        previousFrame=q.view
        prev=remote
        remote=decode(q.view)
        remoteAt=t
      }
      if (remote) draw(c,interpolate(prev,remote,clamp((t-remoteAt)/150,0,1)),remote.paused ? 'Paused' : '',reduced)
      else draw(c,serve(),'Connecting…',reduced)
    } else {
      const caption=mode==='done' ? summary : watch ? 'Awaiting serve' : 'RALLY'
      if (shown!==caption || dirty || remoteId) draw(c,s,caption,reduced)
      shown=caption
      remoteId=''
    }
    if (playing()||(active()&&online)) {
      shown=''
      wake()
    }
  }
  const keys=new Set()
  const steerButtons=new Map()
  let stickDir=0,steerStick=null
  function syncSteer() {
    let dir=Number(keys.has('ArrowRight')||keys.has('KeyD'))-Number(keys.has('ArrowLeft')||keys.has('KeyA'))
    for (const d of steerButtons.values()) dir+=d
    dir+=stickDir
    input={direction:dir>0?1:dir<0?-1:0}
  }
  function releaseSteerPointer(e) {
    const pid=e?.pointerId??0
    if (!steerButtons.has(pid)) return
    steerButtons.delete(pid)
    if (steerButtons.size===0) {
      window.removeEventListener('pointerup',releaseSteerPointer)
      window.removeEventListener('pointercancel',releaseSteerPointer)
    }
    if (playing()) syncSteer()
  }
  function clearSteer() {
    steerButtons.clear()
    window.removeEventListener('pointerup',releaseSteerPointer)
    window.removeEventListener('pointercancel',releaseSteerPointer)
    stickDir=0
    steerStick?.reset()
  }
  function bindSteerButton(btn,dir) {
    if (!btn) return
    btn.oncontextmenu=e=>e.preventDefault()
    btn.onpointerdown=e=>{
      if (closed || !playing() || paused || (e.button!==undefined && e.button!==0)) return
      const pid=e.pointerId??0
      try { btn.setPointerCapture?.(pid) } catch {}
      e.preventDefault?.()
      if (steerButtons.size===0) {
        window.addEventListener('pointerup',releaseSteerPointer)
        window.addEventListener('pointercancel',releaseSteerPointer)
      }
      steerButtons.set(pid,dir)
      syncSteer()
    }
    btn.onpointerup=releaseSteerPointer
    btn.onpointercancel=releaseSteerPointer
    btn.onlostpointercapture=releaseSteerPointer
  }
  bindSteerButton(steerLeft,-1)
  bindSteerButton(steerRight,1)
  if (steerSlot && typeof steerSlot.addEventListener==='function') {
    steerStick=createVirtualStick({
      container:steerSlot,
      mode:'2way-x',
      labels:{w:'◀',e:'▶'},
      className:'r-stick',
      active:()=>playing() && !paused && !closed,
      onChange:st=>{
        const next=st.sector==='w'?-1:st.sector==='e'?1:0
        if (next===stickDir) return
        stickDir=next
        if (playing()) syncSteer()
      },
    })
  }
  let activePointer=null
  function steer(e) {
    if (closed || !playing() || paused || !e.isPrimary) return
    const rect=canvas.getBoundingClientRect()
    if (!rect.width || !Number.isFinite(e.clientX) || !Number.isFinite(rect.left) || !Number.isFinite(rect.width)) return
    input={target:clamp(Math.round(480*(e.clientX-rect.left)/rect.width),0,480)}
  }
  function stopPointer(e) {
    if (activePointer!==null && (!e || e.pointerId===activePointer)) {
      activePointer=null
      window.removeEventListener('pointerup',stopPointer)
      window.removeEventListener('pointercancel',stopPointer)
    }
  }
  canvas.oncontextmenu=e=>e.preventDefault()
  canvas.onpointerdown=e=>{
    if (closed || !playing() || paused || !e.isPrimary || e.button!==0) return
    stopPointer()
    activePointer=e.pointerId
    window.addEventListener('pointerup',stopPointer)
    window.addEventListener('pointercancel',stopPointer)
    try { canvas.setPointerCapture(e.pointerId) } catch {}
    steer(e)
  }
  canvas.onpointermove=e=>{
    if (activePointer!==null && e.pointerId===activePointer) {
      if (e.buttons===0) { stopPointer(e); return }
      steer(e)
    }
  }
  canvas.onpointerup=stopPointer
  canvas.onpointercancel=stopPointer
  const key=e=>{
    if (closed || !playing()||e.ctrlKey||e.metaKey||e.altKey||!['ArrowLeft','ArrowRight','KeyA','KeyD','Space'].includes(e.code)) return
    if (e.code==='Space' && e.target!==canvas) return
    if (e.code==='Space') {
      e.preventDefault()
      e.stopPropagation()
      if (e.type==='keydown'&&!e.repeat) setPaused(!paused)
      return
    }
    if (paused) {
      if (e.type==='keyup') keys.delete(e.code)
      return
    }
    e.preventDefault()
    e.stopPropagation()
    if (e.type==='keydown') keys.add(e.code)
    else keys.delete(e.code)
    syncSteer()
  }
  const blur=()=>{stopPointer();clearSteer();keys.clear();input={};setPaused(true);if(viewer){viewer.pause();update()}}
  const visibility=()=>{if (document.hidden) blur()}
  window.addEventListener('keydown',key,true)
  window.addEventListener('keyup',key,true)
  window.addEventListener('blur',blur)
  window.addEventListener('pagehide',blur)
  document.addEventListener('visibilitychange',visibility)
  play.onclick=()=>start(true)
  practice.onclick=()=>start(false)
  pause.onclick=()=>setPaused(!paused)
  tick.onclick=()=>{ if (paused) step(true) }
  end.onclick=()=>{
    if (!viewer) return finish('pass')
    if (viewer.playing) viewer.pause()
    else {
      if (+seek.value===viewer.length-1) viewer.seek(0)
      viewer.play()
    }
    update()
  }
  review.onclick=()=>{
    if (viewer) {
      viewer.close()
      viewer=null
      shown=''
      update()
      if (active()) wake()
      else render(performance.now())
      return
    } else if (record && !playing() && !watch) {
      try {
        viewer=sdk.replay(rallyGame,record)
        seek.max=String(viewer.length-1)
        viewer.watch(frame=>{
          seek.value=String(frame.seq)
          if(frame.seq===viewer.length-1){viewer.pause();update()}
          draw(c,frame.state,frame.mode==='ended' ? 'Final · '+frame.state.score :
            frame.mode==='paused' ? 'Paused · '+frame.tick : '',reduced)
        })
        viewer.play()
      } catch {record=null;viewer=null;api.say('This recording could not be verified')}
    }
    update()
  }
  seek.oninput=()=>{ viewer?.seek(+seek.value); update() }
  // The server publishes rankings after the turn edit. The court is
  // usually idle by then, so there may be no next animation frame.
  api.watch('rallyScores',()=>{
    if (!closed&&!playing()&&!viewer) updateRanks(api.online())
  })
  api.watch('rally',state=>{
    if (closed) return
    room=state||idle()
    dirty=true
    update()
    if (active()) wake()
  })
  api.onClose(()=>{
    closed=true
    raf=false
    stopPointer()
    steerStick?.destroy()
    steerStick=null
    clearSteer()
    cancelAnimationFrame(job)
    viewer?.close()
    finish('leave')
    p.game=''
    p.view=''
    api.pose?.()
    window.removeEventListener('keydown',key,true)
    window.removeEventListener('keyup',key,true)
    window.removeEventListener('blur',blur)
    window.removeEventListener('pagehide',blur)
    document.removeEventListener('visibilitychange',visibility)
  })
  render(performance.now())
}
