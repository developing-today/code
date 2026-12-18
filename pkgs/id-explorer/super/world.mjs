import {floor,spawn as home} from "./floor.mjs"
// One official hotel. Route only /api/super/world to superRequest after session lookup.
// Requires a SQLite-backed Durable Object binding named SUPER_WORLD.
const LIMIT = 96, WINDOW = 65536, SPEED = 400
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
function profile(p) {
  const result={
    name:safe(p.name,32)||'Visitor',color:typeof p.color==='string'&&/^#[a-f0-9]{6}$/i.test(p.color)?p.color:'#85daca',
    view:safe(p.view,200),game:safe(p.game,100),emote:safe(p.emote,32),
    drunk:Number.isFinite(p.drunk)?Math.max(0,Math.min(1,p.drunk)):0,
    jump:Number.isFinite(p.jump)?Math.max(0,Math.min(128,p.jump)):0
  }
  result.face=p.face===-1?-1:1
  result.moving=p.moving===true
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
  const headers=new Headers({Upgrade:'websocket'})
  if(typeof identity==='string'&&identity) headers.set('X-Super-Actor','u-'+await digest('super:'+identity))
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
    bounds(v)&&v.y>=220&&Number.isFinite(v.z)&&v.z>=0&&v.z<=220&&
    [v.vx,v.vy,v.vz].every(n=>Number.isFinite(n)&&Math.abs(n)<=800)&&Number.isSafeInteger(v.t)&&
    Math.abs(v.t-Date.now())<120000&&(v.mask===undefined||int(v.mask,0,1023))
  return false
}

// The cooperative score is self-reported. Only the active side can change it.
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
const fixtures=read=>floor({read,catalog:[{id:'',title:''}]}).objects
export function obstacleMap(read,objects=fixtures(read)) {
  const obstacles=objects.filter(o=>['wall','shutter'].includes(o.kind))
  return p=>p.y>=220 && (
    (read('arcade',false)&&inRoom(p,'arcade'))||(read('den',false)&&inRoom(p,'den'))||
    inside(p,2630,220,3072,570)||inside(p,72,220,840,780)||
    obstacles.some(o=>Math.abs(o.x-p.x)<o.w/2&&Math.abs(o.y-p.y)<o.h/2&&o.solid))
}
const gap=(p,o)=>Math.hypot(Math.max(0,Math.abs(p.x-o.x)-o.w/2),Math.max(0,Math.abs(p.y-o.y)-o.h/2))
export function controls(read) {
  const objects=fixtures(read)
  const switches=objects.filter(o=>['button','gate','shutter'].includes(o.kind))
  const barriers=objects.filter(o=>['gate','rail','shutter'].includes(o.kind))
  return {
    blocked:obstacleMap(read,objects),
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
    this.controls=controls((k,f)=>this.state[k]?.value??f)
    this.blocked=this.controls.blocked
  }
  async fetch(request) {
    if(this.ctx.getWebSockets().length>=LIMIT) return new Response('Full',{status:503})
    const [client,ws]=Object.values(new WebSocketPair())
    this.ctx.acceptWebSocket(ws)
    ws.serializeAttachment({user:request.headers.get('X-Super-Actor'),tokens:35,at:Date.now()})
    if(await this.ctx.storage.getAlarm()===null) await this.ctx.storage.setAlarm(Date.now()+30000)
    return new Response(null,{status:101,webSocket:client})
  }
  async alarm() {
    const now=Date.now()
    for(const ws of this.ctx.getWebSockets()) {
      const a=ws.deserializeAttachment()
      if(now-a.at>(a.player?90000:15000)) ws.close(1001,'idle')
    }
    if(this.ctx.getWebSockets().length) await this.ctx.storage.setAlarm(now+30000)
  }
  others(ws) {
    return this.ctx.getWebSockets().filter(s=>s!==ws&&s.readyState===1)
  }
  people(ws) {
    return this.others(ws).map(s=>s.deserializeAttachment().player).filter(Boolean)
  }
  publish(packet,except) {
    const data=JSON.stringify(packet)
    for(const s of this.others(except)) {
      try { if(s.deserializeAttachment().player) s.send(data) } catch { /* peer closed */ }
    }
  }
  record(actor,kind,payload) {
    const [{seq}]=[...this.sql.exec('INSERT INTO events(at,actor,kind,payload) VALUES(?,?,?,?) RETURNING seq',
      Date.now(),actor,kind,JSON.stringify(payload))]
    if(!(seq%512)) {
      this.sql.exec('DELETE FROM events WHERE seq<=?',seq-WINDOW)
      this.sql.exec('DELETE FROM anchors WHERE id IN (SELECT id FROM anchors WHERE updated<? LIMIT 512)',Date.now()-30*86400000)
    }
    return seq
  }
  save(ws,a,kind,data) {
    const p=a.player
    this.ctx.storage.transactionSync(()=>{
      this.record(p.id,kind,data)
      this.sql.exec('INSERT OR REPLACE INTO anchors VALUES(?,?,?,?,?)',p.id,p.x,p.y,a.n,a.time)
    })
    ws.serializeAttachment(a)
    this.publish({type:'pose',player:p},ws)
    send(ws,{type:'ack',x:p.x,y:p.y,n:a.n})
  }
  async webSocketMessage(ws,raw) {
    if(typeof raw!=='string'||size(raw)>24576) return ws.close(1009,'size')
    let m
    try { m=JSON.parse(raw) } catch { return ws.close(1007,'json') }
    const a=ws.deserializeAttachment(),now=Date.now()
    if(!m||!charge(a,now,m.type==='chat'?10:m.type==='edit'?4:1)) return ws.close(1008,'rate')
    ws.serializeAttachment(a)
    if(m.type==='hi'&&!a.player&&typeof m.key==='string'&&/^[a-f0-9-]{36}$/.test(m.key)) {
      const id=a.user||'g-'+await digest('guest:'+m.key)
      if(ws.readyState!==1||ws.deserializeAttachment().player) return
      // A tab left open through a sign-in change must not publish its old
      // profile, location and queued trace into a different account.
      if(m.expected!==undefined&&m.expected!==id) return ws.close(4002,'Account changed')
      for(const other of this.others(ws)) if(other.deserializeAttachment().player?.id===id)
        other.close(4001,'Another window joined')
      const [anchor]=this.sql.exec('SELECT * FROM anchors WHERE id=?',id)
      const {x,y,n,updated}=anchor&&!this.blocked(anchor)?anchor:{...home,n:0,updated:now}
      a.player={...profile(m),id,x,y}
      a.n=n
      a.time=updated
      a.credit=500
      send(ws,{type:'welcome',player:a.player,n,state:this.state,people:this.people(ws)})
      this.save(ws,a,'join',a.player)
      return
    }
    const p=a.player
    if(!p||ws.readyState!==1) return ws.close(1008,'join')
    if(m.type==='ping') return send(ws,{type:'pong'})
    if(m.type==='chat') {
      const text=safe(m.text,240)
      if(!text) return
      this.record(p.id,'chat',{text})
      this.publish({type:'chat',player:p,text})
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
      const next={rev:before.rev+1,value:m.value}
      this.ctx.storage.transactionSync(()=>{
        this.record(p.id,'edit',{key:k,...next})
        this.sql.exec('INSERT OR REPLACE INTO fixtures VALUES(?,?,?)',k,next.rev,JSON.stringify(next.value))
      })
      this.state[k]=next
      this.publish({type:'edit',key:k,...next})
      return
    }
    const reject=()=>{
      a.trip=null
      ws.serializeAttachment(a)
      send(ws,{type:'recover',x:p.x,y:p.y,n:a.n})
    }
    if(m.type==='trip') {
      if(m.phase==='start'&&!a.trip) {
        const target=destination(p,m)
        if(!target) return reject()
        a.trip={target,time:now}
      } else if(m.phase==='finish'&&a.trip&&now-a.trip.time>=3800&&now-a.trip.time<=120000) {
        Object.assign(p,a.trip.target)
        a.trip=null
        a.time=now
      } else if(m.phase==='cancel') a.trip=null
      else return reject()
      return this.save(ws,a,'trip',{phase:m.phase,x:p.x,y:p.y,target:a.trip?.target})
    }
    if(m.type!=='pose'||a.trip) return reject()
    const result=validateTrace({...p,n:a.n},m.points,now-a.time+a.credit,this.blocked)
    if(!result) return reject()
    a.time=now
    a.credit=result.credit
    a.n=result.n
    Object.assign(p,profile(m),{x:result.x,y:result.y})
    this.save(ws,a,'pose',{player:p,points:m.points.map(({x,y,n,ms})=>({x,y,n,ms}))})
  }
  webSocketClose(ws,code) {
    try {ws.close(1000,'left')} catch { /* already closed */ }
    const p=ws.deserializeAttachment()?.player
    if(!p||this.people(ws).some(q=>q.id===p.id)) return
    this.record(p.id,'leave',{code})
    this.publish({type:'leave',id:p.id},ws)
  }
  webSocketError(ws) { this.webSocketClose(ws,1011) }
}
