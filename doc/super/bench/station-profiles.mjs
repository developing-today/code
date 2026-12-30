// Run explicitly with Node 24 on Fleet. This SQLite fixture measures profile
// cardinality and a single long history, not a populated 100M-row graph.
import assert from 'node:assert/strict'
import {DatabaseSync} from 'node:sqlite'
import {openRegistration} from '../../../pkgs/id-explorer/super/registration.mjs'
import {WAREHOUSE_W} from '../../../pkgs/id-explorer/super/tube.mjs'

const db=new DatabaseSync(':memory:')
const sql={exec:(q,...values)=>db.prepare(q).all(...values)}
const profiles=655360
const id=(prefix,n)=>prefix+'-'+String(n).padStart(32,'0')
const signed=id('u',1),active=id('g',1),home={x:0,y:0},now=4e9
const open=()=>openRegistration(sql,{isActiveGuest:key=>key===active})
const store=open()
db.exec('CREATE TABLE events(seq INTEGER PRIMARY KEY, actor TEXT, kind TEXT, payload TEXT)')
const start=performance.now()
for(const prefix of ['g','u']){
  sql.exec(`WITH RECURSIVE sample(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM sample WHERE i<?)
    INSERT INTO super_stops_meta SELECT printf('%s-%032d',?,i),?,1,1,1,1,i FROM sample`,
    profiles,prefix,Number(prefix==='g'))
}
db.exec('INSERT INTO super_stop_rows SELECT actor,0,0,1,1 FROM super_stops_meta')
const insertMs=performance.now()-start
const add=(actor,x)=>store.register({id:actor,x:x*WAREHOUSE_W,y:0},{x,y:0},{x:101,y:0},now)
const before=performance.now()
assert.equal(add(id('g',profiles+1),0).greeting,'INITIALIZED')
const newGuestMs=performance.now()-before
assert.equal(store.permits(active,home),true)
assert.equal(store.permits(id('g',2),home),false)
assert.equal(add(id('u',profiles+1),0).greeting,'INITIALIZED')
for(const guest of [0,1]){
  const [{n}]=sql.exec('SELECT count(*) AS n FROM super_stops_meta WHERE guest=?',guest)
  assert.equal(n,profiles+(guest?0:1))
}
for(let i=1;i<1280;i++)assert.equal(add(signed,i*4).warning,false)
const fresh=open()
let page=fresh.restore(signed,home,now)
assert.equal(page.warned,true)
assert.equal(page.entries.length,128)
assert.ok(page.entries.some(p=>p.x===0))
const seen=new Set(),elapsed=[]
for(;;){
  for(const p of page.entries)seen.add(p.x)
  if(!page.hasMore)break
  const cursor=page.nextCursor,t=performance.now()
  page=fresh.listPage(signed,cursor)
  elapsed.push(performance.now()-t)
  assert.ok(!page.hasMore||page.nextCursor<cursor)
}
assert.equal(seen.size,1280)
assert.equal(fresh.permits(signed,{x:4,y:0}),true)
assert.equal(fresh.deleteActor(signed).deletedStops,1280)
assert.equal(open().restore(signed,home,now).total,0)
assert.equal(fresh.permits(active,home),true)
const bytes=sql.exec('PRAGMA page_count')[0].page_count*sql.exec('PRAGMA page_size')[0].page_size
console.log(JSON.stringify({profilesPerTier:profiles,stops:seen.size,insertMs,newGuestMs,
  coldPages:elapsed.length,maxPageMs:Math.max(...elapsed),bytes}))
db.close()
