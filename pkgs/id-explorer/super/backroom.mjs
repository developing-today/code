// The world owns movement, audio and synchronization. These are shared fixtures;
// pool is scoreless social play by default, with an opt-in local challenge mode.
const clamp = (x, a, b) => Math.max(a, Math.min(b, x))
const radius = 12
const holes = [[48,48],[340,42],[632,48],[48,332],[340,338],[632,332]]
const palette = ['#fff8e3','#ffca33','#3056be','#db4a42','#6d4bbd','#ed862f','#28875c','#9b363b','#1c2026']
const dist = (a,b) => Math.hypot(a[0]-b[0],a[1]-b[1])

export function rack() {
  const balls = [[190,190]]
  let n = 1
  for (let col=0; col<5; col++) {
    for (let row=0; row<=col; row++) {
      const slot = n===5 ? 8 : n===8 ? 5 : n
      balls[slot] = [470+21*col,190+24.1*(row-col/2)]
      n++
    }
  }
  return { balls }
}

function validBalls(balls) {
  return Array.isArray(balls) && balls.length===16 && balls.every(b =>
    b===null || (Array.isArray(b) && b.length===2 && b.every(Number.isFinite)
      && b[0]>=52 && b[0]<=628 && b[1]>=52 && b[1]<=328))
}

export function place(balls,n,x,y) {
  if (!Array.isArray(balls) || !Number.isInteger(n) || n<0 || n>=balls.length || !Number.isFinite(x) || !Number.isFinite(y)) return balls
  const p = [clamp(x,54,626),clamp(y,54,326)]
  if (holes.some(h=>dist(p,h)<17) || balls.some((b,i)=>b && i!==n && dist(p,b)<24)) return balls
  if (balls[n] && balls[n][0]===p[0] && balls[n][1]===p[1]) return balls
  return balls.map((b,i)=>i===n ? p : b)
}

// One deterministic impulse, sampled at 120 Hz. Limit travel to below a ball radius per step.
// Send the final layout with the impulse so a player can leave during the shot.
export function shoot(from,angle,power) {
  const balls = from.map(b=>b && [...b])
  const velocity = balls.map(()=>[0,0])
  const frames = [from]
  if (!balls[0] || !Number.isFinite(angle) || !Number.isFinite(power)) return frames
  velocity[0] = [Math.cos(angle),Math.sin(angle)].map(d=>d*clamp(power,0,1)*8)
  for (let tick=0; tick<540; tick++) {
    let active = false
    balls.forEach((b,i)=>{
      if (!b) return
      const v = velocity[i]
      b[0]+=v[0]
      b[1]+=v[1]
      if (holes.some(h=>dist(b,h)<17)) { balls[i]=null; return }
      const speed = Math.hypot(...v)
      const f = speed>0 ? Math.max(0,1-.024/speed) : 0
      v[0]*=f
      v[1]*=f
      if (f) active=true
    })
    for (let pass=0; pass<3; pass++) {
      balls.forEach((a,i)=>{
        if (!a) return
        const v=velocity[i]
        for (let j=0; j<i; j++) {
          const b=balls[j]
          if (!b) continue
          const dx=a[0]-b[0], dy=a[1]-b[1]
          if (dx*dx+dy*dy>=576) continue
          const d=Math.hypot(dx,dy)
          const u=velocity[j], nx=d ? dx/d : 1, ny=d ? dy/d : 0
          const impulse=Math.max(0,(u[0]-v[0])*nx+(u[1]-v[1])*ny)*.975
          for (const [k,axis] of [[0,nx],[1,ny]]) {
            a[k]+=axis*(24-d)/2
            b[k]-=axis*(24-d)/2
            v[k]+=axis*impulse
            u[k]-=axis*impulse
          }
        }
        for (let k=0; k<2; k++) {
          const edge=k===0 ? 626 : 326
          if (a[k]<54 || a[k]>edge) {
            v[k]=(a[k]<54 ? 1 : -1)*Math.abs(v[k])*.84
            a[k]=clamp(a[k],54,edge)
          }
        }
      })
    }
    // Pair separation may nudge a previously solved neighbour through a
    // cushion on the final pass. Never display or publish that penetration.
    balls.forEach(b=>{
      if (!b) return
      b[0]=clamp(b[0],54,626)
      b[1]=clamp(b[1],54,326)
    })
    if (tick%2 || !active) frames.push(balls.map(b=>b && [...b]))
    if (!active) break
  }
  if (!balls[0]) {
    let reset=balls
    // Sixteen disjoint respot circles for at most fifteen occupied balls.
    for (let i=0; i<16 && reset===balls; i++) {
      reset=place(balls,0,190+(i%4)*50,[190,140,240,90][i>>2])
    }
    frames.push(reset)
  }
  return frames
}

// Opt-in scored challenge atop the social table: clear 15 balls in at
// most 20 shots. Local to the challenger; the shared record stays
// scoreless and other visitors' shots are not counted.
export function challengeStart() {
  return {shots:0,score:0,pocketed:0,scratches:0,over:false,cleared:false,rating:''}
}
export function challengeShot(state,before,frames) {
  if (!state || state.over || !Array.isArray(before) || !Array.isArray(frames) || !frames.length) return state
  const after=frames.at(-1)
  const pocketed=before.filter((b,i)=>i>0 && b && !after[i]).length
  const scratch=frames.some(f=>!f[0])
  const shots=state.shots+1
  const totalPocketed=state.pocketed+pocketed
  const cleared=totalPocketed>=15
  const over=cleared || shots>=20
  let score=state.score+pocketed*100-(scratch?50:0)
  if (cleared) score+=500-shots*10
  const rating=!over ? '' : cleared ? (shots<=12?'S':shots<=16?'A':'B') : (totalPocketed>=10?'C':'D')
  return {shots,score,pocketed:totalPocketed,scratches:state.scratches+(scratch?1:0),over,cleared,rating}
}

export function raycastAim(balls,angle,maxLen=800) {
  const origin=balls?.[0]
  if (!origin || !Number.isFinite(angle)) return null
  const len=Number.isFinite(maxLen) && maxLen>=0 ? maxLen : 800
  const [ox,oy]=origin
  const dx=Math.cos(angle), dy=Math.sin(angle)
  let bestT=len, hit=null, target=-1
  if (dx<-1e-9) { const t=(54-ox)/dx; if (t>=0 && t<bestT) { bestT=t; hit='cushion'; target=-1 } }
  if (dx>1e-9) { const t=(626-ox)/dx; if (t>=0 && t<bestT) { bestT=t; hit='cushion'; target=-1 } }
  if (dy<-1e-9) { const t=(54-oy)/dy; if (t>=0 && t<bestT) { bestT=t; hit='cushion'; target=-1 } }
  if (dy>1e-9) { const t=(326-oy)/dy; if (t>=0 && t<bestT) { bestT=t; hit='cushion'; target=-1 } }
  const reach=radius*2
  const rSq=reach*reach
  for (let i=1; i<balls.length; i++) {
    const b=balls[i]
    if (!b) continue
    const fx=ox-b[0], fy=oy-b[1]
    const proj=-(fx*dx+fy*dy)
    const distSq=fx*fx+fy*fy
    if (proj<0 && distSq>rSq) continue
    const perpSq=distSq-proj*proj
    if (perpSq>=rSq) continue
    const t=Math.max(0,proj-Math.sqrt(rSq-perpSq))
    if (t<bestT) { bestT=t; hit='ball'; target=i }
  }
  return {x:ox+dx*bestT,y:oy+dy*bestT,distance:bestT,hit,target}
}

export function createPoolAnimator({
  onFrame,
  onDone,
  raf=cb=>requestAnimationFrame(cb),
  caf=id=>cancelAnimationFrame(id),
  fps=60,
  reducedMotion=()=>false
}={}) {
  let frames=[], meta=null, start=null, job=0, running=false, lastIndex=-1
  const safeFps=Number.isFinite(fps) && fps>0 ? fps : 60
  const rate=safeFps/1000
  function stop(drawRest=false) {
    if (job) caf(job)
    job=0
    running=false
    start=null
    lastIndex=-1
    if (drawRest) onDone?.(meta)
  }
  function step(t) {
    job=0
    if (!running) return false
    const now=Number.isFinite(t) ? t : null
    if (start===null) start=now ?? 0
    const elapsed=Math.max(0,(now ?? start)-start)
    const idx=Math.floor(elapsed*rate)
    const frame=frames[idx]
    if (frame) {
      lastIndex=idx
      onFrame?.(frame,idx,meta)
      if (!running) return false
      if (!job) job=raf(step)
      return true
    }
    job=0
    running=false
    start=null
    lastIndex=frames.length-1
    onDone?.(meta)
    return false
  }
  function play(nextFrames,nextMeta=null) {
    stop(false)
    frames=Array.isArray(nextFrames) ? nextFrames : []
    meta=nextMeta
    if (frames.length<=1 || reducedMotion()) {
      onDone?.(meta)
      return false
    }
    running=true
    start=null
    lastIndex=0
    onFrame?.(frames[0],0,meta)
    if (!running) return false
    if (!job) job=raf(step)
    return true
  }
  return {
    play,
    stop,
    step,
    isRunning:()=>running,
    frameIndex:()=>lastIndex
  }
}

function drawPool(ctx,balls,angle,power,edit,selected,rolling,racking) {
  const c=ctx
  function box(x,y,w,h,r,color) {
    c.fillStyle=color
    c.beginPath()
    c.roundRect(x,y,w,h,r)
    c.fill()
  }
  function disc(x,y,r,color) {
    c.fillStyle=color
    c.beginPath()
    c.arc(x,y,r,0,Math.PI*2)
    c.fill()
  }
  c.clearRect(0,0,680,424)
  box(2,2,676,418,36,'#27171b')
  box(2,2,676,376,36,'#a7613e')
  box(7,7,666,366,32,'#5c3030')
  box(26,26,628,328,16,'#124337')
  box(32,32,616,316,13,'#277a63')
  const felt=c.createRadialGradient(290,150,10,330,190,350)
  felt.addColorStop(0,'#309671')
  felt.addColorStop(1,'#0b554d')
  box(42,42,596,296,12,felt)
  c.fillStyle='#f3cf88'
  for (let i=1;i<8;i++) if (i!==4) for (const y of [15,365]) c.fillRect(38+75*i,y-2,4,4)
  for (const x of [15,665]) for (const y of [115,190,265]) c.fillRect(x-2,y-2,4,4)
  for (const [x,y] of holes) {
    disc(x,y,21,'#163331')
    disc(x,y,18,'#080e14')
  }
  box(61,383,558,29,12,'#100e14')
  disc(470,190,3,'#ffefcc70')
  disc(190,190,3,'#ffefcc70')
  if (racking) {
    c.save()
    c.beginPath()
    c.moveTo(436,190)
    c.lineTo(572,112)
    c.lineTo(572,268)
    c.closePath()
    c.lineJoin='round'
    c.strokeStyle='#74402c'
    c.lineWidth=8
    c.stroke()
    c.strokeStyle='#ffd79c'
    c.lineWidth=3
    c.stroke()
    c.restore()
  }
  if (balls[0] && !rolling && !edit) {
    const aim=raycastAim(balls,angle,800)
    const aimEnd=aim ? Math.max(radius+2,aim.distance) : 48+power*120
    const tipEnd=-16-28*power
    c.save()
    c.translate(...balls[0])
    c.rotate(angle)
    c.strokeStyle='#fffffd9a'
    c.setLineDash([5,6])
    c.beginPath()
    c.moveTo(radius+2,0)
    c.lineTo(aimEnd,0)
    c.stroke()
    if (aim?.hit) {
      c.setLineDash([])
      c.strokeStyle='#fffffd80'
      c.lineWidth=1.5
      c.beginPath()
      c.arc(aim.distance,0,radius,0,Math.PI*2)
      c.stroke()
    }
    box(tipEnd-168,-2,168,6,3,'#06241c55')
    c.fillStyle='#edbd81'
    c.beginPath()
    c.moveTo(tipEnd,-2)
    c.lineTo(tipEnd-168,-4.5)
    c.lineTo(tipEnd-168,4.5)
    c.lineTo(tipEnd,2)
    c.closePath()
    c.fill()
    box(tipEnd-168,-4.5,62,9,3,'#38212c')
    box(tipEnd-9,-2.2,5,4.4,1,'#f5ecd4')
    box(tipEnd-4,-2.1,4,4.2,1,'#76cfe0')
    c.restore()
  }
  balls.forEach((b,i)=>{
    const [x,y]=b || tray(i)
    c.save()
    c.translate(x,y)
    if (c.canvas.height>c.canvas.width) c.rotate(-Math.PI/2)
    if (edit && i===selected) disc(0,0,15,'#9efee6')
    disc(1,2,12,'#06241c88')
    disc(0,0,radius,i>8 ? '#f5ecd4' : palette[i])
    c.clip()
    if (i>8) box(-14,-7,28,14,0,palette[i-8])
    if (i) {
      disc(0,0,6.8,'#fff6dc')
      c.fillStyle='#121c24'
      c.textAlign='center'
      c.font='bold 10px system-ui'
      c.fillText(String(i),0,3.5)
    }
    const shade=c.createRadialGradient(-4,-5,1,-2,-3,16)
    shade.addColorStop(0,'#ffffff99')
    shade.addColorStop(.38,'#ffffff00')
    shade.addColorStop(1,'#12091b77')
    disc(0,0,12,shade)
    c.restore()
  })
}
function tray(i) { return [100+32*i,397] }

// The portrait table faces south like the room prop. World coordinates and
// persisted shots remain identical in either orientation.
export function tablePoint(u,v,portrait) {
  return portrait ? [v*680,(1-u)*424] : [u*680,v*424]
}
export function pickBall(balls,p) {
  let nearest=-1, limit=22
  balls.forEach((b,i)=>{
    const d=dist(b||tray(i),p)
    if (d<limit) { limit=d; nearest=i }
  })
  return nearest
}

function pool(root,api) {
  root.innerHTML=`<canvas width="1360" height="848" tabindex="0" aria-label="Pool table. Use arrows to aim and set power. Space takes a shot. In edit mode use Tab controls to select a ball and arrows to move it."></canvas>
    <div class="br-tools"><button type="button" data-edit aria-pressed="false">Edit</button><button type="button" data-rack>Rack</button><button type="button" data-challenge>Challenge</button><span data-status role="status"></span>
    <div class="br-aim-group" data-aim-controls>
      <button type="button" data-aim="-1" aria-label="Aim counter-clockwise">↺</button>
      <button type="button" data-fine aria-pressed="false">Fine</button>
      <button type="button" data-aim="1" aria-label="Aim clockwise">↻</button>
    </div>
    <label>Power <input aria-label="Power" type="range" min="3" max="100" value="85"></label>
    <select aria-label="Ball" hidden></select>
    <div class="br-edit-pad" data-edit-pad hidden>
      <button type="button" data-nudge="up" aria-label="Nudge ball up">↑</button>
      <button type="button" data-nudge="left" aria-label="Nudge ball left">←</button>
      <button type="button" data-nudge="down" aria-label="Nudge ball down">↓</button>
      <button type="button" data-nudge="right" aria-label="Nudge ball right">→</button>
    </div>
    <button type="button" data-hit>Strike</button></div>`
  const find=s=>root.querySelector(s)
  const el=find('canvas'), ctx=el.getContext('2d')
  const portrait=matchMedia('(max-width: 590px) and (orientation: portrait)')
  const hit=find('[data-hit]'), editButton=find('[data-edit]'), rackButton=find('[data-rack]'), challengeButton=find('[data-challenge]'), status=find('[data-status]')
  const aimControls=find('[data-aim-controls]'), aimLeft=find('[data-aim="-1"]'), aimRight=find('[data-aim="1"]'), fineButton=find('[data-fine]')
  const editPad=find('[data-edit-pad]')
  const nudgeUp=find('[data-nudge="up"]'), nudgeLeft=find('[data-nudge="left"]'), nudgeDown=find('[data-nudge="down"]'), nudgeRight=find('[data-nudge="right"]')
  const range=find('input'), select=find('select')
  for (let i=0;i<16;i++) select.add(new Option(i ? 'Ball '+i : 'Cue',String(i)))
  let angle=0, edit=false, fine=false, rolling=false, closed=false, drag=null, activePointer=null, picked=-1, last=null, challenge=null
  let repeatDelay=null, repeatTick=null, repeatPointer=null, repeatButton=null
  const resetHoldClicks=[]
  let balls=rack().balls
  const hostWindow=globalThis.window
  const hostDocument=hostWindow?.document || globalThis.document
  const extraButtons=[aimLeft,aimRight,fineButton,nudgeUp,nudgeLeft,nudgeDown,nudgeRight,challengeButton].filter(Boolean)
  const onRepeatWindowEnd=e=>{
    if (repeatPointer!==null && (e?.pointerId===undefined || e.pointerId===repeatPointer)) {
      const clearClick=e?.type==='pointercancel' || (repeatButton!==null && !(repeatButton===e?.target || repeatButton.contains?.(e?.target)))
      stopRepeat(clearClick)
    }
  }
  const stopRepeat=(clearClick=false)=>{
    clearTimeout(repeatDelay); clearInterval(repeatTick)
    repeatDelay=null; repeatTick=null; repeatPointer=null; repeatButton=null
    if (clearClick) for (const fn of resetHoldClicks) fn()
    hostWindow?.removeEventListener?.('pointerup',onRepeatWindowEnd)
    hostWindow?.removeEventListener?.('pointercancel',onRepeatWindowEnd)
  }
  const onBlurStopRepeat=()=>stopRepeat(true)
  const setRollingState=flag=>{
    rolling=flag
    hit.disabled=rackButton.disabled=editButton.disabled=flag
    for (const btn of extraButtons) btn.disabled=flag
    if (flag) stopRepeat(true)
  }
  const draw=(layout=balls,racking=false)=>drawPool(ctx,layout,angle,+range.value/100,edit,+select.value,rolling,racking)
  const animator=createPoolAnimator({
    raf:cb=>requestAnimationFrame(cb),
    caf:id=>cancelAnimationFrame(id),
    reducedMotion:()=>matchMedia('(prefers-reduced-motion: reduce)').matches,
    onFrame:(frame,_idx,meta)=>draw(frame,!!meta?.racked),
    onDone:()=>{
      setRollingState(false)
      draw()
    }
  })
  const finishDrag=({keepRepeat=false}={})=>{
    drag=null
    activePointer=null
    if (!keepRepeat) stopRepeat(true)
    hostWindow?.removeEventListener?.('pointerup',onWindowUp)
    hostWindow?.removeEventListener?.('pointercancel',onWindowCancel)
    hostWindow?.removeEventListener?.('blur',onWindowCancel)
  }
  const onWindowUp=e=>{
    if (drag && (activePointer===null || e?.pointerId===activePointer || (e?.pointerId===undefined && e?.isPrimary))) {
      finishDrag()
      if (!rolling) draw()
    }
  }
  const onWindowCancel=e=>{
    if (drag && (!e || e.type==='blur' || activePointer===null || e.pointerId===activePointer)) {
      finishDrag()
      if (!rolling) draw()
    }
  }
  const orient=()=>{
    finishDrag()
    el.classList.toggle('br-tall',portrait.matches)
    el.width=portrait.matches ? 848 : 1360
    el.height=portrait.matches ? 1360 : 848
    if (portrait.matches) ctx.setTransform(0,2,-2,0,848,0)
    else ctx.setTransform(2,0,0,2,0,0)
    draw()
  }
  const onPageHide=()=>{
    finishDrag()
  }
  const onVisibilityChange=()=>{
    if (hostDocument?.hidden) finishDrag()
  }
  portrait.addEventListener('change',orient)
  hostWindow?.addEventListener?.('blur',onBlurStopRepeat)
  hostWindow?.addEventListener?.('pagehide',onPageHide)
  hostDocument?.addEventListener?.('visibilitychange',onVisibilityChange)
  api.onClose(()=>{
    closed=true
    portrait.removeEventListener('change',orient)
    hostWindow?.removeEventListener?.('blur',onBlurStopRepeat)
    hostWindow?.removeEventListener?.('pagehide',onPageHide)
    hostDocument?.removeEventListener?.('visibilitychange',onVisibilityChange)
    finishDrag()
    animator.stop(false)
  })
  const accept=(s,localFrames,{keepRepeat=false}={})=>{
    if (closed || !validBalls(s?.balls) || s.id && last===s.id) return
    last=s.id
    finishDrag({keepRepeat:keepRepeat && !s.racked && !s.shot})
    animator.stop(false)
    let frames=localFrames || []
    if (!localFrames && validBalls(s.shot?.from)) frames=shoot(s.shot.from,s.shot.angle,s.shot.power)
    if (s.racked) {
      frames=Array.from({length:44},(_,k)=>balls.map((b,i)=>{
        const to=s.balls[i]
        if (!to) return null
        return (b || tray(i)).map((v,j)=>to[j]+(v-to[j])*Math.max(0,1-(k+1)/34)**3)
      }))
    }
    const reduced=matchMedia('(prefers-reduced-motion: reduce)').matches
    balls=s.balls
    setRollingState(frames.length>1 && !reduced)
    animator.play(frames,{racked:!!s.racked})
  }
  const saved=api.read('pool',rack())
  if (validBalls(saved?.balls)) { balls=saved.balls; last=saved.id }
  api.watch('pool',s=>accept(s??rack()))
  function save(s,frames,opts) {
    if (closed) return
    s.id=crypto.randomUUID()
    accept(s,frames,opts)
    if (api.write('pool',s)===false) accept(api.read('pool',rack()))
  }
  const showChallenge=()=>{
    if (!status) return
    status.textContent=!challenge ? '' : challenge.over
      ? `Challenge ${challenge.cleared?'cleared':'over'}: ${challenge.score} pts, ${challenge.pocketed}/15 in ${challenge.shots} shots — rating ${challenge.rating}. Challenge again?`
      : `Challenge: ${challenge.score} pts, ${challenge.pocketed}/15 pocketed, shot ${challenge.shots+1}/20`
  }
  function strike() {
    if (closed || rolling || edit || !balls[0]) return
    api.sound('pool')
    const power=+range.value/100
    const frames=shoot(balls,angle,power)
    if (challenge && !challenge.over) { challenge=challengeShot(challenge,balls,frames); showChallenge() }
    save({balls:frames.at(-1),shot:{from:balls,angle,power}},frames)
  }
  function relocate(x,y,commit,opts) {
    const next=place(balls,+select.value,x,y)
    if (commit && next!==balls) save({balls:next},undefined,opts)
    else draw(next)
  }
  function stepAim(dir) {
    if (closed || rolling || edit) return
    angle+=dir*(fine ? .01 : .06)
    draw()
  }
  function nudgeBall(dx,dy) {
    if (closed || rolling || !edit) return
    const [x,y]=balls[+select.value] || tray(+select.value)
    if (portrait.matches) relocate(x+dy*6,y-dx*6,true,{keepRepeat:true})
    else relocate(x+dx*6,y+dy*6,true,{keepRepeat:true})
  }
  function bindHoldButton(btn,action,rate=90) {
    if (!btn) return
    let pointerActed=false
    resetHoldClicks.push(()=>{ pointerActed=false })
    btn.oncontextmenu=e=>e.preventDefault()
    btn.onpointerdown=e=>{
      if (closed || hostDocument?.hidden || rolling || (e.button!==undefined && e.button!==0)) return
      stopRepeat(repeatButton!==null && repeatButton!==btn)
      pointerActed=true
      const pid=e.pointerId??0
      repeatPointer=pid
      repeatButton=btn
      hostWindow?.addEventListener?.('pointerup',onRepeatWindowEnd)
      hostWindow?.addEventListener?.('pointercancel',onRepeatWindowEnd)
      try { btn.setPointerCapture?.(pid) } catch {}
      e.preventDefault?.()
      action()
      if (closed || hostDocument?.hidden || repeatPointer!==pid || rolling) {
        if (repeatPointer===pid) stopRepeat(true)
        return
      }
      repeatDelay=setTimeout(()=>{
        repeatDelay=null
        if (closed || hostDocument?.hidden || repeatPointer!==pid || rolling) { stopRepeat(true); return }
        repeatTick=setInterval(()=>{
          if (closed || hostDocument?.hidden || repeatPointer!==pid || rolling) { stopRepeat(true); return }
          action()
        },rate)
      },240)
    }
    btn.onpointerup=e=>{
      if (repeatPointer!==null && (e?.pointerId===undefined || e.pointerId===repeatPointer)) stopRepeat()
    }
    btn.onpointercancel=e=>{
      pointerActed=false
      if (repeatPointer!==null && (e?.pointerId===undefined || e.pointerId===repeatPointer)) stopRepeat(true)
    }
    btn.onlostpointercapture=e=>{
      if (repeatPointer!==null && (e?.pointerId===undefined || e.pointerId===repeatPointer)) stopRepeat(true)
    }
    btn.onclick=e=>{
      if (closed || hostDocument?.hidden) return
      if (pointerActed && e?.detail) { pointerActed=false; return }
      pointerActed=false
      action()
    }
  }
  bindHoldButton(aimLeft,()=>stepAim(-1),75)
  bindHoldButton(aimRight,()=>stepAim(1),75)
  if (fineButton) {
    fineButton.onclick=()=>{
      if (closed) return
      fine=!fine
      fineButton.setAttribute('aria-pressed',String(fine))
    }
  }
  bindHoldButton(nudgeUp,()=>nudgeBall(0,-1),110)
  bindHoldButton(nudgeLeft,()=>nudgeBall(-1,0),110)
  bindHoldButton(nudgeDown,()=>nudgeBall(0,1),110)
  bindHoldButton(nudgeRight,()=>nudgeBall(1,0),110)
  editButton.onclick=()=>{
    if (closed || rolling) return
    finishDrag()
    edit=!edit
    editButton.textContent=edit ? 'Done' : 'Edit'
    editButton.setAttribute('aria-pressed',String(edit))
    hit.hidden=range.parentNode.hidden=edit
    if (aimControls) aimControls.hidden=edit
    if (editPad) editPad.hidden=!edit
    select.hidden=!edit
    draw()
  }
  rackButton.onclick=()=>{ if (!closed && !rolling) { if (challenge) { challenge=challengeStart(); showChallenge() } save({...rack(),racked:true}) } }
  if (challengeButton) challengeButton.onclick=()=>{ if (!closed && !rolling) { challenge=challengeStart(); showChallenge(); save({...rack(),racked:true}) } }
  range.oninput=select.onchange=()=>{ if (!closed && !rolling) draw() }
  hit.onclick=strike
  function point(e) {
    const rect=el.getBoundingClientRect?.()
    if (!rect || !Number.isFinite(rect.width) || !Number.isFinite(rect.height) || !(rect.width>0) || !(rect.height>0)) return null
    if (!Number.isFinite(rect.left) || !Number.isFinite(rect.top) || !Number.isFinite(e?.clientX) || !Number.isFinite(e?.clientY)) return null
    const p=tablePoint((e.clientX-rect.left)/rect.width,(e.clientY-rect.top)/rect.height,portrait.matches)
    return Array.isArray(p) && Number.isFinite(p[0]) && Number.isFinite(p[1]) ? p : null
  }
  el.oncontextmenu=e=>e.preventDefault()
  el.onpointerdown=e=>{
    if (closed || hostDocument?.hidden || rolling || drag || !e.isPrimary || e.button!==0) return
    const p=point(e)
    if (!p) return
    activePointer=e.pointerId
    hostWindow?.addEventListener?.('pointerup',onWindowUp)
    hostWindow?.addEventListener?.('pointercancel',onWindowCancel)
    hostWindow?.addEventListener?.('blur',onWindowCancel)
    try { el.setPointerCapture(e.pointerId) } catch {}
    drag=p
    if (edit) {
      picked=pickBall(balls,p)
      if (picked!==-1) select.value=String(picked)
      draw()
    } else if (balls[0] && dist(balls[0],p)>8) {
      angle=Math.atan2(p[1]-balls[0][1],p[0]-balls[0][0])
      draw()
    }
  }
  el.onpointermove=e=>{
    if (closed || !e.isPrimary || !drag || rolling || (activePointer!==null && e.pointerId!==activePointer)) return
    if (e.buttons===0) { finishDrag(); draw(); return }
    const p=point(e)
    if (!p) return
    if (edit) {
      if (picked===-1 || dist(drag,p)>7) relocate(...p,false)
    }
    else if (dist(drag,p)>7) {
      angle=Math.atan2(drag[1]-p[1],drag[0]-p[0])
      range.value=String(Math.min(100,dist(p,drag)/1.6))
      draw()
    }
  }
  el.onpointerup=e=>{
    if (closed || !drag || !e.isPrimary || (activePointer!==null && e.pointerId!==activePointer)) return
    const p=point(e)
    if (!p) {
      finishDrag()
      if (!rolling) draw()
      return
    }
    if (edit && p[1]<354 && (picked===-1 || dist(drag,p)>7)) relocate(...p,true)
    else if (!edit && dist(p,drag)>7) {
      angle=Math.atan2(drag[1]-p[1],drag[0]-p[0])
      range.value=String(Math.min(100,dist(p,drag)/1.6))
      strike()
    }
    else draw()
    finishDrag()
  }
  el.onpointercancel=e=>{
    if (closed) return
    if (!e || activePointer===null || e.pointerId===activePointer) {
      finishDrag()
      if (!rolling) draw()
    }
  }
  el.onkeydown=e=>{
    if (closed || rolling || (!e.key.startsWith('Arrow') && e.code!=='Space')) return
    e.preventDefault()
    const dx=Number(e.key==='ArrowRight')-Number(e.key==='ArrowLeft')
    const dy=Number(e.key==='ArrowDown')-Number(e.key==='ArrowUp')
    if (edit) {
      const [x,y]=balls[+select.value] || tray(+select.value)
      if (portrait.matches) relocate(x+dy*6,y-dx*6,true)
      else relocate(x+dx*6,y+dy*6,true)
    } else if (e.code==='Space') strike()
    else { angle+=dx*(e.shiftKey ? .01 : .06); range.value=String(+range.value-dy*4); draw() }
  }
  orient()
}

const color=p=>p==='.' ? null : p===p.toUpperCase() ? 'w' : 'b'
const opposite=c=>c==='w' ? 'b' : 'w'
const glyph='KQRBNPkqrbnp'
const signs='♔♕♖♗♘♙♚♛♜♝♞♟'
const names=['King','Queen','Rook','Bishop','Knight','Pawn']
const square=i=>'abcdefgh'[i%8]+(8-(i>>3))

export function chessStart() {
  return {board:'rnbqkbnrpppppppp' + '.'.repeat(32) + 'PPPPPPPPRNBQKBNR',turn:'w',rights:'KQkq',ep:-1,flipped:false}
}

export function validGame(s) {
  return typeof s?.board==='string' && /^[.KQRBNPkqrbnp]{64}$/.test(s.board) &&
    s.board.split('K').length===2 && s.board.split('k').length===2 &&
    (s.turn==='w'||s.turn==='b') && typeof s.rights==='string' && /^K?Q?k?q?$/.test(s.rights) &&
    Number.isInteger(s.ep) && s.ep>=-1 && s.ep<64
}

const checkerColor=p=>p==='.' ? null : p.toLowerCase()
const checkerKing=p=>p==='W' || p==='B'
const darkSquare=i=>(((i>>3)+(i&7))&1)===1

export function checkersStart() {
  const b=Array(64).fill('.')
  for (let i=0;i<64;i++) {
    if (!darkSquare(i)) continue
    const r=i>>3
    if (r<3) b[i]='b'
    else if (r>4) b[i]='w'
  }
  return {board:b.join(''),turn:'w',chain:-1}
}

export function validCheckers(s) {
  if (typeof s?.board!=='string' || !/^[.wbWB]{64}$/.test(s.board)) return false
  if (s.turn!=='w' && s.turn!=='b') return false
  const chain=s.chain ?? -1
  if (!Number.isInteger(chain) || chain<-1 || chain>=64) return false
  if (s.last!==undefined && (!Array.isArray(s.last) || s.last.length!==2 ||
      !s.last.every(n=>Number.isInteger(n) && n>=0 && n<64))) return false
  let wc=0, bc=0
  for (let i=0;i<64;i++) {
    const p=s.board[i]
    if (p==='.') continue
    if (!darkSquare(i)) return false
    if (checkerColor(p)==='w') wc++
    else bc++
  }
  if (wc>12 || bc>12) return false
  if (chain>=0 && checkerColor(s.board[chain])!==s.turn) return false
  return true
}

function checkerJumpsFrom(board,from,turn) {
  const p=board[from]
  if (checkerColor(p)!==turn) return []
  const r=from>>3, c=from&7
  const dirs=checkerKing(p) ? [-1,1] : [turn==='w' ? -1 : 1]
  const jumps=[]
  for (const dr of dirs) {
    for (const dc of [-1,1]) {
      const mr=r+dr, mc=c+dc
      const lr=r+dr*2, lc=c+dc*2
      if (lr<0 || lr>7 || lc<0 || lc>7) continue
      const mid=(mr<<3)+mc, to=(lr<<3)+lc
      if (checkerColor(board[mid])===opposite(turn) && board[to]==='.') {
        jumps.push({from,to,capture:mid})
      }
    }
  }
  return jumps
}

export function checkersLegal(s) {
  const {board,turn}=s
  const chain=s.chain ?? -1
  if (chain>=0) return checkerJumpsFrom(board,chain,turn)
  const jumps=[], steps=[]
  for (let from=0;from<64;from++) {
    const p=board[from]
    if (checkerColor(p)!==turn) continue
    jumps.push(...checkerJumpsFrom(board,from,turn))
    if (jumps.length) continue
    const r=from>>3, c=from&7
    const dirs=checkerKing(p) ? [-1,1] : [turn==='w' ? -1 : 1]
    for (const dr of dirs) {
      for (const dc of [-1,1]) {
        const nr=r+dr, nc=c+dc
        if (nr<0 || nr>7 || nc<0 || nc>7) continue
        const to=(nr<<3)+nc
        if (board[to]==='.') steps.push({from,to})
      }
    }
  }
  return jumps.length ? jumps : steps
}

export function checkersMove(s,m) {
  const b=s.board.split('')
  let p=b[m.from]
  const isJump=Math.abs((m.to>>3)-(m.from>>3))===2
  let promoted=false
  b[m.from]='.'
  if (isJump) {
    const mid=m.capture ?? ((m.from+m.to)>>1)
    b[mid]='.'
  }
  const toRow=m.to>>3
  if (p==='w' && toRow===0) { p='W'; promoted=true }
  else if (p==='b' && toRow===7) { p='B'; promoted=true }
  b[m.to]=p
  const board=b.join('')
  const canContinue=isJump && !promoted && checkerJumpsFrom(board,m.to,s.turn).length>0
  return {
    board,
    turn:canContinue ? s.turn : opposite(s.turn),
    chain:canContinue ? m.to : -1,
    last:[m.from,m.to]
  }
}

export function checkersWinner(s) {
  return checkersLegal(s).length ? null : opposite(s.turn)
}

export const TABLE_HISTORY_MAX = 200

export function tableStart() {
  return {mode:'chess',chess:chessStart(),checkers:checkersStart(),history:[]}
}

function validHistoryEntry(e) {
  if (!e || typeof e!=='object' || Array.isArray(e)) return false
  if (e.kind!=='move' && e.kind!=='reset' && e.kind!=='flip') return false
  if (e.mode!=='chess' && e.mode!=='checkers') return false
  if (typeof e.actor!=='string' || e.actor.length>64) return false
  if (!Number.isFinite(e.at) || e.at<0) return false
  if (e.move===undefined || e.move===null) return true
  if (Array.isArray(e.move) && e.move.length===2 && e.move.every(n=>Number.isInteger(n) && n>=0 && n<64)) return true
  return typeof e.move==='string' && e.move.length<=32
}

export function isDualTable(s) {
  return !!s && typeof s==='object' && !Array.isArray(s) &&
    (s.mode==='chess' || s.mode==='checkers') &&
    validGame(s.chess) && validCheckers(s.checkers) &&
    (s.history===undefined || (Array.isArray(s.history) && s.history.length<=TABLE_HISTORY_MAX && s.history.every(validHistoryEntry)))
}

export function normalizeTable(raw) {
  if (!raw) return tableStart()
  if (isDualTable(raw)) {
    return {
      mode:raw.mode,
      chess:raw.chess,
      checkers:raw.checkers,
      history:Array.isArray(raw.history) ? raw.history.slice(-TABLE_HISTORY_MAX) : []
    }
  }
  if (validGame(raw)) {
    return {mode:'chess',chess:raw,checkers:checkersStart(),history:[]}
  }
  return tableStart()
}

export function seatViewsBlack(api) {
  const facing=api?.seatFacing?.()
  if (facing==='south' || facing==='s' || facing==='black' || facing==='b') return true
  if (facing==='north' || facing==='n' || facing==='white' || facing==='w') return false
  const seat=api?.seat?.()
  if (seat && Number.isFinite(seat.y)) return seat.y<1540
  return false
}

function appendHistory(history,entry) {
  const next=[...(Array.isArray(history) ? history : []),entry]
  return next.length>TABLE_HISTORY_MAX ? next.slice(-TABLE_HISTORY_MAX) : next
}

function actorName(api) {
  const player=typeof api?.player==='function' ? api.player() : api?.player
  const id=api?.actor?.() ?? api?.me?.()?.id ?? player?.id ?? api?.user ?? 'local'
  return String(id || 'local').slice(0,64)
}

function attacks(board,from,to) {
  if (from===to) return false
  const piece=board[from], x=to%8-from%8, y=(to>>3)-(from>>3)
  const dx=Math.abs(x), dy=Math.abs(y)
  switch (piece.toUpperCase()) {
    case 'K': return Math.max(dx,dy)===1
    case 'N': return dx*dy===2
    case 'P': return dx===1 && y===(piece==='P' ? -1 : 1)
    case 'B': if (dx!==dy) return false; break
    case 'R': if (dx*dy) return false; break
    case 'Q': if (dx*dy && dx!==dy) return false; break
    default: return false
  }
  const step=Math.sign(x)+Math.sign(y)*8
  for (let i=from+step;i!==to;i+=step) if (board[i]!=='.') return false
  return true
}
function threatened(board,to,by) {
  for (let i=0;i<64;i++) if (color(board[i])===by && attacks(board,i,to)) return true
  return false
}
function checked(s) {
  return threatened(s.board,s.board.indexOf(s.turn==='w' ? 'K' : 'k'),opposite(s.turn))
}

function pseudo(s,from,to) {
  const {board:b,turn}=s
  const p=b[from].toUpperCase(), white=turn==='w'
  if (color(b[to])===turn || b[to].toUpperCase()==='K') return false
  if (p==='P') {
    if (b[to]!=='.') return attacks(b,from,to)
    const step=white ? -8 : 8
    if (to===s.ep && b[to-step]===(white ? 'p' : 'P') && attacks(b,from,to)) return true
    return to-from===step || ((from>>3)===(white ? 6 : 1) && to-from===step*2 && b[from+step]==='.')
  }
  if (p==='K' && from===(white ? 60 : 4) && Math.abs(to-from)===2) {
    const short=to>from, rook=from+(short ? 3 : -4), key=short ? 'K' : 'Q'
    if (!s.rights.includes(white ? key : key.toLowerCase()) || b[rook] !== (white ? 'R' : 'r')) return false
    const gap=b.slice(Math.min(from,rook)+1,Math.max(from,rook))
    return /^\.+$/.test(gap) && !checked(s) && !threatened(b,(from+to)/2,opposite(turn))
  }
  return attacks(b,from,to)
}

// Only apply generated moves. Legality is checked against the resulting position, including en passant.
export function move(s,{from,to,promote}) {
  const b=s.board.split(''), p=b[from], white=s.turn==='w', pawn=p.toUpperCase()==='P'
  let rights=s.rights
  if (pawn && to===s.ep && b[to]==='.') b[to+(white ? 8 : -8)]='.'
  if (p.toUpperCase()==='K') {
    rights=rights.replace(white ? /[KQ]/g : /[kq]/g,'')
    if (Math.abs(to-from)===2) {
      b[(from+to)/2]=white ? 'R' : 'r'
      b[from+(to>from ? 3 : -4)]='.'
    }
  }
  for (const i of [from,to]) {
    const key=({0:'q',7:'k',56:'Q',63:'K'})[i]
    if (key) rights=rights.replace(key,'')
  }
  b[from]='.'
  b[to]=promote ? (white ? promote : promote.toLowerCase()) : p
  return {
    board:b.join(''), rights, turn:opposite(s.turn), flipped:!!s.flipped,
    ep:pawn && Math.abs(to-from)===16 ? (from+to)/2 : -1, last:[from,to]
  }
}

export function legal(s) {
  const result=[]
  for (let from=0;from<64;from++) {
    if (color(s.board[from])!==s.turn) continue
    for (let to=0;to<64;to++) {
      if (!pseudo(s,from,to)) continue
      const next=move(s,{from,to})
      if (checked({...next,turn:s.turn})) continue
      if (s.board[from].toUpperCase()==='P' && (to<8 || to>=56)) {
        for (const promote of 'QRBN') result.push({from,to,promote})
      } else result.push({from,to})
    }
  }
  return result
}

function chess(root,api) {
  root.innerHTML=`<div class="br-board" role="group" aria-label="Chess board. Navigate with arrow keys, select with Enter."></div><div class="br-tools"><output aria-live="polite"></output>
    <button data-flip>Flip table</button><button data-reset>New game</button></div>`
  const board=root.querySelector('.br-board'), output=root.querySelector('output')
  const flipBtn=root.querySelector('[data-flip]'), reset=root.querySelector('[data-reset]')
  let state=tableStart(), options=[], selected=-1, promotion=[]
  let viewFlipped=seatViewsBlack(api)
  const squares=Array.from({length:64},(_,idx)=>{
    const tile=document.createElement('button')
    tile.type='button'
    tile.tabIndex=idx===52 ? 0 : -1
    tile.onfocus=()=>{
      for (const item of squares) item.tabIndex=item===tile ? 0 : -1
    }
    tile.onkeydown=e=>{
      if (!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(e.key)) return
      e.preventDefault()
      const x=idx%8,y=idx>>3
      const dx=Number(e.key==='ArrowRight')-Number(e.key==='ArrowLeft')
      const dy=Number(e.key==='ArrowDown')-Number(e.key==='ArrowUp')
      squares[8*clamp(y+dy,0,7)+clamp(x+dx,0,7)].focus()
    }
    tile.onclick=()=>choose(viewFlipped ? 63-idx : idx)
    board.append(tile)
    return tile
  })
  function activeGame(s=state) {
    return s.mode==='checkers' ? s.checkers : s.chess
  }
  function makeEntry(kind,mode,mv=null) {
    return {actor:actorName(api),at:Date.now(),kind,mode,move:mv}
  }
  function commit(nextState,entry) {
    const withHistory={...nextState,history:appendHistory(state.history,entry)}
    if (api.write('chess',withHistory)===false) {
      accept(normalizeTable(api.read('chess',tableStart())))
      return
    }
    if (state!==withHistory) accept(withHistory)
    api.recordGraph?.({fixture:'chess',...entry})
    api.sound('chess')
  }
  function draw() {
    viewFlipped=seatViewsBlack(api)
    const isCheckers=state.mode==='checkers'
    const game=activeGame()
    const side=game.turn==='w' ? 'White' : 'Black'
    board.setAttribute('aria-label',(isCheckers ? 'Checkers' : 'Chess')+' board. Navigate with arrow keys, select with Enter.')
    flipBtn.setAttribute('aria-label','Flip table to '+(isCheckers ? 'chess' : 'checkers'))
    flipBtn.setAttribute('aria-pressed',String(isCheckers))
    if (isCheckers) {
      const winner=checkersWinner(game)
      if (winner) output.textContent=(winner==='w' ? 'White' : 'Black')+' wins'
      else if ((game.chain ?? -1)>=0) output.textContent=side+' jump continues'
      else if (options.some(m=>m.capture!==undefined)) output.textContent=side+' to capture'
      else output.textContent=side+' to play'
    } else {
      const check=checked(game)
      output.textContent=options.length ? side+(check ? ' in check' : ' to play') :
        check ? 'Checkmate · '+(side==='White' ? 'Black' : 'White')+' wins' : 'Stalemate'
      if (promotion.length) {
        output.textContent='Promote '
        for (const m of promotion) {
          const btn=document.createElement('button')
          btn.type='button'
          btn.textContent=signs[glyph.indexOf(m.promote)]
          btn.setAttribute('aria-label',names[glyph.indexOf(m.promote)])
          btn.onclick=()=>commit({...state,chess:move(game,m)},makeEntry('move','chess',[m.from,m.to]))
          output.append(btn)
        }
      }
    }
    const check=isCheckers ? false : checked(game)
    squares.forEach((tile,index)=>{
      const i=viewFlipped ? 63-index : index
      const piece=game.board[i], empty=piece==='.'
      const target=options.some(m=>m.from===selected && m.to===i)
      if (isCheckers) {
        const light=checkerColor(piece)==='w', king=checkerKing(piece)
        const desc=empty ? 'empty' : (light ? 'White ' : 'Black ')+(king ? 'king' : 'man')
        tile.className=[
          darkSquare(i) ? 'dark' : '',
          empty ? '' : 'ck',
          light ? 'white' : '',
          king ? 'king' : '',
          Array.isArray(game.last) && game.last.includes(i) ? 'recent' : '',
          selected===i ? 'chosen' : '',
          target ? 'dest' : ''
        ].join(' ')
        tile.textContent=''
        tile.setAttribute('aria-label',square(i)+' '+desc+(target ? ' move here' : ''))
      } else {
        const light=color(piece)==='w'
        const desc=empty ? 'empty' : (light ? 'White ' : 'Black ')+names[glyph.indexOf(piece)%6]
        tile.className=[
          ((i>>3)+i)%2 ? 'dark' : '',
          light ? 'white' : '',
          Array.isArray(game.last) && game.last.includes(i) ? 'recent' : '',
          selected===i ? 'chosen' : '',
          check && piece===(game.turn==='w'?'K':'k') ? 'threatened' : '',
          target ? 'dest' : ''
        ].join(' ')
        tile.textContent=empty ? '' : signs[6+glyph.indexOf(piece)%6]+'\uFE0E'
        tile.setAttribute('aria-label',square(i)+' '+desc+(target ? ' move here' : ''))
      }
      tile.setAttribute('aria-pressed',String(i===selected))
      tile.dataset.coord=square(i)
    })
  }
  function accept(raw) {
    const next=normalizeTable(raw)
    if (state.mode!==next.mode && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
      board.animate?.([{transform:'perspective(750px) rotateX(-90deg)'},{transform:'perspective(750px) rotateX(0deg)'}],{duration:400,easing:'ease-out'})
    }
    state=next
    promotion=[]
    if (next.mode==='checkers') {
      options=checkersLegal(next.checkers)
      selected=(next.checkers.chain ?? -1)>=0 ? next.checkers.chain : -1
    } else {
      options=legal(next.chess)
      selected=-1
    }
    reset.textContent='New game'
    draw()
  }
  function choose(i) {
    reset.textContent='New game'
    if (state.mode==='checkers') {
      const game=state.checkers
      const mv=options.find(m=>m.from===selected && m.to===i)
      if (mv) {
        const nextGame=checkersMove(game,mv)
        return commit({...state,checkers:nextGame},makeEntry('move','checkers',[mv.from,mv.to]))
      }
      if ((game.chain ?? -1)>=0) selected=game.chain
      else selected=checkerColor(game.board[i])===game.turn && selected!==i ? i : -1
      draw()
      return
    }
    const game=state.chess
    promotion=options.filter(m=>m.from===selected && m.to===i)
    if (promotion.length===1) {
      const m=promotion[0]
      return commit({...state,chess:move(game,m)},makeEntry('move','chess',[m.from,m.to]))
    }
    if (!promotion.length) selected=color(game.board[i])===game.turn && selected!==i ? i : -1
    draw()
  }
  reset.onclick=()=>{
    if (reset.textContent==='Reset board?') {
      if (state.mode==='checkers') commit({...state,checkers:checkersStart()},makeEntry('reset','checkers',null))
      else commit({...state,chess:chessStart()},makeEntry('reset','chess',null))
    } else reset.textContent='Reset board?'
  }
  flipBtn.onclick=()=>{
    const nextMode=state.mode==='checkers' ? 'chess' : 'checkers'
    commit({...state,mode:nextMode},makeEntry('flip',nextMode,null))
  }
  const saved=api.read('chess',state)
  accept(saved ?? state)
  api.watch('chess',s=>{
    // A duplicate server echo must not reset a second player's next selection.
    if (!s) return accept(tableStart())
    const next=normalizeTable(s)
    const changed=next.mode!==state.mode ||
      next.chess.board!==state.chess.board || next.chess.turn!==state.chess.turn ||
      next.chess.rights!==state.chess.rights || next.chess.ep!==state.chess.ep ||
      next.checkers.board!==state.checkers.board || next.checkers.turn!==state.checkers.turn ||
      (next.checkers.chain ?? -1)!==(state.checkers.chain ?? -1)
    if (changed) accept(next)
  })
}

function fridge(root,api) {
  root.innerHTML=`<div class="br-kitchen"><button class="br-cold" aria-label="Refrigerator"><span class="br-door"></span></button></div>
    <div class="br-tools"><button data-toggle></button></div>`
  const front=root.querySelector('.br-cold'), toggle=root.querySelector('[data-toggle]')
  let open=false
  function accept(s) {
    if (typeof s?.open!=='boolean') return
    open=s.open
    front.setAttribute('aria-expanded',String(open))
    toggle.textContent=open ? 'Close fridge' : 'Open fridge'
  }
  front.onclick=toggle.onclick=()=>{
    const s={open:!open}
    if (api.write('fridge',s)===false) {
      accept(api.read('fridge',{open:false}))
      return
    }
    accept(s)
    api.sound('fridge')
  }
  accept({open:false})
  accept(api.read('fridge',{open:false}))
  api.watch('fridge',s=>accept(s??{open:false}))
}

export const CRT_PROPS = Object.freeze([
  Object.freeze({id:'outlet',x:34,y:98,w:47,h:68,label:'Wall outlet',text:'Two grounded slots. Empty.'}),
  Object.freeze({id:'cord',x:34,y:168,w:88,h:54,label:'Power cord',text:'Unplugged. The prongs lie beside the outlet.'}),
  Object.freeze({id:'trash',x:4,y:236,w:50,h:100,label:'Steel wastebasket',text:'Empty steel wastebasket.'}),
  Object.freeze({id:'monitor',x:156,y:12,w:248,h:172,label:'CRT monitor',text:'Dark glass. No power.'}),
  Object.freeze({id:'tower',x:124,y:194,w:313,h:74,label:'Cream desktop',text:'Cream desktop. Still unplugged.'}),
  Object.freeze({id:'desk',x:442,y:208,w:94,h:68,label:'Folding poker table',text:'Folding poker table. Slightly wobbly.'}),
  Object.freeze({id:'pad',x:438,y:284,w:95,h:97,label:'Mousepad',text:'Frayed foam mousepad.'}),
  Object.freeze({id:'chair',x:544,y:336,w:72,h:62,label:'Folding chair',text:'Cold metal folding chair.'})
])

function computer(root,api) {
  const hits=CRT_PROPS.map(p=>`<g role="button" tabindex="0" data-prop="${p.id}" aria-label="${p.label}"><rect x="${p.x}" y="${p.y}" width="${p.w}" height="${p.h}" fill="transparent" stroke="none"/></g>`).join('')
  root.innerHTML=`<div class="br-desk"><div class="br-monitor">
    <svg viewBox="0 0 620 398" role="group" aria-label="Dark CRT on its cream desktop. A loose plug lies beside a wall socket and a steel wastebasket.">
      <defs>
        <linearGradient id="br-phosphor" x2=".75" y2="1">
          <stop stop-color="#43504d"/><stop offset=".35" stop-color="#192827"/><stop offset="1" stop-color="#0d171a"/>
        </linearGradient>
        <linearGradient id="br-steel"><stop stop-color="#4c525a"/><stop offset=".3" stop-color="#b3b5b0"/><stop offset="1" stop-color="#3d4950"/></linearGradient>
      </defs>
      <path fill="#455456" d="M0 0H620V398H0Z"/>
      <path fill="#2b3338" d="M0 172H620V398H0Z"/>
      <path fill="#3b3630" d="M0 398L39 208H529L572 398Z"/>
      <path fill="#706759" d="M10 388L45 214H521L561 388Z"/>
      <path fill="none" stroke="#4f483e" stroke-width="5" d="M6 392L42 211H525L566 392Z"/>
      <path fill="none" stroke="#22272c" stroke-width="4" d="M554 398l4-34q4-20 26-22l32 4"/>
      <path fill="#3a4248" stroke="#151d22" stroke-width="2" d="M551 398l6-30q4-17 24-18h35v48Z"/>
      <path fill="none" stroke="#859096" stroke-width="2" d="M559 369q4-12 21-13h32"/>
      <g fill="#d6cfb8" stroke="#151d22" stroke-width="3">
        <rect x="39" y="103" width="37" height="60" rx="6"/>
        <path d="M53 115v9m9-9v9m-9 12v9m9-9v9"/>
        <path d="M8 248h42l-5 81q-16 10-32 0Z" fill="url(#br-steel)"/>
        <ellipse cx="29" cy="248" rx="21" ry="7" fill="#20292e" stroke="#bab8b3"/>
        <path fill="none" stroke-width="5" d="M199 182C120 142 141 227 74 183m290 31c112-62 94 61 122 86M130 261c-82-25-74 6-31 46"/>
        <path d="M77 173l-6 18-24-10 7-17Zm-26-5-12-5m8 14-12-5" fill="#333537"/>
        <rect x="124" y="194" width="313" height="74" rx="6" fill="#beb39d"/>
        <rect x="141" y="206" width="279" height="49" rx="2"/>
        <path d="M320 217h89v23h-89z" fill="#635c54"/>
        <path d="M331 225h65m-231-11v31m8-31v31m8-31v31m8-31v31m8-31v31m8-31v31m8-31v31m8-31v31"/>
        <rect x="270" y="222" width="11" height="11" rx="3" fill="#464941"/>
        <rect x="188" y="168" width="185" height="27" rx="7" fill="#968e7e"/>
        <rect x="156" y="12" width="248" height="172" rx="11"/>
        <rect x="172" y="25" width="216" height="134" rx="15" fill="#877f6c"/>
        <rect x="179" y="32" width="202" height="120" rx="17" fill="url(#br-phosphor)"/>
        <path fill="#ffffff12" stroke="none" d="M185 92V52q0-15 17-15h110z"/>
        <path d="M181 172h21m151-3v6m8-6v6m8-6v6m8-6v6"/>
        <rect x="438" y="284" width="95" height="97" rx="10" fill="#506e7a"/>
      </g>
      ${hits}
    </svg>
    <button class="br-mouse" aria-label="Ball mouse"></button></div><div class="br-keys"></div></div>
    <div class="br-tools"><button aria-pressed="false">Enlarge keyboard</button><output class="br-prop-note" aria-live="polite"></output></div>`
  const keys=root.querySelector('.br-keys')
  const note=root.querySelector('.br-prop-note')
  const rows=[
    'Esc F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12',
    '~ 1 2 3 4 5 6 7 8 9 0 - = ⌫',
    'Tab Q W E R T Y U I O P [ ] \\',
    "Caps A S D F G H J K L ; ' Enter",
    'Shift Z X C V B N M , . / Shift',
    'Ctrl Alt Space Alt Ctrl'
  ]
  for (const row of rows) {
    const strip=document.createElement('div')
    keys.append(strip)
    for (const name of row.split(' ')) {
      const btn=document.createElement('button')
      btn.type='button'
      btn.textContent=name
      btn.style.flexGrow=name==='Space' ? '8' : name.length>1 ? '1.45' : '1'
      strip.append(btn)
    }
  }
  const zoom=root.querySelector('.br-tools button')
  zoom.onclick=()=>{
    const large=keys.classList.toggle('br-large')
    zoom.setAttribute('aria-pressed',String(large))
    zoom.textContent=large ? 'Restore keyboard' : 'Enlarge keyboard'
  }
  root.querySelectorAll('.br-desk button').forEach(button=>{
    button.onclick=()=>{
      api.sound('key')
      if (!matchMedia('(prefers-reduced-motion: reduce)').matches)
        button.animate?.([{transform:'translateY(2px)'},{transform:'translateY(0)'}],120)
    }
  })
  const propsById=new Map(CRT_PROPS.map(p=>[p.id,p]))
  root.querySelectorAll('[data-prop]').forEach(target=>{
    const inspect=()=>{
      const prop=propsById.get(target.dataset?.prop??target.getAttribute?.('data-prop'))
      if (!prop) return
      note.textContent=prop.text
      api.sound('click')
    }
    target.onclick=inspect
    target.onkeydown=e=>{
      if (e.key!=='Enter' && e.key!==' ' && e.code!=='Space') return
      e.preventDefault()
      inspect()
    }
  })
}

export function backroom(kind,api) {
  const title=({pool:'Pool',chess:'Chess',fridge:'Fridge',crt:'Computer'})[kind]
  if (!title) return
  const panel=api.panel(title)
  const root=document.createElement('div')
  root.className='br-fixture br-'+kind
  panel.append(root)
  ;({pool,chess,fridge,crt:computer})[kind](root,api)
}
