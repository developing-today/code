// Local, single-coordinator research fixture. All SQL identifiers are
// generated from a fixed list. Never attach files supplied by a client.
import {DatabaseSync} from 'node:sqlite'
import {join} from 'node:path'
import {existsSync} from 'node:fs'
import {block,boardFor,cabinetPack,cabinetIds,inserter,prefix,scoreFor,verified,width} from './compact-points.mjs'

export const shards=10
export const names=Array.from({length:shards},(_,i)=>'s'+i)
export const stride=100000001
export const ceiling=251*stride
const integer=(n,min,max)=>Number.isSafeInteger(n)&&n>=min&&n<=max
const check=(ok,msg='Invalid stripe state')=>{if(!ok)throw Error(msg)}
const hex=id=>prefix+Buffer.from(id).toString('hex')
const high=100000000
const file=(dir,key)=>join(dir,key+'.sqlite')
const catalog=`
  CREATE TABLE courts(version INTEGER PRIMARY KEY,contents BLOB NOT NULL);
  CREATE TABLE lookup(seq INTEGER PRIMARY KEY,id BLOB NOT NULL CHECK(length(id)=32)) STRICT;
  CREATE TABLE epochs(generation INTEGER PRIMARY KEY,through INTEGER NOT NULL);
  CREATE TABLE owners(generation INTEGER,board INTEGER,shard INTEGER,PRIMARY KEY(generation,board)) WITHOUT ROWID;
  CREATE TABLE pending(ticket INTEGER PRIMARY KEY AUTOINCREMENT,slot INTEGER UNIQUE CHECK(slot=1),generation INTEGER,board INTEGER,src INTEGER,dst INTEGER,phase TEXT);`
const rankSQL=(s,list)=>`SELECT seq,board,score,id,rankKey FROM ${s}.points INDEXED BY ranked
  WHERE rankKey<? AND seq<=? AND board IN (${list.join(',')})
  ORDER BY rankKey DESC LIMIT ?`
const find='SELECT seq FROM lookup WHERE id=? AND seq<=?'
const entry=(db,q,...a)=>db.prepare(q).get(...a)

function transaction(db,fn){
  db.exec('BEGIN IMMEDIATE')
  try {
    const out=fn()
    db.exec('COMMIT')
    return out
  } catch(e){
    if(db.isTransaction)db.exec('ROLLBACK')
    throw e
  }
}

function connect(dir,create) {
  const path=file(dir,'directory')
  check(create?!existsSync(path):existsSync(path),'Missing or existing catalog')
  const db=new DatabaseSync(path,{timeout:5000})
  try{
    db.exec('PRAGMA main.journal_mode=DELETE; PRAGMA main.synchronous=FULL; PRAGMA main.cache_size=-65536; PRAGMA temp_store=FILE')
    for(const s of names){
      const path=file(dir,s)
      check(create?!existsSync(path):existsSync(path),'Missing or existing shard')
      db.prepare('ATTACH DATABASE ? AS '+s).run(path)
      db.exec(`PRAGMA ${s}.journal_mode=DELETE; PRAGMA ${s}.synchronous=FULL; PRAGMA ${s}.cache_size=-8192`)
      check(Object.values(entry(db,'PRAGMA '+s+'.journal_mode'))[0]==='delete','Rollback journal required')
    }
    check(Object.values(entry(db,'PRAGMA main.journal_mode'))[0]==='delete','Rollback journal required')
    return db
  }catch(e){db.close();throw e}
}

// Build an unpublished file set. Temp points shadows the shard tables only
// while compact-points.inserter writes each contiguous digest block.
export function loader(dir) {
  const db=connect(dir,true)
  try{
    db.exec(catalog)
    const roots=cabinetPack(),ids=cabinetIds(roots)
    db.prepare('INSERT INTO courts VALUES(1,?)').run(roots)
    db.exec('CREATE TEMP TABLE points(seq INTEGER PRIMARY KEY,board INTEGER,score INTEGER,id BLOB) STRICT')
    for(const s of names)db.exec(`CREATE TABLE ${s}.points(
      seq INTEGER PRIMARY KEY,board INTEGER NOT NULL,score INTEGER NOT NULL,
      id BLOB NOT NULL CHECK(length(id)=32),
      rankKey INTEGER GENERATED ALWAYS AS (score*${stride}+seq) VIRTUAL) STRICT`)
    const append=inserter(db)
    let n=0,done=false
    function put(first,bytes) {
      check(!done&&first===n+1,'Noncontiguous input')
      db.exec('DELETE FROM temp.points')
      append(first,bytes)
      transaction(db,()=>{
        db.exec('INSERT INTO lookup SELECT seq,id FROM temp.points')
        for(const [i,s] of names.entries())db.exec(`INSERT INTO ${s}.points(seq,board,score,id)
          SELECT seq,board,score,id FROM temp.points WHERE board%10=${i}`)
      })
      n+=bytes.byteLength/32
    }
    function seal(guard=()=>{}) {
      check(!done&&n>=width)
      db.exec('DROP TABLE temp.points')
      guard(true)
      db.exec('CREATE UNIQUE INDEX object_id ON lookup(id)')
      let total=0
      for(const [i,s] of names.entries()){
        guard(false)
        db.exec(`CREATE INDEX ${s}.ranked ON points(rankKey DESC,board);
          CREATE INDEX ${s}.by_board ON points(board,seq)`)
        const row=entry(db,`SELECT count(*) n,sum(board%10<>?) wrong FROM ${s}.points`,i)
        check(row.wrong===0)
        total+=row.n
      }
      check(total===n&&entry(db,'SELECT count(*) n FROM lookup').n===n)
      transaction(db,()=>{
        db.prepare('INSERT INTO epochs VALUES(1,?)').run(n)
        const assign=db.prepare('INSERT INTO owners VALUES(1,?,?)')
        for(let i=0;i<width;i++)assign.run(i,i%shards)
      })
      done=true
    }
    return {put,seal,ids,close:()=>db.close()}
  }catch(e){db.close();throw e}
}

export function openStripes(dir) {
  const db=connect(dir,false)
  try{
    const ids=cabinetIds(entry(db,'SELECT contents FROM courts WHERE version=1').contents)
    const head=()=>entry(db,'SELECT * FROM epochs ORDER BY generation DESC LIMIT 1')
    const pending=()=>entry(db,'SELECT * FROM pending WHERE slot=1')
    const queries=new Map()
    function query(sql) {
      if(!queries.has(sql)){
        if(queries.size>=96)queries.clear()
        queries.set(sql,db.prepare(sql))
      }
      return queries.get(sql)
    }
    function snapshot(cursor) {
      const epoch=cursor??head()
      check(integer(epoch?.generation,1,high)&&integer(epoch.through,1,high),'Invalid generation')
      const prior=query('SELECT through FROM epochs WHERE generation=?').get(epoch.generation)
      check(prior?.through===epoch.through,'Unknown watermark')
      return {generation:epoch.generation,through:epoch.through}
    }
    snapshot()
    function location(board,generation) {
      const record=query('SELECT shard FROM owners WHERE generation=? AND board=?').get(generation,board)
      check(integer(record?.shard,0,shards-1),'Missing placement')
      return record.shard
    }
    function point(id,cursor) {
      check(id instanceof Uint8Array&&id.length===32,'Invalid digest')
      const epoch=snapshot(cursor),hit=query(find).get(id,epoch.through)
      if(!hit)return null
      const shard=location(boardFor(hit.seq),epoch.generation)
      const row=query('SELECT seq,board,score,id FROM '+names[shard]+'.points WHERE seq=?').get(hit.seq)
      check(row&&Buffer.from(id).equals(row.id),'Placement has no matching object')
      const object=verified(ids,row,hex(id))
      return {...row,shard,object}
    }
    function assignments(epoch) {
      const lists=names.map(()=>[])
      const rows=query('SELECT board,shard FROM owners WHERE generation=? ORDER BY board').all(epoch.generation)
      check(rows.length===width,'Incomplete placement')
      for(const [i,row] of rows.entries()){
        check(row.board===i&&integer(row.shard,0,shards-1),'Invalid placement')
        lists[row.shard].push(i)
      }
      return lists
    }
    function globalPage(cursor=null,limit=25) {
      check(integer(limit,1,50),'Invalid limit')
      const epoch=snapshot(cursor)
      const before=cursor===null?ceiling:cursor.before
      check(integer(before,1,ceiling),'Invalid position')
      const candidates=[]
      for(const [i,boards] of assignments(epoch).entries()) {
        if(!boards.length)continue
        const local=query(rankSQL(names[i],boards)).all(before,epoch.through,limit+1)
        for(const r of local)candidates.push({...r,shard:i})
      }
      candidates.sort((a,b)=>b.rankKey-a.rankKey)
      const items=candidates.slice(0,limit)
      for(const r of items)verified(ids,r,hex(r.id))
      const next=candidates.length>limit?{...epoch,before:items.at(-1).rankKey}:null
      return {items,next,epoch,candidates:candidates.length}
    }
    function plans() {
      const e=snapshot(),first=assignments(e)[0]
      const point=db.prepare('EXPLAIN QUERY PLAN '+find).all(Buffer.alloc(32),e.through)
      const ranking=db.prepare('EXPLAIN QUERY PLAN '+rankSQL('s0',first)).all(ceiling,e.through,26)
      return {point:point.map(r=>r.detail),ranking:ranking.map(r=>r.detail)}
    }

    function idle(generation) {
      check(head().generation===generation,'placement_stale')
      check(!pending(),'writes_frozen')
    }
    function freeze(board,dst,generation) {
      return transaction(db,()=>{
        idle(generation)
        check(integer(board,0,width-1)&&integer(dst,0,shards-1),'Invalid move')
        const src=location(board,generation)
        // Old routes may pin a historical destination. Never overwrite it.
        check(!entry(db,'SELECT 1 FROM owners WHERE board=? AND shard=? LIMIT 1',board,dst),'Destination retained')
        check(!entry(db,'SELECT 1 FROM '+names[dst]+'.points WHERE board=? LIMIT 1',board),'Destination occupied')
        db.prepare("INSERT INTO pending VALUES(NULL,1,?,?,?,?,'frozen')").run(generation,board,src,dst)
        return pending()
      })
    }
    function guardMove(generation,ticket) {
      const op=pending()
      check(op&&op.ticket===ticket&&op.generation===generation&&head().generation===generation,'placement_stale')
      check(integer(op.board,0,width-1)&&integer(op.dst,0,shards-1)&&op.src===location(op.board,generation))
      check(!entry(db,'SELECT 1 FROM owners WHERE board=? AND shard=? LIMIT 1',op.board,op.dst),'Destination retained')
      return op
    }
    function verifyMove({src,dst,board}) {
      const e=head(),from=names[src],to=names[dst]
      const expected=Math.floor((e.through-1-board)/width)+1
      check(entry(db,'SELECT count(*) n FROM '+to+'.points WHERE board=?',board).n===expected,'Copy count mismatch')
      let n=0
      const scan=db.prepare(`SELECT a.seq,a.board,a.score,a.id,b.board AS destBoard,b.score AS destScore,
          b.id AS destID,l.id AS routedID FROM ${from}.points a INDEXED BY by_board
          LEFT JOIN ${to}.points b ON b.seq=a.seq LEFT JOIN lookup l ON l.seq=a.seq
          WHERE a.board=? ORDER BY a.seq`)
      for(const r of scan.iterate(board)){
        check(r.seq===board+1+n*width&&r.seq<=e.through&&r.destBoard===board&&r.destScore===r.score&&
          r.destID&&r.routedID&&Buffer.from(r.id).equals(r.destID)&&Buffer.from(r.id).equals(r.routedID),'Copy mismatch')
        verified(ids,r,hex(r.id))
        n++
      }
      check(n===expected,'Source count mismatch')
      return n
    }
    function publish(generation,through,board,dst) {
      db.prepare('INSERT INTO epochs VALUES(?,?)').run(generation+1,through)
      const result=db.prepare(`INSERT INTO owners SELECT ?,board,CASE WHEN board=? THEN ? ELSE shard END
        FROM owners WHERE generation=?`).run(generation+1,board,dst,generation)
      check(result.changes===width,'Incomplete generation')
    }
    function advance({generation,ticket}) {
      return transaction(db,()=>{
        const op=guardMove(generation,ticket)
        if(op.phase==='frozen'){
          db.prepare(`INSERT INTO ${names[op.dst]}.points(seq,board,score,id)
            SELECT seq,board,score,id FROM ${names[op.src]}.points WHERE board=?`).run(op.board)
          db.exec("UPDATE pending SET phase='copied'")
        } else if(op.phase==='copied'){
          verifyMove(op)
          db.exec("UPDATE pending SET phase='verified'")
        } else {
          check(op.phase==='verified')
          // A crash since the previous check must never authorize stale bytes.
          verifyMove(op)
          publish(generation,head().through,op.board,op.dst)
          db.exec('DELETE FROM pending')
        }
        return pending()?.phase??'published'
      })
    }
    function abort({generation,ticket}) {
      transaction(db,()=>{
        const op=guardMove(generation,ticket)
        db.prepare('DELETE FROM '+names[op.dst]+'.points WHERE board=?').run(op.board)
        db.exec('DELETE FROM pending')
      })
    }
    function append(generation) {
      return transaction(db,()=>{
        idle(generation)
        const seq=head().through+1,board=boardFor(seq),score=scoreFor(seq)
        check(seq<=high,'Fixture limit')
        const id=block(ids,seq,1)
        const shard=location(board,generation)
        db.prepare('INSERT INTO lookup VALUES(?,?)').run(seq,id)
        db.prepare('INSERT INTO '+names[shard]+'.points(seq,board,score,id) VALUES(?,?,?,?)').run(seq,board,score,id)
        publish(generation,seq,-1,0)
        return {seq,id,shard}
      })
    }
    return {db,ids,point,globalPage,plans,head,pending,freeze,advance,abort,append,close:()=>db.close()}
  }catch(e){db.close();throw e}
}
