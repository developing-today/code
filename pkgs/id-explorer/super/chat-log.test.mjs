import assert from 'node:assert/strict'
import test from 'node:test'
import {SuperWorld} from './world.mjs'
import {clampChatLogLimit,normalizeCabinet,normalizeChatLevel} from './chat-log.mjs'

const alice='u-'+'a'.repeat(32),bob='u-'+'b'.repeat(32)
async function hotel(t){
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires built-in SQLite');return}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const sockets=[]
  const ctx={storage:{sql,transactionSync:fn=>fn(),setAlarm:async()=>{}},
    getWebSockets:()=>sockets.filter(ws=>ws.readyState===1)}
  let world=new SuperWorld(ctx),serial=0
  const post=(ws,m)=>world.webSocketMessage(ws,JSON.stringify(m))
  async function join(user,name,game){
    let a={user,tokens:60,at:clock.now}
    const ws={packets:[],readyState:1,close:()=>{ws.readyState=3},
      send:v=>ws.packets.push(JSON.parse(v)),serializeAttachment:v=>a=structuredClone(v),
      deserializeAttachment:()=>structuredClone(a)}
    sockets.push(ws)
    await post(ws,{type:'hi',key:'a'.repeat(36),name,...(game?{game}:{})})
    assert.equal(ws.packets[0].type,'welcome')
    return ws
  }
  async function log(ws,command){
    clock.now+=500
    await post(ws,{type:'chat-log',request:++serial,...command})
    const reply=ws.packets.filter(m=>m.type==='chat-log').at(-1)
    assert.equal(reply.request,serial)
    return reply
  }
  const chat=async(ws,text)=>{clock.now+=1000;await post(ws,{type:'chat',text})}
  const a=await join(alice,'Alice'),b=await join(bob,'Bob'),guest=await join(null,'Guest')
  return {a,b,guest,sql,clock,chat,join,log,
    world:()=>world,restart:()=>world=new SuperWorld(ctx)}
}

test('chat log oracle • permanent archive per level and cabinet, paged, whisper-private, survives restart and events trim',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,guest,chat,log,sql}=h
  await chat(a,'hello arcade')
  await chat(b,'/g global news')
  await chat(b,'/w secret whisper')
  const driver=await h.join('u-'+'c'.repeat(32),'Driver','rain-driver')
  await chat(driver,'cabinet chat')
  const all=await log(guest,{op:'page'})
  assert.equal(all.mod,false)
  assert.deepEqual(all.entries.map(e=>e.text),
    ['cabinet chat','global news','hello arcade'])
  assert.equal(all.entries[0].cabinet,'rain-driver')
  assert.equal(all.entries[2].cabinet,'super')
  const global=await log(guest,{op:'page',channel:'global'})
  assert.deepEqual(global.entries.map(e=>e.text),['global news'])
  const cabinet=await log(guest,{op:'page',cabinet:'rain-driver'})
  assert.deepEqual(cabinet.entries.map(e=>e.text),['cabinet chat'])
  const ownWhisper=await log(b,{op:'page',channel:'whisper'})
  assert.deepEqual(ownWhisper.entries.map(e=>e.text),['secret whisper'])
  const page1=await log(guest,{op:'page',limit:2})
  assert.equal(page1.entries.length,2)
  assert.ok(page1.next)
  const page2=await log(guest,{op:'page',limit:2,before:page1.next})
  assert.deepEqual(page2.entries.map(e=>e.text),['hello arcade'])
  // The rolling events window can be trimmed away entirely; the archive
  // in the same Cloudflare Durable Object database is permanent.
  sql.exec('DELETE FROM events')
  h.restart()
  const again=await h.join(alice,'Alice')
  const after=await log(again,{op:'page'})
  assert.deepEqual(after.entries.map(e=>e.text),
    ['cabinet chat','global news','hello arcade'])
})

test('chat log oracle • backfill archives chat still in the events window',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {sql,log}=h
  sql.exec("INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?)",
    1799999999000,bob,'chat',JSON.stringify({text:'from before the archive',alias:'Bob',channel:'room'}))
  h.restart()
  const again=await h.join(alice,'Alice')
  const page=await log(again,{op:'page',channel:'room'})
  assert.deepEqual(page.entries.map(e=>e.text),['from before the archive'])
})

test('moderation oracle • mod blocks a message out of the archive, mutes a user out of broadcast and archive',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {a,b,guest,chat,log,sql,clock}=h
  await chat(b,'keep this')
  await chat(b,'block this')
  const seq=guest.packets.filter(m=>m.type==='chat').at(-1).seq
  // Non-mods cannot block or mute.
  assert.match((await log(a,{op:'block-message',seq})).error,/Only a mod/)
  assert.match((await log(a,{op:'mute',peer:bob})).error,/Only a mod/)
  assert.match((await log(guest,{op:'mute',peer:bob})).error,/Only a mod/)
  // Drewry's user is a mod via the canModerate role capability.
  h.world().setRoleAssignment(alice,'curator','system')
  const modPage=await log(a,{op:'page'})
  assert.equal(modPage.mod,true)
  const blocked=await log(a,{op:'block-message',seq})
  assert.equal(blocked.blocked,seq)
  assert.ok(guest.packets.some(m=>m.type==='chat-blocked'&&m.seq===seq))
  const afterBlock=await log(guest,{op:'page'})
  assert.deepEqual(afterBlock.entries.map(e=>e.text),['keep this'])
  const tombstone=sql.exec('SELECT text,blocked FROM chat_log WHERE seq=?',seq)[0]
  assert.deepEqual([tombstone.text,tombstone.blocked],[null,1])
  // Mute: no broadcast, no archive row, sender told why.
  assert.equal((await log(a,{op:'mute',peer:bob})).muted,bob)
  const heard=guest.packets.filter(m=>m.type==='chat').length
  await chat(b,'muted words')
  assert.equal(guest.packets.filter(m=>m.type==='chat').length,heard)
  assert.ok(b.packets.some(m=>m.type==='safety'&&/muted by a mod/.test(m.notice??'')))
  assert.deepEqual((await log(guest,{op:'page'})).entries.map(e=>e.text),['keep this'])
  assert.equal((await log(a,{op:'mutes'})).mutes[0].actor,bob)
  // Timed mute expires; unmute restores immediately.
  await log(a,{op:'mute',peer:bob,minutes:1})
  clock.now+=61000
  await chat(b,'back again')
  assert.deepEqual((await log(guest,{op:'page'})).entries.map(e=>e.text),
    ['back again','keep this'])
  await log(a,{op:'mute',peer:bob})
  assert.equal((await log(a,{op:'unmute',peer:bob})).wasMuted,true)
  await chat(b,'unmuted')
  assert.equal((await log(guest,{op:'page'})).entries[0].text,'unmuted')
})

test('chat log helpers • level, cabinet and limit normalization',()=>{
  assert.equal(normalizeChatLevel('global'),'global')
  assert.equal(normalizeChatLevel('cabinet'),'cabinet')
  assert.equal(normalizeChatLevel('shout'),null)
  assert.equal(normalizeCabinet('Rain-Driver'),'rain-driver')
  assert.equal(normalizeCabinet('../etc'),null)
  assert.equal(normalizeCabinet(''),null)
  assert.equal(clampChatLogLimit(0),1)
  assert.equal(clampChatLogLimit(10000),100)
  assert.equal(clampChatLogLimit('50'),50)
})

