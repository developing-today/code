import assert from 'node:assert/strict'
import test from 'node:test'
import {DatabaseSync} from 'node:sqlite'
import {descriptor,pack,unpack} from '../../../pkgs/id-explorer/graph/pack.mjs'
import {block,cabinetIds,cabinetPack,direct,hit,inserter,leader,page,prefix,schema,top,verified} from './compact-points.mjs'

test('Compact properties • full IDs, canonical subjects and damaged rows',()=>{
  const packed=cabinetPack()
  const ids=cabinetIds(packed)
  assert.equal(new Set(ids).size,256)
  const graph=unpack(packed)
  const keys=block(ids,1,2)
  assert.equal(keys.length,64)
  for(const n of [1,2]){
    const row={seq:n,board:n-1,score:57}
    const expected={kind:'property',key:'round/'+n,subject:ids[n-1],value:57}
    const id=prefix+keys.subarray(32*(n-1),32*n).toString('hex')
    assert.equal(id,descriptor(expected))
    const obj=verified(ids,row,id)
    assert.deepEqual(obj,expected)
    graph.objects.set(id,obj)
    assert.throws(()=>verified(ids,{...row,score:58},id))
    assert.throws(()=>verified(ids,{...row,board:n},id))
    assert.throws(()=>verified(ids,row,ids[0]))
  }
  assert.equal(unpack(pack(graph,true)).objects.size,258)
  const broken=packed.slice()
  broken[broken.length-1]^=1
  assert.throws(()=>cabinetIds(broken))
  for(const [first,n] of [[0,1],[1,-1],[1,32769],[100000000,2],[1,1.25]])
    assert.throws(()=>block(ids,first,n),RangeError)
})

test('Compact properties • point seeks, top order, exclusive cursor, unique rebuild and atomic append',t=>{
  const db=new DatabaseSync(':memory:')
  t.after(()=>db.close())
  const ids=cabinetIds(cabinetPack())
  db.exec(schema)
  const append=inserter(db)
  const bytes=block(ids,1,8192)
  append(1,bytes)
  db.exec(direct)
  db.exec(leader)
  const row=db.prepare(hit).get(bytes.subarray(0,32))
  assert.deepEqual({...row},{seq:1,board:0,score:57})
  assert.equal(db.prepare(hit).get(block(ids,8193,1)),undefined)
  const expected=Array.from({length:32},(_,i)=>({score:(57+127*i)%251,seq:i*256+1}))
    .sort((a,b)=>b.score-a.score||b.seq-a.seq)
  const first=db.prepare(top).all(0)
  assert.equal(first.length,26)
  const cursor=first[24]
  const rest=db.prepare(page).all(0,cursor.score,cursor.seq)
  assert.equal(first[25].seq,rest[0].seq)
  assert.deepEqual([...first.slice(0,25),...rest].map(({score,seq})=>({score,seq})),expected)
  const bad=block(ids,8193,129)
  bad.set(bytes.subarray(0,32),128*32)
  assert.throws(()=>append(8193,bad),/UNIQUE/)
  assert.equal(db.prepare('SELECT count(*) AS n FROM points').get().n,8192)
  assert.throws(()=>append(8193,bytes.subarray(1)))
  db.exec('DROP INDEX point_id; DROP INDEX board_top')
  append(8193,block(ids,8193,129))
  db.exec(direct)
  db.exec(leader)
  assert.equal(db.prepare('SELECT count(*) AS n FROM points').get().n,8321)
  assert.equal(db.prepare(hit).get(block(ids,8321,1)).seq,8321)
})
