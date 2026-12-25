import {drawWaters} from "./rescue-waters.mjs";
import {drawSprite} from "./rescue-sprites.mjs";

const tau=Math.PI*2, ink="#071f39", foam="#e8fffa", mint="#6cffe3", gold="#ffdf58";
const clamp=(v,min,max)=>Math.max(min,Math.min(max,v));
const close=(a,b,r)=> (a.x-b.x)**2+(a.y-b.y)**2<r*r;

function ring(c,x,y,r,color,w=4,start=0,end=tau) {
  c.strokeStyle=color;c.lineWidth=w;
  c.beginPath();c.arc(x,y,r,start,end);c.stroke();
}
function disc(c,x,y,r,color) {
  c.fillStyle=color;c.beginPath();c.arc(x,y,r,0,tau);c.fill();
}
function sparkle(c,x,y,r,color) {
  c.fillStyle=color;
  c.fillRect(x-r,y-r*.22,r*2,r*.44);
  c.fillRect(x-r*.22,y-r,r*.44,r*2);
}
function label(c,str,x,y,color,size=37) {
  c.font="900 "+size+"px Arial, sans-serif";
  c.textAlign="center";c.textBaseline="middle";c.lineJoin="round";
  const edge=Math.min(196,str.length*size*.4+12);
  x=clamp(x,edge,1100-edge);y=clamp(y,26,874);
  c.strokeStyle=ink;c.lineWidth=10;c.strokeText(str,x,y,365);
  c.fillStyle=color;c.fillText(str,x,y,365);
}

// Blit each animated pose from a small, bounded cache instead of sending
// hundreds of one-pixel rectangles through the rotated boat transform.
const sprites=new Map();
function tile(c,key,draw) {
  if(!sprites.has(key)) {
    const doc=c.canvas.ownerDocument ?? globalThis.document;
    const img=doc ? doc.createElement("canvas") : new OffscreenCanvas(50,50);
    img.width=img.height=50;
    draw(img.getContext("2d"));
    sprites.set(key,img);
  }
  return sprites.get(key);
}
function sprite(c,kind,x,y,size,t) {
  const phase=Math.floor(t/(kind==="kraken"?170:220))%4;
  const image=tile(c,kind+phase+(t%3100>2950?"b":""),ctx=>drawSprite(ctx,kind,25,25,50,t));
  c.drawImage(image,x-size/2,y-size/2,size,size);
}

// A pointed bow, smoked glass, rescue stripe, twin water jets. Port half
// reflected about the keel. Paint matches the six Last Rescue hulls.
const hull=[
  ".........#","........#H","........#W",".......#HW","......#HWW",
  "......#WPP",".....#WPPW",".....#PPWW","....#HPWww","....#PWwc#",
  "...#HPW#tt","...#PW#ttb","...#PW#bbb","...#PW#bbn","...#P#nnnn",
  "...#P#####","...#RWccWW","...#RPWccW","...#RPWWcc","...#RWPPPP",
  "...#RWwwww","...#R#nnnn","....##c##c",".....#dd#.",".....####.",
];
const paints=[["#ff4c37","#b82643"],["#40efbc","#088779"],["#ffbf22","#dc601e"],
  ["#bb8aff","#7044d2"],["#52b5ff","#2463c2"],["#ff74b1","#bb366f"]];
function cutter(g,paint) {
  const [P,R]=paints[paint];
  const colors={P,R,"#":"#041633",H:"#fff8c5",W:"#fff",w:"#e2f4ff",c:"#9dc6df",
    n:"#1b3251",t:"#98fff9",b:"#36bfea",d:"#44647b"};
  for(let y=0;y<hull.length;y++) for(let x=0;x<10;x++) {
    const col=colors[hull[y][x]];
    if(!col) continue;
    g.fillStyle=col;g.fillRect(5+x*2,2*y,2,2);g.fillRect(43-x*2,2*y,2,2);
  }
  g.fillStyle=foam;g.fillRect(20,22,2,4);g.fillRect(22,20,2,3);
}

// Trace the actual path of the stern through a turn. Wake width grows
// with distance and the foam vanishes as each sample ages out.
function wake(c,s,t) {
  const trail=s.trail, dash=s.boat.dash>0;
  if(trail.length<4) return;
  c.save();
  c.beginPath();c.moveTo(s.boat.x,s.boat.y);
  for(let i=2;i<trail.length;i+=4) c.lineTo(trail[i].x,trail[i].y);
  c.lineWidth=dash?42:29;c.lineCap="round";c.strokeStyle=dash?"#ffe78972":"#57e9ff48";c.stroke();
  for(let i=2;i<trail.length;i+=2) {
    const p=trail[i],q=trail[i-2],dx=p.x-q.x,dy=p.y-q.y;
    const d=Math.hypot(dx,dy);
    if(d<.8) continue;
    const age=i/trail.length, spread=22+age*57;
    c.globalAlpha=(1-age)*Math.min(1,d/7);
    for(let side=-1;side<=1;side+=2) {
      const normal=(spread+6*Math.sin(i*1.8+t*.015*side))*side/d;
      const x=p.x+dy*normal,y=p.y-dx*normal;
      c.fillStyle=dash?gold:mint;c.fillRect(x-7,y-4,14,8);
      c.fillStyle=foam;c.fillRect(x+2,y-6,8,6);
      if(i%6===0) c.fillRect(x+dy*side,y-dx*side,5,5);
    }
  }
  c.restore();
}
function skipper(c,b,paint,t) {
  const {x,y,angle}=b, dash=b.dash>0;
  const speed=clamp(Math.hypot(b.vx,b.vy)/250,0,1);
  c.save();c.translate(x,y);c.rotate(angle+Math.PI/2);
  disc(c,0,5,35,"#04133480");
  ring(c,0,0,42,dash?"#fff88e":"#85fff677",4);
  if(b.shield>0) {
    disc(c,0,0,51,"#70ffff38");
    ring(c,0,0,52,mint,4);
    for(let i=0;i<3;i++) {
      const a=t*.005+i*tau/3;
      ring(c,0,0,56,foam,5,a,a+1);
    }
  }
  for(let side=-1;side<=1;side+=2) {
    const x=side*12, len=(dash?77:21*speed)*(1+.21*Math.cos(t*.03+side));
    c.fillStyle=dash?"#ff972f":"#42e4ff";c.fillRect(x-7,39,14,len);
    c.fillStyle=dash?"#fff86a":foam;c.fillRect(x-4,39,8,len*.76);
    if(speed>.4) {
      c.fillStyle=foam;c.fillRect(27*side-3,1,6,17);c.fillRect(33*side-3,13,6,11);
    }
  }
  const img=tile(c,"cut"+paint,g=>cutter(g,paint));
  c.drawImage(img,-46,-46,92,92);
  // A forward marker stays visible when the boat is stationary.
  c.beginPath();c.moveTo(-13,-52);c.lineTo(0,-69);c.lineTo(13,-52);
  c.closePath();c.strokeStyle=ink;c.lineWidth=5;c.stroke();c.fillStyle=gold;c.fill();
  c.restore();
}

function dock(c,s,t,towing) {
  const {x,y}=s.home;
  const yTower=y+(y<100?37:-37);
  if(towing) {
    disc(c,x,y,92,"#3bff9a3e");
    ring(c,x,y,92,ink,10);ring(c,x,y,92,"#68ffc6",6);
    for(let i=0;i<4;i++) {
      const a=t*.0017+i*tau/4;
      ring(c,x,y,83,foam,5,a,a+.62);
    }
    label(c,"HOME",x,y+(y<100?-38:38),"#a4ffbd",32);
  } else ring(c,x,y,92,"#94fff492",4);
  const glow=42+Math.sin(t*.004)*6;
  disc(c,x,yTower-24,glow,"#ffde6225");
  disc(c,x,yTower-24,glow*.53,"#ffe96365");
  sprite(c,"home",x,yTower,96,t);
}
function passengers(c,s,t,towing) {
  if(towing) {
    c.save();c.beginPath();c.moveTo(s.boat.x,s.boat.y);
    for(const f of s.friends) if(f.state==="tow") c.lineTo(f.x,f.y);
    c.strokeStyle=ink;c.lineWidth=9;c.stroke();
    c.strokeStyle=gold;c.lineWidth=5;c.stroke();
    c.setLineDash([9,9]);c.strokeStyle=foam;c.stroke();c.restore();
  }
  for(const f of s.friends) {
    if(f.state==="safe") continue;
    const {x,y,kind}=f, free=f.state==="free", near=close(f,s.boat,190);
    const bob=Math.sin(t*.004+x)*3;
    if(free) {
      disc(c,x,y,53,"#ffe17827");ring(c,x,y,51,"#ffea94c7",3);
      if(near) ring(c,x,y,70,gold,4);
      const top=y+(y>85?-66:66)+bob;
      disc(c,x,top,21,ink);disc(c,x,top,17,gold);
      c.fillStyle=ink;c.fillRect(x-4,top-12,8,14);c.fillRect(x-4,top+6,8,6);
    } else ring(c,x,y,36,mint,4);
    sprite(c,kind,x,y+bob,free?103:75,t+x);
  }
}

function danger(c,e,t) {
  if(e.mode!=="aim" && e.mode!=="charge") return;
  const dx=e.target.x-e.x,dy=e.target.y-e.y,d=Math.hypot(dx,dy);
  const goal=clamp(e.timer/Math.max(e.duration,.001),0,1);
  c.save();c.translate(e.x,e.y);c.rotate(Math.atan2(dy,dx));
  c.fillStyle=e.mode==="aim"?"#ff3c524d":"#ff622f72";c.fillRect(0,-42,d,84);
  c.fillStyle="#ff8a69";c.fillRect(0,-44,d,4);c.fillRect(0,40,d,4);
  c.strokeStyle="#ffdda9";c.lineWidth=6;c.beginPath();
  for(let x=38+t*.12%64;x<d-25;x+=64) {
    c.moveTo(x-13,-13);c.lineTo(x,0);c.lineTo(x-13,13);
  }
  c.stroke();disc(c,d,0,39,"#d2264c75");ring(c,d,0,40,"#ff916f",5);
  ring(c,d,0,40+21*goal,"#ffdf97",3);
  c.strokeStyle="#fff29c";c.lineWidth=8;c.beginPath();
  c.moveTo(d-14,-14);c.lineTo(d+14,14);c.moveTo(d+14,-14);c.lineTo(d-14,14);c.stroke();
  c.restore();
}
function predator(c,e,t) {
  const {x,y,mode}=e;
  disc(c,x,y+12,46,"#200d438c");
  if(mode==="stunned") {
    c.save();c.globalAlpha=.67;sprite(c,"kraken",x,y,102,t);c.restore();
    for(let k=0;k<3;k++) {
      const a=t*.008+k*tau/3;
      sparkle(c,x+Math.cos(a)*41,y-40+Math.sin(a)*16,12,gold);
    }
    return;
  }
  if(mode==="charge") {
    const dx=Math.cos(e.angle),dy=Math.sin(e.angle);
    for(let k=-2;k<=2;k++) {
      const n=k*17,d=90-10*Math.abs(k);
      c.strokeStyle=k%2?"#ff9d76":"#ffc4bb85";c.lineWidth=9;c.beginPath();
      c.moveTo(x+n*dy,y-n*dx);c.lineTo(x+n*dy-d*dx,y-n*dx-d*dy);c.stroke();
    }
  }
  if(mode!=="hunt") ring(c,x,y,50,"#ff765e",6);
  sprite(c,"kraken",x,y,107,t);
}

function impact(c,b,reduced) {
  const {x,y,kind}=b;
  const p=clamp(b.age/.85,0,1);
  const color=kind==="hit"?"#ff8267":kind==="pearl"?"#ffbcf5":
    kind==="stun"||kind==="dash"?gold:mint;
  c.save();
  if(!reduced && p<.68) {
    c.globalAlpha=1-p/.68;
    ring(c,x,y,22+p*140,color,8);
    for(let i=0;i<13;i++) {
      const a=i*tau/13,d=28+p*(133+Math.sin(i*31)*68);
      sparkle(c,x+d*Math.cos(a),y+d*Math.sin(a),9-8*p,i%2?color:foam);
    }
  }
  if(b.label) {
    c.globalAlpha=clamp(4-4*p,0,1);
    const rise=reduced?0:Math.sqrt(p)*62;
    label(c,b.label,x,y+(y<136?1:-1)*(45+rise),color);
  }
  c.restore();
}

export function drawSurf(canvas,s,{time=0,reduced=false,paint=0}={}) {
  const c=canvas.getContext("2d",{alpha:false});
  const t=reduced?0:time, towing=s.friends.some(f=>f.state==="tow");
  c.save();
  try {
    c.setTransform(canvas.width/1100,0,0,canvas.height/900,0,0);
    c.imageSmoothingEnabled=false;
    drawWaters(c,s.rocks,s.stage,100,t,false,s.lap);
    for(const p of s.pearls) {
      if(close(s.boat,p,155)) ring(c,p.x,p.y,60,"#f6c1fcac",3);
      sprite(c,"star",p.x,p.y,80,t);
      sparkle(c,p.x+24,p.y-28,10+4*Math.sin(.006*t+p.y),foam);
    }
    dock(c,s,t,towing);
    for(const e of s.enemies) danger(c,e,t);
    wake(c,s,t);
    passengers(c,s,t,towing);
    for(const e of s.enemies) predator(c,e,t);
    skipper(c,s.boat,Number.isInteger(paint)&&paints[paint]?paint:0,t);
    if(s.remaining<7 || s.bursts.some(b=>b.kind==="hit" && b.age<.35)) {
      c.strokeStyle=s.remaining<7?"#ff805ca0":"#ff3455cb";
      c.lineWidth=17;c.strokeRect(0,0,1100,900);
    }
    for(const burst of s.bursts) impact(c,burst,reduced);
  } finally {c.restore();}
}
