import { figure } from "./motion.mjs";

// All pieces, scores and focus marks come from the same text the line
// player sees. The pictures never advance a round or decide legality.
const ink = "#10182b";
const gold = "#ffe178";
const silk = { A: "#4ce7d2", B: "#ff8372" };
const shade = { A: "#126779", B: "#962e51" };

function fade(c, y, h, top, bottom) {
  const g = c.createLinearGradient(0, y, 0, y + h);
  g.addColorStop(0, top);
  g.addColorStop(1, bottom);
  return g;
}

function slab(c, x, y, w, h, r, fill) {
  c.beginPath();
  if (c.roundRect) c.roundRect(x, y, w, h, r);
  else c.rect(x, y, w, h);
  c.fillStyle = fill;
  c.fill();
}

function oval(c, x, y, rx, ry, fill) {
  c.beginPath();
  c.ellipse(x, y, rx, ry, 0, 0, 2 * Math.PI);
  c.fillStyle = fill;
  c.fill();
}

function line(c, x, y, u, v, color, width) {
  c.strokeStyle = color;
  c.lineWidth = width;
  c.beginPath();
  c.moveTo(x, y);
  c.lineTo(u, v);
  c.stroke();
}

function shape(c, vertices, fill) {
  c.beginPath();
  for (const [x,y] of vertices) c.lineTo(x, y);
  c.closePath();
  c.fillStyle = fill;
  c.fill();
}

function label(c, mark, x, y, size, color) {
  c.fillStyle = color;
  c.font = "900 " + size + "px system-ui, sans-serif";
  c.textAlign = "center";
  c.textBaseline = "middle";
  c.fillText(mark, x, y);
}

function focus(c, x, y, w, h) {
  for (const a of [-1,1]) for (const b of [-1,1]) {
    const u = x + a*w/2, v = y + b*h/2;
    for (const [width,color] of [[8,ink], [4,gold]]) {
      line(c,u-a*11,v,u,v,color,width);
      line(c,u,v-b*11,u,v,color,width);
    }
  }
}

function hills(c, y, color) {
  shape(c, [[0,288],[0,y],[37,y-29],[84,y+13],[162,y-10],[284,y+15],
    [372,y+4],[413,y-33],[480,y-9],[480,288]],color);
}

function mill(c, x, y, tilt) {
  shape(c, [[x-10,y],[x+10,y],[x+21,y+77],[x-21,y+77]],"#f5d996");
  shape(c, [[x,y],[x+10,y],[x+21,y+77],[x+5,y+77]],"#b96856");
  shape(c, [[x-20,y],[x,y-23],[x+20,y]],"#813d4b");
  slab(c,x-4,y+39,8,12,3,"#493149");
  for (let i=0; i<4; i++) {
    c.save();
    c.translate(x,y);
    c.rotate(tilt + i*Math.PI/2);
    line(c,0,0,0,-49,"#573746",3);
    slab(c,1,-49,10,33,1,"#ffebbb");
    for (let r=17;r<49;r+=8) line(c,1,-r,11,-r,"#9d6855",1);
    c.restore();
  }
  oval(c,x,y,6,6,"#573746");
}

function morris(c, lines) {
  // The guest now includes spoken/typed row labels ("a  ", "b  ", "c  ").
  // Preserve the older unlabelled format, and fall back to the text board
  // rather than paint incorrect stones if the grid contract changes.
  const rows = [0,1,2].map(row => {
    const text = lines[2+2*row] ?? "";
    const prefix = "abc"[row]+"  ";
    return (text.startsWith(prefix) ? text.slice(prefix.length) : text).split("--");
  });
  if (rows.some(row => row.length !== 3 || row.some(cell => !/^(?:\[[.ABab]\]| [.ABab] )$/.test(cell))) ||
      rows.flat().filter(cell=>cell.startsWith("[")).length !== 1) return false;
  slab(c,0,0,480,288,0,fade(c,0,237,"#824773","#ffae6c"));
  oval(c,428,66,26,26,"#ffe699");
  hills(c,181,"#764860");
  mill(c,45,138,0.46);
  mill(c,433,161,-0.44);
  hills(c,219,"#264652");
  hills(c,249,"#153842");
  for (let i=0; i<84; i++) {
    const x = i*47%480, y = 241+i*17%48;
    line(c,x,y,x+3,y-5,i%4===0 ? "#ffb458" : "#437164",2);
  }
  slab(c,93,14,294,270,20,"#341f30");
  slab(c,93,6,294,269,20,fade(c,6,269,"#ffdc96","#a3593e"));
  slab(c,99,12,282,257,16,"#7d3f38");
  slab(c,102,15,276,251,13,fade(c,15,250,"#d69059","#bb6646"));
  for (let y=25;y<262;y+=7) {
    line(c,111+y%11,y,358+y%12,y+1,"#7d3f382e",1);
  }
  for (const [color,width,offset] of [["#ffcb86",9,2],["#682f31",8,0],["#381f2a",3,0]]) {
    for (let i=0; i<3; i++) {
      const x=137+i*103, y=51+i*89+offset;
      line(c,137,y,343,y,color,width);
      line(c,x,51+offset,x,229+offset,color,width);
    }
    line(c,137,51+offset,343,229+offset,color,width);
    line(c,343,51+offset,137,229+offset,color,width);
  }
  for (let i=0; i<9; i++) {
    const col=i%3, row=Math.floor(i/3), x=137+103*col, y=51+89*row;
    const cell=rows[row][col];
    const mark=cell[1], side=mark.toUpperCase();
    figure(c,"stone",side,x,y-4,51,46,cell[0]==="[");
    oval(c,x,y+2,20,20,"#f4ba78");
    oval(c,x,y,20,20,"#623332");
    oval(c,x,y,15,15,"#42252d");
    if (silk[side]) {
      const top=side===mark ? y-4 : y-10;
      oval(c,x,y+6,26,21,"#28182288");
      oval(c,x,top+5,25,23,shade[side]);
      oval(c,x,top,25,23,fade(c,top-23,46,"#fff1bc",silk[side]));
      oval(c,x,top,21,19,silk[side]);
      label(c,side,x,top,22,ink);
      if (side!==mark) {
        c.strokeStyle=gold;
        c.lineWidth=3;
        c.stroke();
      }
    }
    if (cell[0]==="[") focus(c,x,y,62,62);
  }
  return [2,6];
}

function pebbles(c,lines) {
  slab(c,0,0,480,288,0,fade(c,0,288,"#35b8be","#103654"));
  for (let i=0;i<175;i++) {
    const x=i*31%489, y=i*47%288;
    line(c,x,y,x+8+i%13,y,"#a6fff636",2);
  }
  slab(c,11,26,458,248,52,"#4e3441");
  slab(c,11,18,458,248,52,fade(c,18,250,"#ffdda2","#c07a51"));
  slab(c,17,24,446,236,47,"#a85d48");
  slab(c,20,27,440,230,43,fade(c,27,230,"#f9ca87","#dc915c"));
  const cups=(x,y,rx,ry,value,selected,side)=>{
    figure(c,"cup",value,x,y,2*rx,2*ry,selected);
    oval(c,x,y+3,rx+2,ry+2,"#ffe0a3");
    oval(c,x,y,rx+2,ry+2,"#87453d");
    oval(c,x,y,rx,ry,fade(c,y-ry,2*ry,"#162841","#276579"));
    for (let i=0; i<value; i++) {
      const angle=i*2*Math.PI/value-Math.PI/2;
      const u=x+Math.cos(angle)*(rx-10), v=y+Math.sin(angle)*(ry-11);
      oval(c,u,v+2,7,6,"#0f233d");
      oval(c,u,v,7,6,[silk[side],"#f6c864","#c2e8ff"][i%3]);
      oval(c,u-2,v-2,2,1.5,"#ffffff");
    }
    label(c,String(value),x,y,25,value ? "#fff5ce" : "#7cacb4");
    if (selected) focus(c,x,y,2*rx+9,2*ry+10);
  };
  const numbers=lines[1].match(/\d+/g).map(Number);
  for (const [side,x,score] of [["B",52,numbers[1]],["A",428,numbers[0]]]) {
    cups(x,143,27,76,score,false,side);
    slab(c,x-17,34,34,27,10,ink);
    label(c,side,x,46,18,silk[side]);
  }
  for (let row=0; row<2; row++) {
    const y=row ? 200 : 84, side=row ? "A" : "B";
    for (let col=0;col<3;col++) {
      const cell=lines[2+row].slice(4+col*4,8+col*4);
      cups(135+105*col,y,42,39,Number(cell.slice(1,3)),cell[0]==="[",side);
    }
    const v=row ? 151 : 133, start=row ? 107 : 373, end=480-start;
    line(c,start,v,end,v,"#7a4336",5);
    line(c,start,v,end,v,silk[side],2);
    shape(c,[[end,v],[end+(row?-12:12),v-7],[end+(row?-12:12),v+7]],ink);
  }
  return [2,3];
}

function lantern(c,x,y,owner,scale=1) {
  figure(c,"lamp",owner,x,y,42*scale);
  c.save(); c.translate(x,y); c.scale(scale,scale);
  x=0; y=0;
  const lit=Boolean(silk[owner]);
  const paint=lit ? silk[owner] : "#545379";
  const trim=lit ? shade[owner] : "#343553";
  if (lit) {
    const glow=c.createRadialGradient(x,y,14,x,y,53);
    glow.addColorStop(0,paint+"5e");
    glow.addColorStop(1,paint+"00");
    oval(c,x,y,53,53,glow);
  }
  line(c,x,y-47,x,y-22,trim,2);
  line(c,x,y+25,x,y+36,paint,3);
  slab(c,x-12,y-28,24,56,5,lit ? gold : trim);
  oval(c,x,y,25,24,trim);
  oval(c,x,y,23,23,paint);
  oval(c,x,y,15,23,lit ? "#fff2ba" : "#7b7799");
  label(c,lit ? owner : "·",x,y,21,ink);
  c.restore();
}

function festival(c,lines) {
  // The guest renders alternating post/edge rows followed by a sidebar.
  // Derive geometry from the declared preset and validate before painting.
  const header=/^LANTERN BOXES(?: \[([345])x\1\b[^\]]*\]|\s+(?!\[))/.exec(lines[0]??"");
  if (!header) return false;
  const dim=Number(header[1]??3)-1, width=3+6*dim;
  const edge=/^(?:\[[.AB]\]| \. |\(\?\)|-[AB]-|\|[AB]\|)$/;
  function parseAt(start) {
    const rows=[];
    for(let r=0;r<=2*dim;r++) {
      const raw=lines[start+r]??"", text=raw.slice(0,width), horizontal=r%2===0;
      if(text.length!==width || (raw.length>width && !raw.slice(width).startsWith(" | "))) return;
      const cells=[], boxes=[];
      for(let k=0;k<dim+(horizontal?0:1);k++) {
        const i=6*k+(horizontal?3:0), cell=text.slice(i,i+3);
        if(!edge.test(cell) || (horizontal?cell[0]==="|":cell[0]==="-")) return;
        cells.push(cell);
      }
      for(let k=0;k<dim+(horizontal?1:0);k++) {
        if(horizontal) { if(text.slice(k*6,k*6+3)!==" + ") return; }
        else { const box=text.slice(k*6+3,k*6+6); if(!/^ [.AB!] $/.test(box)) return; boxes.push(box[1]); }
      }
      rows.push({cells,boxes});
    }
    if(rows.flatMap(r=>r.cells).filter(c=>c[0]==="[").length===1) return rows;
  }
  const candidates=lines.map((_,i)=>({i,rows:parseAt(i)})).filter(x=>x.rows);
  if(candidates.length!==1) return false;
  const {i:start,rows}=candidates[0], sx=260/dim, sy=220/dim, scale=2/dim;
  slab(c,0,0,480,288,0,fade(c,0,288,"#171e49","#773864"));
  for (let i=0;i<64;i++) oval(c,i*73%480,i*37%190,i%3===0?1.5:1,1,"#ffedc7");
  oval(c,50,53,21,21,"#fff0c5");
  hills(c,225,"#261d41");
  for (const x of [37,445]) {
    slab(c,x-21,175,42,117,0,ink);
    for (let i=0;i<3;i++) {
      const y=181+i*41, w=33+i*7;
      shape(c,[[x,y-23],[x+w,y],[x-w,y]],ink);
      for (const dx of [-10,0,10]) slab(c,x+dx-2,y+6,4,9,1,"#ec8758");
    }
  }
  slab(c,87,11,306,266,28,"#121631dc");
  for (let r=0;r<dim;r++) for (let k=0;k<dim;k++) {
    lantern(c,110+(k+.5)*sx,34+(r+.5)*sy,rows[2*r+1].boxes[k],scale);
  }
  for (let row=0;row<rows.length;row++) {
    const horizontal=row%2===0;
    for (let k=0;k<rows[row].cells.length;k++) {
      const x=110+k*sx, y=34+Math.floor(row/2)*sy;
      const dx=horizontal?sx:0, dy=horizontal?0:sy;
      const cell=rows[row].cells[k];
      const selected=cell[0]==="[", light=silk[cell[1]];
      figure(c,"edge",cell[1],x+dx/2,y+dy/2,dx||20,dy||20,selected);
      const paint=light || (selected ? gold : "#716895");
      line(c,x,y,x+dx,y+dy,ink,10);
      line(c,x,y,x+dx,y+dy,paint,light||selected?5:2);
      for (let n=1;n<=7;n++) {
        const u=x+dx*n/8, v=y+dy*n/8;
        if (light || selected) oval(c,u,v,6,6,paint+"55");
        oval(c,u,v,light||selected?3.5:2,light||selected?3.5:2,light?"#fff9d0":paint);
      }
      if (light) {
        oval(c,x+dx/2,y+dy/2,11,11,paint);
        label(c,cell[1],x+dx/2,y+dy/2,14,ink);
      }
      if (selected) focus(c,x+dx/2,y+dy/2,horizontal?sx-22:28,horizontal?28:sy-22);
    }
  }
  for (let i=0;i<(dim+1)**2;i++) {
    const x=110+i%(dim+1)*sx,y=34+Math.floor(i/(dim+1))*sy;
    oval(c,x,y+3,13,13,"#080f26");
    oval(c,x,y,12,12,"#ab644e");
    oval(c,x,y,9,9,"#ffc77b");
    oval(c,x-1,y-2,5,5,"#fff2cc");
  }
  return [start,start+rows.length-1];
}

function pawn(c,x,y,side) {
  const paint=silk[side], dark=shade[side];
  oval(c,x,y+19,22,6,"#14192b88");
  slab(c,x-19,y+9,38,12,5,dark);
  shape(c,[[x-7,y-7],[x+7,y-7],[x+10,y+4],[x+17,y+14],[x-17,y+14],[x-10,y+4]],paint);
  slab(c,x-18,y+12,36,5,2,paint);
  slab(c,x-12,y-5,24,6,3,dark);
  oval(c,x,y-10,14,14,dark);
  oval(c,x,y-12,13,13,paint);
  oval(c,x-5,y-19,3,2,"#fffbdf");
  label(c,side,x,y-10,15,ink);
}

function crossing(c,lines) {
  slab(c,0,0,480,288,0,fade(c,0,288,"#304269","#b67d92"));
  hills(c,197,"#423757");
  hills(c,242,"#272841");
  for (const [side,x,dir] of [["A",49,-1],["B",431,1]]) {
    slab(c,x-28,33,56,168,2,shade[side]);
    shape(c,[[x-28,198],[x+28,198],[x,226]],shade[side]);
    line(c,x-33,32,x+33,32,gold,5);
    line(c,x-21,36,x-21,198,silk[side],2);
    line(c,x+21,36,x+21,198,silk[side],2);
    shape(c,[[x-16,61],[x-7,68],[x,55],[x+7,68],[x+16,61],[x+12,81],[x-12,81]],gold);
    label(c,side,x,114,29,"#fff9e3");
    line(c,x,162-dir*16,x,162+dir*16,silk[side],5);
    for (const dx of [-10,10]) line(c,x+dx,162+dir*5,x,162+dir*16,silk[side],5);
  }
  slab(c,98,7,284,279,14,"#13182d");
  slab(c,98,3,284,277,14,fade(c,3,277,"#ffefb0","#b87843"));
  slab(c,103,8,274,267,10,ink);
  for (let i=0;i<16;i++) {
    const row=Math.floor(i/4), col=i%4;
    const cell=lines[row+2].slice(col*3,col*3+3);
    const x=141+66*col,y=45+64*row;
    figure(c,"stone",cell[1],x,y-2,46,45,cell[0]==="[");
    const pale=(row+col)%2===0;
    slab(c,x-32,y-31,64,62,3,pale?"#8a7883":"#303455");
    slab(c,x-32,y-31,64,58,3,pale?"#dbccba":"#5a6481");
    if (silk[cell[1]]) pawn(c,x,y,cell[1]);
    if (cell[0]==="[") focus(c,x,y-2,53,50);
  }
  return [2,5];
}

const bridgeColor = { r: "#ff5e6c", g: "#ffcf56", t: "#5be5c8" };
const bridgeShade = { r: "#8a2232", g: "#8d6812", t: "#146e66" };

function parseBridgeSlice(slice) {
  if (slice === "   ") return null;
  const m = /^(\[| )([rgt])(\]| )$/.exec(slice);
  if (!m) return undefined;
  if ((m[1] === "[") !== (m[3] === "]")) return undefined;
  return { ch: m[2], selected: m[1] === "[" };
}

function twelveBridges(c, lines) {
  if (!Array.isArray(lines) || lines.length < 6) return null;
  const islands = [];
  const bridges = [];
  for (let r = 0; r < 3; r++) {
    const row = String(lines[1 + r * 2] ?? "");
    if (row.length < 14) return null;
    for (let col = 0; col < 3; col++) {
      const g = row[1 + col * 6];
      if (!"ABo".includes(g)) return null;
      islands.push(g);
    }
    for (let k = 0; k < 2; k++) {
      const e = r * 2 + k;
      const parsed = parseBridgeSlice(row.slice(3 + k * 6, 6 + k * 6));
      if (parsed === undefined) return null;
      bridges.push({ e, r, k, horizontal: true, state: parsed });
    }
  }
  for (let r = 0; r < 2; r++) {
    const row = String(lines[2 + r * 2] ?? "");
    if (row.length < 15) return null;
    for (let k = 0; k < 3; k++) {
      const e = 6 + r * 3 + k;
      const parsed = parseBridgeSlice(row.slice(k * 6, k * 6 + 3));
      if (parsed === undefined) return null;
      bridges.push({ e, r, k, horizontal: false, state: parsed });
    }
  }

  // Deep ocean backdrop & archipelago frame
  slab(c, 0, 0, 480, 288, 0, fade(c, 0, 288, "#102849", "#174b68"));
  for (let i = 0; i < 6; i++) {
    const wy = 32 + i * 44;
    line(c, 22 + (i % 2) * 18, wy, 440 - (i % 2) * 12, wy, "#2c7da033", 2);
  }
  slab(c, 64, 10, 352, 268, 22, "#0a1b33cc");
  slab(c, 68, 14, 344, 260, 18, "#0f2c4dcc");

  const islandX = col => 120 + col * 120;
  const islandY = row => 48 + row * 96;

  // Bridges beneath islands
  for (const b of bridges) {
    const x1 = islandX(b.horizontal ? b.k : b.k);
    const y1 = islandY(b.horizontal ? b.r : b.r);
    const x2 = islandX(b.horizontal ? b.k + 1 : b.k);
    const y2 = islandY(b.horizontal ? b.r : b.r + 1);
    const bx = (x1 + x2) / 2;
    const by = (y1 + y2) / 2;
    if (!b.state) {
      // Faint dashed ghost for burnt bridge
      if (c.setLineDash) c.setLineDash([5, 6]);
      line(c, x1, y1, x2, y2, "#6fa8c738", 2);
      if (c.setLineDash) c.setLineDash([]);
      continue;
    }
    const { ch, selected } = b.state;
    const color = bridgeColor[ch];
    const dark = bridgeShade[ch];
    const hw = b.horizontal ? 84 : 28;
    const hh = b.horizontal ? 28 : 64;
    figure(c, "bridge", `${b.e}:${ch}`, bx, by, hw, hh, selected);
    line(c, x1, y1, x2, y2, ink, selected ? 20 : 16);
    line(c, x1, y1, x2, y2, dark, selected ? 14 : 11);
    line(c, x1, y1, x2, y2, color, selected ? 8 : 6);
    // Plank ticks
    for (let t = -1; t <= 1; t++) {
      if (b.horizontal) line(c, bx + t * 18, by - 7, bx + t * 18, by + 7, ink, 2);
      else line(c, bx - 7, by + t * 16, bx + 7, by + t * 16, ink, 2);
    }
    // Colour medallion
    oval(c, bx, by + 2, 13, 13, ink);
    oval(c, bx, by, 11, 11, color);
    label(c, ch.toUpperCase(), bx, by + 0.5, 13, ink);
    if (selected) {
      focus(c, bx, by, b.horizontal ? 72 : 34, b.horizontal ? 34 : 56);
    }
  }

  // Islands & A/B pawns on top
  for (let i = 0; i < 9; i++) {
    const r = Math.floor(i / 3), col = i % 3;
    const x = islandX(col), y = islandY(r);
    const glyph = islands[i];
    figure(c, "island", glyph, x, y, 42, 42, false);
    oval(c, x, y + 5, 25, 20, "#081427cc");
    oval(c, x, y + 2, 23, 18, "#c29e68");
    oval(c, x, y - 1, 21, 16, "#efd8a4");
    oval(c, x, y - 3, 15, 11, "#5ba262");
    if (glyph === "A" || glyph === "B") {
      pawn(c, x, y - 10, glyph);
    } else {
      oval(c, x - 3, y - 5, 5, 3, "#86c879");
    }
  }
  return [1, 5];
}

export function draw(ctx,id,lines) {
  ctx.lineCap="round";
  switch (id) {
    case "morris-mill": return morris(ctx,lines);
    case "pebble-sow": return pebbles(ctx,lines);
    case "lantern-boxes": return festival(ctx,lines);
    case "crown-crossing": return crossing(ctx,lines);
    case "twelve-bridges": return twelveBridges(ctx,lines);
  }
}
