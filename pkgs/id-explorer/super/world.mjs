import {openRegistration} from './registration.mjs'
import {openSafety} from './safety.mjs'
import {openPostcards} from './postcards.mjs'
import {lineupKey,rotateArcade} from './curation.mjs'
import {applyBatch,finishTurn,openScores,ownsTurn,snapshot,startTurn} from './scores.mjs'
import {floor,pitches,spawn as home} from "./floor.mjs"
import {chairAt} from './play.mjs'
import {isDecor,serves,validDecor} from './events.mjs'
import {trajectory} from './atmosphere.mjs'
import {tableTransition} from './table-authority.mjs'
import {address,admitted,changePlace,directory,generate,loadPlace,permits,proof,routePlace,visible} from './places-server.mjs'
// One official hotel. Route only /api/super/world to superRequest after session lookup.
// Requires a SQLite-backed Durable Object binding named SUPER_WORLD.
const LIMIT = 96, WINDOW = 65536, SPEED = 400
const FRAME_MS = 5, FRAME_MIN_SOCKETS = 4
const COMMIT_MS = 2, COMMIT_LIMIT = 16
const sessionAge=15*60*1000
const expired=(a,now)=>a.user&&now-(a.opened??a.at)>=sessionAge
const distance = (a,b) => Math.hypot(a.x-b.x,a.y-b.y)
const safe = (s,n) => typeof s === 'string' ? s.replace(/[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/g,'').trim().slice(0,n) : ''
const size = s => new TextEncoder().encode(s).length
const inside = (p,x1,y1,x2,y2) => p.x>=x1 && p.x<=x2 && p.y>=y1 && p.y<=y2
const bounds = p => p && Number.isFinite(p.x) && Number.isFinite(p.y) && (
  p.y<220 ? inside(p,-544,-896*(2**31),1088*(2**31),220) : inside(p,-1460,220,3072,5336))
function inRoom(p,key) {
  if(key==='arcade') return inside(p,-1472,208,-60,1852)
  if(key==='den') return inside(p,1888,208,3084,1312)
  return false
}
export function allowedEdit(key,value,base,revision,people) {
  if(base!==revision) return 'Changed by another player'
  if(value===true && people.some(p=>inRoom(p,key))) return 'Room in use'
  // Validate the complete, bounded shape before serializing any untrusted tree.
  if(!validFixture(key,value)||size(JSON.stringify(value))>8192) return 'Invalid fixture'
  return ''
}
function profile(p,anchor,controls) {
  const result={
    name:safe(p.name,32)||'Visitor',color:typeof p.color==='string'&&/^#[a-f0-9]{6}$/i.test(p.color)?p.color:'#85daca',
    view:safe(p.view,200),game:safe(p.game,100),emote:safe(p.emote,32)==='trophy'?'':safe(p.emote,32),
    drunk:Number.isFinite(p.drunk)?Math.max(0,Math.min(1,p.drunk)):0,
    jump:Number.isFinite(p.jump)?Math.max(0,Math.min(128,p.jump)):0
  }
  result.syncState='live'
  result.face=p.face===-1?-1:1
  result.moving=p.moving===true
  if(result.emote==='sit'){
    const seat=controls.seat(anchor,p.seat)
    if(seat){
      result.seat=seat
      result.jump=0
      result.moving=false
    } else result.emote=''
  }
  if(typeof p.avatar==='string') result.avatar=safe(p.avatar,192)
  if(Number.isFinite(p.hue)) result.hue=Math.max(0,Math.min(360,p.hue))
  if(typeof p.palette==='string'&&/^[a-z0-9_-]{1,32}$/i.test(p.palette)) result.palette=p.palette
  // Keep room for position, lease and transport metadata inside socket attachments.
  if(size(JSON.stringify(result))>1000) delete result.avatar
  if(size(JSON.stringify(result))>1000) result.view=''
  if(size(JSON.stringify(result))>1000) result.game=''
  return result
}

// A time budget based on the server clock constrains the entire trace.
// Each sample also spends its own tick budget. Never grant a free jump per packet.
export function validateTrace(start,points,elapsed,blocked=()=>false) {
  if(!Array.isArray(points)||points.length>256||!bounds(start)) return null
  let remaining=Math.min(120000,Math.max(0,elapsed))*SPEED/1000
  let p=start
  for(const q of points) {
    if(!bounds(q)||!Number.isFinite(q.ms)||q.ms<0||!Number.isSafeInteger(q.n)||q.n<=p.n) return null
    const d=distance(q,p)
    if(d>remaining||d>SPEED*Math.min(1000,q.ms)/1000+4) return null
    if((p.y<220)!==(q.y<220)) {
      const crossing=p.x+(q.x-p.x)*(220-p.y)/(q.y-p.y)
      if(Math.abs(crossing)>60) return null
    }
    for(let i=1,steps=Math.max(1,Math.ceil(d/8));i<=steps;i++) {
      if(blocked({x:p.x+(q.x-p.x)*i/steps,y:p.y+(q.y-p.y)*i/steps})) return null
    }
    remaining-=d
    p=q
  }
  return {x:p.x,y:p.y,n:p.n,credit:Math.min(500,remaining*1000/SPEED)}
}

async function digest(s) {
  const hash=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(s))
  return Array.from(new Uint8Array(hash).slice(0,16),b=>b.toString(16).padStart(2,'0')).join('')
}
export async function superRequest(request,env,identity) {
  const url=new URL(request.url)
  if(request.method!=='GET'||request.headers.get('Upgrade')?.toLowerCase()!=='websocket')
    return new Response('WebSocket required',{status:426})
  if(request.headers.get('Origin')!==url.origin) return new Response('Wrong origin',{status:403})
  if(!env.SUPER_WORLD) return new Response('World unavailable',{status:503})
  if(url.searchParams.has('invite'))return new Response('Use a private hello',{status:400})
  const headers=new Headers({Upgrade:'websocket'})
  if(typeof identity==='string'&&identity) headers.set('X-Super-Actor','u-'+await digest('super:'+identity))
  if(url.searchParams.has('place'))return routePlace(url,env.SUPER_WORLD,headers,identity)
  const room=env.SUPER_WORLD.get(env.SUPER_WORLD.idFromName('official-v1'))
  return room.fetch(new Request(request.url,{headers}))
}
function send(ws,packet) {
  try { ws.send(JSON.stringify(packet)) } catch { /* close event reaps the socket */ }
}
function charge(a,now,amount) {
  a.tokens=Math.min(35,a.tokens+Math.max(0,now-a.at)*.014)-amount
  a.at=now
  return a.tokens>=0
}
const int=(v,min,max)=>Number.isInteger(v)&&v>=min&&v<=max
const fields=(o,...names)=>o&&typeof o==='object'&&!Array.isArray(o)&&Object.keys(o).every(k=>names.includes(k))
function balls(v) {
  return Array.isArray(v)&&v.length===16&&v.every(p=>p===null||
    (Array.isArray(p)&&p.length===2&&p.every(Number.isFinite)&&p[0]>=52&&p[0]<=628&&p[1]>=52&&p[1]<=328))
}
function validFixture(k,v) {
  if(typeof k!=='string'||k.length>16||v==null) return false
  if(/^(arcade|den|rails[12]|gate[12][wes])$/.test(k)) return typeof v==='boolean'
  if(isDecor(k))return validDecor(k,v)
  if(k==='music') return int(v,0,4)
  if(k==='tune') return typeof v==='string'&&(v===''||/^[.1-9]{16}$/.test(v))
  if(k==='fridge') return fields(v,'open')&&typeof v.open==='boolean'
  if(k==='rally') return fields(v,'a','b','turn','side','round','until')&&
    [v.a,v.b].every(n=>int(n,0,1e6))&&typeof v.turn==='string'&&v.turn.length<128&&
    int(v.round,0,6)&&['a','b'].includes(v.side)&&Number.isSafeInteger(v.until)
  if(k==='cards') return fields(v,'index','deck')&&int(v.index,0,52)&&Array.isArray(v.deck)&&v.deck.length===52&&
    v.deck.every(n=>int(n,0,51))&&new Set(v.deck).size===52
  if(k==='pool') return fields(v,'id','balls','shot','racked')&&
    (v.racked===undefined||typeof v.racked==='boolean')&&
    (v.id===undefined||(typeof v.id==='string'&&v.id.length<=80))&&
    balls(v.balls)&&(v.shot===undefined||(fields(v.shot,'from','angle','power')&&balls(v.shot.from)&&
    Number.isFinite(v.shot.angle)&&Number.isFinite(v.shot.power)))
  if(k==='chess') return fields(v,'board','turn','rights','flipped','ep','last')&&
    (v.last===undefined||(Array.isArray(v.last)&&v.last.length===2&&v.last.every(n=>int(n,0,63))))&&
    typeof v.board==='string'&&/^[.KQRBNPkqrbnp]{64}$/.test(v.board)&&
    v.board.split('K').length===2&&v.board.split('k').length===2&&['b','w'].includes(v.turn)&&
    typeof v.rights==='string'&&/^K?Q?k?q?$/.test(v.rights)&&int(v.ep,-1,63)&&typeof v.flipped==='boolean'
  if(/^ball[0-2]$/.test(k)) return fields(v,'x','y','z','vx','vy','vz','t','mask')&&
    bounds(v)&&Number.isFinite(v.z)&&v.z>=0&&v.z<=220&&
    [v.vx,v.vy,v.vz].every(n=>Number.isFinite(n)&&Math.abs(n)<=800)&&Number.isSafeInteger(v.t)&&
    Math.abs(v.t-Date.now())<120000&&(v.mask===undefined||int(v.mask,0,1023))
  return false
}

// Validate only turn shape here. finishTurn replaces both submitted totals.
export function rallyTurn(previous,next,id,now) {
  const old=(!previous||previous.round===6)?{side:'a',a:0,b:0,round:0,turn:'',until:0}:previous
  if(old.turn&&old.until>now) {
    const opposite=old.side==='a'?'b':'a'
    return old.turn===id&&next.turn===''&&next.until===0&&next.side===opposite&&
      next.round===old.round+1&&next[opposite]===old[opposite]&&next[old.side]>=old[old.side]
  }
  return next.turn===id&&next.until>now&&next.until<=now+45000&&
    ['a','b','round','side'].every(k=>next[k]===old[k])
}
function station(s,walk) {
  if(!s||![s.x,s.y].every(n=>int(n,0,2147483647))||(s.x%4===3&&s.y%4===3)) return null
  const entry=!(s.x%4||s.y%4)
  if(walk&&!entry) return null
  return {x:s.x*1088-(!walk&&entry?112:0),y:-s.y*896}
}
export function destination(p,t) {
  const from=station(t.source,!t.returning)
  return from&&distance(p,from)<300 ? station(t.target,!!t.returning) : null
}
// A single six-number receipt is also the replay descriptor. The source
// anchor remains authoritative until a finish with a valid travel time.
// Only the server derives the departure clock, endpoints and direction.
function presence(a) {
  return Array.isArray(a.trip)?{...a.player,trip:a.trip}:a.player
}
const fixtures=read=>floor({read,catalog:[{id:'',title:''}]}).objects
export function obstacleMap(read,objects=fixtures(read)) {
  const obstacles=objects.filter(o=>['wall','shutter'].includes(o.kind))
  return p=>p.y>=220 && (
    (read('arcade',false)&&inRoom(p,'arcade'))||(read('den',false)&&inRoom(p,'den'))||
    inside(p,2630,220,3072,570)||inside(p,72,220,840,780)||
    obstacles.some(o=>Math.abs(o.x-p.x)<o.w/2&&Math.abs(o.y-p.y)<o.h/2&&o.solid))
}
const gap=(p,o)=>Math.hypot(Math.max(0,Math.abs(p.x-o.x)-o.w/2),Math.max(0,Math.abs(p.y-o.y)-o.h/2))
const ballMask=['arcade','den','rails1','gate1w','gate1s','gate1e','rails2','gate2w','gate2s','gate2e']
const props={fridge:'fridge',chess:'chess',pool:'pool',cards:'cards',music:'jukebox',tune:'music'}
export function controls(read) {
  const objects=fixtures(read)
  const chairs=objects.filter(o=>o.kind==='chair')
  const switches=objects.filter(o=>['button','gate','shutter'].includes(o.kind))
  const barriers=objects.filter(o=>['gate','rail','shutter'].includes(o.kind))
  const blocked=obstacleMap(read,objects)
  const paths=new WeakMap()
  function reachable(actor,target) {
    // Reject reaching through walls, including from the hall behind the fridge.
    const steps=Math.ceil(distance(actor,target)/8)
    for(let i=1;i<steps;i++) {
      if(blocked({x:actor.x+(target.x-actor.x)*i/steps,y:actor.y+(target.y-actor.y)*i/steps})) return false
    }
    return true
  }
  function kick(key,actor,ball,previous,now) {
    const speed=ball.vz===54?620:ball.vz===325?480:0
    if(!speed||Math.abs(Math.hypot(ball.vx,ball.vy)-speed)>.01||distance(actor,ball)>96) return null
    let frames,latest
    if(previous) {
      // One deterministic flight per committed impulse. Bounded rewind allows
      // a player who saw the ball shortly before receipt to return it.
      if(!paths.has(previous)) paths.set(previous,trajectory(previous,objects).frames)
      frames=paths.get(previous)
      latest=Math.min(frames.length-1,Math.max(0,Math.floor((now-previous.t)*.12)))
    } else {
      const {x,y}=pitches[Number(key.at(-1))]
      frames=[{x,y,z:0}]
      latest=0
    }
    const earliest=previous?Math.max(0,Math.floor((now-previous.t-300)*.12)):0
    for(let i=latest;i>=Math.min(earliest,latest);i--) {
      const hit=frames[i]
      if(hit.z>60||Math.abs(ball.z-hit.z)>2||distance(hit,ball)>2||distance(actor,hit)>96||!reachable(actor,hit)) continue
      const mask=ballMask.reduce((bits,k,j)=>read(k,j>=2)?bits|(1<<j):bits,0)
      return {...ball,x:hit.x,y:hit.y,z:hit.z,t:now,mask}
    }
    return null
  }
  return {
    blocked,
    seat(actor,requested) {
      const o=chairAt(actor,chairs,requested)
      return o&&reachable(actor,o)?{x:o.x,y:o.y}:null
    },
    interaction(key,actor,value,previous,now) {
      if(/^ball[0-2]$/.test(key)) {
        const next=kick(key,actor,value,previous,now)
        return next?{value:next}:{error:'Move closer to the ball'}
      }
      if(isDecor(key)&&!objects.some(o=>serves(o,key)&&gap(actor,o)<=150&&reachable(actor,o)))
        return {error:'Move closer to the table'}
      const target=props[key]
      if(target&&!objects.some(o=>(o.kind===target||o.activity===target)&&gap(actor,o)<=150&&reachable(actor,o)))
        return {error:'Move closer to the fixture'}
      return {value}
    },
    // Allow one pose interval of travel in addition to the interaction radius.
    check(key,closing,actor,people) {
      if(!switches.some(o=>o.key===key&&gap(actor,o)<=150)) return 'Move closer to the control'
      if(closing&&barriers.some(o=>(o.key===key||o.gateKey===key)&&people.some(p=>gap(p,o)<12)))
        return 'Space occupied'
      return ''
    }
  }
}

export class SuperWorld {
  constructor(ctx) {
    this.ctx=ctx
    this.sql=ctx.storage.sql
    this.sql.exec('CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER, actor TEXT, kind TEXT, payload TEXT)')
    this.sql.exec('CREATE TABLE IF NOT EXISTS anchors(id TEXT PRIMARY KEY, x REAL, y REAL, n INTEGER, updated INTEGER)')
    this.sql.exec('CREATE INDEX IF NOT EXISTS expiry ON anchors(updated)')
    this.sql.exec('CREATE TABLE IF NOT EXISTS fixtures(key TEXT PRIMARY KEY, rev INTEGER, value TEXT)')
    this.state=Object.fromEntries([...this.sql.exec('SELECT * FROM fixtures')].map(row=>[row.key,{rev:row.rev,value:JSON.parse(row.value)}]))
    this.postcards=openPostcards(ctx)
    this.safety=openSafety(this.sql)
    this.registry=openRegistration(this.sql)
    this.scores=openScores(this.sql)
    this.state.rallyScores={rev:0,value:this.scores.read()}
    this.controls=controls((k,f)=>this.state[k]?.value??f)
    this.blocked=this.controls.blocked
  }
  async fetch(request) {
    if(request.method==='POST')return directory(this.sql,request)
    this.flushPoses()
    const place=request.headers.get('X-Super-Place'),user=request.headers.get('X-Super-Actor')
    if(place!==null&&(!address(place)||!address(user)))return new Response('Unavailable',{status:403})
    const sockets=this.ctx.getWebSockets()
    // Reserve owner access. Keep pre-hello sockets outside all room broadcasts.
    if(sockets.length>=LIMIT)return new Response('Full',{status:503})
    if(place&&place!==user){
      const connected=sockets.map(s=>s.deserializeAttachment())
      if(connected.filter(a=>a?.user!==place).length>=LIMIT-1||connected.filter(a=>!a?.player).length>=8)
        return new Response('Full',{status:503})
    }
    const [client,ws]=Object.values(new WebSocketPair())
    this.ctx.acceptWebSocket(ws)
    ws.serializeAttachment({user,tokens:35,at:Date.now(),...(place?{place}:{})})
    const alarm=await this.ctx.storage.getAlarm(),idleAt=Date.now()+30000
    if(alarm===null||alarm>idleAt)await this.ctx.storage.setAlarm(idleAt)
    return new Response(null,{status:101,webSocket:client})
  }
  async alarm() {
    this.flushPoses()
    const now=Date.now()
    for(const ws of this.ctx.getWebSockets()) {
      const a=ws.deserializeAttachment()
      if(expired(a,now))ws.close(4003,'Renew session')
      else if(now-a.at>(a.player?90000:15000)) ws.close(1001,'idle')
    }
    const due=this.postcards.expire(now)
    const next=Math.min(due??Infinity,this.safety.expire(now)??Infinity,this.ctx.getWebSockets().length?now+30000:Infinity)
    if(Number.isFinite(next))await this.ctx.storage.setAlarm(next)
  }
  others(ws) {
    return this.ctx.getWebSockets().filter(s=>s!==ws&&s.readyState===1)
  }
  people(ws) {
    return this.others(ws).map(s=>presence(s.deserializeAttachment())).filter(Boolean)
  }
  // The live attachment owns the seat, so closing or evicting the socket
  // releases it even across hibernation. No extra scan on ordinary movement.
  claimSeat(ws,p,m,now){
    if(!p.seat)return m.emote==='sit'?'unavailable':''
    for(const other of this.others(ws)){
      // Pending changes must count before the common 2ms commit. In particular
      // a queued stand supersedes a previously committed seated attachment.
      const a=this.commits?.moves.get(other)?.a??other.deserializeAttachment()
      const q=a?.player
      if(!q||a.denied||a.trip||q.emote!=='sit'||q.id===p.id)continue
      // Recover older hibernated sockets that only carried the sit emote.
      const seat=q.seat??this.controls.seat(q)
      if(seat?.x!==p.seat.x||seat.y!==p.seat.y)continue
      if(expired(a,now)||now-a.at>90000){
        other.close(expired(a,now)?4003:1001,'Renew session')
        continue
      }
      delete p.seat
      p.emote=''
      return 'occupied'
    }
    return ''
  }
  publish(packet,except,excluded) {
    this.flushPoses()
    const data=JSON.stringify(packet)
    for(const s of this.others(except)) {
      try {
        const p=s.deserializeAttachment().player
        if(p&&!excluded?.has(p.id))s.send(data)
      } catch { /* peer closed */ }
    }
  }
  // Only ordinary, accepted movement can wait for a frame. Hold no sockets or
  // session cache across hibernation. The live timer keeps this instance awake
  // until delivery, and each frame owns its callback even after an early drain.
  queuePose(ws,player) {
    if(!this.frame) {
      if(this.ctx.getWebSockets().length<FRAME_MIN_SOCKETS)
        return this.publish({type:'pose',player},ws)
      const frame=this.frame={players:[]}
      frame.timer=setTimeout(()=>{
        if(this.frame===frame)this.flushPoses()
      },FRAME_MS)
    }
    // All profile fields are bounded primitives. Preserve repeated poses by
    // the same author and their exact order, including non-moving emotes.
    this.frame.players.push({...player})
    if(this.frame.players.length>=LIMIT)this.flushPoses()
  }
  flushPoses() {
    this.commitPoses()
    const frame=this.frame
    if(!frame)return
    this.frame=null
    clearTimeout(frame.timer)
    const {players}=frame
    const only=players.every(p=>p.id===players[0].id)?players[0].id:null
    let encoded,legacy
    for(const ws of this.ctx.getWebSockets()) {
      if(ws.readyState!==1)continue
      try {
        const a=ws.deserializeAttachment()
        if(!a?.player||only===a.player.id)continue
        if(a.batch===1) {
          encoded??=JSON.stringify({type:'poses',players})
          ws.send(encoded)
        } else {
          legacy??=players.map(player=>JSON.stringify({type:'pose',player}))
          for(let i=0;i<players.length;i++)
            if(players[i].id!==a.player.id)ws.send(legacy[i])
        }
      } catch { /* One lost connection must not prevent peer delivery. */ }
    }
  }
  record(actor,kind,payload) {
    const [{seq}]=[...this.sql.exec('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?) RETURNING seq',
      Date.now(),actor,kind,JSON.stringify(payload))]
    this.trim(seq)
    return seq
  }
  trim(seq) {
    if(!(seq%512)) {
      this.sql.exec('DELETE FROM events WHERE seq<=?',seq-WINDOW)
      this.sql.exec('DELETE FROM anchors WHERE id IN (SELECT id FROM anchors WHERE updated<? LIMIT 512)',Date.now()-30*86400000)
    }
  }
  // Experimental, separately negotiated. One validated movement per socket.
  // A second message from that socket observes its committed predecessor.
  queueCommit(ws,a,data) {
    if(!this.commits) {
      if(this.ctx.getWebSockets().length<FRAME_MIN_SOCKETS)return false
      const group=this.commits={moves:new Map()}
      group.timer=setTimeout(()=>{
        if(this.commits===group)this.commitPoses()
      },COMMIT_MS)
    }
    this.commits.moves.set(ws,{a,payload:JSON.stringify(data)})
    if(this.commits.moves.size>=COMMIT_LIMIT)this.commitPoses()
    return true
  }
  commitPoses() {
    const group=this.commits
    if(!group)return
    this.commits=null
    clearTimeout(group.timer)
    // Each statement has <=80 bound parameters, with no interpolated inputs.
    const events=[],anchors=[]
    for(const {a,payload} of group.moves.values()) {
      const {id,x,y}=a.player
      events.push(a.time,id,'pose',payload)
      anchors.push(id,x,y,a.n,a.time)
    }
    const rows=shape=>Array(group.moves.size).fill(shape).join(',')
    try {
      this.ctx.storage.transactionSync(()=>{
        const ids=[...this.sql.exec('INSERT INTO events(at,actor,kind,payload) VALUES '+
          rows('(?,?,?,?)')+' RETURNING seq',...events)]
        this.sql.exec('INSERT OR REPLACE INTO anchors VALUES '+rows('(?,?,?,?,?)'),...anchors)
        for(const {seq} of ids)this.trim(seq)
      })
    } catch(error) {
      // None of these local traces was accepted. A reconnect replays against
      // the last good anchor. Never acknowledge a failed storage transaction.
      for(const ws of group.moves.keys())try{ws.close(1011,'Commit failed')}catch{}
      throw error
    }
    for(const [ws,{a}] of group.moves) {
      try {ws.serializeAttachment(a)}
      catch {try{ws.close(1011,'Session failed')}catch{}}
      this.queuePose(ws,a.player)
      if(ws.readyState===1)send(ws,{type:'ack',x:a.player.x,y:a.player.y,n:a.n})
    }
  }
  save(ws,a,kind,data) {
    if(kind==='pose'&&a.commit===1&&this.queueCommit(ws,a,data))return
    const p=a.player
    this.ctx.storage.transactionSync(()=>{
      this.record(p.id,kind,data)
      this.sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',p.id,p.x,p.y,a.n,a.time)
    })
    ws.serializeAttachment(a)
    if(kind==='pose'&&a.batch===1)this.queuePose(ws,p)
    else this.publish({type:'pose',player:presence(a),at:a.trip?Date.now():undefined},ws)
    send(ws,{type:'ack',x:p.x,y:p.y,n:a.n})
  }
  async administer(ws,a,m) {
    if(!Number.isSafeInteger(m.request)||m.request<1)return
    const reply=data=>send(ws,{type:'place',request:m.request,...data})
    if(!a.place||a.user!==a.place||a.player.id!==a.user)return reply({error:'Owner only.'})
    const rotation=m.op==='rotate'?await generate():undefined
    this.flushPoses()
    if(ws.readyState!==1||ws.deserializeAttachment().player?.id!==a.user)return
    if(expired(a,Date.now()))return ws.close(4003,'Renew session')
    // No awaits from the revision check through changed membership and replies.
    const current=loadPlace(this.sql,a.place)
    const result=this.ctx.storage.transactionSync(()=>{
      const result=changePlace(this.sql,current,a.user,m,rotation)
      if(result.next)this.record(a.user,'place',{op:m.op,rev:result.next.rev})
      return result
    })
    const {next,invite,error}=result
    if(error)return reply({error,place:visible(current,a.user)})
    const removed=[]
    for(const peer of this.others(ws)){
      const member=peer.deserializeAttachment()
      if(!member.player||permits(next,member.user,member.ticket))continue
      // Remove authority first. Never depend on a delayed close handshake to
      // hide new chat, personal inboxes, movement or fixture updates.
      peer.serializeAttachment({denied:true,tokens:0,at:Date.now()})
      removed.push(member.player.id)
      try {peer.close(4004,'Place unavailable')} catch { /* already closed */ }
    }
    for(const id of removed) {
      this.record(id,'leave',{code:4004})
      this.publish({type:'leave',id})
    }
    this.publish({type:'place',place:visible(next,null)},ws)
    reply({place:visible(next,a.user),invite})
  }
  async webSocketMessage(ws,raw) {
    if(typeof raw!=='string'||size(raw)>24576) return ws.close(1009,'size')
    let m
    try { m=JSON.parse(raw) } catch { return ws.close(1007,'json') }
    if(m?.type!=='pose')this.flushPoses()
    else if(this.commits?.moves.has(ws))this.commitPoses()
    const a=ws.deserializeAttachment(),now=Date.now()
    if(a.denied)return ws.close(4004,'Place unavailable')
    // The first attachment's at is the upgrade time. Never slide this lease
    // on heartbeat, including for sockets opened before this migration.
    if(a.user){
      a.opened??=a.at
      if(expired(a,now))return ws.close(4003,'Renew session')
    }
    if(a.commit!==1)this.commitPoses()
    if(!m||!charge(a,now,m.type==='chat'?10:m.type==='postcard'||m.type==='safety'||m.type==='place'?5:m.type==='edit'?4:1)) return ws.close(1008,'rate')
    ws.serializeAttachment(a)
    if(m.type==='hi'&&!a.player&&typeof m.key==='string'&&/^[a-f0-9-]{36}$/.test(m.key)) {
      const id=a.user||'g-'+await digest('guest:'+m.key)
      const invite=a.place&&m.invite!==undefined?await proof(m.invite):null
      // The digest may have yielded while other sockets were moving.
      this.flushPoses()
      const latest=ws.deserializeAttachment()
      if(ws.readyState!==1||latest.player||latest.denied)return
      // A tab left open through a sign-in change must not publish its old
      // profile, location and queued trace into a different account.
      if(m.expected!==undefined&&m.expected!==id) return ws.close(4002,'Account changed')
      let place
      if(a.place) {
        if(m.place!==a.place||m.expected!==a.user||id!==a.user||expired(a,Date.now()))
          return ws.close(4004,'Place unavailable')
        // Load after hashing. A rotation while this hello yielded wins.
        const policy=loadPlace(this.sql,a.place)
        a.ticket=admitted(policy,id,invite)
        if(a.ticket===null)return ws.close(4004,'Place unavailable')
        place=visible(policy,id)
      } else if(m.place!==undefined||m.invite!==undefined)return ws.close(4004,'Place unavailable')
      for(const other of this.others(ws)) if(other.deserializeAttachment().player?.id===id)
        other.close(4001,'Another window joined')
      const [anchor]=this.sql.exec('SELECT * FROM anchors WHERE id=?',id)
      const {x,y,n,updated}=anchor&&!this.blocked(anchor)?anchor:{...home,n:0,updated:now}
      a.player={...profile(m,{x,y},this.controls),id,x,y,view:''}
      const refusal=this.claimSeat(ws,a.player,m,Date.now())
      if(m.batch===1)a.batch=1
      if(a.batch===1&&m.commit===1)a.commit=1
      a.n=n
      a.time=updated
      a.credit=500
      const stops=this.registry.restore(id,anchor,now)
      if(stops.rescue)a.rescue=true
      if(m.registry===1)a.registry=1
      send(ws,{type:'welcome',player:a.player,n,state:this.state,people:this.people(ws),at:now,commit:a.commit,
        place,blocks:this.safety.list(id,now),freight:a.registry===1?{actor:id,...stops}:undefined})
      this.save(ws,a,'join',a.player)
      if(refusal&&Number.isSafeInteger(m.seatRequest))
        send(ws,{type:'seat-denied',request:m.seatRequest,reason:refusal})
      return
    }
    const p=a.player
    if(!p||ws.readyState!==1) return ws.close(1008,'join')
    if(m.type==='place')return this.administer(ws,a,m)
    if(m.type==='freight') {
      if(!a.trip&&a.registry===1&&m.actor===p.id&&Number.isSafeInteger(m.request)) {
        let receipt
        this.ctx.storage.transactionSync(()=>{
          receipt=this.registry.register(p,m.point,m.target,now)
          if(receipt)this.record(p.id,'freight',{x:m.point.x,y:m.point.y,
            greeting:receipt.greeting,warning:receipt.warning})
        })
        if(receipt){
          if(a.rescue){delete a.rescue;ws.serializeAttachment(a)}
          return send(ws,{type:'freight',actor:p.id,request:m.request,...receipt})
        }
      }
      return send(ws,{type:'freight',actor:p.id,request:m.request,error:'Move closer to the map'})
    }
    if(m.type==='postcard')return this.postcards.dispatch(ws,m,now)
    if(m.type==='safety'){
      if(!Number.isSafeInteger(m.request)||m.request<1)return
      let result
      try {
        result=this.ctx.storage.transactionSync(()=>this.safety.handle(a,m,now,()=>this.people(ws)))
      } catch {result={error:'Room safety unavailable.'}}
      return send(ws,{type:'safety',request:m.request,...result})
    }
    if(m.type==='ping') return send(ws,{type:'pong'})
    if(m.type==='withdraw-score') {
      if(!a.user||a.user!==p.id||!this.scores.has(a.user)) return send(ws,{type:'score-removed'})
      const board={rev:this.state.rallyScores.rev+1}
      this.ctx.storage.transactionSync(()=>{
        board.value=this.scores.withdraw(a.user)
        this.record(p.id,'withdraw-score',{})
      })
      if(a.rally){a.rally.eligible=false;ws.serializeAttachment(a)}
      this.state.rallyScores=board
      this.publish({type:'edit',key:'rallyScores',...board})
      if(p.emote==='trophy') {
        p.emote=''
        ws.serializeAttachment(a)
        this.publish({type:'pose',player:p},ws)
      }
      return send(ws,{type:'score-removed'})
    }
    if(m.type==='rally-input') {
      const room=this.state.rally?.value
      const turn=!a.trip&&applyBatch(a.rally,room,p.id,m,now)
      if(!turn) {
        a.rally=null
        ws.serializeAttachment(a)
        return send(ws,{type:'rally-error'})
      }
      this.record(p.id,'rally-input',{until:m.until,tick:m.tick,controls:m.controls,paused:m.paused,share:m.share})
      a.rally=turn
      ws.serializeAttachment(a)
      return
    }
    if(m.type==='chat') {
      const text=safe(m.text,240)
      if(!text) return
      if(this.safety.slow(p.id,text,now))
        return send(ws,{type:'safety',notice:'Chat paused · wait or change the message'})
      const proof=crypto.randomUUID()
      const seq=this.record(p.id,'chat',{text,proof,alias:p.name})
      this.publish({type:'chat',player:p,text,seq,proof},null,this.safety.excluded(p.id,now))
      return
    }
    if(m.type==='edit') {
      const k=m.key
      if(typeof k!=='string'||k.length>16||k in Object.prototype) return ws.close(1008,'key')
      const before=this.state[k]??{rev:0}
      const switchEdit=typeof m.value==='boolean'
      const people=switchEdit?[p,...this.people(ws)]:[]
      const error=allowedEdit(k,m.value,m.rev,before.rev,people)||
        (switchEdit&&this.controls.check(k,m.value,p,people))
      if(!error&&k==='rally'&&!rallyTurn(before.value,m.value,p.id,now))
        return send(ws,{type:'edit',key:k,...before,error:'Turn unavailable'})
      if(error) return send(ws,{type:'edit',key:k,...before,error})
      if(a.trip) return send(ws,{type:'edit',key:k,...before,error:'In transit'})
      const checked=this.controls.interaction(k,p,m.value,before.value,now)
      if(checked.error) return send(ws,{type:'edit',key:k,...before,error:checked.error})
      if(k==='pool'||k==='chess') {
        const value=tableTransition(k,before.value,checked.value)
        if(!value)return send(ws,{type:'edit',key:k,...before,error:k==='chess'?'Illegal board update':'Illegal pool update'})
        checked.value=value
      }
      let best=null
      if(k==='rally') {
        if(checked.value.turn) a.rally=startTurn(checked.value,now)
        else {
          const result=finishTurn(a.rally,before.value,p,a.user,now)
          checked.value=result.value
          best=result.best
          a.rally=null
        }
      }
      const next={rev:before.rev+1,value:checked.value}
      let lineup
      this.ctx.storage.transactionSync(()=>{
        lineup=rotateArcade(this.sql,k,before,next)
        if(lineup)this.record(p.id,'edit',{key:lineupKey,...lineup})
        if(best)this.scores.credit(best)
        this.record(p.id,'edit',{key:k,...next})
        this.sql.exec('INSERT OR REPLACE INTO fixtures VALUES(?,?,?)',k,next.rev,JSON.stringify(next.value))
      })
      if(k==='rally') ws.serializeAttachment(a)
      if(best) {
        const board={rev:next.rev,value:this.scores.read()}
        this.state.rallyScores=board
        this.publish({type:'edit',key:'rallyScores',...board})
      }
      if(lineup) {
        this.state[lineupKey]=lineup
        this.publish({type:'edit',key:lineupKey,...lineup})
      }
      this.state[k]=next
      this.publish({type:'edit',key:k,...next})
      return
    }
    const reject=()=>{
      this.flushPoses()
      const interrupted=!!a.trip
      a.trip=null
      ws.serializeAttachment(a)
      if(interrupted) {
        this.record(p.id,'trip',{phase:'cancel',x:p.x,y:p.y})
        this.publish({type:'pose',player:p},ws)
      }
      send(ws,{type:'recover',x:p.x,y:p.y,n:a.n})
    }
    if(m.type==='trip') {
      if(m.phase==='start'&&!a.trip) {
        const target=destination(p,m)
        if(!target) return reject()
        const source=station(m.source,!m.returning)
        if(typeof m.returning!=='boolean')return reject()
        if(m.returning) {
          if(distance(p,source)>34)return reject()
          if(!this.registry.permits(p.id,m.target,a.rescue)){
            // A hibernating pre-upgrade socket may never have seen a welcome
            // with station data. Recover strictly from its own durable events.
            if(a.registry===1)return reject()
            const recovered=this.registry.restore(p.id,p,now)
            if(!this.registry.permits(p.id,m.target,recovered.rescue))return reject()
          }
        } else if(a.registry!==1) {
          // Legacy clients had no separate map packet. An accepted departure
          // from within walking distance can register only its own entrance.
          const far=Math.max(m.target.x,m.target.y)>100
          if(!this.registry.register(p,m.source,far?m.target:undefined,now))return reject()
        } else if(!this.registry.permits(p.id,m.source,false)) {
          // A bookmarked shortcut may use an unregistered walk-in after a
          // first registration. It never grants a new return entitlement.
          const stops=this.registry.restore(p.id,null,now)
          if(!stops.entries.length)return reject()
        }
        // Never carry a pre-upgrade attachment's seat through a ride, even
        // if the ride is canceled and the visitor returns to its origin.
        if(p.emote==='sit')p.emote=''
        delete p.seat
        a.trip=[now,source.x,source.y,target.x,target.y,m.returning?1:0]
      } else if(m.phase==='finish'&&a.trip) {
        // Older hibernated sockets can still be carrying {time,target}.
        const elapsed=now-(a.trip[0]??a.trip.time)
        if(!(elapsed>=3800&&elapsed<=120000))return reject()
        Object.assign(p,a.trip.target??{x:a.trip[3],y:a.trip[4]})
        a.trip=null
        a.time=now
      } else if(m.phase==='cancel') a.trip=null
      else return reject()
      p.syncState='live'
      return this.save(ws,a,'trip',{phase:m.phase,x:p.x,y:p.y,trip:a.trip})
    }
    if(m.type!=='pose'||a.trip) return reject()
    const result=validateTrace({...p,n:a.n},m.points,now-a.time+a.credit,this.blocked)
    if(!result) return reject()
    a.time=now
    a.credit=result.credit
    a.n=result.n
    delete p.seat
    Object.assign(p,profile(m,result,this.controls),{x:result.x,y:result.y})
    // Only label buffered movement after validating the complete trace.
    // This hint never grants authority, admission, score eligibility or credit.
    if(m.catchUp===true&&m.points.length)p.syncState='offline-authored*'
    const refusal=this.claimSeat(ws,p,m,now)
    if(m.emote==='trophy'&&a.user===p.id&&this.scores.has(p.id))p.emote='trophy'
    if(p.game==='rally') {
      p.view=ownsTurn(a.rally,this.state.rally?.value,p.id,now)
        ?snapshot(a.rally.state,a.rally.paused):''
    }
    this.save(ws,a,'pose',{player:p,points:m.points.map(({x,y,n,ms})=>({x,y,n,ms}))})
    if(refusal&&Number.isSafeInteger(m.seatRequest))
      send(ws,{type:'seat-denied',request:m.seatRequest,reason:refusal})
  }
  webSocketClose(ws,code) {
    this.flushPoses()
    try {ws.close(1000,'left')} catch { /* already closed */ }
    const p=ws.deserializeAttachment()?.player
    if(!p||this.people(ws).some(q=>q.id===p.id)) return
    this.record(p.id,'leave',{code})
    this.publish({type:'leave',id:p.id},ws)
  }
  webSocketError(ws) { this.webSocketClose(ws,1011) }
}
