import {postcardLink} from './postcards.mjs'
import {safetyLink} from './safety.mjs'
// Local motion and drawing never wait for the network. Only the server advances
// shared revisions. A disputed or oversized trace stays local until confirmed.
import {replayTrip} from './tube.mjs'

// Bind even the first hello to the profile that owns this tab's local cache.
// The Worker derives the authoritative actor independently from its session.
async function expectedActor(scope,key) {
  const guest=scope==='guest'
  const input=guest?'guest:'+key:'super:'+scope
  const hash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(input))
  return (guest?'g-':'u-')+Array.from(new Uint8Array(hash,0,16),b=>b.toString(16).padStart(2,'0')).join('')
}

export function connect(api) {
  const p=api.player
  const scope=api.owner?.()??'guest'
  const cache=api.local('room.v1',{})
  let state=cache.state??{},members=new Map((cache.people??[]).map(q=>[q.id,q]))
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
  const watchers=new Map(),optimistic=new Map()
  let socket,closed=false,ready=false,riding=false,recovering=null,wait=750,retry,heartbeat
  let last=performance.now(),seen=last,previous='',dirty=false
  let anchor=cache.anchor??{x:p.x,y:p.y,n:0},pending=[],n=anchor.n,overflow=false
  if(cache.anchor) Object.assign(p,{x:anchor.x,y:anchor.y})
  let frozen,attached,checking=null,submitted=0
  const reduced=globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')
  // A late join uses the age reported by the authority. No local wall clock
  // synchronization is required. The authoritative source anchor stays put.
  function peer(q,at) {
    if(!Array.isArray(q.trip)||!Number.isFinite(at))return q
    return {...q,trip:[seen-Math.max(0,at-q.trip[0]),...q.trip.slice(1)]}
  }
  function people(){
    const now=performance.now()
    return [...(frozen?.members??members).values()].filter(q=>!safety.hidden(q.id)).map(q=>q.trip?replayTrip(q,now,reduced?.matches):q)
  }
  function stills() {
    return people().map(q=>{
      if(!q.trip)return q
      const {trip,ride,...still}=q
      return {...still,moving:false}
    })
  }
  function freeze() {
    if(!frozen)frozen={state:{...state},members:new Map(stills().map(q=>[q.id,q]))}
  }
  function thaw() {
    const old=frozen?.state??{}
    frozen=null
    for(const k of new Set([...Object.keys(old),...Object.keys(state)]))update(k)
  }
  function persist() {
    if(dirty) api.save('room.v1',{anchor,state,people:stills()})
    dirty=false
  }
  const flush=setInterval(persist,2500)
  function read(k,fallback) {return optimistic.get(k)??(frozen?.state??state)[k]?.value??fallback}
  function update(k) {
    for(const fn of watchers.get(k)??[]) fn(read(k))
    dirty=true
  }
  function watch(k,fn) {
    if(!watchers.has(k)) watchers.set(k,new Set())
    const list=watchers.get(k)
    list.add(fn)
    const off=()=>list.delete(fn)
    api.onClose(off)
    return off
  }
  const validating=()=>checking!==null
  const online=()=>ready&&socket?.readyState===1&&!recovering&&!validating()
  const writable=k=>online()&&!optimistic.has(k)
  function parkEdits() {
    // An unacknowledged change is a local draft until the next authoritative
    // snapshot. It must never shadow later disconnected edits to the same key.
    const local=frozen?.state??state
    for(const [k,value] of optimistic) {
      local[k]={rev:local[k]?.rev??0,value}
      dirty=true
    }
    optimistic.clear()
  }
  function send(packet) {
    if(socket?.readyState!==1) return false
    if(socket.bufferedAmount>65536) {socket.close();return false}
    socket.send(JSON.stringify(packet))
    return true
  }
  const mail=postcardLink(online,send)
  const safety=safetyLink(online,send,api.say,api.clearSpeaker)
  function write(k,value) {
    api.log?.('fixture',{key:k,value,offline:!online()})
    if(online()) {
      if(optimistic.has(k)) {api.say('Waiting for the last change');update(k);return false}
      const rev=state[k]?.rev??0
      if(!send({type:'edit',key:k,rev,value})) return false
      optimistic.set(k,value)
    } else {
      parkEdits()
      const local=frozen?.state??state
      local[k]={rev:local[k]?.rev??0,value}
    }
    update(k)
    return true
  }
  function chat(text) {
    if(!online()) {api.say('Offline · message not sent');return false}
    return send({type:'chat',text})
  }
  const profile=()=>({
    name:p.name,color:p.color,avatar:typeof p.avatar==='string'?p.avatar:undefined,
    hue:p.hue,palette:p.palette,face:p.face,moving:p.moving,game:p.game?.id??p.game,
    view:p.view,emote:p.emote,drunk:Math.round((p.drunk||0)*10)/10,jump:Math.round(p.jump||0)
  })
  function pose() {
    if(riding||recovering||closed) return
    const now=performance.now(),ms=now-last
    last=now
    const tail=pending.at(-1)??anchor
    const moved=tail.x!==p.x||tail.y!==p.y
    if(moved) {
      if(pending.length>=256) overflow=true
      else pending.push({x:p.x,y:p.y,ms,n:++n})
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
    anchor={x:m.x,y:m.y,n:m.n}
    pending=pending.filter(q=>q.n>m.n)
    n=Math.max(n,m.n)
    dirty=true
  }
  function verifyPending() {
    const packet={type:'pose',...profile(),points:pending}
    if(overflow||new TextEncoder().encode(JSON.stringify(packet)).length>24576)return reset(anchor)
    checking=pending.at(-1)
    submitted=performance.now()
    send(packet)
  }
  function reset(m) {
    // Keep a single confirmation across reconnects, even if the dialog is
    // already open. Only its correction point changes with the new socket.
    if(recovering) {recovering.target=m;return}
    checking=null
    const request=recovering={target:m}
    freeze()
    optimistic.clear()
    riding=false
    api.recover(()=>{
      if(recovering!==request||closed||!ready||socket?.readyState!==1)return false
      const target=request.target
      Object.assign(p,{x:target.x,y:target.y})
      pending=[]
      n=target.n
      acknowledge(target)
      overflow=false
      recovering=null
      thaw()
      last=performance.now()
      previous=''
      return true
    })
  }
  function receive(m) {
    seen=performance.now()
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
    if(m.type==='postcard')return mail.receive(m)
    if(m.type==='safety'){
      if(m.blocks)dirty=true
      return safety.receive(m)
    }
    if(m.type==='pong') return
    if(m.type==='score-removed')return api.say('Your score is off the public board')
    if(m.type==='rally-error')return api.say('Rally input rejected · no score for this turn')
    dirty=true
    if(m.type==='welcome') {
      if((attached&&attached!==m.player.id)||(m.freight&&m.freight.actor!==m.player.id)) {
        closed=true
        ready=false
        api.say('Account changed · reload Super')
        socket.close()
        return
      }
      attached=m.player.id
      safety.restore(m.blocks,m.at)
      reply=null
      privateStops=m.freight?.actor===attached ? {...m.freight,legacy:scope!=='guest'||!!existingKey} : null
      wait=750
      checking=null
      freeze()
      state=m.state
      optimistic.clear()
      members=new Map(m.people.map(q=>[q.id,peer(q,m.at)]))
      p.id=m.player.id
      const initial={x:m.player.x,y:m.player.y,n:m.n}
      const same=anchor.n===m.n&&anchor.x===initial.x&&anchor.y===initial.y
      const committed=pending.some(q=>q.n===m.n&&q.x===initial.x&&q.y===initial.y)
      ready=true
      previous=''
      if(recovering)return reset(initial)
      if(overflow||(!same&&!committed&&pending.length)) return reset(initial)
      acknowledge(initial)
      if(pending.length)return verifyPending()
      Object.assign(p,{x:initial.x,y:initial.y})
      thaw()
      return
    }
    if(m.type==='recover') return reset(m)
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
      return
    }
    if(m.type==='pose') members.set(m.player.id,peer(m.player,m.at))
    // A shared frame can contain our own movement. Authority acknowledgments
    // alone advance the local anchor. Apply repeated peer updates in order.
    if(m.type==='poses')for(const q of m.players)if(q.id!==attached)members.set(q.id,q)
    if(m.type==='leave') members.delete(m.id)
    if(m.type==='chat'&&online()&&!safety.hidden(m.player.id)) api.message(m.player,m.text,m.seq,m.proof)
    if(m.type==='edit') {
      optimistic.delete(m.key)
      state[m.key]={rev:m.rev,value:m.value}
      if(recovering||checking) return
      if(m.error) api.say(m.error)
      update(m.key)
    }
  }
  function disconnected() {
    safety.clear()
    privateStops=reply=null
    mail.clear()
    ready=false
    checking=null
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
    if(closed||!navigator.onLine||socket?.readyState<2) return
    safety.clear()
    // A replacement may open before the previous close callback. Wait for
    // its own verified welcome before allowing writes or a correction.
    ready=false
    checking=null
    clearTimeout(retry)
    const url=new URL('/api/super/world',location.href)
    url.protocol=url.protocol==='https:'?'wss:':'ws:'
    let ws
    try { ws=socket=new WebSocket(url) } catch {disconnected();return}
    seen=performance.now()
    ws.onopen=async()=>{
      if(ws!==socket||closed)return
      let expected
      try {expected=attached??await expectedActor(scope,key)}
      catch {
        if(ws===socket&&!closed){
          closed=true
          api.say('Cannot verify profile · reload Super')
          ws.close()
        }
        return
      }
      if(ws!==socket||closed||ws.readyState!==1)return
      attached=expected
      send({type:'hi',batch:1,registry:1,key,expected,...(recovering?{}:profile())})
    }
    ws.onmessage=e=>{if(ws===socket) receive(JSON.parse(e.data))}
    ws.onclose=e=>{
      if(ws!==socket) return
      if(e.code===4001) {closed=true;api.say('Active in another window')}
      if(e.code===4002) {closed=true;api.say('Account changed · reload Super')}
      disconnected()
    }
    clearInterval(heartbeat)
    heartbeat=setInterval(()=>{
      // Unrelated chat or pongs cannot keep an unacknowledged trace stuck.
      if(performance.now()-seen>45000||(checking&&performance.now()-submitted>15000)) {ready=false;ws.close()}
      else if(ready) send({type:'ping'})
    },15000)
  }
  function offline(){ready=false;checking=null;socket?.close()}
  function stop() {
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
    window.removeEventListener('pagehide',persist)
    persist()
  }
  window.addEventListener('online',open)
  window.addEventListener('offline',offline)
  window.addEventListener('pagehide',persist)
  open()
  // Private input stream bound to this connection. Never queue or resend on reconnect.
  const rallyInput=batch=>online()&&send({...batch,type:'rally-input'})
  const rallyScores=()=>online()?state.rallyScores?.value??[]:[]
  const withdrawScore=()=>online()&&send({type:'withdraw-score'})
  return {safety,freight,registerStation,postcard:mail.postcard,withdrawScore,rallyInput,rallyScores,online,validating,people,read,write,writable,watch,chat,pose,transit,stop}
}
