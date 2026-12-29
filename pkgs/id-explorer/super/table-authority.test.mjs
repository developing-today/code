import test from 'node:test'
import assert from 'node:assert/strict'
import {chessStart,legal,move,rack,place,shoot} from './backroom.mjs'
import {tableTransition} from './table-authority.mjs'

const chess=(prior,next)=>tableTransition('chess',prior,next)
const pool=(prior,next)=>tableTransition('pool',prior,next)
function play(...line) {
  let state=chessStart()
  for(const [from,to] of line) {
    const option=legal(state).find(m=>m.from===from&&m.to===to)
    assert.ok(option)
    const next=move(state,option)
    assert.deepEqual(chess(state,next),next)
    state=next
  }
  return state
}

test('Chess authority • move, flip and reset each have distinct legal transitions',()=>{
  const start=chessStart(),e4=play([52,36])
  const {last,...legacy}=e4
  assert.deepEqual(chess(undefined,legacy),e4)
  for(const bad of [{rights:'KQk'},{turn:'w'},{last:[52,35]},{ep:-1},{flipped:true},
    {board:e4.board.replace('P','Q')}])assert.equal(chess(start,{...e4,...bad}),null)
  const flip={...e4,flipped:true}
  assert.deepEqual(chess(e4,flip),flip)
  assert.equal(chess(e4,{...flip,last:[50,36]}),null)
  assert.equal(chess(e4,{...flip,turn:'w'}),null)
  assert.equal(chess(flip,start),null)
  const reset={...start,flipped:true}
  assert.equal(chess(flip,{...reset,last}),null)
  assert.deepEqual(chess(flip,reset),reset)
})

test('Chess authority • en passant, castling, underpromotion and no reply after mate',()=>{
  play([52,36],[8,16],[36,28],[11,27],[28,19])
  play([52,36],[12,28],[62,45],[1,18],[61,34],[6,21],[60,62])
  const board=Array(64).fill('.')
  board[60]='K'
  board[4]='k'
  board[8]='P'
  const position={...chessStart(),rights:'',board:board.join('')}
  const knight=move(position,{from:8,to:0,promote:'N'})
  assert.deepEqual(chess(position,knight),knight)
  assert.equal(chess(position,move(position,{from:8,to:0})),null)
  const mate=play([53,45],[12,28],[54,38],[3,39])
  assert.equal(chess(mate,move(mate,{from:48,to:40})),null)
  assert.deepEqual(chess(mate,chessStart()),chessStart())
})

test('Pool authority • manual placements cannot replace a layout, pocket, overlap or fake a rack',()=>{
  const start=rack()
  const manual={balls:place(start.balls,1,150,110)}
  assert.deepEqual(pool(undefined,manual),manual)
  assert.deepEqual(pool(manual,start),start)
  assert.equal(pool(start,{...manual,racked:true}),null)
  assert.equal(pool(start,{balls:place(manual.balls,2,200,110)}),null)
  for(const point of [null,[190,190],[54,54],[53,200]]) {
    const balls=start.balls.slice()
    balls[1]=point
    assert.equal(pool(start,{balls}),null)
    if(!point)assert.deepEqual(pool({balls},manual),manual)
  }
})

test('Pool authority • require current cue and impulse, derive final positions even for a legacy client',()=>{
  const {balls:from}=rack()
  const shot={from,angle:0,power:.86}
  const balls=shoot(from,0,.86).at(-1)
  const next={id:'break',balls,shot}
  assert.deepEqual(pool(undefined,next),next)
  assert.deepEqual(pool(undefined,{...next,balls:from}),{balls,shot})
  assert.equal(pool(undefined,{...next,racked:true}),null)
  assert.equal(pool(next,next),null)
  assert.equal(pool(next,{...next,id:'second'}),null)
  for(const power of [-.1,0,1.01])assert.equal(pool(undefined,{...next,shot:{...shot,power}}),null)
  const missing=[null,...from.slice(1)]
  assert.equal(pool({balls:missing},{...next,shot:{...shot,from:missing}}),null)
})

function rng(seed) {
  let a=seed>>>0
  return ()=>{
    a=(a+0x6d2b79f5)>>>0
    let t=Math.imul(a^a>>>15,1|a)
    t=(t+Math.imul(t^t>>>7,61|t))^t
    return ((t^t>>>14)>>>0)/4294967296
  }
}

test('ORA-CHESS-SPECIAL • #27752 white and black promotions, queenside/black castling, check/rights blocks and pinned EP',()=>{
  const mk=(pieces,extra={})=>{
    const b=Array(64).fill('.')
    for(const [sq,p] of Object.entries(pieces)) b[sq]=p
    return {...chessStart(),board:b.join(''),rights:'',ep:-1,flipped:false,...extra}
  }
  // White Q/R/B/N promotions.
  const wp=mk({60:'K',4:'k',8:'P'},{turn:'w'})
  for(const promote of ['Q','R','B','N']){
    const next=move(wp,{from:8,to:0,promote})
    assert.equal(next.board[0],promote)
    assert.deepEqual(chess(wp,next),next)
  }
  assert.equal(chess(wp,move(wp,{from:8,to:0})),null)
  // Black q/r/b/n promotions.
  const bp=mk({60:'K',4:'k',55:'p'},{turn:'b'})
  for(const promote of ['Q','R','B','N']){
    const next=move(bp,{from:55,to:63,promote})
    assert.equal(next.board[63],promote.toLowerCase())
    assert.deepEqual(chess(bp,next),next)
  }
  assert.equal(chess(bp,move(bp,{from:55,to:63})),null)
  // White queenside castle & black kingside/queenside castle.
  const wq=mk({60:'K',56:'R',4:'k'},{turn:'w',rights:'Q'})
  assert.ok(legal(wq).some(m=>m.from===60&&m.to===58))
  const wqDone=move(wq,{from:60,to:58})
  assert.equal(wqDone.board[59],'R')
  assert.deepEqual(chess(wq,wqDone),wqDone)
  const bk=mk({60:'K',4:'k',0:'r',7:'r'},{turn:'b',rights:'kq'})
  assert.ok(legal(bk).some(m=>m.from===4&&m.to===6))
  assert.ok(legal(bk).some(m=>m.from===4&&m.to===2))
  assert.deepEqual(chess(bk,move(bk,{from:4,to:6})),move(bk,{from:4,to:6}))
  assert.deepEqual(chess(bk,move(bk,{from:4,to:2})),move(bk,{from:4,to:2}))
  // Castling blocked out of, through, and into check.
  for(const rookSq of [58,59,60]){
    const attacked=mk({60:'K',56:'R',4:'k',[rookSq-48]:'r'},{turn:'w',rights:'Q'})
    assert.equal(legal(attacked).some(m=>m.from===60&&m.to===58),false,'blocked castle with rook on '+rookSq)
    assert.equal(chess(attacked,move(attacked,{from:60,to:58})),null)
  }
  // Lost rights after rook move or capture of corner rook.
  const rookMove=move(mk({60:'K',56:'R',4:'k'},{turn:'w',rights:'Q'}),{from:56,to:57})
  assert.equal(rookMove.rights,'')
  const rookCap=move(mk({60:'K',56:'R',4:'k',48:'r'},{turn:'b',rights:'Q'}),{from:48,to:56})
  assert.equal(rookCap.rights,'')
  // Black en passant legal.
  const bep=mk({60:'K',4:'k',35:'p',36:'P'},{turn:'b',ep:44})
  const bepMove=legal(bep).find(m=>m.from===35&&m.to===44)
  assert.ok(bepMove)
  const bepNext=move(bep,bepMove)
  assert.equal(bepNext.board[36],'.')
  assert.equal(bepNext.board[44],'p')
  assert.deepEqual(chess(bep,bepNext),bepNext)
  // Pinned en passant rejected (horizontal rook pin on rank 5).
  const pinned=mk({32:'K',35:'P',36:'p',39:'r',4:'k'},{turn:'w',ep:28})
  assert.equal(legal(pinned).some(m=>m.from===35&&m.to===28),false)
  assert.equal(chess(pinned,move(pinned,{from:35,to:28})),null)
})

test('ORA-CHESS-MBT • seeded 100-ply random walk enforces legal move, flip and single-field mutation rejection',()=>{
  const rand=rng(0xc4e55101)
  let plies=0
  for(let g=0;g<4;g++){
    let state=chessStart()
    for(let step=0;step<25;step++){
      const moves=legal(state)
      if(!moves.length)break
      const chosen=moves[Math.floor(rand()*moves.length)]
      const next=move(state,chosen)
      assert.deepEqual(chess(state,next),next)
      const flipped={...next,flipped:!next.flipped}
      assert.deepEqual(chess(next,flipped),flipped)
      // Single-field mutations must be rejected.
      assert.equal(chess(state,{...next,turn:state.turn}),null)
      assert.equal(chess(state,{...next,flipped:!next.flipped}),null)
      assert.equal(chess(state,{...next,rights:next.rights==='KQkq'?'KQk':'KQkq'}),null)
      assert.equal(chess(state,{...next,ep:next.ep===63?62:63}),null)
      state=next
      plies++
    }
  }
  assert.ok(plies>=80,'expected substantial random walk, got '+plies)
})

test('ORA-POOL-PBT • 100 seeded shots and manual edits recompute outcomes, preserve valid ids and reject illegal mutations',()=>{
  const rand=rng(0x9001a111)
  const start=rack().balls
  for(let i=0;i<100;i++){
    const angle=(rand()*2-1)*Math.PI,power=0.05+rand()*0.95
    const expected=shoot(start,angle,power).at(-1)
    const tampered=Array(16).fill(null)
    const res=pool({balls:start},{id:'shot-'+i,balls:tampered,shot:{from:start,angle,power}})
    assert.deepEqual(res,{balls:expected,shot:{from:start,angle,power}})
    assert.equal('id' in res,false,'mismatched shot strips id for client correction')
    const idx=1+Math.floor(rand()*15)
    const target=place(start,idx,90+rand()*300,90+rand()*200)
    if(target!==start){
      const edit={id:'edit-'+i,balls:target}
      assert.deepEqual(pool({balls:start},edit),edit)
      assert.equal(pool({balls:start},{...edit,racked:true}),null)
    }
    const two=target.map((b,k)=>k===0&&b?[120,120]:b)
    if(target!==start)assert.equal(pool({balls:start},{balls:two}),null)
    const oob=start.slice()
    oob[1]=[53,200]
    assert.equal(pool({balls:start},{balls:oob}),null)
    const oobHi=start.slice()
    oobHi[1]=[627,200]
    assert.equal(pool({balls:start},{balls:oobHi}),null)
  }
})

test('Pool authority • rejects null/malformed payloads, mismatched ball counts, and non-finite coordinates without throwing',()=>{
  const start=rack().balls
  assert.equal(pool(undefined,null),null)
  assert.equal(pool(undefined,'bad'),null)
  assert.equal(pool(undefined,{}),null)
  assert.equal(pool(undefined,{balls:start.slice(0,5)}),null)
  assert.equal(pool(undefined,{balls:[...start,[100,100]]}),null)
  assert.equal(pool(undefined,{shot:'bad'}),null)
  assert.equal(pool(undefined,{shot:{angle:0,power:0.5,from:null}}),null)
  for(const badPoint of [[Number.NaN,100],[Number.POSITIVE_INFINITY,100],[100],'bad']) {
    const balls=start.slice()
    balls[1]=badPoint
    assert.equal(pool({balls:start},{balls}),null)
  }
})
