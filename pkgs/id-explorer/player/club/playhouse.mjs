// Only draw what Roc made public in view(). No model or snapshot access.
// Return the contiguous range illustrated in place. Keep the surrounding
// instructions, scores and handoff prompts visible on the text surface.
const themes = {
  dusk:  { sky:"#141436", haze:"#8f69d5", floor:"#302557", rim:"#ba9aff", light:"#84f5ff", corner:6 },
  mint:  { sky:"#092e38", haze:"#25a893", floor:"#174954", rim:"#6bdfbb", light:"#deff8c", corner:14 },
  ember: { sky:"#33132e", haze:"#da4f50", floor:"#692b43", rim:"#ff9765", light:"#ffdf78", corner:2 },
};
const seats = ["#ffbc54","#66ddff","#ff8aa8","#acfa85"];
const animals = ["fox","owl","cat","frog"];
const ink = "#101529", gold = "#ffe577", white = "#fff9e6";

function gradient(c,y,h,top,bottom) {
  const paint = c.createLinearGradient(0,y,0,y+h);
  paint.addColorStop(0,top);
  paint.addColorStop(1,bottom);
  return paint;
}

function box(c,x,y,w,h,r,color) {
  c.fillStyle = color;
  c.beginPath();
  c.roundRect(x,y,w,h,r);
  c.fill();
}

function oval(c,x,y,w,h,color) {
  c.fillStyle = color;
  c.beginPath();
  c.ellipse(x,y,w,h,0,0,Math.PI*2);
  c.fill();
}

function shape(c,color,...points) {
  c.fillStyle = color;
  c.beginPath();
  for (let i=0;i<points.length;i+=2) c.lineTo(points[i],points[i+1]);
  c.closePath();
  c.fill();
}

function line(c,x,y,u,v,width,color) {
  c.strokeStyle=color;
  c.lineWidth=width;
  c.beginPath();
  c.moveTo(x,y);
  c.lineTo(u,v);
  c.stroke();
}

function label(c,text,x,y,size,color=white,maxWidth=460) {
  c.fillStyle=color;
  c.font="800 "+size+"px system-ui, sans-serif";
  c.textAlign="center";
  c.textBaseline="middle";
  c.fillText(text,x,y,maxWidth);
}

function star(c,x,y,r,color) {
  shape(c,color,x,y-r,x+r/4,y-r/4,x+r,y,x+r/4,y+r/4,
    x,y+r,x-r/4,y+r/4,x-r,y,x-r/4,y-r/4);
}

// Shared portraits fit a radius of 16 local units. Give each a distinct
// silhouette so the same four pieces remain legible at arcade tile size.
export function portrait(c,name,cx,cy,radius) {
  c.save();
  c.translate(cx,cy);
  c.scale(radius/16,radius/16);
  const owl=name==="owl", frog=name==="frog", cat=name==="cat";
  const fur=owl?"#9f7af3":frog?"#95dc48":cat?"#79d3fc":"#ff883b";
  const eyes=owl?6:frog?8:6, height=frog?-5:0;
  if (frog) {
    for (const x of [-8,8]) oval(c,x,-6,7,8,fur);
    oval(c,0,3,15,11,fur);
    oval(c,0,8,11,6,"#e9ff9a");
    line(c,-6,4,0,6,1.7,ink);
    line(c,0,6,6,4,1.7,ink);
  } else {
    for (const d of [-1,1]) {
      shape(c,fur,d*13,-14,d*13,1,d*1,-8);
      shape(c,cat?"#ea8ea4":"#6b4566",d*11,-10,d*11,-4,d*6,-7);
    }
    oval(c,0,1,14,12,fur);
    if (owl) {
      oval(c,0,7,10,7,"#e8daff");
      shape(c,gold,-4,4,0,10,4,4);
    } else {
      if (cat) {
        for (const x of [-5,0,5]) shape(c,"#266994",x-2,-9,x,-4,x+2,-9);
        for (const d of [-1,1]) {
          line(c,d*8,5,d*16,3,1.3,ink);
          line(c,d*8,7,d*15,9,1.3,ink);
        }
      }
      shape(c,white,-14,2,-5,5,0,2,5,5,14,2,9,10,0,14,-9,10);
      shape(c,ink,-4,5,4,5,0,10);
    }
  }
  for (const x of [-eyes,eyes]) {
    if (frog || owl) oval(c,x,height,owl?6:5,owl?7:5,white);
    oval(c,x,height,owl?3.8:2.3,owl?4.5:3,ink);
    oval(c,x-0.6,height-1.4,1,1,white);
  }
  c.restore();
}

function medallion({c,avatars},index,x,y,r) {
  oval(c,x,y+1,r+1,r+1,ink);
  oval(c,x,y,r,r,seats[index]);
  oval(c,x,y,r-2,r-2,ink);
  portrait(c,avatars[index],x,y,r-2);
}

function sky({c,t}) {
  box(c,0,0,480,288,0,gradient(c,0,288,t.sky,t.haze));
  for (let i=1;i<=71;i++) {
    const x=(i*73)%477, y=(i*i*43)%289;
    if (i%7===0) star(c,x,y,5,t.light);
    else oval(c,x,y,1.1,1.1,"#ffffff88");
  }
}

// Fixed-width tokens preserve whitespace. Reject format drift instead of
// silently turning unknown pieces into empty squares.
export function boardRows(lines) {
  if (lines.length<9) return null;
  const rows=lines.slice(2,9);
  if (!rows.every(row=>/^(?: [A-D.] |\[[A-D.]\]|\([A-D]\)){7}$/.test(row))) return null;
  return rows.map(row=>row.match(/.{3}/g).map(cell=>({
    owner:"ABCD".indexOf(cell[1]), target:cell[0]==="[", source:cell[0]==="("
  })));
}

function deck({c,t},x,y,width,height) {
  box(c,x,y+3,width,height,12,ink);
  box(c,x,y,width,height,12,gradient(c,y,height,t.rim,t.haze));
  box(c,x+3,y+3,width-6,height-6,10,t.sky);
}

function boards(scene,id,lines) {
  const {c,t}=scene, rows=boardRows(lines);
  if (!rows) return null;
  sky(scene);
  const race=id==="citadel-race", drop=id==="quarry-four";
  deck(scene,102,6,276,274);
  const active=/([A-D]) (?:to play|wins)$/.exec(lines[0])?.[1];
  const scores=[...(lines[9] || "").matchAll(/([A-D]) (\d+)/g)];
  for (let i=0;i<4;i++) {
    const x=i%2?430:50, y=i<2?74:208;
    const letter="ABCD"[i];
    if (letter===active) box(c,x-42,y-61,84,122,20,seats[i]);
    box(c,x-39,y-58,78,116,17,t.sky);
    medallion(scene,i,x,y-15,30);
    label(c,letter+(race?[" ↑"," →"," ↓"," ←"][i]:""),x,y+26,18,seats[i]);
    const score=scores.find(([,seat])=>seat===letter);
    if (score) label(c,score[2],x,y+45,17);
  }
  for (let row=0;row<7;row++) for (let col=0;col<7;col++) {
    const {owner,target,source}=rows[row][col];
    const x=129+37*col, y=32+37*row;
    box(c,x-17.5,y-17.5,35,35,t.corner,t.floor);
    if ((row+col)%2===1) box(c,x-17.5,y-17.5,35,35,t.corner,t.rim+"33");
    if (drop) oval(c,x,y,15,15,t.sky);
    else if (race) {
      for (const [i,edge] of [row===0,col===6,row===6,col===0].entries()) {
        if (edge) {
          const dx=[0,14,0,-14][i], dy=[-14,0,14,0][i];
          line(c,x+dx-dy/2,y+dy-dx/2,x+dx+dy/2,y+dy+dx/2,3,seats[i]);
        }
      }
    } else {
      star(c,x,y,5,t.rim+"66");
    }
    if (target || source) {
      const focus=target?gold:t.light;
      // Match Roc's (source) and [destination] even without color.
      if (source) {
        oval(c,x,y,18,18,focus);
        oval(c,x,y,15,15,ink);
      } else {
        box(c,x-18,y-18,36,36,2,focus);
        box(c,x-15,y-15,30,30,1,ink);
      }
      if (target && owner<0) {
        if (drop) shape(c,gold,x-10,y-5,x+10,y-5,x,y+7);
        else star(c,x,y,12,gold);
      }
    }
    if (owner>=0) {
      medallion(scene,owner,x-1,y-1,target||source?13:15);
      box(c,x+3,y+2,13,14,4,seats[owner]);
      label(c,"ABCD"[owner],x+9.5,y+9.5,12,ink);
    }
  }
  return [2,8];
}

function tintTile({c,t},x,y,w,h) {
  const top=y-h/2, left=x-w/2, corner=Math.min(t.corner,7);
  box(c,left,top,w,h,corner,t.sky);
  box(c,left+1,top+1,w-2,h-4,corner,t.haze);
  box(c,left+2,top+2,w-4,h-7,corner,t.floor);
  line(c,left+5,top+3,left+w-5,top+3,2,t.rim);
}

function chime(c,x,y) {
  oval(c,x,y+1,12,12,ink);
  oval(c,x,y+8,3,4,gold);
  oval(c,x,y-8,3,4,gold);
  oval(c,x,y-2,7,7,gold);
  shape(c,gold,x-7,y-2,x+7,y-2,x+10,y+6,x-10,y+6);
  line(c,x-3,y-5,x-5,y+2,2,white);
  star(c,x+8,y-8,4,white);
}

function shade(c,x,y,frozen,robot) {
  const color=frozen?"#9ae5ff":"#ff4864";
  if (robot) {
    line(c,x-10,y-10,x+10,y-10,3,color);
    line(c,x,y-10,x,y-4,3,color);
    box(c,x-11,y-7,22,15,4,color);
    for (const dx of [-6,6]) line(c,x+dx,y+9,x+dx,y+12,3,gold);
  } else {
    oval(c,x,y,11,11,color);
    shape(c,color,x-11,y,x+11,y,x+11,y+11,x+5,y+7,x,y+11,x-5,y+7,x-11,y+11);
  }
  box(c,x-9,y-4,18,9,4,ink);
  if (frozen) line(c,x-5,y,x+5,y,2,color);
  else for (const dx of [-4,4]) line(c,x+dx,y-1,x+dx,y+2,3,white);
}

function portal({c,t},x,y) {
  box(c,x-12,y-12,24,25,6,t.light);
  box(c,x-10,y-10,20,21,4,ink);
  label(c,"H",x,y+1,17,t.light);
}

function charge(c,x,y) {
  oval(c,x,y,10,10,ink);
  line(c,x-7,y,x+7,y,4,"#68ffcd");
  line(c,x,y-7,x,y+7,4,"#68ffcd");
}

function burrow(scene,lines) {
  const {c,t}=scene;
  sky(scene);
  deck(scene,24,7,432,273);
  for (let j=0;j<9;j++) {
    const row=lines[j+1]?.replaceAll(" ","");
    if (!row || !/^[.H*@+!o#:]{11}$/.test(row)) return null;
    for (let i=0;i<11;i++) {
      const x=50+i*38, y=27+j*29;
      const cell=row[i];
      if (cell===":") {
        box(c,x-19,y-14,38,29,0,t.floor);
        for (let k=0;k<6;k++) {
          const dx=(i*5+j*9+k*23)%30-15, dy=(j*4+i*7+k*13)%20-10;
          box(c,x+dx,y+dy,3+k%4,3,1,k%3?t.haze+"88":t.sky+"88");
        }
      } else if (cell==="#") {
        tintTile(scene,x,y,37,28);
        shape(c,t.rim,x-10,y,x-2,y-5,x+9,y-4,x+3,y+4,x-6,y+6);
        shape(c,t.haze,x-10,y,x+9,y-4,x+3,y+5,x-6,y+6);
      } else if (cell==="@") medallion(scene,0,x,y,14);
      else if (cell==="H") portal(scene,x,y);
      else if (cell==="*") chime(c,x,y);
      else if (cell==="+") charge(c,x,y);
      else if (cell!==".") shade(c,x,y,cell==="o",false);
    }
  }
  return [1,9];
}

function vault(scene,lines) {
  const {c,t}=scene;
  sky(scene);
  for (const r of [49,38,31]) oval(c,364,69,r,r,r===31?t.light:t.light+"35");
  for (let i=0;i<19;i++) {
    const x=i*28-8, roof=112+(i*i*9)%115;
    box(c,x,roof,28,290-roof,0,t.floor+"cc");
    box(c,x+3,roof-9,19,10,0,t.floor+"cc");
    line(c,x+9,roof-25,x+9,roof-9,2,t.floor);
    for (let k=0;k<10;k++) {
      box(c,x+5+(k%2)*9,roof+7+Math.floor(k/2)*11,5,6,1,(k+i)%3 ? t.haze+"55":t.light+"55");
    }
  }
  for (let j=0;j<7;j++) {
    const row=lines[j+1];
    if (!row || !/^[ @#+*!oH~]{18}$/.test(row)) return null;
    for (let i=0;i<18;i++) {
      const x=19+26*i, y=24+j*40;
      switch (row[i]) {
        case "#":
          tintTile(scene,x,y,26,40);
          line(c,x-11,y-17,x+11,y-17,3,t.light);
          for (const u of [-6,0,6]) line(c,x+u-2,y+4,x+u+1,y-5,2,t.rim);
          break;
        case "~":
          box(c,x-13,y-9,26,32,0,ink);
          for (const dx of [-13,0]) {
            shape(c,"#ff4d78",x+dx,y+16,x+dx+7,y-13,x+dx+13,y+16);
            shape(c,gold,x+dx+4,y+16,x+dx+8,y-2,x+dx+9,y+16);
          }
          break;
        case "@":
          line(c,x-8,y+15,x+8,y+15,3,t.light);
          medallion(scene,0,x,y-1,13);
          break;
        case "*":
          shape(c,gold,x,y-14,x+11,y,x,y+14,x-11,y);
          shape(c,"#ed7d47",x,y-8,x+8,y,x,y+9);
          shape(c,white,x,y-8,x,y+9,x-7,y);
          star(c,x-5,y-8,5,white);
          break;
        case "H": portal(scene,x,y); break;
        case "+": charge(c,x,y); break;
        case "!": case "o": shade(c,x,y,row[i]==="o",true); break;
      }
    }
  }
  return [1,7];
}

function rally(scene,lines) {
  const {c,t}=scene;
  sky(scene);
  // The same five logical lanes widen toward the camera. Center points
  // follow the lane boundaries exactly, including the first and last row.
  const edge=(lane,y)=>240+(lane-2.5)*(45+y*0.134);
  for (let j=0;j<9;j++) {
    const strip=lines[j+1];
    if (!strip || !/^\|[ @AB#+.=*](?: [ @AB#+.=*]){4}\|$/.test(strip)) return null;
    if (strip==="|         |") continue; // Beyond the finish.

    const top=j*32, bottom=top+32, y=top+16;
    for (const side of [0,5]) {
      const outer=side===0?-0.18:5.18;
      shape(c,j%2?white:"#ff4560",edge(outer,top),top,edge(side,top),top,
        edge(side,bottom),bottom,edge(outer,bottom),bottom);
      const x=edge(side===0?-0.37:5.37,y);
      star(c,x,y,j%2?4:7,t.light);
    }
    for (let i=0;i<5;i++) {
      const x=edge(i+0.5,y), tile=strip[1+i*2];
      shape(c,i%2?t.sky:ink,edge(i,top),top,edge(i+1,top),top,
        edge(i+1,bottom),bottom,edge(i,bottom),bottom);
      if (i) line(c,edge(i,top+3),top+3,edge(i,bottom-4),bottom-4,2,t.rim);
      if (tile==="=") {
        for (let k=0;k<4;k++) for (let r=0;r<2;r++) {
          const a=i+k/4, yy=top+5+r*11;
          shape(c,(r+k)%2?ink:white,edge(a,yy),yy,edge(a+.25,yy),yy,
            edge(a+.25,yy+11),yy+11,edge(a,yy+11),yy+11);
        }
      } else if (tile==="+") charge(c,x,y);
      else if (tile==="*") {
        for (const d of [-1,1]) {
          line(c,x+d*15,y-10,x+d*15,y+10,4,gold);
          line(c,x+d*15,y-10,x+d*9,y-10,4,gold);
        }
        star(c,x,y,9,gold);
      } else if (tile==="#") {
        shape(c,"#f38468",x-13,y-5,x-4,y-12,x+9,y-9,x+14,y+6,x+4,y+13,x-12,y+9);
        shape(c,"#893f56",x-10,y+6,x-4,y-5,x+5,y-6,x+11,y+5,x+3,y+10);
        label(c,"!",x,y+1,17);
      } else if ("@AB".includes(tile)) {
        const pilot="@AB".indexOf(tile);
        const color=pilot?seats[pilot-1]:t.light;
        shape(c,color,x,y-15,x+18,y+12,x,y+7,x-18,y+12);
        for (const dx of [-11,11]) line(c,x+dx,y+10,x+dx,y+14,4,t.light);
        if (pilot) {
          oval(c,x,y,10,10,color);
          label(c,tile,x,y,16,ink);
        } else medallion(scene,0,x,y,13);
      }
    }
  }
  return [1,9];
}

function felt(scene) {
  const {c,t}=scene;
  box(c,0,0,480,288,0,gradient(c,0,288,t.floor,t.sky));
  for (let y=0;y<=288;y+=32) for (let x=0;x<=480;x+=48) {
    star(c,x+y%64*0.75,y,8,t.rim+"24");
  }
  for (const x of [4,476]) line(c,x,4,x,284,2,t.rim);
}

// Suit shapes, rather than glyphs, render identically on small displays.
function pip(c,s,x,y,r,color) {
  if (s==="D") shape(c,color,x,y-r,x+r*.8,y,x,y+r,x-r*.8,y);
  if (s==="H" || s==="S") {
    const d=s==="H"?1:-1;
    for (const side of [-1,1]) oval(c,x+side*r*.43,y-d*r*.29,r*.54,r*.56,color);
    shape(c,color,x-r*.93,y-d*r*.09,x+r*.93,y-d*r*.09,x,y+d*r);
  }
  if (s==="C") {
    oval(c,x,y-r*.51,r*.5,r*.5,color);
    for (const side of [-1,1]) oval(c,x+side*r*.48,y+r*.13,r*.49,r*.49,color);
  }
  if (s==="S" || s==="C") shape(c,color,x,y-r*.3,x-r*.37,y+r,x+r*.37,y+r);
}

function card({c,t},x,y,w,h,face,selected=false) {
  const left=x-w/2, top=y-h/2;
  box(c,left,top+3,w,h,5,ink);
  if (selected) {
    box(c,left-4,top-4,w+8,h+8,7,gold);
    shape(c,gold,x-8,top+h+3,x+8,top+h+3,x,top+h+11);
  }
  box(c,left,top,w,h,5,white);
  if (face==="??") {
    box(c,left+2,top+2,w-4,h-4,4,t.floor);
    star(c,x,y,w*.4,t.rim);
    star(c,x,y,w*.23,t.light);
    return;
  }
  const [rank,suit]=face, paint=suit==="D"||suit==="H"?"#bd2545":ink;
  label(c,rank==="T"?"10":rank,x,y-h*.21,Math.min(h*.45,26),paint,w-4);
  pip(c,suit,x,y+h*.21,Math.min(h*.21,w*.4),paint);
}

function coral(scene,lines) {
  const {c,t}=scene;
  felt(scene);
  for (let i=0;i<5;i++) {
    const match=/^(Dealer|P[1-4])(>)? +((?:[A2-9TJQK][SHDC]|\?\?)(?: (?:[A2-9TJQK][SHDC]|\?\?))*)(?: +\/ (BJ|\d+(?: x2)?))?$/.exec(lines[i+2]);
    if (!match) return null;
    const [,name,turn,faces,total]=match;
    const hand=faces.split(" "), y=34+i*55, pitch=Math.min(46,286/hand.length);
    box(c,12,y-26,456,52,9,turn?gold:t.floor);
    box(c,15,y-23,450,46,7,turn?t.sky:ink+"55");
    if (i) medallion(scene,i-1,39,y,20);
    else {
      // Alternating edges on the dealer's ivory chip.
      oval(c,39,y,20,20,white);
      for (let k=0;k<8;k++) {
        const angle=k*Math.PI/4;
        line(c,39+13*Math.cos(angle),y+13*Math.sin(angle),
          39+20*Math.cos(angle),y+20*Math.sin(angle),5,"#df4560");
      }
      label(c,"D",39,y,18,ink);
    }
    label(c,turn?name+">":name,89,y,i?18:14,turn?gold:white,52);
    for (const [j,face] of hand.entries()) {
      card(scene,261+pitch*(j-(hand.length-1)/2),y,Math.min(38,pitch-2),43,face);
    }
    if (total) label(c,total,434,y,18,total==="BJ"?gold:white,54);
  }
  return [2,6];
}

function seatStrip(scene,lines) {
  const {c}=scene;
  const active=/(?:^P|^Pass to P)([1-4])(?: CPU| to |\.|  )/m.exec(lines.slice(2).join("\n"))?.[1];
  const scores=[...lines[1].matchAll(/([CP][1-4]) (\d+)/g)];
  for (let i=0;i<4;i++) {
    const x=15+i*115;
    if (Number(active)===i+1) box(c,x-3,6,111,51,16,seats[i]);
    box(c,x,9,105,45,14,ink);
    medallion(scene,i,x+24,31,20);
    const score=scores[i];
    if (score) {
      label(c,score[1],x+73,21,14,seats[i]);
      label(c,score[2],x+73,41,18);
    } else label(c,"P"+(i+1),x+73,31,18,seats[i]);
  }
}

function euchre(scene,lines) {
  const {c,t}=scene;
  const index=lines.findIndex(s=>s.startsWith("Table"));
  if (index<1 || !/^Table(?: [1-4]:[9TJQKA][CDHS])*$/.test(lines[index])) return null;
  const rack=lines[index+1];
  if (!/^Hand (?:-|(?:\[[9TJQKA][CDHS]\]| [9TJQKA][CDHS] )*)$/.test(rack)) return null;
  felt(scene);
  seatStrip(scene,lines);
  const detail=/Up (..)   Trump (.)/.exec(lines[2]);
  if (detail && detail[1]!=="--") {
    label(c,"Up",52,74,16,t.light);
    card(scene,52,120,45,60,detail[1]);
  }
  label(c,"Trump",426,74,16,t.light);
  if (detail && detail[2]!=="-") {
    oval(c,426,119,26,26,white);
    pip(c,detail[2],426,119,16,"HD".includes(detail[2])?"#bd2545":ink);
  } else label(c,"—",426,117,23);
  const trick=[...lines[index].matchAll(/([1-4]):(..)/g)];
  if (!trick.length) label(c,"Table",240,111,18,t.rim);
  for (const [i,[,seat,face]] of trick.entries()) {
    const x=240+(i-(trick.length-1)/2)*65;
    label(c,"P"+seat,x,74,16,seats[Number(seat)-1]);
    card(scene,x,120,46,60,face);
  }
  line(c,24,163,456,163,2,t.rim);
  const hand=[...rack.matchAll(/(\[?)([9TJQKA][SHDC])/g)];
  if (!hand.length) {
    card(scene,240,210,48,64,"??");
    label(c,"Hand hidden",240,264,17,t.light);
  }
  for (const [i,[,mark,face]] of hand.entries()) {
    card(scene,240+(i-(hand.length-1)/2)*71,mark?217:227,58,78,face,!!mark);
  }
  return [index,index+1];
}

function die(c,x,y,size,face,color) {
  box(c,x-size/2,y-size/2+4,size,size,10,ink);
  box(c,x-size/2,y-size/2,size,size,10,color);
  const n=Number(face);
  const pipAt=(dx,dy)=>oval(c,x+dx*size*.28,y+dy*size*.28,size*.08,size*.08,ink);
  if (n%2) pipAt(0,0);
  for (const d of [-1,1]) {
    if (n>=2) pipAt(d,-d);
    if (n>=4) pipAt(d,d);
    if (n===6) pipAt(d,0);
  }
}

function bluff(scene,lines) {
  const {c,t}=scene;
  const bid=/^Bid +(?:none|P([1-4]) +(\d+) x ([1-6]))$/.exec(lines[2]);
  const cup=/^Cup +(hidden|[1-6](?: [1-6])*)$/.exec(lines[3]);
  const raise=/^Raise +(?:-|(\d+) x ([1-6]))$/.exec(lines[4]);
  if (!bid || !cup || !raise) return null;
  felt(scene);
  seatStrip(scene,lines);
  for (const [x,title,count,face] of [
    [127,bid[1]?"P"+bid[1]+" bid":"Bid",bid[2],bid[3]],
    [353,"Raise",raise[1],raise[2]],
  ]) {
    deck(scene,x-99,68,198,93);
    label(c,title,x,87,17,t.light);
    if (!face) label(c,"—",x,128,25);
    else {
      label(c,count+" ×",x-36,126,27);
      die(c,x+33,124,42,face,white);
    }
  }
  if (cup[1]==="hidden") {
    shape(c,t.rim,199,194,281,194,295,262,185,262);
    shape(c,t.floor,205,200,275,200,287,256,193,256);
    oval(c,240,193,41,7,t.light);
    label(c,"Hidden",240,229,18);
  } else {
    const dice=cup[1].split(" ");
    label(c,"Your cup",240,188,17);
    for (const [i,face] of dice.entries()) die(c,240+(i-(dice.length-1)/2)*68,235,52,face,t.light);
  }
  return [2,4];
}

function harbor(scene,lines) {
  const {c,t}=scene;
  const i=lines.findIndex(s=>s.startsWith("Hand "));
  if (i<1) return null;
  const hand=lines[i].slice(5).trim();
  const cargo=/^Cargo +(\d+) +Pot +(\d+)/.exec(lines[i-1]);
  felt(scene);
  seatStrip(scene,lines);
  // Keep the original lot descriptions outside the illustrated region.
  // Only replace the line of bid tokens with a fan of numbered lots.
  if (hand!=="hidden" && hand!=="empty" && !/^(?:\[[1-9TJQK]\]|[1-9TJQK])(?: (?:\[[1-9TJQK]\]|[1-9TJQK]))*$/.test(hand)) return null;
  const bids=[...hand.matchAll(/(\[?)([1-9TJQK])/g)];
  if (cargo) {
    box(c,23,75,434,76,14,t.floor);
    for (const [x,title,value] of [[132,"Cargo",cargo[1]],[348,"Pot",cargo[2]]]) {
      label(c,title,x,94,16,t.light);
      label(c,value,x,127,26);
    }
    shape(c,t.rim,203,124,276,124,261,142,218,142);
    line(c,240,80,240,124,3,t.rim);
    shape(c,white,234,84,234,119,206,119);
    shape(c,gold,245,88,273,119,245,119);
  }
  if (hand==="hidden") {
    for (const x of [185,240,295]) card(scene,x,212,45,65,"??");
    label(c,"Sealed bids",240,264,17,t.light);
  }
  if (hand==="empty") label(c,"All cargo auctioned",240,180,22,t.light);
  const step=Math.min(57,448/Math.max(1,bids.length));
  for (const [j,[,mark,rank]] of bids.entries()) {
    const x=240+(j-(bids.length-1)/2)*step, y=mark?205:221;
    box(c,x-step/2+2,y-35,step-4,70,6,mark?gold:white);
    label(c,rank,x,y-8,21,ink,step-6);
    star(c,x,y+16,9,t.haze);
    if (mark) shape(c,gold,x-7,y-41,x+7,y-41,x,y-51);
  }
  return [i,i];
}

export function draw(c,id,lines,style) {
  const t=Object.hasOwn(themes,style?.tiles)?themes[style.tiles]:themes.dusk;
  const avatars=animals.map((fallback,i)=>{
    const name=style?.avatars?.[i];
    return animals.includes(name)?name:fallback;
  });
  const scene={c,t,avatars};
  switch (id) {
    case "quarry-four":
    case "compass-flip":
    case "citadel-race": return boards(scene,id,lines);
    case "burrow-bell": return burrow(scene,lines);
    case "volt-vault": return vault(scene,lines);
    case "comet-rally": return rally(scene,lines);
    case "euchre-table": return euchre(scene,lines);
    case "coral-casino": return coral(scene,lines);
    case "summit-bluff": return bluff(scene,lines);
    case "harbor-auction": return harbor(scene,lines);
    default: return null;
  }
}
