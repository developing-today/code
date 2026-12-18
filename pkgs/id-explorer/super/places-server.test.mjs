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

test('S15.7 gating, NPC rejection, #27793 directory lifecycle & #27792 friends group oracle',async t=>{
  const {evaluateAccess,hashPassword,prefixShard,openFriends}=await import('./places-server.mjs')
  const {isNpcId,isReservedServiceId,NPC_COUNT_AT_LAUNCH,getActiveNpcActors}=await import('./themes/roles.mjs')
  assert.equal(NPC_COUNT_AT_LAUNCH,0)
  assert.deepEqual(getActiveNpcActors(),[])
  for(const bad of ['ai','ai1','AI-9','npc','bot_2'])assert.equal(isNpcId(bad),true)
  assert.equal(isReservedServiceId('s-shop'),true)

  const h=await hotel(t)
  if(!h)return
  const {join,command,configure,sql}=h
  // Directory migration from legacy single-column table, quota, lookup rate limit, delete/restore/transfer
  const legacyStorage=await dbFor(t)
  legacyStorage.sql.exec('CREATE TABLE places(owner TEXT PRIMARY KEY)')
  legacyStorage.sql.exec('INSERT INTO places VALUES(?)',owner)
  const qRes=await directory(legacyStorage.sql,new Request('https://super.internal/quota',{method:'POST'}),{quota:2})
  assert.equal((await qRes.json()).active,1)
  const reqFor=(path,actor,target=owner,extra={})=>new Request('https://super.internal'+path,{
    method:'POST',headers:{'X-Super-Place':target,'X-Super-Actor':actor,...extra}
  })
  assert.equal(directory(legacyStorage.sql,reqFor('/registered',friend,friend),{quota:2}).status,204)
  assert.equal(directory(legacyStorage.sql,reqFor('/registered',visitor,visitor),{quota:2}).status,507)
  assert.equal(directory(legacyStorage.sql,reqFor('/delete',owner,owner)).status,200)
  assert.equal(directory(legacyStorage.sql,reqFor('/registered',visitor,owner)).status,403)
  assert.equal(directory(legacyStorage.sql,reqFor('/restore',owner,owner)).status,200)
  assert.equal(directory(legacyStorage.sql,reqFor('/registered',visitor,owner)).status,204)
  assert.equal(directory(legacyStorage.sql,reqFor('/registered',visitor,owner),{lookupLimit:2}).status,429)
  assert.equal(directory(legacyStorage.sql,reqFor('/transfer',owner,owner,{'X-Super-Target':other})).status,200)
  assert.equal(directory(legacyStorage.sql,reqFor('/unknown',owner,owner)).status,403)
  assert.ok(Number.isInteger(prefixShard(owner,16))&&prefixShard(owner,16)>=0&&prefixShard(owner,16)<16)

  // Password, friends group, coin, achievement & title gating with explicit refusal reasons
  const a=await join(owner)
  assert.ok((await configure(a,0,{public:true,password:'plain-forbidden'})).error)
  const pw=await command(a,'setPassword',0,{password:'maple-leaf'})
  assert.equal(pw.place.passwordProtected,true)
  assert.equal(JSON.stringify(pw).includes('maple-leaf'),false)
  assert.equal((await join(friend,{reasons:1})).packets[0].reason,'not_listed')
  await configure(a,1,{public:true,minCoins:10,requiredAchievements:['reception_greeter'],requiredTitles:['Patron']})
  assert.equal((await join(friend,{password:'wrong',reasons:1})).packets[0].reason,'password_invalid')
  assert.equal((await join(friend,{password:'maple-leaf',reasons:1})).packets[0].reason,'coins_required')

  // Evaluate pure access oracle directly for remaining gates + NPC denial
  const policy={owner,name:'VIP',public:false,rev:2,allow:[],block:[],epoch:0,hash:null,
    passwordHash:hashPassword('secret'),groupId:'friends',minCoins:5,
    requiredAchievements:['shop_artisan'],requiredTitles:['Artisan']}
  assert.equal(evaluateAccess(policy,'ai1',{},{}).reason,'npc_forbidden')
  assert.equal(evaluateAccess(policy,friend,{password:'secret'},{isGroupMember:()=>false}).reason,'group_required')
  assert.equal(evaluateAccess(policy,friend,{password:'secret'},{isGroupMember:()=>true,coinBalance:()=>5,hasAchievement:()=>false}).reason,'achievement_required')
  assert.equal(evaluateAccess(policy,friend,{password:'secret'},{isGroupMember:()=>true,coinBalance:()=>5,hasAchievement:()=>true,hasTitle:()=>false}).reason,'title_required')
  assert.equal(evaluateAccess(policy,friend,{password:'secret'},{isGroupMember:()=>true,coinBalance:()=>5,hasAchievement:()=>true,hasTitle:()=>true}).allowed,true)

  // Server-backed mutual friendships & private petname pagination + JSONL export/import (#27792)
  const f=openFriends(sql)
  assert.equal(f.isMutualFriend(owner,friend),false)
  assert.equal(f.request(owner,friend).state,'requested')
  assert.equal(f.isMutualFriend(owner,friend),false)
  assert.equal(f.accept(friend,owner).state,'accepted')
  assert.equal(f.isMutualFriend(owner,friend),true)
  assert.equal(f.setPetname(owner,friend,'Maple Owl').pet,'Maple Owl')
  // Petnames stay private to owner and never leak to peer
  assert.equal(f.listPetnames(friend).items.length,0)
  const exported=f.exportPetnamesJsonl(owner)
  assert.equal(exported.count,1)
  assert.equal(f.importPetnamesJsonl(other,exported.jsonl).error,'Owner mismatch.')
  // Cursor pagination past 64 friends
  for(let i=1;i<=70;i++){
    const id='u-'+i.toString(16).padStart(32,'0')
    f.request(owner,id)
    f.accept(id,owner)
  }
  const p1=f.list(owner,{limit:50})
  const p2=f.list(owner,{cursor:p1.nextCursor,limit:50})
  assert.equal(p1.items.length,50)
  assert.ok(p1.nextCursor)
  assert.ok(p2.items.length>=21)
  assert.equal(f.revoke(owner,friend).state,'none')
  assert.equal(f.isMutualFriend(owner,friend),false)

  // Owner delete evicts active visitors with 4004 'place_deleted'
  await configure(a,2,{public:true,minCoins:0,requiredAchievements:[],requiredTitles:[]})
  await command(a,'clearPassword',3)
  const guest=await join(friend)
  assert.equal(guest.readyState,1)
  const del=await command(a,'delete',4)
  assert.equal(del.place.status,'deleted')
  assert.equal(guest.code,4004)
  assert.equal((await join(friend,{reasons:1})).packets[0].reason,'place_deleted')
})
