// Illustrations for the original Screen/1 and plain-text cabinets. The
// guest provides all positions, actions, visible objects and results.
import {figure} from "./motion.mjs";

const ink="#0c142b", white="#fff8df", mint="#76ffd8", gold="#ffdf77";
const coral="#ff867e", ice="#77d6ff", mauve="#d696fc", tau=2*Math.PI;
const colors=[mint,coral,ice,gold];
const X=10,Y=36,W=460,H=240; // shared bounds for 40 by 20 courts
const col=i=>X+(i+0.5)*W/40;
const row=j=>Y+(j+0.5)*H/20;

function box(c,x,y,w,h,color) {
  c.fillStyle=color;
  c.fillRect(x,y,w,h);
}
function disk(c,x,y,r,color) {
  c.beginPath();
  c.arc(x,y,r,0,tau);
  c.fillStyle=color;
  c.fill();
}
function ring(c,x,y,r,color,w=1) {
  c.beginPath();
  c.arc(x,y,r,0,tau);
  c.strokeStyle=color;
  c.lineWidth=w;
  c.stroke();
}
function poly(c,color,...xy) {
  c.beginPath();
  c.moveTo(xy[0],xy[1]);
  for (let k=2;k<xy.length;k+=2) c.lineTo(xy[k],xy[k+1]);
  c.closePath();
  c.fillStyle=color;
  c.fill();
}
function label(c,text,x,y,size,color=white,max=148) {
  c.font="bold "+size+"px monospace";
  c.textAlign="center";
  c.textBaseline="middle";
  c.fillStyle=color;
  c.fillText(String(text),x,y,max);
}
function gradient(c,top,bottom) {
  const paint=c.createLinearGradient(0,0,0,288);
  paint.addColorStop(0,top);
  paint.addColorStop(1,bottom);
  box(c,0,0,480,288,paint);
}
function glint(c,x,y,color) {
  box(c,x-3,y,7,1,color);
  box(c,x,y-3,1,7,color);
  box(c,x-1,y-1,3,3,color);
}
function panel(c,x,y,w,h,color) {
  box(c,x+4,y,w-8,h,color);
  box(c,x,y+4,w,h-8,color);
  box(c,x+5,y+2,w-10,1,"#ffffff50");
}
function meter(c,...fields) {
  const step=468/fields.length;
  fields.forEach((value,i)=>{
    const x=6+(i+0.5)*step;
    panel(c,x-step/2+3,3,step-6,24,"#162745");
    label(c,value,x,16,16,colors[i%4],step-17);
    figure(c,"stat",value,x,16,step-16,20);
  });
}
function stars(c) {
  gradient(c,"#0d1535","#322455");
  for (let i=0;i<120;i++) {
    const x=11+i*97%457, y=37+i*i*17%238;
    if (i%17===0) glint(c,x,y,"#8b90b7");
    else box(c,x,y,1+i%2,1+i%2,["#8177b0","#5e7aa5","#867cad"][i%3]);
  }
}
function boundary(c,offset=0) {
  const x=X+offset,w=W-offset*2;
  for (const y of [Y-3,Y+H]) {
    box(c,x-3,y,w+6,3,"#50618d");
    for (let i=0;i<=10;i++) box(c,x+i*w/10-2,y,4,3,ice);
  }
  for (const u of [x-3,x+w]) {
    box(c,u,Y,3,H,"#415177");
    for (let i=0;i<8;i++) box(c,u,Y+12+30*i,3,5,mauve);
  }
}
function result(c,text) {
  panel(c,55,117,370,55,gold);
  panel(c,59,121,362,47,ink);
  label(c,text,240,146,20,gold,340);
}
function gem(c,x,y,r,tone) {
  disk(c,x,y,r+1,"#080e20");
  disk(c,x,y,r,tone);
  disk(c,x-r*0.22,y-r*0.22,r*0.65,white);
  disk(c,x-r*0.38,y-r*0.38,r*0.28,"white");
}

function court(c,id,lines,s) {
  const wall=id==="bricks";
  gradient(c,wall?"#402745":"#18325b","#0c172d");
  boundary(c);
  for (let i=1;i<20;i++) box(c,X,Y+i*12,W,1,"#87caff15");
  for (let i=1;i<20;i++) box(c,X+i*23,Y,1,H,"#87caff15");
  if (wall) {
    meter(c,"PTS "+s.score,"LIVES "+s.lives,"LEFT "+s.bricks_left);
    for (let j=2;j<=5;j++) for (let k=0;k<10;k++) {
      const line=lines[j+1].slice(k*4,k*4+4);
      const x=11+46*k,y=Y+j*12;
      const solid=line.includes("=");
      figure(c,"brick",solid,x+22,y+5,44,11);
      if (!solid) continue;
      const tone=[coral,gold,mint,ice][j-2];
      box(c,x,y,44,11,"#080e20");
      box(c,x,y,44,9,tone);
      box(c,x+2,y+1,40,2,white);
      poly(c,"#fffffc80",x+4,y+8,x+9,y+2,x+15,y+2,x+10,y+8);
      box(c,x+41,y+3,3,6,"#0d174357");
    }
    const i=lines[20].indexOf("-");
    if (i>=0) {
      const x=col(i)+28.75,y=row(19);
      figure(c,"actor","bat",x,y,69,12);
      panel(c,x-34,y-6,68,12,mint);
      box(c,x-22,y-1,44,4,"#1c7688");
      for (const side of [-1,1]) disk(c,x+side*27,y,3,white);
    }
  } else {
    meter(c,"A   "+s.scores.left,"B   "+s.scores.right,"FIRST TO 5");
    for (let i=0;i<20;i+=2) box(c,col(20)-1.5,Y+i*12,3,10,"#849cd8");
    ring(c,col(20),Y+120,55,"#93bdff54",2);
    for (const [i,name,tone] of [[1,"A",mint],[38,"B",coral]]) {
      const start=lines.slice(1,21).findIndex(r=>r[i]==="#");
      if (start<0) continue;
      const x=col(i),y=row(start)+18;
      figure(c,"actor",name,x,y,11,48);
      panel(c,x-5.5,y-24,11,48,tone);
      box(c,x-3,y-18,2,36,white);
      for (const d of [-1,1]) box(c,x-4,y+13*d,8,3,"#1829448c");
    }
  }
  for (let j=0;j<20;j++) {
    const i=lines[1+j].indexOf(wall?"o":"O");
    if (i<0) continue;
    const x=col(i),y=row(j);
    figure(c,"actor","ball",x,y,14);
    gem(c,x,y,6,gold);
  }
  if (s.winner) result(c,s.winner.toUpperCase()+" WINS");
  if (wall && (!s.bricks_left || !s.lives)) result(c,s.bricks_left?"OUT OF LIVES":"WALL CLEARED");
}

function trails(c,lines,s) {
  gradient(c,"#1d1e44","#0d252e");
  boundary(c);
  const names="ABCD";
  meter(c,...Array.from({length:s.riders},(_,i)=>names[i]+(lines[0].includes(names[i]+"x")?"  OUT":"  LIVE")));
  for (let j=0;j<20;j++) for (let i=0;i<40;i++) {
    const ch=lines[1+j][i],x=col(i),y=row(j);
    if (ch===".") {
      box(c,x-1,y-1,2,2,i%5||j%5?"#324965":"#63779b");
      continue;
    }
    const index=names.indexOf(ch.toUpperCase());
    if (index<0) continue;
    const tone=colors[index];
    if (ch===names[index]) {
      figure(c,"actor",ch,x,y,15);
      disk(c,x,y,9,tone+"62");
      disk(c,x,y,7,tone);
      label(c,ch,x,y+1,13,ink);
    } else {
      box(c,x-5.5,y-6,11,12,tone+"88");
      box(c,x-3.5,y-3.5,7,7,tone);
      for (let k=0;k<=index;k++) box(c,x-3+k*2,y-1,1,2,ink);
    }
  }
  const winner=s.app_result.outcome;
  if (winner!=="in_progress") result(c,winner==="draw"?"DRAW":winner+" WINS");
}

function block(c,x,y,tone) {
  box(c,x-8,y-8,17,17,"#080f22");
  box(c,x-8,y-8,16,16,tone);
  poly(c,"#ffffffad",x-8,y-8,x+8,y-8,x+5,y-5,x-5,y-5,x-5,y+5,x-8,y+8);
  poly(c,"#15214065",x+8,y-8,x+8,y+8,x-8,y+8,x-5,y+5,x+5,y+5,x+5,y-5);
  box(c,x-2,y-2,4,4,"#fff6ca99");
}
function trio(c,lines,s) {
  gradient(c,"#1c2249","#553462");
  for (let i=0;i<60;i++) glint(c,i*37%480,i*i*13%288,"#d891c14d");
  panel(c,177,8,126,272,"#846ea9");
  panel(c,182,13,116,262,ink);
  const cells=lines.slice(0,14).map(r=>r.slice(1,7));
  const falling=[];
  for (let j=0;j<14;j++) for (let i=0;i<6;i++) {
    const x=195+18*i,y=27+18*j;
    const code=cells[j][i];
    box(c,x-8,y-8,16,16,(i+j)%2?"#222e4b":"#1a2543");
    if (code==="#") block(c,x,y,[ice,mauve,coral][j%3]);
    if (code==="@") falling.push({i,j,x,y});
  }
  // The open cells directly under the current footprint make a landing
  // guide. The guest still decides where the piece locks and which rows go.
  let distance=0;
  while (falling.length && falling.every(({i,j})=>j+distance+1<14 && cells[j+distance+1][i]!=="#")) distance++;
  if (distance>0) for (const {x,y} of falling) {
    c.strokeStyle=mint;
    c.lineWidth=1.5;
    c.strokeRect(x-6,y+distance*18-6,12,12);
  }
  falling.forEach(({x,y},i)=>{
    figure(c,"actor","gem"+i,x,y,17);
    block(c,x,y,mint);
  });
  for (const [x,y,title,value,tone] of [[89,70,"SCORE",s.score,gold],[89,187,"LINES",s.lines,mint],[390,187,"LEVEL",s.level,ice]]) {
    panel(c,x-66,y-42,132,92,"#12213c");
    label(c,title,x,y-18,17,tone);
    label(c,value,x,y+18,32,white,115);
    figure(c,"stat",value,x,y+18,92,34);
  }
  panel(c,324,28,132,92,"#12213c");
  label(c,"NEXT",390,51,17,coral);
  const next=s.next==="I"?[[-18,0],[0,0],[18,0]]:[[-9,-9],[-9,9],[9,9]];
  for (const [x,y] of next) block(c,390+x,87+y,gold);
  if (s.phase==="over") result(c,"WELL FULL");
}

// A cut-glass scout, with its actual 16-step heading and a colored canopy.
function scout(c,x,y,r,angle) {
  c.save();
  c.translate(x,y);
  c.rotate(angle);
  c.scale(r/15,r/15);
  poly(c,ink,-14,-14,17,0,-14,14,-8,0);
  poly(c,ice,-11,-11,14,0,-11,11,-5,0);
  poly(c,mint,-11,-11,14,0,-3,-2);
  poly(c,"#4b71bb",-11,11,14,0,-3,2);
  poly(c,white,-8,-2,11,0,-8,2);
  disk(c,0,0,4,ink);
  disk(c,1,-1,2,gold);
  box(c,-12,-2,5,4,coral);
  c.restore();
}
function geode(c,x,y,r) {
  c.save();
  c.translate(x,y);
  c.scale(r,r);
  poly(c,"#efb985",-.99,-.45,-.4,-1,.48,-.84,1,-.23,.75,.65,.13,1,-.78,.65);
  poly(c,"#a3606b",-.95,-.35,-.2,-.85,.44,-.71,.87,-.13,.63,.59,.03,.88,-.65,.48);
  poly(c,"#794460",-.74,.38,-.14,.21,.66,-.29,.83,-.08,.48,.67,-.04,.86);
  for (const [u,v,q] of [[-.41,-.28,.23],[.2,.2,.3],[.37,-.5,.11]]) {
    disk(c,u,v+0.075,q,"#e39771");
    disk(c,u,v,q,"#503452");
  }
  c.restore();
}
// Both modes use object-fit:contain. Portrait rotates the court a
// quarter-turn beneath the upright score bar.
export function rockPoint(rect,clientX,clientY,portrait) {
  const width=portrait ? 260 : 480, height=portrait ? 500 : 288;
  const scale=Math.min(rect.width/width,rect.height/height);
  if (!(scale>0)) return;
  const x=(clientX-rect.left-rect.width/2)/scale+width/2;
  const y=(clientY-rect.top-rect.height/2)/scale+height/2;
  const u=portrait ? 1-(y-30)/W : (x-X)/W;
  const v=portrait ? (x-10)/H : (y-Y)/H;
  if (u>=0 && u<=1 && v>=0 && v<=1) return {u,v};
}

function interceptor(c,x,y,ufo,ticks) {
  c.save();
  c.translate(x,y);
  c.rotate(Math.atan2(ufo.vy,Math.abs(ufo.vx))*Math.sign(ufo.vx));
  const small=ufo.kind==="small", flash=ufo.fire_cd<=6 && ticks%4<2;
  const rim=flash ? white : small ? gold : "#ff72b6";
  if (small) c.scale(.8,.8);
  disk(c,0,-2,5,rim);
  disk(c,0,-2,3.6,"#582454");
  poly(c,rim,-10,1,-5,-2,5,-2,10,1,5,5,-5,5);
  box(c,-8,0,16,2,"#321831");
  for(let i=-1;i<=1;i++) disk(c,i*5,1,1,(Math.floor(ticks/3)%3===i+1)?white:coral);
  if (flash) ring(c,0,0,12,"#ff85bd",1);
  c.restore();
}
function field(c,s,vertical=false) {
  // Render directly in the Roc arena. In particular, shots never "snap"
  // onto a nearby geode on the more coarsely quantized text screen.
  const time=s.ticks, angle=s.angle*tau/16;
  gradient(c,"#071729","#21183a");
  const nebula=c.createRadialGradient(355,92,12,355,92,192);
  nebula.addColorStop(0,"#577cc039");
  nebula.addColorStop(1,"#49296500");
  box(c,0,0,480,288,nebula);
  for (let i=0;i<137;i++) {
    const x=10+i*83%458, y=36+i*i*19%235;
    if (i%19===0) glint(c,x,y,"#586994");
    else box(c,x,y,1+i%2,1+i%2,i%5===0?"#798bb1":"#47517d");
  }
  c.save();
  c.translate(362,112);
  c.rotate(-.4);
  c.scale(1,.28);
  ring(c,0,0,84,"#6ba6d02e",8);
  ring(c,0,0,92,"#a0c7ee38",1);
  c.restore();
  const world=c.createRadialGradient(339,80,1,361,112,56);
  world.addColorStop(0,"#344970");
  world.addColorStop(.9,"#191c3f");
  world.addColorStop(1,"#213356");
  disk(c,362,112,55,world);
  boundary(c);
  if (!vertical) meter(c,"PTS "+s.score,"LIVES "+s.lives,"WAVE "+s.wave);

  // Draw a body on both edges as it crosses the seam, including corners.
  c.save();
  c.beginPath();
  c.rect(X,Y,W,H);
  c.clip();
  const unit=W/s.arena_w;
  function wrap(px,py,r,draw) {
    const x=px*unit,y=py*H/s.arena_h;
    const dx=x<r?W:x>W-r?-W:0,dy=y<r?H:y>H-r?-H:0;
    draw(X+x,Y+y);
    if (dx) draw(X+x+dx,Y+y);
    if (dy) draw(X+x,Y+y+dy);
    if (dx && dy) draw(X+x+dx,Y+y+dy);
  }
  for (const [x,y,vx,vy,size] of s.asteroids) {
    const radius=45*size*unit;
    wrap(x,y,radius+1,(u,v)=>{
      c.save();
      c.translate(u,v);
      c.rotate((vx+vy)+(vx<0?-1:1)*time*.04/size);
      geode(c,0,0,radius);
      c.restore();
    });
  }
  if (s.ufo?.active) wrap(s.ufo.x,s.ufo.y,14,(x,y)=>interceptor(c,x,y,s.ufo,time));
  // Incoming rounds outlive the saucer and can cross both seams.
  for (const [x,y,vx,vy] of s.ufo_shots ?? []) {
    wrap(x,y,14,(u,v)=>{
      c.save();
      c.translate(u,v);
      c.rotate(Math.atan2(vy,vx));
      poly(c,"#ff367c99",-13,0,0,-3,0,3);
      disk(c,0,0,5,"#ff327d66");
      disk(c,0,0,3,"#ff327d");
      disk(c,0,0,1.5,white);
      c.restore();
    });
  }
  const aim=c.canvas?.rockTarget;
  if (aim && s.phase==="playing") {
    const x=X+W*aim.u, y=Y+H*aim.v;
    ring(c,x,y,9,"#91ffe1bf",1);
    for (const d of [-1,1]) {
      box(c,x+d*10-2,y-.5,4,1,mint);
      box(c,x-.5,y+d*10-2,1,4,mint);
    }
  }
  for (const [x,y,vx,vy] of s.shots) {
    wrap(x,y,17,(u,v)=>{
      c.save();
      c.translate(u,v);
      c.rotate(Math.atan2(vy,vx));
      poly(c,"#fa814a66",-16,0,-1,-3,2,0,-1,3);
      poly(c,gold,-11,0,0,-1.6,2,0,0,1.6);
      disk(c,0,0,1.7,white);
      c.restore();
    });
  }
  if (s.phase==="lost") { if (!vertical) result(c,"OUT OF LIVES  ·  RESTART"); }
  else wrap(s.ship_x,s.ship_y,34,(x,y)=>{
    c.save();
    c.translate(x,y);
    c.rotate(angle);
    if (s.invuln>0) {
      ring(c,0,0,14,Math.floor(time/5)%2 ? "#67d8fcbb":"#67d8fc77",1.5);
    }
    // Always visible heading marks, even at a standstill.
    for (let i=0;i<3;i++) disk(c,17+i*7,0,1.4-i*.25,"#8bffdc");
    const speed=Math.hypot(s.ship_vx,s.ship_vy);
    if (speed>0) {
      const length=12+Math.min(speed/6,13)+time%4;
      poly(c,"#11bdf790",-6,-3,-length,0,-6,3);
      poly(c,mint,-6,-2,-length*.7,0,-6,2);
    }
    scout(c,0,0,10,0);
    c.restore();
  });
  c.restore();
}
// Four original floating garden sprites, one for each two-character token.
const blooms=[
  ["...i...i...","..ipiyipi..",".ipppwpppi.","ipgiipiigpi",".ipppppppi.","..iypppyi..","....igi...."],
  [".i.......i.","ipi.....ipi","ippiiiiiipp",".igppyppgi.","..iwpypwi..","...iipii...",".....i....."],
  ["...ipppi...","..ipwywpi..",".ipppppppi.","ipgggggggpi",".iipppppii.","..ipiiipi..",".ii.....ii."],
  ["..i.....i..",".ipiiiiipi.","ippppgppppi",".igwpipwgi.","..ipppppi..",".ipiyyyipi.","..i.....i.."],
];
function pixels(c,x,y,rows,colors,unit) {
  const left=x-rows[0].length*unit/2,top=y-rows.length*unit/2;
  rows.forEach((line,j)=>{
    for (let i=0;i<line.length;i++) {
      const color=colors[line[i]];
      if (color) box(c,left+i*unit,top+j*unit,unit+0.1,unit+0.1,color);
    }
  });
}
function formation(c,lines,s) {
  stars(c);
  for (let i=0;i<26;i++) {
    const h=12+i*19%38;
    box(c,i*19,277-h,18,h,"#1d2e4c");
    for (let k=0;k<h-7;k+=7) box(c,i*19+3,281-h+k,4,2,"#508baa");
  }
  boundary(c);
  meter(c,"PTS "+s.score,"LIVES "+s.lives,"WAVE "+s.wave);
  for (let j=0;j<20;j++) for (let i=0;i<40;i++) {
    const ch=lines[j+1][i],x=col(i),y=row(j);
    const n=["<","/","[","{"].indexOf(ch);
    if (n>=0 && lines[j+1][i+1]!== "A") {
      pixels(c,x+W/80,y,blooms[n],{i:ink,p:[coral,gold,mint,mauve][n],w:white,g:ice,y:"#705493"},1.7);
    } else if (ch===":") {
      poly(c,coral,x-3,y-5,x+3,y-5,x+4,y,x,y+6,x-4,y);
      box(c,x-1,y-3,2,5,white);
    } else if (ch==="|") {
      figure(c,"actor","ray",x,y,5,11);
      box(c,x-2,y-5,4,10,mint);
      box(c,x-1,y-4,2,7,white);
    }
  }
  const x=col(s.ship_x),y=row(19);
  figure(c,"actor","wing",x,y,30,16);
  c.save();
  c.translate(x,y);
  c.scale(1.43,0.78);
  scout(c,0,0,10,-Math.PI/2);
  c.restore();
  if (s.phase==="won") result(c,"WAVE CLEAR    ENTER FOR NEXT");
  if (s.phase==="lost") result(c,"GAME OVER    ENTER TO RETRY");
}

// The guest already chose the frame, skin and palette. Its Screen/1 half
// blocks preserve both pixels per cell. Read just the flight crew window so
// the illustrated game and thumbnails show the same skin as the text host.
// ID Sprites uses the stable 216-colour cube and 24 greys, never ANSI 0–15.
const pilotInks=Array.from({length:256},(_,n)=>{
  if (n<16) return null;
  const level=i=>i===0 ? 0 : 55+40*i, v=n-16;
  const rgb=n>=232 ? Array(3).fill(8+(n-232)*10)
    : [level(Math.floor(v/36)),level(Math.floor(v/6)%6),level(v%6)];
  return "#"+rgb.map(x=>x.toString(16).padStart(2,"0")).join("");
});
function pilotFrame(screen) {
  if (!Array.isArray(screen?.styles)) return null;
  const wide=screen.width>=68;
  if (!wide && screen.height<40) return null;
  const x=wide ? 42 : 8, y=wide ? 3 : 23;
  const pixels=new Uint8Array(24*24);
  for (let j=0;j<12;j++) {
    const line=screen.rows[y+j], styles=screen.styles[y+j];
    if (!line || !Array.isArray(styles)) return null;
    for (const {x:start,length,fg,bg} of styles) {
      const end=Math.min(x+24,start+length);
      for (let i=Math.max(x,start);i<end;i++) {
        const ch=line[i], k=48*j+i-x;
        if (ch==="▀" || ch==="█") pixels[k]=fg;
        if (ch==="▄" || ch==="█") pixels[k+24]=fg;
        else if (ch==="▀") pixels[k+24]=bg;
      }
    }
  }
  return pixels.some(value=>value>=16) ? pixels : null;
}
function drawPilot(c,frame,x,y,size) {
  // Nearest-neighbour reduction keeps the pilot within its movement ring.
  const left=Math.round(x-size/2), top=Math.round(y-size/2);
  const sample=i=>Math.floor((i+0.5)*24/size);
  for (let j=0;j<size;j++) {
    const row=sample(j)*24;
    for (let i=0;i<size;) {
      const color=frame[row+sample(i)];
      let end=i+1;
      while (end<size && frame[row+sample(end)]===color) end++;
      if (pilotInks[color]) box(c,left+i,top+j,end-i,1,pilotInks[color]);
      i=end;
    }
  }
}

function gate(c,lines,s,screen,vertical=false) {
  const safe=s.initial?.walls==="safe", contrast=s.backdrop==="contrast";
  if (contrast) box(c,0,0,480,288,"#010309");
  else gradient(c,"#122b46","#221e42");
  boundary(c,50);
  if (!vertical) meter(c,"PTS "+s.score,"× "+s.multiplier,"CLEARED "+s.kills);
  if (!contrast && s.backdrop!=="plain") {
    for (let i=1;i<30;i++) box(c,60+12*i,36,1,H,"#94ffe717");
    for (let i=1;i<20;i++) box(c,60,36+12*i,360,1,"#94ffe717");
    for (let i=0;i<12;i++) for (const x of [20,442]) {
      poly(c,"#526885",x,47+19*i,x+9,38+19*i,x+18,47+19*i,x+9,44+19*i);
    }
  }
  if (safe && !vertical) {
    panel(c,5,131,48,34,ink);
    label(c,"SAFE",29,141,12,mint,42);
    label(c,"WALLS",29,155,12,mint,42);
  }
  function post(x,y) {
    if (safe) {
      ring(c,x,y,5,mint,2);
      return;
    }
    if (contrast) ring(c,x,y,7,white,1.5);
    disk(c,x,y,7,"#fa69885e");
    disk(c,x,y,5,coral);
    box(c,x-3,y-1,6,2,ink);
  }
  function chaser(x,y) {
    if (contrast) poly(c,white,x-8,y,x,y-8,x+8,y,x,y+8);
    poly(c,"#e695ff",x-6,y,x,y-6,x+6,y,x,y+6);
    disk(c,x,y,3,"#632680");
    disk(c,x,y,1,white);
  }
  function beam(x,y,horizontal=false) {
    if (horizontal) box(c,x-17,y-2,35,4,gold);
    else box(c,x-2,y-17,4,35,gold);
    for (const d of [-10,0,10]) {
      if (horizontal) box(c,x+d,y-6,2,12,"#fff9d5");
      else box(c,x-6,y+d,12,2,"#fff9d5");
    }
  }
  if (Array.isArray(s.gates) && Array.isArray(s.chasers)) {
    // World geometry shares the pilot's origin. A chaser or beam never
    // disappears when the text renderer draws another actor in its cell.
    const X=u=>60+360*u/s.arena_w, Y=v=>36+240*v/s.arena_h;
    for (const [a,b,d,e] of s.gates) {
      beam(X((a+d)/2),Y((b+e)/2),b===e);
      post(X(a),Y(b));
      post(X(d),Y(e));
    }
    for (const [u,v] of s.chasers) {
      if (u < 0 || u > s.arena_w || v < 0 || v > s.arena_h) {
        const ex = Math.max(60, Math.min(420, X(u)));
        const ey = Math.max(36, Math.min(276, Y(v)));
        ring(c, ex, ey, 4, "#ff9ef5", 1.5);
      } else {
        chaser(X(u), Y(v));
      }
    }
  } else {
    // Existing offline snapshots of the catalog still use text boards.
    for (let j=0;j<20;j++) for (let i=0;i<30;i++) {
      const ch=lines[j+1][i],x=66+i*12,y=row(j);
      if (ch==="|") beam(x,y);
      else if (ch==="o") post(x,y);
      else if (ch==="*") chaser(x,y);
    }
  }
  const x=60+360*s.px/s.arena_w,y=36+240*s.py/s.arena_h;
  const frame=pilotFrame(screen);
  if (frame && !vertical) {
    panel(c,425,106,54,101,ink);
    label(c,"PILOT",452,118,10,mint,46);
    drawPilot(c,frame,452,151,48);
    label(c,"C Skin",452,184,10,white,46);
    label(c,"V Tint",452,197,10,white,46);
  }
  if (frame) {
    figure(c,"actor","pilot",x,y,20);
    ring(c,x,y,9,mint,1.5);
    if (vertical) {
      c.save();
      c.translate(x,y);
      c.rotate(Math.PI/2);
      drawPilot(c,frame,0,0,16);
      c.restore();
    } else drawPilot(c,frame,x,y,16);
  } else {
    // Old guests, compact screens and fully transparent skins stay playable.
    figure(c,"actor","pilot",x,y,15);
    ring(c,x,y,7,mint,2);
    poly(c,white,x-4,y,x,y-5,x+4,y,x,y+5);
  }
  if (!vertical && s.phase==="lost") result(c,"GAME OVER");
}

function orbit(c,s) {
  stars(c);
  meter(c,"PTS "+s.score,"TURN "+s.tick,"DRIFT "+s.formation_direction);
  panel(c,112,31,256,256,"#4b5292");
  const at=([i,j])=>[150+60*i,69+60*j];
  for (let i=0;i<4;i++) for (let j=0;j<4;j++) {
    const [x,y]=at([i,j]);
    box(c,x-29,y-29,58,58,(i+j)%2?"#151d41":"#192954");
    ring(c,x,y,22,"#41517a");
    for (const d of [-1,1]) {
      box(c,x+d*23,y-1,5*d,2,ice);
      box(c,x-1,y+d*23,2,5*d,ice);
    }
  }
  const dir=s.formation_direction==="E"?1:-1;
  for (const x of [55,425]) {
    ring(c,x,152,32,"#5065a9",4);
    poly(c,mint,x-11*dir,135,x+15*dir,152,x-11*dir,169,x-4*dir,152);
    label(c,"DRIFT",x,203,15,ice);
  }
  for (const target of s.targets) {
    const [x,y]=at(target.at);
    figure(c,"actor","target"+target.id,x,y,43);
    disk(c,x,y,20,coral);
    disk(c,x,y,16,ink);
    disk(c,x,y,10,gold);
    disk(c,x,y,5,ink);
    for (const dir of [-1,1]) box(c,x+dir*11,y-2,11*dir,4,white);
    glint(c,x-12,y-14,white);
  }
  for (const shot of s.shots) {
    const [x,y]=at(shot.at);
    figure(c,"actor","shot"+shot.id,x,y,11,30);
    box(c,x-4,y-11,8,26,ice);
    box(c,x-2,y-14,4,22,white);
  }
  const [x,y]=at(s.cannon);
  figure(c,"actor","ship",x,y,44);
  scout(c,x,y,21,-Math.PI/2);
  if (s.phase!=="active") result(c,s.phase.toUpperCase()+"    "+s.outcome.toUpperCase());
}

function clouds(c,s) {
  gradient(c,"#7566c2","#ffbd92");
  disk(c,390,99,55,"#ffda9e4a");
  disk(c,390,99,44,"#ffeba4");
  for (let j=0;j<2;j++) for (let i=0;i<10;i++) {
    const x=i*57-18,y=108+40*j+i*21%39;
    poly(c,j?"#986692":"#a17ab0",x-66,257,x,y,x+85,257);
    poly(c,j?"#b7809c":"#c192bd",x-33,y+40,x,y,x+16,y+41,x-6,y+31);
  }
  for (let i=0;i<20;i++) {
    const x=i*26,y=244+(i*23%36);
    disk(c,x,y,32,"#d295a5");
    disk(c,x-7,y+24,37,"#f6bcac");
  }
  const ticks=s.stitch_expires_at-s.tick;
  meter(c,"BEAT "+s.tick,s.stitch_active?"THREAD "+ticks:"NO THREAD","GOAL  →");
  for (let i=0;i<6;i++) {
    const x=50+76*i;
    if (i===3) {
      figure(c,"bridge",s.stitch_active,x,185,80,20);
      if (s.stitch_active) {
        for (let u=-40;u<=40;u+=8) {
          box(c,x+u,177,4,20,ink);
          box(c,x+u,177,3,16,gold);
        }
        for (const y of [179,189]) {
          box(c,x-44,y,88,4,"#943c46");
          box(c,x-44,y,88,2,white);
        }
      } else {
        for (let j=0;j<3;j++) {
          const y=166+j*12;
          poly(c,coral,x-16,y,x,y+7,x+16,y,x,y+12);
        }
      }
      continue;
    }
    if (i===5) {
      box(c,x+17,91,5,94,ink);
      box(c,x+18,93,2,92,gold);
      poly(c,"#bd4367",x+16,95,x-23,95,x-13,106,x-23,116,x+16,116);
      disk(c,x+19,90,5,gold);
      glint(c,x+2,105,white);
    }
    for (const [dx,dy,r] of [[-23,4,16],[2,5,23],[24,4,15],[-9,0,19]]) {
      disk(c,x+dx,192+dy,r,"#aca0e7");
      disk(c,x+dx,186+dy,r,"#ece4ff");
      disk(c,x+dx,184+dy,r-5,white);
    }
    box(c,x-30,166,60,8,white);
    box(c,x-22,173,44,3,"#a7e2ed");
    glint(c,x-18,138+8*(i%2),white);
  }
  const x=50+s.player_x*76,y=s.phase==="fallen"?230:142;
  figure(c,"actor","runner",x,y,47,48);
  pixels(c,x,y,[
    ".....iiii....","....ippppi...","...ippppppi..","..iwwwpwwwwi.",
    "...iyyyyyyi..","...iyyiwywi..","....iyyyyi...","..iippppppi..",
    ".ipiiagggai..","ipiiiaaaaai..","ii..iaaaaai..","....iiiiiii..",
    "....ibbiibi..","...ippiiippi.",".iiiiiiiiiii.",
  ],{i:ink,p:"#e14b60",a:"#387aa9",w:white,b:"#7f5542",y:"#ffce94",g:gold},3);
  if (s.phase!=="crossing") result(c,s.phase==="complete"?"PERCH REACHED":"THREAD GAVE WAY");
}

function terminal(c,lines,s) {
  gradient(c,"#394d66","#18273d");
  panel(c,8,7,464,274,"#0c1927");
  panel(c,12,11,456,266,"#415977");
  meter(c,"PC "+s.pc,"CYCLES "+s.cycles,"LIT "+s.lit_pixels);
  panel(c,36,34,408,214,"#182739");
  box(c,48,45,384,192,"#0e302e");
  for (let i=0;i<=64;i++) box(c,48+6*i,45,0.9,192,ink);
  for (let j=0;j<32;j++) {
    box(c,48,45+6*j,384,0.9,ink);
    const row=lines[j];
    for (let i=0;i<64;i++) if (row[i]==="#") {
      box(c,49+6*i,46+6*j,5,5,mint);
      box(c,49+6*i,46+6*j,5,1,white);
    }
  }
  for (let i=0;i<14;i++) for (const x of [19,451]) {
    box(c,x,57+13*i,10,5,"#223348");
    box(c,x,62+13*i,10,1,"#61789b");
  }
  for (let i=0;i<16;i++) {
    const x=48+i*24;
    box(c,x,255,21,14,ink);
    box(c,x,255,21,s.v[i]*14/255,ice);
  }
  if (s.error) result(c,String(s.error));
  else if (s.halted) result(c,"HALTED");
  else if (!s.lit_pixels && !s.cycles) {
    label(c,"LOAD EXAMPLE TO BEGIN",240,141,18,mint,335);
  }
}

const drawers={
  "bricks":(c,lines,s)=>court(c,"bricks",lines,s),
  "paddle-ball":(c,lines,s)=>court(c,"paddle-ball",lines,s),
  "light-trails":trails,
  "trio-drop":trio,
  "space-invaders":formation,
  "pacifism":gate,
  "orbit":(c,lines,s)=>orbit(c,s),
  "cloud-cobbler":(c,lines,s)=>clouds(c,s),
  "chip8":terminal,
};

// Render Pacifism upright in a true rectangular phone viewport (no 90° rotation)
// matching the guest's discrete aspect/scale ratio without cropping edges.
function rectPacifismArena(c,state,lines,screen) {
  const width=260, height=400, top=28, pad=6;
  const maxW=width-pad*2, maxH=height-top-pad*2;
  const arenaW=Number.isFinite(state.arena_w) && state.arena_w>0 ? state.arena_w : 3000;
  const arenaH=Number.isFinite(state.arena_h) && state.arena_h>0 ? state.arena_h : 2000;
  const fit=Math.min(maxW/arenaW, maxH/arenaH);
  const aw=Math.max(1, arenaW*fit), ah=Math.max(1, arenaH*fit);
  const ox=pad+(maxW-aw)/2, oy=top+(maxH-ah)/2;
  const contrast=state.backdrop==="contrast";
  if (contrast) box(c,0,0,width,height,"#010309");
  else gradient(c,"#122b46","#221e42");
  box(c,ox,oy,aw,ah,"#0a1529");
  ring(c,ox+aw/2,oy+ah/2,Math.min(aw,ah)*0.12,"#94ffe722",1);
  if (!contrast && state.backdrop!=="plain") {
    for (let i=1;i<10;i++) box(c,ox+aw*i/10,oy,1,ah,"#94ffe715");
    for (let i=1;i<16;i++) box(c,ox,oy+ah*i/16,aw,1,"#94ffe715");
  }
  const safe=state.initial?.walls==="safe";
  const X=u=>ox+aw*u/arenaW, Y=v=>oy+ah*v/arenaH;
  const clampedX=u=>Math.max(ox+3,Math.min(ox+aw-3,X(u)));
  const clampedY=v=>Math.max(oy+3,Math.min(oy+ah-3,Y(v)));
  if (Array.isArray(state.gates) && Array.isArray(state.chasers)) {
    for (const [a,b,d,e] of state.gates) {
      const mx=X((a+d)/2), my=Y((b+e)/2);
      if (b===e) box(c,mx-14,my-2,28,4,gold);
      else box(c,mx-2,my-14,4,28,gold);
      for (const [px,py] of [[X(a),Y(b)],[X(d),Y(e)]]) {
        if (safe) ring(c,px,py,5,mint,2);
        else { disk(c,px,py,6,"#fa69885e"); disk(c,px,py,4.5,coral); }
      }
    }
    for (const [u,v] of state.chasers) {
      if (u<0 || u>arenaW || v<0 || v>arenaH) {
        ring(c,clampedX(u),clampedY(v),4,"#ff9ef5",1.5);
      } else {
        const cx=X(u), cy=Y(v);
        poly(c,"#e695ff",cx-5.5,cy,cx,cy-5.5,cx+5.5,cy,cx,cy+5.5);
        disk(c,cx,cy,2.5,"#632680");
        disk(c,cx,cy,1,white);
      }
    }
  }
  const px=X(state.px), py=Y(state.py);
  const frame=pilotFrame(screen);
  if (frame) {
    ring(c,px,py,9,mint,1.5);
    drawPilot(c,frame,px,py,16);
  } else {
    ring(c,px,py,7,mint,2);
    poly(c,white,px-4,py,px,py-5,px+4,py,px,py+5);
  }
  ["PTS "+state.score,"× "+state.multiplier,"CLEAR "+state.kills].forEach((value,i)=>{
    panel(c,2+86*i,1,84,22,"#162745");
    label(c,value,44+86*i,12,12,colors[i],80);
  });
  if (state.phase==="lost") {
    const y=height/2;
    panel(c,31,y-19,198,38,gold);
    panel(c,33,y-17,194,34,ink);
    label(c,"Game over",130,y,17,gold,180);
  }
}

// Use the full length of a phone for the playfield. Map the guest's
// world to the screen without stretching collision radii or cropping edges.
// The small top row stays upright, outside the arena and both thumb zones.
function portraitArena(c,id,state,lines,screen) {
  if (id==="pacifism") return rectPacifismArena(c,state,lines,screen);
  const rocks=id==="asteroids", height=rocks ? 500 : 400;
  c.save();
  c.beginPath();
  c.rect(0,26,260,height-26);
  c.clip();
  c.translate(10-Y,30+(rocks ? X+W : 420));
  c.rotate(-Math.PI/2);
  if (rocks) field(c,state,true);
  else gate(c,lines,state,screen,true);
  c.restore();
  const fields=rocks ? ["PTS "+state.score,"LIVES "+state.lives,"WAVE "+state.wave] :
    ["PTS "+state.score,"× "+state.multiplier,"CLEAR "+state.kills];
  fields.forEach((value,i)=>{
    panel(c,2+86*i,1,84,22,"#162745");
    label(c,value,44+86*i,12,12,colors[i],80);
  });
  if (state.phase==="lost") {
    const y=height/2;
    panel(c,31,y-19,198,38,gold);
    panel(c,33,y-17,194,34,ink);
    label(c,rocks ? "Out of lives" : "Game over",130,y,17,gold,180);
  }
}

export function drawRetro(ctx,id,view,state,_bind,vertical=false) {
  if (id==="asteroids" && Array.isArray(state?.asteroids) && Array.isArray(state.shots)) {
    if (vertical) portraitArena(ctx,id,state);
    else field(ctx,state);
    return true;
  }
  if (!Object.hasOwn(drawers,id) || !state) return false;
  const screen=typeof view==="string" && view.startsWith("{") ? JSON.parse(view) : view;
  let lines=typeof screen==="string" ? screen.split("\n") : screen?.rows;
  if (!Array.isArray(lines)) return false;
  const minimum=id==="chip8"?32:id==="trio-drop"?14:id==="orbit"?5:id==="cloud-cobbler"?3:21;
  if (lines.length<minimum || lines.some(line=>typeof line!=="string")) return false;
  // Both courts include status/help text above/below the 40x20
  // grid. Older views had one header; never paint prose as cells.
  if (id==="paddle-ball" || id==="bricks") {
    const rowShape=id==="bricks"?/^[ \[\]=o-]{40}$/:/^[ #:O]{40}$/;
    const rows=lines.filter(line=>rowShape.test(line));
    if (rows.length!==20) return false;
    lines=["",...rows];
  }
  ctx.save();
  try {
    if (vertical && id==="pacifism") portraitArena(ctx,id,state,lines,screen);
    else drawers[id](ctx,lines,state,screen);
    return true;
  } finally {
    ctx.restore();
  }
}

// The two Roc courts accept a primary release in character coordinates.
// Map through object-fit:contain, including letterboxing on wide screens.
const wired=new WeakSet();
export function wireRetro(canvas,id,send) {
  if (id==="asteroids") {
    canvas.style.touchAction="none";
    canvas.style.cursor="crosshair";
    canvas.title="Tap to aim and fire. Hold and drag to track a target.";
    return;
  }
  if ((id!=="bricks" && id!=="paddle-ball") || wired.has(canvas)) return;
  wired.add(canvas);
  canvas.style.touchAction="none";
  canvas.style.cursor="crosshair";
  canvas.title=id==="bricks"?"Tap or drag to position the paddle":"Tap either half to move its paddle";
  function point(e) {
    const rect=canvas.getBoundingClientRect();
    const scale=Math.min(rect.width/480,rect.height/288);
    if (!scale) return;
    const x=Math.floor(((e.clientX-rect.left-rect.width/2)/scale+240-X)*40/W);
    const y=Math.floor(((e.clientY-rect.top-rect.height/2)/scale+144-Y)*20/H);
    if (x<0 || x>=40 || y<0 || y>=20) return;
    send(JSON.stringify({type:"pointer",event:"release",button:"primary",is_click:true,x,y:y+1}));
  }
  canvas.addEventListener("click",point);
  if (id==="bricks") canvas.addEventListener("pointermove",e=>{
    if (e.buttons===1) point(e);
  });
}
