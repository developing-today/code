// Aurora Reach • north-up chart. All distances here are in world cells or
// CSS pixels. The bitmap's scale is applied exactly once, below paint().
import {wrap,delta,sector} from "./protocol.mjs";

const tau=Math.PI*2;
const ink="#0b1b37", cream="#fff4cc", gold="#ffd978", mint="#8fffe5";
export const hulls=Object.freeze(["#ff8664","#4fe3d1","#ffcf62","#c49cff","#8dcbff","#fa90bf"]);
const bound=(n,lo,hi)=>Math.max(lo,Math.min(hi,n));
export const distance=(from,to)=>delta(to,from);

export function viewport(width,height) {
  const sky=Math.round(Math.min(height*.19,120));
  // Keep the entire chart inside the live 30-cell neighborhood.
  const scale=Math.max(width/60,(height-sky)/60,bound(Math.min(width/32,(height-sky)/26),7,18));
  return {cx:width/2,cy:(height+sky)/2,scale,sky};
}

// The horizon has no playable cells. Use the same camera for continuous
// drawing and integer navigation, including while interpolating at a seam.
export function worldAt(canvas,me,clientX,clientY) {
  if (!me || !Number.isFinite(me.x) || !Number.isFinite(me.y) || !Number.isFinite(clientX) || !Number.isFinite(clientY)) return null;
  const rect=canvas?.getBoundingClientRect?.();
  if (!rect || !Number.isFinite(rect.left) || !Number.isFinite(rect.top) ||
      !Number.isFinite(rect.width) || !(rect.width>0) ||
      !Number.isFinite(rect.height) || !(rect.height>0)) return null;
  const {left,top,width,height}=rect;
  const x=clientX-left, y=clientY-top;
  const {cx,cy,scale,sky}=viewport(width,height);
  if (!Number.isFinite(scale) || !(scale>0)) return null;
  if (x<0 || y<sky || x>=width || y>=height) return null;
  return {x:wrap(Math.round(me.x+(x-cx)/scale)),y:wrap(Math.round(me.y+(y-cy)/scale))};
}

export function chartTarget(rect,clientX,clientY,rx,ry) {
  if (!rect || !Number.isFinite(rect.width) || !(rect.width>0) || !Number.isFinite(rect.height) || !(rect.height>0)) return null;
  if (!Number.isFinite(rect.left) || !Number.isFinite(rect.top) || !Number.isFinite(clientX) || !Number.isFinite(clientY)) return null;
  if (!Number.isFinite(rx) || !Number.isFinite(ry)) return null;
  const cellAt=(n,len)=>Math.max(0,Math.min(63,Math.floor(n*64/len)));
  return {
    x:(rx&~63)+cellAt(clientX-rect.left,rect.width),
    y:(ry&~63)+cellAt(clientY-rect.top,rect.height),
  };
}

// Quantize only the final sprite positions. Every animated detail comes
// from the camera, time and a stable integer hash, never from game RNG.
function noise(a,b) {
  let n=Math.imul(wrap(a),354745921)^Math.imul(wrap(b),1576855277);
  n=Math.imul(n^(n>>>16),2246822519);
  return (n^(n>>>13))>>>0;
}

function rect(c,x,y,w,h,color) {
  c.fillStyle=color;
  c.fillRect(Math.round(x),Math.round(y),Math.round(w),Math.round(h));
}

function polygon(c,color,...xy) {
  c.fillStyle=color;
  c.beginPath();
  for (let i=0;i<xy.length;i+=2) c.lineTo(xy[i],xy[i+1]);
  c.closePath();
  c.fill();
}

function wash(c,w,start,end,stops) {
  const g=c.createLinearGradient(0,start,0,end);
  for (const [offset,tint] of stops) g.addColorStop(offset,tint);
  rect(c,0,start,w,end-start,g);
}

function glow(c,x,y,r,color) {
  const g=c.createRadialGradient(x,y,0,x,y,r);
  g.addColorStop(0,color+"9c");
  g.addColorStop(.42,color+"38");
  g.addColorStop(1,color+"00");
  rect(c,x-r,y-r,r*2,r*2,g);
}

function glint(c,x,y,s,color) {
  rect(c,x-2*s,y,5*s,s,color);
  rect(c,x,y-2*s,s,5*s,color);
}

function cloud(c,x,y,p,color) {
  for (const [dx,dy,w,h] of [[0,0,28,1],[5,-1,20,1],[8,-2,11,1],[10,-3,6,1],[2,2,8,1],[26,1,5,1]]) {
    rect(c,x+dx*p,y+dy*p,w*p,p*h,color);
  }
}

function skyline(c,{w,sky,p,t,me,sun}) {
  wash(c,w,0,sky,[[0,"#101532"],[.36,"#343479"],[.73,"#a589c4"],[1,"#ffbc90"]]);
  const parallax=t*.16+wrap(me.x)*tau/256;
  // Narrow slices of aurora fade upward. The periodic phase keeps the
  // skyline continuous when the chart wraps from 4095 to zero.
  const silk=c.createLinearGradient(0,0,0,sky);
  silk.addColorStop(0,"#4cfbe500");
  silk.addColorStop(.4,"#4cfbe543");
  silk.addColorStop(1,"#c3fba800");
  for (let x=0;x<w;x+=p*2) {
    const a=x*.011+parallax;
    const y=sky*(.38+.15*Math.sin(a)+.07*Math.sin(a*2.3+.3*t-parallax*2.3));
    rect(c,x,0,p*2,y,silk);
    rect(c,x,y,p*2,p,"#8cfff74a");
  }
  for (let i=0;i<w/9;i++) {
    const n=noise(i+37,52), x=n%w, y=sky*((n>>>9)%65)/100;
    const bright=Math.sin(n%38+t*1.6)>.8;
    if (bright && i%4===0) glint(c,x,y,1,cream);
    else rect(c,x,y,p,p,bright?cream:"#cdefff95");
  }
  const r=Math.max(2,Math.floor(sky*.163)), my=sky*.44;
  glow(c,sun,my,r*3.3,"#ffd1a0");
  for (let dy=-r;dy<=r;dy+=p) {
    const dx=Math.round(Math.sqrt(r*r-dy*dy)/p)*p;
    rect(c,sun-dx,my+dy,dx*2,p,dy>r*.4?"#ffd49d":"#fff1d0");
  }
  const span=w+100*p;
  for (let j=0;j<Math.ceil(w/110)+1;j++) {
    const x=(noise(j,66)%span+t*(3+j%3))%span-65*p;
    cloud(c,x,sky*(.37+.1*(j%5)),p,j%2?"#dfb3df9c":"#e2d8ff63");
  }
  for (let j=0;j<2;j++) for (let x=0;x<w;x+=p*2) {
    const a=x/(46+j*7)+wrap(me.x)*tau/(j?256:512);
    const q=.4+.32*Math.sin(a)+.14*Math.sin(4*a)+.12*Math.cos(7*a);
    const h=p+Math.round(q*sky*(j ? .21 : .31)/p)*p;
    rect(c,x,sky-h,p*2,h,j?"#172949":"#534979");
  }
  rect(c,0,sky-2,w,2,"#ffcc98");
}

function water(c,scene) {
  const {w,h,sky,sun,t,s,cx,cy,me,p}=scene;
  wash(c,w,sky,h,[[0,"#5167a4"],[.15,"#245784"],[.52,"#124666"],[.87,"#103758"],[1,"#102c51"]]);
  // Moon path and broad swells move slowly in screen space.
  for (let i=0;i<44;i++) {
    const n=noise(141,i), depth=(i+1)/45, y=sky+depth*depth*(h-sky)*.8;
    const x=sun+Math.sin(i*2+t*1.4)*(9+depth*31);
    const length=(9+n%38)*(1.25-depth);
    rect(c,x-length/2,y,length,p,i<18?"#fff1c475":"#ffdfa436");
  }
  // Short wakelets stay registered to the map. Increase their spacing
  // on wide displays to bound the amount of decorative work per frame.
  const step=w*h/(s*s)>7000?4:2;
  const x0=Math.floor((me.x-cx/s)/step)*step-step;
  const y0=Math.floor((me.y-(cy-sky)/s)/step)*step-step;
  for (let v=y0;v<me.y+(h-cy)/s+step;v+=step) {
    for (let u=x0;u<me.x+cx/s+step;u+=step) {
      const n=noise(u,v);
      const a=Math.sin(t*1.2+n%103);
      const x=cx+(u-me.x)*s+(n%step)*s+p*a*2;
      const y=cy+(v-me.y)*s+((n>>>8)%step)*s+p*a;
      const length=(3+(n>>>14)%9)*p;
      rect(c,x,y,length,p,a>.42?"#87dbed61":"#5e9ac344");
      if ((n&3)===1) rect(c,x+p*4,y+2*p,length*.5,p,"#0b2a4e70");
      if (n%41===0 && a>.56) glint(c,x,y,p,mint);
      if (n%83===0) {
        // A tiny school of silver fish, seen just below the surface.
        for (let i=0;i<3;i++) {
          const fx=x+p*(i*6+3*Math.sin(t*2+i)), fy=y+p*i*4;
          rect(c,fx,fy,5*p,p,"#5acab9");
          rect(c,fx,fy-p,p,p*3,"#459997");
        }
      }
    }
  }
}

// Runs of adjacent pixels use a single canvas operation. Transparent
// cells never erase the waves, even on devices with fractional scale.
function sprite(c,rows,palette,x,y,p,flip=false) {
  const w=rows[0].length;
  const left=Math.round(x-w*p/2), top=Math.round(y-rows.length*p/2);
  for (let j=0;j<rows.length;j++) {
    const line=rows[j];
    for (let i=0;i<line.length;) {
      const start=i, key=line[i++];
      while (line[i]===key) i++;
      if (palette[key]) rect(c,left+(flip?w-i:start)*p,top+j*p,(i-start)*p,p,palette[key]);
    }
  }
}

const tower=[
  "........k........",".......krk.......","......krrrk......",".....krrrrrk.....",
  "....kkkkkkkkk....",".....klwwwlk.....",".....klwwwlk.....","....kkkkkkkkk....",
  ".....kwwwwsk.....",".....kwwkwsk.....",".....krrrrdk.....",".....krrrrdk.....",
  "....kwwwwwssk....","....kwwkwwssk....","....kwwwwwssk....","....krrrrrddk....",
  "...krrrrrrdddk...","...kwwwwwwwssk...","..gggwwkkkwssgg..",".gggsggkkkgggggg.",
  "kkkkkbbbbbbbbkkkk",".bbbbbkkkkkkbbbb.","...tttt...tttt...",
];

function light(scene,c,x,y,on) {
  const {p,t}=scene;
  const lamp=on?gold:"#88d3de";
  const beamY=y-13*p, swing=Math.sin(t*.8)*4*p;
  rect(c,x-11*p,y+4*p,21*p,2*p,"#0a2447");
  rect(c,x-9*p,y+6*p,19*p,p,"#83e8ee");
  for (let i=0;i<4;i++) {
    const dx=p*Math.sin(t*2+i*2);
    rect(c,x+dx-p*(5-i),y+p*(8+i*2),p*(10-i),p,on?"#ffd97691":"#183e5a9e");
  }
  if (on) {
    for (const d of [-1,1]) polygon(c,"#ffed9d26",x,beamY,x+d*p*33,beamY+d*swing-p*7,x+d*p*33,beamY+d*swing+p*7);
    glow(c,x,beamY,p*22,gold);
  }
  sprite(c,tower,{k:ink,r:on?"#fc7350":"#5f75a3",d:on?"#b83e52":"#364774",s:"#84acbc",
    w:cream,b:"#385278",g:"#4ac6a6",l:lamp,t:"#71f3f6"},x,y-7*p,p);
  rect(c,x-2*p,beamY-p,4*p,2*p,on?"#fff59d":"#284859");
  if (on) {
    glow(c,x,beamY,p*7,"#fff398");
    glint(c,x,beamY,p,"#fffce8");
  }
}

const sloop=[
  ".........k...........", ".........krrrrr......", ".........krrr........",
  ".......w.k...........", "......ww.k.w.........", ".....www.k.ww........",
  "....wwww.k.www.......", "...wwssw.k.wwsw......", "..wwssww.k.wwssw.....",
  ".wwsswww.k.wwwwww....", ".........k........k..", ".kkkkkkkkkkkkkkkkkkk.",
  "..rrrrrrrrrrrrrrrrk..", "...kbbbbbbbbbbbbbk...", "....kkkkkkkkkkkkk....",
];
const cutter=[
  ".......k.......", "......krk......", ".....krrrk.....", "....krbbbrk....",
  "...krbbwbbbk...", "...krbwwwbrk...", "..krbwwwwwbrk..", "..krwwsswwwrk..",
  "..krwsswwwwrk..", "..kwwwwwwwwwk..", "..krbbbkbbbrk..", "..krbbbkkkbrk..",
  "...krbbkkbrk...", "....krrrrrk....", ".....kkkkk.....",
];

function ship(scene,c,x,y,player,local) {
  const {t}=scene;
  const p=local?scene.p:Math.max(1,scene.p-1);
  const h=player.h&3;
  const hue=hulls[player.c]??hulls[0];
  const dx=[0,1,0,-1][h],dy=[-1,0,1,0][h];
  const bob=t*2+((parseInt(player.id?.slice(-3),16)||0)%17);
  const py=y+Math.round(Math.sin(bob)*p);
  const palette={k:ink,w:cream,s:hue,r:hue,b:"#965156"};
  rect(c,x-10*p,y+4*p,p*20,p*4,"#08182e91");
  for (const d of [-1,1]) {
    const drift=Math.round(Math.cos(bob+d)*p);
    rect(c,x+d*p*5+drift-p*4,y+8*p,p*7,p,"#b1faf4");
    rect(c,x-dx*p*11+d*p*4,y-dy*p*7+p*4+drift,p*3,p,"#70c9ed");
  }
  if (h%2) sprite(c,sloop,palette,x,py,p,h===3);
  else {
    // The bow, sail and flag turn together. Mirror vertically by
    // reversing rows so the pixel grid stays crisp at any DPR.
    sprite(c,h===0?cutter:south,palette,x,py,p);
    rect(c,x,py-2*p,5*p,p*2,hue);
  }
  if (local) {
    const headX=x+dx*16*p, headY=y+dy*16*p;
    const arrow=(tip,wing,color)=>polygon(c,color,headX+dx*tip,headY+dy*tip,
      headX-dx*tip-dy*wing,headY-dy*tip+dx*wing,headX,headY,
      headX-dx*tip+dy*wing,headY-dy*tip-dx*wing);
    arrow(p*4,p*5,ink);
    arrow(p*3,p*3,mint);
  }
}
const south=cutter.slice().reverse();

function ships(c,scene,others) {
  const {w,h,sky,cx,cy,s,me,p}=scene;
  // A crowd at a dock should not paint hundreds of hulls on the same
  // pixel. Count every visible ship and badge the crowded groups.
  const visible=new Map(), bin=17*p, columns=Math.ceil(w/bin)+4;
  for (const other of others) {
    if (other.id===me.id || !Number.isFinite(other.x) || !Number.isFinite(other.y)) continue;
    const x=cx+distance(me.x,other.x)*s, y=cy+distance(me.y,other.y)*s;
    if (x< -bin || x>w+bin || y<sky-bin || y>h+bin) continue;
    const key=Math.floor((y-sky)/bin)*columns+Math.floor(x/bin);
    const group=visible.get(key);
    if (group) group.n++;
    else visible.set(key,{x,y,other,n:1});
  }
  let nearby=0;
  for (const {x,y,other,n} of visible.values()) {
    if (Math.abs(x-cx)<11*p && Math.abs(y-cy)<10*p) { nearby+=n; continue; }
    ship(scene,c,x,y,other,false);
    if (n>1) badge(c,x,y-p*8,n-1);
  }
  ship(scene,c,cx,cy,me,true);
  if (nearby) badge(c,cx+11*p,cy-10*p,nearby);
}

function badge(c,x,y,n) {
  const text="+"+n;
  const width=8*text.length+6;
  rect(c,x-width/2,y-8,width,16,ink);
  c.font="bold 12px monospace";
  c.textAlign="center";
  c.textBaseline="middle";
  c.fillStyle=cream;
  c.fillText(text,x,y);
}

// Work scales with the viewport, never the 65,536 possible lighthouses.
// World coordinates in a neighborhood may be negative or exceed 4095.
export function beacon(x,y) {
  const col=wrap(x),row=wrap(y);
  return {z:sector(col,row),
    bit:Math.floor(row%64/16)*4+Math.floor(col%64/16)};
}

function ports(c,scene,lights) {
  const {w,h,sky,cx,cy,s,me}=scene;
  const first=val=>Math.floor((val-8)/16)*16+8;
  const x0=first(me.x-cx/s-6), y0=first(me.y-(cy-sky)/s-4);
  for (let y=y0;y<=me.y+(h-cy)/s+6;y+=16) {
    for (let x=x0;x<=me.x+cx/s+6;x+=16) {
      const {z,bit}=beacon(x,y);
      const lit=Boolean((lights.get(z)??0)&(1<<bit));
      light(scene,c,cx+(x-me.x)*s,cy+(y-me.y)*s,lit);
    }
  }
}

function birds(c,{w,sky,t,p}) {
  for (let i=0;i<3;i++) {
    const wing=(Math.sin(4.5*t+i)>0?-1:1)*p;
    const x=(w*.62+t*12)%(w+42*p)-i*10*p;
    const y=sky*.57+p*(i%2?5:0)+Math.cos(t+i)*p;
    for (const d of [-1,1]) rect(c,x+d*2*p-p,y+wing,2*p,p,ink);
    rect(c,x-p,y,2*p,p,ink);
  }
}

export function bearing(me,target,width,height) {
  const {cx,cy,scale,sky}=viewport(width,height);
  const dx=distance(me.x,target.x)*scale,dy=distance(me.y,target.y)*scale;
  const limit=Math.max(0,Math.min(1,(cx-16)/(Math.abs(dx)||1),(cy-sky-16)/(Math.abs(dy)||1)));
  return {x:cx+dx*limit,y:cy+dy*limit,angle:Math.atan2(dy,dx),edge:limit<1};
}

function marker(c,scene,target) {
  if (!target || !Number.isFinite(target.x) || !Number.isFinite(target.y)) return;
  const {w,h,p,t,me}=scene;
  const {x,y,angle,edge}=bearing(me,target,w,h);
  if (edge) {
    const dx=Math.cos(angle),dy=Math.sin(angle);
    for (const [a,b,color] of [[13,11,ink],[10,8,gold]]) {
      polygon(c,color,x+a*dx,y+a*dy,x-a*dx-b*dy,y-a*dy+b*dx,
        x-4*dx,y-4*dy,x-a*dx+b*dy,y-a*dy-b*dx);
    }
  } else {
    const r=Math.round(p*(12+Math.sin(t*3)));
    for (const dx of [-1,1]) for (const dy of [-1,1]) {
      const u=x+dx*r, v=y+dy*r;
      for (const [a,color] of [[p+2,ink],[p,gold]]) {
        rect(c,u-a/2-Math.max(dx,0)*4*p,v-a/2,4*p+a,a,color);
        rect(c,u-a/2,v-a/2-Math.max(dy,0)*4*p,a,4*p+a,color);
      }
    }
  }
}

export function paint(canvas,state) {
  const {width:w,height:h}=canvas.getBoundingClientRect();
  if (w<1 || h<1 || !state.me) return;
  const dpr=bound(globalThis.devicePixelRatio||1,1,2);
  const width=Math.round(w*dpr),height=Math.round(h*dpr);
  if (canvas.width!==width) canvas.width=width;
  if (canvas.height!==height) canvas.height=height;
  render(canvas,w,h,state);
}

// Live play and store samples share every drawing operation. A detached
// store canvas has no CSS dimensions and must retain its requested bitmap.
function render(canvas,w,h,{me,others=[],lights=new Map(),time=0,target=null}) {
  const c=canvas.getContext("2d",{alpha:false});
  if (!c) return null;
  const {width,height}=canvas;
  const {cx,cy,sky,scale:s}=viewport(w,h);
  const p=bound(Math.round(s/5.5),2,3);
  const scene={w,h,cx,cy,sky,s,p,me,sun:w*.24,t:time/1000};
  c.save();
  try {
    c.setTransform(width/w,0,0,height/h,0,0);
    c.imageSmoothingEnabled=false;
    skyline(c,scene);
    birds(c,scene);
    c.beginPath();
    c.rect(0,sky,w,h-sky);
    c.clip();
    water(c,scene);
    ports(c,scene,lights);
    ships(c,scene,others);
    marker(c,scene,target);
  } finally {
    c.restore();
  }
  return canvas;
}

// Sample poses follow the opening trip, a convoy on the second leg,
// and a rendezvous where all four corners of the chart meet. Never read
// an account, live water, network or a saved voyage to browse the store.
export const voyageScenes=Object.freeze([
  "A coral sailboat heads east toward the first lighthouse",
  "Four crews cross the channel beside a lit beacon",
  "Sailors meet among three golden lights at the edge of the world",
]);

export function reachPreview(canvas,index=0) {
  if (!Number.isInteger(index) || index<0 || index>=voyageScenes.length) return null;
  const boat=(id,x,y,h,c)=>({id:id.toString(16).padStart(16,"0"),x,y,h,c});
  if (index===0) return render(canvas,640,384,{
    time:400,me:boat(1,4,8,1,0),target:{x:8,y:8},
  });
  if (index===1) return render(canvas,480,288,{
    time:9200,me:boat(1,16,8,1,1),target:{x:24,y:8},
    others:[boat(2,3,14,1,5),boat(3,11,2,1,2),boat(4,30,13,3,3)],
    lights:new Map([[0,1]]),
  });
  return render(canvas,800,480,{
    time:25300,me:boat(1,0,0,2,3),target:{x:8,y:8},
    others:[boat(2,4081,5,1,4),boat(3,4,4092,3,1),boat(4,18,1,2,5),
      boat(5,4083,4092,0,2),boat(6,11,3,3,0)],
    lights:new Map([[4095,1<<15],[4032,1<<12],[63,1<<3]]),
  });
}
