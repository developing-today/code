import assert from 'node:assert/strict'
import test from 'node:test'
import {createHash} from 'node:crypto'
import {SuperWorld,superRequest} from './world.mjs'
import {directory} from './places-server.mjs'

const roomActor=who=>'u-'+createHash('sha256').update('super:'+who).digest('hex').slice(0,32)
const ids=['1','2','3','4'].map(n=>'u-'+n.repeat(64))
const [owner,friend,visitor,other]=ids.map(roomActor)
const origin='https://local.invalid'
async function dbFor(t){
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires built-in SQLite');return}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  return {sql,transactionSync(fn){
    db.exec('BEGIN')
    try{const result=fn();db.exec('COMMIT');return result}
    catch(error){db.exec('ROLLBACK');throw error}
  }}
}

test('directory oracle • one verified owner allocates one route, malformed and unknown targets never allocate a room',async t=>{
  const storage=await dbFor(t)
  if(!storage)return
  const calls=[]
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({fetch(req){
      calls.push(key)
      if(key==='places-v1'){
        assert.equal(req.headers.has('Upgrade'),false)
        return directory(storage.sql,req)
      }
      return Response.json({actor:req.headers.get('X-Super-Actor'),place:req.headers.get('X-Super-Place'),url:req.url})
    }})
  }}
  const go=(qs,who)=>superRequest(new Request(origin+'/api/super/world'+qs,
    {headers:{Origin:origin,Upgrade:'websocket','X-Super-Actor':owner,'X-Super-Place':other}}),env,who)
  const target='?place='+owner
  const official=await (await go('',null)).json()
  assert.equal(official.place,null)
  assert.equal(official.actor,null)
  assert.deepEqual(calls,['official-v1'])
  for(const qs of ['?place=bad',target+'&place='+friend,'?place=','?place='+other+'&invite=bad']){
    assert.ok((await go(qs,ids[0])).status>=400)
  }
  assert.equal((await go(target,null)).status,403)
  assert.equal((await go(target,'u-'+'0'.repeat(64))).status,403)
  assert.deepEqual(calls,['official-v1'])
  assert.equal((await go(target,ids[1])).status,403)
  assert.deepEqual(calls,['official-v1','places-v1'])
  for(const identity of [ids[0],ids[0],ids[1]]){
    const r=await (await go(target,identity)).json()
    assert.equal(r.place,owner)
    assert.equal(r.actor,roomActor(identity))
    assert.equal(r.url,origin+'/api/super/world')
    assert.equal(calls.at(-1),'place-v1:'+owner)
  }
  assert.equal(storage.sql.exec('SELECT count(*) n FROM places')[0].n,1)
})

async function hotel(t) {
  const storage=await dbFor(t)
  if(!storage)return
  const sockets=[]
  const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
  let world=new SuperWorld(ctx),clock=Date.now(),request=0
  t.mock.method(Date,'now',()=>clock)
  async function post(ws,m) {
    clock+=1000
    await world.webSocketMessage(ws,JSON.stringify(m))
    return ws.packets.at(-1)
  }
  async function join(user,extra={}){
    let data={user,place:owner,at:clock,tokens:35}
    const ws={readyState:1,packets:[],close(code){ws.code=code;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),serializeAttachment:a=>data=structuredClone(a),
      deserializeAttachment:()=>structuredClone(data)}
    sockets.push(ws)
    await post(ws,{type:'hi',place:owner,expected:user,key:'a'.repeat(36),name:'Visitor',...extra})
    return ws
  }
  const command=(ws,op,rev,fields={})=>post(ws,{type:'place',op,request:++request,rev,...fields})
  const configure=(ws,rev,settings)=>command(ws,'configure',rev,{name:'North window',public:false,allow:[],block:[],...settings})
  return {join,post,command,configure,sql:storage.sql,restore(){world=new SuperWorld(ctx)}}
}

test('admission oracle • no welcome, anchor, profile, fixture or actor replacement until authorized',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {join,sql,command,post}=h
  const a=await join(owner)
  assert.deepEqual(a.packets[0].place,{owner,name:'Side room',public:false,rev:0,invited:false,allow:[],block:[]})
  for(const extra of [{},{invite:'password'},{invite:'0'.repeat(64)},{place:friend},{expected:undefined}]){
    const denied=await join(friend,extra)
    assert.equal(denied.code,4004)
    assert.deepEqual(denied.packets,[])
  }
  assert.equal(sql.exec('SELECT count(*) n FROM anchors')[0].n,1)
  assert.equal(sql.exec('SELECT count(*) n FROM events')[0].n,1)
  const token=await command(a,'rotate',0)
  assert.match(token.invite,/^[a-f0-9]{64}$/)
  const member=await join(friend,{invite:token.invite})
  assert.equal(member.packets[0].type,'welcome')
  assert.deepEqual(Object.keys(member.packets[0].place).sort(),['name','owner','public','rev'])
  assert.ok((await command(member,'rotate',1)).error)
  const denied=await join(friend,{invite:'0'.repeat(64)})
  assert.equal(denied.code,4004)
  assert.equal(member.readyState,1)
  await post(a,{type:'chat',text:'hello'})
  assert.equal(member.packets.at(-1).type,'chat')
  assert.ok(!JSON.stringify(member.deserializeAttachment()).includes(token.invite))
  assert.ok(!JSON.stringify(sql.exec('SELECT * FROM place_settings')).includes(token.invite))
  assert.ok(!JSON.stringify(sql.exec('SELECT * FROM events')).includes(token.invite))
  assert.ok(!JSON.stringify(member.packets).includes(token.invite))
})

test('policy oracle • revision conflict, list validation, signed public access, activation and immediate revocation',async t=>{
  const h=await hotel(t)
  if(!h)return
  const {join,command,configure,post}=h
  const a=await join(owner)
  for(const bad of [{name:' '},{name:'a'.repeat(41)},{password:'guess'},{public:'yes'},{block:[owner]},
    {allow:[other,other]},{allow:[friend],block:[friend]},{allow:['guest']},
    {allow:Array.from({length:65},(_,i)=>'u-'+i.toString(16).padStart(32,'0'))}]){
    assert.ok((await configure(a,0,bad)).error)
  }
  const token=await command(a,'rotate',0)
  assert.equal(token.place.invited,true)
  assert.equal((await configure(a,0,{})).place.rev,1)
  await configure(a,1,{allow:[friend],block:[other]})
  const b=await join(friend)
  const c=await join(visitor,{invite:token.invite})
  assert.equal(b.readyState,1)
  assert.equal(c.readyState,1)
  assert.equal((await join(other,{invite:token.invite})).code,4004)
  h.restore()
  const second=await command(a,'rotate',2)
  assert.notEqual(second.invite,token.invite)
  assert.equal(c.code,4004)
  assert.equal(c.deserializeAttachment().player,undefined)
  assert.equal(b.readyState,1)
  assert.equal((await join(visitor,{invite:token.invite})).code,4004)
  const next=await join(visitor,{invite:second.invite})
  const result=await command(a,'revoke',3)
  assert.equal(result.place.invited,false)
  assert.equal(result.invite,undefined)
  assert.equal(next.code,4004)
  await configure(a,4,{public:true,block:[friend]})
  assert.equal(b.code,4004)
  const publicMember=await join(other)
  assert.equal(publicMember.packets[0].place.name,'North window')
  const last=await configure(a,5,{public:false})
  assert.equal(last.place.rev,6)
  assert.equal(publicMember.code,4004)
  const n=publicMember.packets.length
  await post(a,{type:'chat',text:'only the owner'})
  assert.equal(publicMember.packets.length,n)
  assert.ok(!JSON.stringify(b.packets).includes(second.invite))
})
