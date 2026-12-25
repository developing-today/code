import assert from 'node:assert/strict'
import test from 'node:test'
import {contacts} from './contacts.mjs'

const user=i=>'u-'+i.toString(16).padStart(32,'0')
const self=user(100),peer=user(1),guest='g-'+'f'.repeat(32)
const account='u-'+'c'.repeat(64)
function fixture(){
  const blocked=new Set(),storage=new Map(),peers=[{id:peer,name:'Mira'},{id:guest,name:'Mira'}]
  const api={player:{id:self},scope:account,owner:()=>api.scope,people:()=>peers,
    online:()=>api.connected,connected:true,safety:{hidden:id=>blocked.has(id)},
    local:(k,f)=>structuredClone(storage.get(api.scope+'.'+k)??f),
    save:(k,v)=>storage.set(api.scope+'.'+k,structuredClone(v)),
    close(){api.closed++;api.exit?.()},closed:0,onClose:f=>api.exit=f,
    log:assert.fail,pose:assert.fail,chat:assert.fail,write:assert.fail}
  return {api,blocked,storage,peers,book:contacts(api)}
}

test('Petnames follow full IDs across public renames, without modifying poses or copying public fields',()=>{
  const {book,storage,peers}=fixture()
  const before=JSON.stringify(peers)
  assert.equal(book.set(peer,'  Cafe\u0301  Owl ',true),'')
  assert.equal(book.label(peers[0]),'★ “Café Owl” · Mira')
  assert.equal(book.label(peers[1]),'Mira')
  assert.equal(book.label(peers[0],true),'★ “Café Owl”')
  assert.equal(JSON.stringify(peers),before)
  assert.deepEqual([...storage.values()],[{owner:self,rows:[{id:peer,pet:'Café Owl',friend:true}]}])
  peers[0].name='Dune'
  assert.equal(book.label(peers[0]),'★ “Café Owl” · Dune')
  assert.equal(book.set(peer,'',true),'')
  assert.equal(book.label(peers[0]),'★ Dune')
  assert.equal(book.set(peer,'',false),'')
  assert.deepEqual(book.list(),[])
})

test('Friends and aliases can be managed while away, blocked rows never authorize or display',()=>{
  const {api,blocked,book,peers}=fixture()
  assert.equal(book.set(peer,'Otter',true),'')
  assert.equal(book.set(guest,'',true),'')
  assert.deepEqual(book.friendIDs(),[peer])
  book.list()[0].pet='rewritten'
  assert.equal(book.get(peer).pet,'Otter')
  blocked.add(peer)
  assert.equal(book.label(peers[0]),'Mira')
  assert.equal(book.get(peer),undefined)
  assert.deepEqual(book.friendIDs(),[])
  assert.ok(book.set(peer,'Other name',true))
  assert.equal(book.list().length,1)
  blocked.delete(peer)
  peers.length=0
  const rebound=contacts(api)
  assert.equal(rebound.get(peer).pet,'Otter')
  assert.equal(rebound.set(peer,'River',false),'')
  assert.ok(rebound.set(user(75),'Absent',true))
  blocked.add(peer)
  assert.equal(rebound.clear(),'')
  blocked.clear()
  assert.deepEqual(contacts(api).list(),[])
})

test('Switches, loss of admission and changed guest keys hide contacts and fence stale edits',()=>{
  const {api,book,peers}=fixture()
  assert.equal(book.set(peer,'Juniper',true),'')
  book.protect()
  api.connected=false
  book.poll()
  assert.equal(api.closed,1)
  assert.deepEqual(book.list(),[])
  assert.ok(book.clear())
  api.connected=true
  assert.equal(book.label(peers[0]),'★ “Juniper” · Mira')
  api.player.id=user(101)
  assert.equal(book.label(peers[0]),'Mira')
  assert.equal(book.set(peer,'stale',true)!=='',true)
  assert.deepEqual(contacts(api).list(),[])
  api.scope='guest'
  api.player.id='g-'+'a'.repeat(32)
  const visitor=contacts(api)
  assert.deepEqual(visitor.list(),[])
  assert.equal(visitor.set(peer,'Sky',true),'')
  api.player.id='g-'+'b'.repeat(32)
  assert.deepEqual(contacts(api).list(),[])
  api.scope=account
  api.player.id=self
  assert.equal(contacts(api).get(peer).pet,'Juniper')
})

test('Bounded schema, concurrent edits, unaffordable writes and whole-list clear',()=>{
  const {api,book,peers}=fixture()
  for(const id of [self,'__proto__','u-abc',guest.slice(-8)])assert.ok(book.set(id,'A',true))
  for(const value of ['\u202EABC','<script>','a'.repeat(21),'X\nY',null,{}])assert.ok(book.set(peer,value,true))
  for(let i=1;i<=64;i++){
    if(i>1)peers.push({id:user(i),name:'Name'})
    assert.equal(book.set(user(i),'Owl',true),'')
  }
  peers.push({id:user(65),name:'Name'})
  assert.match(book.set(user(65),'Owl',true),/full/)
  assert.equal(book.list().length,64)
  const other=contacts(api)
  assert.equal(other.set(peer,'Wren',true),'')
  assert.match(book.set(peer,'Stale',true),/another tab/)
  assert.equal(book.get(peer).pet,'Wren')
  api.save=()=>{}
  assert.match(book.clear(),/storage/)
  assert.equal(book.list().length,64)
})

test('Pagination & JSONL oracle (#27792) • deterministic paging, owner-locked export/import, rejects foreign owner',()=>{
  const {api,book,peers}=fixture()
  for(let i=1;i<=5;i++){
    if(i>1)peers.push({id:user(i),name:'N'+i})
    assert.equal(book.set(user(i),'Pet '+i,i%2===0),'')
  }
  const p1=book.page('',2)
  const p2=book.page(p1.nextCursor,2)
  const p3=book.page(p2.nextCursor,2)
  assert.equal(p1.items.length,2)
  assert.equal(p2.items.length,2)
  assert.equal(p3.items.length,1)
  assert.equal(p3.nextCursor,null)
  const jsonl=book.exportJsonl()
  assert.equal(jsonl.split('\n').length,5)
  assert.equal(book.clear(),'')
  assert.equal(book.importJsonl(jsonl.replaceAll(self,user(99))),'Owner mismatch.')
  assert.equal(book.importJsonl(JSON.stringify({owner:'',peer:user(1),pet:'Bad'})),'Owner mismatch.')
  assert.equal(book.importJsonl(JSON.stringify([self,user(1),'Bad'])),'Malformed JSONL line.')
  assert.equal(book.importJsonl(jsonl),'')
  assert.equal(book.page(null,2).items.length,2)
  assert.equal(book.importJsonl(JSON.stringify({owner:self,peer:user(2),pet:''})),'')
  assert.equal(book.get(user(2)),undefined)
  assert.equal(book.list().length,4)
  assert.equal(book.set(user(3),'Keep',true),'')
  assert.equal(book.importJsonl(JSON.stringify({owner:self,peer:user(3),pet:''})),'')
  assert.equal(book.get(user(3)).pet,'')
  assert.equal(book.get(user(3)).friend,true)
  api.player.id=user(1)
  assert.equal(book.exportJsonl(),'')
})
