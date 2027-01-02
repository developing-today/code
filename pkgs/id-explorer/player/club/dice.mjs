import { figure } from "./motion.mjs";

// Render only the Roc view. No local dice rolls or retained input state.
function gradient(c, y, h, a, b) {
  const g = c.createLinearGradient(0, y, 0, y + h);
  g.addColorStop(0, a);
  g.addColorStop(1, b);
  return g;
}

function box(c, x, y, w, h, radius, fill) {
  const r = Math.min(radius, w / 2, h / 2);
  c.beginPath();
  c.moveTo(x + r, y);
  c.arcTo(x + w, y, x + w, y + h, r);
  c.arcTo(x + w, y + h, x, y + h, r);
  c.arcTo(x, y + h, x, y, r);
  c.arcTo(x, y, x + w, y, r);
  c.fillStyle = fill;
  c.fill();
}

function dot(c, x, y, r, fill) {
  c.beginPath();
  c.arc(x, y, r, 0, Math.PI * 2);
  c.fillStyle = fill;
  c.fill();
}

function shape(c, fill, ...points) {
  c.beginPath();
  c.moveTo(points[0], points[1]);
  for (let i = 2; i < points.length; i += 2) c.lineTo(points[i], points[i + 1]);
  c.closePath();
  c.fillStyle = fill;
  c.fill();
}

function label(c, value, x, y, size, color = "#fff7d7") {
  c.fillStyle = color;
  c.textAlign = "center";
  c.textBaseline = "middle";
  c.font = "bold " + size + "px ui-monospace, monospace";
  c.fillText(String(value), x, y + 1);
}

// Recessed pips in an ivory or mint die. Zero denotes the opening
// throw in Pig Picnic, before any face has been drawn.
function die(c, x, y, side, face, mint = false) {
  figure(c,"die",face,x,y,side);
  const s = side / 2;
  box(c, x - s, y - s + 8, side, side, side * .19, "#13233377");
  box(c, x - s, y - s + 5, side, side, side * .19, mint ? "#178573" : "#bea47d");
  box(c, x - s, y - s, side, side, side * .19, gradient(c, y - s, side,
    mint ? "#d8ffdd" : "#fffef3", mint ? "#55e2be" : "#ffe8bb"));
  box(c, x - s * .72, y - s + 2, side * .72, 2, 1, "#ffffff99");
  if (!face) {
    label(c, "?", x, y, side * .6, "#b57553");
    return;
  }
  const pip = (i, j) => {
    const px = x + i * s * .53, py = y + j * s * .53;
    dot(c, px, py + 1, side * .089, "#fffdf3");
    dot(c, px, py, side * .089, face === 1 ? "#d83f49" : "#182640");
    dot(c, px + 1, py - 1, side * .04, "#ffffff21");
  };
  if (face % 2) pip(0, 0);
  if (face >= 2) { pip(1, -1); pip(-1, 1); }
  if (face >= 4) { pip(1, 1); pip(-1, -1); }
  if (face === 6) { pip(1, 0); pip(-1, 0); }
}

function shutters(c, lines) {
  // Current guest rows are framed and each tile occupies five columns,
  // including the two-digit tiles in the 12-tile mode.
  const rows=lines.map(l=>l.startsWith("| ")&&l.endsWith(" |")?l.slice(2,-2):"");
  const mode=/^SHUTTER NINE \[(9-tile|12-tile|double-round R[12]\/2)\]/.exec(rows[1]??"");
  const dice=/^Dice \[([1-6])\] \[([1-6]|-)\]  Tgt (\d+) \| /.exec(rows[3]??"");
  if(!mode||!dice||Number(dice[1])+(dice[2]==="-"?0:Number(dice[2]))!==Number(dice[3])||
     !rows[8]?.startsWith("Shutters: ")||!rows[9]?.startsWith("Selected: ")) return false;
  const count=mode[1]==="12-tile"?12:9, pitch=count===12?36:48, scale=pitch/48;
  const cells=Array.from({length:count},(_,i)=>{
    const tile=rows[8].slice(10+5*i,15+5*i), mark=rows[9].slice(10+5*i,15+5*i);
    const focus=tile.includes("["), shut=tile.includes("#"), label=shut?"#":String(i+1);
    const expected=label.length===2?(focus?"["+label+"] ":" "+label+"  "):(focus?" ["+label+"] ":"  "+label+"  ");
    if(tile!==expected || (shut?mark!=="     ":mark!=="  +  "&&mark!=="  .  ")) return null;
    return {focus,shut,picked:mark==="  +  "};
  });
  if(cells.some(c=>!c)||cells.filter(c=>c.focus).length!==1||
     rows[8].slice(10+5*count).trim()||rows[9].slice(10+5*count).trim()) return false;
  const gold = "#ffda67";
  box(c, 2, 2, 476, 284, 18, gradient(c, 0, 288, "#e59c59", "#763721"));
  box(c, 8, 8, 464, 272, 13, "#452618");
  box(c, 15, 15, 450, 258, 9, gradient(c, 15, 258, "#164747", "#147161"));
  for (const x of [12, 468]) {
    for (const y of [12, 276]) {
      dot(c, x, y, 5, "#5d351e");
      dot(c, x, y, 3, gold);
      box(c, x - 2, y - 1, 4, 2, 1, "#7a451d");
    }
  }
  box(c, 18, 39, 444, 9, 4, "#875333");
  box(c, 18, 39, 444, 3, 1, gold);
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const {focus,picked,shut}=cells[i];
    const center=240+(i-(count-1)/2)*pitch;
    figure(c,"shutter",shut?"closed":picked?"picked":"open",center,75,39*scale,86,focus);
    c.save(); c.translate(center,0); c.scale(scale,1);
    const x=0;
    const h = shut ? 55 : 90;
    if (picked) sum += i + 1;
    if (focus) {
      box(c, x - 23, 25, 46, h + 17, 9, gold);
      shape(c, gold, x - 8, h + 55, x, h + 44, x + 8, h + 55);
    }
    box(c, x - 20, 38, 40, h, 6, "#39251f");
    const finish = shut ? "#354152" : picked ? "#5ae6b9" : "#ffc473";
    box(c, x - 20, 30, 40, h, 6, gradient(c, 30, h, finish, shut ? "#222b36" : picked ? "#1db594" : "#db8646"));
    box(c, x - 17, 34, 34, 2, 1, "#ffffff59");
    box(c, x - 14, 41, 28, 8, 3, "#754b32");
    box(c, x - 13, 41, 26, 4, 2, "#ffdb83");
    label(c, i + 1, x, shut ? 66 : 78, shut ? 20 : 30, shut ? "#a9b8bc" : "#442719");
    if (shut) box(c, x - 14, 65, 28, 3, 1, "#d2e0dc");
    else if (picked) label(c, "+", x, 104, 22, "#103f36");
    else box(c, x - 10, 105, 20, 2, 1, "#ac6636");
    c.restore();
  }
  box(c, 29, 153, 422, 2, 1, "#ffffff30");
  for (const [x, title, value] of [[86, "TARGET", dice[3]], [394, "PICKED", sum]]) {
    label(c, title, x, 190, 17);
    label(c, value, x, 228, 36, gold);
  }
  const single = dice[2] === "-";
  die(c, single ? 240 : 198, 211, 66, +dice[1]);
  if (!single) die(c, 282, 211, 66, +dice[2]);
  return [8,9];
}

function pig(c, x, y, color, active) {
  dot(c, x, y, 65, "#4b2335");
  dot(c, x, y, 62, active ? "#ffe76d" : "#ffdfc9");
  dot(c, x, y, 56, color);
  for (const sign of [-1, 1]) {
    const ear = x + sign * 33;
    shape(c, "#ffaca0", ear - 17, y - 18, ear + sign * 10, y - 50, ear + 16, y - 20);
    dot(c, ear, y - 27, 10, "#e47778");
  }
  dot(c, x, y + 4, 43, "#ffad9e");
  dot(c, x, y - 7, 35, "#ffc6af");
  for (const dir of [-1, 1]) {
    dot(c, x + dir * 17, y - 8, 5, "#43243b");
    dot(c, x + dir * 17 + 1, y - 10, 1.8, "#fffce6");
    dot(c, x + dir * 29, y + 7, 6, "#fa8e87");
  }
  box(c, x - 22, y + 4, 44, 26, 13, "#d85870");
  box(c, x - 22, y + 1, 44, 25, 12, "#ff8493");
  for (const dir of [-1, 1]) dot(c, x + dir * 9, y + 13, 4, "#91344b");
  shape(c, color, x - 24, y + 50, x - 14, y + 33, x + 22, y + 53, x + 17, y + 32);
  dot(c, x, y + 43, 6, "#fff1a1");
}

function picnic(c, lines) {
  // The current guest includes round, score and hazard detail. Render only
  // the active board, preserve the other text, and never invent a die.
  if(!/^PIG PICNIC  \(R\d+\/\d+  Target \d+\)  vs /.test(lines[0]??"")) return false;
  const scores=/^SCORE P1 (\d+) - (\d+) P2  \(target \d+, basket (\d+) at risk\)$/.exec(lines[2]??"");
  const rounds=/^Rounds: P1 \d+ - \d+ P2   Rolls: (\d+)\/(\d+) \(Total \d+\)(?:  \(exhibition\))?$/.exec(lines[3]??"");
  const p1=/^P1: (\d+) pts  Acorns \d+  Best \d+  Match \d+$/.exec(lines[4]??"");
  const p2=/^P2: (\d+) pts  Acorns \d+  Best \d+  Match \d+$/.exec(lines[5]??"");
  const turn=/^> P([12])  \|  Basket: (\d+) \(Streak \d+: [^)]+\)(?:  \|  SHIELD: ON)?$/.exec(lines[7]??"");
  const face=/^  Die: ([0-6]) \(prev [0-6]\)  \|  Hazard: \d+% \([^)]+\)$/.exec(lines[8]??"");
  if(!scores||!rounds||!p1||!p2||!turn||!face||scores[1]!==p1[1]||scores[2]!==p2[1]||
     scores[3]!==turn[2]||Number(rounds[2])<1||Number(rounds[1])>Number(rounds[2])) return false;
  const roll=[null,face[1],rounds[1],rounds[2]];
  box(c, 0, 0, 480, 288, 14, "#f6dbb2");
  for (let i = 0; i < 480; i += 38) {
    box(c, i, 0, 19, 288, 0, "#d63d4b66");
    if (i < 288) box(c, 0, i, 480, 19, 0, "#d63d4b66");
  }
  box(c, 11, 10, 458, 268, 18, "#fff2dc77");
  box(c, 147, 12, 186, 33, 16, "#51293c");
  label(c, "ROLL " + roll[2] + " / " + roll[3], 240, 28, 19);
  for (const k of [1, 2]) {
    const x = k === 1 ? 89 : 391;
    const shade = k === 1 ? "#167572" : "#824582";
    const active = k === +turn[1];
    figure(c,"score",scores[k],x,222,112,54,active);
    pig(c, x, 117, shade, active);
    box(c, x - 62, 190, 124, 63, 17, "#492638");
    box(c, x - 58, 194, 116, 55, 13, shade);
    label(c, "P" + k, x - 32, 222, 21, active ? "#ffeb73" : "#fff3df");
    label(c, scores[k], x + 19, 222, 34);
    if (active) shape(c, "#50263c", x - 12, 28, x + 12, 28, x, 43);
  }
  die(c, 240, 103, 76, +roll[1]);
  figure(c,"score",turn[2],240,231,75,43);
  box(c, 169, 165, 142, 96, 22, "#673526");
  box(c, 173, 169, 134, 88, 19, "#8e472b");
  for (let x = 186; x < 300; x += 18) box(c, x, 175, 8, 76, 4, "#ab6239");
  box(c, 165, 171, 150, 34, 12, "#552d31");
  label(c, "P" + turn[1] + " BASKET", 240, 188, 18);
  label(c, turn[2], 240, 231, 34, "#ffe778");
  return [7,8];
}

function mountains(c, lines) {
  if(!/^SUMMIT DICE Lv\d+ +Score \d+ +Pitch \d+\/\d+/.test(lines[0]??"")) return false;
  const climbs=lines[5]??"", camps=lines[6]??"";
  const dice=/^Dice ([1-6]) \/ ([1-6]) +Ropes \d+\/\d+/.exec(lines[7]??"");
  if(!dice||!climbs.startsWith("Climb ")||!camps.startsWith("Lock  ")) return false;
  const trails=Array.from({length:6},(_,i)=>{
    const bar=climbs.slice(6+i*6,12+i*6), lock=camps.slice(6+i*6,12+i*6);
    if(!/^ [=#.]{3}[\^ ] $/.test(bar)||!/^  [0-3]   $/.test(lock)) return null;
    const marks=bar.slice(1,4), height=[...marks].filter(m=>m!==".").length, locked=Number(lock[2]);
    if(locked>height||marks!=="=".repeat(locked)+"#".repeat(height-locked)+".".repeat(3-height)||
       (bar[4]==="^")!==(height===3)) return null;
    return {height,locked};
  });
  if(trails.some(t=>!t)||climbs.slice(42).trim()||camps.slice(42).trim()) return false;
  const faces=[Number(dice[1]),Number(dice[2])], steps=trails.map(t=>t.height);
  box(c, 0, 0, 480, 288, 12, gradient(c, 0, 235, "#24345c", "#bf7aa1"));
  for (let i = 0; i < 36; i++) dot(c, 5 + i * 53 % 470, 8 + i * 31 % 98, 1 + i % 2 * .4, "#ffebbbce");
  dot(c, 425, 52, 30, "#ffbf7b4d");
  dot(c, 425, 52, 22, "#ffe394");
  for (let i = 0; i < 7; i++) {
    const x = i * 84, y = 76 + i * 31 % 57;
    shape(c, "#525886", x - 84, 228, x, y, x + 110, 228);
    shape(c, "#eda4a4", x - 16, y + 29, x, y, x + 23, y + 33, x - 2, y + 21);
  }
  box(c, 99, 6, 282, 72, 26, "#141e3ddd");
  label(c, "A", 132, 41, 23);
  label(c, "D", 348, 41, 23);
  die(c, 182, 39, 49, faces[0]);
  die(c, 298, 39, 49, faces[1]);
  label(c, faces[0] === faces[1] ? "x2" : "/", 240, 40, 22, "#ffe27b");
  for (let i = 0; i < 6; i++) {
    const x = 48 + i * 77, y = 113 + [9, 0, 13, 5, 0, 18][i];
    shape(c, "#274666", x - 72, 246, x, y, x + 80, 246);
    shape(c, "#162f51", x, y, x + 80, 246, x + 10, 246);
    shape(c, "#fff1dd", x - 18, y + 34, x, y, x + 22, y + 36, x + 3, y + 26, x - 5, y + 34, x - 9, y + 26);
    box(c, x - 2, y - 29, 3, 29, 1, "#faf0d9");
    shape(c, steps[i] === 3 ? "#ffdc66" : "#cd7293", x + 1, y - 30, x + 23, y - 24, x + 1, y - 16);
  }
  box(c, 0, 229, 480, 59, 0, "#142640");
  for (let i = 0; i < 6; i++) {
    const x = 48 + i * 77, match = faces.includes(i + 1);
    figure(c,"trail",steps[i],x,217,24);
    const color = steps[i] === 3 ? "#ffdb5f" : match ? "#70eed7" : "#e5ecff";
    box(c, x - 2, 151, 4, 69, 2, "#8191ab");
    for (let step = 0; step < 3; step++) {
      const y = 217 - step * 32;
      dot(c, x, y, 13, "#0e182b");
      dot(c, x, y, 10, step < trails[i].locked ? "#ffe28d" : step < steps[i] ? color : "#596a88");
      if (step >= steps[i]) dot(c, x, y, 6, "#182642");
    }
    box(c, x - 24, 240, 48, 37, 11, color);
    label(c, i + 1, x, 258, 23, "#132541");
    if(trails[i].locked) label(c, "L"+trails[i].locked, x, 234, 10, "#ffe28d");
  }
  return [5,6];
}

function harbor(c, lines) {
  // Fleet Five's current board is a boxed dashboard. Only paint a complete
  // exact row set, never infer faces or a cursor from scores/help prose.
  const boxed=lines.map(l=>l.startsWith("| ")&&l.endsWith(" |")?l.slice(2,-2):"");
  if(!boxed.some(l=>/^FLEET FIVE \[/.test(l))) return false;
  const candidates=boxed.flatMap((l,i)=>{
    const cells=Array.from({length:5},(_,k)=>l.slice(k*7,k*7+5));
    if(!cells.every(cell=>/^(?:\[\|[1-6]\|\]| \|[1-6]\| )$/.test(cell)) ||
       cells.filter(cell=>cell[0]==="[").length!==1 ||
       ![0,1,2,3].every(k=>l.slice(k*7+5,k*7+7)==="  ")) return [];
    const flags=Array.from({length:5},(_,k)=>(boxed[i+2]??"").slice(k*7,k*7+5));
    const roleRows=[boxed[i-1]??"",l,boxed[i+1]??""];
    const roles=roleRows.map((row,k)=>{
      const found=/^ \| \[([+-])\] (Ship  6|Capt  5|Crew  4)  \| /.exec(row.slice(36));
      return found?.[2]===["Ship  6","Capt  5","Crew  4"][k]?found[1]:undefined;
    });
    if(!flags.every(f=>f==="HOLD "||f==="  .  ")||roles.some(r=>!r)) return [];
    return [{i,cells,flags,roles}];
  });
  if(candidates.length!==1) return false;
  const {i:row,cells,flags,roles}=candidates[0], dice=cells.map(cell=>Number(cell[2]));
  box(c, 0, 0, 480, 288, 12, gradient(c, 0, 128, "#32619a", "#ffab78"));
  dot(c, 111, 72, 38, "#ffbd7377");
  dot(c, 111, 72, 30, "#ffe28d");
  for (let i = 0; i < 3; i++) {
    const x = 30 + 28 * i, y = 25 + (i * 11) % 17;
    shape(c, "#203753", x - 9, y - 3, x, y, x + 10, y - 4, x, y + 3);
  }
  shape(c, "#34526b", 333, 117, 367, 84, 409, 87, 439, 72, 480, 78, 480, 146, 331, 146);
  shape(c, "#ffedc4", 397, 91, 405, 43, 419, 43, 428, 91);
  box(c, 402, 58, 20, 9, 1, "#bd3848");
  box(c, 401, 31, 22, 13, 1, "#ffe179");
  shape(c, "#a53548", 396, 31, 412, 21, 428, 31);
  box(c, 0, 99, 480, 189, 0, gradient(c, 99, 108, "#248398", "#122d48"));
  for (let i = 0; i < 54; i++) {
    box(c, 5 + i * 47 % 449, 101 + i * 13 % 41, 4 + i % 7 * 3, 2, 1, "#91efe879");
  }
  box(c, 230, 11, 5, 94, 2, "#452c33");
  shape(c, "#eb5e51", 235, 11, 269, 19, 235, 25);
  shape(c, "#fff1c5", 225, 23, 225, 91, 170, 91);
  shape(c, "#ffbd76", 240, 33, 300, 91, 240, 91);
  shape(c, "#572e34", 150, 95, 323, 95, 296, 122, 177, 122);
  shape(c, "#c15940", 150, 95, 323, 95, 309, 108, 163, 108);
  for (const x of [187, 214, 241, 268, 295]) dot(c, x, 103, 4, "#ffe998");
  for (let i = 0; i < 3; i++) {
    const x = 87 + i * 153;
    const ok = roles[i] === "+";
    box(c, x - 72, 132, 144, 33, 12, ok ? "#78eec0" : "#132038");
    label(c, roles[i] + [" SHIP 6", " CAPTAIN 5", " CREW 4"][i], x, 148, 17, ok ? "#123d43" : "#ffebbf");
  }
  for (let i = 0; i < 5; i++) {
    const x = 60 + i * 90;
    const focus = cells[i][0]==="[";
    const hold = flags[i]==="HOLD ";
    figure(c,"hold",hold,x,262,62,23,focus);
    if (focus) box(c, x - 40, 174, 80, 108, 15, "#ffdd60");
    box(c, x - 36, 178, 72, 100, 12, "#101d36");
    die(c, x, 213, 56, dice[i], hold);
    label(c, hold ? "HOLD" : "FREE", x, 262, 17, hold ? "#64efc8" : "#b1c2db");
  }
  return [row-1,row+3];
}

export function draw(ctx, id, lines) {
  if (id === "fleet-five") return harbor(ctx, lines);
  if (id === "shutter-nine") return shutters(ctx, lines);
  else if (id === "pig-picnic") return picnic(ctx, lines);
  else if (id === "summit-dice") return mountains(ctx, lines);
  return [1, 3];
}
