// Lantern Vale. Coordinates are pixels in a 32-unit cell. Art grows upward
// from the feet, leaving ground around small objects visible to pathfinders.
// The small atlas is built on demand and has a fixed size across all maps.
import {drawLook} from "./vale-look.mjs";

const ink = "#151d34", shade = "#262942", cream = "#fff0bd", gold = "#ffc458";
const mint = "#84efcf", teal = "#28888d", blue = "#4966b0", plum = "#924989";
const log = "#935435", bark = "#5d3641", pine = "#1d4650", plank = "#ce844d";
const shadow = "#0a172f66", white = "#ffffee";

function pixels(ctx) {
  return (x, y, w, h, color) => {
    ctx.fillStyle = color;
    ctx.fillRect(x, y, w, h);
  };
}

function star(p, x, y, r = 2, color = cream) {
  p(x - r, y, r * 2 + 1, 1, color);
  p(x, y - r, 1, r * 2 + 1, color);
  p(x, y, 1, 1, white);
}

function halo(p, x, y, warm = false) {
  p(x-6, y-4, 13, 9, warm ? "#ffb44223" : "#69fcff20");
  p(x-4, y-6, 9, 13, warm ? "#ffca421e" : "#74ffee19");
  p(x-3, y-3, 7, 7, warm ? "#ffd65942" : "#70ffdb43");
}

function lamp(p, x, y, phase) {
  halo(p, x, y, true);
  p(x-3,y-3,7,7,ink);
  p(x-1,y-5,3,10,bark);
  p(x-2,y-2,5,5,phase === 1 ? "#ff9933" : gold);
  p(x-1,y-2,2,4,cream);
  p(x,y,1,1,white);
}

function base(p, w = 20) {
  p(16-w/2,26,w,4,shadow);
  p(18-w/2,25,w-4,6,"#11182835");
}

function bloom(p, x, y, color) {
  p(x, y, 1, 4, "#418756");
  p(x-1, y+2, 1, 1, "#92c35b");
  p(x-1, y, 3, 1, color);
  p(x, y-1, 1, 3, color);
  p(x, y, 1, 1, gold);
}

const terrain = {
  grass:  ["#457e69","#397360","#548d6a","#81b770"],
  path:   ["#bd915e","#ac7b53","#c99d68","#e4bd79"],
  sand:   ["#d5b576","#bb945c","#ddb97d","#f6d699"],
  rock:   ["#49526a","#3c435a","#56637a","#7a8396"],
  bridge: ["#644046","#332c40","#c77d49","#f0a65c"],
  meadow: ["#679953","#50834f","#78a95f","#b0d366"],
  moss:   ["#286262","#225456","#357067","#60a581"],
  snow:   ["#c3e2e8","#a5c8dc","#d6eae9","#f4fffa"],
  water:  ["#235584","#234978","#2d6993","#539db1"],
};
const grounds = Object.keys(terrain);
function paintGround(p, kind, variation, phase) {
  const [fill, lo, mid, hi] = terrain[kind];
  let n = (variation + 5) * 997;
  const rnd = range => {
    n = (Math.imul(n,1664525) + 1013904223) >>> 0;
    return Math.floor(n / 4294967296 * range);
  };
  p(0,0,32,32,fill);
  if (kind === "bridge") {
    p(0,0,32,32,lo);
    for (let x=0; x<32; x+=8) {
      p(x,0,7,32,mid);
      p(x,0,1,32,hi);
      p(x+6,0,1,32,log);
      p(x+3,1+rnd(18),1,6+rnd(7),log);
      for (const y of [3,27]) {
        p(x+2,y,3,2,fill);
        p(x+2,y,2,1,"#edce8b");
      }
    }
    return;
  }
  if (kind === "water") {
    for (let i=0; i<4; i++) {
      const x=rnd(18), y=2+i*8+rnd(3);
      const offset=[0,2,3,1][(phase+i)%4];
      p(x,y,12,3,i%2 ? mid : lo);
      p(x+offset,y-1,6,1,hi);
      p(x+offset+6,y,2,1,hi);
      if (i === (phase+variation)%4) p(x+offset+3,y-1,2,1,"#b7f5ea");
    }
    if (variation === 2 || variation === 9) {
      const y=15+Number(phase===1);
      p(9,y+1,13,7,lo); p(8,y+1,10,4,"#347967"); p(9,y,8,4,"#61ad69");
      p(9,y+1,4,1,"#a9d963"); p(18,y+4,7,3,"#469569");
      p(12,y-2,4,3,"#f59ba9"); p(13,y-3,2,2,"#ffe3c8");
    }
    return;
  }
  const green=kind==="meadow" || kind==="grass" || kind==="moss";
  for (let i=0; i<9; i++) {
    const x=rnd(25), y=2+rnd(27);
    p(x,y,2+rnd(6),1+rnd(2),i%3 ? mid : lo);
    if (green && i%3===0) {
      p(x+1,y-1,1,2,lo); p(x+2,y-2,1,2,hi); p(x+4,y-1,1,1,hi);
    } else if (i%4===0) p(x+1,y-1,2,1,hi);
  }
  if (kind==="rock") {
    const x=9+rnd(9), y=10+rnd(10);
    p(x-5,y,7,1,lo); p(x+1,y-4,2,5,lo); p(x+3,y-4,4,1,lo); p(x,y-4,1,4,mid);
  }
  if (kind==="sand" && variation%3===0) {
    p(9,12,9,1,lo); p(17,11,4,1,lo); p(6,13,5,1,hi);
  }
  if (kind==="snow" && variation%2===1) star(p,9+rnd(12),6+rnd(20),1,white);
  if (kind==="moss" && variation%3===1) {
    for (const [x,y] of [[11,15],[16,18]]) {
      p(x,y,2,4,"#c1cf9d"); p(x-2,y,6,2,teal); p(x-1,y-1,4,2,mint);
    }
  }
  if ((kind==="meadow" && variation%3!==0) || (kind==="grass" && variation===4)) {
    for (let i=0; i<3; i++) bloom(p,4+rnd(24),3+rnd(22),["#ffd651","#ffecc8","#f598a2"][(variation+i)%3]);
  }
}

function boulder(p,x,y,w,h,bright=false) {
  const rim=bright ? "#b6baca" : "#8992ac";
  p(x+3,y,w-6,h,ink);
  p(x,y+4,w,h-5,ink);
  p(x+2,y+2,w-4,h-3,"#454b68");
  p(x+1,y+4,w-5,h-7,"#69738c");
  p(x+4,y+1,w-8,3,rim);
  p(x+2,y+4,4,2,rim);
  p(x+w-6,y+5,2,h-8,"#535977");
}

function stone(p,variation,cliff) {
  base(p,28);
  if (cliff) {
    const y=2-variation%4*2;
    boulder(p,4,y,24,26-y);
    p(7,y+8,2,10,"#575c75"); p(18,y+4,2,5,"#454b68");
    p(20,y+9,2,9,"#454b68");
    p(7,y,12,2,"#619369"); p(12,y-1,6,2,"#87b966");
    p(8,y+1,3,4,"#4d805b");
    if (variation%2) p(14,y+2,2,6,"#619369");
  } else boulder(p,8,11,18,16,true);
  boulder(p,1,17,14,12);
  boulder(p,18,19,13,11,true);
  if (!cliff) {
    p(11,16,3,3,"#b9c8da"); p(14,18,2,2,"#e2e7ec");
    p(21,24,3,2,"#d0cfda");
  }
}

const leaves = [
  ["#143748","#1e5050","#2e7360","#549458","#92bc60"],
  ["#143748","#1d4952","#236368","#358777","#79b36d"],
  ["#38334b","#6e4042","#ad5f3d","#df873e","#ffc95a"],
  ["#19334b","#225361","#377f79","#60a088","#9ad7a8"],
];
function tuft(p, x, y, w, colors) {
  const [deep,lo,mid,hi,top]=colors;
  p(x+4,y,w-8,13,deep); p(x+1,y+3,w-2,12,deep); p(x,y+6,w,7,deep);
  p(x+2,y+4,w-4,9,lo); p(x+4,y+11,w-8,4,lo);
  p(x+2,y+4,w-6,6,mid); p(x+4,y+2,w-8,7,mid);
  p(x+4,y+1,w-9,4,hi); p(x+2,y+4,5,3,hi);
  p(x+6,y,w-13,2,top); p(x+4,y+3,2,2,top);
  p(x+9,y+8,3,2,hi); p(x+w-5,y+6,2,2,mid);
}

function tree(p,v,phase) {
  const colors=leaves[[0,0,1,0,1,2,0,3][v]];
  base(p,26);
  p(11,8,10,20,ink); p(7,26,17,3,ink);
  p(12,13,8,14,bark); p(12,19,3,8,log); p(9,26,6,2,log);
  p(17,22,2,4,"#432f3c");
  p(7,13,5,7,bark); p(9,17,6,4,bark);
  tuft(p,1,3,18,colors); tuft(p,12,3,19,colors);
  tuft(p,6,-4,21,colors);
  tuft(p,7+(phase===1 ? 1 : 0),-10-(v%2)*2,17,colors);
  if (v===3 || v===6) {
    for (const [x,y] of [[6,9],[19,5],[22,12]]) {
      p(x,y,3,3,"#ca5653"); p(x,y,2,1,"#ffce74");
    }
  }
  if (v%2===0) {
    p(3+phase*2,15+phase*4,2,1,colors[4]);
    p(4+phase*2,16+phase*4,1,1,colors[3]);
  }
}

function resource(p,kind,phase,seed) {
  if (kind==="wood") {
    base(p,26);
    for (const [x,y] of [[3,18],[14,19],[8,11]]) {
      p(x,y,15,9,ink); p(x+1,y+1,13,7,bark); p(x+1,y+1,11,4,log);
      p(x+1,y+1,10,1,plank); p(x+10,y+1,4,7,"#ecad62");
      p(x+9,y+2,6,5,"#ecad62"); p(x+11,y+3,2,3,log);
      p(x+4,y+4,4,1,bark);
    }
    p(6,12,4,3,"#629753"); p(5,11,3,2,"#a7d460");
  } else if (kind==="herb") {
    base(p);
    for (const [x,y] of [[10,22],[18,21],[13,15]]) {
      p(x-1,y-2,5,7,pine); p(x,y-4,3,17-(y-12),"#315950");
      p(x-5,y+2,6,4,"#448a50"); p(x-6,y+1,5,3,"#a1ce56");
      p(x+2,y,6,5,"#589f46"); p(x+6,y-1,3,3,"#c0df61");
      bloom(p,x+1,y-4,seed%2 ? cream : "#ff96b5");
    }
  } else if (kind==="crystal") {
    base(p,24);
    for (const [x,y,w] of [[5,15,7],[18,11,8],[11,4,10]]) {
      p(x,y+4,w,24-y,ink); p(x+2,y+2,w-4,4,ink); p(x+3,y,w-6,2,ink);
      p(x+1,y+5,w-2,20-y,"#6162bc");
      p(x+1,y+5,3,16-y,"#50c5dd"); p(x+2,y+3,w-4,5,"#8becea");
      p(x+3,y+1,2,6,white); p(x+2,y+8,1,4,"#b5fffd");
      p(x+3,22,3,4,"#8a75ed");
    }
    if (phase<3) star(p,22,4,phase===1 ? 3 : 1,white);
  } else if (kind==="fish") {
    const y=[13,11,12,15][phase];
    p(1,21,29,3,"#162f5966"); p(3,23,12,1,"#77d6d8"); p(22,22,7,1,"#94ece2");
    p(9,y+1,16,7,ink); p(12,y,10,9,ink);
    p(5,y,4,9,ink); p(3,y-1,3,4,ink); p(3,y+6,3,4,ink);
    p(5,y+2,6,4,"#de6143"); p(4,y+1,2,2,gold); p(4,y+6,2,2,gold);
    p(10,y+2,14,5,"#ef8a41"); p(12,y+1,9,4,gold); p(12,y+6,10,2,cream);
    p(19,y+2,3,3,white); p(20,y+3,2,2,ink); p(12,y+4,4,2,"#db5143");
    p(24,12-phase*3,2,2,"#cdf9ff"); p(28,16-phase*3,1,1,"#cdf9ff");
  }
}

const natural = ["tree","cliff","stone","wood","herb","crystal","fish"];
let atlas;
const filled = new Set();
function stamp(ctx, slot, x, y, render) {
  if (atlas === undefined) {
    const surface = ctx.canvas?.ownerDocument?.createElement("canvas") ??
      (typeof OffscreenCanvas === "function" ? new OffscreenCanvas(512,1664) : null);
    if (surface) {
      // 192 ground frames and 7 x 32 prop frames. Each frame has 32px
      // headroom. Bound the atlas even when a world contains many seeds.
      surface.width=512;
      surface.height=1664;
    }
    atlas=surface?.getContext("2d") ?? null;
  }
  if (!atlas || !ctx.drawImage) {
    ctx.save(); ctx.translate(x,y); render(pixels(ctx)); ctx.restore();
    return;
  }
  const u=(slot%16)*32, v=Math.floor(slot/16)*64;
  if (!filled.has(slot)) {
    atlas.save(); atlas.translate(u,v+32);
    render(pixels(atlas));
    atlas.restore();
    filled.add(slot);
  }
  if (slot<192) ctx.drawImage(atlas.canvas,u,v+32,32,32,x,y,32,32);
  else ctx.drawImage(atlas.canvas,u,v,32,64,x,y-32,32,64);
}

export function tile(ctx,kind,x,y,seed=0,t=0) {
  let idx=grounds.indexOf(kind);
  if (idx<0) { idx=0; kind="grass"; }
  const variation=(Math.imul(seed|0,0x9e3779b1)>>>28);
  const phase=kind==="water" ? ((Math.floor(t*3)+variation)&3) : 0;
  stamp(ctx,idx*16+variation+phase*16,Math.round(x),Math.round(y),
    p=>paintGround(p,kind,variation,phase));
}

const schemes = {
  market:   ["#983e52","#d65555","#fa8660"],
  workshop: ["#48516f","#5d768e","#90b2bb"],
  garden:   ["#33735b","#69a55c","#a9ce5f"],
  inn:      ["#883d48","#c55742","#fb8e46"],
  tower:    ["#514681","#6961ae","#aa94f1"],
};

function flag(p,x,y,color,phase) {
  const swing=phase===2 ? 1 : 0;
  p(x,y,2,12,ink); p(x,y-1,2,2,gold);
  p(x+2,y+1,6,6,ink); p(x+7,y+2+swing,4,5,ink);
  p(x+2,y+1,5,4,color); p(x+6,y+2+swing,4,3,color);
  p(x+2,y+1,2,2,cream);
}

function roof(p,y,colors,striped) {
  const [dark,mid,light]=colors;
  for (let i=0;i<5;i++) {
    const x=9-i*2, top=y+i*3, width=32-2*x;
    p(x-1,top-1,width+2,6,ink);
    p(x,top,width,4,dark);
    p(x,top,width-2,3,mid);
    p(x,top,width-4,1,light);
    for (let j=x+3+i%2*2;j<28-x;j+=6) p(j,top+1,1,2,dark);
    if (striped) {
      p(13-i,top,3+i,4,cream);
      p(20+i,top,2+i,4,"#e4b27c");
      if (i>2) p(7-i,top,3,4,cream);
    }
  }
  p(0,y+15,32,2,ink);
  p(1,y+15,30,1,dark);
}

function windowPane(p,x,y) {
  p(x,y,6,8,bark); p(x+1,y+1,4,5,"#ffc058");
  p(x+1,y+1,4,2,cream); p(x+3,y,1,7,log); p(x,y+3,6,1,log);
  p(x-1,y+7,8,1,plank);
}

const trims = {
  jade: ["#14515b","#2d9c80","#82edc5"],
  coral: ["#893449","#d2585d","#ff997b"],
  violet: ["#49316f","#8963ac","#dd9afa"],
  amber: ["#914525","#d97b2f","#ffdb5a"]
};
function town(p,kind,level,phase,trim) {
  const painted=Object.hasOwn(trims,trim);
  const colors=painted?trims[trim]:schemes[kind];
  base(p,30);
  if (!level) {
    // A marked building site. Each plot keeps its own pennant color.
    p(3,13,26,15,"#60443d"); p(4,14,24,12,"#916442");
    for (const x of [3,25]) for (const y of [8,20]) {
      p(x-1,y,6,10,bark); p(x,y,3,8,plank); p(x,y,4,2,cream);
    }
    p(7,19,15,4,log); p(7,19,15,1,plank); p(11,22,13,3,plank);
    p(11,22,13,1,"#efbc77");
    flag(p,14,0,colors[2],phase);
    return;
  }
  if (kind==="garden") {
    p(0,8,32,21,ink);
    p(1,9,30,18,bark);
    for (let j=0;j<3;j++) {
      const y=9+j*6;
      p(1,y,30,4,"#925938"); p(1,y,30,1,plank);
      for (let i=0;i<4;i++) {
        const x=5+i*7;
        p(x-2,y+2,5,2,bark);
        if ((i+j)%3>=level) continue;
        p(x,y-2,2,5,"#3e954a"); p(x-2,y-2,3,3,"#87c342");
        p(x+1,y-3,2,3,"#afdc47");
        if (level>1) bloom(p,x,y-4,[gold,"#ff9297",cream][j]);
      }
    }
    for (const x of [1,27]) {
      p(x,5,4,24,log); p(x,4,4,3,cream);
    }
    if (level===3) {
      p(3,0,26,3,bark); p(3,0,26,1,plank);
      for (let i=4;i<28;i+=5) {
        p(i,2,4,4,colors[0]); p(i-1,1,3,2,colors[1]);
        p(i,5,2,2,plum);
      }
    }
  } else if (kind==="market") {
    p(3,7,26,21,ink); p(5,9,22,16,bark);
    for (const x of [4,25]) {
      p(x,10,3,16,log); p(x,11,1,15,plank);
    }
    roof(p,1-level*2,colors,true);
    p(1,21,30,7,ink); p(2,22,28,5,log); p(2,21,28,2,plank);
    for (let i=0;i<level+1;i++) {
      const x=4+6*i, y=i%2 ? 18 : 17;
      p(x,y,5,4,[gold,"#ed7254",mint,"#a78ceb"][i]);
      p(x+1,y,2,1,cream); p(x+2,y-2,2,2,"#85ba58");
    }
    if (level>1) lamp(p,5,13,phase);
    if (level===3) flag(p,15,-14,gold,phase);
  } else if (kind==="tower") {
    const y=13-level*7;
    p(6,y,20,28-y,ink); p(8,y,16,26-y,"#747289");
    p(8,y,10,26-y,"#9a9aab");
    for (let j=0;j<level+1;j++) {
      p(9,22-j*6,14,1,"#615c76");
      p(11+j%2*5,23-j*6,2,4,"#b5b2ba");
    }
    p(12,19,8,9,ink); p(14,20,4,8,bark); p(15,21,1,6,plank);
    p(4,y-2,24,5,ink); p(5,y-1,22,2,"#b8abd0");
    for (const x of [5,12,19,24]) p(x,y-6,4,6,ink);
    p(7,y-8,18,7,"#3c3758"); p(12,y-8,8,7,"#bda6fa");
    p(15,y-8,3,7,cream);
    halo(p,16,y-4);
    if (level>1) {
      for (let i=0;i<6;i++) {
        const w=i*4+2, x=16-w/2;
        p(x-1,y-20+2*i,w+2,4,ink); p(x,y-20+2*i,w,2,colors[0]);
        p(x,y-20+2*i,w/2,2,colors[1]); p(x,y-20+2*i,2,1,colors[2]);
      }
      star(p,16,y-20,2,gold);
    } else flag(p,15,y-18,colors[2],phase);
  } else {
    const top=13-level*3;
    p(2,top,28,29-top,ink); p(3,top,26,27-top,"#b96c45");
    p(4,top,21,26-top,"#e4b070");
    p(4,top,22,3,"#b4794b");
    for (const x of [3,26]) p(x,top,3,28-top,bark);
    p(5,25,21,2,log);
    p(12,17,8,11,bark); p(13,18,6,10,ink);
    p(14,19,4,9,log); p(14,19,1,9,plank); p(17,23,1,1,gold);
    windowPane(p,6,17);
    if (level>1) windowPane(p,20,17);
    if (kind==="workshop" || level>1) {
      p(21,top-19,7,15,ink); p(22,top-18,5,13,bark);
      p(22,top-18,2,12,log); p(20,top-19,9,3,shade);
      p(21,top-19,7,1,"#a18581");
      p(23+phase,top-21-phase*2,4,3,"#f8e2c78c");
    }
    roof(p,top-15,colors,false);
    if (level===3) {
      p(10,top-8,12,10,bark); p(12,top-10,8,2,ink);
      windowPane(p,13,top-7);
    }
    if (kind==="inn") lamp(p,26,17,phase);
    else {
      p(22,18,10,11,ink); p(24,19,6,9,"#cc4732");
      p(25,21+phase%2,4,6,gold); p(26,24,2,3,cream);
      p(20,25,12,3,shade);
    }
  }
  if(painted){
    const top=kind==="tower" ? -9-level*7 : kind==="garden" ? 2 : 3-level*3;
    flag(p,4,top-10,colors[2],phase);
    p(3,25,4,4,ink);p(4,25,2,3,colors[2]);
    p(25,25,4,4,ink);p(26,25,2,3,colors[2]);
  }
  // Rivets keep the upgrade level readable even when the plot is crowded.
  for (let i=0; i<level; i++) {
    p(15-level*2+i*4,28,4,3,ink);
    p(16-level*2+i*4,28,2,2,gold);
  }
}

function relic(p,kind,f) {
  base(p);
  if (kind==="chest") {
    p(4,12,24,16,ink); p(7,10,18,4,ink);
    p(6,13,20,13,log); p(8,12,16,4,plank);
    p(5,18,22,2,ink);
    for (const x of [7,22]) {
      p(x,12,3,14,gold); p(x,13,1,5,cream);
    }
    p(12,17,8,6,bark); p(13,17,6,5,gold); p(15,18,2,3,ink);
    if (f!==2) star(p,24,10,f===1 ? 3 : 1);
  } else if (kind==="fire") {
    for (let i=0;i<8;i++) {
      p(5+i*3,19+i,5,3,ink); p(5+i*3,27-i,5,3,bark);
      p(5+i*3,26-i,4,1,plank);
    }
    halo(p,16,17,true);
    p(9,14,14,8,"#e4422e"); p(10+f,10,7,9,"#f78024");
    p(13+f,7,3,6,"#ffae32"); p(19,11+f,3,9,"#fc9723");
    p(12,16,9,7,gold); p(14,13+f%2,4,7,gold);
    p(15,18,4,5,cream); p(20-f,10-f*3,2,2,gold);
    p(11+f,6-f*2,1,2,"#ffde71");
  } else {
    const grand=kind==="shrine";
    p(3,24,26,5,ink); p(5,24,22,3,"#777190");
    p(6,20,20,5,shade); p(7,20,18,2,"#afaac0");
    if (grand) {
      for (const x of [3,24]) {
        p(x,1,5,22,ink); p(x+1,2,3,19,"#727595"); p(x+1,4,1,13,"#afacbf");
        p(x-1,-2,7,5,ink); p(x,-2,5,3,gold);
      }
      p(1,-6,30,4,ink); p(3,-8,26,4,"#545377");
      p(6,-10,20,4,"#aaa1b1"); p(10,-12,12,3,"#dad4c9");
      star(p,16,-7,3,gold);
    }
    const y=grand ? 8+f%2 : 11;
    halo(p,16,y);
    for (let i=-4;i<=4;i++) {
      const w=5-Math.abs(i);
      p(16-w,y+2*i,w*2,2,pine);
      p(17-w,y+2*i,w,2,mint);
      if (w>1) p(16,y+2*i,w-1,2,teal);
    }
    star(p,14,y-2,f===2 ? 3 : 1);
  }
}

// Actor parts are separate so feet, carried lights, heads and tails can
// follow independent beats. The portrait color follows the coat in motion.
const coats = {
  mira: ["#54366f","#984b8f","#f18897","#ffda57","#6c3543","#f0ac87"],
  pip:  ["#255454","#469165","#99cd5b","#f07542","#91442e","#ec9a60"],
  orin: ["#843e33","#c16235","#f09c43","#7fbaca","#9ba1aa","#ad6a50"],
};

function walker(p, kind, f, facing, moving, blink) {
  const [dark,coat,high,scarf,hair,skin] = coats[kind];
  const back=facing==="up", side=facing==="left" || facing==="right";
  const a=moving ? [0,2,0,-1][f] : 0;
  const b=moving ? [0,-1,0,2][f] : 0;
  const y=moving ? -(f%2) : (f===2 ? 1 : 0);
  for (const [x,s] of [[10,a],[17,b]]) {
    p(x,21-s,6,8,ink); p(x+1,21-s,4,6,bark);
    p(x+1,26-s,4,1,plank);
    if (side) p(x+4,26-s,3,3,ink);
  }
  if (side || moving) {
    p(1,15+y,11,4,ink); p(3,15+y,9,3,scarf);
    p(1,14+y+f%2,4,3,scarf);
  }
  p(8,12+y,16,13,ink); p(6,16+y,20,6,ink);
  p(9,15+y,14,8,dark); p(11,16+y,10,6,coat);
  p(7,17+y,4,4,coat); p(21,17+y,4,4,coat);
  p(7,19+y,3,2,skin); p(22,19+y,3,2,skin);
  p(10,15+y,12,3,scarf); p(10,21+y,12,2,bark);
  p(15,21+y,3,2,gold); p(11,17+y,3,5,scarf);
  if (back || side) {
    p(back ? 10 : 5,16+y,back ? 12 : 6,8,ink);
    p(back ? 11 : 6,17+y,back ? 10 : 4,6,log);
    p(back ? 12 : 6,18+y,back ? 8 : 4,2,plank);
    p(back ? 15 : 7,19+y,2,2,gold);
  }
  p(8,2+y,16,15,ink); p(6,5+y,20,9,ink);
  p(9,3+y,14,13,coat); p(7,6+y,18,7,dark);
  p(10,1+y,12,2,ink); p(10,3+y,10,2,high);
  if (!back) {
    const x=side ? 13 : 10;
    p(x,7+y,12,8,hair); p(x+1,9+y,10,6,skin);
    p(x,8+y,3,2,hair); p(x+5,8+y,3,1,hair);
    for (const eye of (side ? [x+7] : [x+2,x+8])) {
      p(eye,11+y,2,blink ? 1 : 3,ink);
      if (!blink) p(eye,11+y,1,1,white);
    }
    p(x+1,13+y,1,1,"#dc7364");
  } else {
    p(9,7+y,14,7,coat); p(16,5+y,2,6,dark);
    p(10,8+y,2,4,high);
  }
  if (kind==="mira") {
    p(4,3+y,24,5,ink); p(5,4+y,22,3,plum);
    p(10,-2+y,13,6,ink); p(12,-4+y,8,3,ink);
    p(11,-1+y,10,5,plum); p(14,-3+y,5,2,high);
    p(7,4+y,17,1,gold); star(p,8,4+y,2,cream);
  } else if (kind==="pip") {
    p(6,4+y,21,4,ink); p(7,4+y,19,2,high);
    p(12,-3+y,3,6,pine); p(14,-3+y,6,3,high);
    p(16,-4+y,4,1,cream); p(9,6+y,3,2,gold);
  } else if (kind==="orin") {
    p(8,1+y,16,5,ink); p(9,2+y,14,3,hair);
    p(10,4+y,12,1,cream);
    if (!back) {
      p(9,13+y,14,4,hair); p(11,16+y,10,3,hair);
      p(12,13+y,9,2,cream); p(15,14+y,3,1,bark);
      for (const x of [10,17]) {
        p(x,5+y,5,4,ink); p(x+1,5+y,3,3,gold); p(x+1,5+y,2,1,cream);
      }
    }
  }
}

// Each glyph occupies two square pixels. Eyes have separate open and
// sleeping expressions. Ground contact is set by the caller, not row count.
const beasts = {
  fox: [
    "     #      # ",
    "     #o#  #o# ",
    "     #wh##hw# ",
    "  ww #oooooo# ",
    " #ww#ohhoohho#",
    " #oo#oEooooEo#",
    "#hooooww##wwo#",
    "#oooooowwwwo# ",
    " #hhoorfrrf#  ",
    "  ##oowwwwo#  ",
    "    #hh##hh#  ",
  ],
  owl: [
    " #         # ",
    " #h# #### #h#",
    " #ohhooooho# ",
    "##owwwowwwo##",
    "#hwwEwwwEwwh#",
    "#hwwwwgwwwwh#",
    "#ohwwgggwwho#",
    "#hoohwwwhooh#",
    " #ohwhrhwho# ",
    "  #owwwwwo#  ",
    "   #gh##hg#  ",
  ],
  slime: [
    "     vvv     ",
    "   vvvvvvv   ",
    "  vvvvvvvvb  ",
    " vvwvvvvvbbb ",
    "vvwvvEvvvEvbb",
    "vvvvvvvvvvvvb",
    "vbbvvvbrrvvbb",
    "bbbvvvvvvbbbb",
    " bbbbbbbbbbb ",
  ],
  boar: [
    "   h# #h#    ",
    "  #ohhhho## #",
    " #hhhhhooohh#",
    "#ohhhhhohoho#",
    "#hhhoohhEohE#",
    "#hhhhhwhhrrr#",
    "#hhhhhhwwr#r#",
    " #h##hohwwrr#",
    " #h# #hh#hh# ",
  ],
  wisp: [
    "      b   ",
    "     bv   ",
    " b  bvv   ",
    "  bbvvvb  ",
    "  bvvwvvb ",
    " bvvvvvvvb",
    " bvwEvvEvb",
    " bvvvwwvvb",
    "  bvvvvvb ",
    "   bbbbb  ",
    "    bbb   ",
  ],
  warden: [
    "  g         g  ",
    "  g  g   g  g  ",
    "  gggg   gggg  ",
    "   ooo o ooo   ",
    "    hhggghh    ",
    "  ##hhvvvhh##  ",
    " #bhhggggghhb# ",
    "#vbhoEhhhEohbv#",
    "bhbhhw###whhbhb",
    "hhhggowwwohgghh",
    "hhhbbgvwvghbbhh",
    "#bhhhbvgvbhhhb#",
    " #h#hgvgvgh#h# ",
    "    hhh hhh    ",
  ],
};
const beastColors = {
  fox:    ["#923d36","#f77736","#ffe9b0","#612f41","#ea5748"],
  owl:    ["#504363","#a26f69","#f9ddac","#393659","#d88d62"],
  slime:  ["#215674","#569aa2","#fcffe8","#286d9e","#f27e87"],
  boar:   ["#683b51","#b36554","#ffeeaf","#422f46","#e6877c"],
  wisp:   ["#4447a2","#519bcb","#feffff","#6264c8","#ea77c3"],
  warden: ["#4e496a","#ae785b","#fcd79a","#287284","#e6877c"],
};
function creature(p,kind,f,asleep,blink,tamed,moving) {
  const [h,o,w,b,r]=beastColors[kind];
  const colors={h,o,w,b,r,v:mint,g:gold,f:gold,"#":ink,E:ink};
  const rows=beasts[kind];
  const floating=kind==="wisp" || kind==="owl";
  const bob=asleep ? 0 : floating ? [0,-2,-3,-1][f] : moving ? -(f%2)*2 : Number(f===1);
  const top=28-rows.length*2+bob-(floating ? 3 : 0);
  const left=16-rows[0].length;
  if (kind==="wisp") halo(p,16,top+13);
  for (let j=0;j<rows.length;j++) {
    for (let i=0;i<rows[j].length;i++) {
      const c=rows[j][i];
      if (c===" ") continue;
      const x=left+i*2, y=top+j*2;
      if (c!=="#") {
        if (!rows[j-1]?.[i]?.trim()) p(x,y-1,2,1,ink);
        if (!rows[j+1]?.[i]?.trim()) p(x,y+2,2,1,ink);
        if (!rows[j][i-1]?.trim()) p(x-1,y,1,2,ink);
        if (!rows[j][i+1]?.trim()) p(x+2,y,1,2,ink);
      }
      if (c==="E" && (asleep || blink)) {
        p(x,y,2,1,w); p(x,y+1,2,1,ink);
      } else if (c==="E" && kind==="warden") p(x,y,2,2,"#ff9761");
      else p(x,y,2,2,colors[c]);
    }
  }
  if (asleep) {
    p(23,top-2-f,5,1,cream); p(25,top-1-f,2,2,cream); p(23,top+1-f,5,1,cream);
  } else if (tamed) {
    p(12,top-6,3,3,"#ff7491"); p(16,top-6,3,3,"#ff7491");
    p(13,top-4,5,2,"#ff7491"); p(14,top-2,3,1,"#ff7491");
    p(13,top-6,1,1,cream);
  } else if (kind==="wisp" || kind==="warden") {
    star(p,6,top+7-f,f===1 ? 2 : 1,mint);
  }
}

export function sprite(ctx,kind,x,y,t=0,opts={}) {
  const {level=1,seed=0,asleep=false,tamed=false,moving=false,facing="down",flash=false}=opts;
  const variation=Math.imul(seed|0,0x9e3779b1)>>>29;
  const f=(Math.floor(t*(moving ? 8 : 3))+variation)&3;
  const blink=(Math.floor(t*10)+variation*3)%39===0;
  x=Math.round(x); y=Math.round(y);
  const group=natural.indexOf(kind);
  if (group>=0) {
    const phase=kind==="stone" || kind==="wood" || kind==="cliff" || kind==="herb" ? 0 : f;
    stamp(ctx,192+group*32+variation*4+phase,x,y,p=>{
      if (kind==="tree") tree(p,variation,phase);
      else if (kind==="cliff" || kind==="stone") stone(p,variation,kind==="cliff");
      else resource(p,kind,phase,variation);
    });
  } else {
    ctx.save();
    ctx.translate(x,y);
    const p=pixels(ctx);
    if (Object.hasOwn(schemes,kind)) town(p,kind,Math.max(0,Math.min(3,level|0)),f,opts.trim);
    else if (kind==="chest" || kind==="waystone" || kind==="shrine" || kind==="fire") relic(p,kind,f);
    else {
      const player=kind==="hero" || kind==="peer";
      const actor=player || Object.hasOwn(coats,kind);
      base(p,actor ? 22 : 18);
      if (facing==="left") {
        ctx.translate(32,0);
        ctx.scale(-1,1);
      }
      if (player) drawLook(p,opts.look,f,facing,moving,blink,kind==="peer");
      else if (actor) walker(p,kind,f,facing,moving,blink);
      else if (Object.hasOwn(beasts,kind)) creature(p,kind,f,asleep,blink,tamed,moving);
    }
    ctx.restore();
  }
  if (flash) {
    const p=pixels(ctx);
    star(p,x+6,y+6,3,white);
    star(p,x+25,y+16,3,gold);
    star(p,x+11,y+24,2,mint);
    p(x+7,y+4,18,21,"#fff6ae36");
  }
}
