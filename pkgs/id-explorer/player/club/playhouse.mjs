import { figure } from "./motion.mjs";
import { resolveCliGameType, resolveCliSprite, drawPixelSprite } from "./cli-sprites.mjs";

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
export function boardRows(lines,id) {
  if (lines.length<9) return null;
  const rows=lines.slice(2,9);
  const mask=id==="ice-crown" ? /^(?: [A-D.#] |\[\.\]|\([A-D]\)){7}$/
    : id==="domino-docks" ? /^(?: [A-D1-4] |\[[1-4]\]){7}$/
    : /^(?: [A-D.] |\[[A-D.]\]|\([A-D]\)){7}$/;
  if (!rows.every(row=>mask.test(row))) return null;
  return rows.map(row=>row.match(/.{3}/g).map(cell=>({
    owner:"ABCD".indexOf(cell[1]), target:cell[0]==="[", source:cell[0]==="(",
    ...("#1234".includes(cell[1]) ? {tile:cell[1]} : {}),
  })));
}

function deck({c,t},x,y,width,height) {
  box(c,x,y+3,width,height,12,ink);
  box(c,x,y,width,height,12,gradient(c,y,height,t.rim,t.haze));
  box(c,x+3,y+3,width-6,height-6,10,t.sky);
}

function boards(scene,id,lines) {
  const {c,t}=scene, rows=boardRows(lines,id);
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
    const {owner,target,source,tile}=rows[row][col];
    const x=129+37*col, y=32+37*row;
    box(c,x-17.5,y-17.5,35,35,t.corner,t.floor);
    if ((row+col)%2===1) box(c,x-17.5,y-17.5,35,35,t.corner,t.rim+"33");
    if (id==="ice-crown") {
      if (tile==="#") {
        box(c,x-17,y-17,34,34,4,ink);
        for (const dy of [-6,4]) {
          line(c,x-11,y+dy,x-3,y+dy+3,2,t.rim);
          line(c,x-3,y+dy+3,x+10,y+dy-2,2,t.rim);
        }
      } else {
        box(c,x-16,y-16,32,32,Math.min(t.corner,8),"#addef6");
        shape(c,white,x-13,y-12,x+6,y-12,x-13,y+4);
        line(c,x+5,y+12,x+13,y+4,3,"#72aec9");
      }
    } else if (drop) oval(c,x,y,15,15,t.sky);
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
    if (id==="domino-docks" && tile) {
      const hue=["#ffac8c","#86cdf6","#9ef0af","#e4afff"][Number(tile)-1];
      box(c,x-13,y-12,26,27,4,ink);
      box(c,x-13,y-13,26,26,4,hue);
      for (const d of [-1,1]) line(c,x+d*10,y-9,x+d*10,y+9,2,ink+"44");
      label(c,tile,x,y,19,ink);
    }
    figure(c,"tile",owner<0?".":"ABCD"[owner],x,y,34,34,target);
    if (owner>=0) {
      medallion(scene,owner,x-1,y-1,target||source?13:15);
      box(c,x+3,y+2,13,14,4,seats[owner]);
      label(c,"ABCD"[owner],x+9.5,y+9.5,12,ink);
    }
  }
  return [2,8];
}

function tintTile({c,t},x,y,w,h) {
  if (!(w > 0 && h > 0)) return;
  const top=y-h/2, left=x-w/2, corner=Math.max(0,Math.min(t.corner,7,w/2,h/2));
  box(c,left,top,w,h,corner,t.sky);
  if (w-2 > 0 && h-4 > 0) {
    box(c,left+1,top+1,w-2,h-4,Math.min(corner,(w-2)/2,(h-4)/2),t.haze);
  }
  if (w-4 > 0 && h-7 > 0) {
    box(c,left+2,top+2,w-4,h-7,Math.min(corner,(w-4)/2,(h-7)/2),t.floor);
  }
  if (left+w-5 > left+5 && h >= 6) {
    line(c,left+5,top+3,left+w-5,top+3,2,t.rim);
  }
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
      if (cell==="@") figure(c,"actor",cell,x,y,29);
      else if (cell==="!" || cell==="o") figure(c,"actor","shade",x,y,29);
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
      if (row[i]==="@") figure(c,"actor","@",x,y-1,27,29);
      else if (row[i]==="!" || row[i]==="o") figure(c,"actor","sentry",x,y,26,30);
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
        figure(c,"actor",tile,x,y,39,32);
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
  figure(c,"card",face,x,y,w,h,selected);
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

// A points notice can name the previous player. Only the current
// action prompt is authoritative for highlighting a seat.
function seatStrip(scene,lines,prompt=lines.at(-1)) {
  const {c}=scene;
  const active=/(?:^P|^Pass to P)([1-4])(?: CPU| to |\.|  )/m.exec(prompt)?.[1];
  const scores=[...lines[1].matchAll(/([CP][1-4]) (\d+)/g)];
  for (let i=0;i<4;i++) {
    const x=15+i*115;
    if (Number(active)===i+1) box(c,x-3,6,111,51,16,seats[i]);
    box(c,x,9,105,45,14,ink);
    medallion(scene,i,x+24,31,20);
    const score=scores[i];
    if (score) {
      figure(c,"score",score[2],x+73,41,36,20);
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
  seatStrip(scene,lines,lines[index+2]);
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
    figure(c,"bid",count+"x"+face,x,124,140,45);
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
    for (const [i,face] of dice.entries()) {
      const x=240+(i-(dice.length-1)/2)*68;
      figure(c,"die",face,x,235,52);
      die(c,x,235,52,face,t.light);
    }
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
      figure(c,"score",value,x,127,52,32);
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
    figure(c,"card",rank,x,y,step-4,70,!!mark);
    box(c,x-step/2+2,y-35,step-4,70,6,mark?gold:white);
    label(c,rank,x,y-8,21,ink,step-6);
    star(c,x,y+16,9,t.haze);
    if (mark) shape(c,gold,x-7,y-41,x+7,y-41,x,y-51);
  }
  return [i,i];
}

function shells(scene,lines) {
  const {c,t}=scene, rows=lines.slice(2,7);
  if (rows.length!==5 || !rows.every(row=>/^(?: [.#1-9] |\[\.\]){5}$/.test(row))) return null;
  sky(scene);
  // Keep the beam outside the grid, clear of the spawn marker.
  oval(c,430,60,32,32,t.light);
  oval(c,443,51,28,28,t.sky);
  shape(c,t.light+"44",49,106,0,61,0,121);
  shape(c,white,25,194,39,110,61,110,76,194);
  shape(c,"#ec5064",32,159,65,132,69,151,28,179);
  box(c,30,95,40,20,3,ink);
  box(c,34,99,32,12,2,gold);
  shape(c,"#ec5064",24,95,50,75,76,95);
  box(c,0,193,480,95,0,gradient(c,193,95,t.haze,t.floor));
  for (let i=0;i<58;i++) {
    const x=i*157%480, y=195+i*17%92;
    line(c,x,y,x+9+i%18,y,2,i%3?t.rim:t.light);
  }
  shape(c,ink,381,190,469,190,453,212,397,212);
  medallion(scene,0,425,159,32);
  deck(scene,103,7,274,272);
  const colors=[white,"#72e6ec","#f9a6c5","#d7f58a",gold,"#cab3ff","#fe906e","#feb2f1","#b1ffce"];
  for (let j=0;j<5;j++) for (let i=0;i<5;i++) {
    const x=136+i*52, y=39+j*52;
    const token=rows[j].slice(3*i,3*i+3), mark=token[1];
    figure(c,"tile",mark,x,y,48,48,token==="[.]");
    box(c,x-24,y-24,48,48,t.corner,t.floor);
    if (token==="[.]") {
      box(c,x-24,y-24,48,48,t.corner,t.light);
      box(c,x-21,y-21,42,42,t.corner,ink);
      star(c,x,y,15,t.light);
    } else if (mark==="#") {
      shape(c,t.rim,x-20,y+6,x-11,y-15,x+7,y-18,x+20,y+1,x+12,y+15,x-8,y+18);
      shape(c,t.sky,x-20,y+6,x-6,y,x+20,y+1,x+12,y+15,x-8,y+18);
      label(c,"#",x,y,21);
    } else if (mark!==".") {
      const color=colors[Number(mark)-1];
      shape(c,color,x-20,y-4,x+20,y-4,x+8,y+18,x-8,y+18);
      for (let l=-2;l<=2;l++) oval(c,x+6*l,y-11+l*l*1.8,8,8,color);
      for (let l=-2;l<=2;l++) line(c,x,y+16,x+7*l,y-15+l*l*2,1,ink+"55");
      oval(c,x,y,12,12,color);
      label(c,mark,x,y+1,22,ink);
    }
  }
  return [2,6];
}

function monster(c,x,y,ogre) {
  const color=ogre?"#ffad4f":"#93ef68";
  for (const d of [-1,1]) {
    if (ogre) shape(c,white,x+4*d,y-6,x+13*d,y-14,x+11*d,y-2);
    else shape(c,color,x+6*d,y-5,x+15*d,y-9,x+11*d,y+2,x+3*d,y+4);
  }
  box(c,x-11,y-8,22,20,ogre?5:10,color);
  for (const d of [-1,1]) {
    line(c,x+3*d,y,x+7*d,y-3,3,ink);
    if (ogre) shape(c,white,x+4*d,y+9,x+7*d,y+3,x+8*d,y+9);
  }
  line(c,x-3,y+6,x+3,y+6,2,ink);
}

function cavern(scene,lines) {
  const {c,t}=scene, rows=lines.slice(3,12);
  if (rows.length!==9 || !rows.every(row=>/^[#.@$k>!*gO~]{13}$/.test(row))) return null;
  sky(scene);
  deck(scene,6,4,468,277);
  for (let j=0;j<9;j++) for (let i=0;i<13;i++) {
    const x=30+35*i, y=23+30*j;
    if (rows[j][i]==="@") figure(c,"actor","@",x,y,29);
    if ("gO".includes(rows[j][i])) figure(c,"foe",rows[j][i],x,y,28);
    switch (rows[j][i]) {
      case "#":
        tintTile(scene,x,y,35,30);
        line(c,x-1,y-11,x-1,y-1,2,t.sky);
        line(c,x-15,y-1,x+15,y-1,2,t.sky);
        line(c,x+9,y-1,x+9,y+10,2,t.sky);
        break;
      case "~":
        box(c,x-17.5,y-15,35,30,0,"#185789");
        for (let k=-1;k<=1;k++) {
          const v=y+k*8;
          for (const d of [-1,1]) line(c,x,v-2,x+d*10,v+2,2,"#77def7");
        }
        break;
      case ".": oval(c,x,y,1.5,1.5,t.rim+"aa"); break;
      case "@": medallion(scene,0,x,y,14); break;
      case "g": case "O": monster(c,x,y,rows[j][i]==="O"); break;
      case "$":
        oval(c,x,y+2,11,11,"#dc6c33");
        oval(c,x,y,11,11,gold);
        label(c,"$",x,y,16,ink);
        break;
      case "k":
        oval(c,x-5,y-5,7,7,gold);
        oval(c,x-5,y-5,3,3,t.sky);
        line(c,x-2,y-2,x+11,y+11,4,gold);
        for (const n of [5,10]) line(c,x+n,y+n,x+n+4,y+n-4,3,gold);
        break;
      case ">":
        for (let n=0;n<3;n++) box(c,x-14+n*4,y+8-n*8,26-n*4,6,1,gold);
        label(c,">",x+2,y,23,ink);
        break;
      case "!":
        box(c,x-4,y-12,8,10,2,white);
        oval(c,x,y+3,10,9,"#ff4877");
        label(c,"!",x,y+3,14,white);
        break;
      case "*":
        for (const [u,v] of [[0,13],[11,6],[11,-6]]) {
          line(c,x-u,y-v,x+u,y+v,3,"#5ee9ff");
        }
        star(c,x,y,8,white);
        break;
    }
  }
  return [3,11];
}

function lanes(scene,lines) {
  const {c,t}=scene, rows=lines.slice(1,10);
  if (rows.length!==9 || !rows.every(row=>/^\|[ O.+!@]{13}\|$/.test(row))) return null;
  const player=Number(/P([1-4])/i.exec(lines[0])?.[1] || 1)-1;
  sky(scene);
  for (const x of [49,431]) {
    line(c,x,0,x,61,3,t.rim);
    for (const n of [40,30,23]) oval(c,x,61,n,n+6,n===23?gold:t.rim+"44");
    for (const d of [-1,1]) {
      box(c,x-13,57+26*d,26,8,4,t.floor);
      line(c,x+d*6,39,x+d*6,83,2,"#db7932");
    }
    star(c,x,61,10,white);
    line(c,x,91,x,111,3,t.rim);
    shape(c,"#fa6f69",x,105,x+7,127,x-7,127);
  }
  // Project Roc's exact track, including the last visible point on a
  // hooked throw. Never recalculate the roll from the player's aim.
  const laneX=(i,y)=>240+(i-7)*(15+0.051*y);
  for (const side of [-1,1]) {
    for (const [n,color] of [[7.7,t.rim],[7.52,ink],[7.25,t.floor]]) {
      shape(c,color,240,0,laneX(7+n*side,0),0,laneX(7+n*side,288),288,240,288);
    }
  }
  for (let i=1;i<=13;i++) {
    const a=i-0.5,b=i+0.5;
    shape(c,i%2?"#d08f57":"#dfa766",laneX(a,0),0,laneX(b,0),0,
      laneX(b,288),288,laneX(a,288),288);
    for (const y of [i*41%83,97+i*19%145]) {
      line(c,laneX(a,y),y,laneX(b,y),y,1,"#a7684488");
    }
    line(c,laneX(i,216),216,laneX(i,223),223,2,ink);
  }
  let last;
  for (let j=0;j<9;j++) for (let i=0;i<15;i++) {
    const y=22+j*29, x=laneX(i,y), tile=rows[j][i];
    if (tile==="O" || tile===".") figure(c,"pin",tile,x,y,17,28);
    if (tile==="+" || tile==="!") figure(c,"track",tile,x,y,18);
    if (tile==="O") {
      oval(c,x,y+11,10,4,"#57263388");
      oval(c,x,y+4,8,10,white);
      oval(c,x,y-9,5,6,white);
      box(c,x-4,y-9,8,10,1,white);
      line(c,x-4,y-4,x+4,y-4,3,"#dc3151");
      oval(c,x+3,y+5,2,5,"#ebd9cc");
    } else if (tile===".") {
      oval(c,x,y+7,7,4,"#875036");
    } else if ("+!@".includes(tile)) {
      if (last) line(c,...last,x,y,3,t.sky);
      last=[x,y];
      if (tile==="@") {
        figure(c,"actor","ball",x,y,46);
        medallion(scene,player,x,y,23);
      }
      else if (tile==="!") {
        oval(c,x,y,12,12,"#c22448");
        label(c,"!",x,y,18);
      } else {
        oval(c,x,y,8,8,t.sky);
        star(c,x,y,6,t.light);
      }
    }
  }
  return [1,9];
}

function ribbon(scene,lines) {
  const {c,t}=scene, rows=lines.slice(1,10);
  if (rows.length!==9 || !rows.every(row=>/^[.o@*#!+](?: [.o@*#!+]){10}$/.test(row))) return null;
  sky(scene);
  deck(scene,24,7,432,273);
  for (let j=0;j<9;j++) for (let i=0;i<11;i++) {
    const x=50+i*38,y=27+j*29;
    box(c,x-18,y-13,36,27,t.corner,(i+j)%2?t.floor:t.floor+"aa");
    switch (rows[j][2*i]) {
      case "@": medallion(scene,0,x,y,14); break;
      case "o":
        // Adjacent folds need not be consecutive body segments.
        // Distinct beads keep each occupied cell unambiguous.
        oval(c,x,y+1,16,12,ink);
        oval(c,x,y,14,10,t.light);
        oval(c,x,y,8,6,t.haze);
        line(c,x-10,y-4,x-5,y-7,2,white);
        break;
      case "*":
        for (const d of [-1,1]) oval(c,x+4*d,y+3,8,10,"#ff526b");
        shape(c,"#a9ff7b",x,y-5,x+3,y-12,x+12,y-13,x+7,y-7);
        line(c,x-7,y+1,x-4,y-3,3,white);
        break;
      case "!":
        for (const d of [-1,1]) {
          for (const dy of [-6,0,6]) line(c,x+d*8,y+dy,x+d*14,y+dy-2,3,white);
        }
        oval(c,x,y,11,13,ink);
        oval(c,x,y+3,10,9,"#fe765a");
        line(c,x,y-6,x,y+12,2,ink);
        for (const dx of [-5,5]) {
          oval(c,x+dx,y+2,2,2,ink);
          oval(c,x+dx,y-7,2,2,white);
        }
        break;
      case "+":
        for (const s of [-1,1]) {
          line(c,x+12*s,y-8,x+12*s,y+8,2,"#ff7658");
          line(c,x-8,y+11*s,x+8,y+11*s,2,"#ff7658");
        }
        label(c,"+",x,y,20,gold);
        break;
      case "#":
        tintTile(scene,x,y,37,28);
        label(c,"#",x,y,18,t.rim);
        break;
      default:
        line(c,x-3,y+1,x,y-2,2,t.rim+"88");
    }
  }
  return [1,9];
}

function orbit(scene,lines) {
  const {c,t}=scene, rows=lines.slice(1,10);
  if (rows.length!==9 || !rows.every(row=>/^[.@*!](?: [.@*!]){6}$/.test(row))) return null;
  sky(scene);
  oval(c,22,48,31,31,t.rim);
  oval(c,29,41,31,31,t.floor);
  line(c,-8,68,64,29,4,t.light);
  oval(c,475,238,57,57,t.haze);
  oval(c,475,250,57,57,t.sky);
  line(c,408,249,486,210,5,t.rim);
  deck(scene,67,4,346,277);
  for (let i=0;i<7;i++) {
    const x=99+47*i;
    box(c,x-22,11,44,263,9,i%2?t.floor+"88":ink+"77");
    for (let j=0;j<9;j++) {
      const y=24+29.5*j;
      switch (rows[j][2*i]) {
        case "@":
          shape(c,t.rim,x,y-14,x+21,y+11,x,y+8,x-21,y+11);
          for (const d of [-1,1]) line(c,x+d*15,y+9,x+d*15,y+13,3,gold);
          medallion(scene,0,x,y,13);
          break;
        case "*":
          oval(c,x,y,16,14,gold+"2e");
          star(c,x,y,14,gold);
          star(c,x,y,7,white);
          break;
        case "!":
          shape(c,"#fc8153",x-15,y-2,x-7,y-12,x+6,y-13,x+15,y-3,x+10,y+9,x-5,y+13);
          shape(c,"#a83a4b",x-11,y-5,x+9,y-7,x+12,y+1,x+4,y+10,x-7,y+9);
          label(c,"!",x,y,18);
          break;
        default: oval(c,x,y,1.5,1.5,t.rim+"66");
      }
    }
  }
  return [1,9];
}

function vaultDice(scene,lines) {
  const {c,t}=scene;
  const dice=/^Dice +([1-6-](?: [1-6-]){4})$/.exec(lines[2]);
  const locks=/^(?:Locks|Holds) +([.H](?: [.H]){4})$/.exec(lines[3]);
  const status=/^Die +([1-5]) +Rolls +(\d+(?:\/\d+)?)$/.exec(lines[4]);
  if (!dice || !locks || !status) return null;
  felt(scene);
  seatStrip(scene,lines);
  deck(scene,13,69,454,200);
  for (let i=0;i<5;i++) {
    const x=66+87*i;
    const held=locks[1][2*i]==="H", face=dice[1][2*i], selected=i+1===Number(status[1]);
    figure(c,"die",face,x,145,74,130,selected);
    if (selected) {
      box(c,x-41,81,82,138,10,gold);
      shape(c,gold,x-9,219,x+9,219,x,229);
    }
    box(c,x-37,85,74,130,8,t.floor);
    label(c,String(i+1),x,101,15,selected?gold:white);
    if (face==="-") {
      box(c,x-29,116,58,58,9,ink);
      label(c,"—",x,145,24,t.rim);
    } else die(c,x,145,58,face,held?t.light:white);
    if (held) {
      box(c,x-24,186,48,20,4,t.light);
      label(c,"Held",x,196,14,ink);
    } else label(c,"Free",x,196,14,white);
  }
  label(c,"Die "+status[1]+"     Rolls "+status[2],240,246,19);
  return [2,4];
}

const sectors=[20,1,18,4,13,6,10,15,2,17,3,19,7,16,8,11,14,9,12,5];

function darts(scene,lines) {
  const {c,t}=scene;
  const aim=/^Aim +([SDTB]) +(\d+)$/.exec(lines[2]);
  const status=/^Left +(\d+) +Darts +(\d+)$/.exec(lines[3]);
  if (!aim || !status) return null;
  const mode=aim[1], value=Number(aim[2]);
  const bull=mode==="B", index=sectors.indexOf(value);
  if (bull ? value!==25 && value!==50 : index<0) return null;
  felt(scene);
  seatStrip(scene,lines);
  const centerX=132, centerY=172;
  const point=(segment,r)=>{
    const angle=segment*Math.PI/10;
    return [centerX+r*Math.sin(angle),centerY-r*Math.cos(angle)];
  };
  oval(c,centerX,centerY,111,111,t.rim);
  oval(c,centerX,centerY,108,108,ink);
  for (let i=0;i<20;i++) {
    const bed=i%2?"#ffe9bd":"#21253a", band=i%2?"#1aaa7e":"#dc3f57";
    for (const [r,color] of [[84,band],[74,bed],[55,band],[45,bed]]) {
      shape(c,color,centerX,centerY,...point(i-.5,r),...point(i,r),...point(i+.5,r));
    }
    line(c,centerX,centerY,...point(i-.5,84),.8,t.rim);
    label(c,String(sectors[i]),...point(i,95),14,i===index?gold:white);
  }
  oval(c,centerX,centerY,15,15,"#0e906e");
  oval(c,centerX,centerY,7,7,"#fc465e");
  const radius=bull?(value===25?11:0):({D:79,T:50,S:65})[mode];
  const [x,y]=point(bull?0:index,radius);
  oval(c,x,y,7,7,ink);
  oval(c,x,y,5,5,gold);
  oval(c,x,y,2,2,ink);
  deck(scene,261,69,200,200);
  const title=bull?(value===25?"Outer bull":"Inner bull"):({D:"Double",S:"Single",T:"Triple"})[mode];
  label(c,title,361,96,18,t.light);
  label(c,mode+" "+value,361,131,32);
  line(c,277,157,445,157,2,t.rim);
  label(c,"Left",361,179,16,t.light);
  label(c,status[1],361,209,30);
  label(c,"Darts  "+status[2],361,245,18,gold);
  return [2,3];
}

function mirrorMarket(scene, lines) {
  if (!Array.isArray(lines) || lines.length < 6) return null;
  const parseRow = (line, prefix) => {
    const raw = String(line ?? "");
    if (!raw.startsWith(prefix)) return null;
    const body = raw.slice(prefix.length);
    const items = [];
    for (let i = 0; i < body.length; i += 4) {
      const seg = body.slice(i, i + 4);
      const m = /^  ([<>])([A-Z])$/.exec(seg);
      if (!m) return null;
      items.push({ dir: m[1], letter: m[2] });
    }
    return items.length >= 2 ? items : null;
  };
  const north = parseRow(lines[1], "North   ");
  const mirror = parseRow(lines[2], "Mirror  ");
  const yours = parseRow(lines[3], "Yours   ");
  if (!north || !mirror || !yours || north.length !== mirror.length || north.length !== yours.length) return null;
  const n = yours.length;
  const markerRaw = String(lines[4] ?? "");
  const matchRaw = String(lines[5] ?? "");
  if (!markerRaw.startsWith("        ") || !matchRaw.startsWith("Match   ")) return null;
  const marks = [];
  const matches = [];
  for (let i = 0; i < n; i++) {
    marks.push(markerRaw.slice(8 + i * 4, 12 + i * 4).trim());
    matches.push(matchRaw.slice(8 + i * 4, 12 + i * 4).trim());
  }

  const { c, t } = scene;
  sky(scene);
  deck(scene, 14, 14, 452, 260);
  const gap = 8;
  const cardW = Math.min(64, Math.floor((356 - gap * (n - 1)) / n));
  const rowW = n * cardW + (n - 1) * gap;
  const startX = Math.round(240 + 30 - rowW / 2);

  const rowSpecs = [
    { name: "NORTH", items: north, y: 58, h: 48, interactive: false },
    { name: "MIRROR", items: mirror, y: 120, h: 48, interactive: false },
    { name: "YOURS", items: yours, y: 186, h: 58, interactive: true },
  ];

  for (const spec of rowSpecs) {
    label(c, spec.name, 52, spec.y + spec.h / 2, 11, t.light, 64);
    for (let i = 0; i < n; i++) {
      const x = startX + i * (cardW + gap);
      const item = spec.items[i];
      const mark = spec.interactive ? marks[i] : "";
      const isCursor = mark === "^^";
      const isPicked = mark === "**";
      const inSpan = mark === "--";
      const isOk = matches[i] === "ok";
      if (spec.interactive) {
        figure(c, "stall", String(i), x + cardW / 2, spec.y + spec.h / 2, cardW, spec.h, isCursor);
      }
      if (spec.interactive && (isCursor || isPicked || inSpan)) {
        box(c, x - 3, spec.y - 3, cardW + 6, spec.h + 6, 10, isCursor ? gold : isPicked ? "#ff8372" : "#68dffa");
      }
      const bg = spec.interactive
        ? (isOk ? "#1d5c58" : "#22345c")
        : (spec.name === "MIRROR" ? "#26365e" : "#1a2847");
      box(c, x, spec.y, cardW, spec.h, 8, bg);
      const arrowColor = item.dir === ">" ? "#68dffa" : "#ffcf56";
      label(c, item.dir + item.letter, x + cardW / 2, spec.y + spec.h / 2, Math.min(20, Math.round(cardW * 0.36)), arrowColor, cardW - 6);
      if (spec.interactive) {
        const badgeColor = isOk ? "#62ffce" : "#9eb5d9";
        label(c, isOk ? "ok" : "··", x + cardW / 2, spec.y + spec.h + 15, 11, badgeColor);
      }
    }
  }
  return [1, 5];
}

export function computePlayhouseBoardLayout({
  cols = 1,
  rows = 1,
  rightPad = 0,
  frameWidth = 480,
  frameHeight = 288,
  containerWidth,
  viewportWidth,
  viewportHeight,
  deckPadX = 8,
  headerHeight = 24,
  bottomPad = 8,
  outerPad = 12,
} = {}) {
  const colCount = Math.max(1, Math.floor(Number.isFinite(cols) && cols > 0 ? cols : 1));
  const rowCount = Math.max(1, Math.floor(Number.isFinite(rows) && rows > 0 ? rows : 1));
  const safeRight = Number.isFinite(rightPad) && rightPad > 0 ? Math.floor(rightPad) : 0;
  const safeDeckX = Number.isFinite(deckPadX) && deckPadX >= 0 ? Math.floor(deckPadX) : 8;
  const safeHdr = Number.isFinite(headerHeight) && headerHeight >= 0 ? Math.floor(headerHeight) : 24;
  const safeBottom = Number.isFinite(bottomPad) && bottomPad >= 0 ? Math.floor(bottomPad) : 8;
  const safeOuter = Number.isFinite(outerPad) && outerPad >= 0 ? Math.floor(outerPad) : 12;

  const logicalW = Number.isFinite(frameWidth) && frameWidth > 0 ? Math.floor(frameWidth) : 480;
  const logicalH = Number.isFinite(frameHeight) && frameHeight > 0 ? Math.floor(frameHeight) : 288;
  const vw = Number.isFinite(viewportWidth) && viewportWidth > 0 ? viewportWidth : logicalW;
  const hasPositiveVh = Number.isFinite(viewportHeight) && viewportHeight > 0;
  const vh = hasPositiveVh ? viewportHeight : 768;
  const cw = Number.isFinite(containerWidth) && containerWidth > 0 ? containerWidth : vw;

  // Responsive display target matching grid-canvas.mjs (narrow phones + soft keyboard).
  const vwCap = vw < logicalW ? Math.max(120, vw - 16) : vw;
  const displayW = Math.max(120, Math.min(logicalW, Math.floor(Math.min(logicalW, cw, vwCap))));
  const displayH = hasPositiveVh && vh < 520
    ? Math.min(vh, Math.max(120, Math.min(logicalH, Math.floor(vh * 0.45))))
    : logicalH;

  // In the drawing coordinate box (frameW x frameH), keep the deck + right gutter strictly in-bounds.
  const minLeft = safeDeckX;
  const minTop = safeHdr;
  const padX = Math.max(safeDeckX, safeOuter);
  const padBottom = Math.max(safeBottom, 8);
  const maxW = Math.max(1, logicalW - padX * 2 - safeRight);
  const maxH = Math.max(1, logicalH - safeHdr - padBottom);
  const fitCell = Math.min(Math.floor(maxW / colCount), Math.floor(maxH / rowCount));
  const cell = Math.max(1, fitCell);
  const boardW = cell * colCount;
  const boardH = cell * rowCount;
  const overflowX = boardW > maxW;
  const overflowY = boardH > maxH;
  const frameW = overflowX ? boardW + safeRight + padX * 2 : logicalW;
  const frameH = overflowY ? boardH + safeHdr + padBottom : logicalH;
  const left = Math.max(minLeft, Math.round((frameW - boardW - safeRight) / 2));
  const top = Math.max(minTop, Math.round(safeHdr + (frameH - safeHdr - padBottom - boardH) / 2));
  return {
    frameW,
    frameH,
    displayW,
    displayH,
    maxW,
    maxH,
    cell,
    boardW,
    boardH,
    left,
    top,
    rightPad: safeRight,
    deckX: left - safeDeckX,
    deckY: top - safeHdr,
    deckW: boardW + safeDeckX * 2 + safeRight,
    deckH: boardH + safeHdr + safeBottom,
    overflowX,
    overflowY,
    overflow: overflowX || overflowY,
  };
}

function defaultBoard(scene, id, rawLines, style) {
  if (!Array.isArray(rawLines) || rawLines.length < 4) return null;
  const normId = typeof id === "string" ? id.trim().toLowerCase() : "";
  const lines = rawLines.map(v => (typeof v === "string" ? v : (typeof v === "number" || typeof v === "boolean" ? String(v) : "")));

  const isBracketGame = normId === "pipe-puzzle" || normId === "tents-and-trees" || normId === "shikaku" ||
    normId === "window-tax" || normId === "lantern-logic";
  const isBinairoRow = raw => !isBracketGame && /^(?:\[[01.]\]|\([01.]\)| [01.] )+(?: !)?$/.test(raw);
  const isCursorPairRow = raw => {
    if (raw.length < 6 || raw.length % 2 !== 0) return false;
    if (normId === "wildfire-spread") return /^(?:[ >][T",o*=.])+$/.test(raw);
    if (normId === "epidemic-grid") return /^(?:[ >][*.o])+$/.test(raw);
    return /^(?:[ >][#F?.1-8*@x])+$/.test(raw);
  };

  const BRACKET_CELL_RE = /^(?:\[[^\s]\]|\([^\s][)!]| [^\s] )$/;
  const parseBracketCells = body => {
    let b = body;
    if (b.length % 3 === 2 && b[b.length - 2] === " " && b[b.length - 1] !== " ") {
      b += " ";
    }
    if (b.length < 9 || b.length % 3 !== 0) return null;
    const cells = [];
    for (let i = 0; i < b.length; i += 3) {
      const seg = b.slice(i, i + 3);
      if (!BRACKET_CELL_RE.test(seg)) return null;
      cells.push({ token: seg[1], selected: seg[0] === "[", fixed: seg[0] === "(" });
    }
    return cells;
  };

  const parseBracketRow = raw => {
    if (!isBracketGame) return null;
    const str = String(raw ?? "").replace(/\r$/, "");
    if (str.length < 8) return null;

    if (id === "pipe-puzzle") {
      // Real pipe-puzzle rows wrap 3-char cells with 1-char leading [> ] and trailing [> ] source/drain markers.
      const hasLeadingMargin = str[0] === ">" || (str[0] === " " && (str[1] === "[" || str[1] === "(" || str[1] === " "));
      if (hasLeadingMargin) {
        let rest = str.slice(1);
        let note = null;
        if (rest.endsWith(">")) {
          note = ">";
          rest = rest.slice(0, -1);
        } else if (rest.length % 3 === 1 && rest.endsWith(" ")) {
          rest = rest.slice(0, -1);
        }
        const cells = parseBracketCells(rest);
        if (cells) return { cells, note, hasRowClue: false };
      }
      const cells = parseBracketCells(str);
      return cells ? { cells, note: null, hasRowClue: false } : null;
    }

    if (id === "lantern-logic" || id === "window-tax") {
      const m = /^(.*)  (\d+)( !)?\s*$/.exec(str);
      if (m) {
        const cells = parseBracketCells(m[1]);
        if (cells) {
          return { cells, note: m[3] ? `${m[2]} !` : m[2], hasRowClue: true };
        }
      }
      const cells = parseBracketCells(str);
      return cells ? { cells, note: null, hasRowClue: false } : null;
    }

    if (id === "tents-and-trees") {
      const m = /^(.*) (\d+[!=]?)\s*$/.exec(str);
      if (m) {
        const cells = parseBracketCells(m[1]);
        if (cells) {
          return { cells, note: m[2], hasRowClue: true };
        }
      }
      const cells = parseBracketCells(str);
      return cells ? { cells, note: null, hasRowClue: false } : null;
    }

    const cells = parseBracketCells(str);
    return cells ? { cells, note: null, hasRowClue: false } : null;
  };

  const stripWaiting = raw => raw.replace(/\s+\d+\s+waiting$/, "");
  const stripOrbitPrefix = raw => (id === "orbit-arcade" ? raw.replace(/^Ring\s+\d+\s+\([^)]+\)\s+/, "") : raw);
  const isRow = raw => {
    const cleaned = stripOrbitPrefix(stripWaiting(String(raw || "").trimEnd()));
    if (cleaned.length < 4 || cleaned.length > 64) return false;
    if (/^[A-Za-z][A-Za-z0-9 _-]{1,24}:\s/.test(cleaned)) return false;
    const isCompactBoardRow = !/\s/.test(cleaned) && (
      /[#~=:*+^><|[\](){}/\\,;_]/.test(cleaned) ||
      (cleaned.match(/\./g) || []).length >= 2
    );
    if (!isCompactBoardRow && /[a-z]{3,}/i.test(cleaned)) return false;
    return /^[0-9A-Za-z.*#@$%+!~?=<>^v\-_|[\]/\\(){},":;│─└┌┐┘┼┃━┗┏┓┛╋ ]+$/.test(cleaned);
  };

  let bestStart = -1, bestLen = 0, mode = "generic";
  let curStart = -1, curLen = 0, curWidth = 0, curMode = "generic";

  // Check artillery-wind / sky+terrain block first (all-space sky rows must stay intact).
  for (let i = 1; i < lines.length; i++) {
    const raw = String(lines[i] ?? "");
    const okSky = raw.length >= 10 && raw.length <= 64 && /^[ #.PC]+$/.test(raw);
    if (okSky && (curLen === 0 || (curMode === "terrain" && raw.length === curWidth))) {
      if (curLen === 0) { curStart = i; curWidth = raw.length; curMode = "terrain"; }
      curLen++;
    } else {
      if (curMode === "terrain" && curLen >= 4) {
        const block = lines.slice(curStart, curStart + curLen).join("");
        if (block.includes("#") && (block.includes("P") || block.includes("C")) && curLen > bestLen) {
          bestStart = curStart; bestLen = curLen; mode = "terrain";
        }
      }
      curStart = okSky ? i : -1;
      curLen = okSky ? 1 : 0;
      curWidth = okSky ? raw.length : 0;
      curMode = okSky ? "terrain" : "generic";
    }
  }
  if (curMode === "terrain" && curLen >= 4) {
    const block = lines.slice(curStart, curStart + curLen).join("");
    if (block.includes("#") && (block.includes("P") || block.includes("C")) && curLen > bestLen) {
      bestStart = curStart; bestLen = curLen; mode = "terrain";
    }
  }

  // Generic / bracket / binairo / cursor-pair / elevator-dispatch contiguous block scan.
  curStart = -1; curLen = 0; curWidth = 0; curMode = "generic";
  if (mode !== "terrain") {
    for (let i = 1; i < lines.length; i++) {
      const untrimmed = String(lines[i] ?? "").replace(/\r$/, "");
      const raw = untrimmed.trimEnd();
      const cleaned = stripOrbitPrefix(stripWaiting(raw));
      let rowMode = null;
      let bracketParsed = null;
      if (isBracketGame) {
        bracketParsed = parseBracketRow(untrimmed);
        if (bracketParsed) rowMode = bracketParsed.hasRowClue ? "bracket-clue" : "bracket";
      }
      if (!rowMode && isBinairoRow(untrimmed)) rowMode = "binairo";
      else if (!rowMode && isCursorPairRow(raw)) rowMode = "minesweeper";
      else if (!rowMode && isRow(raw)) rowMode = "generic";
      const ok = rowMode !== null;
      const comparableLen = (rowMode === "bracket" || rowMode === "bracket-clue")
        ? bracketParsed.cells.length
        : rowMode === "binairo"
          ? untrimmed.replace(/ !$/, "").length
          : cleaned.length;
      const widthMatches = (rowMode === "bracket" || rowMode === "bracket-clue")
        ? comparableLen === curWidth
        : Math.abs(comparableLen - curWidth) <= 1;
      if (ok && (curLen === 0 || (curMode === rowMode && widthMatches))) {
        if (curLen === 0) { curStart = i; curWidth = comparableLen; curMode = rowMode; }
        curLen++;
      } else {
        if (curLen >= 3 && curLen > bestLen) { bestStart = curStart; bestLen = curLen; mode = curMode; }
        curStart = ok ? i : -1;
        curLen = ok ? 1 : 0;
        curWidth = ok ? comparableLen : 0;
        curMode = ok ? rowMode : "generic";
      }
    }
    if (curLen >= 3 && curLen > bestLen) { bestStart = curStart; bestLen = curLen; mode = curMode; }
  }
  if (bestStart < 1 || bestLen < 3) return null;

  const rawSlice = lines.slice(bestStart, bestStart + bestLen);
  const waitNotes = [];
  const slice = rawSlice.filter(l => !/^\s*[+-]{4,}\s*$/.test(l));
  if (slice.length < 3) return null;

  let usePipeColumns = false;
  if (mode === "generic") {
    const strippedLines = slice.map(raw =>
      stripOrbitPrefix(stripWaiting(String(raw ?? "").trimEnd())).replace(/^\s*\|/, "").replace(/\|\s*$/, "")
    );
    const pipeCounts = strippedLines.map(s => (s.match(/\|/g) || []).length);
    const firstCount = pipeCounts[0];
    usePipeColumns = id !== "centipede-trail" && firstCount > 0 &&
      pipeCounts.every(n => n === firstCount) &&
      strippedLines.every(s => s.split("|").every(cell => cell.trim().length <= 4));
  }

  const rows = slice.map((raw, rIdx) => {
    const str = String(raw ?? "").replace(/\r$/, "");
    if (mode === "terrain") {
      return [...str].map(ch => ({ token: ch, selected: false, fixed: false }));
    }
    if (mode === "binairo") {
      const body = str.replace(/ !$/, "");
      const cells = [];
      for (let i = 0; i < body.length; i += 3) {
        const seg = body.slice(i, i + 3);
        cells.push({ token: seg[1] ?? " ", selected: seg[0] === "[", fixed: seg[0] === "(" });
      }
      if (str.endsWith(" !")) waitNotes[rIdx] = "!";
      return cells;
    }
    if (mode === "minesweeper") {
      const body = str.trimEnd();
      const cells = [];
      for (let i = 0; i < body.length; i += 2) {
        cells.push({ token: body[i + 1] ?? " ", selected: body[i] === ">", fixed: false });
      }
      return cells;
    }
    if (mode === "bracket" || mode === "bracket-clue") {
      const parsed = parseBracketRow(str);
      if (parsed?.note) waitNotes[rIdx] = parsed.note;
      return parsed ? parsed.cells : [];
    }
    const waitMatch = /\s+(\d+)\s+waiting$/.exec(str.trimEnd());
    if (waitMatch) waitNotes[rIdx] = waitMatch[1];
    const stripped = stripOrbitPrefix(stripWaiting(str.trimEnd())).replace(/^\s*\|/, "").replace(/\|\s*$/, "");
    if (usePipeColumns) {
      return stripped.split("|").map(cell => ({ token: cell.trim() || " ", selected: false, fixed: false }));
    }
    const spaced = stripped.trim().split(/\s+/);
    if (spaced.length >= 4 && spaced.every(tok => tok.length <= 3)) {
      return spaced.map(tok => ({ token: tok, selected: false, fixed: false }));
    }
    return [...stripped].map(ch => ({ token: ch, selected: false, fixed: false }));
  });

  const rowCount = rows.length;
  const colCount = Math.max(...rows.map(r => r.length));
  if (colCount < 3) return null;
  const distinct = new Set(rows.flat().map(cell => String(cell.token).trim()).filter(Boolean));
  if (distinct.size < 1) return null;

  const {c, t} = scene;
  sky(scene);
  const rightPad = waitNotes.some(Boolean) ? 26 : 0;
  const win = typeof globalThis !== "undefined" ? globalThis.window : null;
  const vv = win?.visualViewport;
  const layout = computePlayhouseBoardLayout({
    cols: colCount,
    rows: rowCount,
    rightPad,
    frameWidth: 480,
    frameHeight: 288,
    containerWidth: style?.containerWidth,
    viewportWidth: style?.viewportWidth ?? vv?.width ?? win?.innerWidth,
    viewportHeight: style?.viewportHeight ?? vv?.height ?? win?.innerHeight,
  });
  const { cell, boardW, boardH, left, top, deckX, deckY, deckW, deckH } = layout;
  deck(scene, deckX, deckY, deckW, deckH);
  label(c, normId.replaceAll("-", " ").toUpperCase(), left + boardW / 2, top - 12, 11, t.light, boardW);

  const gameType = resolveCliGameType(normId, rows.map(row => row.map(cellObj => cellObj.token).join("")));
  const preserveDigits = normId === "binairo" || normId === "shikaku" || normId === "minesweeper" ||
    normId === "window-tax" || normId === "lantern-logic" || normId === "marble-roll" || normId === "reef-rush";
  const spriteWallGames = normId === "minesweeper" || normId === "window-tax" || normId === "river-crossing" || normId === "reef-rush";

  for (let r = 0; r < rowCount; r++) {
    for (let col = 0; col < rows[r].length; col++) {
      const cellObj = rows[r][col];
      const token = String(cellObj.token ?? "").trim();
      const x = left + col * cell + cell / 2;
      const y = top + r * cell + cell / 2;
      const gap = cell <= 4 ? 0 : (mode === "binairo" ? Math.min(4, Math.max(1, cell * 0.12)) : Math.min(2, Math.max(1, cell * 0.12)));
      const w = Math.max(1, cell - gap);
      const h = Math.max(1, cell - gap);
      const corner = cell <= 4 ? 0 : Math.min(t.corner, Math.max(1, Math.floor(cell * 0.2)));
      figure(c, "cell", `${col},${r}`, x, y, w, h, !!cellObj.selected);
      if (cellObj.selected) {
        box(c, x - cell / 2 + 0.5, y - cell / 2 + 0.5, Math.max(1, cell - 1), Math.max(1, cell - 1), corner, gold);
      }
      if (!token || (token === "." && normId !== "epidemic-grid")) {
        box(c, x - w / 2, y - h / 2, w, h, corner, (r + col) % 2 ? t.floor : t.sky);
        if (token === ".") oval(c, x, y, Math.max(1.2, cell * 0.08), Math.max(1.2, cell * 0.08), t.rim + "88");
      } else if ((token === "#" || token === "█") && !spriteWallGames) {
        tintTile(scene, x, y, w, h);
      } else {
        const lookupToken = (normId === "elevator-dispatch" && token.length > 1 && /^[A-Z]\d/.test(token)) ? "E" : token;
        const sprite = (w >= 4 && h >= 4)
          ? resolveCliSprite(gameType, lookupToken, { id: normId, theme: t, preserveDigits })
          : null;
        if (sprite) {
          if (cellObj.fixed && !cellObj.selected && w >= 6 && h >= 6) {
            box(c, x - w / 2 - 1, y - h / 2 - 1, w + 2, h + 2, corner, t.light + "66");
          }
          box(c, x - w / 2, y - h / 2, w, h, corner, (r + col) % 2 ? t.floor : t.sky);
          drawPixelSprite(c, sprite, x - w / 2, y - h / 2, w, h, {
            pad: Math.max(0.5, Math.min(2, cell * 0.08)),
          });
        } else if (token === "#" || token === "█") {
          tintTile(scene, x, y, w, h);
        } else if (token === "~") {
          box(c, x - w / 2, y - h / 2, w, h, corner, "#185789");
          line(c, x - w * 0.3, y, x + w * 0.3, y, Math.max(1.5, cell * 0.1), "#77def7");
        } else if (token === "@" || token === "H" || token === "P") {
          box(c, x - w / 2, y - h / 2, w, h, corner, t.floor);
          medallion(scene, 0, x, y, Math.max(5, cell * 0.42));
        } else if (token === "C") {
          box(c, x - w / 2, y - h / 2, w, h, corner, "#7c2d3e");
          label(c, "C", x, y + 0.5, Math.max(8, Math.round(cell * 0.5)), "#ff9b85");
        } else if (token === "*" || token === "$" || token === "+" || token === "G") {
          box(c, x - w / 2, y - h / 2, w, h, corner, t.floor);
          if (token === "*") star(c, x, y, Math.max(4, cell * 0.38), gold);
          else {
            box(c, x - w * 0.36, y - h * 0.36, w * 0.72, h * 0.72, corner, token === "+" ? "#68ffcd" : gold);
            label(c, token, x, y + 0.5, Math.max(8, Math.round(cell * 0.48)), ink);
          }
        } else if (token === "!" || token === "X" || token === "F") {
          box(c, x - w / 2, y - h / 2, w, h, corner, token === "F" ? "#ff9d42" : "#ff4864");
          label(c, token, x, y + 0.5, Math.max(8, Math.round(cell * 0.48)), white);
        } else {
          const num = /^\d+$/.test(token) ? Number(token) : -1;
          const fill = num === 0
            ? (cellObj.fixed ? "#284472" : "#1f3258")
            : num === 1
              ? (cellObj.fixed ? "#49c9ea" : "#68dffa")
              : num > 1 ? t.haze : t.rim + "44";
          const fg = num === 1 ? ink : white;
          if (cellObj.fixed && !cellObj.selected) {
            box(c, x - w / 2 - 1, y - h / 2 - 1, w + 2, h + 2, corner, t.light + "66");
          }
          box(c, x - w / 2, y - h / 2, w, h, corner, fill);
          label(c, token.slice(0, 2), x, y + 0.5, Math.max(8, Math.round(cell * 0.45)), fg, Math.max(1, w - 2));
        }
      }
    }
    if (waitNotes[r]) {
      label(c, waitNotes[r], left + boardW + 14, top + r * cell + cell / 2, 11, waitNotes[r].includes("!") ? "#ff6878" : gold, 24);
    }
  }
  return [bestStart, bestStart + bestLen - 1];
}

export function draw(c,id,lines,style) {
  const themeKey=typeof style?.tiles==="string"?style.tiles:"";
  const t=Object.hasOwn(themes,themeKey)?themes[themeKey]:themes.dusk;
  const avatars=animals.map((fallback,i)=>{
    const name=style?.avatars?.[i];
    return animals.includes(name)?name:fallback;
  });
  const scene={c,t,avatars};
  switch (id) {
    case "ribbon-rush": return ribbon(scene,lines);
    case "orbit-sweep": return orbit(scene,lines);
    case "vault-dice":
    case "poker-dice": return vaultDice(scene,lines);
    case "brass-darts": return darts(scene,lines);
    case "tide-merge": return shells(scene,lines);
    case "rune-caverns": return cavern(scene,lines);
    case "lantern-lanes": return lanes(scene,lines);
    case "ice-crown":
    case "domino-docks":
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
    case "mirror-market": return mirrorMarket(scene,lines);
    default: return defaultBoard(scene,id,lines,style);
  }
}
