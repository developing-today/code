// Pixel art for the realm map. Coordinates stay in the same 4096-step
// torus as the Roc game. Only the visible sectors are rasterized.
const SIZE = 4096, SECTOR = 64;
const ink = "#080e1c", mint = "#80f1c6", amber = "#ffce7f";
export const guildColors = [
  "#abbacf", mint, amber, "#68c8ff", "#ff8ba5", "#b69aff", "#ff9668", "#b1e672", "#a6f5ff",
];

// Eight carved motifs. Each row is a seven-pixel mask. The same crest
// appears on the hall's banner and on its inspector and directory badge.
const motifs = [
  [28, 62, 127, 62, 62, 28, 8],       // gem
  [8, 73, 107, 127, 62, 0, 62],       // crown
  [8, 28, 62, 28, 62, 127, 8],        // pine
  [30, 56, 112, 112, 113, 62, 28],    // moon
  [8, 42, 28, 127, 28, 42, 8],        // sun
  [85, 127, 62, 54, 62, 54, 119],     // tower
  [0, 50, 77, 0, 50, 77, 0],          // waves
  [127, 126, 48, 124, 96, 112, 64],   // wing
];

function box(c, color, x, y, w, h) {
  c.fillStyle = color;
  c.fillRect(x, y, w, h);
}

function glyph(c, rows, x, y, size, color) {
  c.fillStyle = color;
  for (let i = 0; i < rows.length; i++) {
    for (let j = 0; j < 7; j++) {
      if (rows[i] & (64 >> j)) c.fillRect(x + j * size, y + i * size, size, size);
    }
  }
}

export function crest(canvas, n) {
  canvas.width = canvas.height = 24;
  const c = canvas.getContext("2d");
  const color = guildColors[1 + ((n >> 3) & 7)];
  // A stepped brass rim catches light along the top and left edges.
  for (let y = 1; y < 23; y++) {
    const x = y === 1 ? 3 : 1 + Math.max(0, y - 13);
    box(c, ink, x, y, 24 - x * 2, 1);
    if (y > 1 && x < 10) box(c, y < 14 ? "#f7cf80" : "#b67443", x + 1, y, 22 - x * 2, 1);
    if (y > 2 && x < 9) box(c, "#213249", x + 2, y, 20 - x * 2, 1);
    if (y > 3 && x < 8) box(c, color, x + 3, y, 18 - x * 2, 1);
  }
  box(c, "#ffffff36", 4, 4, 5, 11);
  box(c, "#0e20343b", 15, 4, 5, 10);
  glyph(c, motifs[n & 7], 5, 4, 2, "#142236");
  box(c, "#fff4bd", 2, 2, 2, 2);
  box(c, "#fff4bd", 20, 2, 2, 2);
}

const ground = [
  ["#10263f", "#133650", "#194c68", "#207895", "#53cbef"],
  ["#2b2532", "#3a2b35", "#4a3539", "#975937", "#ffbf65"],
  ["#102b32", "#18383b", "#214946", "#367c65", "#65d9a7"],
  ["#131e31", "#1a283e", "#243650", "#324866", "#526680"],
];

// Render a reusable library of small sector sprites. The same world and
// sector always choose the same variant, including across a wrap boundary.
function tile(doc, kind, variant, close) {
  const surface = doc.createElement("canvas");
  surface.width = surface.height = 24;
  const c = surface.getContext("2d");
  const [dark, mid, light, edge, shine] = ground[kind];
  box(c, dark, 0, 0, 24, 24);
  box(c, mid, 1, 3, 22, 18);
  box(c, mid, 3, 1, 18, 22);
  let seed = variant * 701 + 381;
  const rand = bound => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return Math.floor(seed / 4294967296 * bound);
  };
  for (let i = 0; i < 16; i++) {
    const x = rand(21), y = rand(21);
    box(c, i % 3 ? light : dark, x, y, 1 + rand(3), 1 + rand(3));
  }
  // At overview scale every sector is only a few device pixels across.
  // Let color carry the terrain and keep the bright landmarks sparse.
  const highlight = close ? shine : variant === 0 ? edge : light;
  const x = 9 + rand(5), y = 10 + rand(4);
  if (kind === 0) {
    for (let i = -5; i <= 5; i++) {
      const r = 9 - Math.floor(i * i / 5) - rand(2);
      box(c, i === -5 ? edge : light, x - r, y + i, 2 * r, 1);
      if (Math.abs(i) < 4) box(c, mid, x - r + 2, y + i, 2 * r - 4, 1);
    }
    box(c, highlight, x - 5, y - 1, 5, 1);
    box(c, close ? edge : mid, x + 1, y + 1, 4, 1);
    box(c, edge, x - 3, y + 3, 3, 1);
  } else if (kind === 1) {
    for (const dx of [-5, 5, 0]) {
      const h = dx ? 3 + rand(4) : 9;
      box(c, dark, x + dx - 3, y + 3, 7, 3);
      box(c, close ? edge : light, x + dx - 2, y + 3 - h, 5, h + 1);
      box(c, highlight, x + dx - 1, y + 2 - h, 3, 2);
      box(c, highlight, x + dx - 1, y + 1 - h, 1, h);
    }
  } else if (kind === 2) {
    for (const dx of [-5, 4, 0]) {
      const top = y - (dx ? rand(4) : 6);
      box(c, dark, x + dx - 3, y + 4, 7, 2);
      box(c, close ? edge : light, x + dx - 1, top + 3, 3, y + 1 - top);
      box(c, close ? edge : light, x + dx - 4, top + 1, 9, 3);
      box(c, highlight, x + dx - 2, top, 5, 2);
      box(c, highlight, x + dx + 2, top + 2, 1, 1);
    }
  } else {
    for (let j = 0; j < 4; j++) {
      const a = 1 + rand(16), b = 4 + rand(16);
      box(c, dark, a, b, 6, 3);
      box(c, light, a + 1, b - 1, 4, 3);
      box(c, highlight, a + 1, b - 2, 3, 1);
    }
  }
  return surface;
}

// Link lines and courses take the same positive half-world tie as Roc.
function delta(a, b) {
  const d = (a - b + SIZE) % SIZE;
  return d > SIZE / 2 ? d - SIZE : d;
}

function corners(c, x, y, radius, color, length = 8, width = 3) {
  for (const i of [-1, 1]) for (const j of [-1, 1]) {
    const u = x + radius * i, v = y + radius * j;
    box(c, color, u, v, -length * i, -width * j);
    box(c, color, u, v, -width * i, -length * j);
  }
}

function hall(c, s, x, y, scale, isMine, badge) {
  const team = guildColors[s.guild] || guildColors[0];
  const roof = isMine ? mint : s.guild ? team : amber;
  const wall = s.works >= 2 ? "#b4bcd3" : "#ce9560";
  c.save();
  c.translate(x, y);
  c.scale(scale, scale);
  const r = (x, y, w, h, color) => box(c, color, x, y, w, h);
  r(-16, 5, 32, 5, "#0308179c");
  r(-12, 8, 24, 4, "#0308179c");
  r(-14, -3, 28, 12, ink);
  r(-12, -2, 24, 9, "#744836");
  r(-12, -1, 24, 2, wall);
  for (const dx of [-10, 7]) {
    r(dx, 2, 3, 4, ink);
    r(dx + 1, 2, 1, 3, "#ffd370");
  }
  r(-14, -5, 28, 3, ink);
  r(-11, -7, 22, 3, ink);
  r(-13, -4, 26, 2, roof);
  r(-10, -6, 20, 2, roof);
  if (s.works > 0) {
    r(-14, 8, 28, 4, ink);
    r(-12, 9, 24, 2, "#866659");
    for (let i = -10; i <= 10; i += 5) r(i, 9, 2, 2, "#ffbd60");
  }
  if (s.works >= 2) {
    r(-12, -11, 4, 7, ink);
    r(-11, -10, 2, 5, wall);
    r(-13, -12, 6, 2, wall);
  }
  if (s.works >= 3) {
    for (const dx of [-15, 12]) {
      r(dx - 1, -6, 5, 16, ink);
      r(dx, -6, 3, 15, "#889ab7");
      r(dx, -6, 1, 15, "#e4ebff");
      r(dx - 1, -8, 5, 3, "#a7b5ce");
    }
  }
  // A third worker opens a taller central tower.
  const top = s.depth >= 3 ? -13 : -9;
  r(-6, top, 12, 8 - top, ink);
  r(-4, top + 1, 8, 6 - top, wall);
  r(-3, 0, 6, 8, ink);
  r(-2, -1, 4, 1, ink);
  r(0, 2, 1, 5, "#9d5a33");
  r(-1, -5, 2, 3, "#ffe6a0");
  for (let j = 0; j < 4; j++) {
    const w = 7 - j * 2;
    r(-w - 1, top - 2 * j, 2 * w + 2, 3, ink);
    r(-w, top - 2 * j, w * 2, 2, roof);
  }
  r(-7, top + 1, 14, 1, "#ffffff7a");
  if (badge) {
    r(12, -21, 1, 18, ink);
    r(11, -21, 1, 18, "#f1b56c");
    c.drawImage(badge, 10, -22, 14, 14);
  }
  c.restore();
}

const signals = [
  null,
  ["#ff8ba5", [8, 8, 8, 8, 8, 0, 8]],        // request aid
  [mint, [8, 8, 8, 127, 8, 8, 8]],             // offer supplies
  [amber, [8, 28, 62, 127, 28, 28, 28]],       // rally
  ["#b69aff", [0, 54, 127, 127, 127, 54, 0]], // share plan
];

export function createMap(canvas) {
  const doc = canvas.ownerDocument;
  const screen = canvas.getContext("2d");
  const pixels = canvas.width;
  const layer = () => {
    const surface = doc.createElement("canvas");
    surface.width = surface.height = pixels;
    const c = surface.getContext("2d");
    c.imageSmoothingEnabled = false;
    return c;
  };
  const terrain = layer(), towns = layer();
  const badges = new Map(), sprites = new Map();
  const sparks = [], chimneys = [], beacons = [], trails = [];
  const quiet = matchMedia("(prefers-reduced-motion: reduce)");
  let timer, disposed = false, visible = true;
  let viewport, marker, cursorRadius, scale, width;

  function badge(n = 0) {
    if (!badges.has(n)) {
      const el = doc.createElement("canvas");
      crest(el, n);
      badges.set(n, el);
    }
    return badges.get(n);
  }

  function groundLayer(world, center, zoom) {
    const key = [world, center.x, center.y, zoom].join("/");
    if (viewport === key) return;
    viewport = key;
    sparks.length = 0;
    const tileSize = SECTOR * scale;
    const left = Math.round(pixels / 2 - center.x * scale);
    const top = Math.round(pixels / 2 - center.y * scale);
    const count = SIZE / SECTOR;
    const close = zoom >= 2;
    // Draw only the current window. Even at 16× there is no 12K texture.
    for (let y = Math.floor(-top / tileSize); top + y * tileSize < pixels; y++) {
      for (let x = Math.floor(-left / tileSize); left + x * tileSize < pixels; x++) {
        const sx = (x + count) % count, sy = (y + count) % count;
        const type = Math.min(3, (sx * 7 + sy * 11 + sx * sy + world) % 5);
        const seed = (Math.imul(sx + sy * count + world * 4096, 2654435761) >>> 0) >>> 8;
        const variant = seed % 8;
        const id = (close ? 32 : 0) + type * 8 + variant;
        if (!sprites.has(id)) sprites.set(id, tile(doc, type, variant, close));
        const u = left + x * tileSize, v = top + y * tileSize;
        terrain.drawImage(sprites.get(id), u, v, tileSize, tileSize);
        if (type !== 3 && (close || seed % 29 === 0)) {
          sparks.push({ x: u + tileSize / 2, y: v + tileSize / 2,
            type, seed, unit: Math.max(1, zoom / 4) });
        }
        if (zoom < 8 && sx % 8 === 0) box(terrain, "#9fc7ff23", u, v, 1, tileSize);
        if (zoom < 8 && sy % 8 === 0) box(terrain, "#9fc7ff23", u, v, tileSize, 1);
      }
    }
  }

  function compose({ data, mine, watching, zoom, center, cursor, landmarks = [] }) {
    scale = pixels * zoom / SIZE;
    width = pixels * zoom;
    const project = s => [
      Math.round(pixels / 2 + delta(s.x, center.x) * scale),
      Math.round(pixels / 2 + delta(s.y, center.y) * scale),
    ];
    groundLayer(data.world, center, zoom);
    marker = project(cursor);
    towns.clearRect(0, 0, pixels, pixels);
    chimneys.length = beacons.length = trails.length = 0;
    const watched = data.sites.find(s => s.id === watching);
    const centered = [mine, watched].some(s => s && s.x === cursor.x && s.y === cursor.y);
    cursorRadius = centered ? (zoom >= 8 ? 79 : 53) : 13;
    const offsets = [-width, 0, width];

    // Draw every visible part of a path crossing the torus seam. A solid
    // range box and lilac dots denote interaction, mint dashes denote travel.
    function path(origin, goal, color, trip) {
      if (!goal) return;
      const [px, py] = project(origin);
      const dx = delta(goal.x, origin.x) * scale, dy = delta(goal.y, origin.y) * scale;
      if (!dx && !dy) return;
      towns.save();
      towns.strokeStyle = color;
      towns.lineWidth = trip ? 3 : 2;
      towns.setLineDash(trip ? [8, 6] : [3, 6]);
      for (const i of offsets) for (const j of offsets) {
        const x = px + i, y = py + j;
        if (Math.max(x, x + dx) < 0 || Math.min(x, x + dx) >= pixels ||
            Math.max(y, y + dy) < 0 || Math.min(y, y + dy) >= pixels) continue;
        towns.beginPath();
        towns.moveTo(x, y);
        towns.lineTo(x + dx, y + dy);
        towns.stroke();
        trails.push({ x, y, dx, dy, color });
        if (trip) {
          const a = Math.round(x + dx), b = Math.round(y + dy);
          corners(towns, a, b, 12, ink, 10, 6);
          corners(towns, a, b, 11, mint, 8, 3);
          box(towns, mint, a - 2, b - 2, 4, 4);
        }
      }
      towns.restore();
    }

    if (mine) {
      const [x, y] = project(mine);
      const r = 128 * scale;
      for (const i of offsets) for (const j of offsets) {
        box(towns, "#80f1c609", x + i - r, y + j - r, 2 * r, 2 * r);
        towns.strokeStyle = "#80f1c68c";
        towns.lineWidth = 2;
        towns.strokeRect(x + i - r, y + j - r, 2 * r, 2 * r);
      }
      path(mine, { x: mine.tx, y: mine.ty }, mint, true);
      path(mine, data.sites.find(s => s.id === mine.link), "#c19dff", false);
    }
    if (watched && watched.id !== mine?.id)
      path(watched, data.sites.find(s => s.id === watched.link), "#d9bef6", false);

    // Bin overlapping overview markers. Focused and owned halls always
    // get their own sprite, even when another crew is on the same spot.
    const bins = new Map(), focused = [];
    const span = zoom >= 8 ? 84 : zoom >= 4 ? 38 : 13;
    for (const s of data.sites) {
      const [px, py] = project(s);
      const own = mine?.id === s.id, selected = s.id === watching;
      for (const i of offsets) {
        const x = px + i;
        if (x < -span || x > pixels + span) continue;
        for (const j of offsets) {
          const y = py + j;
          if (y < -span || y > pixels + span) continue;
          const item = { x, y, s, count: 1, selected, own };
          if (own || selected) {
            focused.push(item);
            continue;
          }
          const k = Math.floor(x / span) + ":" + Math.floor(y / span);
          const prev = bins.get(k);
          if (!prev) bins.set(k, item);
          else {
            prev.count++;
            // Prefer a live request over a silent neighbor.
            if (s.signal && !prev.s.signal) Object.assign(prev, { x, y, s });
          }
        }
      }
    }
    const ordered = [...bins.values(), ...focused.sort((a, b) => Number(a.selected) - Number(b.selected))];
    for (const { x, y, s, own, selected, count } of ordered) {
      const large = zoom >= 4 || own || selected;
      const unit = zoom >= 8 ? 2 : 1;
      const focus = own ? mint : amber;
      const color = s.guild ? guildColors[s.guild] : amber;
      if (large) {
        hall(towns, s, x, y, unit, own, badge(s.crest));
        if (s.works >= 2) chimneys.push({ x: x - 10 * unit, y: y - 12 * unit, unit, seed: s.id });
        if (selected || own) {
          const r = 25 * unit;
          corners(towns, x, y - 4 * unit, r + 1, ink, 13, 6);
          corners(towns, x, y - 4 * unit, r, focus, 10, 3);
          towns.font = "bold 17px monospace";
          towns.textAlign = "center";
          const label = "#" + s.id;
          const w = label.length * 11 + 8;
          const lx = Math.max(w/2, Math.min(pixels - w/2, x));
          const ly = y + r + 18 > pixels ? y - r - 20 : y + r + 6;
          box(towns, ink, Math.round(lx - w/2), ly - 9, w, 21);
          towns.fillStyle = focus;
          towns.fillText(label, lx, ly + 7);
        }
      } else {
        box(towns, ink, x - 6, y - 5, 12, 10);
        box(towns, ink, x - 3, y - 8, 6, 4);
        box(towns, color, x - 4, y - 3, 8, 6);
        box(towns, color, x - 1, y - 6, 2, 4);
        box(towns, ink, x - 1, y, 2, 3);
      }
      if (count > 1) {
        const u = x + (large ? 14 * unit : 4), v = y + (large ? 5 * unit : 0);
        const label = String(count);
        box(towns, ink, u - 1, v, label.length * 9 + 6, 17);
        towns.font = "bold 15px monospace";
        towns.textAlign = "left";
        towns.fillStyle = "#e3effc";
        towns.fillText(label, u + 2, v + 14);
      }
      const signal = signals[s.signal];
      if (signal && x >= 0 && x < pixels && y >= 0 && y < pixels) {
        const cy = Math.max(12, y - (large ? 26 * unit : 17));
        const cx = Math.min(pixels - 12, Math.max(12, x));
        box(towns, ink, cx - 10, cy - 10, 20, 20);
        box(towns, ink, cx - 3, cy + 10, 6, 3);
        glyph(towns, signal[1], cx - 7, cy - 7, 2, signal[0]);
        beacons.push({ x: cx, y: cy, color: signal[0] });
      }
    }
    // Numbered waypoint pennants. Wrap flags and their range circles
    // together at both seams, leaving the center of each tile clickable.
    for (const site of landmarks) {
      const [px, py] = project(site);
      const radius = Math.round(site.radius * scale);
      for (const dx of offsets) for (const dy of offsets) {
        const x = px + dx, y = py + dy;
        if (x < -radius-30 || y < -radius-30 || x > pixels+radius || y > pixels+radius+30) continue;
        towns.save();
        towns.strokeStyle = site.color;
        towns.lineWidth = 2;
        towns.setLineDash([6,4]);
        towns.strokeRect(x-radius,y-radius,radius*2,radius*2);
        towns.restore();
        box(towns, ink, x-2, y-29, 5, 30);
        box(towns, site.color, x, y-27, 2, 28);
        box(towns, ink, x-2, y-30, 26, 22);
        box(towns, site.color, x, y-28, 22, 18);
        box(towns, ink, x+20, y-12, 4, 4);
        towns.font = "bold 15px monospace";
        towns.textAlign = "center";
        towns.fillStyle = ink;
        towns.fillText(String(site.number), x+11, y-14);
      }
    }
  }

  function paint() {
    clearTimeout(timer);
    if (disposed || doc.hidden || !visible || !marker) return;
    const t = quiet.matches ? 0 : Math.floor(performance.now() / 150);
    screen.drawImage(terrain.canvas, 0, 0);
    for (const { x, y, type, seed, unit } of sparks) {
      const age = (t + seed) % 16;
      if (age > 8) continue;
      const lit = ground[type][4];
      if (type === 0) {
        const w = (1 + Math.min(age, 8 - age)) * unit;
        box(screen, lit, x - w, y + (age - 4) * unit, w * 2, unit);
      } else if (type === 1) {
        const r = (age === 4 ? 3 : 1) * unit;
        box(screen, lit, x - r, y, r * 2, unit);
        box(screen, lit, x, y - r, unit, r * 2);
      } else {
        box(screen, lit, x + ((age + seed) % 3) * unit, y - age * unit, unit * 2, unit * 2);
      }
    }
    screen.drawImage(towns.canvas, 0, 0);
    for (const { x, y, unit, seed } of chimneys) {
      for (const age of [(t + seed) % 12, (t + seed + 6) % 12]) {
        box(screen, age > 5 ? "#dfedf340" : "#dfedf38c",
          x + Math.floor(age / 3) * unit, y - age * 2 * unit, 3 * unit, 3 * unit);
      }
    }
    for (const { x, y, dx, dy, color } of trails) {
      const f = (t % 32) / 32;
      box(screen, color, Math.round(x + dx * f) - 3, Math.round(y + dy * f) - 3, 6, 6);
    }
    for (const { x, y, color } of beacons) {
      corners(screen, x, y, 11 + Math.floor(t / 4) % 2, color, 6, 2);
    }
    const arm = cursorRadius + Math.floor(t / 4) % 2;
    for (const x of [marker[0] - width, marker[0], marker[0] + width]) {
      for (const y of [marker[1] - width, marker[1], marker[1] + width]) {
        if (x < -arm || y < -arm || x > pixels + arm || y > pixels + arm) continue;
        for (const sign of [-1, 1]) {
          box(screen, ink, x + sign * arm - 6, y - 3, 12, 6);
          box(screen, ink, x - 3, y + sign * arm - 6, 6, 12);
          box(screen, "#fff3cf", x + sign * arm - 4, y - 1, 8, 2);
          box(screen, "#fff3cf", x - 1, y + sign * arm - 4, 2, 8);
        }
      }
    }
    if (!quiet.matches) timer = setTimeout(paint, 150);
  }

  const observer = typeof IntersectionObserver === "function" ? new IntersectionObserver(entries => {
    visible = entries[entries.length - 1].isIntersecting;
    paint();
  }) : null;
  observer?.observe(canvas);
  doc.addEventListener("visibilitychange", paint);
  quiet.addEventListener("change", paint);
  return {
    draw(state) {
      if (disposed || !state.data) return;
      compose(state);
      paint();
    },
    destroy() {
      disposed = true;
      clearTimeout(timer);
      observer?.disconnect();
      quiet.removeEventListener("change", paint);
      doc.removeEventListener("visibilitychange", paint);
    },
  };
}
