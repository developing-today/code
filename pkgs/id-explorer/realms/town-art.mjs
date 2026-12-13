// Ground anchors in the same pixel grid as the overlay buttons.
export const lots = [[84,88],[256,88],[428,88],[84,207],[256,207],[428,207]];
export const people = [[170,152],[342,152],[170,232]];
const ink = "#17182c", shadow = "#342440", slate = "#49516b", stone = "#8195a3";
const wood = "#93533c", bark = "#542f34", pine = "#cd8050", honey = "#ffc46b";
const gold = "#ed9a3d", light = "#fff1af", moss = "#3d8f75", leaf = "#98df92";

function dice(seed) {
  return n => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return Math.floor(seed / 4294967296 * n);
  };
}

// One-pixel steps keep silhouettes sharp under nearest-neighbor scaling.
function brush(ctx) {
  function r(color, x, y, w=1, h=1) {
    ctx.fillStyle = color;
    ctx.fillRect(Math.round(x), Math.round(y), w, h);
  }
  function line(c, x, y, u, v, size=1) {
    const d = Math.max(1, Math.abs(x-u), Math.abs(y-v));
    for (let i=0; i<=d; i++) r(c, x+(u-x)*i/d, y+(v-y)*i/d, size, size);
  }
  function glow(x, y, radius, color) {
    const g = ctx.createRadialGradient(x,y,0,x,y,radius);
    g.addColorStop(0,color);
    g.addColorStop(1,color.slice(0,7)+"00");
    r(g,x-radius,y-radius,radius*2,radius*2);
  }
  return {ctx,r,line,glow};
}

function lantern({r,glow}, x,y) {
  r(ink,x-3,y-4,7,8); r(bark,x-2,y-3,5,6);
  r(gold,x-2,y-2,5,5); r(light,x-1,y-2,3,4);
  r(pine,x-2,y-5,5); r(honey,x,y-6);
  glow(x,y,14,"#ffac4348");
}

function fir({r},x,y,n,shade,tip) {
  r(shade,x-1,y-n,2,n);
  for (let i=0; i<13; i++) {
    const w = 1 + Math.floor(i*.39*n/24);
    const top = y-n+Math.floor(i*n/17);
    r(shade,x-w,top,2*w+1,Math.floor(n/14)+1);
    r(tip,x-w,top,Math.ceil(w*.6),2);
    if (i%4===3) r(shade,x-w-2,top,2*w+5,1);
  }
}

// A homecoming changes the light over the canyon. Static sky phases
// preserve the color contrast of the action buttons and character art.
const skies = [
  ["#444885","#bb7390","#ffc58c","#fff2be"],
  ["#374778","#7166a0","#f19988","#ffe79b"],
  ["#1e203d","#3c4479","#7fa8c0","#d6f8ed"],
  ["#404e86","#ae87a4","#ffdda7","#fff5de"],
];
function grotto(b,rand,phase) {
  const {ctx,r,glow} = b;
  const sky = ctx.createLinearGradient(0,0,0,240);
  const [top,mid,base,sun]=skies[phase];
  for (const [t,c] of [[0,top],[.12,mid],[.24,base],
    [.39,"#446290"],[.7,"#213653"],[1,"#0f192c"]]) sky.addColorStop(t,c);
  r(sky,0,0,512,240);
  const night=phase===2;
  for (let i=0;i<42;i++) {
    const x=rand(512), y=6+rand(38), width=rand(44)+4, height=rand(2)+1;
    if(night) r("#a3dfed",x,y);
    else r("#ffd2ae56",x,y,width,height);
  }
  glow(171,32,53,night?"#77bbdb77":"#ffbe6a99");
  for (let y=-15;y<=15;y++) {
    const w = Math.round(Math.sqrt(225-y*y));
    r(sun,171-w,32+y,w*2+1,1);
  }
  // Deep ravine carved into the sunset. Distant outcrops support rooftops.
  for (const [i,color] of ["#846080","#514b74","#324465","#1b304e"].entries()) {
    for (let x=0;x<512;x+=4) {
      const height = 49+i*21+Math.sin(x/24+i*2)*9+Math.cos(x/14+i)*7;
      r(color,x,height+rand(6),4,137);
    }
    for (let j=0;j<28;j++) {
      const x=rand(512), y=63+i*20+rand(12);
      if (i!==1) fir(b,x,y,13+rand(17),color,color);
      else {
        const h=rand(19)+8;
        r(color,x,y-h,10,h+5);
        for (let k=0;k<6;k++) r(color,x+k-1,y-h-k,12-k*2);
        for(let k=0;k<3;k++) r(honey,x+rand(4)*2+1,y-h+2+rand(4)*3);
      }
    }
  }
  for (const side of [-1,1]) {
    for (let j=0;j<3;j++) {
      const c=["#3e3a61","#2a2c4d","#171d35"][j];
      for(let i=0;i<38-j*7;i++) {
        const x = side>0 ? i*4 : 508-i*4;
        const h = 16+rand(50)+j*5;
        r(c,x,0,4,Math.max(0,h-i*2));
        r(c,x,72+rand(32),4,160);
      }
      for(let k=0;k<20;k++) {
        const x=side>0 ? rand(52) : 510-rand(52);
        r("#445073",x,rand(26),1,13+rand(14));
      }
    }
  }
  // The water slips behind the boardwalks and down to the bottom pool.
  for (const x of [154,321,478]) {
    const y=x===478 ? 82 : 61;
    for(let i=0;i<24;i++) {
      r(["#32829d","#6eb1bf","#449bb6","#234f77"][rand(4)],x+i,y+rand(5),1,240-y);
    }
    r("#202d54ba",x,y+8,24,162);
    r("#a6e2d9",x-1,y,24,2);
    for(let i=0;i<18;i++) r("#a6e2d981",x+rand(24),y+rand(156),1,4+rand(16));
  }
  r("#173c55",0,218,512,22);
  for (let i=0;i<165;i++) r(["#296379","#3d7587","#254e69"][rand(3)],rand(512),218+rand(22),2+rand(18));
}

function platform(b,rand,x,y,w,drop) {
  const {r,line}=b;
  const color=["#324563","#232f4a","#293957","#2c3c55"];
  const count=Math.floor(w/6);
  for (let i=0;i<count;i++) {
    const h=drop+rand(10)-Math.round(Math.abs(count/2-i)*1.4);
    r(ink,x+6*i,y,7,h+4);
    r(color[rand(4)],x+i*6,y,6,h);
    r("#4a5971",x+i*6,y,1,Math.floor(h*.6));
    if(i%2===1) r("#141f36",x+i*6,y+h/2,5);
    if(i%5===2) {
      const a=x+6*i, len=8+rand(32);
      r("#276460",a,y,1,len);
      for(let j=2;j<len;j+=4) r(j%8===2 ? moss : "#3c7166",a+(j%8===2?-2:1),y+j,2,3);
    }
  }
  r("#134445",x,y-2,w,6);
  r(moss,x,y-3,w,3);
  r(leaf,x+1,y-3,w-2,1);
  for(let j=0;j<44;j++) {
    const a=x+rand(w-6);
    r(j%2?moss:leaf,a,y-4-rand(2),2+rand(4),2);
    if (a<x+22 || a>x+w-24) {
      const f=rand(7)+3;
      r(leaf,a,y-f,1,f-2); r(j%2 ? honey : "#fd8b88",a-1,y-f,3,2);
    }
  }
  for (const a of [x+5,x+w-6]) {
    r(ink,a-1,y-18,3,18);
    line(pine,a-1,y-18,a-1,y-4);
    lantern(b,a,y-19);
  }
}

function bridge({r,line},x,y,w) {
  r(ink,x,y,w,8);
  r(wood,x,y+3,w,3); r(pine,x,y+3,w);
  for (let a=x;a<x+w;a+=9) {
    r(pine,a,y,8,3); r(honey,a,y,6);
  }
  for (let a=x;a<x+w;a+=36) {
    r(bark,a,y-14,4,23);
    r(pine,a,y-14,1,20); r(honey,a-1,y-14,6);
    r(ink,a+1,y+5,2,2);
    line(bark,a+2,y+7,a+14,y+18,3);
    line(wood,a+1,y+6,a+13,y+17,2);
    const span=Math.min(36,x+w-a);
    for(let k=0;k<span;k++) {
      const h=y-11+Math.round(Math.sin(k/span*Math.PI)*4);
      r(pine,a+k,h); r(bark,a+k,h+1);
    }
  }
}

function scenery(b,phase) {
  const {r,line}=b, rand=dice(7281);
  grotto(b,rand,phase);
  for (const x of [6,35,118,218,280,379,470,498]) fir(b,x,88,35+rand(38),"#16394a","#315759");
  for (const x of [188,318]) {
    for(const a of [x,x+8]) r(bark,a,86,3,64);
    for (let y=91;y<152;y+=6) r(pine,x,y,10,2);
    line("#e4aa6c",x+2,95,x+2,149);
  }
  bridge(b,18,152,478);
  bridge(b,88,232,342);
  for(const [x,y] of lots) {
    if(y>100) {
      for (let i=0;i<5;i++) fir(b,x-62+i*14,y,26+rand(33),"#10283c","#37635e");
    }
    platform(b,rand,x-66,y,132,y===88?37:42);
  }
  // Lift gate, ore cart and cable toward the deep levels.
  for (const x of [323,357]) {
    r(bark,x,178,5,54); r(wood,x,178,2,49);
  }
  r(bark,319,176,47,6); r(pine,319,176,47,2);
  for (const x of [333,351]) r(ink,x,182,2,35);
  lantern(b,342,183);
  r(ink,326,216,30,12);
  r(stone,327,217,28,2); r(slate,329,219,24,7);
  for (let i=0;i<13;i++) r(i%2?"#58caba":"#367b92",329+rand(20),211+rand(5),4,5);
  for (const x of [330,346]) {
    r(ink,x,226,7,6); r(stone,x+2,228,3,2);
  }
  for(const x of [0,48,126,306,379,470]) {
    fir(b,x,244,21+rand(19),"#0c192a","#21374b");
  }
}

// Each structure fits in its own 64px square, with the sill on row 61.
// The workshop panel and town use exactly the same building sprites.
function roof({r},x,y,w,h,palette) {
  const [low,mid,high]=palette;
  for(let j=0;j<h;j++) {
    const dx=Math.floor((h-j)*w/(h*2));
    const len=w-dx*2;
    r(ink,x+dx-1,y+j-1,len+2,3);
    r(low,x+dx,y+j,len);
    r(j%5<2 ? high : mid,x+dx+1,y+j,Math.max(0,len-2));
    for(let u=2+(Math.floor(j/5)%2)*4;u<len-1;u+=8) r(u%3===0 ? low : mid,x+dx+u,y+j);
    r(high,x+dx-1,y+j,2);
  }
  r(bark,x-1,y+h,w+2,3); r(pine,x-1,y+h,w+2); r(ink,x,y+h+3,w);
}

function windowPane({r,glow},x,y,w=8,h=11) {
  r(bark,x-2,y-2,w+4,h+4);
  r(ink,x-1,y-1,w+2,h+2);
  r(gold,x,y,w,h); r(light,x,y,w,Math.floor(h*.6));
  r(wood,x+Math.floor(w/2),y,1,h); r(wood,x,y+3,w);
  r(pine,x-2,y+h+1,w+4);
  glow(x+w/2,y+h/2,12,"#ffc66b4a");
}

function crate({r,line},x,y) {
  r(ink,x-1,y-1,13,12); r(pine,x,y,11,10);
  r(wood,x+1,y+1,9,8); r(bark,x+4,y+1,1,8);
  line(bark,x+1,y+8,x+9,y+1,2); line(honey,x+1,y+8,x+9,y+1);
  r(honey,x,y,10);
}

const shingles = {
  store:["#274659","#388581","#6fc8a4"],
  smith:["#7f3446","#b55146","#f18b4f"],
  clinic:["#423459","#725692","#b090ce"],
  inn:["#752f42","#b64e4e","#e98c68"],
  bell:["#2d364c","#54789a","#9ed1d2"],
};
function cottage(b,key,level) {
  const {r,line,glow}=b;
  const high = level>=2, fine=level>=3;
  const y=high?29:38;
  r(ink,9,y,46,26+Number(high)*9);
  r(bark,11,y,42,22+Number(high)*9);
  r(key==="smith"?slate:"#db9b6a",13,y,38,21+Number(high)*9);
  for (let j=y+2;j<58;j+=5) {
    r(key==="smith"?"#3a3d59":"#c27b58",13,j,38);
    r(key==="smith"?stone:"#f4b87d",13,j+1,38);
  }
  r(ink,7,59,50,5);
  for (let i=0;i<6;i++) {
    r(i%2?slate:stone,8+i*8,60,7,3);
    r("#a1b4b1",8+i*8,60,7);
  }
  if(high) {
    for(const a of [16,29,42]) windowPane(b,a,y+3,5,5);
    r(bark,10,39,44,3); r(pine,10,39,44);
  }
  // Chimney and gable peak.
  r(ink,41,y-14,9,18); r(slate,42,y-13,7,16);
  r(stone,42,y-13,2,11); r(stone,40,y-16,11,3);
  roof(b,5,y-15,54,14,shingles[key]);
  if (fine) {
    r(bark,25,y-14,14,11);
    windowPane(b,28,y-13,8,8);
    roof(b,23,y-21,18,7,shingles[key]);
    for(const side of [8,54]) {
      r(honey,side,y,2,7); r(gold,side-1,y+6,4,4); r(light,side,y+6);
    }
  }
  r(bark,25,43,14,19); r(ink,27,44,10,17);
  r(wood,28,46,8,15); r(pine,29,46,2,15); r(honey,34,53,1,2);
  r(stone,25,61,14,2); r("#c9cebc",26,61,11);
  windowPane(b,15,46,6,9); windowPane(b,42,46,6,9);
  if (key==="smith") {
    r(ink,37,44,17,16); r("#d55526",39,46,13,13); r(ink,41,48,9,11);
    r(gold,41,54,9,5); r(honey,43,52,3,6); r(light,44,55,4,4);
    glow(46,55,17,"#ff873cca");
    r(ink,11,56,8,6); r(stone,7,52,16,3); r(slate,10,55,11,2);
    r("#c8c6b2",7,52,16);
    r(stone,13,59,4,2);
  } else if (key==="clinic") {
    // A violet sprig sign and an open potion cupboard.
    r(shadow,23,28,18,15); r("#613f72",24,29,16,13);
    line(leaf,30,40,34,34); r(leaf,28,36,4,2); r(leaf,33,37,4,2);
    r("#fc91b9",32,31,4,5); r("#ffc4cf",31,32,6,3); r(light,33,33,2);
    for(const x of [40,45,50]) {
      r(honey,x+1,55,2,3); r(x===45?"#f894bb":"#63c8aa",x,57,4,4); r(light,x+1,57);
    }
  } else if (key==="store") {
    for(let i=0;i<7;i++) {
      const c=i%2 ? "#fff1b7":"#439d84";
      r(ink,9+7*i,39,7,9); r(c,9+7*i,39,7,6); r(c,10+7*i,44,5,3);
    }
    crate(b,6,53); crate(b,46,54);
    if(high) crate(b,49,43);
  } else {
    // Hanging mug and a round cider barrel.
    line(ink,8,35,3,41,2); r(pine,1,35,15,2);
    r(bark,4,37,1,5); r(bark,12,37,1,5);
    r(ink,1,41,14,13); r(gold,3,43,7,9);
    r(light,3,43,8,2); r(honey,10,45,3); r(honey,12,45,1,5); r(honey,10,50,3);
    r(bark,45,48,12,15); r(wood,44,50,14,11);
    r(pine,47,48,2,15); r(slate,44,51,14,2); r(slate,44,59,14,2);
    if(high) lantern(b,23,49);
  }
}

function hothouse({r,line,glow},level) {
  const h=level===1?32:22;
  r(ink,5,h,54,63-h);
  r("#346768",7,h,50,58-h);
  for (let i=0;i<20;i++) {
    const width=2+Math.round(25*Math.sqrt(1-(1-i/20)**2));
    r(ink,31-width,h-21+i,2*width+2,3);
    r(i%6===0 ? moss : "#72b9af",32-width,h-20+i,2*width);
  }
  for (const x of [10,22,34,46]) {
    line("#9be0c3",x+4,h-2,x,h+7,2);
    line("#2b6d64",31,h-20,x-1,h);
    r(bark,x-1,h,2,60-h);
  }
  r(honey,30,h-21,4,22); r(wood,4,h,56,3); r(pine,5,h,54);
  for (let tier=0;tier<level;tier++) {
    const y=60-tier*11;
    r(bark,3,y-2,58,5); r(pine,3,y-2,58);
    for(let i=0;i<5;i++) {
      const x=8+i*10;
      r(leaf,x+1,y-9,3,7);
      r(moss,x-2,y-5,5,2); r(leaf,x+2,y-6,5,2);
      r(["#ec97bc","#e1a94e","#6bcfe0"][(i+tier)%3],x-2,y-10,9,4);
      r(light,x,y-10,4);
    }
  }
  glow(26,h+11,32,"#99fbb82d");
}

function belfry(b,level) {
  const {r,line,glow}=b;
  const y=level>1?17:23;
  for(const x of [14,44]) {
    r(ink,x,y,7,62-y); r(wood,x+1,y,5,62-y); r(pine,x+1,y,2,62-y);
    r(slate,x-3,47,13,13); r(stone,x-2,47,11,3);
  }
  line(wood,18,44,46,y,3); line(wood,18,y,46,44,3);
  r(bark,14,48,37,12); r(stone,12,58,41,4); r(slate,10,62,45,2);
  r(pine,12,48,41,2);
  for(let i=0;i<Math.min(5,level);i++) {
    r(gold,19+i*6,52,4,4); r(light,20+i*6,51,2,5);
  }
  r(ink,27,y,10,7);
  r(gold,30,y,4,6);
  for(let i=0;i<16;i++) {
    const w=6+Math.floor(i*i/48);
    r(bark,31-w,y+5+i,w*2+2,2);
    r(gold,32-w,y+5+i,w*2);
    r(light,33-w,y+5+i,2);
    r("#a8582d",30+w,y+5+i,2);
  }
  r(honey,19,y+21,26,3); r(light,20,y+21,21);
  r(gold,30,y+24,4,3);
  roof(b,8,y-14,48,13,shingles.bell);
  if (level>=3) {
    for(const x of [12,52]) {
      line(honey,x,16,x,3); r(gold,x,4,7,4); r(light,x,4,4);
    }
    glow(32,29,35,"#ffac3d4a");
  }
}

function house(b,key,level) {
  if (key==="bell") belfry(b,level);
  else if(key==="garden") hothouse(b,Math.min(3,level));
  else if(Object.hasOwn(shingles,key)) cottage(b,key,Math.min(3,level));
}

export function building(ctx,key,level=1) {
  ctx.clearRect(0,0,64,64);
  ctx.save();
  house(brush(ctx),key,level);
  ctx.restore();
}

const residents = [
  // Background, hair and highlight, cloak panels, skin tones.
  ["#347267","#742f38","#d9723a","#45ae84","#a9ed9a","#f7b987","#cc7963"],
  ["#905345","#a04c26","#f4a23a","#bd4d42","#ff8360","#e1996f","#ba6355"],
  ["#6a5186","#897ca4","#e1daee","#9472c5","#e8bbfa","#955948","#66383e"],
];

function face(b,i,blink) {
  const {r,line}=b;
  const [,hair,shine,coat,trim,skin,cheek]=residents[i];
  r(ink,10,18,12,7); r(cheek,11,19,10,6);
  // Broad graduated silhouette with a distinct hairstyle per villager.
  r(ink,8,4,16,17); r(ink,6,7,20,11); r(ink,11,3,10,19);
  r(hair,7,7,18,11); r(hair,9,5,14,15); r(hair,11,4,10,2);
  r(shine,8,7,15,5); r(shine,10,5,10,6); r(shine,7,9,3,5);
  for (const x of [5,24]) {
    r(ink,x,13,4,5); r(cheek,x+1,14,2,4); r(skin,x+1,14,2,2);
    if(i!==1) r(honey,x+1,18,2,2);
  }
  r(cheek,9,11,14,8); r(skin,9,12,13,5);
  r(cheek,11,17,10,4); r(skin,11,15,9,5);
  r(skin,10,10,10,3); r(cheek,15,16,2); r(cheek,10,16,2); r(cheek,19,16,2);
  for(const x of [11,18]) {
    r(i===2?shine:hair,x-1,12,4);
    if (!blink) {
      r(ink,x,14,2,2); r(light,x,14);
    } else r(ink,x,15,2);
  }
  r(bark,14,18,4); r(bark,17,17);
  if(i===0) {
    r(hair,6,7,3,7); r(shine,7,6,4,4);
    line(hair,9,11,16,6,2); line(shine,8,10,15,5,2);
    line(hair,17,7,22,11,2); line(shine,17,6,22,10,2);
    r(shine,19,5,5,5); r("#ffa75b",12,6,5,1);
    // Braids, ash-green ties and a polished stone hairpin.
    for(const x of [6,22]) {
      r(ink,x,17,5,9);
      for(let j=0;j<4;j++) {
        r(hair,x+j%2,17+j*2,4,3);
        r(shine,x+1+j%2,17+j*2,2);
      }
      r(coat,x,24,5,2); r(trim,x,24,3);
    }
    r(coat,21,6,4,4); r(light,21,7,3,2);
  } else if(i===1) {
    // Raised brass goggles and a forked beard.
    r(bark,6,8,20,2);
    for(const x of [8,17]) {
      r(ink,x,5,7,6); r(gold,x+1,5,5,5);
      r("#32567b",x+2,6,3,3); r("#7ee7e0",x+2,6,2); r(light,x+2,7);
    }
    r(hair,9,16,2,5); r(hair,21,16,2,5);
    r(hair,9,19,14,4); r(hair,11,22,10,4);
    r(shine,11,19,9,3); r(shine,12,21,2,4); r(shine,17,22,2,3);
    line(shine,13,17,10,19,2); line(shine,17,17,20,19,2);
    r(shine,11,20,11); r(honey,13,20,4); r(coat,14,24,3,2);
  } else {
    r(hair,5,8,4,5); r(shine,4,7,6,5);
    r(shine,9,4,5,6); r(shine,14,3,5,6); r(shine,20,5,5,6);
    r("#fff3ee",9,5,4); r("#fff3ee",16,4,3);
    r(hair,5,10,3,2); r(hair,12,8,3,2); r(hair,19,7,2,3);
    r(shine,23,9,3,6); r(shine,6,11,2,4);
    r(trim,13,18,1); r(trim,16,18,1);
    line(moss,22,12,26,4);
    r(leaf,22,8,3); r(leaf,25,7,3,2);
    r(trim,24,3,5,3); r("#fb95c0",25,2,3,5); r(light,26,4);
    r(shine,14,22,4,2);
  }
}

export function portrait(ctx,i,time=0,quiet=false) {
  const frame=quiet?0:Math.floor(time*6);
  const [bg,,,coat,trim]=residents[i];
  ctx.save();
  ctx.scale(2,2);
  const b=brush(ctx), {r,line,glow}=b;
  r(ink,0,0,32,32); r(bg,1,1,30,30); glow(14,14,19,"#ffd7975d");
  for (let j=0;j<5;j++) {
    const x=(j*21)%28+2, y=(j*13+frame)%27+2;
    r(trim,x,y,1,2);
  }
  r(shadow,6,24,20,8); r(ink,3,27,26,5); r(coat,4,27,24,5);
  r(coat,7,24,18,7); r(ink,9,22,14,6); r(i===1?bark:shadow,12,24,8,8);
  for(const side of [-1,1]) {
    line(coat,15+side*6,23,15+side,27,3);
    line(trim,15+side*6,23,15+side,28,1);
    line(shadow,15+side*7,25,15+side*8,31,1);
  }
  r(gold,14,27,4,4); r(light,15,28,2,2);
  if(i===1) {
    r(bark,7,25,2,7); r(bark,23,25,2,7);
    r(honey,7,28,2,2); r(honey,23,28,2,2);
  }
  face(b,i,frame%31===30);
  ctx.restore();
}

function villager(b,i,frame) {
  const {r,line}=b;
  const [,hair,shine,coat,trim,skin]=residents[i];
  const f=frame+i*7, lift=Number(f%12>7), wave=f%55>49;
  r("#121b30a6",-10,-2,20,3);
  for (const x of [-6,1]) {
    r(ink,x,-7,5,7); r(wood,x,-3,4,2); r(pine,x,-3,2,1);
  }
  const y=-27+lift;
  r(ink,-7,y+10,14,13); r(coat,-6,y+11,12,11);
  r(trim,-5,y+12,2,7); r(ink,-6,y+18,12,2); r(gold,-1,y+18,2,2);
  r(trim,-1,y+12,2,2); r(coat,4,y+13,4,5); r(skin,6,y+17,3,3);
  // Oversized heads let the same eyes and hair read at mobile scale.
  r(ink,-7,y+2,14,10); r(ink,-5,y,10,13); r(hair,-6,y+3,12,9);
  r(shine,-6,y+2,11,3); r(shine,-4,y+1,8,2);
  r(skin,-4,y+5,8,6); r(skin,-3,y+10,6,2);
  for (const x of [-3,1]) {
    r(ink,x,y+7,2,f%32===31?1:2);
    if(f%32!==31) r(light,x,y+7);
  }
  if(i===0) {
    for(const x of [-6,4]) {
      r(hair,x,y+9,3,7); r(shine,x,y+10,1,4);
      r(trim,x,y+14,3);
    }
    r(honey,3,y+2,3,2);
    // Mason's mallet.
    line(bark,-8,y+18,-11,y+7,2); r(slate,-15,y+6,9,5); r(stone,-15,y+6,9);
  } else if(i===1) {
    r(hair,-4,y+10,9,5); r(shine,-3,y+10,6,4);
    r(honey,-1,y+11,2,1); r(gold,-2,y+14,4,1);
    for(const x of [-5,1]) {
      r(bark,x,y+2,4,4); r("#7ddcdd",x+1,y+3,2,2); r(light,x+1,y+3);
    }
    r(bark,-4,y+14,1,4); r(bark,3,y+14,1,4);
  } else {
    r(shine,-7,y+3,3,5); r(shine,4,y+3,3,5);
    r(leaf,4,y+4,4); r("#f088bf",5,y+1,3,3); r(light,6,y+2);
    r(trim,1,y+13,4,2); r(trim,4,y+15,2,6);
    r("#7be6d2",-10,y+13,4,4); r(light,-9,y+13,2);
  }
  r(coat,-8,y+13,4,5);
  if(wave) {
    r(coat,-11,y+11,5,4); r(skin,-12,y+8,3,4);
  } else r(skin,-10,y+16,4,3);
}

// Empty sites have recognizable silhouettes before the first descent.
// Their tools and supplies give way to the chosen structure.
function site(b,i) {
  const {r,line,glow}=b;
  r("#101b2da1",-35,-6,70,6); r(bark,-29,-5,58,6); r(pine,-29,-5,58,2);
  for (const x of [-30,-16,15,29]) {
    r(bark,x-1,-9,3,10); r(honey,x-1,-9,3,2);
  }
  if (i===0 || i===5) {
    // Gantry and hoisted blocks.
    const side=i===0?-1:1;
    for (const x of [19*side,23*side]) {
      r(ink,x-2,-49,5,45); r(wood,x-1,-49,3,44); r(pine,x-1,-48,1,44);
    }
    line(ink,19*side,-29,3*side,-46,4); line(wood,19*side,-29,3*side,-46,3);
    line(honey,19*side,-29,3*side,-46);
    r(ink,-29,-49,58,6); r(pine,-28,-48,56,2); r(wood,-27,-46,54,2);
    r(gold,-16*side-3,-50,6,7); r(bark,-16*side-1,-48,2,3);
    r(honey,-16*side,-43,1,16);
    for (const q of [-1,1]) line(wood,-16*side,-28,-16*side+q*6,-21,2);
    r(ink,-16*side-7,-22,15,8);
    r(i===0?slate:pine,-16*side-6,-21,13,6);
    r(i===0?stone:honey,-16*side-6,-21,12);
    r(bark,-16*side,-22,2,8);
    crate(b,22*side-5,-15);
    lantern(b,0,-39);
  } else if(i===1 || i===4) {
    // Survey tent and a workbench.
    const blue=i===1;
    for(const x of [-21,21]) line(honey,x,-39,x*2,-5);
    r(bark,-23,-33,46,29);
    r(ink,-20,-32,40,26);
    for(let j=0;j<7;j++) {
      const x=j*8-28;
      const c=j%2?"#ffd890":blue?"#398992":"#c05955";
      r(c,x,-33,8,9); r(c,x+1,-26,6,4); r(ink,x+2,-22,4);
      r(j%2?honey:blue?"#77c8bb":"#ef845e",x,-33,8,2);
    }
    for (const side of [-1,1]) {
      line(bark,0,-44,25*side,-33,2);
      line(honey,0,-44,25*side,-33);
      r(wood,24*side,-31,2,28); r(pine,25*side,-31,1,26);
      r(wood,17*side-5,-12,10,7);
      r(pine,17*side-6,-14,13,3);
      for(let j=0;j<3;j++) r(j%2?gold:moss,17*side-4+j*3,-18,3,4);
    }
    lantern(b,-17,-22);
  } else if(i===2) {
    // Abandoned forge with a still-glowing coal bed.
    r(ink,5,-42,17,36); r(slate,7,-41,13,32); r(stone,7,-40,5,28);
    r(ink,2,-45,22,6); r(stone,3,-44,20,3);
    for(let j=0;j<5;j++) {
      const x=4-j*2;
      r(ink,x,-33+j*3,27+j*2,4); r(stone,x+1,-33+j*3,6,3);
      r(slate,x+7,-33+j*3,19+j*2,3);
    }
    r(ink,-5,-18,36,13); r("#be573a",2,-14,21,6);
    r(gold,4,-12,17,4); r(light,7,-10,11,2);
    glow(12,-11,26,"#ff73397d");
    crate(b,-31,-15); crate(b,-22,-24);
  } else {
    // A tiny wild cap nursery.
    for (const [x,y,w,c] of [[-19,-24,9,"#7edcd1"],[-10,-42,15,"#eb718b"],
      [12,-30,12,"#eb8356"],[27,-17,6,"#79bece"]]) {
      r("#368985",x-3,y,6,-y-4); r("#8de6cf",x-3,y,2,-y-4);
      for(let k=0;k<6;k++) {
        const radius=Math.floor(w*Math.sqrt((k+1)/6));
        r(c,x-radius,y+k-6,radius*2,1);
      }
      r("#c7f8c6",x-w+2,y,w*2-4,2); r(light,x-4,y-4,3,2); r(light,x+2,y-2,2);
      glow(x,y,18,"#80ffc94c");
    }
    for (let j=0;j<6;j++) {
      r(wood,j*10-28,-13,6,9); r(honey,j*10-28,-13,6);
    }
  }
  // A common brass peg and flag distinguish every open lot.
  r(bark,33,-39,3,35); r(pine,33,-39,1,35); r(honey,32,-41,5,4);
  r(light,33,-40,2,2);
  r(ink,-8,-19,17,16); r(pine,-7,-18,15,14); r(bark,-6,-17,13,12);
  r(light,-4,-12,9,2); r(light,0,-15,2,8);
  glow(0,-11,11,"#ffbc482d");
}

function place(b,x,y,paint) {
  b.ctx.save();
  b.ctx.translate(x,y);
  paint();
  b.ctx.restore();
}

function settle(ctx,t,phase) {
  const cache=ctx.canvas.ownerDocument?.createElement("canvas") ?? new OffscreenCanvas(512,240);
  cache.width=512; cache.height=240;
  const b=brush(cache.getContext("2d"));
  scenery(b,phase);
  lots.forEach(([x,y],i)=>{
    const key=t.lots[i];
    place(b,x,y-3,()=>{
      if(key) place(b,-32,-63,()=>house(b,key,t[key]));
      else site(b,i);
    });
  });
  return cache;
}

function activity(b,t,frame) {
  const {r,glow}=b;
  // Distant swifts gather against the narrow band of sky above the lots.
  for (let i=0;i<3;i++) {
    const x=95+((frame+i*11)%350), y=13+i*3+Math.round(Math.sin(frame/9)*3);
    const dy=(frame+i)%4 < 2 ? -1 : 1;
    r(shadow,x-2,y+dy,2); r(shadow,x,y,2); r(shadow,x+2,y+dy,2);
  }
  for (const [i,[x,y]] of lots.entries()) {
    const key=t.lots[i], n=frame+i*5;
    if(!key) {
      const color=["#eb6761","#6ce5bc","#f2a847","#f49caf","#66cfe3","#e2a854"][i];
      for(let j=0;j<13;j++) {
        const dy=Math.round(Math.sin(n/2-j/3));
        r(color,x+35+j,y-41+dy,1,9-Math.floor(j*.4));
        r(honey,x+35+j,y-41+dy);
      }
    } else if(key==="bell") {
      glow(x,y-33,28,"#ffd05354");
      const size=4+(n%20)/2;
      for(let j=0;j<4;j++) {
        const angle=(j*.5+n/32)*Math.PI;
        r(light,x+size*Math.cos(angle),y-38+size*Math.sin(angle),1,2);
      }
    } else if(key==="garden") {
      for (let j=0;j<4;j++) {
        const z=(n+7*j)%22;
        r(leaf,x+Math.round(Math.sin(j*131)*19),y-8-z,2);
      }
    }
    if(key==="inn" || key==="smith" || key==="clinic" || key==="store" || (!key && i===2)) {
      const top=key ? y-44-(t[key]>1?9:0) : y-47;
      for(let j=0;j<4;j++) {
        const age=(n+5*j)%22;
        const w=2+Math.floor(age/4);
        const drift=Math.sin(age*.46+i)*2 + age*.35;
        r(age<10?"#c7c5cf8c":"#ddcee244",x+12+drift,top-age,w,Math.ceil(w*.7));
      }
    }
  }
  // Fine trickles in gaps between building terraces.
  for(const [x,y,h] of [[155,66,54],[323,71,49],[156,163,22],[475,132,15]]) {
    for(let i=0;i<9;i++) {
      r("#77d5d7a8",x+(i*7)%20,y+(frame*3+i*11)%h,1,3+i%3);
    }
  }
  for(let i=0;i<10;i++) {
    const w=(i*47+frame)%510;
    r("#72c7c480",w,220+(i*7)%19,6+i);
  }
  people.forEach(([x,y],i)=>place(b,x,y,()=>villager(b,i,frame)));
  for(let i=0;i<14;i++) {
    const f=frame*.17+i;
    const x=15+(i*97)%482+Math.round(Math.cos(f*.5)*8);
    const y=33+(i*71)%188+Math.round(Math.sin(f*.9)*11);
    if (Math.sin(f)>-.58) {
      glow(x,y,6,"#ffdb7040");
      r(i%3?honey:leaf,x,y,2);
      r(light,x,y-1);
    }
  }
}

const scenes=new WeakMap();

export function drawTown(ctx,t,time=0,quiet=false) {
  const frame=quiet?0:Math.floor(time*8);
  const phase=(t.trips ?? 0)%skies.length;
  const key=phase+"|"+t.lots.map(s=>s ? s+t[s] : "").join(",");
  let scene=scenes.get(ctx);
  if (!scene || scene.key!==key) {
    scene={key,image:settle(ctx,t,phase)};
    scenes.set(ctx,scene);
  }
  ctx.drawImage(scene.image,0,0);
  ctx.save();
  activity(brush(ctx),t,frame);
  ctx.restore();
}
