import test from 'node:test'
import assert from 'node:assert/strict'
import {createForums,boardsFor,validScope,SUPER_SCOPE} from './forums.mjs'
import {CHAT_CHANNELS,parseChatChannel,canHearMessage} from './atmosphere.mjs'
import {defaults,options} from './controls.mjs'

function fakeApi(){
  const data=new Map()
  return {data,local:(k,f)=>data.has(k)?structuredClone(data.get(k)):f,save:(k,v)=>data.set(k,structuredClone(v))}
}
test('super and every cabinet have their own boards',()=>{
  assert.ok(boardsFor(SUPER_SCOPE).some(b=>b.id==='announcements'))
  assert.ok(boardsFor('rain-driver').some(b=>b.id==='bugs'))
  assert.notDeepEqual(boardsFor(SUPER_SCOPE),boardsFor('rain-driver'))
  assert.equal(validScope('super'),true)
  assert.equal(validScope('rain-driver'),true)
  assert.equal(validScope('../etc'),false)
  assert.equal(validScope(''),false)
})
test('forums cabinet flow: post topic, list, read, reply — scoped per cabinet',()=>{
  const api=fakeApi();let n=0
  const f=createForums(api,{now:()=>1000,idgen:()=>'id'+(++n)})
  const r=f.postTopic('phpbb',{board:'general',title:'Hello',body:'First post',author:'Drewry'})
  assert.equal(r.ok,true)
  assert.equal(f.listTopics('phpbb','general').length,1)
  assert.equal(f.listTopics('super','general').length,0)
  assert.equal(f.listTopics('chess','general').length,0)
  const rep=f.reply('phpbb',r.topic.id,{body:'Reply!',author:'Felix'})
  assert.equal(rep.ok,true)
  assert.equal(f.getTopic('phpbb',r.topic.id).replies[0].body,'Reply!')
  // persisted through the host adapters, readable by a fresh instance
  assert.equal(createForums(api).listTopics('phpbb').length,1)
})
test('super forum posts stay in super scope; invalid input refused',()=>{
  const f=createForums(fakeApi(),{now:()=>1,idgen:()=>'x1'})
  assert.equal(f.postTopic('super',{board:'announcements',title:'Hi',body:'Welcome'}).ok,true)
  assert.equal(f.postTopic('super',{board:'nope',title:'Hi',body:'x'}).ok,false)
  assert.equal(f.postTopic('super',{board:'general',title:'',body:'x'}).ok,false)
  assert.equal(f.postTopic('../bad',{board:'general',title:'Hi',body:'x'}).ok,false)
  assert.equal(f.reply('super','missing',{body:'x'}).ok,false)
})
test('cabinet chat level: /c parses and only same-cabinet players hear it',()=>{
  assert.ok(CHAT_CHANNELS.cabinet)
  assert.deepEqual(parseChatChannel('/c nice move'),{channel:'cabinet',text:'nice move',explicit:true,prefixed:true})
  const a={id:'a',x:0,y:0,game:'chess'},b={id:'b',x:5000,y:0,game:'chess'},c={id:'c',x:0,y:0,game:'go'},d={id:'d',x:0,y:0,game:''}
  assert.equal(canHearMessage(a,b,'cabinet'),true)
  assert.equal(canHearMessage(a,c,'cabinet'),false)
  assert.equal(canHearMessage(a,d,'cabinet'),false)
  // existing levels still work
  assert.equal(parseChatChannel('/g hi').channel,'global')
  assert.equal(canHearMessage(a,c,'global'),true)
})
test('chat button defaults to bottom and is configurable to top',()=>{
  assert.equal(defaults.chatButton,'bottom')
  assert.equal(options({}).chatButton,'bottom')
  assert.equal(options({chatButton:'top'}).chatButton,'top')
  assert.equal(options({chatButton:'sideways'}).chatButton,'bottom')
})
