import {drawSprite} from "./rescue-sprites.mjs";
import {drawWaters} from "./rescue-waters.mjs";

export const keys=["w","d","s","a"];
const dx=[0,1,0,-1],dy=[-1,0,1,0];
const x=p=>p%11, y=p=>Math.floor(p/11);
export const distance=(p,q)=>Math.abs(x(p)-x(q))+Math.abs(y(p)-y(q));
export function target(r,key) {
  const h=keys.indexOf(key.toLowerCase()), n=key===key.toUpperCase()?2:1;
  if(h<0) return r.pos;
  const col=x(r.pos)+n*dx[h], row=y(r.pos)+n*dy[h], p=col+row*11;
  return col>=0 && col<11 && row>=0 && row<9 && !r.rocks.includes(p) ? p : -1;
}
export function threat(r,p) {
  return p!==r.home && r.next.some((n,i)=>n===p || (n===r.pos && r.enemies[i]===p));
}

// Shortest ordinary route. Never pass through a victory cell on the way
// to an optional objective. Check the actual enemy forecast on every turn.
export function course(r,to) {
  if(!Number.isInteger(to)||to<0||to>=99||r.rocks.includes(to)) return [];
  const cells=[r.pos],paths=new Map([[r.pos,[]]]);
  for(const pos of cells) {
    const prev=paths.get(pos);
    if(pos===to) return prev;
    for(const key of keys) {
      const p=target({...r,pos},key);
      if(p<0 || paths.has(p) || (p===r.home && to!==p && r.saved>=2)) continue;
      cells.push(p); paths.set(p,[...prev,{p,key}]);
    }
  }
  return [];
}

export function cellAt(canvas,e) {
  const b=canvas.getBoundingClientRect();
  const col=Math.floor((e.clientX-b.left)*11/b.width);
  const row=Math.floor((e.clientY-b.top)*9/b.height);
  return col>=0 && col<11 && row>=0 && row<9 ? col+11*row : -1;
}

export function renderChart(canvas,r,{time=0,route=[],jet=false,from=r,progress=1,hit=false,
  reward="",ghost=-1,focus=-1,c=0}={}) {
  const ctx=canvas.getContext("2d",{alpha:false}),u=canvas.width/11;
  const px=p=>(x(p)+.5)*u,py=p=>(y(p)+.5)*u;
  const wave=Math.sin(time*.005),smooth=progress*progress*(3-2*progress);
  const ease=(a,b)=>a+(b-a)*smooth;
  ctx.save();
  ctx.imageSmoothingEnabled=false;
  drawWaters(ctx,r.rocks,r.stage,u,time);
  const square=(p,col,side=.88)=>{
    const w=u*side;
    ctx.fillStyle=col;
    ctx.fillRect(px(p)-w/2,py(p)-w/2,w,w);
  };
  function ring(p,color,rad=.43) {
    ctx.strokeStyle=color;ctx.lineWidth=u*.046;
    ctx.beginPath();ctx.arc(px(p),py(p),u*rad,0,Math.PI*2);ctx.stroke();
  }
  function spark(a,b,color,rad) {
    ctx.fillStyle=color;
    ctx.fillRect(a-rad,b-rad*.25,rad*2,rad*.5);
    ctx.fillRect(a-rad*.25,b-rad,rad*.5,rad*2);
  }
  for(const p of new Set(r.next)) {
    if(p===99) continue;
    square(p,"#e72d4966",.96);
    const s=u*.46;
    ctx.lineWidth=u*.045;ctx.strokeStyle="#ff886f";
    ctx.strokeRect(px(p)-s,py(p)-s,2*s,2*s);
    if(!r.enemies.includes(p)) {
      ctx.fillStyle="#ffd39c";ctx.font="900 "+u*.54+"px sans-serif";ctx.textAlign="center";
      ctx.fillText("×",px(p),py(p)+u*.18);
    }
  }
  if(r.saved>=2) ring(r.home,"#fff59b",.51+wave*.06);
  const docked=r.pos===r.home;
  drawSprite(ctx,"home",px(r.home)-(docked?.28*u:0),py(r.home)-(docked?.24*u:0),u*(docked?.87:1.13),time);
  for(const kind of ["can","pearl","fox","rabbit","bear"]) {
    const p=r[kind];
    if(p===99) continue;
    const animal=kind!=="can"&&kind!=="pearl";
    if(animal) {
      ring(p,"#fff5b8a0",.47);
      const dy=py(p)-u*(.57+.035*wave);
      ctx.fillStyle="#0c3249";ctx.beginPath();ctx.arc(px(p),dy,u*.17,0,2*Math.PI);ctx.fill();
      ctx.fillStyle="#ffe46e";ctx.fillRect(px(p)-u*.036,dy-u*.115,u*.072,u*.145);
      ctx.fillRect(px(p)-u*.036,dy+u*.06,u*.072,u*.06);
    } else {
      spark(px(p)+u*.26,py(p)-u*.29,"#fff4b9",u*(.08+.045*wave));
    }
    drawSprite(ctx,kind==="can"?"fuel":kind==="pearl"?"star":kind,px(p),py(p),u*(animal?1.12:.91),time+p*11);
  }
  if(route.length) {
    let a=px(r.pos),b=py(r.pos);
    for(const {p} of route) {
      for(const t of [.33,.67,1]) {
        const X=a+(px(p)-a)*t,Y=b+(py(p)-b)*t;
        ctx.fillStyle="#01354d";ctx.beginPath();ctx.arc(X,Y,u*.068,0,2*Math.PI);ctx.fill();
        ctx.fillStyle="#ffec9c";ctx.beginPath();ctx.arc(X,Y,u*.042,0,2*Math.PI);ctx.fill();
      }
      a=px(p);b=py(p);
    }
    ring(route.at(-1).p,"#ffdf75",.44+.04*wave);
  }
  if(focus>=0 && focus<99) ring(focus,"#ffffff",.47);
  if(jet) for(const key of keys) {
    const p=target(r,key.toUpperCase());
    if(p<0) continue;
    square(p,"#ffd94652");ring(p,"#fff19e",.39+.055*wave);
  }
  for(const [i,p] of r.enemies.entries()) {
    const prev=from.enemies[i]??p;
    const a=ease(px(prev),px(p)),b=ease(py(prev),py(p));
    const overlap=[r.fox,r.rabbit,r.bear,r.can,r.pearl].includes(p);
    drawSprite(ctx,"kraken",a+(overlap?.29*u:0),b+(overlap?.25*u:0),
      u*(overlap?.81:1.14),time+i*630);
  }
  if(ghost>=0 && ghost<99 && ghost!==r.pos) {
    ctx.globalAlpha=.48;drawSprite(ctx,"boat",px(ghost),py(ghost),u,time,{c:3,h:1});ctx.globalAlpha=1;
  }
  const leap=distance(from.pos,r.pos)===2, arc=Math.sin(progress*Math.PI);
  const boatX=ease(px(from.pos),px(r.pos))+(docked?.17*u:0)+(hit?u*.08*Math.sin(progress*22)*arc:0);
  const boatY=ease(py(from.pos),py(r.pos))+(docked?.1*u:0)-(leap?.49*u*arc:0);
  if(leap && arc>.1) {
    ctx.fillStyle="#05233999";ctx.beginPath();
    ctx.ellipse(boatX,boatY+u*arc*.5,u*.38,u*.2,0,0,Math.PI*2);ctx.fill();
  }
  if(progress<1 && from.pos!==r.pos) for(let i=0;i<12;i++) {
    const off=(i%2?1:-1)*(.15+i*.028),behind=(.18+i*.07)*progress;
    spark(boatX+u*(off*dy[r.h]-behind*dx[r.h]),boatY+u*(off*dx[r.h]-behind*dy[r.h]),
      leap?"#ffed98":"#9bffff",u*.055*arc);
  }
  const halo=ctx.createRadialGradient(boatX,boatY,0,boatX,boatY,u*.81);
  halo.addColorStop(0,"#75fdf1ae");halo.addColorStop(1,"#79e7e700");
  ctx.fillStyle=halo;ctx.fillRect(boatX-u,boatY-u,2*u,2*u);
  drawSprite(ctx,"boat",boatX,boatY,u*1.2,time,{h:r.h,c});
  if(hit&&progress<1) {ctx.fillStyle="rgba(255,51,48,"+arc*.27+")";ctx.fillRect(0,0,canvas.width,canvas.height);}
  if(reward && progress<1) {
    for(let i=0;i<12;i++){
      const a=i*Math.PI/6,rad=u*(.23+progress*.58);
      spark(px(r.pos)+Math.cos(a)*rad,py(r.pos)+Math.sin(a)*rad,i%2?"#ffdf68":"#fffceb",u*.06*arc);
    }
  }
  ctx.restore();
}
