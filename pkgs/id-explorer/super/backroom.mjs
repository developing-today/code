// The world owns movement, audio and synchronization. These are shared, scoreless fixtures.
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
  const p = [clamp(x,54,626),clamp(y,54,326)]
  if (holes.some(h=>dist(p,h)<17) || balls.some((b,i)=>b && i!==n && dist(p,b)<24)) return balls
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
    c.save()
    c.translate(...balls[0])
    c.rotate(angle)
    c.strokeStyle='#fffffd9a'
    c.setLineDash([5,6])
    c.beginPath()
    c.moveTo(16,0)
    c.lineTo(48+power*120,0)
    c.stroke()
    box(-165-28*power,-3,148,6,3,'#edbd81')
    box(-165-28*power,-3,60,6,3,'#38212c')
    box(-21-28*power,-3,5,6,1,'#76cfe0')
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
    <div class="br-tools"><button data-edit aria-pressed="false">Edit</button><button data-rack>Rack</button>
    <label>Power <input aria-label="Power" type="range" min="3" max="100" value="85"></label>
    <select aria-label="Ball" hidden></select><button data-hit>Strike</button></div>`
  const find=s=>root.querySelector(s)
  const el=find('canvas'), ctx=el.getContext('2d')
  const portrait=matchMedia('(max-width: 590px) and (orientation: portrait)')
  const hit=find('[data-hit]'), editButton=find('[data-edit]'), rackButton=find('[data-rack]')
  const range=find('input'), select=find('select')
  for (let i=0;i<16;i++) select.add(new Option(i ? 'Ball '+i : 'Cue',String(i)))
  let angle=0, edit=false, rolling=false, drag=null, activePointer=null, picked=-1, job=0, last=null
  let balls=rack().balls
  const hostWindow=globalThis.window
  const draw=(layout=balls,racking=false)=>drawPool(ctx,layout,angle,+range.value/100,edit,+select.value,rolling,racking)
  const finishDrag=()=>{
    drag=null
    activePointer=null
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
  portrait.addEventListener('change',orient)
  api.onClose(()=>portrait.removeEventListener('change',orient))
  const accept=(s,localFrames)=>{
    if (!validBalls(s?.balls) || s.id && last===s.id) return
    last=s.id
    finishDrag()
    cancelAnimationFrame(job)
    let frames=localFrames || []
    if (!localFrames && validBalls(s.shot?.from)) frames=shoot(s.shot.from,s.shot.angle,s.shot.power)
    if (s.racked) {
      frames=Array.from({length:44},(_,k)=>balls.map((b,i)=>{
        const to=s.balls[i]
        if (!to) return null
        return (b || tray(i)).map((v,j)=>to[j]+(v-to[j])*Math.max(0,1-(k+1)/34)**3)
      }))
    }
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) frames=[]
    balls=s.balls
    rolling=frames.length>1
    hit.disabled=rackButton.disabled=editButton.disabled=rolling
    const start=performance.now()
    const play=t=>{
      const frame=frames[Math.floor((t-start)*.06)]
      if (frame) { draw(frame,!!s.racked); job=requestAnimationFrame(play) }
      else { hit.disabled=rackButton.disabled=editButton.disabled=rolling=false; draw() }
    }
    play(start)
  }
  const saved=api.read('pool',rack())
  if (validBalls(saved?.balls)) { balls=saved.balls; last=saved.id }
  api.watch('pool',s=>accept(s??rack()))
  api.onClose(()=>{finishDrag();cancelAnimationFrame(job)})
  function save(s,frames) {
    s.id=crypto.randomUUID()
    accept(s,frames)
    if (api.write('pool',s)===false) accept(api.read('pool',rack()))
  }
  function strike() {
    if (rolling || edit || !balls[0]) return
    api.sound('pool')
    const power=+range.value/100
    const frames=shoot(balls,angle,power)
    save({balls:frames.at(-1),shot:{from:balls,angle,power}},frames)
  }
  function relocate(x,y,commit) {
    const next=place(balls,+select.value,x,y)
    if (commit && next!==balls) save({balls:next})
    else draw(next)
  }
  editButton.onclick=()=>{
    edit=!edit
    editButton.textContent=edit ? 'Done' : 'Edit'
    editButton.setAttribute('aria-pressed',String(edit))
    hit.hidden=range.parentNode.hidden=edit
    select.hidden=!edit
    draw()
  }
  rackButton.onclick=()=>{ if (!rolling) save({...rack(),racked:true}) }
  range.oninput=select.onchange=()=>{ if (!rolling) draw() }
  hit.onclick=strike
  function point(e) {
    const rect=el.getBoundingClientRect()
    return tablePoint((e.clientX-rect.left)/rect.width,(e.clientY-rect.top)/rect.height,portrait.matches)
  }
  el.oncontextmenu=e=>e.preventDefault()
  el.onpointerdown=e=>{
    if (rolling || drag || !e.isPrimary || e.button!==0) return
    activePointer=e.pointerId
    hostWindow?.addEventListener?.('pointerup',onWindowUp)
    hostWindow?.addEventListener?.('pointercancel',onWindowCancel)
    hostWindow?.addEventListener?.('blur',onWindowCancel)
    try { el.setPointerCapture(e.pointerId) } catch {}
    const p=point(e)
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
    if (!e.isPrimary || !drag || rolling || (activePointer!==null && e.pointerId!==activePointer)) return
    if (e.buttons===0) { finishDrag(); draw(); return }
    const p=point(e)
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
    if (!drag || !e.isPrimary || (activePointer!==null && e.pointerId!==activePointer)) return
    const p=point(e)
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
    if (!e || activePointer===null || e.pointerId===activePointer) {
      finishDrag()
      if (!rolling) draw()
    }
  }
  el.onkeydown=e=>{
    if (rolling || (!e.key.startsWith('Arrow') && e.code!=='Space')) return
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

function validGame(s) {
  return typeof s?.board==='string' && /^[.KQRBNPkqrbnp]{64}$/.test(s.board) &&
    s.board.split('K').length===2 && s.board.split('k').length===2 &&
    (s.turn==='w'||s.turn==='b') && typeof s.rights==='string' && /^K?Q?k?q?$/.test(s.rights) &&
    Number.isInteger(s.ep) && s.ep>=-1 && s.ep<64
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
  const reset=root.querySelector('[data-reset]')
  let state=chessStart(), options=[], selected=-1, promotion=[]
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
    tile.onclick=()=>choose(state.flipped ? 63-idx : idx)
    board.append(tile)
    return tile
  })
  function draw() {
    const side=state.turn==='w' ? 'White' : 'Black'
    const check=checked(state)
    output.textContent=options.length ? side+(check ? ' in check' : ' to play') :
      check ? 'Checkmate · '+(side==='White' ? 'Black' : 'White')+' wins' : 'Stalemate'
    if (promotion.length) {
      output.textContent='Promote '
      for (const m of promotion) {
        const btn=document.createElement('button')
        btn.textContent=signs[glyph.indexOf(m.promote)]
        btn.setAttribute('aria-label',names[glyph.indexOf(m.promote)])
        btn.onclick=()=>save(move(state,m))
        output.append(btn)
      }
    }
    squares.forEach((tile,index)=>{
      const i=state.flipped ? 63-index : index
      const piece=state.board[i], empty=piece==='.', light=color(piece)==='w'
      const desc=empty ? 'empty' : (light ? 'White ' : 'Black ')+names[glyph.indexOf(piece)%6]
      const target=options.some(m=>m.from===selected && m.to===i)
      tile.className=[
        ((i>>3)+i)%2 ? 'dark' : '',
        light ? 'white' : '',
        Array.isArray(state.last) && state.last.includes(i) ? 'recent' : '',
        selected===i ? 'chosen' : '',
        check && piece===(state.turn==='w'?'K':'k') ? 'threatened' : '',
        target ? 'dest' : ''
      ].join(' ')
      tile.textContent=empty ? '' : signs[6+glyph.indexOf(piece)%6]+'\uFE0E'
      tile.setAttribute('aria-label',square(i)+' '+desc+(target ? ' move here' : ''))
      tile.setAttribute('aria-pressed',String(i===selected))
      tile.dataset.coord=square(i)
    })
  }
  function accept(s) {
    if (!validGame(s)) return
    if (state.flipped!==!!s.flipped && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
      board.animate?.([{transform:'perspective(750px) rotateX(-90deg)'},{transform:'perspective(750px) rotateX(0deg)'}],{duration:400,easing:'ease-out'})
    }
    state=s
    selected=-1
    promotion=[]
    options=legal(s)
    reset.textContent='New game'
    draw()
  }
  function save(s) {
    if (api.write('chess',s)===false) {
      accept(api.read('chess',chessStart()))
      return
    }
    if (state!==s) accept(s)
    api.sound('chess')
  }
  function choose(i) {
    reset.textContent='New game'
    promotion=options.filter(m=>m.from===selected && m.to===i)
    if (promotion.length===1) return save(move(state,promotion[0]))
    if (!promotion.length) selected=color(state.board[i])===state.turn && selected!==i ? i : -1
    draw()
  }
  reset.onclick=()=>{
    if (reset.textContent==='Reset board?') save({...chessStart(),flipped:state.flipped})
    else reset.textContent='Reset board?'
  }
  root.querySelector('[data-flip]').onclick=()=>save({...state,flipped:!state.flipped})
  const saved=api.read('chess',state)
  accept(validGame(saved) ? saved : state)
  api.watch('chess',s=>{
    // A duplicate server echo must not reset a second player's next selection.
    if (!s) return accept(chessStart())
    if (state.board!==s.board || state.turn!==s.turn || state.flipped!==s.flipped ||
        state.rights!==s.rights || state.ep!==s.ep) accept(s)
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
  Object.freeze({id:'trash',x:542,y:160,w:74,h:102,label:'Steel wastebasket',text:'Empty steel wastebasket.'}),
  Object.freeze({id:'monitor',x:156,y:12,w:248,h:172,label:'CRT monitor',text:'Dark glass. No power.'}),
  Object.freeze({id:'tower',x:124,y:194,w:313,h:74,label:'Desktop tower',text:'Cream tower. Still unplugged.'}),
  Object.freeze({id:'desk',x:442,y:208,w:94,h:68,label:'Folding poker table',text:'Folding poker table. Slightly wobbly.'}),
  Object.freeze({id:'pad',x:438,y:284,w:95,h:97,label:'Mousepad',text:'Frayed foam mousepad.'}),
  Object.freeze({id:'chair',x:544,y:336,w:72,h:62,label:'Folding chair',text:'Cold metal folding chair.'})
])

function computer(root,api) {
  const hits=CRT_PROPS.map(p=>`<g role="button" tabindex="0" data-prop="${p.id}" aria-label="${p.label}"><rect x="${p.x}" y="${p.y}" width="${p.w}" height="${p.h}" fill="transparent" stroke="none"/></g>`).join('')
  root.innerHTML=`<div class="br-desk"><div class="br-monitor">
    <svg viewBox="0 0 620 398" role="img" aria-label="Dark CRT on its cream desktop tower. A loose plug lies beside a wall socket and a steel wastebasket.">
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
        <path d="M546 172h67l-8 81q-26 14-49 0Z" fill="url(#br-steel)"/>
        <ellipse cx="580" cy="172" rx="34" ry="10" fill="#20292e" stroke="#bab8b3"/>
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

const style=`
.br-fixture{width:100%;max-width:740px;margin:auto;container-type:inline-size;color:#ffefd5}
.br-fixture [hidden]{display:none!important}
.br-fixture canvas{display:block;position:static;width:100%;height:auto;max-height:60dvh;max-width:96dvh;aspect-ratio:680/424;touch-action:none;cursor:crosshair;margin:auto}
.br-fixture canvas.br-tall{width:min(100%,calc((95dvh - 212px) * .623529));max-width:100%;max-height:none;aspect-ratio:424/680}
.br-tools{display:flex;align-items:center;justify-content:center;flex-wrap:wrap;gap:8px;padding:12px 0 4px}
.br-tools button,.br-tools select{background:#273b44;color:#ffefd5;font:600 14px system-ui;border:1px solid #57717b;border-radius:10px;padding:8px 13px;min-height:42px}
.br-tools button[aria-pressed=true],.br-tools [data-hit]{background:#94e4c7;color:#122c33}
.br-tools button:disabled{opacity:.5}
.br-tools label,.br-tools output{font:600 14px system-ui;color:inherit;display:flex;gap:5px;align-items:center;flex-wrap:wrap;justify-content:center}
.br-tools output button{min-width:44px;font-size:19px;padding:6px}
.br-tools input{width:clamp(108px,20cqw,150px);padding:0;height:44px;accent-color:#94e4c7;touch-action:none}
.br-fixture button{cursor:pointer;touch-action:manipulation}
.br-board{display:grid;grid-template-columns:repeat(8,1fr);width:min(100%,60dvh);margin:auto;outline:4px solid #805143;box-shadow:0 6px 20px #140f1259}
.br-board button{border:0;border-radius:0;color:#1d262b;position:relative;display:grid;place-items:center;text-shadow:0 1px #facb8a;aspect-ratio:1;width:100%;min-width:0;min-height:0;background:#f4d6a5;padding:0;line-height:1;font: min(9cqw,5.5dvh)/1 'DejaVu Sans','Segoe UI Symbol',serif;box-shadow:none}
.br-board .dark{background:#9c6250}
.br-board .white{color:#fff9de;text-shadow:1px 1px 2px #26191b,-1px -1px 1px #523c38}
.br-board .recent{box-shadow:inset 0 0 0 3px #e9bc58}
.br-board .chosen{background:#67bb98}
.br-board .threatened{background:#dc5d4e;box-shadow:inset 0 0 0 3px #ffbea5}
.br-board .dest:after{content:'';position:absolute;inset:12%;border-radius:50%;border:3px solid #137867;background:#53ceae3d}
.br-board button:focus-visible,.br-board button:hover{z-index:1;outline:2px solid #92fbe5}
.br-kitchen{display:grid;place-items:center;height:min(105cqw,51dvh);background:repeating-linear-gradient(0deg,#36464b 0 3px,#4d5b5b 3px 43px);overflow:hidden;border-radius:14px}
.br-kitchen button.br-cold{position:relative;min-height:0;width:min(41cqw,21dvh);aspect-ratio:.53;border:7px solid #b4bdae;border-radius:12px;padding:0;perspective:600px;background:repeating-linear-gradient(#cdd7cf,#effff3 22%,#889c9b 22%,#8ca6a2 24%);box-shadow:inset 0 0 18px #667572,4px 8px 16px #121b1c99}
.br-cold[aria-expanded=true]{box-shadow:inset 0 0 18px #e4fbdd,0 0 64px #e1fce379!important}
.br-door{position:absolute;inset:-6px;background:linear-gradient(105deg,#f2ebe0,#b1b6a7);transform-origin:right;border-radius:10px;box-shadow:inset 0 0 0 2px #899489}
.br-door:after{content:'';position:absolute;top:28%;left:10%;height:24%;width:6%;background:linear-gradient(90deg,#59626a,#eee,#525c62);border-radius:5px;box-shadow:2px 3px 3px #46535b69}
.br-cold[aria-expanded=true] .br-door{transform:rotateY(110deg)}
@media(prefers-reduced-motion:no-preference){.br-door{transition:transform .55s}}
.br-desk,.br-monitor{position:relative;isolation:isolate}
.br-desk svg{display:block;width:100%;border-radius:12px}
.br-keys{position:absolute;top:71%;bottom:3%;left:9%;width:58%;padding:1%;background:#cfc3a8;border:2px solid #2c2524;display:grid;grid-template-rows:repeat(6,1fr);box-shadow:0 4px #392f29}
.br-keys>div{display:flex;min-height:0}
.br-keys.br-large{position:relative;inset:auto;width:auto;overflow:auto;margin-top:8px}
.br-keys.br-large>div{width:max(620px,100%);height:42px}
.br-keys.br-large button{font-size:12px;touch-action:auto}
.br-keys button,.br-desk .br-mouse{padding:0;min-width:0;min-height:0;flex-basis:0;border-radius:2px;border:1px solid #887f6c;background:#e7daba;color:#2e2d27;font:bold 1.26cqw monospace;box-shadow:inset 0 -2px #b4a790}
.br-keys button:first-child,.br-keys button:last-child{background:#b7af9a}
.br-desk .br-mouse{position:absolute;top:76%;left:75%;width:7%;height:15%;border-radius:26%;background:linear-gradient(90deg,#ada291,#f1e8d5);border:2px solid #4e4942}
.br-mouse:after{content:'';position:absolute;inset:0 48% 68% 0;border-right:1px solid #50433a;border-bottom:1px solid #50433a}
.br-desk button:active{transform:translateY(2px);box-shadow:inset 0 2px #635b51}
.br-desk [data-prop]{cursor:pointer;touch-action:manipulation;outline:none}
.br-desk [data-prop]:focus-visible rect{stroke:#94e4c7;stroke-width:2;stroke-dasharray:5 3}
.br-prop-note{flex-basis:100%;min-height:1.4em;color:#cfe7e0;font-weight:500}
@container (max-width:440px){
  .br-pool .br-tools label{width:100%;order:-1}
  .br-pool .br-tools input{width:70%}
  .br-pool .br-tools button{flex:1;min-height:44px}
  .br-pool .br-tools select{flex:1;font-size:16px}
  .br-chess .br-tools output{width:100%}
}
@media (orientation:landscape) and (max-height:520px){
  .br-pool,.br-chess{display:grid;grid-template-columns:minmax(0,1fr) minmax(130px,24%);align-items:center;gap:12px}
  .br-pool canvas{width:min(100%,calc((95dvh - 94px) * 1.6037));max-width:none;max-height:none}
  .br-chess .br-board{width:min(100%,95dvh - 98px)}
  .br-pool .br-tools,.br-chess .br-tools{padding:0;gap:6px}
  .br-pool .br-tools label{width:100%}
  .br-pool .br-tools button{flex:1;padding:7px 8px}
}
`

export function backroom(kind,api) {
  const title=({pool:'Pool',chess:'Chess',fridge:'Fridge',crt:'Computer'})[kind]
  if (!title) return
  const panel=api.panel(title)
  const css=document.createElement('style'), root=document.createElement('div')
  css.textContent=style
  root.className='br-fixture br-'+kind
  panel.append(css,root)
  ;({pool,chess,fridge,crt:computer})[kind](root,api)
}
