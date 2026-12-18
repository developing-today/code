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
