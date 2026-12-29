export const events={
  'summit-circuit':['Summit Circuit','Beat five drivers to the mountain pass. Slip past traffic and hold Boost on the straights.','Boost'],
  'powder-gates':['Powder Gates','Carve through the blue flags. Each missed gate costs 3 seconds. Tuck for speed.','Tuck'],
  windward:['Windward','Sail between the buoys. Steer across the wind and trim the sail as the wind shifts.','Trim'],
  'skyline-roll':['Skyline Roll','Balance on the elevated track. Jump the striped gaps and land on the road.','Jump']
}
export const clip=(a,l,h)=>Math.max(l,Math.min(h,a))
export function race(id,stage=1){
  const boat=id==='windward',ski=id==='powder-gates',ball=id==='skyline-roll',car=!boat&&!ski&&!ball
  const length=1100+stage*280,limit=car?52:ski?38:boat?29:35
  const gates=Array.from({length:14+stage*3},(_,i)=>({z:(i+1)*length/(15+stage*3),x:.54*Math.sin(i*1.83+stage),hit:null}))
  const rivals=Array.from({length:5},(_,i)=>({z:24+24*i,x:0,speed:27+i*2.2+stage*1.6,i}))
  return {id,stage,boat,ski,ball,car,limit,length,gates,rivals,z:0,x:0,vx:0,v:0,t:0,penalty:0,
    hits:0,energy:1,jump:0,vy:0,prev:false,wind:0,tilt:0,shield:0,notice:'',until:0,finished:false}
}
export function bend(s,z){
  const a=z/95+s.stage
  return (.74*Math.sin(a)+.38*Math.cos(1.47*a))*(s.stage+2)/4
}
export function result(s){
  const rank=1+s.rivals.filter(r=>r.z>=s.length).length
  const time=s.t+s.penalty
  const target=s.length/s.limit*(s.boat?1.58:1.34)+4
  const stars=s.car?(rank===1?3:rank<=3?2:1):(time<target&&s.hits>=s.gates.length-2?3:time<target+12?2:1)
  return {rank,time,target,stars,hits:s.hits,stage:s.stage}
}
export function step(s,dt,axis,action,brake){
  if(s.finished)return
  s.t+=dt
  const say=text=>{s.notice=text;s.until=s.t+.85}
  const old=s.z
  const steer=clip(axis,-1,1)
  s.wind=.66*Math.sin(s.z/83+s.stage)
  s.tilt+=(steer-s.tilt)*Math.min(1,dt*(s.boat?2.7:8))
  const boost=s.car&&action&&s.energy>0
  s.energy=clip(s.energy+dt*(boost?-.24:action?0:.09),0,1)
  if(s.ball&&action&&!s.prev&&s.jump===0)s.vy=6.5
  s.prev=action
  s.vy-=dt*16
  s.jump=Math.max(0,s.jump+s.vy*dt)
  if(!s.jump)s.vy=0
  const trim=s.boat?clip(1-Math.abs(s.tilt-s.wind)*.45,.35,1):1
  const max=s.limit*(boost?1.33:s.ski&&action?1.22:s.boat?(.46+.54*trim)*(action?1.12:.85):1)
  const goal=brake?max*.38:max*(Math.abs(s.x)>.96&&!s.boat ? .49 : 1)
  s.v+=(goal-s.v)*dt*(brake?3:1.3)
  const force=bend(s,s.z)*(s.v/s.limit)**2
  const target=s.tilt*(s.ski&&action?1.3:2.05)-(s.boat?s.wind*.53:force*.75)
  s.vx+=(target-s.vx)*dt*(s.ball?3:s.boat?3.7:8)
  s.x+=s.vx*dt
  s.z+=s.v*dt
  s.shield=Math.max(0,s.shield-dt)
  const fall=()=>{
    s.v*=.38;s.penalty+=2;s.shield=1;s.x=0;s.vx=0;s.jump=0;s.vy=0;say('Recovery  +2 s')
  }
  if(Math.abs(s.x)>1.06){
    if(s.ball)fall()
    else {s.x=Math.sign(s.x)*1.06;s.vx*=.15;s.v*=.988}
  }
  for(const g of s.gates){
    if(old<g.z&&s.z>=g.z){
      g.hit=s.ball?s.jump>.24:Math.abs(s.x-g.x)<.36
      if(g.hit){
        s.hits++
        if(s.car){s.energy=Math.min(1,s.energy+.18);say('Charge +18%')}
        else say(s.ball?'Clean jump':'Gate cleared')
      }else if(s.ball){if(!s.shield)fall()}
      else if(!s.car){s.penalty+=3;say('Missed gate  +3 s')}
    }
  }
  if(s.car)for(const r of s.rivals){
    r.z+=r.speed*dt;r.x=.62*Math.sin(r.i*2.3+r.z/156)
    if(!s.shield&&Math.abs(r.x-s.x)<.29&&Math.abs(r.z-s.z)<4){
      s.v*=.48;s.shield=1.2;say('Contact')
    }
  }
  s.finished=s.z>=s.length
}
