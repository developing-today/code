// Driftline's view. Roc owns the course and every collision. Only the wakes,
// light, tilt and splashes have local history. Coordinates are in a 640 × 800 river.
// Pure browser Canvas 2D renderer; invokes no Wasm guest ABI exports directly
// (see `../../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).
const TAU = 2 * Math.PI;
const paints = new WeakMap();
const hulls = [
  ["#54efd6", "#1599ad", "#14466f", "#ebfffa"],
  ["#ff826e", "#dc445f", "#792d59", "#fff6de"],
];
const clamp = (v, low, high) => Math.max(low, Math.min(v, high));
const travel = tick => 6 * tick + 2 * Math.max(0, tick - 625) + 2 * Math.max(0, tick - 1250);

function random(seed) {
  return () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
}

function path(c, pts, fill, stroke, width = 1) {
  c.beginPath();
  c.moveTo(pts[0], pts[1]);
  for (let n = 2; n < pts.length; n += 2) c.lineTo(pts[n], pts[n + 1]);
  if (fill) {
    c.closePath();
    c.fillStyle = fill;
    c.fill();
  }
  if (stroke) {
    c.strokeStyle = stroke;
    c.lineWidth = width;
    c.stroke();
  }
}

function oval(c, x, y, w, h, color) {
  c.fillStyle = color;
  c.beginPath();
  c.ellipse(x, y, w, h, 0, 0, TAU);
  c.fill();
}

function halo(c, x, y, r, color) {
  const light = c.createRadialGradient(x, y, 0, x, y, r);
  light.addColorStop(0, color + "bf");
  light.addColorStop(.35, color + "45");
  light.addColorStop(1, color + "00");
  c.fillStyle = light;
  c.fillRect(x - r, y - r, r * 2, r * 2);
}

// Rasterize the static details once, especially the many plant fronds,
// faceted stone highlights and translucent halos along the banks.
function texture(ctx, w, h, paint, scale = 1) {
  const surface = ctx.canvas.ownerDocument
    ? ctx.canvas.ownerDocument.createElement("canvas")
    : new OffscreenCanvas(w * scale, h * scale);
  surface.width = w * scale;
  surface.height = h * scale;
  const c = surface.getContext("2d");
  c.scale(scale, scale);
  c.lineJoin = c.lineCap = "round";
  paint(c);
  return surface;
}

function water(c) {
  const base = c.createLinearGradient(0, 0, 0, 800);
  for (const [at, tone] of [[0,"#171839"], [.3,"#19335b"], [.62,"#103759"], [1,"#0b2043"]]) {
    base.addColorStop(at, tone);
  }
  c.fillStyle = base;
  c.fillRect(0, 0, 640, 800);
  halo(c, 205, 160, 280, "#355189");
  const shade = c.createLinearGradient(0, 0, 640, 0);
  for (const [at, tone] of [[0,"#08142ede"], [.23,"#08142e00"], [.76,"#08142e00"], [1,"#080f29df"]]) {
    shade.addColorStop(at, tone);
  }
  c.fillStyle = shade;
  c.fillRect(0, 0, 640, 800);
  const r = random(37);
  // Broken, horizontal reflections of the violet sky.
  for (let n = 0; n < 360; n++) {
    const y = r() * 800, a = 1 - y / 800;
    const x = 240 + 45 * Math.sin(y / 96) + (r() - r()) * 155;
    const w = (r() * 36 + 3) * a;
    path(c, [x-w, y, x+w, y-1, x+w*.6, y+2, x-w*.3, y+3], n % 5 ? "#99ceff08" : "#a8cfff14");
  }
}

function bank(c, seed) {
  const r = random(seed);
  const edge = y => 20 + 4 * Math.cos(TAU * y / 200) + 3 * Math.sin(TAU * y / 80 + seed);
  for (const [offset, color] of [[39,"#0e244f66"], [19,"#16597557"], [9,"#20778e7a"],
    [3,"#55cdc7a0"], [0,"#142947"], [-4,"#285873"], [-8,"#152642"]]) {
    const strip = [-50, 800, -50, 0];
    for (let y = 0; y <= 800; y += 8) strip.push(edge(y) + offset, y);
    path(c, strip, color);
  }
  for (let i = 0; i < 130; i++) {
    const y = 14 + r() * 772, x = edge(y) + r() * 25;
    path(c, [x, y-9, x+1, y-3, x-1, y+5], null, i % 4 ? "#55becb40" : "#b7fff09c", .7 + r());
  }
  for (let y = 15; y < 786; y += 8 + r() * 7) {
    const x = edge(y) - 6 - r() * 13;
    const w = 7 + r() * 9;
    // Wet basalt ledges with a cool edge light.
    path(c, [x-w,y-7, x+3,y-11, x+w,y-3, x+w-3,y+9, x-7,y+12], "#0b172f");
    path(c, [x-w,y-7, x+3,y-11, x+w,y-3, x+1,y+6, x-w,y+2], "#33496a");
    path(c, [x+3,y-11, x+w,y-3, x+1,y+6], "#547399");
    path(c, [x+w,y-3, x+w-3,y+7, x+1,y+6], "#244363");
  }
  for (let i = 0; i < 45; i++) {
    const y = 28 + r() * 744, x = r() * 12;
    oval(c, x, y + 5, 15, 11, "#070f27b0");
    const leaves = i % 5 ? ["#071d37","#0c3c4b","#10655e","#32a286"] :
      ["#211438","#382453","#663b84","#b175b1"];
    for (let n = 0; n < 15; n++) {
      const a = n * 2.4, w = (1 - n / 26) * (13 + r() * 9);
      const dx = Math.cos(a), dy = Math.sin(a);
      path(c, [x,y, x+dx*w*.54-dy*3,y+dy*w*.54+dx*3, x+dx*w,y+dy*w,
        x+dx*w*.55+dy*2,y+dy*w*.55-dx*2], leaves[Math.floor(n / 4)]);
    }
  }
  for (const y of [100 + r() * 110, 484 + r() * 155]) {
    // River lights. Reflections taper out into the channel.
    const x = edge(y) - 6;
    for (let i = 0; i < 28; i++) {
      const dx = r() * 54, dy = r() * 47 - 10;
      oval(c, x + dx, y + dy, r() * 8, 1, dx < 30 ? "#ff844651" : "#ffac7630");
    }
    c.fillStyle = "#0a142d";
    c.fillRect(x - 2, y, 5, 18);
    path(c, [x-10,y-7, x,y-15, x+10,y-7, x+7,y-5, x+7,y+5, x-7,y+5, x-7,y-5], "#101b32");
    halo(c, x, y, 44, "#ff8541");
    c.fillStyle = "#ffbb6c";
    c.fillRect(x - 5, y - 5, 10, 9);
    c.fillStyle = "#fff2be";
    c.fillRect(x - 3, y - 4, 6, 7);
    path(c, [x-8,y-8, x,y-14, x+8,y-8], null, "#9e94ac", 1.4);
  }
}

function skimmer(c, [light, mid, dark, white]) {
  c.translate(40, 40);
  oval(c, 1, 5, 18, 24, "#020d28a0");
  const body = [0,-28, 9,-9, 15,16, 10,20, -10,20, -15,16, -9,-9];
  path(c, body, dark, "#071630", 3);
  for (const sign of [-1, 1]) {
    c.save();
    c.scale(sign, 1);
    // Winglets, intake ribs and turbine housings.
    path(c, [8,-8, 14,-2, 19,18, 12,14], mid, "#081831", 1.8);
    path(c, [12,-3, 14,0, 17,13, 13,9], white);
    path(c, [0,-28, 8,-9, 13,12, 0,7], sign === -1 ? white : light);
    path(c, [1,-19, 9,-1, 10,9, 4,3], sign === -1 ? light : mid);
    path(c, [5,5, 11,10, 12,19, 5,19], "#11233e", dark, 1);
    for (let n = 0; n < 3; n++) path(c, [7,10+n*2, 10,11+n*2], null, mid, 1);
    path(c, [6,19, 11,19], null, white, 2);
    c.restore();
  }
  path(c, [0,-11, 5,-3, 6,5, 0,9, -6,5, -5,-3], "#0a1935", dark, 2);
  path(c, [-4,-2, 0,-9, 4,-2, 3,2, -4,4], "#3d6284");
  path(c, [-4,-2, 0,-9, 3,-3], "#a4e5ec");
  path(c, [-5,7, 0,10, 5,7, 3,16, -3,16], light);
  path(c, [0,-25, 0,-15], null, white, 1.6);
}

function shoal(c, variant) {
  c.translate(44, 44);
  const r = random(variant + 7);
  oval(c, 0, 7, 29, 26, "#020c29a8");
  // A broken crest catches the downstream edge, distinct from the gold pickups.
  path(c, [-29,5, -22,20, -7,27, 6,30, 23,20, 29,6], null, "#85e3ea7d", 4);
  const rim = [];
  for (let i = 0; i < 9; i++) {
    const a = i * TAU / 9 + variant * .49, radius = 22 + r() * 5;
    rim.push([Math.cos(a)*radius, Math.sin(a)*radius]);
  }
  const colors = ["#685484","#45375f","#2b2544","#201934","#423355","#756280"];
  path(c, rim.flat(), "#23192f", "#100e27", 6);
  const top = [r()*12-7, -11+r()*5];
  for (let i = 0; i < rim.length; i++) {
    const a = rim[i], b = rim[(i+1) % rim.length];
    const light = clamp(Math.floor((a[1]+b[1]+53)/19), 0, 5);
    path(c, [...a, ...b, ...top], colors[[5,0,1,4,2,3][light]]);
    if (a[1] < 0) path(c, [...a, ...top], null, "#c798b65c", 1.5);
  }
  path(c, rim.flat(), null, "#ff8496", 2.5);
  path(c, [-8,1, 0,-6, 8,1, 0,8], "#321b3d");
  path(c, [-5,1, 0,-3, 5,1], null, "#ff8797", 2.6);
}

function mote(c) {
  c.translate(38, 38);
  halo(c, 0, 0, 37, "#ffae25");
  path(c, [0,-16, 12,0, 0,16, -12,0], "#ffb02a", "#a55e1a", 2);
  path(c, [0,-16, 12,0, 0,3, -12,0], "#fff1a2");
  path(c, [0,-16, 0,3, -12,0], "#fffcea");
  path(c, [0,3, 12,0, 0,16], "#ed851a");
  path(c, [0,-7, 5,0, 0,7, -5,0], "#fffef1");
  path(c, [0,-16, 12,0, 0,16, -12,0, 0,-16], null, "#ffe77d", 1.5);
}

function build(ctx) {
  const sprite = (w, paint) => texture(ctx, w, w, paint, 2);
  const r = random(74);
  return {
    water: texture(ctx, 640, 800, water),
    banks: [23, 47].map(n => texture(ctx, 100, 800, c => bank(c, n))),
    hulls: hulls.map(paint => sprite(80, c => skimmer(c, paint))),
    rocks: [1,2,3,4].map(n => sprite(88, c => shoal(c, n))),
    gem: sprite(76, mote),
    foam: Array.from({length: 128}, () => ({
      x: 26 + r()*588, y: r()*860, speed: .45 + r()*.45, size: 3+r()*22,
    })),
    tick: -1, bursts: [], trails: [[], []], tilt: [0, 0], items: [], pilots: [],
  };
}

function channel(c, art, t) {
  c.drawImage(art.water, 0, 0);
  // Three ribbons of current, and eddies that slide at different rates.
  for (let k = 0; k < 3; k++) {
    c.beginPath();
    for (let y = -40; y < 871; y += 64) {
      const z = y - art.scroll * .47;
      const x = 100 + k * 214 + Math.sin(z / 137 + k) * 43;
      if (y < 0) c.moveTo(x, y);
      c.quadraticCurveTo(x + 18 * Math.cos(z/137+k), y + 32,
        100 + k*214 + Math.sin((z+64)/137+k)*43, y + 64);
    }
    c.lineWidth = 32;
    c.strokeStyle = "#5bcbff09";
    c.stroke();
    c.lineWidth = 1;
    c.strokeStyle = "#86deff19";
    c.stroke();
  }
  for (const fleck of art.foam) {
    const y = (fleck.y + art.scroll*fleck.speed) % 860 - 30;
    const x = fleck.x + 8*Math.sin(t + fleck.y);
    const w = fleck.size;
    if (w > 10) path(c, [x,y, x+2,y+w*.45, x+1,y+w], null, "#a1dfff42", 1.2);
    else oval(c, x, y, w, 1.1, "#d0f8ff48");
  }
  for (let i = 0; i < 2; i++) {
    c.save();
    if (i) { c.translate(640, 0); c.scale(-1, 1); }
    const y = Math.round(art.scroll) % 800;
    c.drawImage(art.banks[i], 0, y - 800);
    c.drawImage(art.banks[i], 0, y);
    c.restore();
  }
}

function wake(c, art, p, i, time) {
  const trail = art.trails[i];
  if (!trail.length || time - trail[0].time >= 22) {
    trail.unshift({x:p.x, y:p.y, time, offset:art.scroll});
  }
  while (trail.length > 18 || (trail.length && time - trail.at(-1).time > 430)) trail.pop();
  const color = hulls[i][0];
  for (let sign of [-1, 1]) {
    const pts = [p.x + sign * 7, p.y + 14];
    for (let n = 0; n < trail.length; n++) {
      const mark = trail[n], a = (time - mark.time) / 430;
      const x = mark.x + sign * (8 + a * 21);
      const y = mark.y + 18 + art.scroll - mark.offset + a * 38;
      pts.push(x,y);
      oval(c, x + sign * Math.sin(mark.time*.04) * 7, y, 2*(1-a), 3*(1-a), "#cbf3ff8c");
    }
    path(c, pts, null, color + (p.dash ? "65" : "2b"), p.dash ? 14 : 7);
    path(c, pts, null, "#e4fffd72", 1.7);
  }
}

function boat(c, art, p, i, local, time, reduced) {
  if (!reduced) wake(c, art, p, i, time);
  const color = hulls[i][0];
  const t = reduced ? 0 : time * .001;
  c.save();
  c.translate(p.x, p.y);
  if (p.dash || p.hit) {
    const shield = p.dash ? color : "#ffd3ba";
    oval(c, 0, 0, 28, 32, shield + "28");
    c.beginPath();
    c.arc(0, 0, 30 + Math.sin(t*7), 0, TAU);
    c.lineWidth = 2.5;
    c.strokeStyle = shield;
    c.stroke();
  }
  if (local) path(c, [-6,-40, 0,-35, 6,-40], null, "#f4fffd", 3);
  c.rotate(art.tilt[i]);
  const length = (p.dash ? 58 : 15) + Math.sin(t * 29) * 3;
  for (let side of [-9,9]) {
    path(c, [side-4,18, side,18+length, side+4,18], color);
    path(c, [side-2,18, side,18+length*.62, side+2,18], "#ffffff");
  }
  c.drawImage(art.hulls[i], -40, -40, 80, 80);
  c.restore();
}

function spray(c, art, time) {
  art.bursts = art.bursts.filter(b => time - b.at < 450);
  for (const b of art.bursts) {
    const age = clamp((time - b.at) / 450, 0, 1);
    c.save();
    c.translate(b.x, b.y + age * 26);
    c.globalAlpha = 1 - age;
    c.strokeStyle = b.color;
    c.lineWidth = 2;
    c.beginPath();
    c.arc(0, 0, 12 + age * 40, 0, TAU);
    c.stroke();
    for (let i = 0; i < 10; i++) {
      const radius = (i%2 ? 46 : 74) * Math.sqrt(age);
      c.rotate(TAU / 10);
      path(c, [radius,0, radius+8,2, radius+12,0, radius+8,-2], b.color);
    }
    c.restore();
  }
}

const preview = [
  [176, 155], [125, 395], [444, 435], [253, 716],
  [346, 168], [280, 270], [247, 369], [304, 457], [381, 541],
].map(([x,y], id) => ({id, x, y, kind: id < 4 ? "rock" : "mote"}));

export function draw(ctx, state, time, {seat=1, reduced=false}={}) {
  if (!paints.has(ctx)) paints.set(ctx, build(ctx));
  const art = paints.get(ctx);
  const ready = state.phase === "ready";
  const pilots = ready ? [245,395].map((x,i) => ({
    active:true, x, y:630 + (reduced ? 0 : Math.sin(time*.002+i*2)*3),
  })) : state.pilots;
  const items = ready ? preview : state.items;
  const reset = art.tick < 0 || art.tick > state.tick || ready !== art.ready ||
    state.tick - art.tick > 12 || time - art.time > 500 || reduced !== art.reduced;
  const dt = reset ? 0 : clamp(time - art.time, 0, 100);
  if (reset) {
    art.trails = [[], []];
    art.tilt = [0, 0];
    art.bursts = [];
    art.scroll = reduced ? 0 : travel(state.tick);
  } else if (!reduced) {
    if (ready) art.scroll += dt * .028;
    else art.scroll += (travel(state.tick) - art.scroll) * (1 - Math.exp(-dt/56));
    if (state.score > art.score) {
      for (const old of art.items) {
        if (old.kind === "mote" && !items.some(item => item.id === old.id) &&
            pilots.some(p => p.active && Math.hypot(p.x-old.x,p.y-old.y)<100)) {
          art.bursts.push({x:old.x, y:old.y, color:"#ffe589", at:time});
        }
      }
    }
    for (let i = 0; i < pilots.length; i++) {
      const p = pilots[i], previous = art.pilots[i];
      if (!p.active || !previous?.active) {
        art.trails[i] = [];
        art.tilt[i] = 0;
        continue;
      }
      const turn = clamp((p.x - previous.x) * 1.3 / Math.max(1, dt), -.38, .38);
      art.tilt[i] += (turn - art.tilt[i]) * (1 - Math.exp(-dt/95));
      if (p.hit > previous.hit) art.bursts.push({x:p.x, y:p.y, color:"#ff8d85", at:time});
      if (p.dash > previous.dash) art.bursts.push({x:p.x, y:p.y, color:hulls[i][0], at:time});
    }
  }

  ctx.save();
  ctx.lineCap = ctx.lineJoin = "round";
  const t = reduced ? 0 : time / 1000;
  channel(ctx, art, t);
  for (const item of items) {
    const {x,y,id} = item;
    if (y < -50 || y > 850) continue;
    if (item.kind === "rock") {
      ctx.drawImage(art.rocks[Math.abs(id) % 4], x-44, y-44, 88, 88);
    } else {
      const w = 38 + (reduced ? 0 : 2 * Math.sin(t*5 + id));
      ctx.drawImage(art.gem, x-w, y-w, w*2, w*2);
    }
  }
  for (let i = 0; i < pilots.length; i++) {
    if (pilots[i].active) boat(ctx, art, pilots[i], i, seat === i+1, time, reduced);
  }
  if (!reduced) spray(ctx, art, time);
  ctx.restore();

  art.time = time;
  art.ready = ready;
  art.reduced = reduced;
  art.items = items;
  art.pilots = pilots;
  art.tick = state.tick;
  art.score = state.score;
}
