// Synthetic quota boundaries shared by local node:sqlite and the isolated
// workerd test. Never include this fixture in the hotel release.
import {openSafety} from './safety.mjs'

export function capacityFixture(sql){
  const run=(q,...args)=>sql.exec(q,...args)
  const day=86400000,now=1800000000000
  const id=i=>'u-'+i.toString(16).padStart(32,'0')
  const visitor=i=>({user:id(i),player:{id:id(i)}})
  const peer=id(10001),proof='11111111-1111-4111-8111-111111111111'
  const roster=()=>[{id:peer}]
  const check=(ok,label)=>{if(!ok)throw Error(label)}
  run('CREATE TABLE events(seq INTEGER PRIMARY KEY,actor TEXT,at INTEGER,kind TEXT,payload TEXT)')
  const room=openSafety(sql)
  // Fill one room with real key shapes. Block #48 and the room's last
  // available block and report go through the production handler.
  run(`WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<4094)
    INSERT INTO room_blocks SELECT 'u-'||printf('%032x',1+CAST(x/48 AS INTEGER)),
    'u-'||printf('%032x',x+10001),'Test',? FROM n`,now+30*day)
  const block={op:'block',peer}
  const full=room.handle(visitor(1),block,now,roster).blocks
  check(full?.length===48&&full.some(row=>row.peer===peer&&row.alias==='Visitor'),'unnamed visitor as block #48')
  check(room.handle(visitor(1),{...block,peer:id(9000)},now,()=>[{id:id(9000)}]).error?.includes('full'),'owner cap')
  check(room.handle(visitor(500),block,now,roster).blocks?.length===1,'block #4096')
  check(room.handle(visitor(501),block,now,roster).error?.includes('full'),'room cap')
  check(room.excluded(peer,now).has(id(1))&&room.excluded(id(1),now).has(peer),'reciprocal exclusion')
  check(room.list(id(501),now).length===0,'private list leaked across accounts')
  run(`WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1023)
    INSERT INTO room_reports SELECT 'u-'||printf('%032x',x+1000),x,?,'Other','Test',?,?,? FROM n`,
    peer,now,now,now+7*day)
  run(`INSERT INTO events VALUES(1,?,?,'chat',?)`,peer,now,JSON.stringify({proof,text:'Test'}))
  const report={op:'report',seq:1,proof,reason:'Other'}
  check(room.handle(visitor(1),report,now,roster).filed,'report #1024')
  check(room.handle(visitor(2),report,now,roster).error?.includes('full'),'report cap')
  run(`WITH RECURSIVE n(x) AS (VALUES(2) UNION ALL SELECT x+1 FROM n WHERE x<24)
    INSERT INTO events SELECT x,'u-'||printf('%032x',x),?,'chat','{"text":"Test"}' FROM n`,now)
  check(room.slow(id(500), 'Another',now),'room spam gate')
  check(!room.slow(id(500),'Another',now+1000),'room spam recovery')
  function read(){
    const size=room.list(id(1),now).length
    check(size===48&&room.excluded(peer,now).size===2,'load changed block membership')
    check(room.slow(id(500),'Another',now),'load changed spam gate')
    return size
  }
  function expire(){
    const count=table=>[...run('SELECT count(*) AS n FROM '+table)][0].n
    room.expire(now+7*day-1)
    check(count('room_reports')===1024,'reports expired early')
    for(let i=1;i<=4;i++){
      room.expire(now+7*day)
      check(count('room_reports')===1024-i*256,'report batch')
    }
    check(count('room_blocks')===4096,'blocks expired early')
    for(let i=1;i<=16;i++){
      room.expire(now+30*day)
      check(count('room_blocks')===4096-i*256,'block batch')
    }
    return 'cleared'
  }
  return {read,expire}
}
