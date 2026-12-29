// Shared fixed-step Rally rules. The Worker never accepts ball state or client points.
const clamp=(x,a,b)=>Math.max(a,Math.min(x,b))
export const duration=24*60
export const rail=26, line=312, arc=120
export const speed=3.4
export const idle=()=>({a:0,b:0,turn:'',side:'a',round:0,until:0})
export const serve=(seed=0)=>({
  seed, tick:0, x:240, y:line-15, vx:seed%2 ? -1.25 : 1.25, vy:-speed,
  pad:240, score:0, lives:3, returns:0, chain:0, spark:-100
})
export const over=s=>s.lives===0 || s.tick>=duration
export const hoop=s=>240+Math.round(146*Math.sin((s.seed%300+s.tick)*.028))
export const half=s=>Math.max(32,53-s.returns*1.2)
export function advance(s,{direction=0,target=null}={}) {
  if (over(s)) return s
  const r={...s,tick:s.tick+1}
  const reach=half(s)
  const move=target==null ? direction*7 : clamp(target-s.pad,-9,9)
  r.pad=clamp(s.pad+move,rail+reach,480-rail-reach)
  r.x+=r.vx
  r.y+=r.vy
  if (r.x<rail || r.x>480-rail) {
    r.x=clamp(r.x,rail,480-rail)
    r.vx=-r.vx
  }
  if (r.y<55) { r.y=55; r.vy=-r.vy }
  if ((s.y<arc)!==(r.y<arc) && Math.abs(r.x-hoop(r))<34) {
    r.score+=4
    r.spark=r.tick
  }
  if (r.y>=line && s.y<line && Math.abs(r.x-r.pad)<=reach+6) {
    const slice=clamp((r.x-r.pad)/reach,-1,1)
    r.vx=clamp(slice*3.9+move*.15,-4.75,4.75)
    r.vy=-Math.min(6,speed+(++r.returns)*.23)
    r.y=line
    r.score+=Math.min(5,++r.chain)
  }
  if (r.y>=355) {
    r.lives--
    r.chain=0
    r.x=r.pad
    r.y=line-15
    r.vy=-speed
    r.vx=r.x>240 ? -1.6 : 1.6
  }
  return r
}

export function snapshot(s,paused) {
  return JSON.stringify([1,s.seed,s.tick,Math.round(s.x),Math.round(s.y),Math.round(s.pad),
    s.score,s.lives,s.returns,s.chain,s.spark,Number(paused)])
}
// Only the socket which acquired the current lease holds this state. It is
// serialized in its private Durable Object attachment, never in a fixture.
export function startTurn(room,now) {
  return {until:room.until,round:room.round,start:now,last:now,eligible:true,
    paused:false,state:serve(17+Math.floor(room.round/2))}
}
export function ownsTurn(turn,room,id,now) {
  return !!turn&&!!room&&room.turn===id&&now<room.until&&
    turn.until===room.until&&turn.round===room.round
}

// Negative codes -3,-2,-1 represent left, neutral, right. Nonnegative
// codes represent a target paddle coordinate on the 480px court.
export const controlCode=input=>input.target??((input.direction||0)-2)
export function applyBatch(turn,room,id,packet,now) {
  if(!packet||typeof packet!=='object'||!Number.isFinite(now)||!ownsTurn(turn,room,id,now)||packet.until!==room.until||
      packet.tick!==turn.state.tick||typeof packet.paused!=='boolean'||
      typeof packet.share!=='boolean'||!Array.isArray(packet.controls)||
      packet.controls.length>15||(!packet.controls.length&&packet.paused===turn.paused))return null
  const elapsed=now-turn.start, total=turn.state.tick+packet.controls.length
  const lag=elapsed-total*1000/60
  if(now<turn.last||lag< -250)return null
  let state=turn.state
  for(const code of packet.controls){
    if(!Number.isInteger(code)||code< -3||code>480||over(state)) return null
    state=advance(state,code<0?{direction:code+2}:{target:code})
  }
  return {...turn,last:now,state,paused:packet.paused,
    eligible:turn.eligible&&packet.share&&!packet.paused&&now-turn.last<=1250&&lag<=1250}
}

// The caller validates the proposed side/round transition using rallyTurn.
// Rebuild both scores from server values even for clients missing the stream.
export function finishTurn(turn,room,player,user,now) {
  const playerId=player?.id
  const held=ownsTurn(turn,room,playerId,now)
  const points=held?turn.state.score:0
  const value={a:room.a,b:room.b,side:room.side==='a'?'b':'a',round:room.round+1,turn:'',until:0}
  value[room.side]+=points
  const ranked=held&&turn.eligible&&over(turn.state)&&now-turn.last<=1250&&
    playerId===user&&/^u-[a-f0-9]{32}$/.test(user)
  return {value,best:ranked?{actor:user,name:player?.name??'',points,at:now}:null}
}

const order='points DESC, at ASC, actor ASC'
export function openScores(sql) {
  sql.exec('CREATE TABLE IF NOT EXISTS rally_best_v1(actor TEXT PRIMARY KEY, name TEXT NOT NULL, points INTEGER NOT NULL, at INTEGER NOT NULL)')
  return {
    // Called inside the same transaction as turn release and its durable event.
    credit({actor,name,points,at}) {
      sql.exec('INSERT INTO rally_best_v1(actor,name,points,at) VALUES(?,?,?,?) ON CONFLICT(actor) DO UPDATE SET name=excluded.name, points=excluded.points, at=excluded.at WHERE excluded.points>rally_best_v1.points',actor,name,points,at)
      sql.exec('DELETE FROM rally_best_v1 WHERE actor NOT IN (SELECT actor FROM rally_best_v1 ORDER BY '+order+' LIMIT 10)')
    },
    withdraw(actor) {
      sql.exec('DELETE FROM rally_best_v1 WHERE actor=?',actor)
      return this.read()
    },
    has(actor) {
      return !!actor&&[...sql.exec('SELECT 1 FROM rally_best_v1 WHERE actor=?',actor)].length>0
    },
    read(){
      // DO simulation enforces legal controls within timing budget, not anti-bot proof (#27700);
      // durable bests can outlive evicted input events (see super/scores.md).
      // Preserve exact 4-key room-projection wire shape `{ name, points, at, tag }` for ranked-socket.mjs.
      return [...sql.exec('SELECT name,points,at,substr(actor,-6) AS tag FROM rally_best_v1 ORDER BY '+order+' LIMIT 10')]
    }
  }
}

export function streamTurn(api,room,share) {
  let tick=0, controls=[],paused=false
  function send(pausing=paused) {
    if(!controls.length&&paused===pausing)return
    paused=pausing
    const ok=api.rallyInput?.({until:room.until,tick,controls,paused,share})
    tick+=controls.length
    controls=[]
    return ok
  }
  return {
    frame(input) {controls.push(controlCode(input));if(controls.length===15)send()},
    pause:send,
    flush:()=>send(),
    pending:()=>controls.length,
    isPaused:()=>paused,
    reset() {controls=[];paused=false}
  }
}
