// Loomdeep's expedition diorama. Coordinates are native art pixels. Keep
// scenery in a detached canvas so idle motion only repaints the actors.
const W = 384, H = 168;
const ink = "#0a1020", slate = "#21304a", wood = "#894634", copper = "#d17a46";
const gold = "#ffbe60", light = "#fff3ba", mint = "#8bffcf";
const regions = [
  // Far wall, cliffs, rim, crystal, water, water glint.
  ["#21635c", "#143d47", "#4fa875", "#8bffc1", "#176272", "#77f1e8"],
  ["#27588c", "#182f5b", "#4d7fa3", "#6ae6ff", "#165983", "#85edff"],
  ["#9c3d3c", "#4e2537", "#cf6640", "#ffaf51", "#ba4031", "#ffd56b"],
  ["#694481", "#402e61", "#b277ca", "#ff90dd", "#55499a", "#d39dff"],
  ["#42729b", "#243c61", "#b0d7e8", "#f1fcff", "#3c7aa3", "#beeaff"],
];

function painter(canvas) {
  const ctx = canvas.getContext("2d");
  ctx.imageSmoothingEnabled = false;
  function box(x, y, w, h, color) {
    ctx.fillStyle = color;
    ctx.fillRect(Math.round(x), Math.round(y), Math.round(w), Math.round(h));
  }
  function line(x, y, x2, y2, color, width = 1) {
    const n = Math.max(1, Math.abs(x2 - x), Math.abs(y2 - y));
    for (let i = 0; i <= n; i++)
      box(x + (x2 - x) * i / n, y + (y2 - y) * i / n, width, width, color);
  }
  function glow(x, y, radius, color) {
    const g = ctx.createRadialGradient(x, y, 0, x, y, radius);
    g.addColorStop(0, color);
    g.addColorStop(1, color.slice(0, 7) + "00");
    box(x - radius, y - radius, radius * 2, radius * 2, g);
  }
  function star(x, y, size, color) {
    box(x - size, y, size * 2 + 1, 1, color);
    box(x, y - size, 1, size * 2 + 1, color);
    box(x, y, 1, 1, light);
  }
  function crystal(x, y, h, tilt, color) {
    for (let k = 0; k < h; k++) {
      const width = Math.min(h >> 2, h - k);
      const u = x + Math.round(tilt * k / h);
      box(u - width, y - k, width * 2, 1, color);
      box(u, y - k, width, 1, "#17295075");
      box(u - width, y - k, 1, 1, "#ffffffae");
    }
  }
  return { ctx, box, line, glow, star, crystal };
}

// A stage seeds its own skyline. Resource changes do not move the scenery.
function grotto(p, f, palette, random) {
  const { box, glow, crystal } = p;
  const [far, wall, rim, gem, water] = palette;
  const season = Math.floor(f.day / 12) % 4;
  const sun = ["#8affbd", "#ffcd74", "#ffa876", "#c4edff"][season];
  box(0, 0, W, H, ink);
  glow(194, 58, 163, far);
  glow(198, 34, f.day % 6 < 3 ? 84 : 44, sun + "a0");
  for (let i = 0; i < 14; i++) {
    const x = 130 + random(138);
    box(x, 0, random(12) + 2, 40 + random(45), "#ffffff0a");
  }
  // Beyond the gorge, windows lead back through successively darker tiers.
  for (let tier = 0; tier < 2; tier++) {
    for (let x = 0; x < W; x += 11 + random(14)) {
      const top = 60 + tier * 24 - random(25) - Math.floor(Math.abs(x - 185) / 6);
      const color = tier ? wall : far;
      box(x, top, 25, 121 - top, color);
      box(x + 5, top - 11, 11, 16, color);
      box(x + 9, top - 20, 3, 19, color);
      box(x + 4, top, 2, 32, "#ffffff12");
      for (let k = 0; k < 4; k++) {
        if (random(2)) box(x + 8 + k % 2 * 5, top + 3 + Math.floor(k / 2) * 7, 2, 3, sun + "99");
      }
    }
  }
  box(0, 118, W, 50, water);
  box(0, 138, W, 30, "#071b3460");
  for (let i = 0; i < 25; i++) {
    const x = 136 + random(99);
    box(x, 131 + random(36), random(13) + 2, 1, "#ffffff32");
  }
  // Two luminous falls. The ember grotto flows with lava.
  for (const [x, y, w] of [[154, 64, 15], [216, 75, 8]]) {
    box(x - 5, y - 3, w + 11, 6, wall);
    box(x, y, w, 132 - y, water);
    box(x, y, 2, 132 - y, palette[5]);
    box(x + 4, y, w >> 2, 130 - y, "#ffffff30");
    glow(x + 4, 132, 25, palette[5] + "85");
  }
  // Spires, glowworms and vines framing the skylight.
  for (let x = 0; x < W; x += 5) {
    const len = Math.floor((x - 192) ** 2 / 1000) + random(12);
    box(x, 0, 7, len + 10, wall);
    box(x, 0, 7, len + 2, ink);
    box(x + 2, len, 3, random(14), ink);
    if (!random(4)) {
      const tip = len + 12 + random(18);
      const vine = f.region === 0 ? "#55975b" : rim;
      box(x + 2, len, 1, tip - len, vine);
      for (let y = len + 3; y < tip; y += 6) box(x + (random(2) ? 3 : 0), y, 2, 3, vine);
      box(x + 2, tip, 2, 2, gem);
    }
  }
  for (const x of [0, 352]) {
    box(x, 0, 32, 120, ink);
    for (let k = 0; k < 32; k++)
      box(x + random(27), random(95), 6 + random(12), 13 + random(16), wall);
    if (f.region === 3) {
      for (const [dx, y] of [[19, 78], [9, 94], [26, 103]]) {
        box(x + dx, y, 3, 23, "#c9a1ea");
        box(x + dx - 8, y - 5, 19, 6, gem);
        box(x + dx - 5, y - 9, 13, 4, rim);
        box(x + dx - 4, y - 6, 3, 2, light);
      }
    } else {
      const size = f.region === 1 ? 36 : 22;
      crystal(x + 17, 110, size, x ? -8 : 8, gem);
      crystal(x + 14, 111, size - 7, -6, rim);
    }
  }
}

function ledges(p, f, palette, random) {
  const { box, crystal } = p;
  const [, wall, rim, gem] = palette;
  for (const [start, end] of [[0, 142], [236, W]]) {
    box(start, 115, end - start, 55, ink);
    for (let y = 118; y < H; y += 8) {
      for (let x = start - random(8); x < end; x += 18) {
        box(x, y, 16, 7, y < 136 || random(2) ? wall : slate);
        box(x + 2, y, 10, 1, "#cfe0fe1b");
        box(x + 7, y + 4, 3, 2, "#0004");
      }
    }
    box(start, 111, end - start, 5, wood);
    box(start, 110, end - start, 3, rim);
    for (let x = start; x < end; x += 6) {
      box(x, 110, 5, 1, "#ffffff60");
      if (f.region === 0 || f.region === 4) box(x + 1, 112, 2, random(9), rim);
    }
  }
  // Suspension bridge, rope rails and timber anchors.
  for (let x = 140; x <= 236; x += 4) {
    const sag = Math.round(8 - ((x - 188) / 17) ** 2);
    box(x, 95 + sag, 4, 2, wood);
    if ((x - 140) % 12 === 0) box(x, 96 + sag, 2, 16 - sag, copper);
    box(x, 110, 4, 7, ink);
    box(x, 110, 3, 5, wood);
    box(x, 110, 3, 2, gold);
  }
  for (const x of [139, 235]) {
    box(x - 2, 96, 5, 29, wood);
    box(x - 2, 96, 1, 27, copper);
    box(x - 3, 98, 7, 2, gold);
  }
  // Dark foreground, facets and a mineral seam that shifts as we descend.
  for (let i = 0; i < 48; i++) {
    const x = random(2) ? random(115) : W - random(112);
    box(x, 146 + random(18), 27, 23, ink);
  }
  for (const x of [31, 331, 353]) {
    crystal(x, 163, 16 + (f.depth % 7), -6, gem);
    crystal(x + 6, 163, 11, 4, rim);
    crystal(x - 7, 164, 8, -5, rim);
  }
  // Braided iron rail.
  for (let x = 247; x < W; x += 9) box(x, 122, 5, 7, wood);
  box(244, 121, 140, 2, "#adbad0");
  box(244, 123, 140, 2, ink);
  box(244, 126, 140, 2, "#778294");
}

function settlement(p, f, palette) {
  const { box, line, glow, crystal } = p;
  const gem = palette[3];
  function tower(x, base, half, h) {
    const roof = base - h;
    box(x - half, roof, half * 2, h, ink);
    box(x - half + 2, roof, half * 2 - 4, h - 1, wood);
    box(x - half + 4, roof, half * 2 - 8, h - 1, "#57303a");
    for (let y = roof + 4; y < base; y += 6)
      box(x - half + 2, y, half * 2 - 4, 1, wood);
    for (let i = 0; i <= half + 4; i++) {
      box(x - i - 1, roof - half - 3 + i, i * 2 + 3, 3, ink);
      box(x - i, roof - half - 3 + i, i * 2 + 1, 1, i % 4 ? "#427581" : "#8fc4b0");
      box(x, roof - half - 3 + i, i, 1, "#12273980");
    }
    box(x - half - 5, roof + 3, half * 2 + 11, 2, copper);
    for (const dx of [-half + 5, half - 7]) {
      box(x + dx - 1, roof + 8, 5, 8, ink);
      box(x + dx, roof + 9, 3, 5, gold);
      box(x + dx, roof + 11, 3, 1, light);
      glow(x + dx, roof + 11, 10, "#ffb33260");
    }
    box(x - 5, base - 12, 11, 12, ink);
    box(x - 3, base - 15, 7, 12, ink);
    box(x - 3, base - 12, 7, 11, f.hp <= 5 ? "#f26849" : copper);
    box(x - 2, base - 11, 5, 10, light);
    glow(x, base - 6, 18, "#ffbc507a");
    box(x, roof - half - 9, 1, 7, gold);
    box(x - 1, roof - half - 10, 3, 3, gem);
  }
  if (f.works >= 1) tower(99, 110, 11, 28);
  if (f.works >= 2) tower(38, 110, 10, 46);
  if (f.works >= 3) tower(87, 104, 11, 51);
  tower(66, 110, 22, 34);
  // A copper diamond over the entrance. Each treasure adds a light.
  crystal(66, 76, 12, 0, gem);
  for (let i = 0; i < Math.min(f.treasures, 7); i++) {
    box(47 + 6 * i, 80, 3, 4, ink);
    box(48 + 6 * i, 81, 2, 2, gold);
  }
  for (let i = 0; i < 5; i++) {
    const x = 97 + 8 * i;
    box(x, 107, 7, 3, wood);
    if (i * 4 >= f.food) continue;
    box(x + 3, 100, 1, 8, "#7ed264");
    line(x + 3, 105, x, 102, "#60b678", 2);
    line(x + 4, 103, x + 6, 101, mint, 2);
    box(x + 1, 98, 4, 4, i % 2 ? gold : "#ff7890");
    box(x + 2, 98, 2, 1, light);
  }
  // Mine entrance with braces and an ascending lift cable.
  box(276, 61, 74, 49, palette[1]);
  box(284, 67, 58, 43, ink);
  for (let x = 289; x <= 334; x += 15) box(x, 70, 3, 40, slate);
  line(284, 86, 300, 70, copper, 4);
  line(322, 70, 338, 86, copper, 4);
  for (const x of [281, 338]) {
    box(x, 65, 7, 45, wood);
    box(x, 67, 2, 41, copper);
    for (const y of [74, 102]) box(x - 1, y, 9, 3, "#8094af");
  }
  box(277, 63, 72, 7, wood);
  box(277, 63, 72, 2, copper);
  for (let x = 281; x < 350; x += 12) box(x, 66, 2, 2, gold);
  for (const x of [299, 328]) {
    box(x, 0, 2, 63, ink);
    box(x - 2, 49, 6, 14, wood);
    box(x - 1, 50, 2, 11, copper);
  }
  for (let i = 0; i < 6; i++) {
    const x = 247 + i * 5;
    crystal(x, 109, 8 + (i * 9) % 17, i - 3, i % 2 ? gem : palette[2]);
  }
  // The bridge and lanterns frame the same two paths even at night.
  box(38, 0, 1, 62, ink);
  for (const [x, y] of [[139, 91], [235, 91], [312, 79], [38, 64]]) {
    box(x - 4, y - 4, 9, 10, ink);
    box(x, y - 8, 1, 4, copper);
    box(x - 2, y - 3, 5, 7, gold);
    box(x - 1, y - 1, 3, 4, light);
    glow(x, y, 22, "#ffad3575");
  }
}

// Sprite mirrored about its belt. Workers carry a lantern or swing a tool.
function miner(p, x, y, facing, color, beard, pose, working) {
  const { box, line } = p;
  const dy = working ? pose : -pose;
  function part(u, v, w, h, c) {
    box(x + (facing === 1 ? u : -u - w), y + v + dy, w, h, c);
  }
  box(x - 7, y - 1, 14, 2, "#070c1b90");
  for (const d of [-1, 1]) {
    const boot = x + d * (3 + (working ? 0 : pose));
    box(boot - 2, y - 4, 5, 4, ink);
    box(boot - 1, y - 3, 3, 2, copper);
  }
  part(-7, -13, 13, 10, ink);
  part(-6, -12, 11, 7, color);
  part(-7, -10, 4, 5, wood);
  part(-7, -10, 4, 1, gold);
  part(-1, -6, 2, 2, gold);
  part(-6, -18, 13, 10, ink);
  part(-4, -16, 10, 6, "#ffc18d");
  part(-3, -13, 9, 4, beard);
  part(-1, -11, 5, 4, beard);
  part(2, -12, 5, 2, "#f79360");
  part(3, -15, 2, 2, ink);
  part(-5, -20, 10, 4, ink);
  part(-4, -19, 8, 3, color);
  part(-6, -17, 14, 2, color);
  part(-3, -19, 5, 1, light);
  part(4, -19, 4, 4, gold);
  part(5, -18, 2, 2, light);
  part(4, -9, 3, 3, "#f4ac6b");
  if (working) {
    const tip = x + facing * (pose ? 14 : 7);
    const top = y - (pose ? 4 : 18);
    line(x + 5 * facing, y - 7, tip, top, gold, 2);
    line(tip - (pose ? 0 : 4), top - (pose ? 4 : 0),
      tip + (pose ? 0 : 4), top + (pose ? 4 : 0), "#c6e7ec", 2);
  } else {
    part(6, -7, 4, 5, gold);
    part(7, -6, 2, 3, light);
  }
}

export const uniforms = [
  ["Copper", "#fe9854", "#5bcabf", "#ee788c", "#8bbbff", "#ce9cfe"],
  ["Tide", "#73edff", "#53acff", "#99f1d6", "#7e9cff", "#42cbc0"],
  ["Berry", "#ff7aab", "#cd80ff", "#ffa594", "#f697ee", "#ed708c"],
  ["Fern", "#aee273", "#55d792", "#cde278", "#79fba5", "#b3cd42"],
];

// Shared by the camp portraits and the bridge. Coordinates sit at the feet.
function companion(p, id, x, y, tick) {
  const { box, line, glow } = p;
  const step = Math.floor(tick / 3) % 2;
  const eye = tick % 43 === 23 ? 1 : 2;
  if (id === 1) {
    // Flick folds the lower wings on the upstroke.
    y -= 12;
    glow(x, y, 18, "#ffdf79ac");
    for (const d of [-1, 1]) {
      const flap = Math.floor(tick / 2) % 2;
      const wing = (u, v, w, h, color) => box(x + (d > 0 ? u : -u - w), y + v, w, h, color);
      wing(2, -7 - flap, 11 - 4 * flap, 10, ink);
      wing(3, -6 - flap, 9 - 4 * flap, 8, gold);
      wing(5, -5 - flap, 3, 5, light);
      wing(3, 1, 6, 5, ink);
      wing(3, 2, 5 - flap, 3, "#fa9867");
      wing(4, 2, 2, 2, light);
      line(x, y - 2, x + d * 4, y - 8, ink);
      wing(4, -9, 2, 2, mint);
    }
    box(x - 3, y - 4, 6, 10, ink);
    box(x - 2, y, 4, 5, light);
    box(x - 2, y + 2, 4, 1, gold);
    for (const dx of [-2, 1]) box(x + dx, y - 3, 1, eye, mint);
    return;
  }
  box(x - 12, y, 23, 2, "#070c1b90");
  if (id === 2) {
    // Mica's goggles, little claws and knotted scarf.
    y -= step;
    box(x - 10, y - 9, 18, 10, ink);
    box(x - 7, y - 14, 15, 10, ink);
    box(x - 9, y - 8, 14, 6, "#81495a");
    box(x - 6, y - 13, 13, 8, "#995f57");
    box(x - 3, y - 8, 14, 5, ink);
    box(x, y - 8, 10, 4, "#ffce95");
    box(x + 9, y - 9, 4, 3, "#ff7f89");
    box(x - 7, y - 11, 9, 2, copper);
    box(x, y - 13, 7, 6, gold);
    box(x + 1, y - 12, 5, 4, slate);
    box(x + 3, y - 12, 2, eye, mint);
    box(x - 7, y - 7, 8, 3, "#40dbc4");
    line(x - 6, y - 6, x - 12, y - 5 - step * 2, mint, 2);
    for (const dx of [-7, 4]) box(x + dx, y - 2, 5, 2, light);
  } else {
    // Pip's curled tail, dorsal fins and luminous freckles.
    line(x - 6, y - 5, x - 13, y - 9 - step * 2, ink, 5);
    line(x - 6, y - 5, x - 12, y - 9 - step * 2, gold, 3);
    for (const dx of [-5, 0, 5]) {
      line(x + dx, y - 5, x + dx - 2, y - 10 - dx / 2, mint, 3);
      box(x + dx + step, y - 3, 3, 3, "#ff8c53");
    }
    box(x - 8, y - 8, 20, 6, ink);
    box(x + 2, y - 12, 9, 10, ink);
    box(x - 7, y - 7, 17, 4, "#fa6844");
    box(x + 3, y - 11, 7, 6, "#ff8757");
    box(x + 6, y - 10, 3, 3, ink);
    box(x + 7, y - 10, 1, eye, light);
    box(x + 2, y - 5, 9, 2, gold);
    for (const dx of [-6, -3, 0]) box(x + dx, y - 7, 2, 2, light);
  }
}

export function portrait(canvas, id, coat) {
  canvas.width = 32;
  canvas.height = 26;
  const p = painter(canvas);
  if (id) companion(p, id, 16, id === 1 ? 25 : 21, 0);
  else miner(p, 15, 23, 1, uniforms[coat][1], "#ad4a36", 0, false);
}

const effects = {
  farm: [116, 98, mint], mine: [260, 96, "#86e9ff"], dig: [273, 104, gold],
  mend: [66, 89, "#fc906d"], build: [66, 64, gold], rescue: [188, 91, mint],
  delve: [312, 81, "#8cc5ff"], celebrate: [192, 76, gold],
};

function animate(p, f, palette, tick, action, burst) {
  const { box, star, glow, crystal } = p;
  const [, , , gem, , glint] = palette;
  const [, ...coats] = uniforms[f.coat] ?? uniforms[0];
  // The crew's pennant and a beacon that fills as upgrades are built.
  box(65, 33, 2, 17, copper);
  for (let i = 0; i < 16; i++) {
    const y = 35 + Math.round(Math.sin((i + tick) / 3) * i / 10);
    box(64 - i, y, 1, 9 - Math.max(0, i - 10), coats[0]);
    box(64 - i, y, 1, 1, light);
  }
  star(59, 39, 2, ink);
  if (f.depth >= 36) {
    const ranks = f.garden + f.forge + f.ward;
    box(305, 57, 17, 6, wood);
    for (let i = 0; i < 3; i++) box(307 + i * 5, 58, 3, 3, i < ranks ? light : ink);
    if (f.stars || ranks === 3) {
      glow(313, 47, 23, "#ffad35b0");
      crystal(313, 56, 15, 0, gold);
      star(313, 45, tick % 13 < 4 ? 5 : 3, light);
    }
  }
  for (const [x, y, w] of [[154, 64, 15], [216, 75, 8]]) {
    for (let i = 0; i < 6; i++) {
      const v = y + (tick * 3 + i * 17) % (126 - y);
      if (v < 93 || v > 116) box(x + (i * 3) % w, v, 1, 4, glint);
      box(x - 6 + (tick + i * 11) % (w + 8), 131 + i % 3, 4, 1, glint);
    }
  }
  for (let i = 0; i < 8; i++)
    box(148 + (i * 29 + tick) % 76, 138 + (i * 13) % 28, 4 + i, 1, glint + "a8");
  for (let i = 0; i < 15; i++) {
    const x = 50 + (i * 79 + Math.floor(tick / 4)) % 274;
    const y = 29 + (i * 31 + (f.region === 4 ? tick : 53 - tick % 53)) % 53;
    if ((tick + i * 13) % 51 < 4) star(x, y, 2, light);
    else box(x, y, 1, 1, gem);
  }
  const roll = tick % 132;
  const cart = 251 + (roll < 66 ? roll : 132 - roll) * 1.7;
  for (const x of [cart - 6, cart + 6]) {
    box(x - 2, 117, 5, 5, ink);
    box(x - 1, 118, 3, 3, "#9eb8c0");
    box(x + (tick % 2), 119, 1, 1, ink);
  }
  for (let i = 0; i < Math.min(4, Math.ceil(f.ore / 5)); i++)
    crystal(cart - 6 + 4 * i, 111, 5 + i % 2 * 3, i - 2, gem);
  box(cart - 9, 110, 19, 8, ink);
  box(cart - 8, 111, 17, 5, "#577497");
  box(cart - 11, 109, 23, 3, "#8ea4b6");
  for (let i = -6; i <= 6; i += 6) box(cart + i, 113, 2, 2, gold);

  const step = Math.floor(tick / 3) % 2;
  const walk = tick % 112;
  const lead = action === "farm" ? 119 : action === "mend" || action === "build" ? 86 :
    action === "delve" ? 306 : action === "rescue" ? 188 : 144 + 1.4 * Math.min(walk, 112 - walk);
  miner(p, lead, 110, action === "mend" || action === "build" || (!["farm", "delve", "rescue"].includes(action) && walk > 56) ? -1 : 1,
    coats[0], "#ad4a36", step, ["farm", "mend", "build"].includes(action));
  miner(p, 246, 110, 1, coats[1], "#de9256", 1 - step, true);
  if (f.crew >= 3) miner(p, 50, 110, 1, coats[2], "#e2d7cb", 1 - step, false);
  if (f.crew >= 4) miner(p, 333, 110, -1, coats[3], "#af6c5c", step, true);
  if (f.crew >= 5) miner(p, action === "mend" || action === "build" ? 119 : 96, 110, 1, coats[4], "#ffb963", step, true);
  if (f.companion === 1) {
    companion(p, 1, 187 + 18 * Math.sin(tick / 16), 77 + 4 * Math.sin(tick / 5), tick);
  } else if (f.companion) {
    companion(p, f.companion, 188 + 23 * Math.sin(tick / 22), 116, tick);
  }
  if (!step) star(261, 105, 3, gold);
  if (f.treasures) star(66, 67, tick % 9 < 2 ? 4 : 2, gem);
  const effect = effects[action];
  if (!effect) return;
  const [x, y, color] = effect;
  glow(x, y, 27, color + "6f");
  const party = action === "celebrate";
  for (let i = 0; i < (party ? 32 : 12); i++) {
    const dx = ((i * 43) % 19 - 9) * (party ? 16 : 3);
    const dy = 18 + (i * 17) % (party ? 93 : 38);
    const py = y - dy * Math.sin(burst * 2.6) + burst * burst * 10;
    star(x + burst * dx, py, i % 3 ? 1 : 2, party ? coats[i % 5] : color);
  }
}

// The Roc frame is the sole source of game progression. Wall time is used
// only for animation and never changes the outcome or advances the clock.
export function cavern(canvas) {
  const doc = canvas.ownerDocument;
  const cache = doc.createElement("canvas");
  canvas.width = cache.width = W;
  canvas.height = cache.height = H;
  const scenery = painter(cache), screen = painter(canvas);
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let frame, palette, action, start, timer, disposed = false, visible = true;

  function paint() {
    clearTimeout(timer);
    if (!frame || disposed || doc.hidden || !visible) return;
    const now = performance.now();
    const tick = reduced.matches ? 0 : Math.floor(now * 0.012);
    const burst = reduced.matches ? 0.48 : (now - start) / 1050;
    screen.ctx.drawImage(cache, 0, 0);
    animate(screen, frame, palette, tick, burst < 1 ? action : "", burst);
    if (!reduced.matches) timer = setTimeout(paint, 1000 / 12);
  }

  const observer = typeof IntersectionObserver === "function" ? new IntersectionObserver(entries => {
    visible = entries[entries.length - 1].isIntersecting;
    paint();
  }) : null;
  observer?.observe(canvas);
  doc.addEventListener("visibilitychange", paint);
  reduced.addEventListener("change", paint);
  return {
    render(next, cue = "") {
      if (disposed) return;
      frame = next;
      palette = regions[frame.region] || regions[0];
      action = cue;
      start = performance.now();
      let seed = Math.imul(frame.stage, 2654435761) ^ frame.region;
      const random = n => {
        seed = Math.imul(seed, 1664525) + 1013904223;
        return Math.floor((seed >>> 0) / 4294967296 * n);
      };
      grotto(scenery, frame, palette, random);
      ledges(scenery, frame, palette, random);
      settlement(scenery, frame, palette);
      paint();
    },
    destroy() {
      disposed = true;
      clearTimeout(timer);
      observer?.disconnect();
      doc.removeEventListener("visibilitychange", paint);
      reduced.removeEventListener("change", paint);
    },
  };
}
