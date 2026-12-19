import {test} from 'node:test'
import assert from 'node:assert/strict'
import {rack,place,shoot,chessStart,move,legal,tablePoint,pickBall} from './backroom.mjs'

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
  while(rafQueue.length) rafQueue.shift()(performance.now()+10000)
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
  while(rafQueue.length) rafQueue.shift()(performance.now()+10000)
  // Listener cleanup on close.
  canvas.onpointerdown({isPrimary:true,button:0,pointerId:5,clientX:190,clientY:190,buttons:1})
  assert.equal(winListeners.get('pointerup')?.size,1,'window pointerup attached for pointer 5')
  for(const fn of closers.splice(0))fn()
  for(const set of winListeners.values()) assert.equal(set.size,0,'window listeners cleaned up on close')
})

test('ORA-BR-POOL-SCORELESS • S11.4/S13.10 pool engine and UI remain strictly scoreless and untutorialized',()=>{
  const r=rack()
  assert.equal('score' in r,false)
  assert.equal('rank' in r,false)
  assert.equal('leaderboard' in r,false)
  const moved=place(r.balls,1,150,150)
  assert.equal(Array.isArray(moved),true)
  const frames=shoot(r.balls,0,.7)
  for(const frame of frames){
    assert.equal(Array.isArray(frame),true)
    assert.equal(frame.length,16)
  }
  const src=readFileSync(new URL('./backroom.mjs',import.meta.url),'utf8')
  const poolSrc=src.slice(src.indexOf('function pool('),src.indexOf('const color='))
  assert.doesNotMatch(poolSrc,/score|leaderboard|high score|points|tutorial|how to play|winner|win\b/i)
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
