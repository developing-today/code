// One collision model for both touch and keyboard. Footprints stay in world pixels.
export const gap=(p,o)=>Math.hypot(Math.max(0,Math.abs(p.x-o.x)-o.w/2),Math.max(0,Math.abs(p.y-o.y)-o.h/2))
export function near(p,objects){
  let best,range=86
  for(const o of objects){
    if(!o.label||o.kind==='wall')continue
    const d=gap(p,o)
    if(d<range){range=d;best=o}
  }
  return best
}
// Only a seat's center travels with the pose. Keep collision, movement receipts
// and the standing-up point anchored to the visitor's actual footsteps.
export function chairAt(actor,objects,requested){
  let best,range=88 // also covers the touch selection radius
  for(const o of objects){
    if(o.kind!=='chair')continue
    // A legacy pose has no seat field. Only then infer the closest chair.
    if(requested!==undefined&&(requested?.x!==o.x||requested?.y!==o.y))continue
    const d=gap(actor,o)
    if(d<range){range=d;best=o}
  }
  return best
}
export function movement(p,api){
  let air=0,fall=0,seated=null,perch=null,jumpingFast=false
  function jump(fast){
    if(air||fall||seated)return
    air=.54;perch=null;jumpingFast=fast;api.sound('jump')
  }
  function sit(o){
    if(seated){stand();return}
    if(air||fall||o?.kind!=='chair'||!(gap(p,o)<88))return
    seated=o;perch=null;p.moving=false;p.emote='sit'
    p.seat={x:o.x,y:o.y}
  }
  function stand(){
    if(!seated)return
    p.emote='';delete p.seat;seated=null
  }
  function trip(){
    // An impact ends the jump. Never resume a half-finished arc on recovery.
    air=0;fall=.72;perch=null
    p.jump=0;p.moving=false;p.emote='fall'
    api.sound('click')
  }
  function step(dt,input,objects){
    if(fall>0){fall=Math.max(0,fall-dt);if(!fall)p.emote='';return}
    const buzz=p.drunk||0
    let x=input.x+Math.sin(performance.now()/250)*buzz*.28,y=input.y+Math.cos(performance.now()/360)*buzz*.17
    if(seated){
      // A server correction can move the anchor away from the old seat.
      if(!input.x&&!input.y&&gap(p,seated)<88)return
      stand()
    }
    const length=Math.max(1,Math.hypot(x,y)), speed=(input.fast?278:155)*dt/length
    const airborne=air>0
    air=Math.max(0,air-dt)
    p.jump=air?Math.sin(air/.54*Math.PI)*58:0
    const oldX=p.x,oldY=p.y
    for(const [axis,delta] of [['x',x*speed],['y',y*speed]]){
      const q={x:p.x,y:p.y};q[axis]+=delta
      if(q.y<220&&(q.x< -524||q.x>1088*2147483647||q.y< -896*2147483647||q.y>195&&Math.abs(q.x)>49))continue
      if(q.y>=220&&((q.x<=-60&&q.y<=1852&&api.read("arcade",false))||(q.x>=1888&&q.y<=1312&&api.read("den",false))))continue
      if(q.y>=220&&(q.x< -1440||q.x>3052||q.y>5316))continue
      let blocked=false
      for(const o of objects){
        if(!o.solid||gap(q,o)>=10)continue
        const inside=gap(p,o)<10
        if(o.kind==='chair'&&(inside||p.jump>18))continue
        if(['rail','gate'].includes(o.kind)){
          if(inside||jumpingFast&&input.fast&&p.jump>32)continue
          if(air&&input.fast&&Math.abs(delta)>0)return trip()
        }
        if(!inside || gap(q,o)<=gap(p,o)){blocked=true;break}
      }
      if(!blocked)p[axis]=q[axis]
    }
    p.moving=Math.hypot(p.x-oldX,p.y-oldY)>.05
    if(p.moving&&Math.abs(x)>.15)p.face=Math.sign(x)
    // Resolve balance once per landing, on the first actual movement.
    // A held direction or drink-induced sway can be moving on touchdown.
    if(airborne&&!air)perch=objects.find(o=>o.solid&&o.kind==='chair'&&gap(p,o)<10)
    if(perch&&p.moving){
      perch=null
      if(Math.random()<.8+buzz*.2)trip()
    }
  }
  return {step,jump,sit,stand,seat:()=>seated}
}
export function createTapWalk(p){
  let target=null,stuckTime=0,lastX=p.x,lastY=p.y
  function cancel(){target=null;stuckTime=0}
  function set(pos,object=null,onArrive=null){
    if(!pos||!Number.isFinite(pos.x)||!Number.isFinite(pos.y)){cancel();return false}
    target={x:pos.x,y:pos.y,object,onArrive}
    stuckTime=0;lastX=p.x;lastY=p.y
    return true
  }
  function steer(dt,manual){
    if(!target)return manual
    if(Math.abs(manual.x)>.05||Math.abs(manual.y)>.05){cancel();return manual}
    const arrived=target.object
      ? gap(p,target.object)<76
      : Math.hypot(target.x-p.x,target.y-p.y)<=14
    if(arrived){
      const done=target
      cancel()
      done.onArrive?.(done.object)
      return {x:0,y:0,fast:false}
    }
    const dx=target.x-p.x,dy=target.y-p.y,dist=Math.hypot(dx,dy)
    return {x:dx/dist,y:dy/dist,fast:false}
  }
  function afterStep(dt,moved){
    if(!target)return
    const delta=Math.hypot(p.x-lastX,p.y-lastY)
    lastX=p.x;lastY=p.y
    if(!moved||delta<.25){
      stuckTime+=dt
      if(stuckTime>=.14)cancel()
    }else stuckTime=0
  }
  return {set,cancel,steer,afterStep,target:()=>target}
}
export function catalog(listings){
  const first='rally driftline aurora-reach sky-courier asteroids comet-rally cave-copter bricks brass-darts artillery-wind checkers chess backgammon bridge battleship crank-castle burrow-bell dockyard-dash domino-topple falling-sand-lab garden freecell connect-four ant-colony-sim'.split(' ')
  const items=new Map([['rally',{id:'rally',title:'Rally'}]])
  for(const o of listings){
    if(o.namespace==='id'&&!o.hidden&&o.id!=='rally'&&o.id!=='super'&&/^\/try\/(?:(?:player|reach|live|haven|realms|sprites|services|platforms|tables|crew|signal|flight|graph|peers)\/|#[a-z0-9-]+$|$)/.test(o.launch))
      items.set(o.id,{id:o.id,title:o.title,launch:o.launch})
  }
  if(items.size===1)for(const id of first.slice(1)){
    const place={driftline:'live','aurora-reach':'reach','sky-courier':'haven'}[id]
    items.set(id,{id,title:id.replaceAll('-',' '),launch:place?'/try/'+place+'/':'/try/player/?app='+id})
  }
  return [...new Set([...first,...items.keys()])].map(id=>items.get(id)).filter(Boolean)
}
