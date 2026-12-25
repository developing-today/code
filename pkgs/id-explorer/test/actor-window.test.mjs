import {strict as assert} from 'node:assert'
import test from 'node:test'
import {DatabaseSync} from 'node:sqlite'
import {readFeed,feedQuery} from '../src/graph.mjs'

for(const compact of [false,true])test('Actor windows • exact boundaries in '+(compact?'sealed':'primary')+' history',async t=>{
  const db=new DatabaseSync(':memory:')
  t.after(()=>db.close())
  const fields='target TEXT,category TEXT,image TEXT,quote_id TEXT,preview TEXT'
  db.exec('CREATE TABLE events(seq INTEGER PRIMARY KEY,id TEXT,actor TEXT,room TEXT,created INTEGER,reply TEXT'+
    (compact?','+fields+',pack_label TEXT':'')+'); CREATE INDEX event_actor ON events(actor,seq);')
  if(!compact)db.exec('CREATE TABLE post_context(seq INTEGER PRIMARY KEY,'+fields+');'+
    'CREATE INDEX by_target ON post_context(target,seq) WHERE target IS NOT NULL;'+
    'CREATE TABLE objects(id TEXT PRIMARY KEY,body TEXT,hash TEXT);'+
    'CREATE TABLE blobs(hash TEXT PRIMARY KEY,data BLOB,size INTEGER)')
  const emit=db.prepare('INSERT INTO events(seq,id,actor,room,created'+(compact?',target,preview':'')+
    ') VALUES(?,?,?,?,?'+(compact?',?,?':'')+')')
  const context=compact?null:db.prepare('INSERT INTO post_context(seq,target,preview) VALUES(?,?,?)')
  const topic=n=>[1,255,256,257,512].includes(n)?'id:rare':'id:common'
  for(let n=1;n<=520;n++)for(const [seq,actor] of [[2*n,'a'],[2*n+1,'b']]){
    const extra=[topic(n),'text '+seq]
    emit.run(seq,'post-'+seq,actor,'links',seq,...(compact?extra:[]))
    context?.run(seq,...extra)
  }
  db.exec('PRAGMA query_only=ON')
  const reader={prepare:sql=>({bind:(...args)=>({all:()=>({results:db.prepare(sql).all(...args)})})})}
  for(const count of [0,1,255,256,257,258,512,513])for(const newer of [true,false]){
    const range={first:1,last:2*count+1,...(compact?{format:'preview-v1'}:{})}
    const all=Array.from({length:count},(_,i)=>newer?2*(i+1):2*(count-i))
    for(const target of ['id:rare','id:common','id:absent'])for(const limit of [1,25,50]){
      const p=new URLSearchParams({feed:'mine',target,limit:String(limit)})
      if(newer)p.set('after','1')
      const candidates=all.slice(0,256)
      const hits=candidates.filter(seq=>topic(seq/2)===target)
      const next=hits.length>limit?hits[limit-1]:count>256?candidates[255]:null
      const result=await readFeed(reader,p,'a',range)
      assert.equal(result.next,next)
      assert.deepEqual(result.items.map(row=>row.seq),hits.slice(0,limit))
      assert.ok(result.items.every(r=>r.actor==='a'&&r.target===target&&r.text==='text '+r.seq))
      if(count===257&&limit===25&&target==='id:rare'){
        const {sql,args}=feedQuery(p,'a',range)
        const detail=db.prepare('EXPLAIN QUERY PLAN '+sql).all(...args).map(r=>r.detail)
        assert.match(sql,/LIMIT 257\b/)
        assert.ok(detail.includes('MATERIALIZE candidates'))
        assert.ok(detail.some(s=>s.includes('SEARCH events USING COVERING INDEX event_actor')))
        assert.ok(!detail.some(s=>/^SCAN (events|post_context|x|e)\b/.test(s)))
      }
    }
  }
})
