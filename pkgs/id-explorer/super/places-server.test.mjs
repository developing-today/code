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

test('R2 hardening oracle • roles s- guard, directory /delete 404 & /transfer tombstone, password rules & eviction, atomic importPetnamesJsonl',async t=>{
  const {evaluateAccess,hashPassword,friendsRoute,loadPlace,openFriends}=await import('./places-server.mjs')
  const {hasCapability,assertCapability,isNpcTarget,assignRole,createRoleRegistry}=await import('./themes/roles.mjs')
  // Reserved service IDs cannot wield capabilities
  assert.equal(hasCapability({id:'s-shopkeeper',role:'curator'},'canCurateArcade'),false)
  assert.equal(hasCapability({actorId:'s-123',role:'curator'},'canCurateArcade'),false)
  assert.throws(()=>assertCapability({id:'s-shopkeeper',role:'curator'},'canCurateArcade'))
  assert.equal(isNpcTarget('alice',{id:'ai1'}),true)
  assert.equal(isNpcTarget('alice',{actorId:'npc-1'}),true)
  const reg=createRoleRegistry()
  assert.equal(assignRole(reg,'isPrototypeOf','curator',{systemToken:reg.systemToken}).ok,false)
  assert.equal(assignRole(reg,'toLocaleString','curator',{systemToken:reg.systemToken}).ok,false)

  // Password NFC normalization, whitespace/zero-width/BiDi rejection, short password reason, no pass-the-hash
  assert.equal(hashPassword('    '),null)
  assert.equal(hashPassword('\u200b\u200b\u200b\u200b'),null)
  assert.equal(hashPassword('a\u202ebcd'),null)
  assert.equal(hashPassword('café'),hashPassword('cafe\u0301'))
  const pwPolicy={owner,name:'Pw',public:true,rev:0,allow:[],block:[],epoch:0,hash:null,pwEpoch:1,passwordHash:hashPassword('secret')}
  assert.equal(evaluateAccess(pwPolicy,friend,{},{}).reason,'password_required')
  assert.equal(evaluateAccess(pwPolicy,friend,{password:'ab'},{}).reason,'password_invalid')
  assert.equal(evaluateAccess(pwPolicy,friend,{passwordHash:pwPolicy.passwordHash},{}).reason,'password_required')
  assert.equal(evaluateAccess(pwPolicy,friend,{password:'secret'},{}).allowed,true)

  // Active visitor evicted immediately on setPassword rotation
  const h=await hotel(t)
  if(!h)return
  const a=await h.join(owner)
  await h.configure(a,0,{public:true})
  const vis=await h.join(friend)
  assert.equal(vis.readyState,1)
  await h.command(a,'setPassword',1,{password:'winter-ice'})
  assert.equal(vis.code,4004)
  const vis2=await h.join(friend,{password:'winter-ice'})
  assert.equal(vis2.readyState,1)
  await h.command(a,'setPassword',2,{password:'spring-dew'})
  assert.equal(vis2.code,4004)
  assert.equal((await h.join(friend,{password:'winter-ice',reasons:1})).packets[0].reason,'password_invalid')
  assert.equal((await h.join(friend,{password:'spring-dew'})).readyState,1)

  // directory('/delete') returns 404 on missing row; /transfer tombstones oldOwner
  const dStore=await dbFor(t)
  const dReq=(path,actor,target=owner,extra={})=>new Request('https://super.internal'+path,{
    method:'POST',headers:{'X-Super-Place':target,'X-Super-Actor':actor,...extra}
  })
  assert.equal(directory(dStore.sql,dReq('/delete',owner)).status,404)
  assert.equal(directory(dStore.sql,dReq('/registered',owner)).status,204)
  assert.equal(directory(dStore.sql,dReq('/transfer',owner,owner,{'X-Super-Target':visitor})).status,200)
  assert.equal(directory(dStore.sql,dReq('/registered',owner)).status,403)
  assert.equal(directory(dStore.sql,dReq('/restore',owner)).status,403)
  assert.equal(directory(dStore.sql,dReq('/registered',visitor,visitor)).status,204)
  // Quota excludes 'transferred' tombstones so transfers don't double-consume quota
  const q=await (await directory(dStore.sql,new Request('https://super.internal/quota',{method:'POST'}))).json()
  assert.equal(q.count,1)
  assert.equal(q.transferred,1)

  // importPetnamesJsonl atomic rollback + falsy owner rejection + friendsRoute JSON 'null' body
  const f=openFriends(h.sql)
  const badBatch=JSON.stringify({owner,peer:friend,pet:'ValidOne'})+'\nNOT JSON'
  assert.equal(f.importPetnamesJsonl(owner,badBatch).error,'Malformed JSONL line.')
  assert.equal(f.listPetnames(owner).items.length,0)
  assert.equal(f.importPetnamesJsonl(owner,JSON.stringify({owner:'',peer:friend,pet:'Bad'})).error,'Owner mismatch.')
  // friendsRoute rejects malformed and non-plain JSON bodies with HTTP 400 (never 200 leaking petnames)
  f.setPetname(owner,friend,'SecretPet')
  for(const badBody of ['null','[]','123','"str"','','{bad']){
    const badRes=await friendsRoute(h.sql,new Request('https://super.internal/friends/list_petnames',{
      method:'POST',headers:{'content-type':'application/json','X-Super-Actor':owner},body:badBody,
    }))
    assert.equal(badRes.status,400,`expected 400 for ${JSON.stringify(badBody)}`)
  }
  // Single-DO changePlace transfer preserves place.owner so loadPlace never throws and rejects subsequent mutations
  const tRes=await h.command(a,'transfer',3,{nextOwner:other})
  assert.equal(tRes.place.status,'transferred')
  assert.equal(loadPlace(h.sql,owner).owner,owner)
  assert.equal(directory(dStore.sql,dReq('/delete',owner)).status,403)
  assert.equal(directory(dStore.sql,dReq('/restore',owner)).status,403)
  const {changePlace}=await import('./places-server.mjs')
  for(const mut of [
    {type:'place',op:'configure',request:1,rev:4,name:'Zombie',public:true,allow:[],block:[]},
    {type:'place',op:'delete',request:2,rev:4},
    {type:'place',op:'deactivate',request:3,rev:4},
    {type:'place',op:'restore',request:4,rev:4},
    {type:'place',op:'clearPassword',request:5,rev:4},
    {type:'place',op:'transfer',request:6,rev:4,nextOwner:visitor},
  ]){
    assert.equal(changePlace(h.sql,loadPlace(h.sql,owner),owner,mut).error,'Transferred rooms cannot be modified.')
  }
})

test('multi-DO E2E oracle (F2, H1-H3, C1-C2) • official-v1 friends/entitlements drive place-v1 gating, rename preserves friends, transfer migrates cleanly',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const dos=new Map()
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({fetch:req=>getDO(key).world.fetch(req)}),
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    const storage={sql,setAlarm:async()=>{},getAlarm:async()=>null,transactionSync(fn){
      db.exec('BEGIN')
      try{const r=fn();db.exec('COMMIT');return r}
      catch(e){db.exec('ROLLBACK');throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,sockets}
    dos.set(key,entry)
    return entry
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={}){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data)}
    d.sockets.push(ws)
    clock.now+=50
    await d.world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'a'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m)=>{clock.now+=50;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}

  // Register Alice's room and Bob's room in places-v1
  const dir=getDO('places-v1')
  assert.equal((await dir.world.fetch(new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner}}))).status,204)
  assert.equal((await dir.world.fetch(new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':friend,'X-Super-Actor':friend}}))).status,204)

  // Alice & Bob mutually accept via official-v1 WS -> stored in canonical friends-v1 DO!
  const aliceOfficial=await connectWS('official-v1',owner)
  const bobOfficial=await connectWS('official-v1',friend)
  assert.equal((await send('official-v1',aliceOfficial,{type:'friends',request:++seq,op:'request',peer:friend})).state,'requested')
  assert.equal((await send('official-v1',bobOfficial,{type:'friends',request:++seq,op:'accept',peer:owner})).state,'accepted')
  assert.equal(getDO('friends-v1').world.friends.isMutualFriend(owner,friend),true)

  // Alice configures place-v1:<owner> with groupId: 'friends'
  const aliceRoom=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,aliceRoom,{type:'place',request:++seq,op:'configure',rev:0,name:'Club',public:false,allow:[],block:[],groupId:'friends'})

  // Bob joins Alice's friends-only room -> ADMITTED (zero mocks!)
  const bobInClub=await connectWS('place-v1:'+owner,friend,owner,{reasons:1})
  assert.equal(bobInClub.packets[0].type,'welcome')
  assert.equal(bobInClub.readyState,1)
  // Strangers denied with group_required
  const stranger=await connectWS('place-v1:'+owner,visitor,owner,{reasons:1})
  assert.equal(stranger.packets[0].reason,'group_required')
  assert.equal(stranger.code,4004)

  // Alice renames room -> Bob stays connected (NOT falsely evicted!)
  const rename=await send('place-v1:'+owner,aliceRoom,{type:'place',request:++seq,op:'configure',rev:1,name:'Club Two',public:false,allow:[],block:[],groupId:'friends'})
  assert.equal(rename.place.name,'Club Two')
  assert.equal(bobInClub.readyState,1)

  // Alice revokes Bob via official-v1 -> Alice updates room -> Bob evicted & denied group_required
  assert.equal((await send('official-v1',aliceOfficial,{type:'friends',request:++seq,op:'revoke',peer:friend})).state,'none')
  await send('place-v1:'+owner,aliceRoom,{type:'place',request:++seq,op:'configure',rev:2,name:'Club Three',public:false,allow:[],block:[],groupId:'friends'})
  assert.equal(bobInClub.code,4004)
  assert.equal((await connectWS('place-v1:'+owner,friend,owner,{reasons:1})).packets[0].reason,'group_required')

  // Entitlements earned in official-v1 unlock gated place-v1:<owner>
  const official=getDO('official-v1').world
  official.grantCoins(visitor,100,clock.now)
  official.grantTitle(visitor,'Patron',clock.now)
  official.issueAchievement(visitor,'reception_greeter',{worldProof:'chat:1',now:clock.now})
  await send('place-v1:'+owner,aliceRoom,{type:'place',request:++seq,op:'configure',rev:3,name:'VIP Vault',public:true,allow:[],block:[],minCoins:50,requiredAchievements:['reception_greeter'],requiredTitles:['Patron']})
  assert.equal((await connectWS('place-v1:'+owner,visitor,owner,{reasons:1})).packets[0].type,'welcome')
  assert.equal((await connectWS('place-v1:'+owner,other,owner,{reasons:1})).packets[0].reason,'coins_required')

  // Transfer to friend (who already owns a place) -> 409 error, room intact!
  const conflict=await send('place-v1:'+owner,aliceRoom,{type:'place',request:++seq,op:'transfer',rev:4,nextOwner:friend})
  assert.match(conflict.error,/already owns/)
  assert.equal(getDO('place-v1:'+owner).world.state.rallyScores.rev,0)

  // Transfer to other (no existing place) -> settings migrated to place-v1:<other>, old room tombstoned without crashing loadPlace
  const xfer=await send('place-v1:'+owner,aliceRoom,{type:'place',request:++seq,op:'transfer',rev:4,nextOwner:other})
  assert.equal(xfer.place.status,'transferred')
  assert.equal(xfer.transferredTo,other)
  assert.equal(aliceRoom.code,4004)
  assert.equal((await dir.world.fetch(new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner}}))).status,403)
  const otherOwnerWs=await connectWS('place-v1:'+other,other,other)
  assert.equal(otherOwnerWs.packets[0].place.name,'VIP Vault')
  assert.equal(otherOwnerWs.packets[0].place.minCoins,50)
})

test('R3 • ROOM_REFUSAL_LABELS covers room access, eviction and rollback codes',async()=>{
  const {readFileSync}=await import('node:fs')
  const {ROOM_REFUSAL_LABELS}=await import('./places.mjs')
  // Parity check: every refusal reason emitted by evaluateAccess() and administer() exists in ROOM_REFUSAL_LABELS
  const psSrc=readFileSync(new URL('./places-server.mjs',import.meta.url),'utf8')
  const wSrc=readFileSync(new URL('./world.mjs',import.meta.url),'utf8')
  const emitted=new Set()
  for(const m of psSrc.matchAll(/reason:([^,\n}]+)/g)){
    for(const q of m[1].matchAll(/'([a-z_]+)'/g)){
      if(q[1]!=='owner'&&q[1]!=='ok')emitted.add(q[1])
    }
  }
  // Other world methods also define "reason", including cabinet history.
  // Limit the scan to the eviction decision in the administration method.
  const admin=SuperWorld.prototype._administerSerial.toString()
  const eviction=admin.match(/const\s+reason\s*=\s*(next\.status[\s\S]*?)\s+const\s+removed\s*=/)
  assert.ok(eviction,'room eviction decision missing from _administerSerial')
  const codes=new Set()
  for(const m of eviction[1].matchAll(/[?:]\s*'([a-z_]+)'/g))codes.add(m[1])
  for(const code of ['place_transferred','place_deleted','place_inactive','password_changed']){
    assert.ok(codes.has(code),'missing eviction code '+code)
  }
  for(const code of codes)emitted.add(code)
  for(const m of wSrc.matchAll(/\.close\(4004,\s*'([a-z_]+)'\)/g))emitted.add(m[1])
  assert.ok(emitted.has('place_rollback'),'missing transfer rollback code')
  assert.ok(emitted.size>=16,'expected >=16 refusal reasons, got '+emitted.size)
  for(const r of emitted){
    assert.equal(typeof ROOM_REFUSAL_LABELS[r],'string',`missing ROOM_REFUSAL_LABELS entry for ${r}`)
  }
  assert.deepEqual([...emitted].sort(),Object.keys(ROOM_REFUSAL_LABELS).sort())
})

test('R3 lifecycle & transfer atomicity oracle • clearPassword/configure eviction, deactivate/restore, transfer rollback, _adminQueue serialization, late-joiner re-prefetch & friendsRoute transactionSync',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const {hashPassword,loadPlace}=await import('./places-server.mjs')

  // Multi-DO cluster with real nested SAVEPOINT transactions and optional fault hooks
  const dos=new Map()
  const hooks={importHook:null,dirHook:null,friendHook:null}
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({async fetch(req){
      const url=new URL(req.url)
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import'&&hooks.importHook){
        const override=await hooks.importHook(key,req)
        if(override)return override
      }
      if(key==='places-v1'&&hooks.dirHook){
        const override=await hooks.dirHook(url.pathname,req)
        if(override)return override
      }
      if(key==='friends-v1'&&url.pathname==='/friends/is_member'&&hooks.friendHook){
        await hooks.friendHook(req)
      }
      return getDO(key).world.fetch(req)
    }}),
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    let sp=0
    const storage={sql,setAlarm:async()=>{},getAlarm:async()=>null,transactionSync(fn){
      const tag='sp_'+(++sp)
      db.exec('SAVEPOINT '+tag)
      try{const r=fn();db.exec('RELEASE '+tag);return r}
      catch(e){db.exec('ROLLBACK TO '+tag+'; RELEASE '+tag);throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,db,sockets}
    dos.set(key,entry)
    return entry
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={}){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data)}
    d.sockets.push(ws)
    clock.now+=50
    await d.world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'a'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m)=>{clock.now+=1000;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}

  // Register owner room
  const dir=getDO('places-v1')
  assert.equal((await dir.world.fetch(new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner}}))).status,204)
  const a=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'configure',rev:0,name:'Lab',public:true,allow:[],block:[]})

  // M1: setPassword -> clearPassword -> configure(passwordHash) all evict connected non-owners with 'password_changed'
  await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'setPassword',rev:1,password:'alpha-1'})
  const v1=await connectWS('place-v1:'+owner,friend,owner,{password:'alpha-1'})
  assert.equal(v1.readyState,1)
  await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'clearPassword',rev:2})
  assert.equal(v1.code,4004)
  assert.equal(v1.reason,'password_changed')
  const v2=await connectWS('place-v1:'+owner,friend,owner)
  assert.equal(v2.readyState,1)
  await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'configure',rev:3,name:'Lab',public:true,allow:[],block:[],passwordHash:hashPassword('beta-2')})
  assert.equal(v2.code,4004)
  assert.equal(v2.reason,'password_changed')
  await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'clearPassword',rev:4})

  // M3: deactivate notifies places-v1 and restore works end-to-end in multi-DO mode; transfer rejected while inactive
  const deact=await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'deactivate',rev:5})
  assert.equal(deact.place.status,'inactive')
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'inactive')
  const xferInactive=await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'transfer',rev:6,nextOwner:other})
  assert.match(xferInactive.error,/active/)
  const rest=await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'restore',rev:6})
  assert.equal(rest.place.status??'active','active')
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'active')

  // H3: failed /place/import (500, 409, throw) rolls back places-v1 completely
  for(const mode of ['500','409','throw']){
    hooks.importHook=async()=>{
      if(mode==='throw')throw Error('boom')
      return new Response('nope',{status:Number(mode)})
    }
    const res=await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'transfer',rev:7,nextOwner:other})
    assert.equal(res.error,'Transfer failed while migrating room.')
    assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'active')
    assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)
    assert.equal(a.readyState,1)
    assert.equal(loadPlace(getDO('place-v1:'+owner).sql,owner).status,'active')
  }
  hooks.importHook=null

  // Also verify post-import changePlace rev-mismatch rolls back BOTH place-v1:<other> and places-v1
  const oldPolicyJson=getDO('place-v1:'+owner).sql.exec('SELECT policy FROM place_settings WHERE id=1')[0].policy
  hooks.importHook=async()=>{
    const bumped={...JSON.parse(oldPolicyJson),rev:8}
    getDO('place-v1:'+owner).sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',JSON.stringify(bumped))
    return null
  }
  const postImpFail=await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'transfer',rev:7,nextOwner:other})
  hooks.importHook=null
  assert.match(postImpFail.error,/Settings changed/)
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'active')
  assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)
  assert.equal(getDO('place-v1:'+other).sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  getDO('place-v1:'+owner).sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',oldPolicyJson)

  // H4: concurrent transfer + configure serialized by _adminQueue (no split-brain)
  let releaseDir
  hooks.dirHook=async path=>{
    if(path==='/transfer')await new Promise(res=>{releaseDir=res})
    return null
  }
  const a2=await connectWS('place-v1:'+owner,owner,owner)
  const pXfer=getDO('place-v1:'+owner).world.webSocketMessage(a2,JSON.stringify({type:'place',request:++seq,op:'transfer',rev:7,nextOwner:other}))
  const pCfg=getDO('place-v1:'+owner).world.webSocketMessage(a2,JSON.stringify({type:'place',request:++seq,op:'configure',rev:7,name:'Race',public:true,allow:[],block:[]}))
  await new Promise(r=>setTimeout(r,10))
  releaseDir?.()
  await Promise.all([pXfer,pCfg])
  hooks.dirHook=null
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'transferred')
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',other)[0].status,'active')
  assert.equal(loadPlace(getDO('place-v1:'+owner).sql,owner).status,'transferred')
  assert.equal(loadPlace(getDO('place-v1:'+other).sql,other).name,'Lab')

  // M2: mutual friend joining mid-prefetch stays connected (re-prefetched before eviction)
  assert.equal((await dir.world.fetch(new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':visitor,'X-Super-Actor':visitor}}))).status,204)
  const f1=await connectWS('official-v1',visitor)
  const f2=await connectWS('official-v1',friend)
  await send('official-v1',f1,{type:'friends',request:++seq,op:'request',peer:friend})
  await send('official-v1',f2,{type:'friends',request:++seq,op:'accept',peer:visitor})
  const vRoom=await connectWS('place-v1:'+visitor,visitor,visitor)
  await send('place-v1:'+visitor,vRoom,{type:'place',request:++seq,op:'configure',rev:0,name:'Club',public:false,allow:[],block:[],groupId:'friends'})
  await send('official-v1',f1,{type:'friends',request:++seq,op:'request',peer:other})
  const f3=await connectWS('official-v1',other)
  await send('official-v1',f3,{type:'friends',request:++seq,op:'accept',peer:visitor})
  await connectWS('place-v1:'+visitor,friend,visitor)
  let lateJoined=false,lateWs=null
  hooks.friendHook=async()=>{
    if(!lateJoined){
      lateJoined=true
      lateWs=await connectWS('place-v1:'+visitor,other,visitor)
    }
  }
  await send('place-v1:'+visitor,vRoom,{type:'place',request:++seq,op:'configure',rev:1,name:'Club2',public:false,allow:[],block:[],groupId:'friends'})
  hooks.friendHook=null
  assert.ok(lateWs)
  assert.equal(lateWs.readyState,1)

  // friendsRoute SQL ABORT trigger rolls back atomically via transactionSync
  const fdo=getDO('friends-v1')
  fdo.db.exec(`CREATE TRIGGER fail_second_pet BEFORE INSERT ON friend_petnames
    WHEN NEW.pet='Boom' BEGIN SELECT RAISE(ABORT,'boom'); END`)
  const batch=[
    JSON.stringify({owner:visitor,peer:friend,pet:'First'}),
    JSON.stringify({owner:visitor,peer:other,pet:'Boom'}),
  ].join('\n')
  await assert.rejects(()=>fdo.world.fetch(new Request('https://super.internal/friends/import_petnames',{
    method:'POST',headers:{'content-type':'application/json','X-Super-Actor':visitor},
    body:JSON.stringify({jsonl:batch}),
  })))
  assert.equal(fdo.sql.exec('SELECT count(*) n FROM friend_petnames WHERE owner=?',visitor)[0].n,0)
})

test('R4 transfer commit barrier & rollback safety oracle • throw-after-commit rolls back cleanly, mutated target 409 blocks /transfer/rollback, committed transfer rejects /transfer/rollback with 409',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const {loadPlace}=await import('./places-server.mjs')
  const dos=new Map()
  const hooks={importAfter:null}
  const capturedTokens=[]
  let transferRollbackCalls=0
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({async fetch(req){
      const url=new URL(req.url)
      if(key==='places-v1'&&url.pathname==='/transfer'){
        const tok=req.headers.get('X-Super-Transfer-Token')
        if(tok)capturedTokens.push(tok)
      }
      if(key==='places-v1'&&url.pathname==='/transfer/rollback')transferRollbackCalls++
      const res=await getDO(key).world.fetch(req)
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import'&&hooks.importAfter){
        await hooks.importAfter(key,req,res)
      }
      return res
    }}),
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    let sp=0
    const storage={sql,setAlarm:async()=>{},getAlarm:async()=>null,transactionSync(fn){
      const tag='sp_'+(++sp)
      db.exec('SAVEPOINT '+tag)
      try{const r=fn();db.exec('RELEASE '+tag);return r}
      catch(e){db.exec('ROLLBACK TO '+tag+'; RELEASE '+tag);throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,db,sockets}
    dos.set(key,entry)
    return entry
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={}){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data)}
    d.sockets.push(ws)
    clock.now+=50
    await d.world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'a'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m)=>{clock.now+=1000;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}

  // Legacy DB migration check: pre-existing places table without transfer_token gets migrated idempotently
  const legacy=await dbFor(t)
  legacy.sql.exec("CREATE TABLE places(owner TEXT PRIMARY KEY, created_at INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL DEFAULT 0, status TEXT NOT NULL DEFAULT 'active', rev INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER, name TEXT NOT NULL DEFAULT 'Side room', transferred_to TEXT)")
  legacy.sql.exec('INSERT INTO places(owner) VALUES(?)',owner)
  assert.equal(directory(legacy.sql,new Request('https://super.internal/quota',{method:'POST'})).status,200)
  const cols=new Set([...legacy.sql.exec('PRAGMA table_info(places)')].map(c=>c.name))
  assert.equal(cols.has('transfer_token'),true)

  // Register owner room & check /place/import/rollback 404 when target row is absent
  const dir=getDO('places-v1')
  assert.equal((await dir.world.fetch(new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner}}))).status,204)
  const absentRes=await getDO('place-v1:'+other).world.fetch(new Request('https://super.internal/place/import/rollback',{
    method:'POST',headers:{'content-type':'application/json','X-Super-Place':other,'X-Super-Actor':owner},
    body:JSON.stringify({transferToken:'11111111-1111-4111-8111-111111111111',rev:1}),
  }))
  assert.equal(absentRes.status,404)
  assert.equal((await absentRes.json()).status,'absent')

  const aliceWs=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'configure',rev:0,name:'Vault',public:true,allow:[],block:[]})

  // Case 1: throw-after-commit on /place/import -> rollbackTransfer deletes target row and rolls back places-v1
  transferRollbackCalls=0
  hooks.importAfter=async key=>{
    // Confirm row actually committed before throwing!
    assert.equal(getDO(key).sql.exec('SELECT count(*) n FROM place_settings')[0].n,1)
    throw Error('dropped response after commit')
  }
  const throwAfter=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  hooks.importAfter=null
  assert.equal(throwAfter.error,'Transfer failed while migrating room.')
  assert.equal(transferRollbackCalls,1)
  assert.equal(getDO('place-v1:'+other).sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  assert.equal(dir.sql.exec('SELECT status,transfer_token FROM places WHERE owner=?',owner)[0].status,'active')
  assert.equal(dir.sql.exec('SELECT status,transfer_token FROM places WHERE owner=?',owner)[0].transfer_token,null)
  assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)

  // Case 2: target mutated mid-window (rev bumped via configure) -> /place/import/rollback returns 409 -> /transfer/rollback NOT called
  transferRollbackCalls=0
  const oldPolicyJson=getDO('place-v1:'+owner).sql.exec('SELECT policy FROM place_settings WHERE id=1')[0].policy
  hooks.importAfter=async()=>{
    // Simulate owner revision conflict on oldOwner AND target owner mutating target room before rollbackTransfer runs
    const oldBumped={...JSON.parse(oldPolicyJson),rev:2}
    getDO('place-v1:'+owner).sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',JSON.stringify(oldBumped))
    const otherWs=await connectWS('place-v1:'+other,other,other)
    const mutated=await send('place-v1:'+other,otherWs,{type:'place',request:++seq,op:'configure',rev:2,name:'Hijacked',public:false,allow:[],block:[]})
    assert.equal(mutated.place.rev,3)
  }
  const blockedRb=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  hooks.importAfter=null
  assert.equal(blockedRb.error,'Transfer rollback blocked: target room changed.')
  assert.equal(transferRollbackCalls,0)
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',other)[0].status,'active')
  assert.equal(loadPlace(getDO('place-v1:'+other).sql,other).name,'Hijacked')
  assert.equal(loadPlace(getDO('place-v1:'+other).sql,other).rev,3)

  // Case 3: fresh transfer(alice->visitor) commits and clears transfer_token -> direct POST /transfer/rollback returns 409
  getDO('place-v1:'+owner).sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',oldPolicyJson)
  assert.equal((await dir.world.fetch(new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner}}))).status,409)
  // Reset alice to active in places-v1 and transfer to a fresh target (visitor)
  dir.sql.exec("UPDATE places SET status='active',transferred_to=NULL,transfer_token=NULL WHERE owner=?",owner)
  const tokStart=capturedTokens.length
  const committed=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:visitor})
  assert.equal(committed.place.status,'transferred')
  assert.equal(committed.transferredTo,visitor)
  const commitToken=capturedTokens[tokStart]
  assert.ok(commitToken)
  assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',owner)[0].transfer_token,null)
  assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',visitor)[0].transfer_token,null)

  // Direct /transfer/rollback with same token, empty token, missing header, and bogus token all return 409
  for(const tok of [commitToken,'','99999999-9999-4999-8999-999999999999',null]){
    const headers={'X-Super-Place':owner,'X-Super-Actor':owner,'X-Super-Target':visitor}
    if(tok!==null)headers['X-Super-Transfer-Token']=tok
    const res=await dir.world.fetch(new Request('https://super.internal/transfer/rollback',{method:'POST',headers}))
    assert.equal(res.status,409,`expected 409 for token=${JSON.stringify(tok)}`)
  }
  // Direct /transfer/commit with non-internal origin is 403; R9 idempotent same-token replay returns 200
  // for lost-200 recovery while wrong, empty, missing, and bogus tokens still return 409.
  assert.equal((await dir.world.fetch(new Request('https://evil.example/transfer/commit',{
    method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner,'X-Super-Target':visitor,'X-Super-Transfer-Token':commitToken},
  }))).status,403)
  const replayRes=await dir.world.fetch(new Request('https://super.internal/transfer/commit',{
    method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner,'X-Super-Target':visitor,'X-Super-Transfer-Token':commitToken},
  }))
  assert.equal(replayRes.status,200)
  assert.match(replayRes.headers.get('content-type')??'',/application\/json/i)
  assert.deepEqual(await replayRes.json(),{status:'committed',from:owner,to:visitor})
  for(const tok of ['','99999999-9999-4999-8999-999999999999',null]){
    const headers={'X-Super-Place':owner,'X-Super-Actor':owner,'X-Super-Target':visitor}
    if(tok!==null)headers['X-Super-Transfer-Token']=tok
    assert.equal((await dir.world.fetch(new Request('https://super.internal/transfer/commit',{method:'POST',headers}))).status,409,
      `expected 409 for /transfer/commit token=${JSON.stringify(tok)}`)
  }
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'transferred')
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',visitor)[0].status,'active')
  assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,1)
})

test('R5 rollback reconciliation & ghost-room eviction oracle • hub /transfer/rollback 500/throw surfaces reconciliation error, live mid-window WS evicted with 4004 place_rollback, forged/plain-text 404 rejected, strict TRANSFER_TOKEN_RE & non-zero revoked fail-closed',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const {loadPlace,TRANSFER_TOKEN_RE}=await import('./places-server.mjs')
  const dos=new Map()
  const hooks={importAfter:null,dirRollbackHook:null,destRollbackHook:null}
  let transferRollbackCalls=0
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({async fetch(req){
      const url=new URL(req.url)
      if(key==='places-v1'&&url.pathname==='/transfer/rollback'){
        transferRollbackCalls++
        if(hooks.dirRollbackHook){
          const override=await hooks.dirRollbackHook(req)
          if(override)return override
        }
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import/rollback'&&hooks.destRollbackHook){
        const override=await hooks.destRollbackHook(key,req)
        if(override)return override
      }
      const res=await getDO(key).world.fetch(req)
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import'&&hooks.importAfter){
        await hooks.importAfter(key,req,res)
      }
      return res
    }}),
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    let sp=0
    const storage={sql,setAlarm:async()=>{},getAlarm:async()=>null,transactionSync(fn){
      const tag='sp_'+(++sp)
      db.exec('SAVEPOINT '+tag)
      try{const r=fn();db.exec('RELEASE '+tag);return r}
      catch(e){db.exec('ROLLBACK TO '+tag+'; RELEASE '+tag);throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,db,sockets}
    dos.set(key,entry)
    return entry
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={}){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data)}
    d.sockets.push(ws)
    clock.now+=50
    await d.world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'a'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m)=>{clock.now+=1000;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}

  const dir=getDO('places-v1')
  assert.equal((await dir.world.fetch(new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner}}))).status,204)
  const aliceWs=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'configure',rev:0,name:'Vault',public:true,allow:[],block:[]})
  const baseOwnerPolicy=getDO('place-v1:'+owner).sql.exec('SELECT policy FROM place_settings WHERE id=1')[0].policy
  const resetCluster=()=>{
    hooks.importAfter=null
    hooks.dirRollbackHook=null
    hooks.destRollbackHook=null
    transferRollbackCalls=0
    dir.sql.exec("DELETE FROM places WHERE owner!=?",owner)
    dir.sql.exec("UPDATE places SET status='active',transferred_to=NULL,transfer_token=NULL WHERE owner=?",owner)
    getDO('place-v1:'+owner).sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',baseOwnerPolicy)
    const targetDo=dos.get('place-v1:'+other)
    if(targetDo){
      targetDo.sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
      targetDo.sql.exec('DELETE FROM place_settings')
    }
  }

  // 1. Hub /transfer/rollback returning 500 or throwing -> rollbackTransfer returns false and surfaces reconciliation error
  for(const mode of ['500','throw']){
    resetCluster()
    hooks.importAfter=async key=>{
      assert.equal(getDO(key).sql.exec('SELECT count(*) n FROM place_settings')[0].n,1)
      throw Error('rpc reset after commit')
    }
    hooks.dirRollbackHook=async()=>{
      if(mode==='throw')throw Error('hub down')
      return new Response('hub error',{status:500})
    }
    const res=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
    assert.equal(res.error,'Transfer rollback incomplete: reconciliation needed.')
    assert.equal(transferRollbackCalls,1)
    assert.equal(getDO('place-v1:'+other).sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
    assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'transferred')
  }

  // Post-import rev conflict with hub /transfer/rollback returning 500 also surfaces reconciliation error
  resetCluster()
  hooks.importAfter=async()=>{
    const bumped={...JSON.parse(baseOwnerPolicy),rev:2}
    getDO('place-v1:'+owner).sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',JSON.stringify(bumped))
  }
  hooks.dirRollbackHook=async()=>new Response('hub error',{status:500})
  const revConflictHubFail=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(revConflictHubFail.error,'Transfer rollback incomplete: reconciliation needed.')
  assert.equal(transferRollbackCalls,1)
  assert.equal(getDO('place-v1:'+other).sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)

  // 2. Mid-window live WS on place-v1:<target> (without bumping rev) is denied & evicted with 4004 'place_rollback'
  resetCluster()
  let bobWs=null
  hooks.importAfter=async()=>{
    bobWs=await connectWS('place-v1:'+other,other,other)
    assert.equal(bobWs.readyState,1)
    throw Error('rpc reset after bob connected')
  }
  const evictedRes=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(evictedRes.error,'Transfer failed while migrating room.')
  assert.equal(getDO('place-v1:'+other).sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  assert.equal(bobWs.readyState,3)
  assert.equal(bobWs.code,4004)
  assert.equal(bobWs.reason,'place_rollback')
  assert.equal(bobWs.deserializeAttachment().denied,true)
  // Even if a client sends configure before transport teardown finishes, Ghost Room write is blocked
  await getDO('place-v1:'+other).world.webSocketMessage(bobWs,JSON.stringify({
    type:'place',request:++seq,op:'configure',rev:0,name:'Ghost Room',public:true,allow:[],block:[],
  }))
  assert.equal(getDO('place-v1:'+other).sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  // Subsequent transfer to target succeeds cleanly
  hooks.importAfter=null
  const retryRes=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(retryRes.transferredTo,other)
  assert.equal(loadPlace(getDO('place-v1:'+other).sql,other).name,'Vault')

  // 3. Plain-text / forged JSON 404 and mismatched owner/status responses from /place/import/rollback fail closed
  const forged=[
    ['plain-text 404',()=>new Response('Not Found',{status:404})],
    ['wrong-owner 404',()=>Response.json({status:'absent',owner:visitor},{status:404})],
    ['wrong-status 404',()=>Response.json({status:'ok',owner:other},{status:404})],
    ['wrong-owner 200',()=>Response.json({status:'rolled_back',owner:visitor},{status:200})],
    ['mismatched-status 200',()=>Response.json({status:'absent',owner:other},{status:200})],
  ]
  for(const [label,makeRes] of forged){
    resetCluster()
    const freshAlice=await connectWS('place-v1:'+owner,owner,owner)
    hooks.importAfter=async()=>{throw Error('rpc reset after commit')}
    hooks.destRollbackHook=async()=>makeRes()
    const res=await send('place-v1:'+owner,freshAlice,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
    assert.equal(res.error,'Transfer rollback blocked: target room changed.',label)
    assert.equal(transferRollbackCalls,0,`${label} must not call hub /transfer/rollback`)
    assert.equal(getDO('place-v1:'+other).sql.exec('SELECT count(*) n FROM place_settings')[0].n,1,`${label} keeps committed dest row`)
  }

  // 4. Strict TRANSFER_TOKEN_RE rejects dashes-only/uppercase UUIDs and non-zero achievement revoked fails closed
  resetCluster()
  const dashes='-'.repeat(36)
  assert.equal(TRANSFER_TOKEN_RE.test(dashes),false)
  assert.equal(TRANSFER_TOKEN_RE.test('11111111-1111-4111-8111-11111111111A'),false)
  assert.equal(TRANSFER_TOKEN_RE.test('11111111-1111-4111-8111-11111111111a'),true)
  assert.equal((await getDO('place-v1:'+other).world.fetch(new Request('https://super.internal/place/import/rollback',{
    method:'POST',headers:{'content-type':'application/json','X-Super-Place':other,'X-Super-Actor':owner},
    body:JSON.stringify({transferToken:dashes,rev:1}),
  }))).status,400)
  assert.equal((await getDO('place-v1:'+other).world.fetch(new Request('https://super.internal/place/import',{
    method:'POST',headers:{'content-type':'application/json','X-Super-Place':other,'X-Super-Actor':owner},
    body:JSON.stringify({transferToken:dashes,policy:{owner:other,name:'Clean',public:false,rev:1}}),
  }))).status,200)
  assert.equal(loadPlace(getDO('place-v1:'+other).sql,other).transferToken,undefined)

  const official=getDO('official-v1').world
  const issued=official.issueAchievement(owner,'reception_greeter',{now:clock.now})
  assert.ok(issued?.proofId)
  getDO('official-v1').sql.exec('UPDATE achievements SET revoked=2 WHERE actor=? AND achievement_id=?',owner,'reception_greeter')
  assert.equal(official.hasAchievement(owner,'reception_greeter',clock.now),false)
  assert.equal(official.issueAchievement(owner,'reception_greeter',{now:clock.now}),null)
  assert.equal(official.listAchievements(owner,clock.now).length,0)
})

test('R6 rollback concurrency & hub-JSON symmetry oracle • 4-socket commitPoses Zombie Room, P2f place_rollback_guard & finalize_rollback, P2g /registered TOCTOU recheck, forged hub 200/204 responses, UI label',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const {ROOM_REFUSAL_LABELS}=await import('./places.mjs')
  const {loadPlace}=await import('./places-server.mjs')
  const {spawn}=await import('./floor.mjs')
  assert.equal(ROOM_REFUSAL_LABELS.place_rollback,'This room transfer was rolled back. Please reconnect.')

  const extraActor=roomActor('u-'+'5'.repeat(64))
  const dos=new Map()
  const hooks={importAfter:null,dirRollbackHook:null,finalizeHook:null}
  let transferRollbackCalls=0,finalizeCalls=0,lastCapturedToken=null,registeredCheckOnlyCalls=0
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({async fetch(req){
      const url=new URL(req.url)
      if(key==='places-v1'&&url.pathname==='/transfer'){
        lastCapturedToken=req.headers.get('X-Super-Transfer-Token')
      }
      if(key==='places-v1'&&url.pathname==='/registered'&&req.headers.get('X-Super-Check-Only')==='1'){
        assert.equal(req.headers.has('Upgrade'),false)
        registeredCheckOnlyCalls++
      }
      if(key==='places-v1'&&url.pathname==='/transfer/rollback'){
        transferRollbackCalls++
        if(hooks.dirRollbackHook){
          const override=await hooks.dirRollbackHook(req)
          if(override)return override
        }
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import/finalize_rollback'){
        finalizeCalls++
        if(hooks.finalizeHook){
          const override=await hooks.finalizeHook(key,req)
          if(override)return override
        }
      }
      const res=await getDO(key).world.fetch(req)
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import'&&hooks.importAfter){
        await hooks.importAfter(key,req,res)
      }
      return res
    }}),
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    let sp=0
    const storage={sql,setAlarm:async()=>{},getAlarm:async()=>null,transactionSync(fn){
      const tag='sp_'+(++sp)
      db.exec('SAVEPOINT '+tag)
      try{const r=fn();db.exec('RELEASE '+tag);return r}
      catch(e){db.exec('ROLLBACK TO '+tag+'; RELEASE '+tag);throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,db,sockets}
    dos.set(key,entry)
    return entry
  }
  function openRawWS(doKey,user,place=null,slowClose=false){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;if(!slowClose)ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data)}
    d.sockets.push(ws)
    return ws
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={},slowClose=false){
    const ws=openRawWS(doKey,user,place,slowClose)
    clock.now+=50
    await getDO(doKey).world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'a'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m,dt=50)=>{clock.now+=dt;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}

  const dir=getDO('places-v1')
  assert.equal((await dir.world.fetch(new Request('https://super.internal/registered',{method:'POST',headers:{'X-Super-Place':owner,'X-Super-Actor':owner}}))).status,204)
  const aliceWs=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'configure',rev:0,name:'Vault',public:true,allow:[],block:[]},1000)
  const baseOwnerPolicy=getDO('place-v1:'+owner).sql.exec('SELECT policy FROM place_settings WHERE id=1')[0].policy
  const resetCluster=()=>{
    hooks.importAfter=null
    hooks.dirRollbackHook=null
    hooks.finalizeHook=null
    transferRollbackCalls=0
    finalizeCalls=0
    registeredCheckOnlyCalls=0
    dir.sql.exec('DELETE FROM places WHERE owner!=?',owner)
    dir.sql.exec("UPDATE places SET status='active',transferred_to=NULL,transfer_token=NULL WHERE owner=?",owner)
    getDO('place-v1:'+owner).sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',baseOwnerPolicy)
    const targetDo=dos.get('place-v1:'+other)
    if(targetDo){
      targetDo.sockets.length=0
      targetDo.world.commits=null
      targetDo.world.frame=null
      targetDo.world.recentMovers?.clear()
      targetDo.sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
      targetDo.sql.exec('DELETE FROM place_settings')
      targetDo.sql.exec('CREATE TABLE IF NOT EXISTS place_rollback_guard(id INTEGER PRIMARY KEY CHECK(id=1), token TEXT NOT NULL, at INTEGER NOT NULL)')
      targetDo.sql.exec('DELETE FROM place_rollback_guard')
      targetDo.sql.exec('DELETE FROM events')
      targetDo.sql.exec('DELETE FROM anchors')
    }
  }

  // 1. 4-socket batch:1, commit:1 slow-close Zombie Room test
  resetCluster()
  let bobWs=null,staleBobEntry=null
  hooks.importAfter=async key=>{
    const s1=await connectWS(key,friend,other,{batch:1,commit:1})
    const s2=await connectWS(key,visitor,other,{batch:1,commit:1})
    const s3=await connectWS(key,extraActor,other,{batch:1,commit:1})
    bobWs=await connectWS(key,other,other,{batch:1,commit:1},true)
    for(const ws of [s1,s2,s3,bobWs]){
      assert.equal(ws.readyState,1)
      clock.now+=50
      await getDO(key).world.webSocketMessage(ws,JSON.stringify({
        type:'pose',points:[{x:spawn.x+2,y:spawn.y,n:1,ms:100}],
      }))
    }
    const dest=getDO(key).world
    assert.ok(dest.commits?.moves.has(bobWs),'expected bobWs pose queued in this.commits.moves')
    staleBobEntry=dest.commits.moves.get(bobWs)
    throw Error('rpc reset with queued commit')
  }
  const zombieRes=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other},1000)
  hooks.importAfter=null
  assert.equal(zombieRes.error,'Transfer failed while migrating room.')
  const destDo=getDO('place-v1:'+other)
  assert.equal(destDo.world.commits,null)
  assert.equal(destDo.world.frame??null,null)
  assert.equal(bobWs.code,4004)
  assert.equal(bobWs.reason,'place_rollback')
  assert.equal(bobWs.readyState,1,'simulating slow-close transport still open')
  assert.equal(bobWs.deserializeAttachment().denied,true)
  // Wait past COMMIT_MS and also directly invoke commitPoses() with a stale entry
  await new Promise(r=>setTimeout(r,10))
  destDo.world.commits={moves:new Map([[bobWs,staleBobEntry]]),timer:null}
  destDo.world.commitPoses()
  assert.equal(bobWs.deserializeAttachment().denied,true)
  assert.equal(destDo.sql.exec("SELECT count(*) n FROM events WHERE actor=? AND kind='pose'",other)[0].n,0)
  assert.equal(destDo.sql.exec('SELECT n FROM anchors WHERE id=?',other)[0].n,0)
  // Even on slow-close socket, op:'configure', rev:0 is blocked
  await destDo.world.webSocketMessage(bobWs,JSON.stringify({
    type:'place',request:++seq,op:'configure',rev:0,name:'Zombie Room',public:true,allow:[],block:[],
  }))
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)

  // 2. Inter-DO Gap Ghost Room (P2f): guard blocks hi/configure/replay during dest->hub rollback await
  resetCluster()
  let releaseHubRb,hubRbEntered
  const hubRbPromise=new Promise(r=>{hubRbEntered=r})
  hooks.importAfter=async()=>{throw Error('rpc reset before hub rollback')}
  hooks.dirRollbackHook=async()=>{
    hubRbEntered()
    await new Promise(r=>{releaseHubRb=r})
    return null
  }
  const p2fTransfer=send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other},1000)
  await hubRbPromise
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,1)
  // New socket joining during gap is denied 4004 'place_rollback'
  const bobWs2=await connectWS('place-v1:'+other,other,other,{reasons:1})
  assert.equal(bobWs2.code,4004)
  assert.equal(bobWs2.reason,'place_rollback')
  assert.equal(bobWs2.packets[0].reason,'place_rollback')
  // Pre-hi socket attempting configure rev:0 during gap gets 'Room rollback in progress.' and 0 rows
  const preHi=await openRawWS('place-v1:'+other,other,other)
  preHi.serializeAttachment({user:other,place:other,at:clock.now,tokens:35,player:{id:other,x:spawn.x,y:spawn.y,name:'Bob'}})
  const gapCfg=await send('place-v1:'+other,preHi,{type:'place',request:++seq,op:'configure',rev:0,name:'Gap Ghost',public:true,allow:[],block:[]})
  assert.equal(gapCfg.error,'Room rollback in progress.')
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  // Replayed /place/import with the same rolled-back token returns 409
  assert.equal((await destDo.world.fetch(new Request('https://super.internal/place/import',{
    method:'POST',headers:{'content-type':'application/json','X-Super-Place':other,'X-Super-Actor':owner},
    body:JSON.stringify({transferToken:lastCapturedToken,policy:{owner:other,name:'Replay',public:false,rev:2}}),
  }))).status,409)
  // Release hub rollback -> finalize_rollback clears guard and evicts straggler preHi socket
  releaseHubRb()
  const p2fRes=await p2fTransfer
  hooks.importAfter=null
  hooks.dirRollbackHook=null
  assert.equal(p2fRes.error,'Transfer failed while migrating room.')
  assert.equal(finalizeCalls,1)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)
  assert.equal(preHi.code,4004)
  assert.equal(preHi.reason,'place_rollback')
  // Retry transfer succeeds cleanly
  const retryP2f=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other},1000)
  assert.equal(retryP2f.transferredTo,other)
  assert.equal(loadPlace(destDo.sql,other).name,'Vault')

  // Stale guard recovery: if finalize_rollback fails once, a fresh transfer with a NEW token clears guard and succeeds
  resetCluster()
  const aliceWs2=await connectWS('place-v1:'+owner,owner,owner)
  hooks.importAfter=async()=>{throw Error('rpc reset finalize fail')}
  hooks.finalizeHook=async()=>new Response('transient',{status:500})
  const staleRes=await send('place-v1:'+owner,aliceWs2,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other},1000)
  hooks.importAfter=null
  hooks.finalizeHook=null
  assert.equal(staleRes.error,'Transfer rollback incomplete: reconciliation needed.')
  assert.equal(finalizeCalls,2)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,1)
  const retryAfterStale=await send('place-v1:'+owner,aliceWs2,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other},1000)
  assert.equal(retryAfterStale.transferredTo,other)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)

  // 3. Inter-DO P2g (routePlace TOCTOU after hub /transfer/rollback finishes)
  resetCluster()
  const aliceWs3=await connectWS('place-v1:'+owner,owner,owner)
  // bobWs3 passed routePlace before rollback finished (raw pre-hi WS socket)
  let bobWs3=null
  hooks.importAfter=async()=>{bobWs3=openRawWS('place-v1:'+other,other,other);throw Error('rpc reset p2g')}
  const p2gRb=await send('place-v1:'+owner,aliceWs3,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other},1000)
  hooks.importAfter=null
  assert.equal(p2gRb.error,'Transfer failed while migrating room.')
  assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)
  // A fresh socket sending hi after rollback completes is blocked by check-only /registered (403 -> 4004 'place_rollback')
  const bobWsAfter=await connectWS('place-v1:'+other,other,other,{reasons:1})
  assert.equal(registeredCheckOnlyCalls,1)
  assert.equal(bobWsAfter.code,4004)
  assert.equal(bobWsAfter.reason,'place_rollback')
  assert.equal(bobWsAfter.packets[0].reason,'place_rollback')
  assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  // bobWs3 from before rollback was also evicted; and a pre-hi'ed socket calling configure rev:0 after rollback is evicted by /registered check
  assert.equal(bobWs3.code,4004)
  const bobWs4=openRawWS('place-v1:'+other,other,other)
  bobWs4.serializeAttachment({user:other,place:other,at:clock.now,tokens:35,player:{id:other,x:spawn.x,y:spawn.y,name:'Bob'}})
  await send('place-v1:'+other,bobWs4,{type:'place',request:++seq,op:'configure',rev:0,name:'Ghost After Rollback',public:true,allow:[],block:[]})
  assert.equal(registeredCheckOnlyCalls,2)
  assert.equal(bobWs4.code,4004)
  assert.equal(bobWs4.reason,'place_rollback')
  assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)

  // 4. Forged hub /transfer/rollback responses fail closed and do NOT call finalize_rollback
  const forgedHub=[
    ['plain-text 200',()=>new Response('rolled_back',{status:200})],
    ['empty 204',()=>new Response(null,{status:204})],
    ['wrong-status 200',()=>Response.json({status:'ok',from:owner,to:other},{status:200})],
    ['wrong-from 200',()=>Response.json({status:'rolled_back',from:visitor,to:other},{status:200})],
    ['wrong-to 200',()=>Response.json({status:'rolled_back',from:owner,to:visitor},{status:200})],
  ]
  for(const [label,makeRes] of forgedHub){
    resetCluster()
    const freshAlice=await connectWS('place-v1:'+owner,owner,owner)
    hooks.importAfter=async()=>{throw Error('rpc reset forged hub')}
    hooks.dirRollbackHook=async()=>makeRes()
    const res=await send('place-v1:'+owner,freshAlice,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other},1000)
    assert.equal(res.error,'Transfer rollback incomplete: reconciliation needed.',label)
    assert.equal(transferRollbackCalls,1,label)
    assert.equal(finalizeCalls,0,`${label} must not call finalize_rollback`)
    assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,1,`${label} retains guard`)
  }

  // 5. Direct /place/import/finalize_rollback validation
  assert.equal((await destDo.world.fetch(new Request('https://evil.example/place/import/finalize_rollback',{
    method:'POST',headers:{'X-Super-Place':other,'X-Super-Actor':owner,'X-Super-Transfer-Token':lastCapturedToken},
  }))).status,403)
  assert.equal((await destDo.world.fetch(new Request('https://super.internal/place/import/finalize_rollback',{
    method:'POST',headers:{'X-Super-Place':other,'X-Super-Actor':owner,'X-Super-Transfer-Token':'bad'},
  }))).status,400)
  assert.equal((await destDo.world.fetch(new Request('https://super.internal/place/import/finalize_rollback',{
    method:'POST',headers:{'X-Super-Place':other,'X-Super-Actor':owner,'X-Super-Transfer-Token':'99999999-9999-4999-8999-999999999999'},
  }))).status,409)
  assert.equal((await destDo.world.fetch(new Request('https://super.internal/place/import/finalize_rollback',{
    method:'POST',headers:{'X-Super-Place':other,'X-Super-Actor':owner,'X-Super-Transfer-Token':lastCapturedToken},
  }))).status,200)
  assert.equal((await destDo.world.fetch(new Request('https://super.internal/place/import/finalize_rollback',{
    method:'POST',headers:{'X-Super-Place':other,'X-Super-Actor':owner,'X-Super-Transfer-Token':lastCapturedToken},
  }))).status,404)
})

test('R7 pending-transfer isolation, 404-gap block, finalize_rollback retry/reconciliation, X-Super-Independent self-heal & hardening guards oracle',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const {loadPlace,routePlace}=await import('./places-server.mjs')
  const {spawn}=await import('./floor.mjs')

  const dos=new Map()
  const hooks={importHook:null,dirRollbackHook:null,commitHook:null,finalizeHook:null,checkOnlyHook:null}
  let finalizeCalls=0,commitCalls=0,lastToken=null
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({async fetch(req){
      const url=new URL(req.url)
      if(key==='places-v1'&&url.pathname==='/transfer'){
        lastToken=req.headers.get('X-Super-Transfer-Token')
      }
      if(key==='places-v1'&&url.pathname==='/transfer/commit'){
        commitCalls++
        if(hooks.commitHook){
          const override=await hooks.commitHook(req,commitCalls)
          if(override)return override
        }
      }
      if(key==='places-v1'&&url.pathname==='/transfer/rollback'&&hooks.dirRollbackHook){
        const override=await hooks.dirRollbackHook(req)
        if(override)return override
      }
      if(key==='places-v1'&&url.pathname==='/registered'&&req.headers.get('X-Super-Check-Only')==='1'&&hooks.checkOnlyHook){
        const override=await hooks.checkOnlyHook(req)
        if(override)return override
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import'&&hooks.importHook){
        const override=await hooks.importHook(key,req)
        if(override)return override
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import/finalize_rollback'){
        finalizeCalls++
        if(hooks.finalizeHook){
          const override=await hooks.finalizeHook(key,req,finalizeCalls)
          if(override)return override
        }
      }
      return getDO(key).world.fetch(req)
    }}),
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    let sp=0
    const storage={sql,setAlarm:async()=>{},getAlarm:async()=>null,transactionSync(fn){
      const tag='sp_'+(++sp)
      db.exec('SAVEPOINT '+tag)
      try{const r=fn();db.exec('RELEASE '+tag);return r}
      catch(e){db.exec('ROLLBACK TO '+tag+'; RELEASE '+tag);throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,db,sockets}
    dos.set(key,entry)
    return entry
  }
  function openRawWS(doKey,user,place=null){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data)}
    d.sockets.push(ws)
    return ws
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={}){
    const ws=openRawWS(doKey,user,place)
    clock.now+=50
    await getDO(doKey).world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'a'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m,dt=1000)=>{clock.now+=dt;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}
  const hubReq=(path,place,actor,extra={})=>getDO('places-v1').world.fetch(new Request('https://super.internal'+path,{
    method:'POST',headers:{'X-Super-Place':place,'X-Super-Actor':actor,...extra},
  }))

  const dir=getDO('places-v1')
  assert.equal((await hubReq('/registered',owner,owner)).status,204)
  const aliceWs=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'configure',rev:0,name:'Vault',public:true,allow:[],block:[]})
  const baseOwnerPolicy=getDO('place-v1:'+owner).sql.exec('SELECT policy FROM place_settings WHERE id=1')[0].policy
  const resetCluster=()=>{
    hooks.importHook=null
    hooks.dirRollbackHook=null
    hooks.commitHook=null
    hooks.finalizeHook=null
    hooks.checkOnlyHook=null
    finalizeCalls=0
    commitCalls=0
    lastToken=null
    dir.sql.exec('DELETE FROM places WHERE owner!=?',owner)
    dir.sql.exec("UPDATE places SET status='active',transferred_to=NULL,transfer_token=NULL,rev=0 WHERE owner=?",owner)
    getDO('place-v1:'+owner).sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',baseOwnerPolicy)
    const dest=dos.get('place-v1:'+other)
    if(dest){
      dest.sockets.length=0
      dest.world.commits=null
      dest.world.frame=null
      dest.world.recentMovers?.clear()
      dest.sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
      dest.sql.exec('DELETE FROM place_settings')
      dest.sql.exec('CREATE TABLE IF NOT EXISTS place_rollback_guard(id INTEGER PRIMARY KEY CHECK(id=1), token TEXT NOT NULL, at INTEGER NOT NULL)')
      dest.sql.exec('DELETE FROM place_rollback_guard')
      dest.sql.exec('DELETE FROM events')
      dest.sql.exec('DELETE FROM anchors')
    }
  }

  // 1. Pre-import pending slot (P2h / R6-PRE-IMPORT-GHOST-ROOM / R6-PRE-IMPORT-DELETE-SPLIT-BRAIN)
  resetCluster()
  let impEntered,releaseImp
  const impStarted=new Promise(r=>{impEntered=r})
  hooks.importHook=async()=>{
    impEntered()
    await new Promise(r=>{releaseImp=r})
    return new Response('transient import fail',{status:500})
  }
  const p2hXfer=send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  await impStarted
  // While transfer_token is set in places-v1 before dest /place/import executes, every directory read/mutation returns 409 without leaking transfer_token
  for(const [label,res] of [
    ['target /registered',await hubReq('/registered',other,other)],
    ['target /registered check-only',await hubReq('/registered',other,other,{'X-Super-Check-Only':'1'})],
    ['owner /registered',await hubReq('/registered',owner,owner)],
    ['target /lookup owner',await hubReq('/lookup',other,other)],
    ['target /lookup visitor',await hubReq('/lookup',other,visitor)],
    ['target /delete',await hubReq('/delete',other,other)],
    ['target /deactivate',await hubReq('/deactivate',other,other)],
    ['target /restore',await hubReq('/restore',other,other)],
    ['owner /delete',await hubReq('/delete',owner,owner)],
    ['owner /deactivate',await hubReq('/deactivate',owner,owner)],
    ['owner /restore',await hubReq('/restore',owner,owner)],
    ['chain /transfer from target',await hubReq('/transfer',other,other,{'X-Super-Target':visitor})],
    ['double /transfer from owner',await hubReq('/transfer',owner,owner,{'X-Super-Target':visitor})],
  ]){
    assert.equal(res.status,409,label)
    const text=await res.text()
    assert.equal(text,'Place transfer in progress.',label)
    assert.ok(!text.includes(lastToken),`${label} must never leak transfer_token`)
  }
  // Third party transferring into pending target also returns 409 'Place transfer in progress.'
  assert.equal((await hubReq('/registered',visitor,visitor)).status,204)
  const intoPending=await hubReq('/transfer',visitor,visitor,{'X-Super-Target':other})
  assert.equal(intoPending.status,409)
  assert.equal(await intoPending.text(),'Place transfer in progress.')
  // administer() surfaces 'Place transfer in progress.' instead of misleading 'Target already owns a place.'
  const visitorWs=await connectWS('place-v1:'+visitor,visitor,visitor)
  const admPending=await send('place-v1:'+visitor,visitorWs,{type:'place',request:++seq,op:'transfer',rev:0,nextOwner:other})
  assert.equal(admPending.error,'Place transfer in progress.')
  // Public routePlace fails closed with 403 'Place unavailable' (never leaks internal 409 message)
  const rp=await routePlace(new URL(origin+'/api/super/world?place='+other),env.SUPER_WORLD,new Headers({'X-Super-Actor':other}),ids[3])
  assert.equal(rp.status,403)
  assert.equal(await rp.text(),'Place unavailable')
  // Pre-hi socket directly hitting place-v1:<other> during P2h is blocked from creating an orphan row
  const bobP2h=await connectWS('place-v1:'+other,other,other,{reasons:1})
  assert.equal(bobP2h.code,4004)
  assert.equal(bobP2h.reason,'place_rollback')
  assert.equal(bobP2h.packets[0].reason,'place_rollback')
  const destDo=getDO('place-v1:'+other)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  // Release /place/import with 500 -> rollback clears pending slot -> retry transfer succeeds with /transfer/commit retry
  releaseImp()
  const p2hFail=await p2hXfer
  assert.equal(p2hFail.error,'Transfer failed while migrating room.')
  assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)
  assert.equal(dir.sql.exec('SELECT status,transfer_token FROM places WHERE owner=?',owner)[0].transfer_token,null)
  hooks.importHook=null
  // /transfer/commit transient 500 then succeeds on retry (attempt 2)
  hooks.commitHook=async(_req,n)=>n===1?new Response('blip',{status:500}):null
  const retryP2h=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(retryP2h.transferredTo,other)
  assert.equal(commitCalls,2)
  assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',owner)[0].transfer_token,null)
  assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',other)[0].transfer_token,null)
  assert.equal(loadPlace(destDo.sql,other).name,'Vault')
  // Also verify /transfer/commit retries once after a throw
  resetCluster()
  const aliceWsCommit=await connectWS('place-v1:'+owner,owner,owner)
  hooks.commitHook=async(_req,n)=>{if(n===1)throw Error('commit blip');return null}
  const throwCommitRetry=await send('place-v1:'+owner,aliceWsCommit,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(throwCommitRetry.transferredTo,other)
  assert.equal(commitCalls,2)
  assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',other)[0].transfer_token,null)

  // 2. R6-404-GAP-GHOST-ROOM + suspended hi across hub /transfer/rollback
  resetCluster()
  const aliceWs404=await connectWS('place-v1:'+owner,owner,owner)
  let hubRbEntered,releaseHubRb
  const hubRbStarted=new Promise(r=>{hubRbEntered=r})
  hooks.importHook=async()=>new Response('service unavailable',{status:503})
  hooks.dirRollbackHook=async()=>{
    hubRbEntered()
    await new Promise(r=>{releaseHubRb=r})
    return null
  }
  // Start a hi suspended in crypto.subtle.digest across both import 503 and hub /transfer/rollback
  const realDigest=crypto.subtle.digest.bind(crypto.subtle)
  let digestPaused,releaseDigest
  const digestStarted=new Promise(r=>{digestPaused=r})
  const origDescriptor=Object.getOwnPropertyDescriptor(crypto.subtle,'digest')
  let suspendedHiPromise=null
  const pausedBob=openRawWS('place-v1:'+other,other,other)
  try{
    Object.defineProperty(crypto.subtle,'digest',{configurable:true,writable:true,value:async(...args)=>{
      digestPaused()
      await new Promise(r=>{releaseDigest=r})
      return realDigest(...args)
    }})
    suspendedHiPromise=destDo.world.webSocketMessage(pausedBob,JSON.stringify({
      type:'hi',key:'b'.repeat(36),name:'Bob',expected:other,place:other,invite:'a'.repeat(64),reasons:1,
    }))
    await digestStarted
  }finally{
    if(origDescriptor)Object.defineProperty(crypto.subtle,'digest',origDescriptor)
    else delete crypto.subtle.digest
  }
  const gap404Xfer=send('place-v1:'+owner,aliceWs404,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  await hubRbStarted
  // /place/import returned 503 -> /place/import/rollback returned 404 (NO place_rollback_guard written)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)
  assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',other)[0].transfer_token,lastToken)
  // Bob's hi, configure rev:0, and setPassword rev:0 are ALL blocked while transfer_token is still set
  const bobGapHi=await connectWS('place-v1:'+other,other,other,{reasons:1})
  assert.equal(bobGapHi.code,4004)
  assert.equal(bobGapHi.reason,'place_rollback')
  const bobCfg=openRawWS('place-v1:'+other,other,other)
  bobCfg.serializeAttachment({user:other,place:other,at:clock.now,tokens:35,player:{id:other,x:spawn.x,y:spawn.y,name:'Bob'}})
  await send('place-v1:'+other,bobCfg,{type:'place',request:++seq,op:'configure',rev:0,name:'Gap404',public:true,allow:[],block:[]})
  assert.equal(bobCfg.code,4004)
  assert.equal(bobCfg.reason,'place_rollback')
  const bobPw=openRawWS('place-v1:'+other,other,other)
  bobPw.serializeAttachment({user:other,place:other,at:clock.now,tokens:35,player:{id:other,x:spawn.x,y:spawn.y,name:'Bob'}})
  await send('place-v1:'+other,bobPw,{type:'place',request:++seq,op:'setPassword',rev:0,password:'gap-pass'})
  assert.equal(bobPw.code,4004)
  assert.equal(bobPw.reason,'place_rollback')
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  // Finish hub /transfer/rollback and then resume the suspended hi -> fails closed with 4004 'place_rollback'
  releaseHubRb()
  const gap404Res=await gap404Xfer
  assert.equal(gap404Res.error,'Transfer failed while migrating room.')
  assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)
  releaseDigest()
  await suspendedHiPromise
  assert.equal(pausedBob.code,4004)
  assert.equal(pausedBob.reason,'place_rollback')
  assert.equal(pausedBob.packets[0].reason,'place_rollback')
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)

  // 3. P2j / R6-FINALIZE-500-PERMANENT-LOCKOUT: finalize_rollback retry, reconciliation error & X-Super-Independent self-heal
  // 3a: transient 500 once then succeeds on retry -> clean rollback error, guard cleared
  resetCluster()
  const aliceWsFin=await connectWS('place-v1:'+owner,owner,owner)
  hooks.importHook=async(key,req)=>{
    await getDO(key).world.fetch(req)
    throw Error('dropped response after commit')
  }
  hooks.finalizeHook=async(_key,_req,n)=>n===1?new Response('transient',{status:500}):null
  const finRetryOk=await send('place-v1:'+owner,aliceWsFin,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(finRetryOk.error,'Transfer failed while migrating room.')
  assert.equal(finalizeCalls,2)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)

  // 3b: persistent 500 / forged 200 / throw on finalize_rollback -> surfaces reconciliation error and retains guard
  for(const [label,makeRes] of [
    ['500',()=>new Response('down',{status:500})],
    ['forged 200',()=>Response.json({status:'ok',owner:other},{status:200})],
    ['wrong-owner 200',()=>Response.json({status:'finalized',owner:visitor},{status:200})],
    ['throw',()=>{throw Error('rpc down')}],
  ]){
    resetCluster()
    const freshAlice=await connectWS('place-v1:'+owner,owner,owner)
    hooks.importHook=async(key,req)=>{
      await getDO(key).world.fetch(req)
      throw Error('dropped response after commit')
    }
    hooks.finalizeHook=async()=>makeRes()
    const finFail=await send('place-v1:'+owner,freshAlice,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
    assert.equal(finFail.error,'Transfer rollback incomplete: reconciliation needed.',label)
    assert.equal(finalizeCalls,2,label)
    assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,1,label)
  }

  // 3c: stale guard must NOT self-heal on pending token, absent row, rev>0, inactive, or non-owner, and MUST self-heal on active rev=0 transfer_token=null
  const stuckToken=destDo.sql.exec('SELECT token FROM place_rollback_guard WHERE id=1')[0].token
  // Pending row with guard.token -> 409, no X-Super-Independent, guard retained
  dir.sql.exec("INSERT INTO places(owner,created_at,updated_at,status,rev,deleted_at,name,transferred_to,transfer_token) VALUES(?,?,?,'active',0,NULL,'Pending',NULL,?)",other,clock.now,clock.now,stuckToken)
  const pendingCheck=await hubReq('/registered',other,other,{'X-Super-Check-Only':'1'})
  assert.equal(pendingCheck.status,409)
  assert.equal(pendingCheck.headers.get('X-Super-Independent'),null)
  assert.equal((await connectWS('place-v1:'+other,other,other,{reasons:1})).reason,'place_rollback')
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,1)
  // Absent row -> 403, no X-Super-Independent, guard retained
  dir.sql.exec('DELETE FROM places WHERE owner=?',other)
  assert.equal((await hubReq('/registered',other,other,{'X-Super-Check-Only':'1'})).status,403)
  assert.equal((await connectWS('place-v1:'+other,other,other,{reasons:1})).reason,'place_rollback')
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,1)
  // Independent registration, then rev=1 (inactive -> active) -> 204 WITHOUT X-Super-Independent, guard retained
  assert.equal((await hubReq('/registered',other,other)).status,204)
  assert.equal((await hubReq('/deactivate',other,other)).status,200)
  const inactCheck=await hubReq('/registered',other,other,{'X-Super-Check-Only':'1'})
  assert.equal(inactCheck.status,204)
  assert.equal(inactCheck.headers.get('X-Super-Independent'),null)
  assert.equal((await connectWS('place-v1:'+other,other,other,{reasons:1})).reason,'place_rollback')
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,1)
  assert.equal((await hubReq('/restore',other,other)).status,200)
  const rev1Check=await hubReq('/registered',other,other,{'X-Super-Check-Only':'1'})
  assert.equal(rev1Check.status,204)
  assert.equal(rev1Check.headers.get('X-Super-Independent'),null)
  assert.equal((await connectWS('place-v1:'+other,other,other,{reasons:1})).reason,'place_rollback')
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,1)
  // Fresh independent active rev=0, transfer_token=null -> emits X-Super-Independent: 1 (owner only)
  dir.sql.exec('DELETE FROM places WHERE owner=?',other)
  assert.equal((await hubReq('/registered',other,other)).status,204)
  const nonOwnerCheck=await hubReq('/registered',other,visitor,{'X-Super-Check-Only':'1'})
  assert.equal(nonOwnerCheck.status,204)
  assert.equal(nonOwnerCheck.headers.get('X-Super-Independent'),null)
  const indepCheck=await hubReq('/registered',other,other,{'X-Super-Check-Only':'1'})
  assert.equal(indepCheck.status,204)
  assert.equal(indepCheck.headers.get('X-Super-Independent'),'1')
  // Token race: if guard token changes during check-only await, DELETE WHERE id=1 AND token=? preserves newer guard
  const newerToken='22222222-2222-4222-8222-222222222222'
  hooks.checkOnlyHook=async()=>{
    destDo.sql.exec('UPDATE place_rollback_guard SET token=? WHERE id=1',newerToken)
    return null
  }
  const racedWs=await connectWS('place-v1:'+other,other,other,{reasons:1})
  hooks.checkOnlyHook=null
  assert.equal(racedWs.code,4004)
  assert.equal(racedWs.reason,'place_rollback')
  assert.equal(destDo.sql.exec('SELECT token FROM place_rollback_guard WHERE id=1')[0].token,newerToken)
  // Now clean hi self-heals stale guard and admits Bob!
  const healedBob=await connectWS('place-v1:'+other,other,other,{reasons:1})
  assert.equal(healedBob.packets[0].type,'welcome')
  assert.equal(healedBob.readyState,1)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)
  // Also verify administer() self-heals stale guard when Bob already has an open socket
  destDo.sql.exec('INSERT OR REPLACE INTO place_rollback_guard(id,token,at) VALUES(1,?,?)',newerToken,clock.now)
  const healedCfg=await send('place-v1:'+other,healedBob,{type:'place',request:++seq,op:'configure',rev:0,name:'My Own Room',public:false,allow:[],block:[]})
  assert.equal(healedCfg.place.name,'My Own Room')
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)

  // 4. Hardening guards: _importPlaceRoute guard-delete order, commitPoses null/missing-player guard, administer P2g throwing serializeAttachment
  // 4a: _importPlaceRoute preserves place_rollback_guard when existing.rev > 0 or existing.status === 'transferred'
  for(const [label,policy] of [
    ['rev>0',{owner:other,name:'Existing',public:false,rev:1,allow:[],block:[],epoch:0,hash:null,pwEpoch:0,status:'active'}],
    ['transferred',{owner:other,name:'Moved',public:false,rev:0,allow:[],block:[],epoch:0,hash:null,pwEpoch:0,status:'transferred'}],
  ]){
    destDo.sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',JSON.stringify(policy))
    destDo.sql.exec('INSERT OR REPLACE INTO place_rollback_guard(id,token,at) VALUES(1,?,?)',stuckToken,clock.now)
    const impConflict=await destDo.world.fetch(new Request('https://super.internal/place/import',{
      method:'POST',headers:{'content-type':'application/json','X-Super-Place':other,'X-Super-Actor':owner},
      body:JSON.stringify({transferToken:'33333333-3333-4333-8333-333333333333',policy:{owner:other,name:'New',public:false,rev:2}}),
    }))
    assert.equal(impConflict.status,409,label)
    assert.equal(await impConflict.text(),'Place already initialized',label)
    assert.equal(destDo.sql.exec('SELECT token FROM place_rollback_guard WHERE id=1')[0].token,stuckToken,`${label} retains guard`)
  }
  // 4b: commitPoses skips null and missing-player attachments cleanly
  resetCluster()
  const beforeEvents=destDo.sql.exec('SELECT count(*) n FROM events')[0].n
  const beforeAnchors=destDo.sql.exec('SELECT count(*) n FROM anchors')[0].n
  const nullWs={readyState:1,packets:[],close(){this.readyState=3},send(){},serializeAttachment(){},deserializeAttachment:()=>null}
  const noPlayerWs={readyState:1,packets:[],close(){this.readyState=3},send(){},serializeAttachment(){},deserializeAttachment:()=>({user:other,tokens:35})}
  const fakeEntry={a:{player:{id:other,x:spawn.x,y:spawn.y},n:1,time:clock.now},payload:'{}'}
  destDo.world.commits={moves:new Map([[nullWs,fakeEntry],[noPlayerWs,fakeEntry]]),timer:null}
  destDo.world.commitPoses()
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM events')[0].n,beforeEvents)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM anchors')[0].n,beforeAnchors)
  // 4c: administer P2g refusal survives throwing ws.serializeAttachment
  const throwWs={readyState:1,packets:[],code:null,reason:null,
    close(code,reason){this.code=code;this.reason=reason;this.readyState=3},
    send(raw){this.packets.push(JSON.parse(raw))},
    serializeAttachment(att){if(att?.denied)throw Error('socket closing')},
    deserializeAttachment:()=>({user:other,place:other,at:clock.now,tokens:35,player:{id:other,x:spawn.x,y:spawn.y,name:'Bob'}})}
  destDo.sockets.push(throwWs)
  await destDo.world.webSocketMessage(throwWs,JSON.stringify({type:'place',request:++seq,op:'configure',rev:0,name:'P2g Throw',public:true,allow:[],block:[]}))
  assert.equal(throwWs.code,4004)
  assert.equal(throwWs.reason,'place_rollback')
  assert.match(throwWs.packets.at(-1).error,/rolled back/)
})

test('R8 durable pending_transfer_commit alarm retry, finalize_rollback lost-response 404 retry & cleared-guard _verifyRegistered TOCTOU oracle',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const {routePlace}=await import('./places-server.mjs')
  const {spawn}=await import('./floor.mjs')

  const dos=new Map()
  const hooks={commitHook:null,importHook:null,finalizeHook:null,checkOnlyHook:null}
  let commitCalls=0,finalizeCalls=0,lastToken=null,checkOnlyCalls=0
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({async fetch(req){
      const url=new URL(req.url)
      if(key==='places-v1'&&url.pathname==='/transfer'){
        lastToken=req.headers.get('X-Super-Transfer-Token')
      }
      if(key==='places-v1'&&url.pathname==='/transfer/commit'){
        commitCalls++
        if(hooks.commitHook){
          const override=await hooks.commitHook(req,commitCalls)
          if(override)return override
        }
      }
      if(key==='places-v1'&&url.pathname==='/registered'&&req.headers.get('X-Super-Check-Only')==='1'){
        checkOnlyCalls++
        if(hooks.checkOnlyHook){
          const override=await hooks.checkOnlyHook(req,checkOnlyCalls)
          if(override)return override
        }
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import'&&hooks.importHook){
        const override=await hooks.importHook(key,req)
        if(override)return override
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import/finalize_rollback'){
        finalizeCalls++
        if(hooks.finalizeHook){
          const override=await hooks.finalizeHook(key,req,finalizeCalls)
          if(override)return override
        }
      }
      if(key.startsWith('place-v1:')&&req.method==='GET'){
        return {status:101,place:req.headers.get('X-Super-Place')}
      }
      return getDO(key).world.fetch(req)
    }}),
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    const alarms=[]
    let sp=0
    const storage={sql,setAlarm:async ts=>{alarms.push(ts)},getAlarm:async()=>alarms.at(-1)??null,transactionSync(fn){
      const tag='sp_'+(++sp)
      db.exec('SAVEPOINT '+tag)
      try{const r=fn();db.exec('RELEASE '+tag);return r}
      catch(e){db.exec('ROLLBACK TO '+tag+'; RELEASE '+tag);throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,db,sockets,alarms,storage}
    dos.set(key,entry)
    return entry
  }
  function openRawWS(doKey,user,place=null){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data)}
    d.sockets.push(ws)
    return ws
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={}){
    const ws=openRawWS(doKey,user,place)
    clock.now+=50
    await getDO(doKey).world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'a'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m,dt=1000)=>{clock.now+=dt;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}
  const hubReq=(path,place,actor,extra={})=>getDO('places-v1').world.fetch(new Request('https://super.internal'+path,{
    method:'POST',headers:{'X-Super-Place':place,'X-Super-Actor':actor,...extra},
  }))

  const dir=getDO('places-v1')
  const ownerDo=getDO('place-v1:'+owner)
  const destDo=getDO('place-v1:'+other)
  assert.equal((await hubReq('/registered',owner,owner)).status,204)
  const seedWs=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,seedWs,{type:'place',request:++seq,op:'configure',rev:0,name:'Vault',public:true,allow:[],block:[]})
  const baseOwnerPolicy=ownerDo.sql.exec('SELECT policy FROM place_settings WHERE id=1')[0].policy
  const resetCluster=()=>{
    hooks.commitHook=null
    hooks.importHook=null
    hooks.finalizeHook=null
    hooks.checkOnlyHook=null
    commitCalls=0
    finalizeCalls=0
    checkOnlyCalls=0
    lastToken=null
    ownerDo.sockets.length=0
    ownerDo.alarms.length=0
    destDo.sockets.length=0
    destDo.alarms.length=0
    dir.sql.exec('DELETE FROM places WHERE owner!=?',owner)
    dir.sql.exec("UPDATE places SET status='active',transferred_to=NULL,transfer_token=NULL,rev=0 WHERE owner=?",owner)
    ownerDo.sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',baseOwnerPolicy)
    ownerDo.sql.exec('CREATE TABLE IF NOT EXISTS pending_transfer_commit(id INTEGER PRIMARY KEY CHECK(id=1), from_owner TEXT NOT NULL, to_owner TEXT NOT NULL, token TEXT NOT NULL, at INTEGER NOT NULL)')
    ownerDo.sql.exec('DELETE FROM pending_transfer_commit')
    destDo.sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
    destDo.sql.exec('DELETE FROM place_settings')
    destDo.sql.exec('CREATE TABLE IF NOT EXISTS place_rollback_guard(id INTEGER PRIMARY KEY CHECK(id=1), token TEXT NOT NULL, at INTEGER NOT NULL)')
    destDo.sql.exec('DELETE FROM place_rollback_guard')
    destDo.sql.exec('DELETE FROM events')
    destDo.sql.exec('DELETE FROM anchors')
  }

  // 1. Happy-path transfer clears pending_transfer_commit with 0 stray alarms and no pendingCommit flag
  resetCluster()
  const happyAlice=await connectWS('place-v1:'+owner,owner,owner)
  const happyReply=await send('place-v1:'+owner,happyAlice,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(happyReply.transferredTo,other)
  assert.equal(happyReply.pendingCommit,undefined)
  assert.equal(commitCalls,1)
  assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,0)
  assert.equal(ownerDo.alarms.length,0)
  assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',other)[0].transfer_token,null)

  // 2. P2o_COMMIT_FAIL_LOCKOUT / R7-COMMIT-FAIL-PERMANENT-LOCKOUT: 500x2, throwx2, forged 200x2
  for(const [label,makeRes] of [
    ['500x2',()=>new Response('down',{status:500})],
    ['throwx2',()=>{throw Error('hub down')}],
    ['forged 200x2',()=>Response.json({status:'ok',from:owner,to:other},{status:200})],
  ]){
    resetCluster()
    const aliceWs=await connectWS('place-v1:'+owner,owner,owner)
    hooks.commitHook=async()=>makeRes()
    const res=await send('place-v1:'+owner,aliceWs,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
    assert.equal(res.transferredTo,other,label)
    assert.equal(res.pendingCommit,true,label)
    assert.equal(commitCalls,2,label)
    const pendingRows=ownerDo.sql.exec('SELECT from_owner,to_owner,token FROM pending_transfer_commit')
    assert.equal(pendingRows.length,1,label)
    assert.equal(pendingRows[0].from_owner,owner,label)
    assert.equal(pendingRows[0].to_owner,other,label)
    assert.equal(pendingRows[0].token,lastToken,label)
    assert.equal(ownerDo.alarms.length,1,label)
    assert.equal(ownerDo.alarms[0],clock.now+1000,label)
    // Bob stays locked out until alarm() completes /transfer/commit
    assert.equal((await hubReq('/registered',other,other)).status,409,label)
    assert.equal((await routePlace(new URL(origin+'/api/super/world?place='+other),env.SUPER_WORLD,new Headers({'X-Super-Actor':other}),ids[3])).status,403,label)
    // Recover hub and fire alarm() with 0 open sockets
    hooks.commitHook=null
    ownerDo.sockets.length=0
    ownerDo.alarms.length=0
    await ownerDo.world.alarm()
    assert.equal(commitCalls,3,label)
    assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,0,label)
    assert.equal(ownerDo.alarms.length,0,`${label} schedules no stray alarm after clearing pending commit`)
    assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',owner)[0].transfer_token,null,label)
    assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',other)[0].transfer_token,null,label)
    // Bob immediately passes routePlace (101) and receives welcome
    assert.equal((await routePlace(new URL(origin+'/api/super/world?place='+other),env.SUPER_WORLD,new Headers({'X-Super-Actor':other}),ids[3])).status,101,label)
    const bobWs=await connectWS('place-v1:'+other,other,other)
    assert.equal(bobWs.packets[0].type,'welcome',label)
  }

  // Mock ctx.storage without setAlarm does not throw on commit failure
  resetCluster()
  const origSetAlarm=ownerDo.storage.setAlarm
  delete ownerDo.storage.setAlarm
  try{
    const aliceNoAlarm=await connectWS('place-v1:'+owner,owner,owner)
    hooks.commitHook=async()=>new Response('down',{status:500})
    const noAlarmRes=await send('place-v1:'+owner,aliceNoAlarm,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
    assert.equal(noAlarmRes.pendingCommit,true)
    assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,1)
  }finally{
    ownerDo.storage.setAlarm=origSetAlarm
  }

  // 3. P2p_FINALIZE_LOST_RESPONSE: attempt 1 deletes guard and drops response -> attempt 2 receives 404 {status:'absent',owner}
  resetCluster()
  const aliceFinOk=await connectWS('place-v1:'+owner,owner,owner)
  hooks.importHook=async(key,req)=>{
    await getDO(key).world.fetch(req)
    throw Error('import response lost after commit')
  }
  hooks.finalizeHook=async(key,req,n)=>{
    if(n===1){
      const res=await getDO(key).world.fetch(req)
      assert.equal(res.status,200)
      throw Error('finalize response dropped after delete')
    }
    return null
  }
  const lostFinRes=await send('place-v1:'+owner,aliceFinOk,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(lostFinRes.error,'Transfer failed while migrating room.')
  assert.equal(finalizeCalls,2)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)

  // Attempt 1 returns 404 {status:'absent',owner} -> rejected on attempt 0 (still retries attempt 2)
  resetCluster()
  const aliceFin404First=await connectWS('place-v1:'+owner,owner,owner)
  hooks.importHook=async(key,req)=>{
    await getDO(key).world.fetch(req)
    throw Error('import response lost')
  }
  hooks.finalizeHook=async(_key,_req,n)=>n===1
    ?Response.json({status:'absent',owner:other},{status:404})
    :new Response('still down',{status:500})
  const first404Fail=await send('place-v1:'+owner,aliceFin404First,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(first404Fail.error,'Transfer rollback incomplete: reconciliation needed.')
  assert.equal(finalizeCalls,2)

  // Forged plain-text 404 and forged 200 on attempt 2 STILL return reconciliation error
  for(const [label,makeAttempt2] of [
    ['plain-text 404',()=>new Response('not found',{status:404})],
    ['wrong-owner 404',()=>Response.json({status:'absent',owner:visitor},{status:404})],
    ['forged 200',()=>Response.json({status:'ok',owner:other},{status:200})],
  ]){
    resetCluster()
    const aliceForged=await connectWS('place-v1:'+owner,owner,owner)
    hooks.importHook=async(key,req)=>{
      await getDO(key).world.fetch(req)
      throw Error('import response lost')
    }
    hooks.finalizeHook=async(key,req,n)=>{
      if(n===1){
        await getDO(key).world.fetch(req)
        throw Error('finalize response dropped')
      }
      return makeAttempt2()
    }
    const forgedFinRes=await send('place-v1:'+owner,aliceForged,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
    assert.equal(forgedFinRes.error,'Transfer rollback incomplete: reconciliation needed.',label)
    assert.equal(finalizeCalls,2,label)
  }

  // 4. R7-CLEARED-GUARD-HI-TOCTOU & R7-CLEARED-GUARD-ADMIN-SPLIT-BRAIN
  // Bob is independently registered (rev=0, transfer_token=null) with a stale guard; during
  // _tryClearStaleRollbackGuard's check-only await, a concurrent transfer bob->charlie starts.
  const staleToken='44444444-4444-4444-8444-444444444444'
  const raceToken='55555555-5555-4555-8555-555555555555'
  for(const mode of ['hi','admin']){
    resetCluster()
    assert.equal((await hubReq('/registered',other,other)).status,204)
    destDo.sql.exec('INSERT OR REPLACE INTO place_rollback_guard(id,token,at) VALUES(1,?,?)',staleToken,clock.now)
    hooks.checkOnlyHook=async(req,n)=>{
      if(n===1){
        const res=await dir.world.fetch(req)
        assert.equal(res.status,204)
        assert.equal(res.headers.get('X-Super-Independent'),'1')
        // Start bob -> visitor transfer after check-only returned X-Super-Independent:1
        const xfer=await hubReq('/transfer',other,other,{'X-Super-Target':visitor,'X-Super-Transfer-Token':raceToken})
        assert.equal(xfer.status,200)
        return res
      }
      return null
    }
    if(mode==='hi'){
      const racedBob=await connectWS('place-v1:'+other,other,other,{reasons:1})
      assert.equal(checkOnlyCalls,2)
      assert.equal(racedBob.code,4004)
      assert.equal(racedBob.reason,'place_rollback')
      assert.equal(racedBob.packets[0].reason,'place_rollback')
    }else{
      const racedBob=openRawWS('place-v1:'+other,other,other)
      racedBob.serializeAttachment({user:other,place:other,at:clock.now,tokens:35,player:{id:other,x:spawn.x,y:spawn.y,name:'Bob'}})
      await send('place-v1:'+other,racedBob,{type:'place',request:++seq,op:'configure',rev:0,name:'Split Brain',public:true,allow:[],block:[]})
      assert.equal(checkOnlyCalls,2)
      assert.equal(racedBob.code,4004)
      assert.equal(racedBob.reason,'place_rollback')
      assert.match(racedBob.packets.at(-1).error,/rolled back/)
    }
    assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0,mode)
    assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0,mode)
  }

  // 5. R7-HI-POSTGUARD-NULL-TYPEERROR: null attachment after _tryClearStaleRollbackGuard and _verifyRegistered
  for(const stage of ['postGuard','postReg']){
    resetCluster()
    assert.equal((await hubReq('/registered',other,other)).status,204)
    if(stage==='postGuard'){
      destDo.sql.exec('INSERT OR REPLACE INTO place_rollback_guard(id,token,at) VALUES(1,?,?)',staleToken,clock.now)
    }
    let reads=0
    let data={user:other,place:other,at:clock.now,tokens:35}
    const nullAfterAwaitWs={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){this.code=code;this.reason=reason;this.readyState=3},
      send(raw){this.packets.push(JSON.parse(raw))},
      serializeAttachment(a){data=structuredClone(a)},
      deserializeAttachment(){reads++;return reads>=3?null:structuredClone(data)}}
    destDo.sockets.push(nullAfterAwaitWs)
    await destDo.world.webSocketMessage(nullAfterAwaitWs,JSON.stringify({
      type:'hi',key:'a'.repeat(36),name:'Bob',expected:other,place:other,reasons:1,
    }))
    assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0,stage)
    assert.equal(nullAfterAwaitWs.packets.length,0,stage)
  }
})

test('R9 idempotent /transfer/commit lost-200 recovery, single-setAlarm capped backoff, content-type & finalize gating, attachment throw & postReg expiry oracle',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const {routePlace}=await import('./places-server.mjs')

  const dos=new Map()
  const hooks={commitHook:null,importHook:null,finalizeHook:null,checkOnlyHook:null,getHook:null}
  let commitCalls=0,finalizeCalls=0,lastToken=null
  const clock={now:1800000000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>{
      if(hooks.getHook)hooks.getHook(key)
      return {async fetch(req){
        const url=new URL(req.url)
        if(key==='places-v1'&&url.pathname==='/transfer'){
          lastToken=req.headers.get('X-Super-Transfer-Token')
        }
        if(key==='places-v1'&&url.pathname==='/transfer/commit'){
          commitCalls++
          if(hooks.commitHook){
            const override=await hooks.commitHook(req,commitCalls)
            if(override)return override
          }
        }
        if(key==='places-v1'&&url.pathname==='/registered'&&req.headers.get('X-Super-Check-Only')==='1'&&hooks.checkOnlyHook){
          const override=await hooks.checkOnlyHook(req)
          if(override)return override
        }
        if(key.startsWith('place-v1:')&&url.pathname==='/place/import'&&hooks.importHook){
          const override=await hooks.importHook(key,req)
          if(override)return override
        }
        if(key.startsWith('place-v1:')&&url.pathname==='/place/import/finalize_rollback'){
          finalizeCalls++
          if(hooks.finalizeHook){
            const override=await hooks.finalizeHook(key,req,finalizeCalls)
            if(override)return override
          }
        }
        if(key.startsWith('place-v1:')&&req.method==='GET'){
          return {status:101,place:req.headers.get('X-Super-Place')}
        }
        return getDO(key).world.fetch(req)
      }}
    },
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    const alarms=[]
    let sp=0
    const storage={sql,setAlarm:async ts=>{alarms.push(ts)},getAlarm:async()=>alarms.at(-1)??null,transactionSync(fn){
      const tag='sp_'+(++sp)
      db.exec('SAVEPOINT '+tag)
      try{const r=fn();db.exec('RELEASE '+tag);return r}
      catch(e){db.exec('ROLLBACK TO '+tag+'; RELEASE '+tag);throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,db,sockets,alarms,storage}
    dos.set(key,entry)
    return entry
  }
  function openRawWS(doKey,user,place=null,overrides={}){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data),
      ...overrides}
    d.sockets.push(ws)
    return ws
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={},overrides={}){
    const ws=openRawWS(doKey,user,place,overrides)
    clock.now+=50
    await getDO(doKey).world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'a'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m,dt=1000)=>{clock.now+=dt;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}
  const hubReq=(path,place,actor,extra={})=>getDO('places-v1').world.fetch(new Request('https://super.internal'+path,{
    method:'POST',headers:{'X-Super-Place':place,'X-Super-Actor':actor,...extra},
  }))

  const dir=getDO('places-v1')
  const ownerDo=getDO('place-v1:'+owner)
  const destDo=getDO('place-v1:'+other)
  // Seed pre-R9 places table without committed_transfer_token to prove ALTER migration works.
  dir.sql.exec("CREATE TABLE places(owner TEXT PRIMARY KEY, created_at INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL DEFAULT 0, status TEXT NOT NULL DEFAULT 'active', rev INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER, name TEXT NOT NULL DEFAULT 'Side room', transferred_to TEXT, transfer_token TEXT)")
  assert.equal((await hubReq('/registered',owner,owner)).status,204)
  const seedWs=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,seedWs,{type:'place',request:++seq,op:'configure',rev:0,name:'Vault',public:true,allow:[],block:[]})
  const baseOwnerPolicy=ownerDo.sql.exec('SELECT policy FROM place_settings WHERE id=1')[0].policy
  const resetCluster=()=>{
    hooks.commitHook=null
    hooks.importHook=null
    hooks.finalizeHook=null
    hooks.checkOnlyHook=null
    hooks.getHook=null
    commitCalls=0
    finalizeCalls=0
    lastToken=null
    ownerDo.sockets.length=0
    ownerDo.alarms.length=0
    destDo.sockets.length=0
    destDo.alarms.length=0
    dir.sql.exec('DELETE FROM places WHERE owner!=?',owner)
    dir.sql.exec("UPDATE places SET status='active',transferred_to=NULL,transfer_token=NULL,committed_transfer_token=NULL,rev=0 WHERE owner=?",owner)
    ownerDo.sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',baseOwnerPolicy)
    ownerDo.sql.exec('DROP TABLE IF EXISTS pending_transfer_commit')
    destDo.sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
    destDo.sql.exec('DELETE FROM place_settings')
    destDo.sql.exec('CREATE TABLE IF NOT EXISTS place_rollback_guard(id INTEGER PRIMARY KEY CHECK(id=1), token TEXT NOT NULL, at INTEGER NOT NULL)')
    destDo.sql.exec('DELETE FROM place_rollback_guard')
    destDo.sql.exec('DELETE FROM events')
    destDo.sql.exec('DELETE FROM anchors')
  }

  // 1a. Lost 200 on /transfer/commit call 1 -> call 2 gets idempotent 200 {status:'committed'}
  resetCluster()
  const alice1a=await connectWS('place-v1:'+owner,owner,owner)
  hooks.commitHook=async(req,n)=>{
    if(n===1){
      const res=await dir.world.fetch(req)
      assert.equal(res.status,200)
      throw Error('lost commit 200 on call 1')
    }
    return null
  }
  const res1a=await send('place-v1:'+owner,alice1a,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(res1a.transferredTo,other)
  assert.equal(res1a.pendingCommit,undefined)
  assert.equal(commitCalls,2)
  assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,0)
  assert.equal(ownerDo.alarms.length,0)
  assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',owner)[0].transfer_token,null)
  assert.equal(dir.sql.exec('SELECT committed_transfer_token FROM places WHERE owner=?',owner)[0].committed_transfer_token,lastToken)
  // /lookup never exposes transfer_token or committed_transfer_token
  const lookupBody=await (await hubReq('/lookup',other,other)).json()
  assert.equal(lookupBody.place.committed_transfer_token,undefined)
  assert.equal(lookupBody.place.transfer_token,undefined)
  assert.equal((await routePlace(new URL(origin+'/api/super/world?place='+other),env.SUPER_WORLD,new Headers({'X-Super-Actor':other}),ids[3])).status,101)
  assert.equal((await connectWS('place-v1:'+other,other,other)).packets[0].type,'welcome')

  // 1b. Transient 500 on call 1, lost 200 on call 2 -> alarm() call 3 gets idempotent 200
  resetCluster()
  const alice1b=await connectWS('place-v1:'+owner,owner,owner)
  hooks.commitHook=async(req,n)=>{
    if(n===1)return new Response('transient',{status:500})
    if(n===2){
      const res=await dir.world.fetch(req)
      assert.equal(res.status,200)
      throw Error('lost commit 200 on call 2')
    }
    return null
  }
  const res1b=await send('place-v1:'+owner,alice1b,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(res1b.pendingCommit,true)
  assert.equal(commitCalls,2)
  assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,1)
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+1000)
  const tok1b=lastToken
  ownerDo.sockets.length=0
  ownerDo.alarms.length=0
  clock.now+=1000
  await ownerDo.world.alarm()
  assert.equal(commitCalls,3)
  assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,0)
  assert.equal(ownerDo.alarms.length,0)
  assert.equal((await routePlace(new URL(origin+'/api/super/world?place='+other),env.SUPER_WORLD,new Headers({'X-Super-Actor':other}),ids[3])).status,101)
  assert.equal((await connectWS('place-v1:'+other,other,other)).packets[0].type,'welcome')

  // 1c. Bob transfers onward to Charlie (visitor); Alice's stale tok1b replay still returns 200,
  // while wrong/bogus/empty/missing/wrong-target tokens all return 409.
  const tok2='77777777-7777-4777-8777-777777777777'
  assert.equal((await hubReq('/transfer',other,other,{'X-Super-Target':visitor,'X-Super-Transfer-Token':tok2})).status,200)
  assert.equal((await hubReq('/transfer/commit',other,other,{'X-Super-Target':visitor,'X-Super-Transfer-Token':tok2})).status,200)
  const staleReplay=await hubReq('/transfer/commit',owner,owner,{'X-Super-Target':other,'X-Super-Transfer-Token':tok1b})
  assert.equal(staleReplay.status,200)
  assert.deepEqual(await staleReplay.json(),{status:'committed',from:owner,to:other})
  assert.equal(dir.sql.exec('SELECT status,transferred_to FROM places WHERE owner=?',other)[0].transferred_to,visitor)
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',visitor)[0].status,'active')
  for(const [tgt,tok] of [
    [other,tok2],
    [other,'88888888-8888-4888-8888-888888888888'],
    [other,''],
    [other,null],
    [visitor,tok1b],
  ]){
    const hdr={'X-Super-Target':tgt,...(tok!==null?{'X-Super-Transfer-Token':tok}:{})}
    assert.equal((await hubReq('/transfer/commit',owner,owner,hdr)).status,409)
  }

  // 1d. First commit checks tgtRow.transfer_token === token; mismatch leaves oldRow pending
  resetCluster()
  const tok1d='12121212-1212-4121-8121-121212121212'
  assert.equal((await hubReq('/transfer',owner,owner,{'X-Super-Target':other,'X-Super-Transfer-Token':tok1d})).status,200)
  dir.sql.exec('UPDATE places SET transfer_token=? WHERE owner=?','34343434-3434-4343-8343-343434343434',other)
  assert.equal((await hubReq('/transfer/commit',owner,owner,{'X-Super-Target':other,'X-Super-Transfer-Token':tok1d})).status,409)
  assert.equal(dir.sql.exec('SELECT transfer_token,committed_transfer_token FROM places WHERE owner=?',owner)[0].transfer_token,tok1d)
  assert.equal(dir.sql.exec('SELECT committed_transfer_token FROM places WHERE owner=?',owner)[0].committed_transfer_token,null)

  // /transfer/rollback clears committed_transfer_token
  dir.sql.exec('UPDATE places SET transfer_token=?,committed_transfer_token=? WHERE owner=?',tok1d,'56565656-5656-4565-8565-565656565656',owner)
  dir.sql.exec('UPDATE places SET transfer_token=? WHERE owner=?',tok1d,other)
  assert.equal((await hubReq('/transfer/rollback',owner,owner,{'X-Super-Target':other,'X-Super-Transfer-Token':tok1d})).status,200)
  assert.equal(dir.sql.exec('SELECT committed_transfer_token FROM places WHERE owner=?',owner)[0].committed_transfer_token,null)

  // 2. Double 500 + capped exponential backoff + single setAlarm per alarm() tick + pre-R9 attempts migration
  resetCluster()
  ownerDo.sql.exec('CREATE TABLE pending_transfer_commit(id INTEGER PRIMARY KEY CHECK(id=1), from_owner TEXT NOT NULL, to_owner TEXT NOT NULL, token TEXT NOT NULL, at INTEGER NOT NULL)')
  const alice2=await connectWS('place-v1:'+owner,owner,owner)
  hooks.commitHook=async(_req,n)=>{
    if(n===5)clock.now+=250 // simulate fetch latency to prove fresh Date.now() after flush
    return new Response('down',{status:500})
  }
  const res2=await send('place-v1:'+owner,alice2,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(res2.pendingCommit,true)
  assert.equal(ownerDo.sql.exec('SELECT attempts FROM pending_transfer_commit')[0].attempts,1)
  assert.deepEqual(ownerDo.alarms,[clock.now+1000])
  ownerDo.sockets.length=0
  for(const expectedDelay of [2000,4000,8000,16000,32000,60000,60000]){
    ownerDo.alarms.length=0
    await ownerDo.world.alarm()
    assert.equal(ownerDo.alarms.length,1,`expected exactly 1 setAlarm for delay=${expectedDelay}`)
    assert.equal(ownerDo.alarms[0],clock.now+expectedDelay)
  }
  // SUPER_WORLD.get throwing inside _flushPendingTransferCommit is caught per-attempt and schedules backoff
  let throwGet=true
  hooks.getHook=key=>{if(throwGet&&key==='places-v1')throw Error('namespace get boom')}
  ownerDo.alarms.length=0
  await ownerDo.world.alarm()
  throwGet=false
  hooks.getHook=null
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+60000)

  // 3. Throwing peer.serializeAttachment, peer.deserializeAttachment, null peerAtt, and ws.serializeAttachment
  resetCluster()
  let alice3Data={user:owner,place:owner,at:clock.now,tokens:35}
  const alice3=await connectWS('place-v1:'+owner,owner,owner,{},{
    serializeAttachment:att=>{if(att?.denied)throw Error('owner serialize boom');alice3Data=structuredClone(att)},
    deserializeAttachment:()=>structuredClone(alice3Data),
  })
  const nullPeer=openRawWS('place-v1:'+owner,visitor,owner,{deserializeAttachment:()=>null})
  const throwDeserPeer=openRawWS('place-v1:'+owner,friend,owner,{deserializeAttachment:()=>{throw Error('deser closing')}})
  let throwPeerData={user:visitor,place:owner,at:clock.now,tokens:35,player:{id:visitor,x:100,y:100,name:'Vis'}}
  const throwSerPeer=openRawWS('place-v1:'+owner,visitor,owner,{
    serializeAttachment:()=>{throw Error('peer serialize boom')},
    deserializeAttachment:()=>structuredClone(throwPeerData),
  })
  const res3=await send('place-v1:'+owner,alice3,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(res3.transferredTo,other)
  assert.equal(res3.pendingCommit,undefined)
  assert.equal(commitCalls,1)
  assert.equal(alice3.code,4004)
  assert.equal(alice3.reason,'place_transferred')
  assert.equal(throwSerPeer.code,4004)
  assert.equal(throwSerPeer.reason,'place_transferred')
  assert.equal(nullPeer.readyState,1)
  assert.equal(throwDeserPeer.code,4004)
  assert.equal(throwDeserPeer.reason,'place_transferred')
  assert.equal(throwDeserPeer.readyState,3)
  assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,0)
  assert.equal(ownerDo.alarms.length,0)

  // 4. content-type: text/plain forged JSON 200 rejected on /transfer/commit
  resetCluster()
  const alice4=await connectWS('place-v1:'+owner,owner,owner)
  hooks.commitHook=async()=>new Response(JSON.stringify({status:'committed',from:owner,to:other}),{
    status:200,headers:{'content-type':'text/plain'},
  })
  const res4=await send('place-v1:'+owner,alice4,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(res4.pendingCommit,true)
  assert.equal(commitCalls,2)
  assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,1)
  assert.equal(ownerDo.alarms.length,1)

  // 5. finalize_rollback rejects 404->404, 409->404, forged_200->404, text/plain 200, and text/plain 404; accepts 500->404(json)
  for(const [label,makeRes] of [
    ['404->404',n=>Response.json({status:'absent',owner:other},{status:404})],
    ['409->404',n=>n===1?Response.json({status:'token_mismatch',owner:other},{status:409}):Response.json({status:'absent',owner:other},{status:404})],
    ['forged200->404',n=>n===1?Response.json({status:'ok',owner:other},{status:200}):Response.json({status:'absent',owner:other},{status:404})],
    ['text/plain 200',()=>new Response(JSON.stringify({status:'finalized',owner:other}),{status:200,headers:{'content-type':'text/plain'}})],
    ['throw->text/plain 404',n=>{if(n===1)throw Error('dropped');return new Response(JSON.stringify({status:'absent',owner:other}),{status:404,headers:{'content-type':'text/plain'}})}],
  ]){
    resetCluster()
    const a5=await connectWS('place-v1:'+owner,owner,owner)
    hooks.importHook=async(key,req)=>{await getDO(key).world.fetch(req);throw Error('import lost')}
    hooks.finalizeHook=async(_key,_req,n)=>makeRes(n)
    const r5=await send('place-v1:'+owner,a5,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
    assert.equal(r5.error,'Transfer rollback incomplete: reconciliation needed.',label)
    assert.equal(finalizeCalls,2,label)
  }
  resetCluster()
  const a5ok=await connectWS('place-v1:'+owner,owner,owner)
  hooks.importHook=async(key,req)=>{await getDO(key).world.fetch(req);throw Error('import lost')}
  hooks.finalizeHook=async(key,req,n)=>{
    if(n===1){await getDO(key).world.fetch(req);return new Response('post-commit 500',{status:500})}
    return null
  }
  assert.equal((await send('place-v1:'+owner,a5ok,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})).error,'Transfer failed while migrating room.')
  assert.equal(finalizeCalls,2)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)

  // 6. hi after _verifyRegistered() enforces expired(postReg, Date.now())
  resetCluster()
  assert.equal((await hubReq('/registered',other,other)).status,204)
  hooks.checkOnlyHook=async req=>{
    clock.now+=15*60*1000+1
    return dir.world.fetch(req)
  }
  const expWs=await connectWS('place-v1:'+other,other,other)
  assert.equal(expWs.code,4003)
  assert.equal(expWs.reason,'Renew session')
  assert.equal(expWs.packets.length,0)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
})

test('R10 alarm socket-throw resilience, fail-closed peer eviction, strict isJsonResponse, liveAfter throw rollback, postReg expiry & hi dup-close guards (oracle: invariant + contract)',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const {routePlace}=await import('./places-server.mjs')

  const dos=new Map()
  const hooks={commitHook:null,importHook:null,importRollbackHook:null,hubRollbackHook:null,finalizeHook:null,checkOnlyHook:null}
  const clock={now:1800001000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({async fetch(req){
      const url=new URL(req.url)
      if(key==='places-v1'&&url.pathname==='/transfer/commit'&&hooks.commitHook){
        const override=await hooks.commitHook(req)
        if(override)return override
      }
      if(key==='places-v1'&&url.pathname==='/transfer/rollback'&&hooks.hubRollbackHook){
        const override=await hooks.hubRollbackHook(req)
        if(override)return override
      }
      if(key==='places-v1'&&url.pathname==='/registered'&&req.headers.get('X-Super-Check-Only')==='1'&&hooks.checkOnlyHook){
        const override=await hooks.checkOnlyHook(req)
        if(override)return override
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import'&&hooks.importHook){
        const override=await hooks.importHook(key,req)
        if(override)return override
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import/rollback'&&hooks.importRollbackHook){
        const override=await hooks.importRollbackHook(key,req)
        if(override)return override
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import/finalize_rollback'&&hooks.finalizeHook){
        const override=await hooks.finalizeHook(key,req)
        if(override)return override
      }
      if(key.startsWith('place-v1:')&&req.method==='GET'){
        return {status:101,place:req.headers.get('X-Super-Place')}
      }
      return getDO(key).world.fetch(req)
    }}),
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    const alarms=[]
    let sp=0
    const storage={sql,setAlarm:async ts=>{alarms.push(ts)},getAlarm:async()=>alarms.at(-1)??null,transactionSync(fn){
      const tag='sp_'+(++sp)
      db.exec('SAVEPOINT '+tag)
      try{const r=fn();db.exec('RELEASE '+tag);return r}
      catch(e){db.exec('ROLLBACK TO '+tag+'; RELEASE '+tag);throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,db,sockets,alarms,storage}
    dos.set(key,entry)
    return entry
  }
  function openRawWS(doKey,user,place=null,overrides={}){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data),
      ...overrides}
    d.sockets.push(ws)
    return ws
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={},overrides={}){
    const ws=openRawWS(doKey,user,place,overrides)
    clock.now+=50
    await getDO(doKey).world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'b'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m,dt=1000)=>{clock.now+=dt;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}
  const hubReq=(path,place,actor,extra={})=>getDO('places-v1').world.fetch(new Request('https://super.internal'+path,{
    method:'POST',headers:{'X-Super-Place':place,'X-Super-Actor':actor,...extra},
  }))

  const dir=getDO('places-v1')
  const ownerDo=getDO('place-v1:'+owner)
  const destDo=getDO('place-v1:'+other)
  assert.equal((await hubReq('/registered',owner,owner)).status,204)
  const seedWs=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,seedWs,{type:'place',request:++seq,op:'configure',rev:0,name:'Vault',public:true,allow:[],block:[]})
  const baseOwnerPolicy=ownerDo.sql.exec('SELECT policy FROM place_settings WHERE id=1')[0].policy
  const resetCluster=()=>{
    hooks.commitHook=null
    hooks.importHook=null
    hooks.importRollbackHook=null
    hooks.hubRollbackHook=null
    hooks.finalizeHook=null
    hooks.checkOnlyHook=null
    ownerDo.sockets.length=0
    ownerDo.alarms.length=0
    destDo.sockets.length=0
    destDo.alarms.length=0
    dir.sql.exec('DELETE FROM places WHERE owner!=?',owner)
    dir.sql.exec("UPDATE places SET status='active',transferred_to=NULL,transfer_token=NULL,committed_transfer_token=NULL,rev=0 WHERE owner=?",owner)
    ownerDo.sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',baseOwnerPolicy)
    ownerDo.sql.exec('DROP TABLE IF EXISTS pending_transfer_commit')
    destDo.sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
    destDo.sql.exec('DELETE FROM place_settings')
    destDo.sql.exec('CREATE TABLE IF NOT EXISTS place_rollback_guard(id INTEGER PRIMARY KEY CHECK(id=1), token TEXT NOT NULL, at INTEGER NOT NULL)')
    destDo.sql.exec('DELETE FROM place_rollback_guard')
    destDo.sql.exec('DELETE FROM events')
    destDo.sql.exec('DELETE FROM anchors')
  }

  // 1. P2s_ALARM: null attachment, throwing deserializeAttachment, throwing ws.close (expired & idle), and throwing expiry
  resetCluster()
  const alice1=await connectWS('place-v1:'+owner,owner,owner)
  hooks.commitHook=async()=>new Response('down',{status:500})
  const r1=await send('place-v1:'+owner,alice1,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(r1.pendingCommit,true)
  ownerDo.sockets.length=0
  ownerDo.alarms.length=0
  const nullSock=openRawWS('place-v1:'+owner,visitor,owner,{deserializeAttachment:()=>null})
  const throwDeserSock=openRawWS('place-v1:'+owner,friend,owner,{deserializeAttachment:()=>{throw Error('deser boom')}})
  const throwExpiredClose=openRawWS('place-v1:'+owner,visitor,owner,{
    deserializeAttachment:()=>({user:visitor,place:owner,at:clock.now-20*60*1000,tokens:35,player:{id:visitor,x:0,y:0,name:'Exp'}}),
    close:()=>{throw Error('expired close boom')},
  })
  const throwIdleClose=openRawWS('place-v1:'+owner,friend,owner,{
    deserializeAttachment:()=>({user:friend,place:owner,at:clock.now-120000,tokens:35,player:{id:friend,x:0,y:0,name:'Idle'}}),
    close:()=>{throw Error('idle close boom')},
  })
  // Tick 1: commit still 500 -> bad sockets do not abort alarm(), setAlarm called once with backoff 2000ms
  await ownerDo.world.alarm()
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+2000)
  assert.equal(ownerDo.sql.exec('SELECT attempts FROM pending_transfer_commit')[0].attempts,2)
  assert.equal(nullSock.readyState,3)
  assert.equal(nullSock.code,1011)
  assert.equal(throwDeserSock.readyState,3)
  assert.equal(throwDeserSock.code,1011)
  assert.equal(throwExpiredClose.readyState,1)
  assert.equal(throwIdleClose.readyState,1)
  // Tick 2: commit recovers -> pending cleared, Bob reaches 101 & welcome
  hooks.commitHook=null
  ownerDo.alarms.length=0
  clock.now+=2000
  await ownerDo.world.alarm()
  assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,0)
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+30000)
  assert.equal((await routePlace(new URL(origin+'/api/super/world?place='+other),env.SUPER_WORLD,new Headers({'X-Super-Actor':other}),ids[3])).status,101)
  assert.equal((await connectWS('place-v1:'+other,other,other)).packets[0].type,'welcome')
  // Tick 3: safety.expire() throws -> error propagates, finally still calls setAlarm once with fresh Date.now()
  resetCluster()
  const alice1b=await connectWS('place-v1:'+owner,owner,owner)
  hooks.commitHook=async()=>new Response('down',{status:500})
  assert.equal((await send('place-v1:'+owner,alice1b,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})).pendingCommit,true)
  ownerDo.sockets.length=0
  ownerDo.alarms.length=0
  const origSafetyExpire=ownerDo.world.safety.expire
  ownerDo.world.safety.expire=()=>{clock.now+=75;throw Error('safety boom')}
  try{
    await assert.rejects(()=>ownerDo.world.alarm(),/safety boom/)
  }finally{
    ownerDo.world.safety.expire=origSafetyExpire
  }
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+2000)

  // 2. P2o_PEER_TRANSIENT_DESER_THROW: fail closed on transfer, setPassword, delete, deactivate; cannot chat after recovery
  for(const [op,extra,expectedReason] of [
    ['transfer',{nextOwner:other},'place_transferred'],
    ['setPassword',{password:'secret-pw'},'password_changed'],
    ['delete',{},'place_deleted'],
    ['deactivate',{},'place_inactive'],
  ]){
    resetCluster()
    const alice2=await connectWS('place-v1:'+owner,owner,owner)
    const watcher=await connectWS('place-v1:'+owner,visitor,owner)
    let peerAtt={user:friend,place:owner,at:clock.now,tokens:35,player:{id:friend,x:100,y:100,name:'Friend'}}
    let throwPeerDeser=false
    let deniedWrite=null
    const transientPeer=openRawWS('place-v1:'+owner,friend,owner,{
      serializeAttachment:a=>{if(a?.denied)deniedWrite=structuredClone(a);peerAtt=structuredClone(a)},
      deserializeAttachment:()=>{if(throwPeerDeser)throw Error('transient peer deser');return structuredClone(peerAtt)},
    })
    throwPeerDeser=true
    await send('place-v1:'+owner,alice2,{type:'place',request:++seq,op,rev:1,...extra})
    assert.equal(deniedWrite?.denied,true,op)
    assert.equal(transientPeer.code,4004,op)
    assert.equal(transientPeer.reason,expectedReason,op)
    assert.equal(transientPeer.readyState,3,op)
    // Even after transient throw stops, denied attachment blocks chat delivery.
    throwPeerDeser=false
    transientPeer.readyState=1
    transientPeer.code=null
    await send('place-v1:'+owner,transientPeer,{type:'chat',text:'sneak-'+op})
    assert.equal(transientPeer.code,4004,op)
    assert.equal(alice2.packets.some(p=>p.type==='chat'&&p.text==='sneak-'+op),false,op)
    assert.equal(watcher.packets.some(p=>p.type==='chat'&&p.text==='sneak-'+op),false,op)
  }

  // 3. Strict isJsonResponse across /transfer/commit, /place/import/rollback, /transfer/rollback, /place/import/finalize_rollback
  const badContentTypes=[
    'text/plain; charset=application/json',
    'text/html; profile="application/json"',
    'application/jsonp',
    'x-application/json',
    'application/json-patch+json',
  ]
  const goodContentTypes=['application/json','application/json; charset=utf-8']
  for(const ct of badContentTypes){
    resetCluster()
    const a=await connectWS('place-v1:'+owner,owner,owner)
    hooks.commitHook=async()=>new Response(JSON.stringify({status:'committed',from:owner,to:other}),{status:200,headers:{'content-type':ct}})
    assert.equal((await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})).pendingCommit,true,'commit bad '+ct)
    assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,1,'commit row bad '+ct)

    resetCluster()
    const a2=await connectWS('place-v1:'+owner,owner,owner)
    hooks.importHook=async(k,req)=>{await getDO(k).world.fetch(req);throw Error('import lost')}
    hooks.importRollbackHook=async()=>new Response(JSON.stringify({status:'rolled_back',owner:other}),{status:200,headers:{'content-type':ct}})
    assert.equal((await send('place-v1:'+owner,a2,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})).error,'Transfer rollback blocked: target room changed.','import/rollback bad '+ct)

    resetCluster()
    const a3=await connectWS('place-v1:'+owner,owner,owner)
    hooks.importHook=async(k,req)=>{await getDO(k).world.fetch(req);throw Error('import lost')}
    hooks.hubRollbackHook=async()=>new Response(JSON.stringify({status:'rolled_back',from:owner,to:other}),{status:200,headers:{'content-type':ct}})
    assert.equal((await send('place-v1:'+owner,a3,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})).error,'Transfer rollback incomplete: reconciliation needed.','transfer/rollback bad '+ct)

    resetCluster()
    const a4=await connectWS('place-v1:'+owner,owner,owner)
    hooks.importHook=async(k,req)=>{await getDO(k).world.fetch(req);throw Error('import lost')}
    hooks.finalizeHook=async()=>new Response(JSON.stringify({status:'finalized',owner:other}),{status:200,headers:{'content-type':ct}})
    assert.equal((await send('place-v1:'+owner,a4,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})).error,'Transfer rollback incomplete: reconciliation needed.','finalize_rollback bad '+ct)
  }
  for(const ct of goodContentTypes){
    resetCluster()
    const a=await connectWS('place-v1:'+owner,owner,owner)
    hooks.commitHook=async()=>new Response(JSON.stringify({status:'committed',from:owner,to:other}),{status:200,headers:{'content-type':ct}})
    const rc=await send('place-v1:'+owner,a,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
    assert.equal(rc.transferredTo,other,'commit good '+ct)
    assert.equal(rc.pendingCommit,undefined,'commit good no pending '+ct)

    resetCluster()
    const a2=await connectWS('place-v1:'+owner,owner,owner)
    hooks.importHook=async(k,req)=>{await getDO(k).world.fetch(req);throw Error('import lost')}
    hooks.importRollbackHook=async(k,req)=>{
      const res=await getDO(k).world.fetch(req)
      return new Response(await res.text(),{status:res.status,headers:{'content-type':ct}})
    }
    hooks.hubRollbackHook=async req=>{
      const res=await dir.world.fetch(req)
      return new Response(await res.text(),{status:res.status,headers:{'content-type':ct}})
    }
    hooks.finalizeHook=async(k,req)=>{
      const res=await getDO(k).world.fetch(req)
      return new Response(await res.text(),{status:res.status,headers:{'content-type':ct}})
    }
    assert.equal((await send('place-v1:'+owner,a2,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})).error,'Transfer failed while migrating room.','rollbacks good '+ct)
    assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0,'dest cleared good '+ct)
    assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0,'guard finalized good '+ct)
    assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'active','owner active good '+ct)
  }

  // 4. Throwing liveAfter ws.deserializeAttachment() triggers rollbackTransfer() cleanly
  resetCluster()
  let alice4Data={user:owner,place:owner,at:clock.now,tokens:35}
  let throwLiveAfter=false
  const alice4=await connectWS('place-v1:'+owner,owner,owner,{},{
    serializeAttachment:att=>{alice4Data=structuredClone(att)},
    deserializeAttachment:()=>{if(throwLiveAfter)throw Error('liveAfter boom');return structuredClone(alice4Data)},
  })
  hooks.importHook=async(k,req)=>{
    const res=await getDO(k).world.fetch(req)
    throwLiveAfter=true
    return res
  }
  await send('place-v1:'+owner,alice4,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'active')
  assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)

  // 5. _administerSerial postReg enforces expired(postReg, Date.now())
  resetCluster()
  assert.equal((await hubReq('/registered',other,other)).status,204)
  let regChecks=0
  hooks.checkOnlyHook=async req=>{
    regChecks++
    if(regChecks===2)clock.now+=15*60*1000+1
    return dir.world.fetch(req)
  }
  const bobExp=await connectWS('place-v1:'+other,other,other)
  assert.equal(bobExp.packets[0].type,'welcome')
  await send('place-v1:'+other,bobExp,{type:'place',request:++seq,op:'configure',rev:0,name:'TooLate',public:true,allow:[],block:[]})
  assert.equal(bobExp.code,4003)
  assert.equal(bobExp.reason,'Renew session')
  assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)

  // 6. null/throwing peer attachments in hi dup-close loop, people(), and collectPeers()
  resetCluster()
  openRawWS('place-v1:'+owner,visitor,owner,{deserializeAttachment:()=>null})
  openRawWS('place-v1:'+owner,visitor,owner,{deserializeAttachment:()=>{throw Error('peer deser boom')}})
  const oldDup=await connectWS('place-v1:'+owner,friend,owner)
  const throwCloseDup=await connectWS('place-v1:'+owner,friend,owner,{},{
    close:()=>{throw Error('dup close boom')},
  })
  const newFriend=await connectWS('place-v1:'+owner,friend,owner)
  assert.equal(newFriend.packets[0].type,'welcome')
  assert.equal(oldDup.code,4001)
  assert.equal(oldDup.reason,'Another window joined')
  assert.equal(oldDup.readyState,3)
  assert.equal(throwCloseDup.readyState,1)
  assert.deepEqual(ownerDo.world.people(newFriend).map(p=>p.id),[friend])
  const alice6=await connectWS('place-v1:'+owner,owner,owner)
  const cfg6=await send('place-v1:'+owner,alice6,{type:'place',request:++seq,op:'configure',rev:1,name:'Friends',public:true,allow:[],block:[],groupId:'friends'})
  assert.equal(cfg6.place.groupId,'friends')
})

test('R11 transfer rollback on flushPoses/loadPlace throw and alarm try/finally SQL error handling (oracle: invariant + contract)',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite)return t.skip('Requires built-in SQLite')
  const {spawn}=await import('./floor.mjs')
  const extraActor=roomActor('u-'+'5'.repeat(64))

  const dos=new Map()
  const hooks={commitHook:null,importHook:null}
  const clock={now:1800002000000}
  t.mock.method(Date,'now',()=>clock.now)
  const env={SUPER_WORLD:{
    idFromName:key=>key,
    get:key=>({async fetch(req){
      const url=new URL(req.url)
      if(key==='places-v1'&&url.pathname==='/transfer/commit'&&hooks.commitHook){
        const override=await hooks.commitHook(req)
        if(override)return override
      }
      if(key.startsWith('place-v1:')&&url.pathname==='/place/import'&&hooks.importHook){
        const override=await hooks.importHook(key,req)
        if(override)return override
      }
      return getDO(key).world.fetch(req)
    }}),
  }}
  function getDO(key){
    if(dos.has(key))return dos.get(key)
    const db=new sqlite.DatabaseSync(':memory:')
    t.after(()=>db.close())
    const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
    const sockets=[]
    const alarms=[]
    let sp=0
    const storage={sql,setAlarm:async ts=>{alarms.push(ts)},getAlarm:async()=>alarms.at(-1)??null,transactionSync(fn){
      const tag='sp_'+(++sp)
      db.exec('SAVEPOINT '+tag)
      try{const r=fn();db.exec('RELEASE '+tag);return r}
      catch(e){db.exec('ROLLBACK TO '+tag+'; RELEASE '+tag);throw e}
    }}
    const ctx={storage,getWebSockets:()=>sockets.filter(s=>s.readyState===1)}
    const world=new SuperWorld(ctx,env)
    const entry={world,sql,db,sockets,alarms,storage,baseExec:sql.exec}
    dos.set(key,entry)
    return entry
  }
  function openRawWS(doKey,user,place=null,overrides={}){
    const d=getDO(doKey)
    let data={user,at:clock.now,tokens:35,...(place?{place}:{})}
    const ws={readyState:1,packets:[],code:null,reason:null,
      close(code,reason){ws.code=code;ws.reason=reason;ws.readyState=3},
      send:raw=>ws.packets.push(JSON.parse(raw)),
      serializeAttachment:a=>{data=structuredClone(a)},
      deserializeAttachment:()=>structuredClone(data),
      ...overrides}
    d.sockets.push(ws)
    return ws
  }
  let seq=0
  async function connectWS(doKey,user,place=null,extra={}){
    const ws=openRawWS(doKey,user,place)
    clock.now+=50
    await getDO(doKey).world.webSocketMessage(ws,JSON.stringify({
      type:'hi',key:'c'.repeat(36),name:'User',expected:user,...(place?{place}:{}),...extra,
    }))
    return ws
  }
  const send=async(doKey,ws,m,dt=1000)=>{clock.now+=dt;await getDO(doKey).world.webSocketMessage(ws,JSON.stringify(m));return ws.packets.at(-1)}
  const hubReq=(path,place,actor,extra={})=>getDO('places-v1').world.fetch(new Request('https://super.internal'+path,{
    method:'POST',headers:{'X-Super-Place':place,'X-Super-Actor':actor,...extra},
  }))

  const dir=getDO('places-v1')
  const ownerDo=getDO('place-v1:'+owner)
  const destDo=getDO('place-v1:'+other)
  assert.equal((await hubReq('/registered',owner,owner)).status,204)
  const seedWs=await connectWS('place-v1:'+owner,owner,owner)
  await send('place-v1:'+owner,seedWs,{type:'place',request:++seq,op:'configure',rev:0,name:'Vault',public:true,allow:[],block:[]})
  const baseOwnerPolicy=ownerDo.sql.exec('SELECT policy FROM place_settings WHERE id=1')[0].policy
  const clearWorldTimers=entry=>{
    if(entry.world.commits){clearTimeout(entry.world.commits.timer);entry.world.commits=null}
    if(entry.world.frame){clearTimeout(entry.world.frame.timer);entry.world.frame=null}
    entry.world.recentMovers?.clear()
  }
  t.after(()=>{clearWorldTimers(ownerDo);clearWorldTimers(destDo)})
  const resetCluster=()=>{
    hooks.commitHook=null
    hooks.importHook=null
    ownerDo.sql.exec=ownerDo.baseExec
    clearWorldTimers(ownerDo)
    clearWorldTimers(destDo)
    ownerDo.sockets.length=0
    ownerDo.alarms.length=0
    destDo.sockets.length=0
    destDo.alarms.length=0
    dir.sql.exec('DELETE FROM places WHERE owner!=?',owner)
    dir.sql.exec("UPDATE places SET status='active',transferred_to=NULL,transfer_token=NULL,committed_transfer_token=NULL,rev=0 WHERE owner=?",owner)
    ownerDo.sql.exec('INSERT OR REPLACE INTO place_settings VALUES(1,?)',baseOwnerPolicy)
    ownerDo.sql.exec('DROP TABLE IF EXISTS pending_transfer_commit')
    destDo.sql.exec('CREATE TABLE IF NOT EXISTS place_settings(id INTEGER PRIMARY KEY CHECK(id=1), policy TEXT NOT NULL)')
    destDo.sql.exec('DELETE FROM place_settings')
    destDo.sql.exec('CREATE TABLE IF NOT EXISTS place_rollback_guard(id INTEGER PRIMARY KEY CHECK(id=1), token TEXT NOT NULL, at INTEGER NOT NULL)')
    destDo.sql.exec('DELETE FROM place_rollback_guard')
    destDo.sql.exec('DELETE FROM events')
    destDo.sql.exec('DELETE FROM anchors')
  }
  const assertCleanRollback=()=>{
    assert.equal(dir.sql.exec('SELECT status FROM places WHERE owner=?',owner)[0].status,'active')
    assert.equal(dir.sql.exec('SELECT transfer_token FROM places WHERE owner=?',owner)[0].transfer_token,null)
    assert.equal(dir.sql.exec('SELECT count(*) n FROM places WHERE owner=?',other)[0].n,0)
    assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_settings')[0].n,0)
    assert.equal(destDo.sql.exec('SELECT count(*) n FROM place_rollback_guard')[0].n,0)
    assert.equal(ownerDo.sql.exec("SELECT count(*) n FROM sqlite_master WHERE type='table' AND name='pending_transfer_commit'")[0].n,0)
  }

  // 1. P2u_REAL_POSE_COMMIT_FAIL: buffered 4th-mover commitPoses() throws after dirTransferred = true
  resetCluster()
  const s1=await connectWS('place-v1:'+owner,friend,owner,{batch:1,commit:1})
  const s2=await connectWS('place-v1:'+owner,visitor,owner,{batch:1,commit:1})
  const s3=await connectWS('place-v1:'+owner,extraActor,owner,{batch:1,commit:1})
  const alice1=await connectWS('place-v1:'+owner,owner,owner,{batch:1,commit:1})
  let failCommit=false
  ownerDo.sql.exec=(q,...args)=>{
    if(failCommit&&q.startsWith('INSERT INTO events(at,actor,kind,payload) VALUES ('))throw Error('SQLITE_BUSY: commitPoses')
    return ownerDo.baseExec(q,...args)
  }
  hooks.importHook=async(k,req)=>{
    const res=await getDO(k).world.fetch(req)
    for(const ws of [s1,s2,s3,alice1]){
      clock.now+=10
      await ownerDo.world.webSocketMessage(ws,JSON.stringify({
        type:'pose',points:[{x:spawn.x+2,y:spawn.y,n:1,ms:100}],
      }))
    }
    assert.ok(ownerDo.world.commits?.moves.has(alice1),'expected 4th mover pose buffered in commits.moves')
    failCommit=true
    return res
  }
  await assert.rejects(
    ()=>send('place-v1:'+owner,alice1,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other}),
    /SQLITE_BUSY: commitPoses/
  )
  ownerDo.sql.exec=ownerDo.baseExec
  assert.equal(ownerDo.world.commits,null)
  assertCleanRollback()
  // Alice & Bob are not locked out after rollback recovery.
  hooks.importHook=null
  const alice1b=await connectWS('place-v1:'+owner,owner,owner)
  const retry1=await send('place-v1:'+owner,alice1b,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(retry1.transferredTo,other)

  // 2. loadPlace() throws right after dirTransferred = true -> rollbackTransfer() runs cleanly
  resetCluster()
  const alice2=await connectWS('place-v1:'+owner,owner,owner)
  let failLoadPlace=false
  ownerDo.sql.exec=(q,...args)=>{
    if(failLoadPlace&&q==='SELECT policy FROM place_settings WHERE id=1')throw Error('SQLITE_BUSY: loadPlace')
    return ownerDo.baseExec(q,...args)
  }
  hooks.importHook=async(k,req)=>{
    const res=await getDO(k).world.fetch(req)
    failLoadPlace=true
    return res
  }
  await assert.rejects(
    ()=>send('place-v1:'+owner,alice2,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other}),
    /SQLITE_BUSY: loadPlace/
  )
  ownerDo.sql.exec=ownerDo.baseExec
  assertCleanRollback()
  hooks.importHook=null
  const retry2=await send('place-v1:'+owner,alice2,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})
  assert.equal(retry2.transferredTo,other)

  // 3a. P2s_ALARM: flushPoses() throws on queued commitPoses() -> _flushPendingTransferCommit() still runs
  resetCluster()
  const alice3a=await connectWS('place-v1:'+owner,owner,owner)
  hooks.commitHook=async()=>new Response('down',{status:500})
  assert.equal((await send('place-v1:'+owner,alice3a,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})).pendingCommit,true)
  ownerDo.sockets.length=0
  ownerDo.alarms.length=0
  const openMover=(actor,name)=>{
    const ws=openRawWS('place-v1:'+owner,actor,owner)
    ws.serializeAttachment({user:actor,place:owner,at:clock.now,opened:clock.now,tokens:35,commit:1,batch:1,n:0,time:clock.now,player:{id:actor,x:spawn.x,y:spawn.y,name}})
    return ws
  }
  const m1=openMover(friend,'M1')
  const m2=openMover(visitor,'M2')
  const m3=openMover(extraActor,'M3')
  const m4=openMover(owner,'M4')
  for(const ws of [m1,m2,m3,m4]){
    clock.now+=10
    await ownerDo.world.webSocketMessage(ws,JSON.stringify({
      type:'pose',points:[{x:spawn.x+2,y:spawn.y,n:1,ms:100}],
    }))
  }
  assert.ok(ownerDo.world.commits?.moves.has(m4))
  let commitCalls=0
  hooks.commitHook=async()=>{commitCalls++;return new Response('down',{status:500})}
  ownerDo.sql.exec=(q,...args)=>{
    if(q.startsWith('INSERT INTO events(at,actor,kind,payload) VALUES ('))throw Error('SQLITE_BUSY: alarm commitPoses')
    return ownerDo.baseExec(q,...args)
  }
  await assert.rejects(()=>ownerDo.world.alarm(),/SQLITE_BUSY: alarm commitPoses/)
  ownerDo.sql.exec=ownerDo.baseExec
  assert.equal(commitCalls,2)
  assert.equal(m4.code,1011)
  assert.equal(ownerDo.world.commits,null)
  assert.equal(ownerDo.sql.exec('SELECT attempts FROM pending_transfer_commit')[0].attempts,2)
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+2000)

  // Also when hub commit recovers (200), flushPoses() throw still lets _flushPendingTransferCommit() clear the pending row.
  commitCalls=0
  hooks.commitHook=null
  ownerDo.alarms.length=0
  const m4b=openMover(owner,'M4b')
  for(const ws of [m1,m2,m3,m4b]){
    clock.now+=10
    await ownerDo.world.webSocketMessage(ws,JSON.stringify({
      type:'pose',points:[{x:spawn.x+2,y:spawn.y,n:2,ms:100}],
    }))
  }
  assert.ok(ownerDo.world.commits?.moves.has(m4b))
  ownerDo.sql.exec=(q,...args)=>{
    if(q.startsWith('INSERT INTO events(at,actor,kind,payload) VALUES ('))throw Error('SQLITE_BUSY: alarm commitPoses 2')
    return ownerDo.baseExec(q,...args)
  }
  await assert.rejects(()=>ownerDo.world.alarm(),/SQLITE_BUSY: alarm commitPoses 2/)
  ownerDo.sql.exec=ownerDo.baseExec
  assert.equal(m1.code,1011)
  assert.equal(m2.code,1011)
  assert.equal(m3.code,1011)
  assert.equal(m4b.code,1011)
  assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,0)
  assert.equal(ownerDo.alarms.length,0)

  // 3b. P2s_ALARM: _flushPendingTransferCommit() SELECT throws -> propagates & finally schedules retry alarm once
  resetCluster()
  const alice3b=await connectWS('place-v1:'+owner,owner,owner)
  hooks.commitHook=async()=>new Response('down',{status:500})
  assert.equal((await send('place-v1:'+owner,alice3b,{type:'place',request:++seq,op:'transfer',rev:1,nextOwner:other})).pendingCommit,true)
  ownerDo.sockets.length=0
  ownerDo.alarms.length=0
  const pendingSelectSql='SELECT from_owner, to_owner, token, at, attempts FROM pending_transfer_commit WHERE id=1'
  let selectCalls=0
  ownerDo.sql.exec=(q,...args)=>{
    if(q===pendingSelectSql){
      selectCalls++
      if(selectCalls===1)throw Error('SQLITE_BUSY: pending SELECT')
    }
    return ownerDo.baseExec(q,...args)
  }
  await assert.rejects(()=>ownerDo.world.alarm(),/SQLITE_BUSY: pending SELECT/)
  ownerDo.sql.exec=ownerDo.baseExec
  assert.equal(selectCalls,2)
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+1000)

  // When both body SELECT and finally SELECT throw, body error wins and fallback now+1000 alarm is scheduled once.
  ownerDo.alarms.length=0
  selectCalls=0
  ownerDo.sql.exec=(q,...args)=>{
    if(q===pendingSelectSql){
      selectCalls++
      throw Error('SQLITE_BUSY: pending SELECT '+selectCalls)
    }
    return ownerDo.baseExec(q,...args)
  }
  await assert.rejects(()=>ownerDo.world.alarm(),/SQLITE_BUSY: pending SELECT 1/)
  ownerDo.sql.exec=ownerDo.baseExec
  assert.equal(selectCalls,2)
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+1000)

  // 3c. P2s_ALARM: _flushPendingTransferCommit() UPDATE throws -> propagates & finally schedules retry alarm once
  ownerDo.alarms.length=0
  ownerDo.sql.exec=(q,...args)=>{
    if(q.startsWith('UPDATE pending_transfer_commit SET attempts=attempts+1'))throw Error('SQLITE_BUSY: pending UPDATE')
    return ownerDo.baseExec(q,...args)
  }
  await assert.rejects(()=>ownerDo.world.alarm(),/SQLITE_BUSY: pending UPDATE/)
  ownerDo.sql.exec=ownerDo.baseExec
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+1000)

  // 3d. P2s_ALARM: finally _pendingTransferCommit() throws while body is healthy -> fallback now+1000 alarm AND rejects
  ownerDo.alarms.length=0
  hooks.commitHook=null
  selectCalls=0
  ownerDo.sql.exec=(q,...args)=>{
    if(q===pendingSelectSql){
      selectCalls++
      if(selectCalls===2)throw Error('SQLITE_BUSY: finally SELECT')
    }
    return ownerDo.baseExec(q,...args)
  }
  await assert.rejects(()=>ownerDo.world.alarm(),/SQLITE_BUSY: finally SELECT/)
  ownerDo.sql.exec=ownerDo.baseExec
  assert.equal(selectCalls,2)
  assert.equal(ownerDo.sql.exec('SELECT count(*) n FROM pending_transfer_commit')[0].n,0)
  assert.equal(ownerDo.alarms.length,1)
  assert.equal(ownerDo.alarms[0],clock.now+1000)

  // 3e. Healthy empty alarm schedules 0 stray alarms.
  ownerDo.alarms.length=0
  await ownerDo.world.alarm()
  assert.equal(ownerDo.alarms.length,0)
})

test('#27688 policy oracle • admission and continued access require identical authoritative evidence',async()=>{
  const {evaluateAccess,permits}=await import('./places-server.mjs')
  const place={owner,public:true,allow:[],block:[],hash:null,minCoins:5,
    requiredAchievements:['reception_greeter'],requiredTitles:['Patron']}
  const full={coinBalance:()=>5,hasAchievement:()=>true,hasTitle:()=>true}
  for(const [context,allowed] of [
    [full,true],[{},false],[{...full,roleDenied:true},false],
    ...Object.keys(full).map(key=>[{...full,[key]:undefined},false]),
    ...[4,5.5,'5',Infinity,NaN].map(balance=>[{...full,coinBalance:()=>balance},false])
  ]){
    assert.equal(evaluateAccess(place,friend,{},context).allowed,allowed)
    assert.equal(permits(place,friend,0,context),allowed)
  }
  assert.equal(permits(place,owner,0,{}),true)
})

test('#27792 pagination oracle • 640 and 6,400 friends and petnames page by key with bounded reads, and paged export imports back',async t=>{
  const {openFriends,PETNAME_PAGE}=await import('./places-server.mjs')
  for(const count of [640,6400]){
    const storage=await dbFor(t)
    if(!storage)return
    const f=openFriends(storage.sql)
    const peers=Array.from({length:count},(_,i)=>'u-'+((i+1)*2654435761%4294967296).toString(16).padStart(8,'0')+'f'.repeat(24))
    storage.transactionSync(()=>{
      for(const [i,peer] of peers.entries()){
        f.request(owner,peer,1000+i)
        f.accept(peer,owner,1000+i)
        f.setPetname(owner,peer,'Friend '+i,1000+i)
      }
    })
    const sorted=[...peers].sort()
    // Each page is one primary-key range read, never a scan or a temporary sort.
    for(const query of ['SELECT peer,state,updated_at FROM friend_edges WHERE owner=? AND peer>? ORDER BY peer LIMIT ?',
      'SELECT peer,pet,updated_at FROM friend_petnames WHERE owner=? AND peer>? ORDER BY peer LIMIT ?',
      'SELECT peer,pet FROM friend_petnames WHERE owner=? AND peer>? ORDER BY peer LIMIT ?']){
      const plan=storage.sql.exec('EXPLAIN QUERY PLAN '+query,owner,'',101).map(r=>r.detail).join(' | ')
      assert.match(plan,/SEARCH .*USING (INDEX|PRIMARY KEY)/,plan)
      assert.doesNotMatch(plan,/TEMP B-TREE|SCAN /,plan)
    }
    const walk=(read,limit)=>{
      const seen=[],times=[]
      let cursor='',pages=0
      do{
        const start=performance.now()
        const page=read({cursor,limit})
        times.push(performance.now()-start)
        assert.ok(page.items.length<=limit)
        seen.push(...page.items.map(i=>i.peer))
        cursor=page.nextCursor
        pages++
      }while(cursor)
      times.sort((a,b)=>a-b)
      return {seen,pages,p95:times[Math.ceil(times.length*.95)-1]}
    }
    const friends=walk(o=>f.list(owner,o),100)
    assert.deepEqual(friends.seen,sorted)
    assert.equal(friends.pages,Math.ceil(count/100))
    const pets=walk(o=>f.listPetnames(owner,o),100)
    assert.deepEqual(pets.seen,sorted)
    console.log(`#27792 N=${count} list p95=${friends.p95.toFixed(3)}ms petnames p95=${pets.p95.toFixed(3)}ms over ${friends.pages} pages`)
    // A paged export never exceeds the import limit, and every page imports back as it is.
    const target=await dbFor(t)
    const g=openFriends(target.sql)
    let cursor='',pages=0,total=0
    do{
      const page=f.exportPetnamesJsonl(owner,{cursor,limit:10000})
      assert.ok(page.count<=PETNAME_PAGE)
      assert.equal(page.jsonl.split('\n').filter(Boolean).length,page.count)
      assert.deepEqual(target.transactionSync(()=>g.importPetnamesJsonl(owner,page.jsonl,5)),{imported:page.count})
      total+=page.count
      cursor=page.nextCursor
      pages++
    }while(cursor)
    assert.equal(total,count)
    assert.equal(pages,Math.ceil(count/PETNAME_PAGE))
    assert.deepEqual(walk(o=>g.listPetnames(owner,o),100).seen,sorted)
    assert.equal(g.listPetnames(owner,{cursor:sorted[9],limit:1}).items[0].pet,'Friend '+peers.indexOf(sorted[10]))
  }
})

test('#27793 capacity oracle • 20,000 owners allocate in constant time, counts match the table through every lifecycle step, prefix shards stay even',async t=>{
  const {prefixShard}=await import('./places-server.mjs')
  const storage=await dbFor(t)
  if(!storage)return
  const owners=Array.from({length:20000},(_,i)=>'u-'+createHash('sha256').update('owner:'+i).digest('hex').slice(0,32))
  const call=(path,actor,place=actor,extra={},opts={})=>directory(storage.sql,new Request('https://super.internal'+path,{
    method:'POST',headers:{'X-Super-Place':place,'X-Super-Actor':actor,...extra}}),{quota:1000000,...opts})
  const times=[]
  for(const o of owners){
    const start=performance.now()
    assert.equal(call('/registered',o).status,204)
    times.push(performance.now()-start)
  }
  const median=xs=>[...xs].sort((a,b)=>a-b)[Math.floor(xs.length/2)]
  const early=median(times.slice(0,2000)),late=median(times.slice(-2000))
  console.log(`#27793 allocation p50: first 2,000 ${early.toFixed(4)} ms, last 2,000 ${late.toFixed(4)} ms`)
  // Counting the directory on every allocation made the last owners several times slower than the first.
  assert.ok(late<early*3+0.05,`allocation slowed from ${early} to ${late} ms`)
  const bytes=storage.sql.exec('PRAGMA page_count')[0].page_count*storage.sql.exec('PRAGMA page_size')[0].page_size
  console.log(`#27793 directory size: ${(bytes/owners.length).toFixed(1)} bytes per owner, about ${(bytes/owners.length*1e7/2**30).toFixed(2)} GiB at 10M owners`)
  // Every lifecycle step keeps the trigger counts equal to counting the table.
  const quota=async()=>{const q=await (await call('/quota',owners[0])).json();return [q.count,q.active,q.deleted,q.transferred]}
  const counted=()=>{
    const by=Object.fromEntries(storage.sql.exec('SELECT status,count(*) AS n FROM places GROUP BY status').map(r=>[r.status,r.n]))
    const all=Object.values(by).reduce((a,b)=>a+b,0)
    return [all-(by.transferred??0),by.active??0,by.deleted??0,by.transferred??0]
  }
  assert.deepEqual(await quota(),[20000,20000,0,0])
  for(let i=0;i<300;i++){
    const o=owners[i]
    if(i%5===0)assert.equal(call('/delete',o).status,200)
    else if(i%5===1)assert.equal(call('/deactivate',o).status,200)
    else if(i%5===2){assert.equal(call('/deactivate',o).status,200);assert.equal(call('/restore',o).status,200)}
    else {
      const target='u-'+createHash('sha256').update('target:'+i).digest('hex').slice(0,32)
      const token=crypto.randomUUID()
      assert.equal(call('/transfer',o,o,{'X-Super-Target':target,'X-Super-Transfer-Token':token}).status,200)
      const step=i%5===3?'/transfer/commit':'/transfer/rollback'
      assert.equal(call(step,o,o,{'X-Super-Target':target,'X-Super-Transfer-Token':token}).status,200)
    }
    if(i%50===0)assert.deepEqual(await quota(),counted())
  }
  assert.deepEqual(await quota(),counted())
  assert.deepEqual(await quota(),[20000,19880,60,60])
  // The quota still refuses the next owner once it is reached.
  assert.equal(call('/registered','u-'+'a'.repeat(32),undefined,{},{quota:20000}).status,507)
  // A store written before the counts existed is counted once when they are added.
  const legacy=await dbFor(t)
  legacy.sql.exec("CREATE TABLE places(owner TEXT PRIMARY KEY, status TEXT NOT NULL DEFAULT 'active')")
  for(const o of owners.slice(0,40))legacy.sql.exec('INSERT INTO places(owner,status) VALUES(?,?)',o,owners.indexOf(o)%4?'active':'deleted')
  const legacyQuota=await (await directory(legacy.sql,new Request('https://super.internal/quota',{method:'POST'}))).json()
  assert.deepEqual([legacyQuota.count,legacyQuota.active,legacyQuota.deleted],[40,30,10])
  // Static prefix shards: the first four hex digits spread hashed owners evenly.
  for(const buckets of [16,256,4096]){
    const load=new Array(buckets).fill(0)
    for(const o of owners)load[prefixShard(o,buckets)]++
    const mean=owners.length/buckets,max=Math.max(...load)
    console.log(`#27793 prefixShard ${buckets} buckets: max ${max} vs mean ${mean.toFixed(1)}`)
    // Within five standard deviations of a uniform spread.
    assert.ok(max<mean+5*Math.sqrt(mean),`${buckets} buckets max ${max} mean ${mean}`)
  }
})

test('Directory /sync-meta and /public oracle • lists active public non-transferring rooms and enforces owner-only updates',async t=>{
  const storage=await dbFor(t)
  if(!storage)return
  const alice='u-'+'1'.repeat(32),bob='u-'+'2'.repeat(32),carol='u-'+'3'.repeat(32)
  const call=(path,actor,place=actor,extra={},now=1000)=>directory(storage.sql,new Request('https://super.internal'+path,{
    method:'POST',headers:{'X-Super-Place':place,'X-Super-Actor':actor,...extra}}),{now})
  assert.equal(call('/registered',alice).status,204)
  assert.equal(call('/registered',bob).status,204)
  assert.equal(call('/registered',carol).status,204)
  // Non-owner cannot sync metadata.
  assert.equal(call('/sync-meta',bob,alice,{'X-Super-Public':'1','X-Super-Name':encodeURIComponent('Hijack')}).status,403)
  // Alice publishes with encoded name, Bob stays private, Carol publishes then starts transfer.
  assert.equal(call('/sync-meta',alice,alice,{'X-Super-Public':'1','X-Super-Name':encodeURIComponent('Alice Lounge')},2000).status,204)
  assert.equal(call('/sync-meta',bob,bob,{'X-Super-Public':'0','X-Super-Name':encodeURIComponent('Bob Vault')},3000).status,204)
  assert.equal(call('/sync-meta',carol,carol,{'X-Super-Public':'1','X-Super-Name':encodeURIComponent('Carol Club')},4000).status,204)
  const pub1=await (await directory(storage.sql,new Request('https://super.internal/public',{method:'POST'}))).json()
  assert.deepEqual(pub1.rooms.map(r=>r.owner),[carol,alice])
  assert.equal(pub1.rooms[0].name,'Carol Club')
  assert.equal(pub1.rooms[1].name,'Alice Lounge')
  // Transferring room is excluded from /public.
  assert.equal(call('/transfer',carol,carol,{'X-Super-Target':'u-'+'4'.repeat(32),'X-Super-Transfer-Token':crypto.randomUUID()},5000).status,200)
  const pub2=await (await directory(storage.sql,new Request('https://super.internal/public',{method:'POST'}))).json()
  assert.deepEqual(pub2.rooms.map(r=>r.owner),[alice])
  // Unpublishing removes Alice's room.
  assert.equal(call('/sync-meta',alice,alice,{'X-Super-Public':'0','X-Super-Name':encodeURIComponent('Alice Lounge')},6000).status,204)
  const pub3=await (await directory(storage.sql,new Request('https://super.internal/public',{method:'POST'}))).json()
  assert.deepEqual(pub3.rooms,[])
})
