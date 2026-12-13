import {defineLane} from "../live/lanes.mjs";
import {cell,delta,maskOf,sector} from "./protocol.mjs";

export const hz=240;
const unit=256, edge=63*unit;
const clamp=(x,lo,hi)=>x<lo?lo:x>hi?hi:x;
const approach=(v,target,amount)=>v+clamp(target-v,-amount,amount);
const speed=(d,v)=>d===0 ? 0 : approach(v,clamp(d,-16,16),Math.sign(d)===Math.sign(v)?1:2);
export const steerTo=(x,y)=>5+(x&63)+64*(y&63);

// A tap just west of x=0 is represented by x=4095 on the wrapped chart.
// Measure relative to the sector before clamping to its boundary.
export function sprintTarget(p,x,y) {
  return {x:p.x0+clamp(delta(x,p.x0),0,63),y:p.y0+clamp(delta(y,p.y0),0,63)};
}

export function pilot(x,y,h=1) {
  if(!cell(x) || !cell(y) || !Number.isInteger(h) || h<0 || h>3) throw new RangeError("Invalid start");
  return {x,y,h,x0:x&~63,y0:y&~63,u:(x&63)*unit,v:(y&63)*unit,dx:0,dy:0,
    mask:maskOf(x,y),ticks:0};
}

// Integer subcells. A tap target is a local sector cell, never authority
// to warp. Resolve every crossing even when a slow frame spans several cells.
export function advancePilot(p,command,steps) {
  if(!Number.isInteger(command) || command<0 || command>4100 ||
     !Number.isInteger(steps) || steps<1 || steps>100) throw new RangeError("Invalid sample");
  const auto=command>=5;
  const tx=((command-5)&63)*unit, ty=((command-5)>>6)*unit;
  const ax=command===2?16:command===4?-16:0, ay=command===3?16:command===1?-16:0;
  for(let i=0;i<steps && p.mask!==65535;i++) {
    const x=auto ? tx-p.u : ax, y=auto ? ty-p.v : ay;
    p.dx=speed(x,p.dx);
    p.dy=speed(y,p.dy);
    if(auto && Math.abs(x)<=16) p.dx=x;
    if(auto && Math.abs(y)<=16) p.dy=y;
    if(p.dx || p.dy) p.h=Math.abs(p.dx)>=Math.abs(p.dy) ? p.dx>0?1:3 : p.dy>0?2:0;
    p.u=clamp(p.u+p.dx,0,edge);
    p.v=clamp(p.v+p.dy,0,edge);
    p.x=p.x0+((p.u+128)>>8);
    p.y=p.y0+((p.v+128)>>8);
    p.mask|=maskOf(p.x,p.y);
    p.ticks++;
  }
  return p;
}

export const sprint=defineLane({
  id:"reach.sprint.1",hz,duration:60*hz,limit:4100,source:"controls",
  init(z) {
    if(!cell(z)) throw new RangeError("Invalid sector");
    return pilot(64*(z%64)+4,64*(z>>6)+8);
  },
  apply(p,command,steps) {
    const before=p.ticks;
    advancePilot(p,command,steps);
    return p.ticks-before;
  },
  done:p=>p.mask===65535,
  read:p=>[p.u,p.v,p.dx,p.dy,p.h,p.mask,p.ticks,p.x0,p.y0],
});
export const countLights=mask=>mask.toString(2).replaceAll("0","").length;
export function nextGate(p,crew) {
  let best,cost=Infinity;
  for(let i=0;i<16;i++) {
    if(p.mask&(1<<i)) continue;
    const x=p.x0+8+(i%4)*16, y=p.y0+8+(i>>2)*16;
    const score=(x-p.x)**2+(y-p.y)**2+((crew&(1<<i))?8192:0);
    if(score<cost) { best={x,y}; cost=score; }
  }
  return best;
}

// Play a checked copy in isolation. No callbacks to the live water, guest,
// durable saves, account or crew. A ghost may only appear in its own sector.
export function ghost(file,z) {
  const verified=sprint.verify(file);
  if(sector(verified.state.x,verified.state.y)!==z) return null;
  const {seed,runs,tick}=verified.receipt();
  const lane=sprint.open(seed);
  let i=0,remaining=runs[1];
  return at=>{
    while(lane.tick<Math.min(tick,at)) {
      const n=Math.min(100,at-lane.tick,remaining);
      lane.step(runs[i],n);
      remaining-=n;
      if(!remaining) { i+=2;remaining=runs[i+1]; }
    }
    return lane.state;
  };
}
