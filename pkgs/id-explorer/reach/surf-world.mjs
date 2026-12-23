// Continuous 60 Hz scene. Only controls enter a replay. Contacts go to
// Roc in a stable order. A host pulse closes every sixth physics frame.
const dt=1/60;
const layouts=[
  {home:82, friends:[79,23,42], pearls:[15,73,45], hunters:[39,19],
    rocks:[3,4,18,26,36,37,52,56,57,61,63,96,97]},
  {home:93, friends:[78,41,14], pearls:[6,55,84], hunters:[38,63,13],
    rocks:[1,9,15,22,26,28,30,31,35,39,46,47,60,61,64,68,70,71,79,85,86]},
  {home:92, friends:[75,23,8], pearls:[3,49,89], hunters:[40,57,16],
    rocks:[5,6,12,13,17,20,26,30,31,35,37,46,51,54,59,60,62,66,67,73,74,80,81,96]},
];
const clamp=(v,l,h)=>Math.max(l,Math.min(h,v));
const range=(a,b)=>Math.hypot(a.x-b.x,a.y-b.y);
const center=i=>({x:i%11*100+50,y:Math.floor(i/11)*100+50});
function read(s) {
  const r=s.game.records();
  if(r.mode!=="surf") throw new Error("Wake Rush guest required");
  s.rules=r;
  for(const k of ["stage","seed","level","lap","hull","safe","score","status","tow","turbo","magnet","armor"]) s[k]=r[k];
  s.total=r.lap*9+(r.stage-1)*3+r.safe;
  s.cooldown=r.cooldown/10;
  s.remaining=r.clock/10;
  if(s.boat) s.boat.shield=r.shield/10;
}
function apply(s,cmd) {
  s.game.update(1,cmd);
  read(s);
}

// Reflections preserve navigable channels. A different rotation of the
// passengers and pearl locations gives each lap a new opening.
export function surfLayout(stage,seed=0,lap=0,level=1) {
  const map=layouts[stage-1];
  const reflect=n=>seed%2?n+10-2*(n%11):n;
  const home=center(reflect(map.home));
  const friends=map.friends.map((n,i)=>({...center(reflect(n)),kind:["fox","rabbit","bear"][(i+Math.floor(seed/2))%3],state:"free"}));
  const pearls=map.pearls.map(n=>center(reflect(n)));
  const rocks=map.rocks.map(reflect);
  const count=Math.min(map.hunters.length,(stage===1?1:2)+(level===2||lap>0?1:0));
  const enemies=map.hunters.slice(0,count).map((n,i)=>({
    ...center(reflect(n)),mode:"hunt",timer:1.9+i*1.45,duration:1.9+i*1.45,
    angle:Math.PI/2,target:{...home},phase:i,
  }));
  return {home,boat:{...home,vx:0,vy:0,angle:seed%2?0:Math.PI,dash:0,shield:0},
    enemies,friends,pearls,rocks,trail:[],bursts:[],stage,seed,lap,level};
}
// Display the exact hunt speed and warning window used by the simulation.
export function conditions(level,stage,lap) {
  const pressure=level+.34*(stage-1)+Math.min(1.6,lap*.3);
  return {pressure,speed:58+pressure*23,warning:Math.max(.52,1.04-.13*pressure)};
}
function resetBay(s) {
  read(s);
  Object.assign(s,surfLayout(s.stage,s.seed,s.lap,s.level));
  s.reefs=s.rocks.map(center);
  s.frame=0;
  s.elapsed=0;
  s.input="";
  s.start=s.game.snapshot();
  s.startScore=s.score;
  s.maxHull=s.hull;
  s.duration=s.remaining;
  s.events=[];
  return s;
}
export function createSurf(game,{level=1,seed=0}={}) {
  if(!Number.isInteger(level)||level<0||level>2||!Number.isInteger(seed)||seed<0||seed>5) throw new RangeError("Unsupported voyage");
  game.update(1,"surf "+level+" "+seed);
  return resetBay({game});
}
export function upgradeSurf(s,option) {
  const ok=s.status==="upgrade"?["turbo","armor","magnet"].includes(option):s.status==="won"&&option==="again";
  if(!ok) return false;
  apply(s,option);
  resetBay(s);
  return true;
}
export function retrySurf(s) {
  s.game.restore(s.start);
  resetBay(s);
}
export function storeSurf(s) {
  return {version:1,start:s.start,input:s.input,end:s.game.snapshot()};
}
export function surfCommand(sample) {
  const v=sample.charCodeAt(0)-0x3000;
  if(v<0||v>8191||(v&63)>62||((v>>6)&63)>62)return null;
  return {x:((v&63)-31)/31,y:(((v>>6)&63)-31)/31,dash:!!(v&4096)};
}
export function restoreSurf(game,file) {
  if(!file || file.version!==1 || typeof file.start!=="string" || file.start.length>128 ||
    !file.start.startsWith("WR1 ") || typeof file.input!=="string" || file.input.length>3240) return null;
  game.restore(file.start);
  if(game.snapshot()!==file.start) return null;
  const s=resetBay({game});
  if(s.status!=="playing" || s.tow || s.safe || s.rules.pearls || s.rules.stuns || s.rules.cooldown || s.rules.shield) return null;
  for(let i=0;i<file.input.length;i++) {
    const command=surfCommand(file.input[i]);
    if(!command||s.status!=="playing")return null;
    stepSurf(s,command);
  }
  if(game.snapshot()!==file.end || s.input!==file.input) return null;
  s.events=[];
  return s;
}

function effect(s,p,kind,label,sound) {
  s.bursts.push({x:p.x,y:p.y,kind,label,age:0});
  s.events.push(sound);
}
function steer(s,x,y,boost) {
  const b=s.boat,len=Math.hypot(x,y);
  if(len>1){x/=len;y/=len;}
  if(!b.dash && len>.025) b.angle=Math.atan2(y,x);
  if(boost && !b.dash && !s.rules.cooldown) {
    apply(s,"dash");
    b.dash=.245;
    effect(s,b,"dash","","dash");
  }
  if(b.dash>0) {
    b.vx=820*Math.cos(b.angle);
    b.vy=820*Math.sin(b.angle);
    b.dash=Math.max(0,b.dash-dt);
    if(!b.dash) {b.vx*=.44;b.vy*=.44;}
  } else {
    // Exponential response gives instant steering and a short braking wake.
    const max=295-11*s.tow, gain=len>.025?.18:.24;
    b.vx+=(x*max-b.vx)*gain;
    b.vy+=(y*max-b.vy)*gain;
  }
  // Separate axes so a grazing boat slides along the coast. Even a
  // full-speed dash travels less than 14 units per simulation step.
  for(const axis of ["x","y"]) {
    const other=axis==="x"?"y":"x",v=axis==="x"?"vx":"vy";
    const want=b[axis]+b[v]*dt;
    b[axis]=clamp(want,30,axis==="x"?1070:870);
    for(const rock of s.reefs) {
      if(Math.abs(b[other]-rock[other])>=72 || Math.abs(b[axis]-rock[axis])>=72) continue;
      b[axis]=rock[axis]+(b[axis]>rock[axis]?72:-72);
    }
    if(b[axis]!==want) b[v]=0;
  }
  s.trail.unshift({x:b.x,y:b.y});
  if(s.trail.length>90)s.trail.pop();
}
function phase(e,mode,seconds) {
  e.mode=mode;e.timer=seconds;e.duration=seconds;
}
function hunt(s,e) {
  const b=s.boat,{pressure,speed,warning}=conditions(s.level,s.stage,s.lap);
  e.timer=Math.max(0,e.timer-dt);
  if(e.mode==="stunned") {
    if(!e.timer) phase(e,"hunt",1.55);
    return;
  }
  if(e.mode==="hunt") {
    // Hunters swim under reefs. The second flanks the player's wake.
    const dx=b.x-e.x+(e.phase===1?b.vx*.30:0),dy=b.y-e.y+(e.phase===1?b.vy*.30:0);
    e.angle=Math.atan2(dy,dx);
    e.x=clamp(e.x+Math.cos(e.angle)*speed*dt,32,1068);
    e.y=clamp(e.y+Math.sin(e.angle)*speed*dt,32,868);
    if(!e.timer) {
      const lead=Math.min(.22,.055*pressure);
      e.angle=Math.atan2(b.y+b.vy*lead-e.y,b.x+b.vx*lead-e.x);
      const reach=Math.min(560,range(e,b)+120);
      e.target={x:clamp(e.x+reach*Math.cos(e.angle),32,1068),y:clamp(e.y+reach*Math.sin(e.angle),32,868)};
      e.angle=Math.atan2(e.target.y-e.y,e.target.x-e.x);
      phase(e,"aim",warning);
      s.events.push("aim");
    }
  } else if(e.mode==="aim") {
    if(!e.timer) phase(e,"charge",Math.max(.08,range(e,e.target)/(530+pressure*48)));
  } else {
    const frac=dt/(e.timer+dt);
    e.x+=(e.target.x-e.x)*frac;e.y+=(e.target.y-e.y)*frac;
    if(!e.timer) phase(e,"hunt",Math.max(1.1,2.65-pressure*.27));
  }
  if(range(b,e)>72) return;
  if(b.dash>0) {
    const prev=s.score;
    apply(s,"stun");
    phase(e,"stunned",2.1);
    effect(s,e,"stun",s.score>prev?"STUN +40":"STUN","star");
  } else if(!s.rules.shield && range(b,s.home)>92) {
    apply(s,"hit");
    b.vx*=.38;b.vy*=.38;
    phase(e,"stunned",1.3);
    effect(s,b,"hit","−1 ♥","hurt");
  }
}
function collect(s) {
  const b=s.boat;
  for(const f of s.friends) {
    if(f.state==="free" && range(b,f)<=70+22*s.magnet) {
      apply(s,"pickup");
      f.state="tow";f.order=s.tow;
      effect(s,f,"tow",["","IN TOW","DOUBLE","TRIPLE"][s.tow],f.kind);
    }
  }
  // The order aboard determines the rope. Follow the path rather than
  // cutting across islands when the player makes a sharp turn.
  s.friends.sort((a,b)=>(a.order||4)-(b.order||4));
  let tail=b;
  for(const f of s.friends) if(f.state==="tow") {
    const dist=range(tail,f);
    if(dist>79) {
      const follow=s.trail[Math.min(s.trail.length-1,Math.round(f.order*17))];
      const t=Math.min(1,(dist-79)/dist);
      f.x+=(tail.x-f.x)*t+(follow.x-f.x)*.05;
      f.y+=(tail.y-f.y)*t+(follow.y-f.y)*.05;
    }
    tail=f;
  }
  for(let i=s.pearls.length-1;i>=0;i--) if(range(b,s.pearls[i])<=60+30*s.magnet) {
    const [p]=s.pearls.splice(i,1);
    apply(s,"pearl");
    effect(s,p,"pearl","+80  +2s","star");
  }
  if(s.tow && range(b,s.home)<=92) {
    const prev=s.score;
    apply(s,"dock");
    for(const f of s.friends) if(f.state==="tow") {f.state="safe";f.order=0;}
    effect(s,s.home,"dock","SAFE +"+(s.score-prev),"win");
  }
}
export function stepSurf(s,{x=0,y=0,dash=false}={}) {
  if(s.status!=="playing") return;
  s.events.length=0;
  const quantize=n=>Number.isFinite(n)?Math.round(clamp(n,-1,1)*31):0;
  const u=quantize(x),v=quantize(y);
  s.input+=String.fromCharCode(0x3000+(u+31)+(v+31)*64+(dash?4096:0));
  s.frame++;
  s.elapsed=s.frame*dt;
  for(const burst of s.bursts)burst.age+=dt;
  while(s.bursts.length && s.bursts[0].age>.85)s.bursts.shift();
  steer(s,u/31,v/31,dash);
  for(const e of s.enemies) {
    hunt(s,e);
    if(s.status==="lost")return;
  }
  collect(s);
  // Returning on the final frame counts before the clock expires.
  if(s.frame%6===0 && s.status==="playing")apply(s,"tick");
  s.cooldown=Math.max(0,s.rules.cooldown/10-(s.frame%6)*dt);
}
