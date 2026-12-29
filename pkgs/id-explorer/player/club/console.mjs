import { figure } from "./motion.mjs";

// All positions and visible orders come from the guest's text rows.
const ink = "#181634", pearl = "#fff5dc", sun = "#ffe46a", coral = "#ff6e5a";
const brass = "#d58e42", copper = "#844731", aqua = "#60f7ed";

function brushes(ctx) {
  const box = (x,y,w,h,tint) => {
    ctx.fillStyle = tint;
    ctx.fillRect(Math.round(x),Math.round(y),w,h);
  };
  const circle = (x,y,r,tint) => {
    ctx.fillStyle = tint;
    ctx.beginPath();
    ctx.arc(x,y,r,0,2*Math.PI);
    ctx.fill();
  };
  const shape = (tint,...xy) => {
    ctx.beginPath();
    ctx.moveTo(xy[0],xy[1]);
    for (let i=2; i<xy.length; i+=2) ctx.lineTo(xy[i],xy[i+1]);
    ctx.closePath();
    ctx.fillStyle = tint;
    ctx.fill();
  };
  const sprite = (x,y,rows,colors,scale=2) => {
    const left=x-rows[0].length*scale/2, top=y-rows.length*scale/2;
    for (const [j,row] of rows.entries()) {
      for (let i=0;i<row.length;i++) {
        const color=colors[row[i]];
        if (color) box(left+i*scale,top+j*scale,scale,scale,color);
      }
    }
  };
  const glint = (x,y,color=pearl) => {
    box(x-3,y,7,1,color);
    box(x,y-4,1,9,color);
    box(x-1,y-1,3,3,color);
  };
  const sky = colors => {
    const fill = ctx.createLinearGradient(0,0,0,288);
    colors.forEach((color,i) => fill.addColorStop(i/(colors.length-1),color));
    box(0,0,480,288,fill);
  };
  return {box,circle,shape,sprite,glint,sky};
}

function mountain(ctx,lines) {
  const {box,circle,shape,sprite,sky,glint} = brushes(ctx);
  const pass = Number(lines[0].match(/Pass (\d)/)?.[1]) || 1;
  const skies = [
    ["#565db7","#ff9c90","#fed994","#8471ba"],
    ["#343d93","#9570d0","#ffb694","#78649f"],
    ["#141c56","#334b91","#a76aa8","#ee9476"],
  ];
  sky(skies[pass-1] || skies[0]);
  const sx=336-42*pass, sy=82+18*pass;
  circle(sx,sy,45,"#fff9c830");
  circle(sx,sy,36,"#fff9c840");
  circle(sx,sy,29,pass===3 ? "#c0edff" : "#fff2bc");
  for(let i=0;i<20;i++) {
    const x=(i*173+21)%480, y=42+(i*31)%136;
    if (pass===3) glint(x,y,"#fff9de9c");
    else {
      box(x,y,46,3,"#fff4e055");
      box(x+9,y-3,19,3,"#fff4e048");
    }
  }
  for (let i=0;i<8;i++) {
    const x=i*76-8, y=128+(i*41)%55;
    shape("#826b9e",x-85,258,x,y,x+98,258);
    shape("#685795",x+7,258,x,y,x+98,258);
    shape("#ffdac9",x-18,y+28,x,y,x+22,y+25,x+3,y+17,x-4,y+24,x-7,y+18);
  }
  for(let i=0; i<13; i++) {
    const x=i*41,y=182+(i*29)%43;
    shape("#534784",x-51,260,x,y,x+63,260);
    for(let k=0;k<3;k++) {
      const tx=x-4+k*9,ty=y+6+k*5;
      shape("#534784",tx-6,ty,tx,ty-17,tx+6,ty);
    }
  }
  // Distant pagoda, with warm lit paper screens.
  for(let i=0;i<3;i++){
    const x=83, y=221-i*15, w=20-i*4;
    box(x-w/2,y,w,17,"#493b72");
    for(let j=2; j<w; j+=5) box(x-w/2+j,y+3,2,6,"#f9a77f");
    shape("#372f66",x-w,y-5,x-w+7,y-4,x,y-12,x+w-7,y-4,x+w,y-5,x+w-5,y,x-w+5,y);
  }
  box(82,165,2,18,"#372f66");
  const glyph=(x,y)=>lines[2+y]?.[x*2];
  let hero;
  for(let j=0;j<9;j++) for(let i=0;i<13;i++) {
    const cell=glyph(i,j), x=i*36+24, y=j*32+16;
    if(cell==="#"){
      const above=glyph(i,j-1), below=glyph(i,j+1);
      box(x-18,y-16,36,32,"#292653");
      shape("#42356d",x-18,y-14,x+9,y-16,x-5,y+10,x-18,y+13);
      shape("#191a40",x+9,y-16,x+18,y-16,x+18,y+14,x+3,y+16);
      box(x-12,y-7,8,3,"#6c4b85");
      box(x-7,y-4,4,3,"#6c4b85");
      if(j && above!=="#"){
        box(x-18,y-16,36,7,"#ff9268");
        box(x-18,y-16,36,3,"#ffda87");
        box(x+5,y-10,8,4,"#cf5e68");
        box(x+9,y-6,3,4,"#cf5e68");
      }
      if(j<8 && below!=="#"){
        box(x-18,y+9,36,7,"#191a40");
        box(x-11,y+5,9,7,"#191a40");
        box(x-2,y+10,12,2,"#554277");
      }
    } else if(cell==="^"){
      for(let k=0;k<2;k++){
        const h=y+4-k*10;
        shape(ink,x-13,h+8,x,h-5,x+13,h+8,x+7,h+11,x,h+5,x-7,h+11);
        shape(aqua,x-10,h+7,x,h-3,x+10,h+7,x+6,h+8,x,h+2,x-6,h+8);
      }
      box(x-15,y-10,2,12,pearl);
      box(x+14,y,2,9,pearl);
    } else if(cell==="="){
      box(x-15,y-4,30,11,ink);
      box(x-13,y-2,26,6,"#df6b41");
      box(x-14,y-3,28,3,sun);
      for(const off of [-10,6]) {
        box(x+off,y-5,4,11,"#ffe2a3");
        box(x+off,y+6,4,5,copper);
      }
      box(x-5,y-12,11,3,ink);
      box(x-1,y-16,3,11,ink);
    } else if(cell==="*"){
      circle(x,y,13,"#4a295a");
      sprite(x,y,["....w....","...www...","...www...","wwwwwwwww",".wyyyyyo.","..yyyyy..","..yyoyy..",".yyo.oyo.",".yo...oo."],{w:pearl,y:sun,o:"#ff922c"});
      glint(x+11,y-8);
    } else if(cell===">"){
      box(x-9,y-14,4,29,ink);
      box(x-8,y-14,2,29,pearl);
      shape(ink,x-6,y-14,x+15,y-6,x-6,y+5);
      shape(coral,x-6,y-12,x+11,y-6,x-6,y+1);
      box(x-11,y+11,11,4,ink);
    } else if(cell==="@" || cell==="X") hero={x,y,cell};
    else {
      box(x-2,y-2,4,4,"#21224a66");
      box(x-1,y-1,2,2,"#fff7e6cc");
    }
  }
  if(!hero) return;
  const {x,y,cell}=hero;
  if(cell==="X"){
    sprite(x,y,["rr.....rr","rrr...rrr",".rrr.rrr.","..rrrrr..","...rrr...","..rrrrr..",".rrr.rrr.","rrr...rrr","rr.....rr"],{r:"#ff4330"},3);
    return;
  }
  // Folded tail, shaded keel and sunlit far wing.
  figure(ctx,"actor","comet",x,y,37,31);
  box(x-35,y+1,15,2,pearl);
  box(x-27,y+6,7,2,pearl);
  shape(ink,x-18,y-14,x+19,y-1,x+5,y+5,x-5,y+15,x-8,y+8,x-17,y+11,x-11,y+1);
  shape("#ff694c",x-14,y+8,x-8,y,x+11,y,x-6,y+6);
  shape("#8dcffa",x-4,y+11,x-8,y-2,x+13,y-1);
  shape(pearl,x-14,y-10,x+13,y-1,x-5,y+3);
  shape("#ffffff",x-14,y-10,x+13,y-1,x-6,y-2);
  box(x+4,y-3,3,2,ink);
}

const otter = [
  "..bb....bb..",
  ".bttbbbbttb.",
  ".btthhhhttb.",
  ".bthhhhhhbb.",
  "btthhhhhhttb",
  "btbwwhhwwbtb",
  "btbwwbbwwbtb",
  ".bwwbbbbwwb.",
  "..btwwwwtb..",
  "..bbtrrtbb..",
  ".btbwwwwbtb.",
  "..bbttttbb..",
];
function estuary(ctx,lines) {
  const {box,circle,shape,sprite,glint} = brushes(ctx);
  const get = (i,j) => lines[2+j]?.[2*i];
  const bank = c => c==="." || c==="O" || c==="H";
  const wet = c => c && c!=="#" && !bank(c);
  box(0,0,480,288,"#164272");
  let hero;
  for(let j=0;j<11;j++) for(let i=0;i<17;i++){
    const cell=get(i,j), x=i*28+16, y=j*26+14;
    const motif=(i*7+j*11+i*j)%9;
    if (cell==="@" || cell==="O" || cell==="X") hero={x,y,cell};
    if(cell==="#"){
      box(x-14,y-13,28,26,"#222542");
      box(x-13,y-11,26,21,"#403f68");
      box(x-11,y-12,21,13,"#696895");
      box(x-8,y-11,11,3,"#aaa0bf");
      box(x+6,y-6,5,5,"#555782");
      box(x-9,y+3,8,2,"#303654");
      box(x+8,y+1,4,6,"#303654");
      if(motif%3){
        box(x-14,y-13,25,4,"#21805d");
        box(x-12,y-12,10,6,"#49b764");
        box(x-9,y-9,4,7,"#59ca72");
        box(x-8,y-12,12,2,"#ace665");
      }
      if(wet(get(i,j+1))) box(x-14,y+11,28,2,"#92d9e9");
    } else if(bank(cell)){
      box(x-14,y-13,28,26,"#72c955");
      if(wet(get(i-1,j))) box(x-14,y-13,4,26,"#ffe090");
      if(wet(get(i+1,j))) box(x+10,y-13,4,26,"#ffe090");
      if(wet(get(i,j-1))) box(x-14,y-13,28,4,"#ffe090");
      if(wet(get(i,j+1))){
        box(x-14,y+5,28,8,"#b1693d");
        box(x-14,y+6,28,4,"#ffe090");
        box(x-8,y+4,7,4,"#8edd57");
      }
      box(x-8+motif,y-6,6,3,"#97df54");
      box(x+2,y+3,5,2,"#399c50");
      box(x+6,y+1,2,3,"#399c50");
      if(motif===1 || motif===5){
        box(x-6,y-4,2,8,"#338d45");
        box(x-9,y-5,8,4,pearl);
        box(x-7,y-7,4,8,pearl);
        box(x-6,y-4,2,2,"#ed8240");
      }
      if(cell==="H"){
        box(x-11,y-3,22,15,copper);
        box(x-8,y-3,16,14,"#edb65c");
        box(x-5,y+1,10,10,ink);
        shape("#712b49",x-14,y-3,x,y-14,x+14,y-3,x+14,y,x-14,y);
        shape(coral,x-13,y-4,x,y-13,x+13,y-4);
        box(x-3,y-8,6,5,sun);
        glint(x+9,y-9);
      }
    } else {
      box(x-14,y-13,28,26,"#127eb4");
      if(!wet(get(i,j-1))) box(x-14,y-13,28,6,"#116390");
      box(x-12+motif,y-8,9,2,"#35bddd");
      box(x-4+motif,y+6,8,2,"#419ec4");
      box(x-9,y+5,4,2,"#0b6b9d");
      if(motif===3) glint(x-6,y-1,"#93ebef");
      if(cell==="*"){
        circle(x,y,12,"#403b80");
        circle(x,y,10,"#f884b6");
        circle(x-1,y-2,8,"#ffead6");
        circle(x-3,y-4,4,"#ffffff");
        box(x-5,y+6,11,2,"#fff7ba");
        glint(x+8,y-9);
      }
      if(["<",">","^","v"].includes(cell)){
        ctx.save();
        ctx.translate(x,y);
        ctx.rotate(({">":0,v:1,"<":2,"^":3})[cell]*Math.PI/2);
        shape("#154271",-10,-4,0,-4,0,-11,12,0,0,11,0,5,-10,5);
        shape(aqua,-9,-2,2,-2,2,-7,10,0,2,7,2,2,-9,2);
        box(-8,-2,9,2,pearl);
        ctx.restore();
      }
    }
  }
  if(!hero) return;
  const {x,y,cell}=hero;
  const swimming = cell!=="O";
  figure(ctx,"actor","otter",x,y,27,25);
  if(swimming){
    box(x-14,y+7,28,5,"#005d8d");
    box(x-11,y+10,22,2,aqua);
    circle(x+12,y-9,3,pearl);
    circle(x+12,y-9,2,"#57c7e5");
  } else {
    box(x-10,y+9,21,4,"#408d43");
    box(x-14,y+2,8,7,"#6a362d");
  }
  sprite(x,swimming ? y-1 : y,swimming ? otter.slice(0,9) : otter,
    {b:"#321c32",t:"#98502c",h:"#e29149",w:pearl,r:coral});
  box(x-13,y+3,5,1,pearl);
  box(x+8,y+3,5,1,pearl);
  if(lines[13]?.startsWith("Braced")){
    box(x-12,y-12,24,3,sun);
    box(x-14,y-12,3,8,sun);
    box(x+11,y-12,3,8,sun);
  }
  if(cell==="X"){
    box(x-8,y-2,16,4,coral);
    box(x-2,y-8,4,16,coral);
  }
}

const smith = [
  "....iiii....",
  "...ihhhhi...",
  "..ihpppppi..",
  ".iiiiiiiiii.",
  ".igwwigwwii.",
  ".igiwigiwii.",
  "..iiiiiii...",
  "..iwwwwwi...",
  ".iipppppii..",
  "ihibbgabiihi",
  "ipiaggabiipi",
  ".iiaaaaaii..",
  "..ibbiibbi..",
  "..iii.iiii..",
];

function belfry(ctx,lines) {
  const {box,shape,circle,sprite,glint,sky}=brushes(ctx);
  sky(["#0f143b","#433778","#db757c","#f6af55"]);
  circle(332,91,33,"#fff3c627");
  circle(332,91,25,"#fffacc");
  circle(343,83,22,"#453577");
  for(let i=0;i<40;i++) glint((i*83+11)%480,25+i*41%100,"#e4d8f87a");
  // Rooftops seen from the belfry.
  for(let i=0;i<16;i++){
    const x=32*i, y=117+(17*i)%39;
    box(x-12,y,28,95,"#3e3462");
    shape("#352856",x-14,y,x+2,y-19,x+18,y);
    box(x+1,y-24,2,8,"#352856");
    for(let k=0;k<3;k++) box(x-6+7*k,y+7,3,7,k===i%3?"#f2a972":"#7f5b83");
  }
  box(0,192,480,96,"#181a36");
  for(let i=0;i<13;i++) for(let k=0;k<4;k++){
    box(i*42-(k%2)*21,203+k*24,40,22,"#2e3050");
    box(i*42-(k%2)*21,203+k*24,40,2,"#454771");
  }
  for(const x of [8,240,472]){
    box(x-12,0,24,204,ink);
    for(let j=0;j<9;j++){
      box(x-9,j*23,18,21,"#454063");
      box(x-9,j*23,5,21,"#786489");
      box(x+4,j*23,5,21,"#2f3154");
    }
    for(const y of [12,166]){
      box(x-16,y,32,14,ink);
      box(x-15,y+2,30,8,copper);
      box(x-15,y+2,30,3,brass);
    }
  }
  box(0,0,480,18,ink);
  box(0,5,480,6,copper);
  box(0,5,480,2,brass);
  box(0,187,480,16,ink);
  box(0,189,480,5,"#61587f");
  box(0,195,480,3,"#433b65");

  const phase = Number(lines[1].split(" ")[0]) || 0;
  const wheel = (x,y,r,angle) => {
    ctx.save();
    ctx.translate(x,y);
    ctx.rotate(angle);
    for(let i=0;i<12;i++){
      ctx.rotate(Math.PI/6);
      box(-5,-r-5,10,10,copper);
      box(-4,-r-5,8,3,brass);
    }
    circle(0,0,r,copper);
    circle(0,0,r-2,brass);
    circle(0,0,r-6,ink);
    for(let i=0;i<6;i++){
      ctx.rotate(Math.PI/3);
      box(-3,-r+5,6,r-5,brass);
      box(-3,-r+4,2,r-4,sun);
    }
    circle(0,0,9,copper);
    circle(0,0,6,sun);
    circle(0,0,3,ink);
    ctx.restore();
  };
  wheel(240,245,39,phase*0.15);
  for(const side of [0,1]){
    const start=side===0?40:280, tint=side===0?"#ff9c42":"#5fceff";
    const light=side===0?sun:aqua;
    const shadow=side===0?"#993e35":"#2853ae";
    const track = row => lines[row].slice(side*12,side*12+9);
    const rail=track(3);
    const caught=rail.includes("@");
    const ringX=start+20*Math.max(0,rail.search(/[o@]/));
    const deckX=start+20*Math.max(0,track(6).indexOf("="));
    const heroX=caught?ringX:deckX;
    const heroY=caught?95:161;
    wheel(start+80,245,30,-phase*0.19);
    wheel(side?309:171,245,17,phase*0.28);
    wheel(side?416:64,245,20,phase*0.24);
    for(let k=0;k<5;k++){
      const x=start+40*k;
      circle(x,10,5,ink);
      circle(x,9,3,brass);
      box(x-2,185,4,10,brass);
      box(x-5,191,10,3,sun);
      for(let y=31;y<160;y+=17) box(x-1,y,2,4,"#ffdfc452");
    }
    // The catch stays overhead while the brass floor slides away.
    for(let j=0;j<5;j++){
      box(ringX-4,14+j*8,8,10,ink);
      box(ringX-2,15+j*8,4,8,brass);
      box(ringX-1,17+j*8,2,4,copper);
    }
    circle(ringX,63,16,ink);
    circle(ringX,63,13,caught?"#79ffb2":light);
    circle(ringX,63,8,ink);
    glint(ringX-8,54);
    if(caught){
      box(ringX-2,68,4,17,light);
      glint(ringX+17,70);
      glint(ringX-15,65);
    } else if(deckX===ringX){
      for(let k=0;k<6;k++) box(ringX-2,83+k*10,4,6,light);
    }
    box(deckX-20,174,40,15,ink);
    box(deckX-18,176,36,9,shadow);
    box(deckX-18,176,36,4,light);
    for(const dir of [-1,1]) box(deckX+dir*13-2,181,4,3,tint);
    box(deckX-4,189,8,20,ink);
    box(deckX-2,189,4,18,brass);
    for(let k=0;k<3;k++) box(deckX-8,200+k*5,16,3,copper);
    figure(ctx,"actor",side?"blue":"amber",heroX,heroY,24,28);
    sprite(heroX,heroY,smith,{i:ink,h:light,p:tint,w:pearl,g:brass,b:shadow,a:"#585075"});
    const order=lines[2].match(/\[(.)\]/g)?.[side]?.[1] || "-";
    if(order!=="-"){
      const y=heroY-26;
      box(heroX-13,y-9,26,18,ink);
      if(order==="x" || order==="m"){
        circle(heroX,y,6,light);
        circle(heroX,y,3,ink);
      } else {
        const dx=order==="a" || order==="j"?-1:1;
        box(heroX-6,y-2,12,4,light);
        shape(light,heroX+10*dx,y,heroX+3*dx,y-6,heroX+3*dx,y+6);
      }
    }
  }
}

export function draw(ctx,id,lines) {
  ctx.save();
  try {
    ctx.imageSmoothingEnabled=false;
    if(id==="paper-comet"){
      mountain(ctx,lines);
      return [2,10];
    }
    if(id==="glimmer-otter"){
      estuary(ctx,lines);
      return [2,12];
    }
    belfry(ctx,lines);
    return [3,6];
  } finally {
    ctx.restore();
  }
}
