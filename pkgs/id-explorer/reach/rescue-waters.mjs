// The chart is drawn at a fixed pixel-art resolution. Its coast depends on
// the whole map, so connected islands can share a cliff face and surf line.
const cell=32, width=11*cell, height=9*cell;
const charts=new WeakMap();
const colors=[
  {
    sky:["#137f94","#0b647b","#073f62"], sun:78, gleam:"#baffdd",
    reef:["#1eb8b6","#35d8c0","#abffe6","#f1ffdb"],
    rock:["#133444","#53444c","#916052","#ca8454"],
    sand:["#df9d58","#ffd889","#fff1b2"],
    leaf:["#0c4848","#127461","#40ab58","#97d44f","#e0ef7e"],
    bloom:"#ff7554",
  },{
    sky:["#65587c","#17577b","#0b3559"], sun:269, gleam:"#ffbb82",
    reef:["#2986aa","#4fc0ce","#ffd5bb","#fff1d5"],
    rock:["#271f46","#593454","#a8555d","#de7856"],
    sand:["#d37b54","#ffb06f","#ffdda0"],
    leaf:["#3e284b","#85345e","#c74b65","#ff805b","#ffd67c"],
    bloom:"#ffd97c",
  },{
    sky:["#414478","#202f66","#0f1d45"], sun:193, gleam:"#ada2ff",
    reef:["#375fbb","#46a6cf","#80e7ee","#e6feff"],
    rock:["#151c40","#302858","#594582","#886599"],
    sand:["#896ba6","#cf9fd4","#f6d8d0"],
    leaf:["#132850","#135373","#068885","#44d0bb","#aeffd9"],
    bloom:"#ffa7f0",
  },
];

function grain(x,y) {
  let v=Math.imul(x+661,374761393)^Math.imul(y+5,668265263);
  v=Math.imul(v^(v>>>13),1274126177);
  return ((v^(v>>>16))>>>0)/4294967296;
}
function layer(ctx) {
  const doc=ctx.canvas.ownerDocument ?? globalThis.document;
  const canvas=doc ? doc.createElement("canvas") : new OffscreenCanvas(width,height);
  canvas.width=width;
  canvas.height=height;
  return canvas.getContext("2d");
}

function seaFloor(c,p,grid) {
  const water=c.createLinearGradient(0,0,48,height);
  p.sky.forEach((col,i)=>water.addColorStop(i/2,col));
  c.fillStyle=water;
  c.fillRect(0,0,width,height);
  const light=c.createRadialGradient(p.sun,-19,1,p.sun,-19,187);
  light.addColorStop(0,p.gleam+"54");
  light.addColorStop(.52,p.gleam+"0e");
  light.addColorStop(1,p.gleam+"00");
  c.fillStyle=light;
  c.fillRect(0,0,width,height);
  // Sandbars, sea grass and rippling refracted light stay low contrast.
  for(let i=0;i<50;i++) {
    const x=Math.floor(grain(i,3)*width), y=Math.floor(grain(18,i)*height);
    for(let a=0;a<18;a++) {
      const j=grain(i,a+101),k=grain(a+5,i);
      c.fillStyle=j>.55?"#a8f9eb0c":"#04163318";
      c.fillRect(x+Math.floor(j*27),y+Math.floor(k*14),1+Math.floor(9*k),1+Math.floor(3*j));
    }
    if(i%3!==0) continue;
    for(let a=0;a<7;a++) {
      const length=2+Math.floor(grain(a,i)*6);
      for(let h=0;h<length;h++) {
        c.fillStyle=h===length-1?"#83eacb24":"#04264338";
        c.fillRect(x+a*2+Math.round(Math.sin(h*.64+a)),y-h,1,1);
      }
    }
  }
  for(let i=0;i<830;i++) {
    const x=Math.floor(grain(i,62)*width),y=Math.floor(grain(41,i)*height);
    const w=2+Math.floor(grain(i,2)*9);
    c.fillStyle=i%2?"#01193629":"#86efea19";
    c.fillRect(x,y,w,1);
    if(i%5===0) c.fillRect(x+w-1,y-1,3,1);
  }
  if(!grid) return;
  c.fillStyle="#c6faf929";
  for(let x=cell;x<width;x+=cell) c.fillRect(x,0,1,height);
  for(let y=cell;y<height;y+=cell) c.fillRect(0,y,width,1);
  c.fillStyle="#d6ffef52";
  for(let x=cell;x<width;x+=cell) for(let y=cell;y<height;y+=cell) c.fillRect(x,y,1,1);
}

function shore(c,rocks,p) {
  const occupied=new Set(rocks);
  const d=new Float32Array(width*height).fill(90);
  for(const index of occupied) {
    const col=index%11, cx=col*cell+16, cy=Math.floor(index/11)*cell+16;
    const l=col && occupied.has(index-1) ? 23:13;
    const r=col<10 && occupied.has(index+1) ? 23:13;
    const u=occupied.has(index-11) ? 23:13, b=occupied.has(index+11) ? 23:13;
    const radius=7+Math.floor(grain(cx,cy)*5);
    // Union of rounded islands. Interior edges overlap, while diagonal
    // neighbors retain a visible channel between their corners.
    for(let y=Math.max(0,cy-35);y<Math.min(height,cy+35);y++) {
      const dy=Math.max(cy-u-y,y-cy-b)+radius;
      for(let x=Math.max(0,cx-35);x<Math.min(width,cx+35);x++) {
        const dx=Math.max(cx-l-x,x-cx-r)+radius;
        const dist=Math.hypot(Math.max(0,dx),Math.max(0,dy))+Math.min(0,Math.max(dx,dy))-radius;
        const i=y*width+x;
        if(dist<d[i]) d[i]=dist;
      }
    }
  }
  // Roughen contours at two scales so the foam follows the land.
  for(let i=0;i<d.length;i++) {
    if(d[i]>14) continue;
    const x=i%width,y=Math.floor(i/width);
    d[i]+=1.7*grain(x>>2,y>>2)+.9*grain(x>>1,y>>1)-1.3;
  }
  const {reef,rock,sand,leaf}=p, spray=[];
  for(let y=0;y<height;y++) for(let x=0;x<width;x++) {
    const i=y*width+x;
    if(d[i]>14) continue;
    const top=d[Math.min(height-1,y+2)*width+x];
    const foot=d[Math.max(0,y-2)*width+x];
    const edge=Math.min(d[i],top,foot);
    const dot=grain(x,y), shelf=grain(x>>2,y>>1);
    let color;
    if(edge>10) continue;
    if(edge>6) color=reef[0]+(shelf>.65?"42":"2c");
    else if(edge>3.3) color=reef[0]+"94";
    else if(edge>1.4) color=reef[1]+(dot>.68?"f0":"ac");
    else if(edge>0) {
      color=reef[dot>.74?3:dot>.06?2:1];
      if(dot>.92) spray.push([x,y]);
    } else if(top>0) {
      const column=grain(x>>1,Math.floor(y/6));
      color=rock[foot>-.95 ? 0 : column>.82 ? 3 : column>.38 ? 2 : 1];
    } else if(top>-.95) color=sand[foot>top?2:0];
    else if(top>-3.5+shelf) color=sand[dot<.09?0:dot>.82?2:1];
    else {
      const level=top+1.4*grain(x>>2,(y+2)>>2);
      color=leaf[level>-3.7 ? 0 : level>-4.8 ? 1 : shelf<.44 ? 2 : dot>.93?4:3];
    }
    c.fillStyle=color;
    c.fillRect(x,y,1,1);
  }
  return spray;
}

// Botanical details share a dark contour, a lit edge and a dappled base.
function grove(c,index,stage,p) {
  const {leaf,rock,sand}=p;
  const sign=grain(index,13)>.5 ? 1:-1;
  const cx=index%11*cell+16, cy=Math.floor(index/11)*cell+16;
  const box=(x,y,w,h,color)=>{
    c.fillStyle=color;
    c.fillRect(cx+(sign>0?x:1-x-w),cy+y,w,h);
  };
  const tuft=(x,y)=>{
    box(x-3,y,7,2,leaf[0]);
    box(x-2,y-2,5,3,leaf[1]);
    box(x-3,y-2,2,1,leaf[3]);
    box(x,y-4,1,3,leaf[4]);
    box(x+1,y-3,2,2,leaf[2]);
    box(x-1,y-2,1,1,p.bloom);
  };
  const stone=(x,y)=>{
    box(x-3,y-1,6,3,rock[0]);
    box(x-2,y-3,4,4,rock[1]);
    box(x-2,y-2,3,2,rock[2]);
    box(x-1,y-3,2,1,sand[1]);
  };
  box(-6,2,13,3,"#0e263c70");
  box(-4,4,8,2,"#0e263c60");
  if(grain(index,7)<.45) stone(-7,1);
  else tuft(-7,1);
  tuft(7,0);
  if(stage===1) {
    // Curved palm trunk and six layered fronds.
    for(let i=0;i<10;i++) {
      const x=Math.floor(i*i/26)-2;
      box(x-1,-6+i,4,2,rock[0]);
      box(x,-6+i,2,1,i%3?rock[3]:sand[1]);
    }
    for(const outline of [true,false]) {
      for(const [dx,dy,rise] of [[-7,-4,3],[6,-4,3],[-10,1,3],[10,2,4],[-6,6,2],[5,7,2]]) {
        for(let i=0;i<=9;i++) {
          const f=i/9,x=Math.round(-1+f*dx),y=Math.round(-6+f*dy-4*f*(1-f)*rise);
          const w=i<7?3:2;
          if(outline) box(x-1,y-1,w+1,4,leaf[0]);
          else {
            box(x,y,w-1,i%3===2?2:3,leaf[1]);
            box(x,y,w-1,1,leaf[i<6?2:3]);
            if(i===5) box(x,y,1,1,leaf[4]);
          }
        }
      }
    }
    box(-2,-5,3,2,rock[0]);
    box(-2,-5,1,1,sand[0]);
    box(1,-6,1,2,rock[3]);
  } else if(stage===2) {
    // Antler coral. The lit sides of each fork face into the sunset.
    for(const outline of [true,false]) {
      for(const [x,y,h,tilt] of [[0,4,12,0],[-1,2,9,-1],[1,1,11,1],
        [-5,-1,5,-1],[-4,-3,8,0],[4,-2,6,1],[4,-4,8,0],[0,-6,6,-1]]) {
        for(let i=0;i<h;i++) {
          const a=x+Math.round(i*.79)*tilt;
          if(outline) box(a-2,y-i-1,5,4,leaf[0]);
          else {
            box(a-1,y-i,3,2,leaf[1]);
            box(a-1,y-i,2,1,leaf[i===h-1?4:i>h/2?3:2]);
          }
        }
      }
    }
  } else {
    // Small bioluminescent mushroom grove.
    for(const [x,y,r] of [[4,-5,4],[-3,-8,5],[2,-1,3]]) {
      box(x-1,y,3,4-y,leaf[0]);
      box(x,y,1,3-y,leaf[4]);
      box(x-r,y-1,2*r+1,3,leaf[0]);
      box(x-r+1,y-3,r*2-1,4,leaf[1]);
      box(x-r+1,y-2,2*r-1,2,leaf[3]);
      box(x-r+2,y-4,2*r-3,3,leaf[2]);
      box(x-r+3,y-4,2*r-5,1,leaf[4]);
      box(x+1,y-2,2,1,p.reef[3]);
      box(x-2,y-1,1,1,leaf[4]);
    }
  }
  tuft(-5,5);
  if(index%3) stone(5,4);
  else tuft(5,5);
}

function makeChart(ctx,rocks,stage,key,grid) {
  const seabed=layer(ctx), islands=layer(ctx), p=colors[stage-1];
  seaFloor(seabed,p,grid);
  const spray=shore(islands,rocks,p);
  for(const index of rocks) grove(islands,index,stage,p);
  return {key,p,seabed:seabed.canvas,islands:islands.canvas,spray};
}

function wildlife(c,t) {
  c.fillStyle="#00143048";
  // A ray glides under the chart and disappears beneath the shallows.
  const x=Math.round(width+28-(t*6.7+105)%(width+56));
  const y=Math.round(height*.73+Math.sin(t*.32)*14);
  for(let i=0;i<14;i++) {
    c.fillRect(x+i,y+Math.round(Math.sin(i*.32-t*1.6)),1,1);
  }
  const lift=Math.round(2*Math.sin(t*1.9));
  for(let i=-10;i<=10;i++) {
    if(Math.abs(i)>8+lift) continue;
    const span=Math.max(1,9-Math.abs(i));
    c.fillRect(x+Math.round(i*i*.07)-6,y+i,span,1);
  }
  for(let i=0;i<10;i++) {
    const a=Math.round((t*9+104)%(width+64)-40+grain(i,9)*35);
    const b=Math.round(height*.29+18*grain(i,2)+5*Math.sin(t*.65+i));
    c.fillRect(a,b,4,2);
    c.fillRect(a-1,b+Math.round(Math.sin(t*5+i)),1,2);
  }
}

export function drawWaters(ctx,rocks,stage,unit,t,grid=true) {
  const key=stage+":"+grid+":"+rocks.join(",");
  let map=charts.get(ctx.canvas);
  if(map?.key!==key) {
    map=makeChart(ctx,rocks,stage,key,grid);
    charts.set(ctx.canvas,map);
  }
  const {p,seabed,islands,spray}=map;
  const time=t/1000;
  ctx.save();
  try {
    ctx.scale(unit/cell,unit/cell);
    ctx.imageSmoothingEnabled=false;
    ctx.beginPath();
    ctx.rect(0,0,width,height);
    ctx.clip();
    ctx.drawImage(seabed,0,0);
    wildlife(ctx,time);
    ctx.fillStyle=p.gleam+"68";
    for(let i=0;i<40;i++) {
      const phase=time*1.6+i*5.7;
      const x=Math.round(p.sun+Math.sin(phase*.42)*(9+i*.52));
      const y=Math.round(3+i*2.9+Math.cos(phase)*1.4);
      const w=Math.round((1+Math.sin(phase))*(5-i*.11));
      if(w>0) ctx.fillRect(x,y,w,1);
    }
    ctx.fillStyle=p.reef[3]+"7f";
    for(let i=0;i<85;i++) {
      const pulse=Math.sin(time*2.4+i*9.27);
      if(pulse<.28) continue;
      const x=Math.floor(width*grain(31,i)+Math.cos(time+i)*1.8);
      const y=Math.floor(height*grain(i,55));
      ctx.fillRect(x,y,Math.round(4*pulse),1);
    }
    ctx.drawImage(islands,0,0);
    ctx.fillStyle=p.reef[3]+"bc";
    for(let i=0;i<spray.length;i+=2) {
      if(Math.sin(time*3+i*.41)<.6) continue;
      const [x,y]=spray[i];
      ctx.fillRect(x-1,y,3,1);
    }
  } finally { ctx.restore(); }
}
