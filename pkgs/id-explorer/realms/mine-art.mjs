// Bell Hollow's pixel stage. All positions use the same integer camera for
// painting and hit testing. Decoration depends on coordinates, never on play RNG.
const TILE = 24;
const ink = "#101426";
const ivory = "#fff5ce";
const biomes = [
  // Distant cave, ridge, beams, earth, old stone, moss, highlights, sky.
  ["#101e36","#203f51","#335967","#855348","#505775","#51a481","#b1e584","#8bddcb"],
  ["#102346","#243f69","#476d88","#675769","#536698","#64b9d9","#dcfaf5","#a1d2fc"],
  ["#26182e","#542942","#824253","#944c42","#645168","#ec7745","#ffcd63","#ffb384"],
  ["#191439","#332b5f","#604380","#815369","#62578d","#ce73b9","#febee6","#aba2ed"],
];
const round = Math.round;
const floor = Math.floor;
const clamp = (v, a, b) => Math.max(a, Math.min(v, b));
function noise(x, y, seed = 0) {
  let n = Math.imul(x, 0x723c21e7) ^ Math.imul(y, 0x17c950b9) ^ seed;
  n = Math.imul(n ^ n >>> 16, 0x45d9f3b);
  return (n ^ n >>> 15) >>> 0;
}
function camera(m, ctx) {
  const { width, height } = ctx.canvas;
  return {
    x: clamp(round(m.p.x * TILE - width / 2), 0, m.w * TILE - width),
    y: clamp(round(m.p.y * TILE - height * .44), 0, m.h * TILE - height),
    width, height,
  };
}

export function targetAt(m, ctx, x, y) {
  const cam = camera(m, ctx);
  return { x: floor((x + cam.x) / TILE), y: floor((y + cam.y) / TILE) };
}

function box(c, color, x, y, w = 1, h = 1) {
  c.fillStyle = color;
  c.fillRect(round(x), round(y), w, h);
}
function star(c, x, y, color, r = 2) {
  box(c, color, x - r, y, r * 2 + 1);
  box(c, color, x, y - r, 1, r * 2 + 1);
}
function surface(size) {
  const canvas = typeof OffscreenCanvas !== "undefined"
    ? new OffscreenCanvas(size, size)
    : Object.assign(document.createElement("canvas"), {width: size, height: size});
  return canvas.getContext("2d");
}

// Soft illumination is precomputed once per hue. Each rock and ore has
// its own bitmap, so a still room redraws without rebuilding pixel paths.
const glows = new Map();
function glow(c, color, x, y, r) {
  if (!glows.has(color)) {
    const g = surface(96);
    const gradient = g.createRadialGradient(48,48,0,48,48,48);
    gradient.addColorStop(0, color + "88");
    gradient.addColorStop(.38, color + "32");
    gradient.addColorStop(1, color + "00");
    box(g, gradient, 0,0,96,96);
    glows.set(color, g.canvas);
  }
  c.drawImage(glows.get(color), round(x-r), round(y-r), r*2, r*2);
}

// Local sprite coordinates are 0..23. The same silhouettes are used
// inside the rock and in the pack so a player can identify them by shape.
function nugget(c, x, y, stone) {
  const [dark,base,light] = stone
    ? ["#464b68","#8998b6","#d6dfeb"] : ["#933d23","#f28e38","#ffdc75"];
  box(c,ink,x-3,y-4,7,9);
  box(c,ink,x-5,y-2,11,5);
  box(c,dark,x-3,y-1,8,4);
  box(c,dark,x-2,y+3,5);
  box(c,base,x-4,y-1,6,3);
  box(c,base,x-2,y-3,5,4);
  box(c,light,x-2,y-3,5);
  box(c,light,x-3,y-2,2,2);
  box(c,ivory,x-2,y-2);
}
function gem(c, x, y, h) {
  for (let row=0; row<h; row++) {
    const w = Math.min(3,row,h-row-1);
    box(c, ink,x-w-1,y+row,2*w+3);
    box(c,"#4860cd",x-w,y+row,2*w+1);
    box(c,"#28dff3",x-w,y+row,w+1);
    if (row<h/2) box(c,"#c0ffff",x-w,y+row,w+1);
  }
  box(c, "#f1ffff", x-1, y+2,1,h-6);
}
function cap(c,x,y) {
  box(c,ink,x-2,y,5,10);
  box(c,"#c2ffa7",x-1,y+3,3,6);
  box(c,ink,x-6,y,13,5);
  box(c,ink,x-4,y-3,9,4);
  box(c,"#15816f",x-5,y+1,11,3);
  box(c,"#5de69a",x-4,y,9,3);
  box(c,"#5de69a",x-3,y-2,7,3);
  box(c,"#eaff9e",x-2,y-2,4,2);
  box(c,ivory,x+2,y,2,2);
  box(c,ivory,x-4,y+2,2);
}
function item(c,id) {
  switch (id) {
    case 1:
    case 2:
    case 3:
      nugget(c,9,8,id!==3);
      nugget(c,16,13,id!==3);
      nugget(c,8,16,id!==3);
      break;
    case 4:
      cap(c,15,7); cap(c,8,12);
      break;
    case 5:
      gem(c,15,3,17); gem(c,8,8,13);
      break;
    case 6: {
      const edges = [3,1,0,0,0,1,2,3,4,5,6,7,8];
      for (let y=0;y<edges.length;y++) {
        const left = edges[y] + 3;
        box(c,ink,left-1,5+y,26-2*left,3);
        box(c,y>8?"#bf295b":"#ff5681",left,5+y,24-2*left);
        box(c,"#ffb095",left,5+y,2);
      }
      box(c,ink,10,4,4,2); box(c,ink,11,6,2);
      star(c,8,8,ivory); star(c,16,10,"#ffde95",1);
      break;
    }
    case 7:
      box(c,ink,3,4,18,16);
      box(c,"#526180",4,5,16,5);
      box(c,"#3b445d",4,11,7,8);
      box(c,"#3b445d",12,11,8,8);
      break;
    case 8:
      for (const x of [6,12,18]) {
        const h=x===12?15:9;
        for (let i=0;i<h;i++) {
          const r=Math.min(3,1+floor(i/3));
          box(c,i<4?"#fff072":"#ff713e",x-r+round(Math.sin(i)),20-h+i,r*2);
          box(c,"#ffe57d",x-1,20-h+i,2);
        }
      }
      break;
    case 9:
      box(c,ink,2,5,20,15);
      box(c,"#934734",3,6,18,13);
      box(c,"#e28837",3,6,18,4);
      box(c,ink,2,10,20,2);
      for (const x of [5,16]) box(c,"#f2c054",x,6,3,13);
      box(c,"#ffdb61",9,9,6,6);
      box(c,ink,11,11,2,3);
      box(c,ivory,4,6,16);
      break;
    case 10:
      for (const [x,y] of [[5,15],[10,11],[5,7]]) {
        box(c,ink,x-1,y,12,6);
        box(c,"#d26a28",x,y+1,10,4);
        box(c,"#ffca44",x,y+1,10,2);
        box(c,ivory,x+2,y+1,3,2);
      }
      break;
    case 11:
      for (let r=9;r>0;r-=4) {
        c.beginPath(); c.arc(12,12,r,0,Math.PI*2);
        c.strokeStyle=r===9?"#5ec9fd":"#a8fff1"; c.lineWidth=2; c.stroke();
      }
      star(c,12,12,ivory);
      break;
    case 12:
      box(c,ink,8,9,8,12); box(c,"#ec7058",9,10,6,9); box(c,ivory,10,11,2,7);
      star(c,12,6,"#ed9e32",6); star(c,12,6,ivory,3);
      break;
    case 13:
      box(c,ink,5,7,14,14); box(c,ink,8,3,8,6);
      box(c,"#dfab67",9,3,6,4);
      box(c,"#c7feee",6,8,12,12); box(c,"#cb3e53",7,10,10,9);
      star(c,12,14,ivory,3);
      break;
  }
}
const icons = new Map();
function icon(id) {
  if (!icons.has(id)) {
    const c = surface(TILE);
    item(c,id);
    icons.set(id,c.canvas);
  }
  return icons.get(id);
}
export function oreIcon(ctx,id) {
  const {width,height} = ctx.canvas;
  ctx.clearRect(0,0,width,height);
  ctx.imageSmoothingEnabled = false;
  if (id >= 1 && id <= 13) ctx.drawImage(icon(Number(id)),0,0,width,height);
}

function tree(c,x,y,height,color) {
  box(c,color,x-1,y-height,3,height);
  for (let k=1;k<=5;k++) {
    const w=floor(height*k/26), bottom=y-height+floor(height*k/6);
    for (let i=w; i>0; i-=2) box(c,color,x-i,bottom-w+i,2*i+1,2);
  }
}
function sky(c,cam,pal,seed,clock) {
  const baseline=5*TILE-cam.y;
  if (baseline<1) return;
  c.save();
  c.beginPath(); c.rect(0,0,cam.width,baseline); c.clip();
  const air=c.createLinearGradient(0,baseline-120,0,baseline);
  air.addColorStop(0,pal[2]); air.addColorStop(.5,pal[7]); air.addColorStop(1,"#ffd289");
  box(c,air,0,0,cam.width,baseline);
  const sun=round(cam.width*.69 - cam.x*.05);
  glow(c,"#ffdaab",sun,baseline-72,52);
  for (let v=-11;v<=11;v++) {
    const r=floor(Math.sqrt(133-v*v));
    box(c,ivory,sun-r,baseline-72+v,2*r+1);
  }
  for (let i=0;i<10;i++) {
    const offset=cam.width+80;
    const x=(noise(i,42,seed)%offset+clock*2+offset-cam.x*.09)%offset-40;
    const y=baseline-100+noise(i,43,seed)%45;
    box(c,"#fffde084",x,y,40,2); box(c,"#fffde084",x+15,y-2,12,2);
  }
  for(let layer=0;layer<3;layer++) {
    const color=[pal[2]+"88",pal[2],pal[1]][layer];
    const pan=round(cam.x*(.12+layer*.21));
    for(let u=-(pan%4);u<cam.width;u+=4) {
      const x=u+pan;
      const h=round((3-layer)*(12 + Math.sin(x*.037+layer)*5 + Math.sin(x*.072+layer)*3));
      box(c,color,u,baseline-h,4,h);
      const n=noise(x,layer,seed);
      if (layer===0) {
        if (h>46) box(c,"#eff6e15e",u,baseline-h,4,1+(n%5));
      } else if(n%3===0) tree(c,u,baseline-h+3,10+(n%23),color);
    }
  }
  // A distant water wheel and a bell tower on the valley ridge.
  for (let i=0; i<3; i++) {
    const a=round(cam.width*.15+i*270 - cam.x*.35);
    const y=baseline-29;
    box(c,pal[0],a,y,19,31);
    for (let k=0;k<14;k++) box(c,pal[0],a+9-k,y-12+k,k*2+1);
    box(c,pal[0],a+9,y-21,1,11); box(c,"#e67557",a+10,y-20,8,4);
    box(c,"#ffd280",a+6,y+3,3,7); box(c,"#ffd280",a+11,y+3,3,7);
    for (let k=0;k<22;k++) {
      const n=noise(k,i,seed);
      const d=(n%86)-42;
      if (d<0 || d>19) tree(c,a+d,baseline,12+(n%29),pal[0]);
    }
  }
  c.restore();
}
function cavern(c,cam,pal,clock) {
  box(c,pal[0],0,0,cam.width,cam.height);
  const pan=round(cam.x*.35), fall=round(cam.y*.35);
  // A much deeper layer of gallery supports behind the destructible walls.
  for(let x=-(pan%96)-48;x<cam.width+96;x+=96) {
    box(c,pal[1]+"8a",x-3,0,9,cam.height);
    box(c,pal[1],x+5,0,2,cam.height);
    for(let y=-(fall%92);y<cam.height;y+=92) {
      box(c,pal[1],x,y,96,3);
      for(let u=0;u<18;u+=3) {
        box(c,pal[1],x-18+u,y+u,4,4);
        box(c,pal[1],x+20-u,y+u,4,4);
      }
      for(let u=12;u<90;u+=3) {
        const h=noise(x+pan+u,y+fall)%14;
        box(c,pal[1]+"78",x+u,y+3,3,h);
      }
      const ly=y+34;
      box(c,pal[2],x+31,y+3,1,31);
      glow(c,"#ff9853",x+31,ly,22);
      box(c,"#ffd387",x+30,ly,3,4);
    }
  }
  for (let i=0;i<40;i++) {
    const n=noise(i,138);
    const x=(n%cam.width + cam.width*3 - pan + 6*Math.sin(clock+i))%cam.width;
    const y=((n>>>10)%cam.height + cam.height*3 - fall + clock*(2+i%5))%cam.height;
    box(c,pal[6]+"95",x,y);
  }
}

// Only three base materials. Vary facets and strata but preserve the
// silhouettes of the minerals, even at the smallest touch viewport.
const rocks = new Map();
function rock(pal,material,variant) {
  const key=pal[0]+material+variant;
  if (rocks.has(key)) return rocks.get(key);
  const c=surface(TILE);
  const dark=material===7;
  const base=dark?pal[0]:material===1?pal[3]:pal[4];
  box(c,base,0,0,TILE,TILE);
  if (variant&1) box(c,"#29203a1d",0,0,TILE,TILE);
  const s=dark?8:material===1?4:6;
  for (let y=0;y<TILE;y+=s) {
    const offset=((y/s)%2)*s;
    for(let x=offset-2*s;x<TILE;x+=s*2) {
      const n=noise(x,y,variant*53);
      const w=dark?2*s-1:2*s-3+n%3;
      const h=dark?s-1:s-2+(n%2);
      const col=n&8?"#ffe4b716":"#1c173639";
      box(c,col,x+1,y,w-2,h);
      box(c,col,x,y+1,w,h-1);
      box(c,"#14153444",x+1,y+h,w-1);
      box(c,dark?"#b0b6ff4a":"#fcdab627",x+1,y,1+(n%(w-1)));
    }
  }
  for (let j=0;j<16;j++) {
    const n=noise(j,6,variant);
    box(c,n&64?"#20173160":"#ffe5bb2f",n%23,(n>>>9)%24,1+(n&1));
  }
  rocks.set(key,c.canvas);
  return c.canvas;
}
function rim(c,m,x,y,pal,n,tick) {
  // c is translated to the top left corner of the tile.
  const i=y*m.w+x;
  const top=m.tiles[i-m.w]===0;
  const below=m.tiles[i+m.w]===0;
  if (m.tiles[i-1]===0) box(c,"#ffe6ae60",0,0,2,24);
  if (m.tiles[i+1]===0) box(c,"#1a132982",22,0,2,24);
  if (top) {
    const grassy=y<=5 || (n%7===1 && y<m.h*.7);
    box(c,ink,0,0,24,4);
    box(c,grassy?pal[5]:"#d1ab90",0,0,24,3);
    box(c,grassy?pal[6]:"#ffdfab",1,0,15);
    for (let j=1;j<23;j+=5) {
      const k=noise(n,j);
      if (grassy) {
        box(c,pal[5],j,2,4,k%5);
        box(c,pal[5],j-1,-(k%5),2,k%5);
        box(c,pal[6],j+1,-(k%3),1,k%3);
        if (k%7===0) box(c,"#ffe287",j-1,-(k%5)-2,2,2);
      } else {
        box(c,"#ffe6ae35",j,2,3,k%3);
      }
    }
  }
  if (below) {
    box(c,ink,0,22,24,2);
    for (let k=0;k<3;k++) {
      const len=(n>>>(k*3))%5;
      box(c,ink,3+k*7,24,3,len);
      box(c,pal[2],3+k*7,23,1,len);
    }
    if ((n%6)===1 && m.tiles[i+2*m.w]===0) {
      const v=(tick+n)%38;
      if(v<25) box(c,"#89d8eb",12,24+v*v/16,1,2);
    }
  }
}
const luminous = {4:"#52ed96",5:"#3ddbec",6:"#ff6881",8:"#ff6c28",9:"#ffaa43"};
function block(c,m,x,y,pal,tick) {
  const id=m.tiles[y*m.w+x];
  if (!id) return;
  const n=noise(x,y,m.seed);
  c.save();
  c.translate(x*TILE,y*TILE);
  c.drawImage(rock(pal,id===1||id===7?id:2,n%6),0,0);
  rim(c,m,x,y,pal,n,tick);
  if (id!==1 && id!==7) {
    c.drawImage(icon(id),0,0);
    if (id===8) {
      const v=(tick+n)%14;
      box(c,"#ffcd59",10+round(Math.sin(v)),6-v,2,2);
      box(c,"#ff8040",18,13-v,1,2);
    }
  }
  c.restore();
}

function miner(c,m,t,tick) {
  const p=m.p;
  const walk=p.ground && Math.abs(p.vx)>.001;
  const stride=walk?Math.sin(tick*1.4):0;
  const bob=p.ground && Math.abs(stride)>.63 ? 1:0;
  const brass=t.drill?"#f2ab49":"#a2b3bd";
  c.save();
  c.translate(round(p.x*TILE), round(p.y*TILE));
  if (p.ground) {
    box(c,"#0b132784",-10,-1,20,2);
    box(c,"#0b132784",-6,0,12);
  }
  c.scale(p.face,1);
  if (p.jet) {
    const l=tick%3;
    glow(c,"#5bd5e9",-6,0,19);
    box(c,"#29b4fc",-8,-5,5,8+l*2);
    box(c,"#85fef4",-7,-3,3,10-l);
    box(c,"#faffef",-7,-5,3,6+l);
    box(c,"#73d4ff",-6,9+l,1,2);
  }
  // Boots alternate under the belt. Lift the front foot during a jump.
  for (const sign of [-1,1]) {
    const foot=sign*(2+stride*3);
    const lift=p.ground ? (walk && stride*sign>.1?1:0) : (sign===1?3:1);
    box(c,ink,foot-2,-7,5,7-lift);
    box(c,"#5191a2",foot-1,-7,3,4);
    box(c,ink,foot-2,-3-lift,6,3);
    box(c,t.boots?"#ffb44a":"#b37350",foot-1,-3-lift,4,2);
    box(c,"#fff2c2",foot+1,-3-lift,2);
  }
  c.translate(0,bob);
  // Bellows, leather apron, loose scarf.
  box(c,ink,-9,-14,6,10); box(c,"#85432d",-8,-13,4,8);
  box(c,brass,-8,-12,4,2); box(c,"#6ebfc6",-7,-8,3,2);
  box(c,ink,-5,-14,11,10); box(c,"#236375",-4,-12,9,6);
  box(c,"#50a598",1,-11,3,4); box(c,brass,-1,-7,4,2);
  const flutter=round(1.3*Math.sin(tick*.6));
  box(c,"#9e3044",-10,-13,7,3); box(c,"#f26d55",-12,-13+flutter,6,2);
  box(c,"#ffd892",-12,-13+flutter,2);
  box(c,"#ef6547",-6,-13,12,3); box(c,"#ffb661",0,-12,5);
  // Lamp helmet, visor, reflections and cheek.
  box(c,ink,-7,-20,15,8); box(c,ink,-5,-22,11,2);
  box(c,"#724036",-6,-18,13,5); box(c,"#ffc181",1,-17,5,4);
  box(c,ink,0,-18,8,4);
  box(c,"#3f96af",1,-17,6,2); box(c,"#b9f5fb",4,-17,2,2);
  box(c,"#eefcfd",2,-17);
  box(c,"#da8039",-6,-20,13,3); box(c,"#ffba45",-4,-21,10,3);
  box(c,"#fff5ad",-3,-21,6);
  box(c,"#ffb942",-7,-19,16,2);
  box(c,"#92482d",-5,-17,4,4); box(c,brass,-4,-17,3,3);
  box(c,ink,4,-22,5,5); box(c,"#fff9b5",5,-21,3,3);
  glow(c,"#ffcf62",8,-20,10);
  // Pivot the drill in the direction of the selected vein.
  c.translate(1,-8);
  const chip=m.chip;
  const angle=chip?Math.atan2(chip.y+.5-p.y+.36,(chip.x+.5-p.x)*p.face):.22;
  c.rotate(angle);
  const thrust=chip ? (tick%2)+2 : 0;
  box(c,ink,1,-3,9+thrust,6);
  box(c,brass,3,-2,6+thrust,4);
  box(c,"#f2c074",1,-1,4,3);
  box(c,ink,8+thrust,-3,4,6);
  for(let i=0;i<3;i++) {
    box(c,(tick+i)%2 && chip?"#ffde89":"#c2d7e6",9+i*2+thrust,i-2,2,5-i*2);
  }
  c.restore();
}

function creature(c,mob,tick) {
  const x=round(mob.x*TILE), y=round(mob.y*TILE);
  const stunned=mob.stun>0;
  const beat=stunned?0:Math.sin(tick*.85+x*.03);
  c.save();
  c.translate(x,y);
  c.scale(mob.face===-1?-1:1,1);
  if (mob.kind===0) {
    // A moss drop has rooting tendrils and a frond that wobbles as it hops.
    const top=round(beat*1.3)-13;
    box(c,ink,-9,top+3,18,-top-3); box(c,ink,-6,top,12,5);
    box(c,"#397d63",-8,top+4,16,-top-5); box(c,"#86c55c",-6,top+1,12,7);
    box(c,"#c7ed84",-5,top+1,7,2); box(c,"#d4fcb2",-7,top+4,3,3);
    box(c,"#58aa70",-2,top-3,2,4); box(c,"#bef684",-5+beat,top-4,4,2);
    box(c,"#abf06a",0,top-5,3,3);
    box(c,"#e18765",-3,-4,8,2); box(c,ink,-1,-4,4);
  } else if (mob.kind===1) {
    // Folding wings with a separate leading edge.
    for(const sign of [-1,1]) {
      for(let k=0;k<5;k++) {
        const h=-8-k*2*beat;
        box(c,ink,sign*(6+k*2)-1,h-3,3,8-k);
        box(c,"#a479ca",sign*(6+k*2),h-2,2,5-k);
        box(c,"#feb2ed",sign*(6+k*2),h-2,2);
      }
      box(c,ink,sign*4-1,-16,3,7);
      box(c,"#eb7db6",sign*4,-14,1,4);
    }
    box(c,ink,-6,-11,13,9); box(c,"#754584",-5,-10,11,7);
    box(c,ivory,0,-4,1,2); box(c,ivory,4,-4,1,2);
  } else {
    for(let k=-1;k<=1;k++) box(c,ink,5*k+beat*k,-6,3,6);
    box(c,ink,-10,-11,18,8); box(c,ink,-7,-15,12,10);
    box(c,"#a5323d",-9,-10,15,5); box(c,"#ed5b32",-6,-14,10,7);
    box(c,"#ffce4c",-4,-14,6,2); box(c,"#ff8d25",-8,-10,4,4);
    box(c,ink,-3,-11,3,7); box(c,ink,0,-10,10,6);
    box(c,"#ff953d",9,-6,3,2); box(c,ivory,11,-8,2,3);
  }
  for (const u of mob.kind===0?[-1,4]:[1,5]) {
    box(c,ink,u-1,-10,4,5);
    box(c,stunned?"#8cfffb":"#ff846b",u,-9,2,stunned?1:3);
    if (!stunned) box(c,ivory,u,-9);
  }
  if (stunned) {
    star(c,round(Math.cos(tick*.3)*5),-20,"#e2f877");
    star(c,-round(Math.cos(tick*.3)*5),-18,"#8af3ff",1);
  }
  c.restore();
}

function marks(c,x,y,r,color) {
  for (const dx of [-1,1]) for (const dy of [-1,1]) {
    box(c,color,x+r*dx,y+r*dy,-dx*6,-dy*2);
    box(c,color,x+r*dx,y+r*dy,-dx*2,-dy*6);
  }
}
function cracking(c,chip,tick) {
  const x=chip.x*TILE+12, y=chip.y*TILE+12;
  const progress=clamp(chip.progress,0,1);
  marks(c,x,y,12,ivory);
  for(let branch=0; branch<3; branch++) {
    let u=0;
    for(let i=1; i<progress*10; i++) {
      const direction=branch===0?1:-1;
      u+=(noise(i,branch)%3)-1;
      box(c,ink,x+(branch===1?-1:1)*i*.72+u,y+direction*i,2,2);
    }
  }
  box(c,ink,x-10,y+7,20,4); box(c,"#ffc858",x-9,y+8,round(18*progress),2);
  star(c,x+(tick*7%15)-7,y+(tick*3%12)-6,"#ffda6e",1);
}

function effect(c,event,quiet) {
  const {type,age, tile} = event;
  const x=round(event.x*TILE), y=round(event.y*TILE);
  if (age>.8 || age<0 || !Number.isFinite(x+y)) return;
  const color=({pulse:"#83fff1",flare:"#ffca50",heal:"#8eeca8",hit:"#ff6b62",
    jump:"#c5efff",loot:"#ffdc82",full:"#fcad4e",stomp:"#fda655"})[type]
    || luminous[tile] || (tile===3?"#ffb357":"#bda595");
  c.save();
  c.globalAlpha=1-age/.8;
  if (type==="pulse" || type==="flare") {
    const r=quiet?27:12+Math.sqrt(age)*90;
    glow(c,color,x,y,round(r));
    c.beginPath(); c.arc(x,y,r,0,Math.PI*2); c.lineWidth=3; c.strokeStyle=color; c.stroke();
  }
  if (type==="heal") star(c,x,y-24-(quiet?0:28*age),color,5);
  if (type==="loot" || type==="full") {
    star(c,x,y-(quiet?0:24*age),color,3);
  } else if (!quiet) {
    for(let i=0;i<8;i++) {
      const spin=i*2.399;
      const speed=18+i*5;
      const rise=type==="jump"?8:28;
      const u=x+Math.cos(spin)*speed*age;
      const v=y+(Math.sin(spin)*speed-rise)*age + 75*age*age;
      box(c,i%4===0?ivory:color,u,v,2+i%2,2);
    }
  }
  c.restore();
}

function minehead(c,m,tick) {
  // Keep the landing marked once a tunnel opens under the entrance.
  const cx=floor(m.w/2)*TILE+12;
  const y=TILE*5;
  for (const x of [cx-33,cx+32]) {
    box(c,ink,x-4,y-58,9,58); box(c,"#965034",x-3,y-57,7,56);
    box(c,"#e39455",x-2,y-56,2,50);
    for(const j of [12,47]) {
      box(c,"#314054",x-5,y-j,11,5);
      box(c,"#9eabad",x-5,y-j,11);
      box(c,"#dcd38d",x,y-j+2,2,2);
    }
    const sign=x<cx?1:-1;
    for (let j=0;j<15;j++) box(c,"#79422e",x+sign*j,y-32-j,2,6);
  }
  box(c,ink,cx-45,y-52,90,10);
  box(c,"#af6037",cx-44,y-51,88,7);
  box(c,"#fdc176",cx-43,y-51,86,2);
  for (const dx of [-27,27]) {
    box(c,ink,cx+dx,y-43,1,12);
    box(c,ink,cx+dx-3,y-34,7,10);
    box(c,"#d77734",cx+dx-2,y-32,5,7);
    box(c,ivory,cx+dx-1,y-31,3,4);
    glow(c,"#ffad43",cx+dx,y-29,18+tick%3);
  }
  // The brass bell is the landmark above the starting vein.
  box(c,ink,cx-2,y-47,5,7);
  box(c,ink,cx-6,y-41,13,9);
  box(c,"#d47829",cx-5,y-41,11,9);
  box(c,"#f4c659",cx-4,y-41,8,9); box(c,ivory,cx-3,y-40,2,6);
  box(c,ink,cx-8,y-34,17,5); box(c,"#fac557",cx-7,y-33,15,3);
  box(c,ink,cx-2,y-30,5,4); box(c,"#e59d3f",cx-1,y-29,3,2);
}

function bearing(c,cam,heart,tick) {
  if (!heart) return;
  const centerX=cam.width/2, centerY=cam.height/2;
  const dx=heart.x*TILE+12-cam.x-centerX;
  const dy=heart.y*TILE+12-cam.y-centerY;
  const factor=Math.max(Math.abs(dx)/(centerX-15),Math.abs(dy)/(centerY-15));
  if (factor<=1) return;
  const x=round(centerX+dx/factor), y=round(centerY+dy/factor);
  c.save(); c.translate(x,y);
  box(c,ink,-9,-7,18,14); box(c,ink,-7,-9,14,18);
  c.drawImage(icon(6),-8,-8,16,16);
  c.rotate(Math.atan2(dy,dx));
  const n=10+round(Math.sin(tick*.3));
  for (let i=0;i<4;i++) box(c,"#ff9c95",n+i,i-3,1,7-2*i);
  c.restore();
}

export function drawMine(ctx,m,t,fx,time,quiet) {
  const c=ctx;
  const cam=camera(m,c);
  const {x,y,width,height}=cam;
  const clock=quiet?0:time;
  const tick=floor(clock*12);
  const pal=biomes[(m.layer-1)%biomes.length];
  const x0=Math.max(0,floor(x/TILE)-1);
  const y0=Math.max(0,floor(y/TILE)-1);
  const x1=Math.min(m.w,Math.ceil((x+width)/TILE)+1);
  const y1=Math.min(m.h,Math.ceil((y+height)/TILE)+1);
  const px=round(m.p.x*TILE), py=round(m.p.y*TILE);
  c.save();
  c.imageSmoothingEnabled=false;
  cavern(c,cam,pal,clock);
  sky(c,cam,pal,m.seed,clock);
  c.translate(-x,-y);
  if (y<5*TILE) minehead(c,m,tick);
  for(let j=y0;j<y1;j++) for(let i=x0;i<x1;i++) block(c,m,i,j,pal,tick);

  // Mineral light is laid over adjacent tiles. No offscreen tiles or
  // entities are painted. Glimmers are staggered to avoid flashing.
  for(let j=y0;j<y1;j++) for(let i=x0;i<x1;i++) {
    const id=m.tiles[j*m.w+i];
    if(!luminous[id]) continue;
    const dx=i*TILE+12, dy=j*TILE+12;
    const n=noise(i,j,m.seed);
    const radius=id===6?39:id===8?24:17;
    glow(c,luminous[id],dx,dy,radius+round(2*Math.cos(tick*.25+n)));
    if ((tick+n)%42<3) star(c,dx+4,dy-5,ivory);
  }

  // Vignette deepens as the roof blocks out daylight. A flare lights
  // the whole room, including distant creatures and unexplored seams.
  const darkness=clamp((py-TILE*5)/140,0,1);
  if (m.light>0) {
    box(c,"#ffc68617",x,y,width,height);
    glow(c,"#ffae4d",px,py-23,124);
  } else if (darkness>0) {
    const shade=c.createRadialGradient(px,py-14,27,px,py-14,height*.85);
    shade.addColorStop(0,"#070e1b00");
    shade.addColorStop(.45,"#070e1b33");
    shade.addColorStop(1,"#070e1b88");
    c.globalAlpha=darkness;
    box(c,shade,x,y,width,height);
    c.globalAlpha=1;
  }
  glow(c,"#ffbf5a",px+m.p.face*13,py-19,48);
  for(const mob of m.mobs) {
    if(mob.x<x0||mob.x>x1||mob.y<y0||mob.y>y1) continue;
    creature(c,mob,tick);
  }
  miner(c,m,t,tick);
  if (m.p.hurt>0) marks(c,px,py-11,13,"#fc8686");
  if (m.chip) cracking(c,m.chip,tick);
  for(const e of fx) effect(c,e,quiet);
  c.translate(x,y);
  bearing(c,cam,m.heart,tick);
  c.restore();
}
