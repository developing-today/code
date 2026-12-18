// Called after the Worker has validated the request shape, revision and reach.
// Keep one implementation of the game rules across the browser and the server.
import {chessStart,legal,move,place,rack,shoot} from './backroom.mjs'

const pair=(a,b)=>a===b||!!(a&&b&&a[0]===b[0]&&a[1]===b[1])
const sameBalls=(a,b)=>a.every((point,i)=>pair(point,b[i]))

function chess(previous,next) {
  const state=previous??chessStart()
  const matches=s=>next.board===s.board&&next.turn===s.turn&&next.flipped===s.flipped&&
    next.ep===s.ep&&next.rights===s.rights&&(next.last===undefined||pair(next.last,s.last))
  if(next.flipped!==state.flipped) {
    const flipped={...state,flipped:!state.flipped}
    return matches(flipped)?flipped:null
  }
  const fresh={...chessStart(),flipped:state.flipped}
  if(matches(fresh))return fresh
  if(next.turn===state.turn)return null
  for(const candidate of legal(state)) {
    if(next.last&&(candidate.from!==next.last[0]||candidate.to!==next.last[1]))continue
    const result=move(state,candidate)
    if(matches(result))return result
  }
  return null
}

function pool(previous,next) {
  const from=previous?.balls??rack().balls
  if(next.id&&next.id===previous?.id)return null
  if(next.shot) {
    const {angle,power}=next.shot
    if(next.racked||!from[0]||!Number.isFinite(angle)||!(power>0&&power<=1)||
       !sameBalls(from,next.shot.from))return null
    const balls=shoot(from,angle,power).at(-1)
    const result={...next,balls,shot:{from,angle,power}}
    // Existing clients suppress their own ID. Always deliver a correction
    // even if the browser uses an older solver or different trig rounding.
    if(!sameBalls(balls,next.balls))delete result.id
    return result
  }
  const initial=rack()
  if(sameBalls(initial.balls,next.balls))return {...next,...initial}
  if(next.racked)return null
  // The existing manual editor sends a layout with no operation marker.
  // It can move or restore one ball at a time, never pocket or swap balls.
  const n=from.findIndex((point,i)=>!pair(point,next.balls[i]))
  if(n<0)return {...next,balls:from}
  const point=next.balls[n]
  if(!point)return null
  const balls=place(from,n,...point)
  return sameBalls(balls,next.balls)?{...next,balls}:null
}

export function tableTransition(key,previous,next) {
  if(key==='chess')return chess(previous,next)
  if(key==='pool')return pool(previous,next)
  return null
}
