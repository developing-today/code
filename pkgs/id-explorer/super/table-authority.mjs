// Called after the Worker has validated the request shape, revision and reach.
// Keep one implementation of the game rules across the browser and the server.
import {
  chessStart,legal,move,place,rack,shoot,
  checkersStart,checkersLegal,checkersMove,
  isDualTable,normalizeTable
} from './backroom.mjs'

const pair=(a,b)=>a===b||!!(a&&b&&a[0]===b[0]&&a[1]===b[1])
const nearPair=(a,b,tol)=>a===b||!!(a&&b&&Math.hypot(a[0]-b[0],a[1]-b[1])<tol)
const finitePair=p=>Array.isArray(p)&&p.length===2&&Number.isFinite(p[0])&&Number.isFinite(p[1])
const sameBalls=(a,b)=>Array.isArray(a)&&Array.isArray(b)&&a.length===b.length&&
  a.every((point,i)=>pair(point,b[i]))
const ballsWithin=(a,b,tol)=>Array.isArray(a)&&Array.isArray(b)&&a.length===b.length&&
  a.every((point,i)=>nearPair(point,b[i],tol))

const chessMatches=(next,s)=>next.board===s.board&&next.turn===s.turn&&
  !!next.flipped===!!s.flipped&&next.ep===s.ep&&next.rights===s.rights&&
  (next.last===undefined||pair(next.last,s.last))

const sameChess=(a,b)=>!!a&&!!b&&a.board===b.board&&a.turn===b.turn&&
  !!a.flipped===!!b.flipped&&a.ep===b.ep&&a.rights===b.rights

const checkersMatches=(next,s)=>next.board===s.board&&next.turn===s.turn&&
  (next.chain??-1)===(s.chain??-1)&&(next.last===undefined||pair(next.last,s.last))

const sameCheckers=(a,b)=>!!a&&!!b&&a.board===b.board&&a.turn===b.turn&&
  (a.chain??-1)===(b.chain??-1)

function legacyChess(previous,next) {
  const state=previous??chessStart()
  if(next.flipped!==state.flipped) {
    const flipped={...state,flipped:!state.flipped}
    return chessMatches(next,flipped)?flipped:null
  }
  const fresh={...chessStart(),flipped:state.flipped}
  if(chessMatches(next,fresh))return fresh
  if(next.turn===state.turn)return null
  for(const candidate of legal(state)) {
    if(next.last&&(candidate.from!==next.last[0]||candidate.to!==next.last[1]))continue
    const result=move(state,candidate)
    if(chessMatches(next,result))return result
  }
  return null
}

function validChessMove(prev,next) {
  if(next.turn===prev.turn)return null
  for(const candidate of legal(prev)) {
    if(next.last&&(candidate.from!==next.last[0]||candidate.to!==next.last[1]))continue
    const result=move(prev,candidate)
    if(chessMatches(next,result))return result
  }
  return null
}

function validCheckersMove(prev,next) {
  for(const candidate of checkersLegal(prev)) {
    if(next.last&&(candidate.from!==next.last[0]||candidate.to!==next.last[1]))continue
    const result=checkersMove(prev,candidate)
    if(checkersMatches(next,result))return result
  }
  return null
}

function sameHistoryEntry(a,b) {
  if(!a||!b||typeof a!=='object'||typeof b!=='object')return false
  const am=a.move??null,bm=b.move??null
  const moveEq=am===bm||(Array.isArray(am)&&Array.isArray(bm)&&am.length===bm.length&&am.every((v,i)=>v===bm[i]))
  return a.actor===b.actor&&a.at===b.at&&a.kind===b.kind&&a.mode===b.mode&&moveEq
}

function historyMatches(prevHistory,nextHistory,expectedKind,expectedMode) {
  if(nextHistory===undefined)return true
  if(!Array.isArray(nextHistory))return false
  const prev=Array.isArray(prevHistory)?prevHistory:[]
  if(nextHistory.length===0)return prev.length===0
  const last=nextHistory.at(-1)
  if(!last||typeof last!=='object'||last.kind!==expectedKind||last.mode!==expectedMode)return false
  if(nextHistory.length!==prev.length+1)return false
  for(let i=0;i<prev.length;i++) {
    if(!sameHistoryEntry(prev[i],nextHistory[i]))return false
  }
  return true
}

function nextDualHistory(prevHistory,clientHistory,kind,mode,move,meta) {
  const prev=Array.isArray(prevHistory)?prevHistory:[]
  if(meta&&typeof meta==='object'&&typeof meta.actor==='string'&&Number.isFinite(meta.at)) {
    return [...prev,{actor:meta.actor,at:meta.at,kind,mode,move:Array.isArray(move)?[move[0],move[1]]:null}]
  }
  if(!historyMatches(prev,clientHistory,kind,mode))return null
  return clientHistory===undefined?prev:clientHistory
}

function dualChess(previous,next,meta) {
  if(!isDualTable(next))return null
  const prev=normalizeTable(previous)
  if(next.mode!==prev.mode) {
    if(!sameChess(next.chess,prev.chess)||!sameCheckers(next.checkers,prev.checkers))return null
    const history=nextDualHistory(prev.history,next.history,'flip',next.mode,null,meta)
    if(!history)return null
    return {mode:next.mode,chess:prev.chess,checkers:prev.checkers,history}
  }
  if(next.mode==='chess') {
    if(!sameCheckers(next.checkers,prev.checkers))return null
    const fresh={...chessStart(),flipped:prev.chess.flipped}
    if(chessMatches(next.chess,fresh)) {
      const history=nextDualHistory(prev.history,next.history,'reset','chess',null,meta)
      if(!history)return null
      return {mode:'chess',chess:fresh,checkers:prev.checkers,history}
    }
    const moved=validChessMove(prev.chess,next.chess)
    if(!moved)return null
    const history=nextDualHistory(prev.history,next.history,'move','chess',moved.last??null,meta)
    if(!history)return null
    return {mode:'chess',chess:moved,checkers:prev.checkers,history}
  }
  if(!sameChess(next.chess,prev.chess))return null
  const fresh=checkersStart()
  if(checkersMatches(next.checkers,fresh)) {
    const history=nextDualHistory(prev.history,next.history,'reset','checkers',null,meta)
    if(!history)return null
    return {mode:'checkers',chess:prev.chess,checkers:fresh,history}
  }
  const moved=validCheckersMove(prev.checkers,next.checkers)
  if(!moved)return null
  const history=nextDualHistory(prev.history,next.history,'move','checkers',moved.last??null,meta)
  if(!history)return null
  return {mode:'checkers',chess:prev.chess,checkers:moved,history}
}

function chess(previous,next,meta) {
  if(!next||typeof next!=='object')return null
  if(next.mode!==undefined||next.chess!==undefined||next.checkers!==undefined) {
    return dualChess(previous,next,meta)
  }
  if(isDualTable(previous)) {
    if(previous.mode!=='chess')return null
    const updated=legacyChess(previous.chess,next)
    if(!updated)return null
    const fresh={...chessStart(),flipped:previous.chess.flipped}
    const kind=!!updated.flipped!==!!previous.chess.flipped?'flip':
      chessMatches(updated,fresh)?'reset':'move'
    const movePair=kind==='move'?(updated.last??null):null
    const history=nextDualHistory(previous.history,next.history,kind,'chess',movePair,meta)
    if(!history)return null
    return {mode:'chess',chess:updated,checkers:previous.checkers,history}
  }
  return legacyChess(previous,next)
}

function pool(previous,next) {
  if(!next||typeof next!=='object')return null
  const from=previous?.balls??rack().balls
  if(next.id&&next.id===previous?.id)return null
  if(next.shot) {
    if(typeof next.shot!=='object')return null
    const {angle,power}=next.shot
    if(next.racked||!from[0]||!Number.isFinite(angle)||!(power>0&&power<=1)||
       !sameBalls(from,next.shot.from))return null
    const balls=shoot(from,angle,power).at(-1)
    const result={...next,balls,shot:{from,angle,power}}
    // Preserve the shooting client's id when rounding agrees within <0.5px
    // so its own echo does not interrupt or double-snap an active animation.
    if(!ballsWithin(balls,next.balls,0.5))delete result.id
    return result
  }
  if(!Array.isArray(next.balls)||next.balls.length!==from.length)return null
  const initial=rack()
  if(sameBalls(initial.balls,next.balls))return {...next,...initial}
  if(next.racked)return null
  // The existing manual editor sends a layout with no operation marker.
  // It can move or restore one ball at a time, never pocket or swap balls.
  const n=from.findIndex((point,i)=>!pair(point,next.balls[i]))
  if(n<0)return {...next,balls:from}
  const point=next.balls[n]
  if(!finitePair(point))return null
  const balls=place(from,n,point[0],point[1])
  return sameBalls(balls,next.balls)?{...next,balls}:null
}

export function tableTransition(key,previous,next,meta) {
  if(key==='chess')return chess(previous,next,meta)
  if(key==='pool')return pool(previous,next)
  return null
}
