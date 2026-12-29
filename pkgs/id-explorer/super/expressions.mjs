// The pose message carries only the action ID. Never send animation frames.
import {ACTION_CATALOG,computeActionFrame,isValidAction} from './avatars/actions.mjs'

export const gestures=['wave','dance','dance_rave','cheer','tip_hat','shrug','sleep']
export const stickers=['♥','★','☕','♫','⚽','🥂','✦']
export const choices=[
  ...gestures.map(id=>[id,id==='wave'||id==='dance'?id:ACTION_CATALOG[id].label]),
  ...stickers.map(id=>[id,id])
]
export function duration(id){
  if(gestures.includes(id))return ACTION_CATALOG[id].durationMs??0
  return id==='trophy'?5500:4000
}
export function interrupt(id,moving,jumping){
  if(!gestures.includes(id))return false
  const a=ACTION_CATALOG[id]
  return !!((moving&&a.interruptOnMove)||(jumping&&a.interruptOnJump))
}

// Remote poses are fresh objects after each broadcast. Track starts by ID,
// using the room beat for synchronized dances and elapsed time for waves.
export function poseClock(){
  const active=new Map()
  return (id,action,now,still=false)=>{
    if(!isValidAction(action)){active.delete(id);return null}
    let state=active.get(id)
    if(!state||state.actionId!==action){
      if(active.size>=256)active.delete(active.keys().next().value)
      state={actionId:action,startedAtMs:now}
      active.set(id,state)
    }
    return computeActionFrame(state,now,{reducedMotion:still})
  }
}

// Newest first. Allow neighboring labels to take precedence over older lines.
// Bound both the number of speakers and the number of messages per speaker.
export function speech(){
  const active=new Map(),empty=[]
  function lines(id,now){
    const list=active.get(id)
    if(!list)return empty
    while(list.length&&list.at(-1).until<=now)list.pop()
    if(!list.length)active.delete(id)
    return list
  }
  function push(id,text,now){
    const previous=lines(id,now)
    active.delete(id)
    if(active.size>=128)active.delete(active.keys().next().value)
    active.set(id,[{text,until:now+6200},...previous.slice(0,2)])
  }
  return {push,lines,delete:id=>active.delete(id)}
}
