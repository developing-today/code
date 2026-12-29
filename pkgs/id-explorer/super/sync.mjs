import {postcardLink} from './postcards.mjs'
import {safetyLink} from './safety.mjs'
import {roomLink} from './places.mjs'
// Local motion and drawing never wait for the network. Only the server advances
// shared revisions. A disputed or oversized trace stays local until confirmed.
import {replayTrip,WAREHOUSE_W,WAREHOUSE_H,WAREHOUSE_HALF_W} from './tube.mjs'

const VALID_SYNC=new Set(['live','stale','offline-authored*'])
const SCALE_CLASSES=new Set(['small','medium','large'])
const normSync=(v,fallback)=>typeof v==='string'&&VALID_SYNC.has(v)?v:fallback

function privateLink(type,online,send,errorText){
  let serial=0,pending
  function clear(result={error:errorText}){
    if(!pending)return
    const {timer,resolve}=pending
    pending=null
    clearTimeout(timer)
    resolve(result)
  }
  function receive(m){
    if(pending&&m.type===type&&m.request===pending.request)clear(m)
  }
  function request(command){
    if(!online())return Promise.resolve({error:'Reconnect to continue.'})
    if(pending)return Promise.resolve({error:'Please wait for the previous request.'})
    return new Promise(resolve=>{
      const request=++serial
      pending={request,resolve,timer:setTimeout(()=>clear(),10000)}
      try{
        if(!send({...command,type,request}))clear()
      }catch{clear()}
    })
  }
  return {request,receive,clear,pending:()=>Boolean(pending)}
}

// Bind even the first hello to the profile that owns this tab's local cache.
// The Worker derives the authoritative actor independently from its session.
async function expectedActor(scope,key) {
  const guest=scope==='guest'
  const input=guest?'guest:'+key:'super:'+scope
  const hash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(input))
  return (guest?'g-':'u-')+Array.from(new Uint8Array(hash,0,16),b=>b.toString(16).padStart(2,'0')).join('')
}

// A local route only predicts the offline view. Its origin, timing and every
// sample must still pass the current world's checks before enabling writes.
const validPoint=q=>Number.isFinite(q?.x)&&Number.isFinite(q.y)&&
  Number.isSafeInteger(q.n)&&q.n>=0&&q.n<Number.MAX_SAFE_INTEGER&&
  (q.y<220 ? q.x>=-WAREHOUSE_HALF_W&&q.x<=WAREHOUSE_W*2**31&&q.y>=-WAREHOUSE_H*2**31 :
    q.x>=-1460&&q.x<=3072&&q.y<=5336)
// Keep a bounded journal independent of the size of one WebSocket message.
// At most 24 receipts for a full journal, below the 35-token socket burst.
const journalLimit=3072, replayBatch=128

// Only an unsent point may be extended. Preserve direction changes, jumps
// and idle boundaries, and never merge into a possibly committed receipt.
function extendStep(start,tail,next){
  if(!start||tail.jump||next.jump||start.jump||tail.ms+next.ms>750)return false
  const ax=tail.x-start.x,ay=tail.y-start.y,bx=next.x-tail.x,by=next.y-tail.y
  return ax*bx+ay*by>0 && Math.abs(ax*by-ay*bx)<=.002*Math.hypot(ax,ay)*Math.hypot(bx,by)
}

// A transient identity lock may checkpoint movement for the same verified
// owner. It cannot replace cached room, peer or fixture data.
export function movementOnly(old,update){
  if(!update?.motion?.actor||old?.motion?.actor!==update.motion.actor)return null
  return {...old,anchor:update.anchor,motion:update.motion}
}
function restorePoints(anchor,points) {
  if(!validPoint(anchor)||!Array.isArray(points)||points.length>journalLimit)return null
  const clean=[]
  let prev=anchor
  for(const q of points){
    if(!validPoint(q)||q.n!==prev.n+1||!Number.isFinite(q.ms)||q.ms<0||
       Math.hypot(q.x-prev.x,q.y-prev.y)>.4*Math.min(q.ms,1000)+4)return null
    clean.push({x:q.x,y:q.y,n:q.n,ms:q.ms,...(Number.isFinite(q.jump)&&q.jump>0&&q.jump<=58?{jump:q.jump}:{})})
    prev=q
  }
  return clean
}

export function connect(api,route=null) {
  const p=api.player
  const scope=api.owner?.()??'guest'
  const cache=api.local('room.v1',{})??{}
  let state={},members=new Map()
  const existingKey=api.local('visitor.v1',null)
  const key=existingKey || crypto.randomUUID()
  let privateStops=null,request=0,reply=null
  function freight() {
    return online()&&attached===p.id&&privateStops?.actor===attached ? privateStops : null
  }
  function registerStation(point,target,done) {
    if(!freight())return false
    pose()
    if(!online())return false
    reply=done
    return send({type:'freight',actor:attached,point,target,request:++request})
  }
  api.save('visitor.v1',key)
  const watchers=new Map(),optimistic=new Map(),lastConfirmed=new Map()
  function syncConfirmedFrom(src) {
    lastConfirmed.clear()
    for(const [k,entry] of Object.entries(src??{})) {
      if(entry&&entry.syncState!=='offline-authored*') lastConfirmed.set(k,entry.value)
    }
  }
  let socket,closed=false,ready=false,riding=false,recovering=null,wait=750,retry,heartbeat
  let last=performance.now(),seen=last,previous='',dirty=false
  let anchor={x:p.x,y:p.y,n:0},confirmed=anchor,pending=[],n=0,overflow=false
  let frozen,attached,checking=null,submitted=0,inFlightPrivate=0,review=null
  let currentInterest=api.interest??null,lastSentInterest=''
  const validMotion=Boolean(cache.motion&&typeof cache.motion==='object'&&!Array.isArray(cache.motion))
  let restoring=Object.hasOwn(cache,'motion'),actor
  const identity=expectedActor(scope,key).catch(()=>null)
  function restore(){
    if(!existingKey&&scope==='guest')return
    if(cache.state&&typeof cache.state==='object')state=cache.state
    if(Array.isArray(cache.people))members=new Map(cache.people.filter(q=>typeof q?.id==='string').map(q=>[q.id,q]))
    if(validPoint(cache.anchor)){
      const {x,y,n:seq}=cache.anchor
      anchor=confirmed={x,y,n:seq}
    }
    if(restoring){
      const points=validMotion?restorePoints(cache.anchor,cache.motion.points):null
      overflow=!points||cache.motion.hold!==false
      if(!overflow)pending=points
      else if(cache.motion?.hold===true&&points?.length===0)
        review=restorePoints(cache.anchor,cache.motion.review)
    }
    const tail=review?.at(-1)??pending.at(-1)??anchor
    n=tail.n
    Object.assign(p,{x:tail.x,y:tail.y})
  }
  // Legacy snapshots contain no pending movement. New snapshots are bound
  // to the same digest as the first hello, including the random guest key.
  if(!restoring)restore()
  const positionReady=identity.then(id=>{
    if(closed)return
    actor=id
    if(restoring){
      if(id&&validMotion&&cache.motion.actor===id)restore()
      restoring=false
      if(review?.length)reset(anchor)
      open()
    }
  })
  const reduced=globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')
  // A late join uses the age reported by the authority. No local wall clock
  // synchronization is required. The authoritative source anchor stays put.
  function sanitizePeer(q) {
    if(!q||typeof q!=='object')return q
    if(q.syncState===undefined||VALID_SYNC.has(q.syncState))return q
    const {syncState:_drop,...rest}=q
    return rest
  }
  function peer(q,at) {
    const clean=sanitizePeer(q)
    if(!Array.isArray(clean?.trip)||!Number.isFinite(at))return clean
    return {...clean,trip:[seen-Math.max(0,at-clean.trip[0]),...clean.trip.slice(1)]}
  }
  function people(){
    const now=performance.now()
    return [...(frozen?.members??members).values()].filter(q=>!safety.hidden(q.id)).map(q=>q.trip?replayTrip(q,now,reduced?.matches):q)
  }
  function stills() {
    return people().map(q=>{
      const {trip,ride,...still}=q
      return {...still,moving:false,syncState:q.syncState==='offline-authored*'?'offline-authored*':'stale'}
    })
  }
  function freeze() {
    if(!frozen)frozen={state:{...state},confirmed:new Map(lastConfirmed),members:new Map(stills().map(q=>[q.id,q]))}
  }
  function thaw() {
    const old=frozen?.state??{}
    frozen=null
    for(const k of new Set([...Object.keys(old),...Object.keys(state)]))update(k)
  }
  function persist() {
    if(!dirty||!actor||closed||restoring||(api.owner?.()??'guest')!==scope||
       api.local('visitor.v1',null)!==key)return
    // Commit anchor and tail atomically. Tube finish predicts a distant
    // destination until its receipt. Never persist it as a confirmed origin.
    const hold=overflow||!!recovering||(anchor!==confirmed&&pending.length>0)
    const motion={actor,points:hold?[]:pending,hold}
    // A refused route is a local prediction only. Keep it outside the
    // upload journal so even a matching prefix cannot resume it.
    if(hold&&review?.length)motion.review=review
    dirty=api.save('room.v1',{anchor:confirmed,state,people:stills(),motion})===false
  }
  function checkpoint(){
    if(!online()&&!checking)pose()
    persist()
  }
  const flush=setInterval(persist,2500)
  function read(k,fallback) {return optimistic.get(k)??(frozen?.state??state)[k]?.value??fallback}
  function readConfirmed(k,fallback) {
    if(frozen){
      if(frozen.confirmed.has(k))return frozen.confirmed.get(k)
      const entry=frozen.state[k]
      return entry?.syncState==='offline-authored*'?fallback:entry?.value??fallback
    }
    const entry=state[k]
    if(entry?.syncState==='offline-authored*')return lastConfirmed.has(k)?lastConfirmed.get(k):fallback
    return entry?.value??fallback
  }
  function syncState(k){
    if(k===undefined)return online()?'live':frozen||!ready?'stale':'offline-authored*'
    if(optimistic.has(k))return 'offline-authored*'
    const entry=(frozen?.state??state)[k]
    // A saved authority frame describes the previous connection. Local
    // authorship survives disconnection, but liveness must be re-established.
    const status=normSync(entry?.syncState,'live')
    return status==='live'&&!online()?'stale':status
  }
  function fixtureStates(){
    const src=frozen?.state??state,out={}
    for(const k of new Set([...Object.keys(src),...optimistic.keys()]))out[k]=syncState(k)
    return out
  }
  function update(k) {
    for(const fn of watchers.get(k)??[]) fn(read(k))
    dirty=true
  }
  const persistentWatchers=new Set()
  function watch(k,fn,opts) {
    if(!watchers.has(k)) watchers.set(k,new Set())
    const list=watchers.get(k)
    list.add(fn)
    const off=()=>{list.delete(fn);persistentWatchers.delete(off)}
    if(opts?.persistent) persistentWatchers.add(off)
    else api.onClose(off)
    return off
  }
  const validating=()=>restoring||checking!==null
  const online=()=>ready&&socket?.readyState===1&&!recovering&&!validating()
  const writable=k=>online()&&!optimistic.has(k)
  function parkEdits(skipKey) {
    // An unacknowledged change is a local draft until the next authoritative
    // snapshot. It must never shadow later disconnected edits to the same key.
    if(!optimistic.size) return
    const local=frozen?.state??state
    const parked=[]
    for(const [k,value] of optimistic) {
      local[k]={rev:local[k]?.rev??0,value,syncState:'offline-authored*'}
      parked.push(k)
      dirty=true
    }
    optimistic.clear()
    for(const k of parked) {
      if(k!==skipKey) update(k)
    }
  }
  function send(packet) {
    if(socket?.readyState!==1) return false
    if(socket.bufferedAmount>65536) {socket.close();return false}
    socket.send(JSON.stringify(packet))
    return true
  }
  function subscribe(interest){
    currentInterest=interest??null
    const sig=JSON.stringify(currentInterest)
    if(!online()||sig===lastSentInterest)return false
    lastSentInterest=sig
    return send({type:'subscribe',interest:currentInterest})
  }
  const mail=postcardLink(online,send)
  const safety=safetyLink(online,send,api.say,api.clearSpeaker)
  const link=roomLink(route,scope,online,send)
  const shop=privateLink('shop',online,send,'Connection lost. Check your shop receipts before retrying.')
  const stationPages=privateLink('freight-page',online,send,'Reconnect to load older stops.')
  const friendsClient=privateLink('friends',online,send,'Connection lost. Reconnect to manage friends.')
  const chatLogClient=privateLink('chat-log',online,send,'Connection lost. Reconnect to view chat logs.')
  const placesListClient=privateLink('places-list',online,send,'Connection lost. Reconnect to load rooms.')
  const adminClient=privateLink('admin',online,send,'Connection lost. Reconnect to use admin tools.')
  let adminState={member:false,owner:false,group:'admins'}
  let admitted=!route,finishAdmission
  const admission=new Promise(resolve=>{finishAdmission=resolve;if(!route)resolve(true)})
  function denyRoom(reason=''){
    if(closed)return
    closed=true
    dirty=false
    stop()
    api.roomDenied?.(reason)
  }
  // This is the cookie-backed Launchpad identity used at room admission.
  // A device save account may remain valid after logout and is not sufficient.
  const signed=scope!=='guest'
  let leaseStart=0,profileCheck
  function revoke(){
    if(closed)return
    closed=true
    dirty=false
    stop()
    api.say('Account changed · reload Super')
    api.accountChanged?.()
  }
  async function current(ws){
    try{
      const res=await fetch('/try/player/profile',{mode:'same-origin',credentials:'same-origin',
        redirect:'error',cache:'no-store',signal:AbortSignal.timeout(5000)})
      if(!res.ok)return false
      const {id}=await res.json()
      // A failed upgrade (including a signed-out room 403) surfaces as 1006.
      // A confirmed account change still applies on a disconnected socket.
      // Only the live socket can authorize a pending private action.
      if(ws!==socket||closed)return false
      if(id===scope||(!signed&&id===null))return ws?.readyState===1
      if(id===null||(typeof id==='string'&&/^u-[a-f0-9]{64}$/.test(id)))revoke()
    }catch{ /* Failure to verify is not proof of logout. */ }
    return false
  }
  function refresh(){
    if(!signed||closed||globalThis.document?.hidden)return
    if(!profileCheck){
      const promise=current(socket)
      profileCheck=promise
      promise.finally(()=>{if(profileCheck===promise)profileCheck=null})
    }
  }
  function changed(e){
    if(e.key!=='id.launchpad.auth-changed'&&e.key!==null)return
    // A storage hint is not an identity. Stop delivery and verify independently
    // of any profile request started before this cookie change.
    ready=false
    mail.clear()
    safety.clear()
    chatLogClient.clear()
    link.clear()
    shop.clear()
    friendsClient.clear()
    stationPages.clear()
    placesListClient.clear()
    adminClient.clear()
    adminState={member:false,owner:false,group:'admins'}
    api.onAdminChange?.({...adminState})
    api.contacts?.lock?.()
    socket?.close()
    api.concealPrivate?.()
    if(!closed)void current(socket)
  }
  function guarded(action){
    if(!signed)return action
    return async command=>{
      inFlightPrivate++
      try{
        const ws=socket
        if(!online()||globalThis.document?.hidden||!await current(ws)||
          ws!==socket||!online()||globalThis.document?.hidden)
          return {error:'Could not confirm this account. Check your connection.'}
        return await action(command)
      }finally{
        inFlightPrivate--
      }
    }
  }
  const privateSafety={hidden:safety.hidden,blocked:safety.blocked,request:guarded(safety.request)}
  function write(k,value) {
    api.log?.('fixture',{key:k,value,offline:!online()})
    if(online()) {
      if(optimistic.has(k)) {api.say('Waiting for the last change');update(k);return false}
      const rev=state[k]?.rev??0
      if(!send({type:'edit',key:k,rev,value})) {
        // Failed send (e.g. bufferedAmount overflow closing the socket): preserve any
        // earlier in-flight optimistic edits as offline-authored drafts immediately
        // instead of waiting for onclose, while returning false for the failed edit.
        parkEdits()
        return false
      }
      optimistic.set(k,value)
    } else {
      parkEdits(k)
      const local=frozen?.state??state
      local[k]={rev:local[k]?.rev??0,value,syncState:'offline-authored*'}
    }
    update(k)
    return true
  }
  function chat(text) {
    if(!online()) {api.say('Offline · message not sent');return false}
    return send({type:'chat',text})
  }
  // A fresh seat object distinguishes a retry on the same cushion from a
  // delayed denial for an earlier attempt. Never put this counter in a pose
  // broadcast, movement trace or durable reservation table.
  let claimedSeat,seatRequest=0
  function claim(){
    if(!p.seat||p.emote!=='sit')return
    if(claimedSeat!==p.seat){claimedSeat=p.seat;seatRequest++}
    return seatRequest
  }
  const profile=()=>({
    name:p.name,color:p.color,avatar:typeof p.avatar==='string'?p.avatar:undefined,
    hue:p.hue,palette:p.palette,face:p.face,
    ...(p.facing==='n'||p.facing==='s'||p.facing==='e'||p.facing==='w'?{facing:p.facing}:{}),
    moving:p.moving,game:p.game?.id??p.game,
    view:p.view,emote:p.emote,seat:p.emote==='sit'?p.seat:undefined,seatRequest:claim(),
    drunk:Math.round((p.drunk||0)*10)/10,jump:Math.round(p.jump||0),
    ...(typeof p.scaleClass==='string'&&SCALE_CLASSES.has(p.scaleClass)?{scaleClass:p.scaleClass}:{}),
  })
  let draft=null,fullNotice=false
  // Feet move by whole animation frames, and a pose can be sent well after
  // the timestamp of its frame. Start the next sample at the frame that last
  // moved them, or a late frame makes an honest sprint look over the limit.
  const stepped=now=>Math.min(now,api.frameTime?.()??now)
  function pose(frameSeconds) {
    if(riding||recovering||closed||restoring) return
    const frame=Number.isFinite(frameSeconds)&&!online()
    const now=performance.now(),ms=Math.max(0,now-last,frame?Math.min(.05,frameSeconds)*1000:0)
    const tail=pending.at(-1)??anchor
    const moved=tail.x!==p.x||tail.y!==p.y
    if(moved) {
      dirty=true
      last=frame?now:stepped(now)
      const point={x:p.x,y:p.y,ms,n:n+1,...(p.jump>0?{jump:Math.round(p.jump)}:{})}
      if(frame&&tail===draft&&extendStep(pending.at(-2)??anchor,tail,point)){
        Object.assign(tail,{x:p.x,y:p.y,ms:tail.ms+ms})
      }else if(pending.length>=journalLimit){
        if(frame){
          // Stop at the recorded step instead of discarding the whole walk.
          p.x=tail.x
          p.y=tail.y
          p.moving=false
          if(!fullNotice)api.say('Offline route full · reconnect to keep walking')
          fullNotice=true
          return
        }
        overflow=true
      }else{
        pending.push(point)
        n=point.n
        draft=frame?point:null
      }
    }
    if(!online()) return
    if(overflow) return reset(anchor)
    const data=profile(),current=JSON.stringify(data)
    if(!moved&&current===previous) return
    previous=current
    send({type:'pose',...data,points:moved?[pending.at(-1)]:[]})
  }
  function transit(event) {
    api.log?.('trip',event)
    if(event.phase==='start') {pose();riding=true}
    else {
      riding=false
      if(event.phase==='finish') {
        anchor={x:p.x,y:p.y,n}
        pending=[]
      }
    }
    if(online()) send({type:'trip',...event})
  }
  function acknowledge(m) {
    anchor=confirmed={x:m.x,y:m.y,n:m.n}
    pending=pending.filter(q=>q.n>m.n)
    n=Math.max(n,m.n)
    dirty=true
  }
  function verifyPending() {
    draft=null
    fullNotice=false
    const points=pending.slice(0,replayBatch)
    const packet={type:'pose',...profile(),points,catchUp:true,more:pending.length>points.length}
    if(packet.more){delete packet.seat;delete packet.seatRequest;packet.emote=''}
    if(overflow||new TextEncoder().encode(JSON.stringify(packet)).length>24576)return reset(anchor)
    checking=points.at(-1)
    submitted=performance.now()
    send(packet)
  }
  function reset(m) {
    // Keep a single confirmation across reconnects, even if the dialog is
    // already open. Only its correction point changes with the new socket.
    if(recovering) {recovering.target=m;return}
    checking=null
    const request=recovering={target:m}
    if(!overflow&&anchor===confirmed&&pending.length)review=restorePoints(confirmed,pending)
    freeze()
    optimistic.clear()
    riding=false
    dirty=true
    persist()
    api.recover(()=>{
      if(recovering!==request||closed||!ready||socket?.readyState!==1)return false
      const target=request.target
      Object.assign(p,{x:target.x,y:target.y})
      if(target.teleported){
        delete p.seat
        p.emote=''
        api.onTeleport?.(target)
      }
      pending=[]
      n=target.n
      acknowledge(target)
      overflow=false
      review=null
      recovering=null
      thaw()
      persist()
      last=stepped(performance.now())
      previous=''
      // Push profile immediately after confirmation so the server doesn't keep
      // displaying 'Visitor' until the next movement tick (#27722).
      pose()
      return true
    })
  }
  function receive(m) {
    if(!m||typeof m!=='object')return
    seen=performance.now()
    if(m.type==='seat-denied'){
      if(m.request===seatRequest&&claimedSeat&&p.seat===claimedSeat&&p.emote==='sit'){
        api.stand?.()
        p.emote=''
        delete p.seat
        claimedSeat=undefined
        api.say(m.reason==='occupied'?'Seat taken · try the next one':'Move closer to the seat')
      }
      return
    }
    if(m.type==='freight'){
      if(m.actor!==attached||m.actor!==p.id||!privateStops)return
      if(m.data)privateStops={...m.data,actor:attached,legacy:privateStops.legacy}
      if(m.request===request){
        const done=reply
        reply=null
        done?.(m)
      }
      return
    }
    if(m.type==='postcard'){
      if(m.actor!==undefined&&m.actor!==attached)return
      return mail.receive(m)
    }
    if(m.type==='shop'){
      if(m.actor!==undefined&&m.actor!==attached)return
      return shop.receive(m)
    }
    if(m.type==='freight-page'){
      if(m.actor===attached&&m.actor===p.id&&privateStops)stationPages.receive(m)
      return
    }
    if(m.type==='friends'){
      if(m.actor!==undefined&&m.actor!==attached)return
      return friendsClient.receive(m)
    }
    if(m.type==='place'){
      if(m.actor!==undefined&&m.actor!==attached)return
      return link.receive(m)
    }
    if(m.type==='places-list')return placesListClient.receive(m)
    if(m.type==='admin')return adminClient.receive(m)
    if(m.type==='admin-status'){
      adminState={member:m.member===true,owner:m.owner===true,group:typeof m.group==='string'?m.group:'admins'}
      api.onAdminChange?.({...adminState})
      return
    }
    if(m.type==='cabinet-update'){api.onCabinetUpdate?.(m);return}
    if(m.type==='cabinet-sync'){api.onCabinetSync?.(m.placements);return}
    if(m.type==='cabinet-carry'){api.onCabinetCarry?.(m);return}
    if(m.type==='arcade-layout'){api.onArcadeLayout?.(m.slots);return}
    if(m.type==='safety'){
      if(m.actor!==undefined&&m.actor!==attached)return
      if(m.blocks)dirty=true
      return safety.receive(m)
    }
    if(m.type==='chat-log')return chatLogClient.receive(m)
    if(m.type==='chat-blocked')return api.chatBlocked?.(m.seq)
    if(m.type==='subscribed'){
      if(m.error)lastSentInterest=''
      else if(Array.isArray(m.people)&&online()){
        members=new Map(m.people.map(q=>[q.id,peer(q,m.at)]))
      }
      return
    }
    if(m.type==='denied'){
      api.say?.('Room denied · '+m.reason)
      return denyRoom(m.reason)
    }
    if(m.type==='pong') return
    if(m.type==='score-removed')return api.say('Your score is off the public board')
    if(m.type==='rally-error')return api.say('Rally input rejected · no score for this turn')
    dirty=true
    if(m.type==='welcome') {
      if((api.owner?.()??'guest')!==scope||(attached&&attached!==m.player.id)||(m.freight&&m.freight.actor!==m.player.id)) {
        revoke()
        return
      }
      if(!link.welcome(m))return denyRoom()
      // A welcome can race the next 150 ms network tick. Include that
      // last partial step before comparing our trace to the server anchor.
      if(admitted&&!ready&&!recovering)pose()
      admitted=true
      finishAdmission(true)
      attached=m.player.id
      safety.restore(m.blocks,m.at)
      reply=null
      privateStops=m.freight?.actor===attached ? {...m.freight,legacy:scope!=='guest'||!!existingKey} : null
      wait=750
      checking=null
      freeze()
      state=m.state
      syncConfirmedFrom(m.state)
      optimistic.clear()
      members=new Map(m.people.map(q=>[q.id,peer(q,m.at)]))
      p.id=m.player.id
      if(m.admin&&typeof m.admin==='object'){
        adminState={member:m.admin.member===true,owner:m.admin.owner===true,group:typeof m.admin.group==='string'?m.admin.group:'admins'}
      }else{
        adminState={member:false,owner:false,group:'admins'}
      }
      api.onAdminChange?.({...adminState})
      if(Array.isArray(m.cabinetPlacements))api.onCabinetSync?.(m.cabinetPlacements)
      if(m.arcadeLayout!==undefined)api.onArcadeLayout?.(m.arcadeLayout)
      if(Array.isArray(m.carriedCabinets))api.onCarriedSync?.(m.carriedCabinets)
      const initial={x:m.player.x,y:m.player.y,n:m.n}
      const same=anchor.n===m.n&&anchor.x===initial.x&&anchor.y===initial.y
      const committed=pending.some(q=>q.n===m.n&&q.x===initial.x&&q.y===initial.y)
      ready=true
      previous=''
      if(Object.hasOwn(m,'interest'))lastSentInterest=JSON.stringify(m.interest??null)
      else if(currentInterest!==null)lastSentInterest=JSON.stringify(currentInterest)
      if(recovering)return reset(initial)
      if(overflow||(!same&&!committed&&pending.length)) return reset(initial)
      acknowledge(initial)
      if(pending.length)return verifyPending()
      Object.assign(p,{x:initial.x,y:initial.y})
      thaw()
      persist()
      return
    }
    if(m.type==='recover') {
      if(m.teleported){
        riding=false
        checking=null
        recovering=null
        Object.assign(p,{x:m.x,y:m.y})
        delete p.seat
        p.emote=''
        pending=[]
        n=m.n
        acknowledge({x:m.x,y:m.y,n:m.n})
        overflow=false
        review=null
        thaw()
        persist()
        last=stepped(performance.now())
        previous=''
        api.onTeleport?.(m)
        return
      }
      return reset(m)
    }
    if(m.type==='ack') {
      if(recovering) {
        if(m.n>recovering.target.n)recovering.target=m
        return
      }
      if(!checking)return acknowledge(m)
      // The join itself emits an ack for the OLD anchor. It cannot grant
      // admission. Wait for the final submitted sequence and exact endpoint.
      if(m.n<checking.n)return
      if(m.n!==checking.n||m.x!==checking.x||m.y!==checking.y)return reset(m)
      acknowledge(m)
      if(pending.length)return verifyPending()
      checking=null
      if(overflow)return reset(m)
      thaw()
      persist()
      return
    }
    const derivePeer=(q,at,prev)=>{
      const next=peer(q,at)
      if(!next||typeof next!=='object')return next
      if(next.emote==='sit'&&next.seat?.facing)return {...next,facing:next.seat.facing}
      if(next.facing)return next
      if(prev&&Number.isFinite(prev.x)&&Number.isFinite(prev.y)&&Number.isFinite(next.x)&&Number.isFinite(next.y)){
        const dx=next.x-prev.x,dy=next.y-prev.y
        if(Math.hypot(dx,dy)>0.5){
          const facing=Math.abs(dy)>=Math.abs(dx)?(dy<0?'n':'s'):(dx<0?'w':'e')
          return {...next,facing}
        }
      }
      return prev?.facing?{...next,facing:prev.facing}:next
    }
    if(m.type==='pose'&&m.player&&typeof m.player==='object'&&typeof m.player.id==='string') members.set(m.player.id,derivePeer(m.player,m.at,members.get(m.player.id)))
    // A shared frame can contain our own movement. Authority acknowledgments
    // alone advance the local anchor. Apply repeated peer updates in order.
    if(m.type==='poses'&&Array.isArray(m.players))for(const q of m.players)if(q&&typeof q==='object'&&typeof q.id==='string'&&q.id!==attached)members.set(q.id,derivePeer(q,m.at,members.get(q.id)))
    if(m.type==='leave') members.delete(m.id)
    if(m.type==='chat'&&online()&&m.player&&typeof m.player==='object'&&typeof m.player.id==='string'&&m.player.id.length>0&&!safety.hidden(m.player.id)) api.message(m.player,m.text,m.seq,m.proof,m.channel)
    if(m.type==='edit') {
      optimistic.delete(m.key)
      state[m.key]={rev:m.rev,value:m.value,...(VALID_SYNC.has(m.syncState)?{syncState:m.syncState}:{})}
      if(VALID_SYNC.has(m.syncState)&&m.syncState==='offline-authored*') lastConfirmed.delete(m.key)
      else lastConfirmed.set(m.key,m.value)
      if(recovering||checking) return
      if(m.error) api.say(m.error)
      update(m.key)
    }
  }
  function disconnected() {
    link.clear()
    safety.clear()
    chatLogClient.clear()
    shop.clear()
    friendsClient.clear()
    stationPages.clear()
    placesListClient.clear()
    adminClient.clear()
    privateStops=reply=null
    mail.clear()
    ready=false
    checking=null
    lastSentInterest=''
    members=new Map(stills().map(q=>[q.id,q]))
    parkEdits()
    persist()
    clearInterval(heartbeat)
    clearTimeout(retry)
    if(closed||!navigator.onLine) return
    retry=setTimeout(open,wait+Math.random()*350)
    wait=Math.min(wait*2,30000)
  }
  function open() {
    if(closed||restoring||!navigator.onLine||socket?.readyState<2) return
    safety.clear()
    // A replacement may open before the previous close callback. Wait for
    // its own verified welcome before allowing writes or a correction.
    ready=false
    checking=null
    lastSentInterest=''
    clearTimeout(retry)
    const url=new URL('/api/super/world',location.href)
    link.endpoint(url)
    url.protocol=url.protocol==='https:'?'wss:':'ws:'
    let ws
    try { ws=socket=new WebSocket(url) } catch {disconnected();return}
    seen=performance.now()
    ws.onopen=async()=>{
      if(ws!==socket||closed)return
      const expected=attached??await identity
      if(!expected){
        if(ws===socket&&!closed){
          closed=true
          api.say('Cannot verify profile · reload Super')
          ws.close()
        }
        return
      }
      if(ws!==socket||closed||ws.readyState!==1)return
      // Fail closed locally before transmitting profile/hi if the active owner changed (#27721).
      if((api.owner?.()??'guest')!==scope){revoke();return}
      attached=expected
      const details=recovering?{}:profile()
      // A pending offline walk can end at a seat far from the last admitted
      // position. Claim it with the verified pose, never at the old anchor.
      if(details.emote==='sit'&&pending.length){
        details.emote=''
        delete details.seat
        delete details.seatRequest
        claimedSeat=undefined
      }
      send({type:'hi',batch:1,registry:1,syncState:1,key,expected,...(currentInterest?{interest:currentInterest}:{}),...link.hello(),...details})
    }
    leaseStart=performance.now()
    ws.onmessage=e=>{
      if(ws!==socket||closed||ws.readyState!==1)return
      let data
      try{data=JSON.parse(e.data)}catch{return}
      receive(data)
    }
    ws.onclose=e=>{
      if(ws!==socket) return
      if(e.code===4004||(route&&e.code===4001)||(!admitted&&e.code!==4002))return denyRoom(e.reason)
      if(e.code===4001) {closed=true;api.say('Active in another window')}
      if(e.code===4002)return revoke()
      disconnected()
      if(route&&e.code===1006)refresh()
      if(e.code===4003)open()
    }
    clearInterval(heartbeat)
    heartbeat=setInterval(()=>{
      // Unrelated chat or pongs cannot keep an unacknowledged trace stuck.
      if(performance.now()-seen>45000||(checking&&performance.now()-submitted>15000)) {ready=false;ws.close()}
      else if(ready){
        // Renew before the 15-minute server cutoff at an idle boundary.
        if(signed&&performance.now()-leaseStart>=12*60000&&online()&&
          !riding&&!p.moving&&!p.game&&!pending.length&&!optimistic.size&&
          !inFlightPrivate&&!shop.pending()&&!friendsClient.pending()&&!stationPages.pending()&&
          !globalThis.document?.querySelector?.('dialog[open]')){
          ready=false
          ws.close(4003,'Renew session')
          return
        }
        refresh()
        send({type:'ping'})
      }
    },15000)
  }
  function offline(){ready=false;checking=null;socket?.close()}
  function stop() {
    finishAdmission(false)
    link.clear()
    shop.clear()
    friendsClient.clear()
    stationPages.clear()
    placesListClient.clear()
    adminClient.clear()
    for(const off of [...persistentWatchers]) off()
    checkpoint()
    safety.clear()
    privateStops=reply=null
    mail.clear()
    closed=true
    offline()
    clearTimeout(retry)
    clearInterval(heartbeat)
    clearInterval(flush)
    window.removeEventListener('online',open)
    window.removeEventListener('offline',offline)
    window.removeEventListener('storage',changed)
    window.removeEventListener('focus',refresh)
    window.removeEventListener('pageshow',refresh)
    globalThis.document?.removeEventListener?.('visibilitychange',refresh)
    window.removeEventListener('pagehide',checkpoint)
    window.removeEventListener('visibilitychange',checkpoint)
    globalThis.document?.removeEventListener?.('visibilitychange',checkpoint)
  }
  window.addEventListener('online',open)
  window.addEventListener('offline',offline)
  window.addEventListener('storage',changed)
  window.addEventListener('focus',refresh)
  window.addEventListener('pageshow',refresh)
  globalThis.document?.addEventListener?.('visibilitychange',refresh)
  window.addEventListener('pagehide',checkpoint)
  window.addEventListener('visibilitychange',checkpoint)
  globalThis.document?.addEventListener?.('visibilitychange',checkpoint)
  open()
  // Private input stream bound to this connection. Never queue or resend on reconnect.
  const rallyInput=batch=>online()&&send({...batch,type:'rally-input'})
  const rallyScores=()=>online()?state.rallyScores?.value??[]:[]
  const withdrawScore=()=>online()&&send({type:'withdraw-score'})
  const rooms={ready:admission,current:link.current,request:guarded(link.request),list:()=>placesListClient.request({})}
  const admin={isAdmin:()=>adminState.member,isOwner:()=>adminState.owner,status:()=>({...adminState}),request:guarded(adminClient.request)}
  const achievements=()=>online()&&send({type:'achievements-list'})
  const displayAchievement=id=>online()&&send({type:'achievement-display',achievementId:id})
  return {
    stationPage:guarded(cursor=>stationPages.request({actor:attached,cursor})),
    rooms,admin,safety:privateSafety,freight,registerStation,postcard:guarded(mail.postcard),
    positionReady,withdrawScore,rallyInput,rallyScores,online,validating,people,read,write,writable,watch,chat,pose,transit,stop,
    // Additive Batch B3 APIs (never break main.mjs or existing 19 keys):
    shop:guarded(shop.request),friends:guarded(friendsClient.request),
    subscribe,syncState,fixtureStates,achievements,displayAchievement,confirmed:readConfirmed,
    chatLog:guarded(chatLogClient.request),
  }
}
