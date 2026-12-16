import { figure } from "./motion.mjs";

// All card faces, totals, bets, holds and results come from the guest view.
const gold = "#ffd986", paper = "#fff8df", dark = "#141a2b";
const tau = Math.PI * 2;
const words = line => (line || "").trim().split(/\s+/);

function box(c,x,y,w,h,r,fill,stroke,width=1) {
  c.beginPath();
  c.moveTo(x+r,y);
  c.arcTo(x+w,y,x+w,y+h,r);
  c.arcTo(x+w,y+h,x,y+h,r);
  c.arcTo(x,y+h,x,y,r);
  c.arcTo(x,y,x+w,y,r);
  c.closePath();
  paint(c,fill,stroke,width);
}

function paint(c,fill,stroke,width=1) {
  if (fill) { c.fillStyle=fill; c.fill(); }
  if (stroke) { c.lineWidth=width; c.strokeStyle=stroke; c.stroke(); }
}

function disc(c,x,y,r,fill,stroke,width=1) {
  c.beginPath();
  c.arc(x,y,r,0,tau);
  paint(c,fill,stroke,width);
}

function label(c,s,x,y,size,color=paper,max=440) {
  c.font="bold "+size+"px system-ui,sans-serif";
  c.textAlign="center";
  c.textBaseline="middle";
  c.fillStyle=color;
  c.fillText(s,x,y,max);
}

function felt(c,mid,edge) {
  const glow=c.createRadialGradient(232,110,12,240,136,285);
  glow.addColorStop(0,mid);
  glow.addColorStop(1,edge);
  box(c,0,0,480,288,15,glow);
  c.fillStyle="#ffffff0d";
  for (let y=11; y<282; y+=6) {
    for (let x=13+y%4; x<472; x+=6) c.fillRect(x,y,1,1);
  }
  box(c,5,5,470,278,12,null,"#e4ae5d",2);
  box(c,10,10,460,268,9,null,"#ffe7ae77");
  for (const x of [15,465]) for (const y of [15,273]) {
    disc(c,x,y,5,"#ac6a33","#fff1ad");
    disc(c,x-1,y-1,2,gold);
  }
}

// Small vector suits keep corner indices legible in overlapping hands.
function pip(c,suit,x,y,r,color) {
  c.save();
  c.translate(x,y);
  c.scale(r,r);
  if (suit==="D") {
    c.beginPath();
    c.moveTo(0,-1.12); c.lineTo(.82,0); c.lineTo(0,1.12); c.lineTo(-.82,0);
    paint(c,color);
  } else if (suit==="C" || suit==="S") {
    c.beginPath();
    c.moveTo(0,-.25); c.lineTo(-.36,1); c.lineTo(.36,1);
    paint(c,color);
    if (suit==="C") {
      disc(c,0,-.56,.5,color);
      disc(c,-.5,.12,.5,color);
      disc(c,.5,.12,.5,color);
    } else {
      c.beginPath();
      c.moveTo(0,-1.08);
      c.bezierCurveTo(-.23,-.7,-1.1,-.22,-.93,.26);
      c.bezierCurveTo(-.78,.73,-.2,.56,0,.21);
      c.bezierCurveTo(.2,.56,.78,.73,.93,.26);
      c.bezierCurveTo(1.1,-.22,.23,-.7,0,-1.08);
      paint(c,color);
    }
  } else {
    c.beginPath();
    c.moveTo(0,1);
    c.bezierCurveTo(-.3,.67,-1,.18,-1,-.37);
    c.bezierCurveTo(-1,-1,-.34,-1.17,0,-.57);
    c.bezierCurveTo(.34,-1.17,1,-1,1,-.37);
    c.bezierCurveTo(1,.18,.3,.67,0,1);
    paint(c,color);
  }
  c.restore();
}

function card(c,face,x,y,w) {
  figure(c,"card",face,x+w/2,y+w*52/72,w,w*104/72);
  c.save();
  c.translate(x,y);
  c.scale(w/72,w/72);
  box(c,1,4,72,104,7,"#07132080");
  const stock=c.createLinearGradient(0,0,72,104);
  stock.addColorStop(0,"#fffef8");
  stock.addColorStop(1,"#efe3c8");
  box(c,0,0,72,104,7,stock,"#332a3a");
  if (!face || face[0]==="?") {
    box(c,4,4,64,96,5,"#152e65",gold);
    box(c,8,8,56,88,4,null,"#8ca9ed");
    for (let i=0;i<5;i++) for (let j=0;j<8;j++) {
      pip(c,"D",16+10*i,17+10*j,3.6,"#4463a6");
    }
    disc(c,36,52,19,"#10224a",gold,2);
    pip(c,"S",36,52,11,gold);
  } else {
    const suit=face[1];
    const color=suit==="D" || suit==="H" ? "#b42646" : "#152641";
    const rank=face[0]==="T" ? "10" : face[0];
    pip(c,suit,36,52,18,color);
    for(let k=0;k<2;k++) {
      label(c,rank,14,15,21,color,23);
      pip(c,suit,14,34,7.6,color);
      c.translate(72,104);
      c.rotate(Math.PI);
    }
  }
  c.restore();
}

function rack(c,line,x,y,width,size) {
  const cards=words(line);
  const step=Math.min(size+7,(width-size)/Math.max(1,cards.length-1));
  const start=x-(size+(cards.length-1)*step)/2;
  cards.forEach((f,i)=>card(c,f,start+i*step,y,size));
}

function token(c,x,y,value,ink) {
  figure(c,"chip",value,x,y,46);
  disc(c,x,y+3,24,"#08112180");
  disc(c,x,y,24,ink,paper,1.5);
  c.save();
  c.translate(x,y);
  c.fillStyle=paper;
  for(let i=0;i<10;i++) {
    c.fillRect(-2.5,-24,5,5);
    c.rotate(tau/10);
  }
  c.restore();
  disc(c,x,y,17,dark,gold);
  label(c,value,x,y,19,paper,29);
}

function twentyOne(c,lines) {
  felt(c,"#187964","#06302e");
  for (const i of [0,1]) {
    const [name,total]=words(lines[1+2*i]);
    const y=22+130*i;
    box(c,20,y,440,113,10,"#031c2550","#fff1c84d");
    label(c,name.toUpperCase(),75,y+24,17,gold);
    token(c,75,y+70,total || "-",i ? "#0e9995" : "#c44452");
    rack(c,lines[2+2*i],291,y+7,322,68);
  }
  return [1,4];
}

function banco(c,lines) {
  felt(c,"#4b4b89","#151e46");
  const bet=words(lines[7]);
  for (const i of [0,1]) {
    const [side,points]=words(lines[1+2*i]);
    const x=130+220*i;
    const chosen=side===bet[1];
    figure(c,"stake",side,x+55,55,50,50,chosen);
    box(c,x-105,22,210,176,11,i?"#691c4299":"#12446f99",chosen?gold:"#ffffff44",chosen?3:1);
    label(c,side.toUpperCase(),x-27,55,20,chosen?gold:paper);
    token(c,x+55,55,points || "-",i ? "#ca415c" : "#3668bb");
    rack(c,lines[2+2*i],x,90,188,64);
  }
  label(c,"TRAIL",68,234,16,gold);
  const trail=words(lines[5])[1] || "";
  for(let i=0;i<6;i++) {
    const mark=trail[i];
    const x=135+i*58;
    if (mark) token(c,x,233,mark,mark==="P"?"#3668bb":mark==="B"?"#ca415c":"#1ba892");
    else disc(c,x,233,21,"#090f2877","#ebdfad6b");
  }
  return [1,5];
}

function poker(c,lines) {
  felt(c,"#73467d","#311736");
  const cards=words(lines[1]);
  const locked=words(lines[2]);
  const cursor=words(lines[3]).indexOf("^");
  box(c,34,23,412,44,14,"#261732",gold);
  label(c,lines[4] || "",240,45,21,gold,392);
  cards.forEach((f,i)=>{
    const x=24+88*i;
    const active=i===cursor;
    const y=active?84:95;
    if (active) box(c,x-5,y-5,86,120,9,gold,"#fff6b4",2);
    card(c,f,x,y,76);
    const hold=locked[i]==="H";
    figure(c,"hold",hold,x+38,235,70,27,active);
    box(c,x,219,76,31,7,hold?gold:"#20152e",active?paper:"#f8dfa877",active?2:1);
    label(c,hold?"HELD":cursor<0?String(i+1):"DRAW",x+38,235,15,hold?dark:paper);
    if(active) {
      c.beginPath(); c.moveTo(x+38,254); c.lineTo(x+27,267); c.lineTo(x+49,267);
      paint(c,gold);
    }
  });
  return [1,4];
}

// European pocket order. Reds and blacks alternate after single zero.
const order=[0,32,15,19,4,21,2,25,17,34,6,27,13,36,11,30,8,23,10,
  5,24,16,33,1,20,14,31,9,22,18,29,7,28,12,35,3,26];

function pocketInk(i) {
  return i===0?"#0f8d68":i%2?"#ba3345":"#13172a";
}

function wheel(c,lines) {
  felt(c,"#224862","#10192c");
  const [,number,color]=words(lines[1]);
  const current=order.indexOf(Number(number));
  figure(c,"wheel",lines[4],141,144,164);
  figure(c,"stake",lines[2]+lines[3],368,85,166,82);
  c.save();
  c.translate(141,144);
  disc(c,0,3,126,"#080e20");
  disc(c,0,0,125,"#813d2c",gold,3);
  disc(c,0,0,118,"#48272b","#f9b863",2);
  const step=tau/order.length;
  c.rotate(-(current<0?0:current)*step);
  order.forEach((n,i)=>{
    c.beginPath();
    c.arc(0,0,115,-Math.PI/2-step/2,-Math.PI/2+step/2);
    c.arc(0,0,72,-Math.PI/2+step/2,-Math.PI/2-step/2,true);
    c.closePath();
    paint(c,pocketInk(i),"#e6c589",1);
    label(c,String(n),0,-102,13,paper,15);
    if(i===current) disc(c,0,-82,6,"#ffffff","#d9ad72",1.5);
    c.rotate(step);
  });
  c.restore();
  disc(c,141,144,71,"#8f4c30",gold,2);
  disc(c,141,144,62,current<0?dark:pocketInk(current),gold,2);
  disc(c,141,144,56,null,"#ffdda466");
  if(current<0) {
    disc(c,141,132,24,gold);
    disc(c,150,125,21,dark);
    label(c,"READY",141,175,16,paper);
  } else {
    label(c,number,141,135,46,paper);
    label(c,color.toUpperCase(),141,172,15,paper);
  }
  box(c,278,25,180,119,12,"#111b31",gold);
  label(c,"BET",368,48,15,gold);
  label(c,lines[2] || "",368,81,23,paper,166);
  label(c,lines[3] || "",368,116,17,"#8feede");
  label(c,"LAST SPINS",368,167,15,gold);
  const track=words(lines[4]).slice(1);
  for(let i=0;i<6;i++) {
    const x=313+(i%3)*55, y=201+Math.floor(i/3)*45;
    const filled=track[i]!==undefined;
    disc(c,x,y,19,filled?pocketInk(order.indexOf(Number(track[i]))):"#08152366",i===track.length-1?gold:"#ffffff55",2);
    if(filled) label(c,track[i],x,y,17);
  }
  return [1,4];
}

export function draw(ctx,id,lines) {
  if(id==="velvet-twenty-one") return twentyOne(ctx,lines);
  if(id==="gilded-draw") return poker(ctx,lines);
  if(id==="twin-banco") return banco(ctx,lines);
  return wheel(ctx,lines);
}
