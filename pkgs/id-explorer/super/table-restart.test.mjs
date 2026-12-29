// Exercise real SuperWorld message handling and a fresh SQLite connection.
// Sockets substitute for network transport. Seed only the players' arrival
// anchors, never fixture state or event history.
import test from 'node:test'
import assert from 'node:assert/strict'
import {DatabaseSync} from 'node:sqlite'
import {mkdtempSync,rmSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {SuperWorld} from './world.mjs'
import {rack,place,shoot,chessStart,legal,move} from './backroom.mjs'

const stations={
  pool:[[407,1310],[665,1310]],
  chess:[[550,1468],[550,1612]],
  fridge:[[446,1715],[416,1715]]
}
async function hotel(t,key) {
  const dir=mkdtempSync(join(tmpdir(),'super-fixtures-'))
  const file=join(dir,'hotel.sqlite')
  let db,world
  const sockets=[]
  const exec=(q,...args)=>db.prepare(q).all(...args)
  const ctx={getWebSockets:()=>sockets,storage:{sql:{exec},transactionSync(fn){
    db.exec('BEGIN IMMEDIATE')
    try {
      const result=fn()
      db.exec('COMMIT')
      return result
    } catch(error) {
      db.exec('ROLLBACK')
      throw error
    }
  }}}
  t.after(()=>{try{db?.close()}finally{rmSync(dir,{recursive:true,force:true})}})
  function open(){
    db=new DatabaseSync(file)
    world=new SuperWorld(ctx)
  }
  open()
  const post=(ws,data)=>world.webSocketMessage(ws,JSON.stringify(data))
  async function joinRoom(user,anchor) {
    if(anchor)exec('INSERT INTO anchors VALUES(?,?,?,?,?)',user,...anchor,0,Date.now())
    let saved={user,at:Date.now(),tokens:35}
    const ws={
      readyState:1,packets:[],send:s=>ws.packets.push(JSON.parse(s)),
      serializeAttachment:a=>{saved=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(saved),
      close:()=>{ws.readyState=3}
    }
    sockets.push(ws)
    await post(ws,{type:'hi',key:'a'.repeat(36),name:user,expected:user})
    const welcome=ws.packets[0]
    assert.equal(welcome.type,'welcome')
    assert.equal(welcome.player.id,user)
    if(anchor)assert.deepEqual([welcome.player.x,welcome.player.y],anchor)
    return ws
  }
  const [one,two]=stations[key]
  const a=await joinRoom('alice',one),b=await joinRoom('bob',two)
  const spectator=await joinRoom('observer')
  const edit=(ws,rev,value)=>post(ws,{type:'edit',key,rev,value})
  const log=()=>exec("SELECT actor,payload FROM events WHERE kind='edit' ORDER BY seq")
    .map(row=>({actor:row.actor,...JSON.parse(row.payload)}))
  const fixture=()=>{
    const [row]=exec('SELECT rev,value FROM fixtures WHERE key=?',key)
    return row && {rev:row.rev,value:JSON.parse(row.value)}
  }
  const last=ws=>ws.packets.at(-1)
  function restart(){
    for(const ws of sockets)world.webSocketClose(ws,1000)
    sockets.length=0
    db.close()
    open()
  }
  async function race(first,other){
    // Both messages were prepared against revision zero. Arrival order
    // chooses one winner. A stale sender receives the committed value.
    await Promise.all([edit(a,0,first),edit(b,0,other)])
    const accepted={type:'edit',key,rev:1,value:first}
    assert.deepEqual(last(a),accepted)
    assert.deepEqual(last(b),{...accepted,error:'Changed by another player'})
    assert.deepEqual(last(spectator),accepted)
    assert.deepEqual(log(),[{actor:'alice',key,rev:1,value:first}])
    assert.deepEqual(fixture(),{rev:1,value:first})
  }
  async function recover(rev,value){
    restart()
    const entrant=await joinRoom('later')
    assert.deepEqual(entrant.packets[0].state[key],{rev,value})
    const returning=await joinRoom('bob')
    assert.deepEqual(returning.packets[0].state[key],{rev,value})
    assert.deepEqual(fixture(),{rev,value})
    await edit(returning,rev-1,value)
    assert.equal(last(returning).error,'Changed by another player')
    assert.equal(last(returning).rev,rev)
    assert.equal(log().length,rev)
    return returning
  }
  return {a,b,spectator,edit,log,fixture,last,race,recover,exec,joinRoom,
    hibernate(){world=new SuperWorld(ctx)}}
}

test('Pool restart oracle • manual setup, simultaneous shot and rack, spectator replay, durable positions and no score',async t=>{
  const h=await hotel(t,'pool')
  const from=place(rack().balls,3,101,151)
  assert.deepEqual(from[3],[101,151])
  const edit={id:'manual',balls:from}
  const rackAgain={id:'rack',...rack(),racked:true}
  await h.race(edit,rackAgain)
  const angle=0,power=.86
  const shot={id:'break',balls:shoot(from,angle,power).at(-1),shot:{from,angle,power}}
  assert.notDeepEqual(shot.balls,from)
  await Promise.all([h.edit(h.b,1,shot),h.edit(h.a,1,rackAgain)])
  assert.equal(h.last(h.a).error,'Changed by another player')
  const seen=h.last(h.spectator)
  assert.equal(seen.rev,2)
  assert.deepEqual(seen.value,shot)
  assert.deepEqual(shoot(seen.value.shot.from,seen.value.shot.angle,seen.value.shot.power).at(-1),shot.balls)
  const player=await h.recover(2,shot)
  await h.edit(player,2,rackAgain)
  assert.deepEqual(h.fixture(),{rev:3,value:rackAgain})
  await h.recover(3,rackAgain)
  assert.deepEqual(h.log().map(e=>[e.key,e.rev,e.actor]),[['pool',1,'alice'],['pool',2,'bob'],['pool',3,'bob']])
  assert.deepEqual(h.exec('SELECT key FROM fixtures').map(r=>r.key),['pool'])
  for(const entry of h.log())assert.equal('score' in entry.value,false)
})

function play(state,from,to) {
  const next=legal(state).find(m=>m.from===from&&m.to===to)
  assert.ok(next,'Expected legal chess move')
  return move(state,next)
}

test('Chess restart oracle • seats share one position, a flip preserves turn and a late opponent can continue',async t=>{
  const h=await hotel(t,'chess')
  const opening=play(chessStart(),52,36)
  await h.race(opening,play(chessStart(),51,35))
  const flipped={...opening,flipped:true}
  await h.edit(h.b,1,flipped)
  assert.deepEqual(h.last(h.a).value,flipped)
  assert.equal(flipped.ep,44)
  assert.equal(flipped.turn,'b')
  assert.equal(flipped.rights,'KQkq')
  h.hibernate()
  const late=await h.joinRoom('late')
  assert.deepEqual(late.packets[0].state.chess,{rev:2,value:flipped})
  const resumed=await h.recover(2,flipped)
  const response=play(resumed.packets[0].state.chess.value,12,28)
  await h.edit(resumed,2,response)
  assert.equal(response.turn,'w')
  assert.equal(response.flipped,true)
  assert.deepEqual(response.last,[12,28])
  await h.recover(3,response)
  assert.deepEqual(h.log().map(e=>e.value.board),[opening.board,opening.board,response.board])
})

test('Fridge restart oracle • remote and malformed edits are refused, only open or closed survives a restart',async t=>{
  const h=await hotel(t,'fridge')
  await h.edit(h.spectator,0,{open:true})
  assert.equal(h.last(h.spectator).error,'Move closer to the fixture')
  await h.edit(h.a,0,{open:true,contents:['juice']})
  assert.equal(h.last(h.a).error,'Invalid fixture')
  assert.equal(h.fixture(),undefined)
  assert.deepEqual(h.log(),[])
  await h.race({open:true},{open:false})
  const player=await h.recover(1,{open:true})
  await h.edit(player,1,{open:false})
  await h.recover(2,{open:false})
  assert.deepEqual(h.log().map(row=>row.value),[{open:true},{open:false}])
})

test('Commit oracle • a failed fixture write rolls back its log row and never broadcasts a phantom revision',async t=>{
  const h=await hotel(t,'fridge')
  const before=h.spectator.packets.length
  h.exec("CREATE TEMP TRIGGER refuse BEFORE INSERT ON fixtures BEGIN SELECT RAISE(ABORT,'fixture failure'); END")
  await assert.rejects(h.edit(h.a,0,{open:true}),/fixture failure/)
  assert.equal(h.spectator.packets.length,before)
  assert.equal(h.fixture(),undefined)
  assert.deepEqual(h.log(),[])
  h.exec('DROP TRIGGER refuse')
  await h.edit(h.b,0,{open:true})
  assert.equal(h.last(h.spectator).rev,1)
  await h.recover(1,{open:true})
})

test('Table authority • illegal edits leave the SQLite fixture, event stream and spectators untouched',async t=>{
  const h=await hotel(t,'chess')
  const opening=play(chessStart(),52,36)
  await h.edit(h.a,0,opening)
  const count=h.spectator.packets.length
  const previous=h.log()
  await h.edit(h.b,1,{...opening,flipped:true,ep:-1})
  assert.deepEqual(h.last(h.b),{type:'edit',key:'chess',rev:1,value:opening,error:'Illegal board update'})
  assert.equal(h.spectator.packets.length,count)
  assert.deepEqual(h.log(),previous)
  await h.recover(1,opening)
})

test('Table authority • a rejected impulse leaves no footprint and a corrected shot persists across restart',async t=>{
  const h=await hotel(t,'pool')
  const {balls:from}=rack()
  const shot={from,angle:0,power:.86}
  const counterfeit={id:'old-solver',balls:Array(16).fill(null),shot}
  const count=h.spectator.packets.length
  await h.edit(h.a,0,{...counterfeit,shot:{...shot,power:2}})
  assert.equal(h.last(h.a).error,'Illegal pool update')
  assert.equal(h.spectator.packets.length,count)
  assert.deepEqual(h.log(),[])
  assert.equal(h.fixture(),undefined)
  await h.edit(h.b,0,counterfeit)
  const value={balls:shoot(from,0,.86).at(-1),shot}
  assert.deepEqual(h.last(h.b),{type:'edit',key:'pool',rev:1,value})
  assert.deepEqual(h.last(h.spectator),h.last(h.b))
  assert.deepEqual(h.log(),[{actor:'bob',key:'pool',rev:1,value}])
  await h.recover(1,value)
})

test('ORA-TABLE-RESTART • #27752/S13.10 rejected pool edits, shots and score field leave zero rows across restart',async t=>{
  const h=await hotel(t,'pool')
  const {balls:from}=rack()
  const twoBall=place(place(from,1,150,110),2,210,110)
  const pocketed=from.slice(); pocketed[1]=null
  const overlap=from.slice(); overlap[1]=[190,190]
  const oob=from.slice(); oob[1]=[53,200]
  const oobShape=from.slice(); oobShape[1]=[51,200]
  const fakeRack={balls:place(from,1,150,110),racked:true}
  const staleFrom=place(from,3,101,151)
  const missingCue=[null,...from.slice(1)]
  const rejected=[
    [{balls:twoBall},'Illegal pool update'],
    [{balls:pocketed},'Illegal pool update'],
    [{balls:overlap},'Illegal pool update'],
    [{balls:oob},'Illegal pool update'],
    [{balls:oobShape},'Invalid fixture'],
    [fakeRack,'Illegal pool update'],
    [{balls:from,shot:{from:staleFrom,angle:0,power:.5}},'Illegal pool update'],
    [{balls:from,shot:{from,angle:0,power:0}},'Illegal pool update'],
    [{balls:missingCue,shot:{from:missingCue,angle:0,power:.5}},'Illegal pool update'],
    [{balls:from,score:100},'Invalid fixture']
  ]
  for(const [i,[payload,err]] of rejected.entries()){
    const actor=await h.joinRoom('tester-'+i,stations.pool[0])
    const beforeLen=actor.packets.length
    const count=h.spectator.packets.length
    await h.edit(actor,0,payload)
    assert.equal(actor.packets.length,beforeLen+1,'rejection '+i+' must reply explicitly')
    assert.equal(h.last(actor).error,err,'rejection '+i)
    assert.equal(h.spectator.packets.length,count)
    assert.deepEqual(h.log(),[])
    assert.equal(h.fixture(),undefined)
  }
  const valid={id:'ok',balls:place(from,1,150,110)}
  await h.edit(h.b,0,valid)
  await h.recover(1,valid)
})

test('ORA-TABLE-RESTART • #27752 rejected chess turn, promotion, castle, rights and flip+reset leave zero rows across restart',async t=>{
  const h=await hotel(t,'chess')
  const opening=play(chessStart(),52,36)
  await h.edit(h.a,0,opening)
  const count=h.spectator.packets.length
  const previous=h.log()
  const wrongTurn=move({...opening,turn:'w'},{from:51,to:35})
  const forgedPromo={...opening,board:opening.board.replace('P','Q')}
  const badCastle={...opening,board:move(opening,{from:4,to:6}).board}
  const forgedRights={...opening,rights:'q'}
  const flipAndReset={...chessStart(),flipped:true}
  for(const bad of [wrongTurn,forgedPromo,badCastle,forgedRights,flipAndReset]){
    await h.edit(h.b,1,bad)
    assert.equal(h.last(h.b).error,'Illegal board update')
    assert.equal(h.spectator.packets.length,count)
    assert.deepEqual(h.log(),previous)
  }
  await h.recover(1,opening)
})
