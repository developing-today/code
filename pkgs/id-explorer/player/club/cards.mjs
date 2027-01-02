import { figure } from "./motion.mjs";

// Card faces, selection and counts come only from the public Roc view.
// Face-down cards stay face down, including during hotseat handoff.
const chalk = "#fffae6", gold = "#ffda64", ink = "#192339";
const ruby = "#c72747", mint = "#66ffe0";
const tau = 2 * Math.PI;

function grad(c, top, bottom, y = 0, h = 288) {
  const g = c.createLinearGradient(0, y, 0, y + h);
  g.addColorStop(0, top);
  g.addColorStop(1, bottom);
  return g;
}

function box(c, x, y, w, h, r, paint) {
  c.fillStyle = paint;
  c.beginPath();
  c.roundRect(x, y, w, h, r);
  c.fill();
}

function dot(c, x, y, r, paint) {
  c.fillStyle = paint;
  c.beginPath();
  c.arc(x, y, r, 0, tau);
  c.fill();
}

function poly(c, points, paint) {
  c.fillStyle = paint;
  c.beginPath();
  for (const [x, y] of points) c.lineTo(x, y);
  c.closePath();
  c.fill();
}

function label(c, s, x, y, size = 14, color = chalk) {
  c.font = "bold " + size + "px system-ui, sans-serif";
  c.textBaseline = "middle";
  c.textAlign = "center";
  c.fillStyle = color;
  c.fillText(s, x, y);
}

function star(c, x, y, radius, paint, points = 4) {
  const path = [];
  for (let i = 0; i < points * 2; i++) {
    const r = radius * (i % 2 ? 0.38 : 1);
    path.push([x + Math.cos(i * Math.PI / points) * r,
      y + Math.sin(i * Math.PI / points) * r]);
  }
  poly(c, path, paint);
}

// Custom pips keep rank and suit distinct without depending on glyph fonts.
function pip(c, s, x, y, r, color) {
  c.save();
  c.translate(x, y);
  c.scale(r, r);
  color ||= s === "H" || s === "D" ? ruby : ink;
  if (s === "D") {
    poly(c, [[0,-1],[0.77,0],[0,1],[-0.77,0]], color);
  } else if (s === "C") {
    dot(c, 0, -0.46, 0.51, color);
    dot(c, -0.47, 0.16, 0.47, color);
    dot(c, 0.47, 0.16, 0.47, color);
    poly(c, [[0,-0.24],[-0.34,0.95],[0.34,0.95]], color);
  } else {
    if (s === "S") {
      poly(c, [[0,-0.35],[-0.34,0.95],[0.34,0.95]], color);
      c.scale(1, -0.92);
      c.translate(0, 0.17);
    }
    c.fillStyle = color;
    c.beginPath();
    c.moveTo(0, 0.94);
    c.bezierCurveTo(-2,-0.6,-0.44,-1.36,0,-0.47);
    c.bezierCurveTo(0.44,-1.36,2,-0.6,0,0.94);
    c.fill();
  }
  c.restore();
}

function cards(line) {
  return Array.from((line || "").matchAll(/([>+!]?)([A2-9TJQK][HDCS]|##|--)/g),
    ([, mark, face]) => ({face, focus: mark === ">" || mark === "!", pin: mark === "+" || mark === "!"}));
}

function card(c, item, cx, cy, w, h, back = "#633fa0", angle = 0) {
  const { face = "--", focus, pin } = item || {};
  figure(c,"card",face,cx,cy,w,h,focus);
  if (pin) figure(c,"lock",face,cx,cy,w,h);
  c.save();
  c.translate(cx, cy);
  c.rotate(angle);
  const x = -w/2, y = -h/2;
  box(c, x-1, y+3, w+2, h+2, 7, "#07102972");
  if (focus) {
    box(c, x-5, y-5, w+10, h+10, 10, ink);
    box(c, x-4, y-4, w+8, h+8, 9, gold);
  }
  if (face === "--") {
    box(c, x, y, w, h, 6, "#18253d");
    box(c, x+2, y+2, w-4, h-4, 5, "#263452");
    star(c, 0, 0, w*0.16, "#61718d");
  } else if (face === "##") {
    box(c, x, y, w, h, 6, "#ffdf9c");
    box(c, x+2, y+2, w-4, h-4, 5, back);
    box(c, x+6, y+6, w-12, h-12, 3, "#ffffff42");
    box(c, x+7, y+7, w-14, h-14, 3, back);
    for (const dx of [-1,1]) for (const dy of [-1,1]) {
      star(c, dx*(w/2-12), dy*(h/2-12), 3, gold);
    }
    star(c, 0, 0, w*0.38, "#281d57", 8);
    star(c, 0, 0, w*0.28, "#ffc573", 8);
    dot(c, 0, 0, w*0.105, "#f15c89");
    star(c, 0, 0, w*0.085, chalk);
  } else {
    const [rank, s] = face;
    const color = s === "D" || s === "H" ? ruby : ink;
    box(c, x, y, w, h, 6, grad(c, "#ffffff", pin ? "#9ce8dc" : "#f5dfb3", y, h));
    box(c, x+2, y+2, w-4, h-6, 5, pin ? "#b7ffe0" : chalk);
    label(c, rank, x + w*0.26, y + h*0.23, Math.min(24, w*0.43), color);
    pip(c, s, w*0.23, -h*0.25, w*0.12);
    pip(c, s, 0, h*0.15, Math.min(w*0.26, h*0.21));
    if (pin) {
      dot(c, 0, y+1, 7, ink);
      dot(c, 0, y+1, 4, mint);
    }
  }
  if (focus) poly(c, [[-7,-y+2],[7,-y+2],[0,-y+10]], gold);
  c.restore();
}

function hand(c, items) {
  const n = items.length;
  if (!n) return;
  const columns = n <= 8 ? n : Math.ceil(n/2);
  const rows = n > 8 ? 2 : 1;
  const pitch = Math.min(68, 448 / columns);
  const w = rows === 1 ? Math.min(57, pitch-9) : Math.min(45, pitch-7);
  for (let i = 0; i < n; i++) {
    const r = Math.floor(i / columns);
    const offset = i % columns - (Math.min(columns, n-r*columns) - 1)/2;
    const y = rows === 1 ? 220 + offset*offset*0.75 : 169 + r*63;
    card(c, items[i], 240 + pitch*offset, y - (items[i].focus ? 7 : 0),
      w, rows === 1 ? 74 : 52, undefined, rows === 1 ? offset*0.035 : 0);
  }
}

function orchard(c, lines) {
  box(c, 0, 0, 480, 288, 0, grad(c, "#8cd6c0", "#ffe9a4", 0, 126));
  dot(c, 336, 54, 39, "#ffe79a");
  for (let i = 0; i < 7; i++) {
    dot(c, i*90-18, 172+(i%2)*18, 106, "#448e73");
    dot(c, i*90+15, 208-(i%2)*16, 97, "#246259");
  }
  for (const side of [0, 480]) {
    for (let i = 0; i < 6; i++) {
      const x = side ? side-i*19 : side+i*19;
      const y = (i%2)*14-5;
      dot(c, x, y, 32, "#17624e");
      dot(c, x, y+4, 23, "#287f56");
      dot(c, x, y+13, 6, "#ff6356");
      dot(c, x-2, y+11, 1.7, chalk);
    }
  }
  const [, top, active, wild] = /Top (..)  Suit (.)  Wild (.)/.exec(lines[1]) || [];
  const [, fox, stock] = /Fox (\d+)  Stock (\d+)/.exec(lines[2]) || [];
  // An angular fruit thief peeks over the fence.
  poly(c, [[32,45],[59,59],[91,45],[86,84],[61,105],[38,84]], "#ad432b");
  poly(c, [[35,53],[60,65],[87,53],[84,83],[60,101],[39,83]], "#ff8b39");
  poly(c, [[36,75],[61,85],[87,75],[79,91],[61,103],[42,91]], chalk);
  for (const x of [49,73]) dot(c, x, 73, 3, ink);
  dot(c, 61, 89, 4.5, ink);
  if (+stock > 0) {
    for (let i = 0; i < Math.min(4, +stock); i++) card(c, {face:"##"}, 145+i*2, 58-i*2, 49, 65, "#207d66");
  } else card(c, {}, 145, 56, 49, 65);
  card(c, {face:top}, 236, 56, 60, 81);
  for (const [s, x] of [[active,324],[wild,416]]) {
    figure(c,"suit",s,x,55,48);
    dot(c, x, 57, 28, "#174637");
    dot(c, x, 55, 25, chalk);
    pip(c, s, x, 55, 16);
  }
  for (const [text, x] of [["Fox "+fox,61],["Stock "+stock,148],["Top",236],["Suit",324],["Wild",416]]) {
    box(c, x-39, 106, 78, 22, 7, "#103c36");
    label(c, text, x, 117, 14);
  }
  box(c, 0, 132, 480, 156, 0, grad(c, "#216458", "#102b3b", 132, 156));
  box(c, 0, 132, 480, 3, 0, "#efb460");
  const held = cards(lines.slice(3,6).join(" "));
  if (held.length) hand(c, held);
  else label(c, "Basket empty", 240, 208, 24, gold);
  return [1, 5];
}

function crest(c, lines) {
  box(c, 0, 0, 480, 288, 0, grad(c, "#293566", "#171732"));
  for (let i = -2; i < 14; i++) {
    poly(c, [[i*42,0],[i*42+19,0],[i*42+140,288],[i*42+121,288]], "#b07ad015");
  }
  const previous = cards(lines[1]), lead = cards(lines[2])[0];
  for (const [name, x, item] of [["You",58,previous[0]],["CPU",145,previous[1]],["Lead",265,lead]]) {
    label(c, name, x, 22, 15);
    card(c, item, x, 80, 54, 73);
  }
  box(c, 202, 20, 2, 104, 1, "#9884aa");
  label(c, "Trump", 391, 22, 15);
  poly(c, [[339,38],[443,38],[432,97],[391,125],[350,97]], gold);
  poly(c, [[345,43],[437,43],[427,94],[391,119],[355,94]], "#91244f");
  poly(c, [[391,43],[437,43],[427,94],[391,119]], "#bd3456");
  pip(c, "H", 391, 76, 24, chalk);
  for (const x of [369,391,413]) star(c, x, 49, 4, gold);
  box(c, 18, 143, 444, 2, 1, "#9c7791");
  box(c, 167, 130, 146, 28, 8, "#412b55");
  label(c, "Your hand", 240, 144, 15, gold);
  const held = cards(lines[3]);
  if (held.length) hand(c, held);
  else label(c, "All tricks taken", 240, 218, 22, gold);
  return [1, 3];
}

function pyramid(c, lines) {
  box(c, 0, 0, 480, 288, 0, grad(c, "#42275b", "#fc8859", 0, 215));
  for (let i = 0; i < 27; i++) star(c, (i*149)%474+3, (i*71)%142+4, i%3+1, "#ffdb85");
  dot(c, 57, 75, 42, "#ff918c3f");
  dot(c, 57, 75, 32, "#ffbd73");
  dot(c, 57, 75, 28, "#ffeb97");
  poly(c, [[-64,228],[53,124],[146,228]], "#773753");
  poly(c, [[53,124],[81,228],[146,228]], "#4c254c");
  poly(c, [[133,228],[251,101],[382,228]], "#9d4651");
  poly(c, [[251,101],[264,228],[382,228]], "#6c3050");
  for (let i = 0; i < 6; i++) dot(c, i*110-24, 328+(i%3)*7, 132, "#472846");
  for (let i = 0; i < 4; i++) {
    const row = cards(lines[2+i]);
    for (let j = 0; j < row.length; j++) {
      card(c, row[j], 154+(j-i/2)*67, 40+i*67, 48, 54);
    }
  }
  box(c, 302, 13, 166, 262, 14, "#281f40dd");
  const wheel = cards(lines[1]);
  label(c, "Sun wheel", 385, 39, 17, gold);
  star(c, 385, 105, 62, "#c16b48", 12);
  card(c, wheel[0], 385, 105, 58, 76);
  label(c, "Next", 385, 177, 14);
  for (let i = 1; i < wheel.length; i++) card(c, wheel[i], 385+(i-wheel.length/2)*49, 224, 41, 53);
  return [1,5];
}

function parlor(c, lines) {
  // Current guest inserts a GOAL line before the same three card rows.
  // Locate the exact public grid shape instead of guessing line numbers.
  const row = /^(?:[>+!]?(?:[A2-9TJQK][HDCS]|##|--)(?:\s+|$)){4}$/;
  const starts = lines.map((_,i)=>i).filter(i=>i>0 &&
    [0,1,2].every(offset=>row.test((lines[i+offset]||"").trim())));
  if (starts.length !== 1) return false;
  const first = starts[0];
  const grid = lines.slice(first,first+3).map(cards);
  if (grid.some(r=>r.length!==4) || grid.flat().filter(item=>item.focus).length!==1) return false;
  box(c, 0, 0, 480, 288, 0, grad(c, "#552c67", "#271941"));
  for (let y = 0; y < 310; y += 24) for (let x = y%48; x < 500; x += 48) {
    poly(c, [[x,y-22],[x+22,y],[x,y+22],[x-22,y]], "#ffc9e00a");
    star(c, x, y, 3.5, "#ffb19140");
  }
  const cue = lines[first+3] || "";
  const back = cue.startsWith("teal") ? "#116672" : cue.startsWith("rose") ? "#a52c68" : "#663d90";
  for (const x of [32,448]) {
    for (let i = 0; i < 9; i++) {
      const y = 144+(i-4)*29;
      if (i === 4) {
        star(c, x, y, 25, "#ffc283", 8);
        dot(c, x, y, 12, back);
        pip(c, "H", x, y, 8, chalk);
      } else {
        star(c, x, y, 5 + (i%2)*3, "#fac689");
      }
    }
  }
  for (let y = 0; y < 3; y++) {
    const row = grid[y];
    row.forEach((item, x) => card(c, item, 96+x*96, 51+y*92, 68, 76, back));
  }
  return [first,first+2];
}

export function draw(ctx, id, lines) {
  if (id === "orchard-eights") return orchard(ctx, lines);
  if (id === "crest-tricks") return crest(ctx, lines);
  if (id === "pyramid-sun") return pyramid(ctx, lines);
  return parlor(ctx, lines);
}
