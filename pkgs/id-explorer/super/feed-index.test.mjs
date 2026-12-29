import assert from 'node:assert/strict'
import {DatabaseSync} from 'node:sqlite'
import test from 'node:test'
import {indexActorTargets,intersectionPage,intersectionQuery} from './feed-index.mjs'

function fixture(t) {
  const db=new DatabaseSync(':memory:')
  t.after(()=>db.close())
  db.exec(`CREATE TABLE events(seq INTEGER PRIMARY KEY,actor TEXT,room TEXT,id TEXT,created INTEGER);
    CREATE INDEX event_actor ON events(actor,seq);
    CREATE TABLE post_context(seq INTEGER PRIMARY KEY,target TEXT);`)
  const write=db.prepare('INSERT INTO events VALUES(?,?,?,?,?)')
  const context=db.prepare('INSERT INTO post_context VALUES(?,?)')
  function append(n){
    write.run(n,'a'+n%3,'links','event-'+n,n)
    context.run(n,n%7?'t'+n%4:null)
  }
  for(let i=1;i<=180;i++)append(i)
  indexActorTargets(db)
  indexActorTargets(db)
  return {db,append}
}

test('Reference filter oracle • exclusive pages agree in both directions with inserts between pages',t=>{
  const {db,append}=fixture(t)
  const base={actor:'a1',target:'t1',through:180,limit:3}
  const reference=Array.from({length:180},(_,i)=>i+1).filter(n=>n%3===1&&n%4===1&&n%7)
  for(const [query,expected] of [[base,reference.toReversed()],[{...base,after:1},reference.slice(1)]]) {
    const seq=[]
    let current=query
    while(current) {
      const page=intersectionPage(db,current)
      assert.deepEqual(page,intersectionPage(db,current,false))
      seq.push(...page.items.map(r=>r.seq))
      current=page.cursor
      if(!query.after && seq.length===3)append(181)
    }
    assert.deepEqual(seq,expected)
  }
  assert.equal(intersectionPage(db,{...base,through:181}).items[0].seq,181)
  assert.deepEqual(intersectionPage(db,{...base,actor:'missing'}),{items:[],cursor:null})
  assert.deepEqual(intersectionPage(db,{...base,after:180}),{items:[],cursor:null})
  assert.equal(intersectionPage(db,{...base,limit:reference.length}).cursor,null)
})
test('Input oracle • malformed limits and mixed directions fail, literal actor and target stay bound',t=>{
  const {db}=fixture(t)
  const q={actor:'a1',target:'t1',through:180}
  for(const update of [{actor:''},{target:''},{before:0},{before:1,after:3},{limit:51},
    {limit:0},{limit:2.5},{through:Infinity},{after:-1}])
    assert.throws(()=>intersectionQuery({...q,...update}))
  assert.equal(intersectionPage(db,{...q,actor:"a' or 1=1"}).items.length,0)
  const {sql,args}=intersectionQuery(q)
  const plan=db.prepare('EXPLAIN QUERY PLAN '+sql).all(...args)
  assert.ok(plan.some(r=>/SEARCH super_actor_target USING PRIMARY KEY/.test(r.detail)))
})
