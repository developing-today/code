import {test} from 'node:test'
import assert from 'node:assert/strict'
import {
  rack,place,shoot,raycastAim,createPoolAnimator,challengeStart,challengeShot,
  chessStart,move,legal,
  checkersStart,checkersLegal,checkersMove,checkersWinner,validCheckers,
  tableStart,normalizeTable,seatViewsBlack,TABLE_HISTORY_MAX,
  tablePoint,pickBall
} from './backroom.mjs'
import {tableTransition} from './table-authority.mjs'

test('Touch oracle • portrait and landscape select the same balls, including overlapping touch targets and the tray',()=>{
  const {balls}=rack()
  for (const [i,[x,y]] of balls.entries()) {
    assert.equal(pickBall(balls,tablePoint(x/680,y/424,false)),i)
    assert.equal(pickBall(balls,tablePoint(1-y/424,x/680,true)),i)
  }
  const [x,y]=balls[1]
  assert.equal(pickBall(balls,[x+14,y-9]),2)
  balls[4]=null
  assert.equal(pickBall(balls,[228,397]),4)
  assert.equal(pickBall(balls,[300,235]),-1)
})

test('rack oracle • 15 separated balls in five rows, eight at the centre and immutable edit rejection',()=>{
  const {balls}=rack()
  assert.deepEqual([470,491,512,533,554].map(x=>balls.filter(b=>b[0]===x).length),[1,2,3,4,5])
  assert.deepEqual(balls[8],[512,190])
  for (let i=0;i<16;i++) for (const b of balls.slice(0,i)) {
    assert.ok(Math.hypot(b[0]-balls[i][0],b[1]-balls[i][1])>=24)
  }
  assert.equal(place(balls,1,190,190),balls)
  assert.equal(place(balls,0,54,54),balls)
  assert.deepEqual(place(balls,3,101,151)[3],[101,151])
  assert.deepEqual(rack().balls,balls)
})

test('pool physics oracle • direct impact transfers momentum, rail reverses travel and scratches respot',()=>{
  const lone=[[190,190],...Array(15).fill(null)]
  const impact=shoot(place(lone,1,240,190),0,.39).at(-1)
  assert.ok(impact[0][0]<220 && impact[1][0]>340)
  const bounce=shoot(lone,Math.PI,.5)
  // 120 Hz physics, 60 Hz frames. Impact may fall between two rendered
  // snapshots. At power .5 the cue can travel at most 4 px in one substep.
  const xs=bounce.map(frame=>frame[0][0])
  const turn=xs.indexOf(Math.min(...xs))
  assert.ok(xs[turn]>=54 && xs[turn]<=58)
  assert.ok(xs[turn-1]>xs[turn] && xs[turn+1]>xs[turn])
  assert.ok(bounce.at(-1)[0][0]>100)
  const scratch=shoot(place(lone,0,340,120),-Math.PI/2,.5)
  assert.ok(scratch.some(frame=>!frame[0]))
  assert.deepEqual(scratch.at(-1)[0],[190,190])
  const crowded=[[340,120],...Array.from({length:15},(_,i)=>[202.5+i*25,190])]
  assert.deepEqual(shoot(crowded,-Math.PI/2,.5).at(-1)[0],[190,140])
  const pocket=shoot(place(place(lone,0,340,190),1,340,120),-Math.PI/2,.6)
  assert.equal(pocket.at(-1)[1],null)
})

test('shot invariant oracle • bounded finite snapshots, identical replay and under 8 KiB across angles',()=>{
  const {balls}=rack()
  for (let i=0;i<20;i++) {
    const angle=i*Math.PI/10, power=1-i/40
    const frames=shoot(balls,angle,power)
    const end=frames.at(-1)
    assert.deepEqual(end,shoot(balls,angle,power).at(-1))
    assert.ok(end[0])
    assert.ok(frames.length<=273)
    for (const frame of frames) for (const b of frame) {
      if (b) assert.ok(b[0]>=54 && b[0]<=626 && b[1]>=54 && b[1]<=326)
    }
    const payload={balls:end,shot:{from:balls,angle,power}}
    assert.ok(Buffer.byteLength(JSON.stringify(payload))<8192)
    assert.deepEqual(JSON.parse(JSON.stringify(payload)).balls,end)
  }
})

function perft(s,n) {
  if (!n) return 1
  return legal(s).reduce((sum,m)=>sum+perft(move(s,m),n-1),0)
}
function play(moves) {
  return moves.reduce((s,[from,to])=>{
    const m=legal(s).find(m=>m.from===from && m.to===to)
    assert.ok(m,'missing legal move '+from+' to '+to)
    return move(s,m)
  },chessStart())
}
test('chess oracle • standard starting-position perft and no orientation dependency',()=>{
  const s=chessStart()
  assert.deepEqual([1,2,3].map(n=>perft(s,n)),[20,400,8902])
  assert.deepEqual(legal({...s,flipped:true}),legal(s))
})

test('chess oracle • fool’s mate has zero replies and en passant removes the passed pawn',()=>{
  const mate=play([[53,45],[12,28],[54,38],[3,39]])
  assert.deepEqual(legal(mate),[])
  const ep=play([[52,36],[8,16],[36,28],[11,27],[28,19]])
  assert.equal(ep.board[27],'.')
  assert.equal(ep.board[19],'P')
  assert.equal(ep.ep,-1)
})

test('chess oracle • castling moves both pieces, cannot cross check, promotion has four choices',()=>{
  const castle=play([[52,36],[12,28],[62,45],[1,18],[61,34],[6,21],[60,62]])
  assert.equal(castle.board.slice(60),'.RK.')
  assert.equal(castle.rights,'kq')
  const b=Array(64).fill('.')
  Object.assign(b,{0:'k',5:'r',8:'.',10:'P',60:'K',63:'R'})
  const moves=legal({...chessStart(),board:b.join(''),rights:'K'})
  assert.ok(!moves.some(m=>m.from===60 && m.to===62))
  assert.deepEqual(moves.filter(m=>m.from===10).map(m=>m.promote),['Q','R','B','N'])
})

import {readFileSync} from 'node:fs'
import {CRT_PROPS,backroom} from './backroom.mjs'
import {floor} from './floor.mjs'
import {movement,near,gap} from './play.mjs'

function rng(seed) {
  let a=seed>>>0
  return ()=>{
    a=(a+0x6d2b79f5)>>>0
    let t=Math.imul(a^a>>>15,1|a)
    t=(t+Math.imul(t^t>>>7,61|t))^t
    return ((t^t>>>14)>>>0)/4294967296
  }
}

test('ORA-BR-CRT • eight disjoint SVG prop hit targets inspect outside <svg>, keep 72 .br-desk buttons and never boot or write',t=>{
  const expected=['outlet','cord','trash','monitor','tower','desk','pad','chair']
  assert.deepEqual(CRT_PROPS.map(p=>p.id),expected)
  const keysBox={x:620*.09,y:398*.71,w:620*.58,h:398*.26}
  const overlaps=(a,b)=>a.x<b.x+b.w&&a.x+a.w>b.x&&a.y<b.y+b.h&&a.y+a.h>b.y
  for(const [i,p] of CRT_PROPS.entries()){
    assert.ok(p.x>=0&&p.y>=0&&p.x+p.w<=620&&p.y+p.h<=398,p.id+' outside viewBox')
    assert.equal(overlaps(p,keysBox),false,p.id+' overlaps .br-keys')
    assert.ok(p.text.length>0&&!/boot|tutorial|how to|click here|score/i.test(p.text),p.id+' copy')
    for(let j=0;j<i;j++) assert.equal(overlaps(p,CRT_PROPS[j]),false,p.id+' overlaps '+CRT_PROPS[j].id)
  }
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const makeEl=tag=>({
    tagName:tag.toUpperCase(),
    children:[],
    style:{},
    textContent:'',
    append(...els){this.children.push(...els)},
    classList:{toggle:()=>true},
    setAttribute(){}
  })
  const propEls=CRT_PROPS.map(p=>({dataset:{prop:p.id},getAttribute:k=>k==='data-prop'?p.id:null}))
  const note={textContent:''},zoom={textContent:'Enlarge keyboard',setAttribute(){}}
  const keys=makeEl('div')
  const collectButtons=node=>node.children.flatMap(ch=>ch.tagName==='BUTTON'?[ch]:collectButtons(ch))
  let lastDeskButtons=[]
  const root={
    _html:'',
    set innerHTML(v){this._html=v},
    get innerHTML(){return this._html},
    querySelector(s){
      if(s==='.br-keys')return keys
      if(s==='.br-prop-note')return note
      if(s==='.br-tools button')return zoom
      return null
    },
    querySelectorAll(s){
      if(s==='.br-desk button'){
        const mouseCount=(this._html.match(/<button class="br-mouse"/g)||[]).length
        lastDeskButtons=[...collectButtons(keys),...Array.from({length:mouseCount},()=>makeEl('button'))]
        return lastDeskButtons
      }
      if(s==='[data-prop]')return propEls
      return []
    }
  }
  const panel={append(){}}
  const sounds=[],writes=[]
  let firstRoot=true
  Object.defineProperty(globalThis,'document',{value:{createElement:tag=>tag==='div'&&firstRoot?(firstRoot=false,root):makeEl(tag)},configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:true}),configurable:true})
  t.after(()=>{
    if(oldDoc)Object.defineProperty(globalThis,'document',oldDoc);else delete globalThis.document
    if(oldMM)Object.defineProperty(globalThis,'matchMedia',oldMM);else delete globalThis.matchMedia
  })
  backroom('crt',{panel:()=>panel,sound:s=>sounds.push(s),write:(...a)=>writes.push(a)})
  const svgStart=root.innerHTML.indexOf('<svg'),svgEnd=root.innerHTML.indexOf('</svg>')+6
  const svgBefore=root.innerHTML.slice(svgStart,svgEnd)
  assert.ok(svgStart>=0&&svgEnd>svgStart)
  assert.equal((svgBefore.match(/<button\b/g)||[]).length,0,'no <button> inside <svg>')
  assert.equal((svgBefore.match(/role="button"/g)||[]).length,8)
  assert.ok(root.innerHTML.indexOf('class="br-prop-note"')>svgEnd,'<output> must live outside <svg>')
  assert.equal((root.innerHTML.match(/<button class="br-mouse"/g)||[]).length,1)
  const realKeyButtons=collectButtons(keys)
  assert.equal(realKeyButtons.length,71,'real appended keyboard buttons in .br-keys')
  assert.equal(lastDeskButtons.length,72,'71 keyboard buttons + 1 .br-mouse button')
  assert.ok(lastDeskButtons.every(b=>typeof b.onclick==='function'))
  // Trigger pointer click on outlet and Enter/Space keyboard activation on cord & trash.
  propEls[0].onclick()
  assert.equal(note.textContent,CRT_PROPS[0].text)
  let prevented=0
  propEls[1].onkeydown({key:'Enter',preventDefault(){prevented++}})
  assert.equal(note.textContent,CRT_PROPS[1].text)
  propEls[2].onkeydown({key:' ',preventDefault(){prevented++}})
  assert.equal(note.textContent,CRT_PROPS[2].text)
  propEls[3].onkeydown({key:'ArrowDown',preventDefault(){prevented++}})
  assert.equal(note.textContent,CRT_PROPS[2].text,'unrelated key ignored')
  assert.equal(prevented,2)
  assert.deepEqual(sounds,['click','click','click'])
  assert.deepEqual(writes,[])
  assert.equal(root.innerHTML.slice(svgStart,svgEnd),svgBefore,'<svg> markup invariant')
  assert.doesNotMatch(root.innerHTML,/C:\\>|MS-DOS|BIOS|Welcome to/i)
})

test('ORA-BR-POOL-POINTER • F7 throwing setPointerCapture + outside release clears drag via window listeners and prevents unintended shots',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldOpt=Object.getOwnPropertyDescriptor(globalThis,'Option')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const winListeners=new Map()
  const addWin=(ev,fn)=>{if(!winListeners.has(ev))winListeners.set(ev,new Set());winListeners.get(ev).add(fn)}
  const rmWin=(ev,fn)=>{winListeners.get(ev)?.delete(fn)}
  const fireWin=(ev,e)=>{for(const fn of [...(winListeners.get(ev)||[])])fn(e)}
  const captureCalls=[]
  const ctx=new Proxy({canvas:{width:1360,height:848},createRadialGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
  const canvas={
    width:1360,height:848,classList:{toggle(){}},
    getContext:()=>ctx,
    getBoundingClientRect:()=>({left:0,top:0,width:680,height:424}),
    setPointerCapture(id){captureCalls.push(id);throw Error('NotFoundError')}
  }
  const bySel={
    canvas,
    '[data-hit]':{disabled:false,hidden:false},
    '[data-edit]':{disabled:false,textContent:'Edit',setAttribute(){}},
    '[data-rack]':{disabled:false},
    '[data-challenge]':{disabled:false},
    '[data-status]':{textContent:''},
    input:{value:'85',parentNode:{hidden:false}},
    select:{value:'0',hidden:true,add(){}}
  }
  const root={innerHTML:'',className:'',querySelector:s=>bySel[s]}
  const closers=[],writes=[]
  Object.defineProperty(globalThis,'document',{value:{createElement:tag=>tag==='div'?root:{textContent:''}},configurable:true})
  Object.defineProperty(globalThis,'window',{value:{addEventListener:addWin,removeEventListener:rmWin},configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:false,addEventListener(){},removeEventListener(){}}),configurable:true})
  Object.defineProperty(globalThis,'Option',{value:function(label,value){this.label=label;this.value=value},configurable:true})
  const rafQueue=[]
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:cb=>{rafQueue.push(cb);return rafQueue.length},configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const fn of closers)fn()
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['Option',oldOpt],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })
  backroom('pool',{
    panel:()=>({append(){}}),
    read:()=>rack(),
    write:(k,v)=>{writes.push([k,v]);return true},
    watch(){},
    sound(){},
    onClose:fn=>closers.push(fn)
  })
  // Drag with throwing setPointerCapture, release outside canvas (window pointerup), then stationary click.
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:2,clientX:190,clientY:190,buttons:1})
  assert.deepEqual(captureCalls,[2])
  assert.equal(winListeners.get('pointerup')?.size,1,'window pointerup listener attached during drag')
  canvas.onpointermove({isPrimary:true,pointerId:2,clientX:120,clientY:190,buttons:1})
  fireWin('pointerup',{type:'pointerup',isPrimary:true,pointerId:2})
  assert.equal(winListeners.get('pointerup')?.size,0,'outside pointerup must fire and clean up drag listeners')
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:3,clientX:250,clientY:190,buttons:1})
  canvas.onpointerup({isPrimary:true,pointerId:3,clientX:250,clientY:190})
  assert.equal(writes.length,0,'outside release must clear drag so next stationary click does not shoot')
  // A fresh drag shot after outside release must still work (proving drag was not left stuck on pointerId 2).
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:3,clientX:250,clientY:190,buttons:1})
  canvas.onpointerup({isPrimary:true,pointerId:3,clientX:200,clientY:190})
  assert.equal(writes.length,1,'new drag after outside release shoots normally')
  let rafTime=0
  while(rafQueue.length) rafQueue.shift()(rafTime+=10000)
  // buttons===0 on pointermove also clears drag cleanly.
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:4,clientX:190,clientY:190,buttons:1})
  assert.equal(winListeners.get('pointerup')?.size,1,'window pointerup attached for pointer 4')
  canvas.onpointermove({isPrimary:true,pointerId:4,clientX:120,clientY:190,buttons:0})
  assert.equal(winListeners.get('pointerup')?.size,0,'buttons===0 must clean up drag listeners')
  canvas.onpointerup({isPrimary:true,pointerId:4,clientX:120,clientY:190})
  assert.equal(writes.length,1,'buttons===0 must cancel drag before pointerup')
  // R2-3: A different primary pointer lifting must NOT clear the active drag on pointer 7.
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:7,clientX:190,clientY:190,buttons:1})
  assert.equal(winListeners.get('pointerup')?.size,1,'window pointerup attached for pointer 7')
  fireWin('pointerup',{type:'pointerup',isPrimary:true,pointerId:99})
  assert.equal(winListeners.get('pointerup')?.size,1,'different primary pointerup must not cancel active drag')
  canvas.onpointerup({isPrimary:true,pointerId:7,clientX:120,clientY:190})
  assert.equal(writes.length,2,'active drag on pointer 7 completes normally after unrelated primary pointerup')
  assert.equal(winListeners.get('pointerup')?.size,0)
  while(rafQueue.length) rafQueue.shift()(rafTime+=10000)
  // Listener cleanup on close.
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:5,clientX:190,clientY:190,buttons:1})
  assert.equal(winListeners.get('pointerup')?.size,1,'window pointerup attached for pointer 5')
  for(const fn of closers.splice(0))fn()
  for(const set of winListeners.values()) assert.equal(set.size,0,'window listeners cleaned up on close')
})

test('ORA-BR-POOL-CHALLENGE • social table stays scoreless by default; opt-in challenge scores pocketed balls, scratches and the clear',()=>{
  const r=rack()
  assert.equal('score' in r,false)
  assert.equal('rank' in r,false)
  assert.equal('leaderboard' in r,false)
  // Pocket one ball: +100, one shot counted.
  const lone=[[190,190],...Array(15).fill(null)]
  const before=place(place(lone,0,340,190),1,340,120)
  let c=challengeShot(challengeStart(),before,shoot(before,-Math.PI/2,.6))
  assert.deepEqual([c.shots,c.pocketed,c.score,c.over],[1,1,100,false])
  // Scratch: -50.
  const scratchBefore=place(lone,0,340,120)
  c=challengeShot(c,scratchBefore,shoot(scratchBefore,-Math.PI/2,.5))
  assert.deepEqual([c.shots,c.scratches,c.score],[2,1,50])
  // Clearing the last ball ends the challenge with the clear bonus and a rating.
  const almost={shots:11,score:1400,pocketed:14,scratches:0,over:false,cleared:false,rating:''}
  c=challengeShot(almost,before,shoot(before,-Math.PI/2,.6))
  assert.deepEqual([c.over,c.cleared,c.rating],[true,true,'S'])
  assert.equal(c.score,1400+100+500-120)
  // Shot limit ends an uncleared challenge; further shots do not count.
  const late={shots:19,score:0,pocketed:3,scratches:0,over:false,cleared:false,rating:''}
  c=challengeShot(late,scratchBefore,shoot(scratchBefore,0,.3))
  assert.deepEqual([c.over,c.cleared,c.rating],[true,false,'D'])
  assert.equal(challengeShot(c,before,shoot(before,-Math.PI/2,.6)),c)
})

test('ORA-BR-SEAT-ROUTE • #27771 collisions stop south from north chair and west aisle connects all seats to sink and fridge',()=>{
  const world=floor({catalog:[],read:(_,f)=>f,night:()=>false})
  const solid=world.objects.filter(o=>o.solid)
  const simApi={read:(_,f)=>f,sound(){}}
  const stepTo=(p,tx,ty)=>{
    const ctrl=movement(p,simApi)
    const dt=1/60
    for(let i=0;i<360;i++){
      const dx=tx-p.x,dy=ty-p.y,d=Math.hypot(dx,dy)
      if(d<4)break
      const ox=p.x,oy=p.y
      ctrl.step(dt,{x:dx/d,y:dy/d,fast:false},world.objects)
      if(Math.hypot(p.x-ox,p.y-oy)<.05)break
    }
    return p
  }
  // Confirm #27771 physics: moving straight south from x=507, y=1468 hits the chess table near y=1490.
  const blocked=stepTo({x:507,y:1468,drunk:0,jump:0},507,1600)
  assert.ok(blocked.y>=1485&&blocked.y<=1495,'expected chess collision near y=1490, got '+blocked.y)
  const seats=[
    ['pool',{x:407,y:1310}],
    ['chess-N',{x:550,y:1468}],
    ['chess-S',{x:550,y:1612}],
    ['crt',{x:730,y:936}]
  ]
  for(const [name,start] of seats){
    const p={...start,drunk:0,jump:0}
    const via=name==='crt'
      ? [[450,936],[450,1680]]
      : name==='chess-N'
        ? [[450,1468],[450,1680]]
        : name==='chess-S'
          ? [[450,1612],[450,1680]]
          : [[450,1680]]
    for(const [wx,wy] of via) stepTo(p,wx,wy)
    assert.ok(p.x<=466,name+' should reach west aisle, x='+p.x)
    const toSink=stepTo({...p},552,1735)
    assert.equal(near(toSink,world.objects)?.kind,'sink',name+' -> sink')
    const toFridge=stepTo(stepTo({...toSink},446,1680),446,1725)
    assert.equal(near(toFridge,world.objects)?.kind,'fridge',name+' -> fridge')
    for(const o of solid) assert.ok(gap(toFridge,o)>=9.5,name+' clipped '+o.kind)
  }
})

test('ORA-BR-POOL-PBT • 200 seeded shots preserve bounds, determinism, separation, cue presence and payload size',()=>{
  const rand=rng(0x50011234)
  for(let trial=0;trial<200;trial++){
    let balls=rack().balls
    const moves=trial%3
    for(let k=0;k<moves;k++){
      const i=Math.floor(rand()*16)
      const x=70+rand()*540,y=70+rand()*240
      balls=place(balls,i,x,y)
    }
    const angle=(rand()*2-1)*Math.PI
    const power=0.03+rand()*0.97
    const frames=shoot(balls,angle,power)
    const end=frames.at(-1)
    assert.deepEqual(end,shoot(balls,angle,power).at(-1))
    assert.ok(frames.length>=1&&frames.length<=273)
    assert.ok(end[0]&&end[0].every(Number.isFinite),'cue ball must remain after shot')
    for(const frame of frames){
      for(const b of frame){
        if(!b)continue
        assert.ok(Number.isFinite(b[0])&&Number.isFinite(b[1]))
        assert.ok(b[0]>=54&&b[0]<=626&&b[1]>=54&&b[1]<=326)
      }
    }
    for(let i=0;i<16;i++){
      if(!end[i])continue
      for(let j=0;j<i;j++){
        if(!end[j])continue
        assert.ok(Math.hypot(end[i][0]-end[j][0],end[i][1]-end[j][1])>=24-1e-6,'overlap after trial '+trial)
      }
    }
    assert.ok(Buffer.byteLength(JSON.stringify({balls:end,shot:{from:balls,angle,power}}))<8192)
  }
})

test('oracle: createPoolAnimator handles rAF timestamp t < performance.now() and animates every frame sequentially',()=>{
  const frames=[[0],[1],[2],[3]]
  const seen=[]
  let done=0
  const queue=[]
  const anim=createPoolAnimator({
    fps:60,
    raf:cb=>{queue.push(cb);return queue.length},
    caf(){},
    onFrame:(frame,idx)=>seen.push([idx,frame[0]]),
    onDone:()=>done++
  })
  const perfNow=performance.now()
  assert.equal(anim.play(frames,{racked:false}),true)
  assert.equal(anim.isRunning(),true)
  assert.deepEqual(seen,[[0,0]],'frame 0 renders immediately')
  // Simulate browsers where rAF timestamp lags far behind performance.now().
  const t0=perfNow-5000
  queue.shift()(t0)
  assert.deepEqual(seen.at(-1),[0,0],'first rAF callback anchors start to t0, never snapping')
  assert.equal(done,0)
  // Out-of-order negative delta clamps to 0 without terminating.
  queue.shift()(t0-12)
  assert.deepEqual(seen.at(-1),[0,0])
  assert.equal(done,0)
  // Advance sequentially through frames 1, 2, 3 then finish.
  queue.shift()(t0+17)
  queue.shift()(t0+34)
  queue.shift()(t0+51)
  assert.equal(done,0)
  assert.deepEqual(seen.map(s=>s[0]),[0,0,0,1,2,3])
  queue.shift()(t0+70)
  assert.equal(done,1)
  assert.equal(anim.isRunning(),false)
})

test('oracle: raycastAim stops at first ball and cushion without passing through rack',()=>{
  const {balls}=rack()
  // Aim straight east from cue [190,190] into apex ball 1 [470,190].
  const hitRack=raycastAim(balls,0,800)
  assert.equal(hitRack.hit,'ball')
  assert.equal(hitRack.target,1)
  assert.equal(hitRack.x,446)
  assert.equal(hitRack.y,190)
  assert.equal(hitRack.distance,256)
  // Aim straight west into left cushion x=54.
  const hitLeft=raycastAim(balls,Math.PI,800)
  assert.equal(hitLeft.hit,'cushion')
  assert.equal(hitLeft.target,-1)
  assert.ok(Math.abs(hitLeft.x-54)<1e-9)
  assert.ok(Math.abs(hitLeft.y-190)<1e-9)
  // Aim straight north into top cushion y=54.
  const hitTop=raycastAim(balls,-Math.PI/2,800)
  assert.equal(hitTop.hit,'cushion')
  assert.ok(Math.abs(hitTop.x-190)<1e-9)
  assert.ok(Math.abs(hitTop.y-54)<1e-9)
  // Aim straight south into bottom cushion y=326.
  const hitBot=raycastAim(balls,Math.PI/2,800)
  assert.equal(hitBot.hit,'cushion')
  assert.ok(Math.abs(hitBot.x-190)<1e-9)
  assert.ok(Math.abs(hitBot.y-326)<1e-9)
  // Shorter maxLen stops cleanly before impact.
  const capped=raycastAim(balls,0,100)
  assert.equal(capped.hit,null)
  assert.equal(capped.distance,100)
  assert.equal(capped.x,290)
  // Missing cue ball returns null.
  assert.equal(raycastAim([null,...balls.slice(1)],0),null)
})

test('oracle: table-authority preserves shot id within 0.5px tolerance and strips id on larger divergence or pocket mismatch',()=>{
  const {balls:from}=rack()
  const shot={from,angle:0,power:.86}
  const expected=shoot(from,0,.86).at(-1)
  // Exact match preserves id.
  const exact=tableTransition('pool',{balls:from},{id:'exact',balls:expected,shot})
  assert.equal(exact.id,'exact')
  assert.deepEqual(exact.balls,expected)
  // Sub-0.5px rounding drift preserves id while still returning authoritative balls.
  const nudged=expected.map((b,i)=>i===0&&b?[b[0]+0.3,b[1]-0.2]:b)
  const close=tableTransition('pool',{balls:from},{id:'close',balls:nudged,shot})
  assert.equal(close.id,'close')
  assert.deepEqual(close.balls,expected)
  // >= 0.5px drift strips id for client correction.
  const drifted=expected.map((b,i)=>i===0&&b?[b[0]+0.5,b[1]]:b)
  const far=tableTransition('pool',{balls:from},{id:'far',balls:drifted,shot})
  assert.equal('id' in far,false)
  assert.deepEqual(far.balls,expected)
  // Pocket mismatch strips id even if only one ball differs.
  const pocketMismatch=expected.map((b,i)=>i===1?null:b)
  const pocketed=tableTransition('pool',{balls:from},{id:'pkt',balls:pocketMismatch,shot})
  assert.equal('id' in pocketed,false)
})

test('oracle: checkers enforces diagonal moves, mandatory captures, multi-jump, king promotion ending turn, and win detection',()=>{
  const start=checkersStart()
  assert.equal(validCheckers(start),true)
  assert.equal(start.board.split('').filter(c=>c==='w').length,12)
  assert.equal(start.board.split('').filter(c=>c==='b').length,12)
  // Starting position has 7 legal forward diagonal moves for white.
  const opening=checkersLegal(start)
  assert.equal(opening.length,7)
  assert.ok(opening.every(m=>m.capture===undefined&&(m.to>>3)===(m.from>>3)-1))
  const afterOpen=checkersMove(start,opening[0])
  assert.equal(afterOpen.turn,'b')
  assert.equal(afterOpen.chain,-1)

  // Mandatory capture suppresses non-capturing diagonal moves.
  const capBoard=Array(64).fill('.')
  capBoard[42]='w' // (5,2)
  capBoard[35]='b' // (4,3)
  capBoard[46]='w' // (5,6) - can step, must not be legal while capture exists
  const capState={board:capBoard.join(''),turn:'w',chain:-1}
  const capMoves=checkersLegal(capState)
  assert.deepEqual(capMoves,[{from:42,to:28,capture:35}])

  // Multi-jump sequence keeps turn and sets chain to landing square.
  const multiBoard=Array(64).fill('.')
  multiBoard[49]='w' // (6,1)
  multiBoard[42]='b' // (5,2)
  multiBoard[26]='b' // (3,2)
  const multi1=checkersMove({board:multiBoard.join(''),turn:'w',chain:-1},{from:49,to:35,capture:42})
  assert.equal(multi1.turn,'w')
  assert.equal(multi1.chain,35)
  assert.equal(multi1.board[42],'.')
  const multi2Moves=checkersLegal(multi1)
  assert.deepEqual(multi2Moves,[{from:35,to:17,capture:26}])
  const multi2=checkersMove(multi1,multi2Moves[0])
  assert.equal(multi2.turn,'b')
  assert.equal(multi2.chain,-1)
  assert.equal(multi2.board[26],'.')
  assert.equal(multi2.board[17],'w')

  // King promotion on jump ends turn even if a backward jump would be available.
  const promoBoard=Array(64).fill('.')
  promoBoard[19]='w' // (2,3)
  promoBoard[10]='b' // (1,2)
  promoBoard[8]='b'  // (1,0) - backward-right jump from (0,1) would be 16 if already king
  const promoNext=checkersMove({board:promoBoard.join(''),turn:'w',chain:-1},{from:19,to:1,capture:10})
  assert.equal(promoNext.board[1],'W')
  assert.equal(promoNext.turn,'b')
  assert.equal(promoNext.chain,-1)

  // Win detection when current player has zero legal moves (eliminated or blocked).
  const wonBoard=Array(64).fill('.')
  wonBoard[19]='W'
  assert.equal(checkersWinner({board:wonBoard.join(''),turn:'b',chain:-1}),'w')
  assert.equal(checkersWinner(start),null)
  // Light-square pieces fail validation.
  const badBoard=Array(64).fill('.')
  badBoard[0]='w'
  assert.equal(validCheckers({board:badBoard.join(''),turn:'w',chain:-1}),false)
})

test('oracle: seatViewsBlack orients board by seated chair without mutating shared state, flip preserves both boards, and history + recordGraph track turns/flips/resets',t=>{
  assert.equal(seatViewsBlack({seatFacing:()=>'south'}),true)
  assert.equal(seatViewsBlack({seatFacing:()=>'north'}),false)
  assert.equal(seatViewsBlack({seat:()=>({x:550,y:1468})}),true)
  assert.equal(seatViewsBlack({seat:()=>({x:550,y:1612})}),false)
  assert.equal(seatViewsBlack({}),false)

  // Build minimal DOM mock for backroom('chess', api).
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const tiles=[]
  const mkEl=tag=>{
    const el={
      tagName:tag.toUpperCase(),
      attrs:new Map(),
      dataset:{},
      textContent:'',
      className:'',
      tabIndex:0,
      children:[],
      append(c){this.children.push(c);if(tag==='div'&&el===boardEl)tiles.push(c)},
      setAttribute(k,v){this.attrs.set(k,String(v))},
      getAttribute(k){return this.attrs.get(k)},
      animate(){},
      focus(){}
    }
    return el
  }
  const boardEl=mkEl('div'), outputEl=mkEl('output'), flipBtn=mkEl('button'), resetBtn=mkEl('button')
  const root={
    innerHTML:'',className:'',
    querySelector(s){
      if(s==='.br-board')return boardEl
      if(s==='output')return outputEl
      if(s==='[data-flip]')return flipBtn
      if(s==='[data-reset]')return resetBtn
      return null
    }
  }
  let createdRoot=false
  Object.defineProperty(globalThis,'document',{
    value:{createElement:tag=>tag==='div'&&!createdRoot?(createdRoot=true,root):mkEl(tag)},
    configurable:true
  })
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:true}),configurable:true})
  t.after(()=>{
    if(oldDoc)Object.defineProperty(globalThis,'document',oldDoc);else delete globalThis.document
    if(oldMM)Object.defineProperty(globalThis,'matchMedia',oldMM);else delete globalThis.matchMedia
  })

  let stored=null
  let seatY=1468 // North chair views Black at bottom
  const graphEvents=[]
  const writes=[]
  backroom('chess',{
    panel:()=>({append(){}}),
    read:(_,f)=>stored??f,
    write:(_,v)=>{stored=v;writes.push(v);return true},
    watch(){},
    sound(){},
    actor:()=>'alice',
    seat:()=>({x:550,y:seatY}),
    recordGraph:ev=>graphEvents.push(ev)
  })
  // North chair flips view so White's h1 is top-left (idx 0) and Black's a8 is bottom-right (idx 63).
  assert.equal(tiles[0].dataset.coord,'h1')
  assert.equal(tiles[63].dataset.coord,'a8')
  // Move e2 (52) -> e4 (36) by clicking tiles matching data-coord.
  const tileByCoord=coord=>tiles.find(tile=>tile.dataset.coord===coord)
  tileByCoord('e2').onclick()
  tileByCoord('e4').onclick()
  const afterChessMove=stored
  assert.equal(afterChessMove.mode,'chess')
  assert.equal(afterChessMove.chess.board[36],'P')
  assert.equal(afterChessMove.chess.turn,'b')
  assert.equal(afterChessMove.history.length,1)
  assert.equal(afterChessMove.history[0].kind,'move')
  assert.equal(afterChessMove.history[0].mode,'chess')
  assert.deepEqual(afterChessMove.history[0].move,[52,36])
  // Board state has flipped=false (chair orientation never mutates shared state).
  assert.equal(afterChessMove.chess.flipped,false)

  // Flip to Checkers: preserves chess board untouched.
  flipBtn.onclick()
  assert.equal(stored.mode,'checkers')
  assert.deepEqual(stored.chess,afterChessMove.chess)
  assert.equal(stored.history.at(-1).kind,'flip')
  assert.equal(stored.history.at(-1).mode,'checkers')

  // Make a legal checkers move: white man at a3 (40) -> b4 (33).
  tileByCoord('a3').onclick()
  tileByCoord('b4').onclick()
  const afterCheckersMove=stored
  assert.equal(afterCheckersMove.checkers.board[33],'w')
  assert.equal(afterCheckersMove.checkers.turn,'b')
  assert.deepEqual(afterCheckersMove.chess,afterChessMove.chess)
  assert.equal(afterCheckersMove.history.at(-1).kind,'move')
  assert.equal(afterCheckersMove.history.at(-1).mode,'checkers')

  // Flip back to Chess: BOTH boards remain intact identically.
  flipBtn.onclick()
  assert.equal(stored.mode,'chess')
  assert.deepEqual(stored.chess,afterChessMove.chess)
  assert.deepEqual(stored.checkers,afterCheckersMove.checkers)

  // Reset only resets the active game (chess), preserving checkers.
  resetBtn.onclick()
  assert.equal(resetBtn.textContent,'Reset board?')
  resetBtn.onclick()
  assert.deepEqual(stored.chess,chessStart())
  assert.deepEqual(stored.checkers,afterCheckersMove.checkers)
  assert.equal(stored.history.at(-1).kind,'reset')
  assert.equal(stored.history.at(-1).mode,'chess')
  assert.equal(graphEvents.length,writes.length)
  assert.ok(stored.history.length<=TABLE_HISTORY_MAX)

  // Legacy flat chess read upgrades seamlessly via normalizeTable.
  const legacy=move(chessStart(),{from:52,to:36})
  const upgraded=normalizeTable(legacy)
  assert.equal(upgraded.mode,'chess')
  assert.deepEqual(upgraded.chess,legacy)
  assert.deepEqual(upgraded.checkers,checkersStart())
})

test('oracle: table-authority validates dual chess/checkers/history transitions and rejects cross-board mutations',()=>{
  const s0=tableStart()
  const e4=move(s0.chess,{from:52,to:36})
  const h1={actor:'alice',at:1,kind:'move',mode:'chess',move:[52,36]}
  const s1={mode:'chess',chess:e4,checkers:s0.checkers,history:[h1]}
  assert.deepEqual(tableTransition('chess',s0,s1),s1)
  // Legacy flat chess upgrades to dual on first dual transition.
  const fromLegacy=tableTransition('chess',s0.chess,s1)
  assert.deepEqual(fromLegacy,s1)

  // Flip preserves both boards.
  const h2={actor:'alice',at:2,kind:'flip',mode:'checkers',move:null}
  const s2={mode:'checkers',chess:e4,checkers:s0.checkers,history:[h1,h2]}
  assert.deepEqual(tableTransition('chess',s1,s2),s2)

  // Cross-board mutation during flip rejected.
  assert.equal(tableTransition('chess',s1,{...s2,chess:chessStart()}),null)
  // Illegal checkers move rejected.
  const badCk={...s2,checkers:{...s2.checkers,turn:'b'},history:[...s2.history,{actor:'bob',at:3,kind:'move',mode:'checkers',move:[40,33]}]}
  assert.equal(tableTransition('chess',s2,badCk),null)

  // Valid checkers move preserves chess board.
  const ckMv=checkersLegal(s2.checkers)[0]
  const ckNext=checkersMove(s2.checkers,ckMv)
  const h3={actor:'bob',at:3,kind:'move',mode:'checkers',move:[ckMv.from,ckMv.to]}
  const s3={mode:'checkers',chess:e4,checkers:ckNext,history:[h1,h2,h3]}
  assert.deepEqual(tableTransition('chess',s2,s3),s3)

  // Resetting active checkers board preserves chess board.
  const h4={actor:'bob',at:4,kind:'reset',mode:'checkers',move:null}
  const s4={mode:'checkers',chess:e4,checkers:checkersStart(),history:[h1,h2,h3,h4]}
  assert.deepEqual(tableTransition('chess',s3,s4),s4)

  // Wrong history kind rejected.
  const badHist={...s4,history:[h1,h2,h3,{...h4,kind:'flip'}]}
  assert.equal(tableTransition('chess',s3,badHist),null)

  // History wipe rejected.
  assert.equal(tableTransition('chess',s3,{...s4,history:[]}),null)
})

test('oracle: CRT_PROPS desktop caption matches aria-label and steel wastebasket sits on left side',()=>{
  const tower=CRT_PROPS.find(p=>p.id==='tower')
  const trash=CRT_PROPS.find(p=>p.id==='trash')
  assert.equal(tower.text,'Cream desktop. Still unplugged.')
  assert.equal(tower.label,'Cream desktop')
  // Steel wastebasket must sit strictly on the left side of the 620-wide SVG and left of the CRT tower/monitor.
  assert.ok(trash.x+trash.w<tower.x,'wastebasket must sit left of desktop')
  assert.ok(trash.x+trash.w/2<310,'wastebasket center must sit on left half')
  const src=readFileSync(new URL('./backroom.mjs',import.meta.url),'utf8')
  assert.match(src,/aria-label="Dark CRT on its cream desktop\. A loose plug lies beside a wall socket and a steel wastebasket\."/)
})

test('oracle: actorName regression (#28296) handles object and function api.player on real chess and checkers moves',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  t.after(()=>{
    if(oldDoc)Object.defineProperty(globalThis,'document',oldDoc);else delete globalThis.document
    if(oldMM)Object.defineProperty(globalThis,'matchMedia',oldMM);else delete globalThis.matchMedia
  })
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:true}),configurable:true})

  const mountTable=(extraApi)=>{
    const tiles=[]
    const mkEl=tag=>({
      tagName:tag.toUpperCase(),
      attrs:new Map(),
      dataset:{},
      textContent:'',
      className:'',
      tabIndex:0,
      children:[],
      append(c){this.children.push(c);if(this===boardEl)tiles.push(c)},
      setAttribute(k,v){this.attrs.set(k,String(v))},
      getAttribute(k){return this.attrs.get(k)},
      animate(){},
      focus(){}
    })
    const boardEl=mkEl('div'), outputEl=mkEl('output'), flipBtn=mkEl('button'), resetBtn=mkEl('button')
    const root={
      innerHTML:'',className:'',
      querySelector(s){
        if(s==='.br-board')return boardEl
        if(s==='output')return outputEl
        if(s==='[data-flip]')return flipBtn
        if(s==='[data-reset]')return resetBtn
        return null
      }
    }
    let createdRoot=false
    Object.defineProperty(globalThis,'document',{
      value:{createElement:tag=>tag==='div'&&!createdRoot?(createdRoot=true,root):mkEl(tag)},
      configurable:true
    })
    let stored=null
    const graphEvents=[]
    backroom('chess',{
      panel:()=>({append(){}}),
      read:(_,f)=>stored??f,
      write:(_,v)=>{stored=v;return true},
      watch(){},
      sound(){},
      recordGraph:ev=>graphEvents.push(ev),
      ...extraApi
    })
    const tileByCoord=coord=>tiles.find(tile=>tile.dataset.coord===coord)
    return {tileByCoord,flipBtn,getStored:()=>stored,graphEvents}
  }

  const cases=[
    {label:'object api.player (main.mjs shape)',api:{player:{id:'bob'}},expected:'bob'},
    {label:'legacy function api.player',api:{player:()=>({id:'carol'})},expected:'carol'},
    {label:'empty player.id falls back to local',api:{player:{id:''}},expected:'local'},
    {label:'api.user fallback when no actor/me/player',api:{user:'dave'},expected:'dave'},
    {label:'empty api falls back to local',api:{},expected:'local'},
    {label:'null api.player falls back to local',api:{player:null},expected:'local'},
    {label:'primitive api.player falls back to local',api:{player:'not-an-object'},expected:'local'},
    {label:'long player.id truncates to 64 chars',api:{player:{id:'x'.repeat(80)}},expected:'x'.repeat(64)},
    {label:'api.actor takes precedence over object api.player',api:{actor:()=>'alice',player:{id:'bob'}},expected:'alice'},
    {label:'api.me takes precedence over object api.player',api:{me:()=>({id:'eve'}),player:{id:'bob'}},expected:'eve'},
    {label:'function api.player returning null falls back to api.user',api:{player:()=>null,user:'frank'},expected:'frank'}
  ]

  for(const {label,api,expected} of cases){
    const table=mountTable(api)
    // Chess move e2 (52) -> e4 (36) reaches makeEntry('move','chess',[52,36]).
    table.tileByCoord('e2').onclick()
    table.tileByCoord('e4').onclick()
    const afterChess=table.getStored()
    assert.equal(afterChess.chess.turn,'b',label+' chess turn')
    assert.equal(afterChess.history.at(-1).mode,'chess',label+' chess mode')
    assert.equal(afterChess.history.at(-1).kind,'move',label+' chess kind')
    assert.equal(afterChess.history.at(-1).actor,expected,label+' chess history actor')
    assert.equal(table.graphEvents.at(-1).actor,expected,label+' chess graph actor')

    // Flip to checkers and make legal move a3 (40) -> b4 (33).
    table.flipBtn.onclick()
    assert.equal(table.getStored().history.at(-1).kind,'flip',label+' flip kind')
    assert.equal(table.getStored().history.at(-1).actor,expected,label+' flip actor')

    table.tileByCoord('a3').onclick()
    table.tileByCoord('b4').onclick()
    const afterCheckers=table.getStored()
    assert.equal(afterCheckers.checkers.turn,'b',label+' checkers turn')
    assert.equal(afterCheckers.history.at(-1).mode,'checkers',label+' checkers mode')
    assert.equal(afterCheckers.history.at(-1).kind,'move',label+' checkers kind')
    assert.equal(afterCheckers.history.at(-1).actor,expected,label+' checkers history actor')
    assert.equal(table.graphEvents.at(-1).actor,expected,label+' checkers graph actor')
  }
})

test('ORA-BR-POOL-CONTROLS • F20 pool exposes Shoot aim controls (coarse/fine) and Edit 4-way nudge D-pad respecting rolling lock',()=>{
  const src=readFileSync(new URL('./backroom.mjs',import.meta.url),'utf8')
  const poolSrc=src.slice(src.indexOf('function pool('),src.indexOf('const color='))
  assert.match(poolSrc,/data-aim-controls/)
  assert.match(poolSrc,/data-aim="-1"/)
  assert.match(poolSrc,/data-fine/)
  assert.match(poolSrc,/data-aim="1"/)
  assert.match(poolSrc,/data-edit-pad hidden/)
  assert.match(poolSrc,/data-nudge="up"/)
  assert.match(poolSrc,/data-nudge="left"/)
  assert.match(poolSrc,/data-nudge="down"/)
  assert.match(poolSrc,/data-nudge="right"/)
  assert.match(poolSrc,/setRollingState/)
  assert.match(poolSrc,/stopRepeat\(\)/)
})

test('ORA-BR-POOL-EDIT-DPAD • quick tap writes once with zero leaked timers, hold repeats and stops on off-button release or rolling lock',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldOpt=Object.getOwnPropertyDescriptor(globalThis,'Option')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const oldST=Object.getOwnPropertyDescriptor(globalThis,'setTimeout')
  const oldCT=Object.getOwnPropertyDescriptor(globalThis,'clearTimeout')
  const oldSI=Object.getOwnPropertyDescriptor(globalThis,'setInterval')
  const oldCI=Object.getOwnPropertyDescriptor(globalThis,'clearInterval')
  const winListeners=new Map()
  const addWin=(ev,fn)=>{if(!winListeners.has(ev))winListeners.set(ev,new Set());winListeners.get(ev).add(fn)}
  const rmWin=(ev,fn)=>{winListeners.get(ev)?.delete(fn)}
  const fireWin=(ev,e)=>{for(const fn of [...(winListeners.get(ev)||[])])fn(e)}
  let nextTimer=1,now=0
  const timeouts=new Map(),intervals=new Map()
  const advance=ms=>{
    const end=now+ms
    while(true){
      let pick=null
      for(const [id,item] of timeouts) if(item.at<=end && (!pick || item.at<pick.at)) pick={kind:'to',id,at:item.at,fn:item.fn}
      for(const [id,item] of intervals) if(item.at<=end && (!pick || item.at<pick.at)) pick={kind:'iv',id,at:item.at,fn:item.fn,ms:item.ms}
      if(!pick) break
      now=pick.at
      if(pick.kind==='to'){ timeouts.delete(pick.id); pick.fn() }
      else { const iv=intervals.get(pick.id); if(iv){ iv.at=now+iv.ms; pick.fn() } }
    }
    now=end
  }
  const makeBtn=()=>({
    disabled:false,hidden:false,textContent:'',
    setAttribute(){},
    setPointerCapture(){throw Error('NotFoundError')}
  })
  const ctx=new Proxy({canvas:{width:1360,height:848},createRadialGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
  const canvas={
    width:1360,height:848,classList:{toggle(){}},
    getContext:()=>ctx,
    getBoundingClientRect:()=>({left:0,top:0,width:680,height:424}),
    setPointerCapture(){throw Error('NotFoundError')}
  }
  const bySel={
    canvas,
    '[data-hit]':makeBtn(),
    '[data-edit]':makeBtn(),
    '[data-rack]':makeBtn(),
    '[data-aim-controls]':{hidden:false},
    '[data-aim="-1"]':makeBtn(),
    '[data-aim="1"]':makeBtn(),
    '[data-fine]':makeBtn(),
    '[data-edit-pad]':{hidden:true},
    '[data-nudge="up"]':makeBtn(),
    '[data-nudge="left"]':makeBtn(),
    '[data-nudge="down"]':makeBtn(),
    '[data-nudge="right"]':makeBtn(),
    input:{value:'85',parentNode:{hidden:false}},
    select:{value:'0',hidden:true,add(){}}
  }
  const root={innerHTML:'',className:'',querySelector:s=>bySel[s]}
  const closers=[],writes=[],rafQueue=[]
  let watchPool=null
  Object.defineProperty(globalThis,'document',{value:{createElement:tag=>tag==='div'?root:{textContent:''}},configurable:true})
  Object.defineProperty(globalThis,'window',{value:{addEventListener:addWin,removeEventListener:rmWin},configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:false,addEventListener(){},removeEventListener(){}}),configurable:true})
  Object.defineProperty(globalThis,'Option',{value:function(label,value){this.label=label;this.value=value},configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:cb=>{rafQueue.push(cb);return rafQueue.length},configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  Object.defineProperty(globalThis,'setTimeout',{value:(fn,ms=0)=>{const id=nextTimer++;timeouts.set(id,{fn,at:now+Math.max(0,ms)});return id},configurable:true})
  Object.defineProperty(globalThis,'clearTimeout',{value:id=>{timeouts.delete(id)},configurable:true})
  Object.defineProperty(globalThis,'setInterval',{value:(fn,ms=1)=>{const id=nextTimer++;intervals.set(id,{fn,ms:Math.max(1,ms),at:now+Math.max(1,ms)});return id},configurable:true})
  Object.defineProperty(globalThis,'clearInterval',{value:id=>{intervals.delete(id)},configurable:true})
  t.after(()=>{
    for(const fn of closers)fn()
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['Option',oldOpt],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF],['setTimeout',oldST],['clearTimeout',oldCT],['setInterval',oldSI],['clearInterval',oldCI]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })
  backroom('pool',{
    panel:()=>({append(){}}),
    read:()=>rack(),
    write:(k,v)=>{writes.push([k,v]);return true},
    watch:(k,fn)=>{if(k==='pool')watchPool=fn},
    sound(){},
    onClose:fn=>closers.push(fn)
  })
  bySel['[data-edit]'].onclick()
  const nudgeRight=bySel['[data-nudge="right"]']
  const nudgeLeft=bySel['[data-nudge="left"]']

  // (a) Quick tap writes exactly once with zero leaked timers or ghost second nudges.
  nudgeRight.onpointerdown({button:0,pointerId:1,preventDefault(){}})
  nudgeRight.onpointerup({pointerId:1})
  assert.equal(writes.length,1,'quick tap commits exactly one nudge')
  assert.equal(timeouts.size,0,'quick tap clears repeat delay timeout')
  assert.equal(intervals.size,0,'quick tap leaves zero intervals')
  assert.equal(winListeners.get('pointerup')?.size??0,0,'quick tap removes window pointerup fallback')
  advance(1000)
  assert.equal(writes.length,1,'no ghost second nudge fires after quick tap')

  // (b) Continuous hold repeats multiple steps and stops cleanly on off-button window pointerup.
  const startX=writes.at(-1)[1].balls[0][0]
  nudgeRight.onpointerdown({button:0,pointerId:2,preventDefault(){}})
  assert.equal(writes.length,2,'hold commits initial step immediately')
  assert.equal(timeouts.size,1,'hold schedules repeat delay')
  advance(240+110*3)
  assert.equal(writes.length,5,'continuous hold repeats multiple nudge steps')
  assert.ok(writes.at(-1)[1].balls[0][0]>startX+18,'ball advances across repeated steps')
  // Unrelated pointer lifting must not stop hold.
  fireWin('pointerup',{pointerId:99})
  assert.equal(intervals.size,1,'unrelated pointerup does not stop active hold')
  // Off-button release via window fallback stops hold cleanly even when setPointerCapture threw.
  fireWin('pointerup',{pointerId:2})
  assert.equal(timeouts.size,0)
  assert.equal(intervals.size,0,'window pointerup fallback cancels repeat interval')
  assert.equal(winListeners.get('pointerup')?.size??0,0)
  advance(500)
  assert.equal(writes.length,5,'no writes after off-button release')

  // (c) Clamping at rail then releasing leaks zero intervals.
  nudgeLeft.onpointerdown({button:0,pointerId:3,preventDefault(){}})
  advance(240+110*40)
  const writesAtRail=writes.length
  advance(110*5)
  assert.equal(writes.length,writesAtRail,'ball stops writing once clamped at left rail')
  fireWin('pointerup',{pointerId:3})
  assert.equal(intervals.size,0,'releasing while clamped at rail cleans up interval')

  // (d) Incoming animated shot triggers rolling lock and cancels active repeat.
  nudgeRight.onpointerdown({button:0,pointerId:4,preventDefault(){}})
  advance(240+110)
  assert.equal(intervals.size,1,'repeat active before rolling lock')
  const beforeShot=writes.length
  const r=rack()
  const frames=shoot(r.balls,0,.7)
  watchPool({id:'remote-shot',balls:frames.at(-1),shot:{from:r.balls,angle:0,power:.7}})
  assert.equal(intervals.size,0,'rolling lock cancels repeat interval immediately')
  assert.equal(nudgeRight.disabled,true,'nudge button disabled during rolling lock')
  advance(500)
  assert.equal(writes.length,beforeShot,'no repeat nudges fire while rolling')

  // (e) Close cleans up all listeners and timers.
  for(const fn of closers.splice(0)) fn()
  assert.equal(timeouts.size,0)
  assert.equal(intervals.size,0)
  for(const set of winListeners.values()) assert.equal(set.size,0,'zero leaked window listeners after close')
})

test('ORA-BR-POOL-REPEAT-VISIBILITY-PAGEHIDE • Pool hold-repeat stops on document visibilitychange (hidden) and window pagehide and removes all listeners on close',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldOpt=Object.getOwnPropertyDescriptor(globalThis,'Option')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const oldST=Object.getOwnPropertyDescriptor(globalThis,'setTimeout')
  const oldCT=Object.getOwnPropertyDescriptor(globalThis,'clearTimeout')
  const oldSI=Object.getOwnPropertyDescriptor(globalThis,'setInterval')
  const oldCI=Object.getOwnPropertyDescriptor(globalThis,'clearInterval')
  const winListeners=new Map(), docListeners=new Map()
  const addTo=(map,ev,fn)=>{if(!map.has(ev))map.set(ev,new Set());map.get(ev).add(fn)}
  const rmFrom=(map,ev,fn)=>{map.get(ev)?.delete(fn)}
  const fireFrom=(map,ev,e)=>{for(const fn of [...(map.get(ev)||[])])fn(e)}
  let nextTimer=1,now=0
  const timeouts=new Map(),intervals=new Map()
  const advance=ms=>{
    const end=now+ms
    while(true){
      let pick=null
      for(const [id,item] of timeouts) if(item.at<=end && (!pick || item.at<pick.at)) pick={kind:'to',id,at:item.at,fn:item.fn}
      for(const [id,item] of intervals) if(item.at<=end && (!pick || item.at<pick.at)) pick={kind:'iv',id,at:item.at,fn:item.fn,ms:item.ms}
      if(!pick) break
      now=pick.at
      if(pick.kind==='to'){ timeouts.delete(pick.id); pick.fn() }
      else { const iv=intervals.get(pick.id); if(iv){ iv.at=now+iv.ms; pick.fn() } }
    }
    now=end
  }
  const makeBtn=()=>({
    disabled:false,hidden:false,textContent:'',
    setAttribute(){},
    setPointerCapture(){throw Error('NotFoundError')}
  })
  const ctx=new Proxy({canvas:{width:1360,height:848},createRadialGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
  const canvas={
    width:1360,height:848,classList:{toggle(){}},
    getContext:()=>ctx,
    getBoundingClientRect:()=>({left:0,top:0,width:680,height:424}),
    setPointerCapture(){throw Error('NotFoundError')}
  }
  const bySel={
    canvas,
    '[data-hit]':makeBtn(),
    '[data-edit]':makeBtn(),
    '[data-rack]':makeBtn(),
    '[data-aim-controls]':{hidden:false},
    '[data-aim="-1"]':makeBtn(),
    '[data-aim="1"]':makeBtn(),
    '[data-fine]':makeBtn(),
    '[data-edit-pad]':{hidden:true},
    '[data-nudge="up"]':makeBtn(),
    '[data-nudge="left"]':makeBtn(),
    '[data-nudge="down"]':makeBtn(),
    '[data-nudge="right"]':makeBtn(),
    input:{value:'85',parentNode:{hidden:false}},
    select:{value:'0',hidden:true,add(){}}
  }
  const root={innerHTML:'',className:'',querySelector:s=>bySel[s]}
  const closers=[],writes=[]
  const fakeDoc={
    hidden:false,
    createElement:tag=>tag==='div'?root:{textContent:''},
    addEventListener:(ev,fn)=>addTo(docListeners,ev,fn),
    removeEventListener:(ev,fn)=>rmFrom(docListeners,ev,fn),
  }
  const fakeWin={
    document:fakeDoc,
    addEventListener:(ev,fn)=>addTo(winListeners,ev,fn),
    removeEventListener:(ev,fn)=>rmFrom(winListeners,ev,fn),
  }
  Object.defineProperty(globalThis,'document',{value:fakeDoc,configurable:true})
  Object.defineProperty(globalThis,'window',{value:fakeWin,configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:false,addEventListener(){},removeEventListener(){}}),configurable:true})
  Object.defineProperty(globalThis,'Option',{value:function(label,value){this.label=label;this.value=value},configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:()=>1,configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  Object.defineProperty(globalThis,'setTimeout',{value:(fn,ms=0)=>{const id=nextTimer++;timeouts.set(id,{fn,at:now+Math.max(0,ms)});return id},configurable:true})
  Object.defineProperty(globalThis,'clearTimeout',{value:id=>{timeouts.delete(id)},configurable:true})
  Object.defineProperty(globalThis,'setInterval',{value:(fn,ms=1)=>{const id=nextTimer++;intervals.set(id,{fn,ms:Math.max(1,ms),at:now+Math.max(1,ms)});return id},configurable:true})
  Object.defineProperty(globalThis,'clearInterval',{value:id=>{intervals.delete(id)},configurable:true})
  t.after(()=>{
    for(const fn of closers)fn()
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['Option',oldOpt],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF],['setTimeout',oldST],['clearTimeout',oldCT],['setInterval',oldSI],['clearInterval',oldCI]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })

  backroom('pool',{
    panel:()=>({append(){}}),
    read:()=>rack(),
    write:(k,v)=>{writes.push([k,v]);return true},
    watch(){},
    sound(){},
    onClose:fn=>closers.push(fn)
  })
  bySel['[data-edit]'].onclick()
  const nudgeRight=bySel['[data-nudge="right"]']

  // (a) visibilitychange with hidden=false must NOT cancel active repeat; hidden=true MUST cancel it.
  nudgeRight.onpointerdown({button:0,pointerId:10,preventDefault(){}})
  advance(240+110)
  assert.equal(intervals.size,1,'repeat interval running before visibilitychange')
  const writesBeforeVisible=writes.length
  fakeDoc.hidden=false
  fireFrom(docListeners,'visibilitychange',{})
  assert.equal(intervals.size,1,'visibilitychange while visible keeps repeat active')
  advance(110)
  assert.equal(writes.length,writesBeforeVisible+1,'repeat continues while document remains visible')

  const writesBeforeHidden=writes.length
  fakeDoc.hidden=true
  fireFrom(docListeners,'visibilitychange',{})
  assert.equal(timeouts.size,0,'visibilitychange hidden clears repeatDelay')
  assert.equal(intervals.size,0,'visibilitychange hidden clears repeatTick')
  assert.equal(winListeners.get('pointerup')?.size??0,0,'visibilitychange hidden removes pointerup fallback')
  advance(500)
  assert.equal(writes.length,writesBeforeHidden,'zero repeat writes after document becomes hidden')
  fakeDoc.hidden=false

  // (b) window pagehide stops active hold repeat during both initial delay and running interval.
  nudgeRight.onpointerdown({button:0,pointerId:11,preventDefault(){}})
  assert.equal(timeouts.size,1,'initial repeatDelay armed before pagehide')
  const writesBeforeDelayPagehide=writes.length
  fireFrom(winListeners,'pagehide',{})
  assert.equal(timeouts.size,0,'pagehide clears pending repeatDelay')
  assert.equal(intervals.size,0,'pagehide leaves zero intervals')
  advance(500)
  assert.equal(writes.length,writesBeforeDelayPagehide,'zero repeat writes after pagehide during delay')

  nudgeRight.onpointerdown({button:0,pointerId:12,preventDefault(){}})
  advance(240+110)
  assert.equal(intervals.size,1,'repeatTick running before pagehide')
  const writesBeforeTickPagehide=writes.length
  fireFrom(winListeners,'pagehide',{})
  assert.equal(timeouts.size,0,'pagehide clears timeout')
  assert.equal(intervals.size,0,'pagehide clears running repeatTick')
  assert.equal(winListeners.get('pointerup')?.size??0,0,'pagehide removes pointerup fallback')
  advance(500)
  assert.equal(writes.length,writesBeforeTickPagehide,'zero repeat writes after pagehide during interval')

  // (c) api.onClose removes all window (blur, pagehide, pointer*) and document (visibilitychange) listeners.
  for(const fn of closers.splice(0)) fn()
  assert.equal(timeouts.size,0)
  assert.equal(intervals.size,0)
  for(const [ev,set] of winListeners) assert.equal(set.size,0,`zero leaked window ${ev} listeners after close`)
  for(const [ev,set] of docListeners) assert.equal(set.size,0,`zero leaked document ${ev} listeners after close`)
})

test('ORA-BR-POOL-DRAG-LIFECYCLE-GUARDS • Pool canvas drag cleans up on pagehide/visibilitychange(hidden)/onClose and ignores pointerdown while hidden or closed',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldOpt=Object.getOwnPropertyDescriptor(globalThis,'Option')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const oldST=Object.getOwnPropertyDescriptor(globalThis,'setTimeout')
  const oldCT=Object.getOwnPropertyDescriptor(globalThis,'clearTimeout')
  const oldSI=Object.getOwnPropertyDescriptor(globalThis,'setInterval')
  const oldCI=Object.getOwnPropertyDescriptor(globalThis,'clearInterval')
  const winListeners=new Map(), docListeners=new Map()
  const addTo=(map,ev,fn)=>{if(!map.has(ev))map.set(ev,new Set());map.get(ev).add(fn)}
  const rmFrom=(map,ev,fn)=>{map.get(ev)?.delete(fn)}
  const fireFrom=(map,ev,e)=>{for(const fn of [...(map.get(ev)||[])])fn(e)}
  let nextTimer=1,now=0
  const timeouts=new Map(),intervals=new Map()
  const makeBtn=()=>({
    disabled:false,hidden:false,textContent:'',
    setAttribute(){},
    setPointerCapture(){throw Error('NotFoundError')}
  })
  const ctx=new Proxy({canvas:{width:1360,height:848},createRadialGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
  const canvas={
    width:1360,height:848,classList:{toggle(){}},
    getContext:()=>ctx,
    getBoundingClientRect:()=>({left:0,top:0,width:680,height:424}),
    setPointerCapture(){throw Error('NotFoundError')}
  }
  const bySel={
    canvas,
    '[data-hit]':makeBtn(),
    '[data-edit]':makeBtn(),
    '[data-rack]':makeBtn(),
    '[data-aim-controls]':{hidden:false},
    '[data-aim="-1"]':makeBtn(),
    '[data-aim="1"]':makeBtn(),
    '[data-fine]':makeBtn(),
    '[data-edit-pad]':{hidden:true},
    '[data-nudge="up"]':makeBtn(),
    '[data-nudge="left"]':makeBtn(),
    '[data-nudge="down"]':makeBtn(),
    '[data-nudge="right"]':makeBtn(),
    input:{value:'85',parentNode:{hidden:false}},
    select:{value:'0',hidden:true,add(){}}
  }
  const root={innerHTML:'',className:'',querySelector:s=>bySel[s]}
  const closers=[],writes=[]
  const fakeDoc={
    hidden:false,
    createElement:tag=>tag==='div'?root:{textContent:''},
    addEventListener:(ev,fn)=>addTo(docListeners,ev,fn),
    removeEventListener:(ev,fn)=>rmFrom(docListeners,ev,fn),
  }
  const fakeWin={
    document:fakeDoc,
    addEventListener:(ev,fn)=>addTo(winListeners,ev,fn),
    removeEventListener:(ev,fn)=>rmFrom(winListeners,ev,fn),
  }
  Object.defineProperty(globalThis,'document',{value:fakeDoc,configurable:true})
  Object.defineProperty(globalThis,'window',{value:fakeWin,configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:false,addEventListener(){},removeEventListener(){}}),configurable:true})
  Object.defineProperty(globalThis,'Option',{value:function(label,value){this.label=label;this.value=value},configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:()=>1,configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  Object.defineProperty(globalThis,'setTimeout',{value:(fn,ms=0)=>{const id=nextTimer++;timeouts.set(id,{fn,at:now+Math.max(0,ms)});return id},configurable:true})
  Object.defineProperty(globalThis,'clearTimeout',{value:id=>{timeouts.delete(id)},configurable:true})
  Object.defineProperty(globalThis,'setInterval',{value:(fn,ms=1)=>{const id=nextTimer++;intervals.set(id,{fn,ms:Math.max(1,ms),at:now+Math.max(1,ms)});return id},configurable:true})
  Object.defineProperty(globalThis,'clearInterval',{value:id=>{intervals.delete(id)},configurable:true})
  t.after(()=>{
    for(const fn of closers)fn()
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['Option',oldOpt],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF],['setTimeout',oldST],['clearTimeout',oldCT],['setInterval',oldSI],['clearInterval',oldCI]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })

  backroom('pool',{
    panel:()=>({append(){}}),
    read:()=>rack(),
    write:(k,v)=>{writes.push([k,v]);return true},
    watch(){},
    sound(){},
    onClose:fn=>closers.push(fn)
  })
  const aimLeft=bySel['[data-aim="-1"]']
  const nudgeRight=bySel['[data-nudge="right"]']

  // (a) Active canvas drag cleaned up on window pagehide (0 pointerup/pointercancel drag listeners, blur back to baseline 1).
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:10,clientX:250,clientY:190})
  assert.equal(winListeners.get('pointerup')?.size??0,1,'canvas drag attaches pointerup')
  assert.equal(winListeners.get('pointercancel')?.size??0,1,'canvas drag attaches pointercancel')
  assert.equal(winListeners.get('blur')?.size??0,2,'canvas drag attaches second blur listener')
  fireFrom(winListeners,'pagehide',{})
  assert.equal(winListeners.get('pointerup')?.size??0,0,'pagehide removes canvas drag pointerup')
  assert.equal(winListeners.get('pointercancel')?.size??0,0,'pagehide removes canvas drag pointercancel')
  assert.equal(winListeners.get('blur')?.size??0,1,'pagehide removes canvas drag blur listener')
  // Confirm drag state cleared: pointerup at distant point does not trigger shot.
  canvas.onpointerup({isPrimary:true,pointerId:10,clientX:120,clientY:190})
  assert.equal(writes.length,0,'pagehide cleared active canvas drag so pointerup does not shoot')

  // (b) visibilitychange(hidden=false) preserves drag; visibilitychange(hidden=true) cleans up drag.
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:11,clientX:250,clientY:190})
  fakeDoc.hidden=false
  fireFrom(docListeners,'visibilitychange',{})
  assert.equal(winListeners.get('pointerup')?.size??0,1,'visible visibilitychange keeps active drag')
  fakeDoc.hidden=true
  fireFrom(docListeners,'visibilitychange',{})
  assert.equal(winListeners.get('pointerup')?.size??0,0,'hidden visibilitychange removes canvas drag pointerup')
  assert.equal(winListeners.get('pointercancel')?.size??0,0,'hidden visibilitychange removes canvas drag pointercancel')
  assert.equal(winListeners.get('blur')?.size??0,1,'hidden visibilitychange removes canvas drag blur')

  // (c) Synthetic pointerdown while document.hidden === true arms zero timers/listeners on hold buttons & canvas.
  aimLeft.onpointerdown({button:0,pointerId:20,preventDefault(){}})
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:21,clientX:250,clientY:190})
  assert.equal(timeouts.size,0,'hidden hold button pointerdown arms zero timeouts')
  assert.equal(intervals.size,0,'hidden hold button pointerdown arms zero intervals')
  assert.equal(winListeners.get('pointerup')?.size??0,0,'hidden pointerdown attaches zero pointerup listeners')
  assert.equal(winListeners.get('pointercancel')?.size??0,0,'hidden pointerdown attaches zero pointercancel listeners')
  assert.equal(winListeners.get('blur')?.size??0,1,'hidden canvas pointerdown attaches zero extra blur listeners')

  // (d) Active canvas drag cleaned up on api.onClose(), and post-close synthetic pointerdown arms zero timers/listeners.
  fakeDoc.hidden=false
  bySel['[data-edit]'].onclick()
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:30,clientX:250,clientY:190})
  assert.equal(winListeners.get('pointerup')?.size??0,1)
  for(const fn of closers.splice(0)) fn()
  for(const [ev,set] of winListeners) assert.equal(set.size,0,`onClose clears window ${ev} listeners`)
  for(const [ev,set] of docListeners) assert.equal(set.size,0,`onClose clears document ${ev} listeners`)

  const writesAfterClose=writes.length
  nudgeRight.onpointerdown({button:0,pointerId:40,preventDefault(){}})
  nudgeRight.onclick({detail:0})
  aimLeft.onpointerdown({button:0,pointerId:41,preventDefault(){}})
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:42,clientX:250,clientY:190})
  assert.equal(writes.length,writesAfterClose,'post-close clicks/pointerdowns perform zero writes')
  assert.equal(timeouts.size,0,'post-close pointerdown arms zero timeouts')
  assert.equal(intervals.size,0,'post-close pointerdown arms zero intervals')
  for(const [ev,set] of winListeners) assert.equal(set.size,0,`post-close pointerdown leaks zero window ${ev} listeners`)
})

test('ORA-BR-POOL-PLACE-FINITE-ZERO-DIM • place() rejects NaN/Infinity and zero-dim Pool canvas emits zero writes and zero leaked drag listeners',t=>{
  // (a) Direct exported place() contract against non-finite coords and invalid indices
  const base=rack().balls
  assert.equal(place(base,0,NaN,190),base,'place rejects NaN x without mutating')
  assert.equal(place(base,0,190,NaN),base,'place rejects NaN y without mutating')
  assert.equal(place(base,0,Infinity,190),base,'place rejects +Infinity x')
  assert.equal(place(base,0,190,-Infinity),base,'place rejects -Infinity y')
  assert.equal(place(base,-1,120,120),base,'place rejects negative index')
  assert.equal(place(base,16,120,120),base,'place rejects out-of-range index')
  assert.equal(place(base,NaN,120,120),base,'place rejects NaN index')

  // (b) Pool Edit-mode & Shoot-mode canvas interaction on zero-width, zero-height, and mid-drag resize-to-zero rects
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldOpt=Object.getOwnPropertyDescriptor(globalThis,'Option')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const winListeners=new Map(), docListeners=new Map()
  const addTo=(map,ev,fn)=>{if(!map.has(ev))map.set(ev,new Set());map.get(ev).add(fn)}
  const rmFrom=(map,ev,fn)=>{map.get(ev)?.delete(fn)}
  let currentRect={left:0,top:0,width:0,height:424}
  const makeBtn=()=>({disabled:false,hidden:false,textContent:'',setAttribute(){},setPointerCapture(){}})
  const ctx=new Proxy({canvas:{width:1360,height:848},createRadialGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
  const canvas={
    width:1360,height:848,classList:{toggle(){}},
    getContext:()=>ctx,
    getBoundingClientRect:()=>currentRect,
    setPointerCapture(){throw Error('NotFoundError')}
  }
  const bySel={
    canvas,
    '[data-hit]':makeBtn(),
    '[data-edit]':makeBtn(),
    '[data-rack]':makeBtn(),
    '[data-aim-controls]':{hidden:false},
    '[data-aim="-1"]':makeBtn(),
    '[data-aim="1"]':makeBtn(),
    '[data-fine]':makeBtn(),
    '[data-edit-pad]':{hidden:true},
    '[data-nudge="up"]':makeBtn(),
    '[data-nudge="left"]':makeBtn(),
    '[data-nudge="down"]':makeBtn(),
    '[data-nudge="right"]':makeBtn(),
    input:{value:'85',parentNode:{hidden:false}},
    select:{value:'0',hidden:true,add(){}}
  }
  const root={innerHTML:'',className:'',querySelector:s=>bySel[s]}
  const closers=[],writes=[]
  const fakeDoc={
    hidden:false,
    createElement:tag=>tag==='div'?root:{textContent:''},
    addEventListener:(ev,fn)=>addTo(docListeners,ev,fn),
    removeEventListener:(ev,fn)=>rmFrom(docListeners,ev,fn),
  }
  const fakeWin={
    document:fakeDoc,
    addEventListener:(ev,fn)=>addTo(winListeners,ev,fn),
    removeEventListener:(ev,fn)=>rmFrom(winListeners,ev,fn),
  }
  Object.defineProperty(globalThis,'document',{value:fakeDoc,configurable:true})
  Object.defineProperty(globalThis,'window',{value:fakeWin,configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:false,addEventListener(){},removeEventListener(){}}),configurable:true})
  Object.defineProperty(globalThis,'Option',{value:function(label,value){this.label=label;this.value=value},configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:()=>1,configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const fn of closers)fn()
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['Option',oldOpt],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })

  backroom('pool',{
    panel:()=>({append(){}}),
    read:()=>rack(),
    write:(k,v)=>{writes.push([k,v]);return true},
    watch(){},
    sound(){},
    onClose:fn=>closers.push(fn)
  })
  bySel['[data-edit]'].onclick()

  // Zero-width rect in Edit mode: zero writes, zero drag listeners attached
  currentRect={left:0,top:0,width:0,height:424}
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:1,clientX:0,clientY:190,buttons:1})
  assert.equal(winListeners.get('pointerup')?.size??0,0,'zero-width pointerdown attaches zero drag listeners')
  canvas.onpointermove({isPrimary:true,pointerId:1,clientX:10,clientY:190,buttons:1})
  canvas.onpointerup({isPrimary:true,pointerId:1,clientX:10,clientY:190})
  assert.equal(writes.length,0,'zero-width Edit interaction writes nothing')

  // Zero-height rect in Edit mode: zero writes, zero drag listeners attached
  currentRect={left:0,top:0,width:680,height:0}
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:2,clientX:190,clientY:0,buttons:1})
  assert.equal(winListeners.get('pointerup')?.size??0,0,'zero-height pointerdown attaches zero drag listeners')
  canvas.onpointerup({isPrimary:true,pointerId:2,clientX:190,clientY:0})
  assert.equal(writes.length,0,'zero-height Edit interaction writes nothing')

  // Resize-to-zero mid-drag: pointerdown succeeds on valid rect, then rect collapses to 0 before move/up -> cleans up finishDrag() cleanly with zero writes
  currentRect={left:0,top:0,width:680,height:424}
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:3,clientX:190,clientY:190,buttons:1})
  assert.equal(winListeners.get('pointerup')?.size??0,1,'valid pointerdown attaches drag listener')
  currentRect={left:0,top:0,width:0,height:424}
  canvas.onpointermove({isPrimary:true,pointerId:3,clientX:250,clientY:190,buttons:1})
  canvas.onpointerup({isPrimary:true,pointerId:3,clientX:250,clientY:190})
  assert.equal(writes.length,0,'mid-drag resize-to-zero emits zero NaN writes')
  assert.equal(winListeners.get('pointerup')?.size??0,0,'mid-drag resize-to-zero still finishes drag on pointerup')
  assert.equal(winListeners.get('pointercancel')?.size??0,0,'mid-drag resize-to-zero cleans up pointercancel listener')
  assert.equal(winListeners.get('blur')?.size??0,1,'mid-drag resize-to-zero cleans up extra blur listener')
})

test('ORA-BR-POOL-CLOSED-ENTRYPOINTS • post-onClose watch/accept, rack, edit, fine, strike, and keydown produce zero writes and zero rAF schedules',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldOpt=Object.getOwnPropertyDescriptor(globalThis,'Option')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const makeBtn=()=>{
    const attrs=new Map()
    return {
      disabled:false,hidden:false,textContent:'',
      setAttribute(k,v){attrs.set(k,String(v))},
      getAttribute(k){return attrs.get(k)??null},
      setPointerCapture(){}
    }
  }
  const ctx=new Proxy({canvas:{width:1360,height:848},createRadialGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
  const canvas={
    width:1360,height:848,classList:{toggle(){}},
    getContext:()=>ctx,
    getBoundingClientRect:()=>({left:0,top:0,width:680,height:424}),
    setPointerCapture(){}
  }
  const bySel={
    canvas,
    '[data-hit]':makeBtn(),
    '[data-edit]':makeBtn(),
    '[data-rack]':makeBtn(),
    '[data-aim-controls]':{hidden:false},
    '[data-aim="-1"]':makeBtn(),
    '[data-aim="1"]':makeBtn(),
    '[data-fine]':makeBtn(),
    '[data-edit-pad]':{hidden:true},
    '[data-nudge="up"]':makeBtn(),
    '[data-nudge="left"]':makeBtn(),
    '[data-nudge="down"]':makeBtn(),
    '[data-nudge="right"]':makeBtn(),
    input:{value:'85',parentNode:{hidden:false}},
    select:{value:'0',hidden:true,add(){}}
  }
  const root={innerHTML:'',className:'',querySelector:s=>bySel[s]}
  const closers=[],writes=[],sounds=[]
  let rafCalls=0, watchCb=null
  const fakeDoc={
    hidden:false,
    createElement:tag=>tag==='div'?root:{textContent:''},
    addEventListener(){},
    removeEventListener(){},
  }
  const fakeWin={
    document:fakeDoc,
    addEventListener(){},
    removeEventListener(){},
  }
  Object.defineProperty(globalThis,'document',{value:fakeDoc,configurable:true})
  Object.defineProperty(globalThis,'window',{value:fakeWin,configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:false,addEventListener(){},removeEventListener(){}}),configurable:true})
  Object.defineProperty(globalThis,'Option',{value:function(label,value){this.label=label;this.value=value},configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:()=>{rafCalls++;return rafCalls},configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const fn of closers)fn()
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['Option',oldOpt],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })

  backroom('pool',{
    panel:()=>({append(){}}),
    read:()=>rack(),
    write:(k,v)=>{writes.push([k,v]);return true},
    watch:(k,fn)=>{if(k==='pool')watchCb=fn},
    sound:s=>sounds.push(s),
    onClose:fn=>closers.push(fn)
  })
  assert.equal(typeof watchCb,'function')

  // Close the pool fixture
  for(const fn of closers.splice(0)) fn()
  const rafBefore=rafCalls
  const editPressedBefore=bySel['[data-edit]'].getAttribute('aria-pressed')
  const finePressedBefore=bySel['[data-fine]'].getAttribute('aria-pressed')

  // Late api.watch callback with animated shot & racked states must NOT start rAF loop
  const r=rack()
  const frames=shoot(r.balls,0,.7)
  watchCb({id:'late-shot',balls:frames.at(-1),shot:{from:r.balls,angle:0,power:.7}})
  watchCb({id:'late-rack',balls:r.balls,racked:true})
  assert.equal(rafCalls,rafBefore,'post-close watch/accept schedules zero rAF loops')

  // Post-close UI buttons and keyboard events must be inert
  bySel['[data-rack]'].onclick()
  bySel['[data-hit]'].onclick()
  bySel['[data-edit]'].onclick()
  bySel['[data-fine]'].onclick()
  let prevented=0
  canvas.onkeydown({key:' ',code:'Space',preventDefault(){prevented++}})
  canvas.onkeydown({key:'ArrowRight',code:'ArrowRight',preventDefault(){prevented++}})

  assert.equal(writes.length,0,'post-close entry points perform zero api.write calls')
  assert.equal(sounds.length,0,'post-close entry points emit zero sounds')
  assert.equal(rafCalls,rafBefore,'post-close entry points schedule zero rAF frames')
  assert.equal(prevented,0,'post-close keydown returns early without preventDefault')
  assert.equal(bySel['[data-edit]'].getAttribute('aria-pressed'),editPressedBefore,'post-close edit button does not toggle')
  assert.equal(bySel['[data-fine]'].getAttribute('aria-pressed'),finePressedBefore,'post-close fine button does not toggle')
})

test('ORA-BR-POOL-EDIT-MID-DRAG-AND-ROLLING • editButton.onclick cancels active canvas drags on Edit<->Done toggle and ignores programmatic clicks while rolling',t=>{
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldOpt=Object.getOwnPropertyDescriptor(globalThis,'Option')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const winListeners=new Map(), docListeners=new Map()
  const addTo=(map,ev,fn)=>{if(!map.has(ev))map.set(ev,new Set());map.get(ev).add(fn)}
  const rmFrom=(map,ev,fn)=>{map.get(ev)?.delete(fn)}
  const makeBtn=()=>{
    const attrs=new Map()
    return {
      disabled:false,hidden:false,textContent:'',
      setAttribute(k,v){attrs.set(k,String(v))},
      getAttribute(k){return attrs.get(k)??null},
      setPointerCapture(){}
    }
  }
  const ctx=new Proxy({canvas:{width:1360,height:848},createRadialGradient:()=>({addColorStop(){}})},{get:(o,k)=>o[k]??(()=>{})})
  const canvas={
    width:1360,height:848,classList:{toggle(){}},
    getContext:()=>ctx,
    getBoundingClientRect:()=>({left:0,top:0,width:680,height:424}),
    setPointerCapture(){}
  }
  const bySel={
    canvas,
    '[data-hit]':makeBtn(),
    '[data-edit]':makeBtn(),
    '[data-rack]':makeBtn(),
    '[data-aim-controls]':{hidden:false},
    '[data-aim="-1"]':makeBtn(),
    '[data-aim="1"]':makeBtn(),
    '[data-fine]':makeBtn(),
    '[data-edit-pad]':{hidden:true},
    '[data-nudge="up"]':makeBtn(),
    '[data-nudge="left"]':makeBtn(),
    '[data-nudge="down"]':makeBtn(),
    '[data-nudge="right"]':makeBtn(),
    input:{value:'85',parentNode:{hidden:false}},
    select:{value:'0',hidden:true,add(){}}
  }
  const root={innerHTML:'',className:'',querySelector:s=>bySel[s]}
  const closers=[],writes=[],sounds=[],rafQueue=[]
  const fakeDoc={
    hidden:false,
    createElement:tag=>tag==='div'?root:{textContent:''},
    addEventListener:(ev,fn)=>addTo(docListeners,ev,fn),
    removeEventListener:(ev,fn)=>rmFrom(docListeners,ev,fn),
  }
  const fakeWin={
    document:fakeDoc,
    addEventListener:(ev,fn)=>addTo(winListeners,ev,fn),
    removeEventListener:(ev,fn)=>rmFrom(winListeners,ev,fn),
  }
  Object.defineProperty(globalThis,'document',{value:fakeDoc,configurable:true})
  Object.defineProperty(globalThis,'window',{value:fakeWin,configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:false,addEventListener(){},removeEventListener(){}}),configurable:true})
  Object.defineProperty(globalThis,'Option',{value:function(label,value){this.label=label;this.value=value},configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:cb=>{rafQueue.push(cb);return rafQueue.length},configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const fn of closers)fn()
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['Option',oldOpt],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })

  backroom('pool',{
    panel:()=>({append(){}}),
    read:()=>rack(),
    write:(k,v)=>{writes.push([k,v]);return true},
    watch(){},
    sound:s=>sounds.push(s),
    onClose:fn=>closers.push(fn)
  })

  // (a) Edit -> Done mid-drag must cancel drag cleanly: 0 writes, 0 sounds, 0 leaked drag listeners
  bySel['[data-edit]'].onclick()
  assert.equal(bySel['[data-edit]'].getAttribute('aria-pressed'),'true')
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:1,clientX:190,clientY:190})
  assert.equal(winListeners.get('pointerup')?.size??0,1,'Edit drag attaches window pointerup')
  canvas.onpointermove({isPrimary:true,pointerId:1,buttons:1,clientX:300,clientY:190})
  bySel['[data-edit]'].onclick() // tap Done mid-drag
  assert.equal(winListeners.get('pointerup')?.size??0,0,'Done cleans up window pointerup')
  assert.equal(winListeners.get('pointercancel')?.size??0,0,'Done cleans up window pointercancel')
  assert.equal(winListeners.get('blur')?.size??0,1,'Done cleans up drag blur listener (only base blur remains)')
  canvas.onpointerup({isPrimary:true,pointerId:1,clientX:300,clientY:190})
  assert.equal(writes.length,0,'Edit -> Done mid-drag emits 0 writes')
  assert.equal(sounds.length,0,'Edit -> Done mid-drag emits 0 sounds')

  // (b) Aim -> Edit mid-drag must cancel drag cleanly: 0 writes, 0 sounds, 0 leaked drag listeners
  assert.equal(bySel['[data-edit]'].getAttribute('aria-pressed'),'false')
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:2,clientX:250,clientY:190})
  assert.equal(winListeners.get('pointerup')?.size??0,1,'Aim drag attaches window pointerup')
  canvas.onpointermove({isPrimary:true,pointerId:2,buttons:1,clientX:310,clientY:190})
  bySel['[data-edit]'].onclick() // tap Edit mid-drag
  assert.equal(winListeners.get('pointerup')?.size??0,0,'Edit cleans up window pointerup')
  assert.equal(winListeners.get('pointercancel')?.size??0,0,'Edit cleans up window pointercancel')
  assert.equal(winListeners.get('blur')?.size??0,1,'Edit cleans up drag blur listener')
  canvas.onpointerup({isPrimary:true,pointerId:2,clientX:310,clientY:190})
  assert.equal(writes.length,0,'Aim -> Edit mid-drag emits 0 writes')
  assert.equal(sounds.length,0,'Aim -> Edit mid-drag emits 0 sounds')

  // Exit Edit back to Shoot mode, strike to enter rolling === true, then programmatically call editButton.onclick()
  bySel['[data-edit]'].onclick()
  assert.equal(bySel['[data-edit]'].getAttribute('aria-pressed'),'false')
  bySel['[data-hit]'].onclick()
  assert.equal(writes.length,1,'strike commits shot and enters rolling state')
  assert.equal(bySel['[data-edit]'].disabled,true,'edit button disabled while rolling')
  bySel['[data-edit]'].onclick()
  assert.equal(bySel['[data-edit]'].getAttribute('aria-pressed'),'false','programmatic editButton.onclick() while rolling does not flip Edit mode')
  assert.equal(bySel['[data-edit-pad]'].hidden,true,'editPad stays hidden while rolling')
  assert.equal(bySel.select.hidden,true,'ball select stays hidden while rolling')
  assert.equal(bySel['[data-hit]'].hidden,false,'hit button stays visible while rolling')
})

test('oracle: createPoolAnimator handles fps <= 0 and re-entrant stop() inside onFrame without leaking rAFs',()=>{
  for (const badFps of [0,-15,NaN]) {
    let done=0, pendingCb=null
    const anim=createPoolAnimator({
      fps:badFps,
      raf:cb=>{pendingCb=cb;return 1},
      caf:()=>{pendingCb=null},
      onDone:()=>{done++}
    })
    anim.play([[0,0],[1,1]])
    assert.ok(pendingCb)
    pendingCb(0)
    if (pendingCb) pendingCb(500)
    assert.equal(done,1,`createPoolAnimator must finish cleanly for fps=${badFps}`)
  }

  // Re-entrant stop(false) during play() frame 0 must schedule 0 rAFs and return false
  {
    let rafCalls=0
    const anim=createPoolAnimator({
      raf:()=>{rafCalls++;return rafCalls},
      caf:()=>{},
      onFrame:()=>anim.stop(false),
    })
    const started=anim.play([[0,0],[1,1]])
    assert.equal(started,false,'play() must return false when onFrame stops animator')
    assert.equal(anim.isRunning(),false)
    assert.equal(rafCalls,0,'re-entrant stop() in play() must leak 0 rAFs')
  }

  // Re-entrant stop(false) during step() frame 1 must schedule 0 additional rAFs and return false
  {
    const cbs=[]
    let frameCount=0
    const anim=createPoolAnimator({
      raf:cb=>{cbs.push(cb);return cbs.length},
      caf:()=>{},
      onFrame:()=>{
        frameCount++
        if (frameCount===2) anim.stop(false)
      },
    })
    assert.equal(anim.play([[0,0],[1,1],[2,2]]),true)
    assert.equal(cbs.length,1)
    const stepped=cbs[0](17)
    assert.equal(stepped,false,'step() must return false when onFrame stops animator')
    assert.equal(anim.isRunning(),false)
    assert.equal(cbs.length,1,'re-entrant stop() in step() must schedule 0 extra rAFs')
  }
})

test('oracle: Pool bindHoldButton clears preempted button click suppression on overlapping multi-touch and supports child target via contains()',async t=>{
  const {backroom}=await import('./backroom.mjs')
  const oldDoc=Object.getOwnPropertyDescriptor(globalThis,'document')
  const oldWin=Object.getOwnPropertyDescriptor(globalThis,'window')
  const oldMM=Object.getOwnPropertyDescriptor(globalThis,'matchMedia')
  const oldOpt=Object.getOwnPropertyDescriptor(globalThis,'Option')
  const oldRAF=Object.getOwnPropertyDescriptor(globalThis,'requestAnimationFrame')
  const oldCAF=Object.getOwnPropertyDescriptor(globalThis,'cancelAnimationFrame')
  const winListeners=new Map()
  const addTo=(map,ev,fn)=>{if(!map.has(ev))map.set(ev,new Set());map.get(ev).add(fn)}
  const rmFrom=(map,ev,fn)=>{map.get(ev)?.delete(fn)}
  const mkBtn=()=>{
    const attrs=new Map()
    const child={}
    const btn={
      disabled:false,hidden:false,child,
      setAttribute(k,v){attrs.set(k,String(v))},
      getAttribute(k){return attrs.get(k)??null},
      contains(node){return node===btn || node===child},
      setPointerCapture(){},
    }
    return btn
  }
  const ctx=new Proxy({},{get:(_,k)=>k==='createRadialGradient'||k==='createLinearGradient'?()=>({addColorStop(){}}):()=>{}})
  const canvas={
    width:1360,height:848,
    classList:{toggle(){}},
    getContext:()=>ctx,
    getBoundingClientRect:()=>({left:0,top:0,width:680,height:424}),
    setPointerCapture(){},
  }
  const bySel={
    canvas,
    '[data-hit]':mkBtn(),
    '[data-edit]':mkBtn(),
    '[data-rack]':mkBtn(),
    '[data-aim-controls]':{hidden:false},
    '[data-aim="-1"]':mkBtn(),
    '[data-aim="1"]':mkBtn(),
    '[data-fine]':mkBtn(),
    '[data-edit-pad]':{hidden:true},
    '[data-nudge="up"]':mkBtn(),
    '[data-nudge="left"]':mkBtn(),
    '[data-nudge="down"]':mkBtn(),
    '[data-nudge="right"]':mkBtn(),
    input:{value:'85',parentNode:{hidden:false}},
    select:{value:'0',hidden:true,add(){}}
  }
  const root={innerHTML:'',className:'',querySelector:s=>bySel[s]}
  const closers=[],writes=[]
  const fakeDoc={hidden:false,createElement:tag=>tag==='div'?root:{textContent:''},addEventListener(){},removeEventListener(){}}
  const fakeWin={
    document:fakeDoc,
    addEventListener:(ev,fn)=>addTo(winListeners,ev,fn),
    removeEventListener:(ev,fn)=>rmFrom(winListeners,ev,fn),
  }
  Object.defineProperty(globalThis,'document',{value:fakeDoc,configurable:true})
  Object.defineProperty(globalThis,'window',{value:fakeWin,configurable:true})
  Object.defineProperty(globalThis,'matchMedia',{value:()=>({matches:true,addEventListener(){},removeEventListener(){}}),configurable:true})
  Object.defineProperty(globalThis,'Option',{value:function(label,value){this.label=label;this.value=value},configurable:true})
  Object.defineProperty(globalThis,'requestAnimationFrame',{value:()=>1,configurable:true})
  Object.defineProperty(globalThis,'cancelAnimationFrame',{value(){},configurable:true})
  t.after(()=>{
    for(const fn of closers)fn()
    for(const [k,d] of [['document',oldDoc],['window',oldWin],['matchMedia',oldMM],['Option',oldOpt],['requestAnimationFrame',oldRAF],['cancelAnimationFrame',oldCAF]]){
      if(d)Object.defineProperty(globalThis,k,d);else delete globalThis[k]
    }
  })

  backroom('pool',{
    panel:()=>({append(){}}),
    read:()=>rack(),
    write:(k,v)=>{writes.push(v);return true},
    watch(){},
    sound(){},
    onClose:fn=>closers.push(fn)
  })

  const aimLeft=bySel['[data-aim="-1"]']
  const aimRight=bySel['[data-aim="1"]']
  const hit=bySel['[data-hit]']

  // Overlapping multi-touch: Finger 1 holds aimLeft (-0.06), Finger 2 presses aimRight (+0.06 => net 0)
  aimLeft.onpointerdown({pointerId:10,button:0})
  aimRight.onpointerdown({pointerId:11,button:0})
  // Finger 1 lifts off-button; Finger 2 lifts on aimRight child element (contains() preserves click dedup on aimRight)
  for(const fn of [...(winListeners.get('pointerup')??[])])fn({type:'pointerup',pointerId:10,target:canvas})
  for(const fn of [...(winListeners.get('pointerup')??[])])fn({type:'pointerup',pointerId:11,target:aimRight.child})
  aimRight.onclick({detail:1}) // deduplicated because release happened on aimRight.child
  // Next click on aimLeft MUST NOT be swallowed -> angle becomes -0.06
  aimLeft.onclick({detail:1})
  hit.onclick()
  assert.ok(Math.abs(writes[0].shot.angle - (-0.06)) < 1e-6, `expected -0.06 after preempted aimLeft click, got ${writes[0].shot.angle}`)
})




