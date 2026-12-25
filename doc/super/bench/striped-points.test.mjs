import assert from 'node:assert/strict'
import test from 'node:test'
import {mkdtempSync,rmSync,renameSync} from 'node:fs'
import {join} from 'node:path'
import {tmpdir} from 'node:os'
import {block} from './compact-points.mjs'
import {loader,openStripes,ceiling} from './striped-points.mjs'

function fixture(t,n=4095) {
  const dir=mkdtempSync(join(tmpdir(),'super-striping-test-'))
  let active
  function close(){active?.close();active=null}
  t.after(()=>{close();rmSync(dir,{recursive:true,force:true})})
  const build=active=loader(dir)
  const ids=build.ids
  build.put(1,block(ids,1,2048))
  assert.throws(()=>build.put(2050,block(ids,2050,4)),/Noncontiguous/)
  build.put(2049,block(ids,2049,n-2048))
  build.seal()
  close()
  function open(){close();return active=openStripes(dir)}
  return {open,close,dir,n,id:seq=>block(ids,seq,1)}
}
function oracle(n) {
  const points=Array.from({length:n},(_,i)=>({seq:i+1,score:(Math.floor(i/256)*127+57)%251}))
  return points.sort((a,b)=>b.score-a.score||b.seq-a.seq).map(r=>r.seq)
}

test('Global score pages • every tied rank exactly once across copy, switch, append and reopen',t=>{
  const {open,n,id}=fixture(t)
  let s=open()
  const expected=oracle(n)
  const first=s.globalPage(null,49)
  assert.deepEqual(first.items.map(row=>row.seq),expected.slice(0,49))
  const pin=s.globalPage(first.next,49)
  const ticket=s.freeze(255,6,1)
  assert.equal(ticket.phase,'frozen')
  assert.throws(()=>s.append(1),/writes_frozen/)
  assert.equal(s.advance(ticket),'copied')
  s=open()
  assert.equal(s.point(id(256)).shard,5)
  assert.deepEqual(s.globalPage(first.next,49),pin)
  assert.equal(s.advance(ticket),'verified')
  s=open()
  assert.equal(s.advance(ticket),'published')
  assert.equal(s.head().generation,2)
  assert.equal(s.point(id(256)).shard,6)
  assert.equal(s.point(id(256),first.epoch).shard,5)
  assert.throws(()=>s.advance(ticket),/placement_stale/)
  assert.throws(()=>s.freeze(255,5,2),/Destination retained/)
  assert.throws(()=>s.append(1),/placement_stale/)
  const added=s.append(2)
  assert.equal(added.seq,4096)
  assert.equal(added.shard,6)
  s=open()
  assert.equal(s.point(added.id,first.epoch),null)
  assert.equal(s.point(added.id).seq,n+1)
  assert.deepEqual(s.globalPage(first.next,49),pin)
  const all=first.items.map(r=>r.seq)
  let cursor=first.next
  for(let i=0;cursor&&i<100;i++){
    const chunk=s.globalPage(cursor,49)
    assert.deepEqual(chunk.epoch,first.epoch)
    assert.ok(chunk.candidates<=500)
    all.push(...chunk.items.map(r=>r.seq))
    cursor=chunk.next
  }
  assert.equal(cursor,null)
  assert.deepEqual(all,expected)
  assert.deepEqual(s.globalPage().items.map(r=>r.seq),oracle(n+1).slice(0,25))
})

test('Failed move • corrupt destination rejected even after prior verification, abort preserves old ownership',t=>{
  const {open,id}=fixture(t)
  let s=open()
  const old=s.point(id(1))
  const ticket=s.freeze(0,3,1)
  assert.equal(s.advance(ticket),'copied')
  assert.equal(s.advance(ticket),'verified')
  s.db.exec('UPDATE s3.points SET id=zeroblob(32) WHERE seq=1')
  s=open()
  assert.throws(()=>s.advance(ticket),/Copy mismatch/)
  assert.equal(s.head().generation,1)
  assert.deepEqual(s.point(id(1)),old)
  assert.throws(()=>s.append(1),/writes_frozen/)
  s.abort(ticket)
  assert.equal(s.db.prepare('SELECT count(*) n FROM s3.points WHERE board=0').get().n,0)
  const fresh=s.freeze(0,3,1)
  assert.notEqual(fresh.ticket,ticket.ticket)
  assert.throws(()=>s.abort(ticket),/placement_stale/)
  assert.throws(()=>s.advance(ticket),/placement_stale/)
  s.abort(fresh)
  assert.deepEqual(s.point(id(1)),old)
})

test('Atomic publication • an interrupted owner switch rolls back and remains resumable',t=>{
  const {open,id}=fixture(t)
  let s=open()
  const ticket=s.freeze(0,1,1)
  s.advance(ticket)
  s.advance(ticket)
  s.db.exec("CREATE TRIGGER refuse BEFORE INSERT ON owners WHEN new.generation=2 AND new.board=127 BEGIN SELECT RAISE(ABORT,'interrupted'); END")
  assert.throws(()=>s.advance(ticket),/interrupted/)
  s=open()
  assert.equal(s.pending().phase,'verified')
  assert.equal(s.head().generation,1)
  assert.equal(s.db.prepare('SELECT count(*) n FROM owners WHERE generation=2').get().n,0)
  assert.equal(s.point(id(1)).shard,0)
  s.db.exec('DROP TRIGGER refuse')
  assert.equal(s.advance(s.pending()),'published')
  assert.equal(s.point(id(1)).shard,1)
})

test('Integrity • invalid cursor, tampered routing, unreadable shard and interrupted append fail closed',t=>{
  const {open,close,id,n,dir}=fixture(t)
  const s=open()
  const cursor=s.globalPage().next
  for(const extra of [{generation:0},{generation:4},{through:n-1},{before:0},{before:ceiling+1},{before:NaN}]){
    assert.throws(()=>s.globalPage({...cursor,...extra}))
  }
  for(const limit of [0,51,1.5])assert.throws(()=>s.globalPage(null,limit))
  assert.throws(()=>s.point(new Uint8Array(31)))
  s.db.exec("CREATE TRIGGER fail_append BEFORE INSERT ON epochs WHEN new.generation=2 BEGIN SELECT RAISE(ABORT,'interrupted append'); END")
  assert.throws(()=>s.append(1),/interrupted append/)
  assert.equal(s.db.prepare('SELECT count(*) n FROM lookup').get().n,n)
  assert.equal(s.db.prepare('SELECT count(*) n FROM s5.points WHERE seq=4096').get().n,0)
  s.db.exec('UPDATE owners SET shard=2 WHERE generation=1 AND board=0')
  assert.throws(()=>s.point(id(1)),/Placement has no matching object/)
  s.db.exec('DELETE FROM owners WHERE generation=1 AND board=10')
  assert.throws(()=>s.globalPage(),/Incomplete placement/)
  close()
  renameSync(join(dir,'s9.sqlite'),join(dir,'unavailable'))
  assert.throws(()=>open(),/Missing or existing shard/)
})
