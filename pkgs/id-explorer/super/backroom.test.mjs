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
