// Physics is in world units and seconds. Rendering scale and wall time never
// enter the integrator. A checkpoint needs just config, data, tick and target.
export const WIDTH = 1200, HEIGHT = 750;
export const MAX_BIRDS = 1_000_000, MAX_FLOCKS = 32, MAX_CENTERS = 32;
const DT = 1 / 60;

function check(ok, field) {
  if (!ok) throw new RangeError("Invalid flock " + field);
}

function range(v, min, max, field) {
  check(Number.isFinite(v) && v >= min && v <= max, field);
}

function point(p, field) {
  range(p?.x, 0, WIDTH, field + " X");
  range(p?.y, 0, HEIGHT, field + " Y");
}

export function validateConfig(c) {
  check(typeof c?.name === "string" && c.name.length <= 32, "name");
  check(typeof c.color === "string" && /^#[0-9a-f]{6}$/i.test(c.color), "color");
  check(Number.isInteger(c.count) && c.count >= 1 && c.count <= MAX_BIRDS, "count");
  check(Number.isInteger(c.seed) && c.seed >= 0 && c.seed <= 0xffffffff, "seed");
  point(c.start, "start");
  range(c.spread, 5, 250, "spread");
  check(Array.isArray(c.centers) && c.centers.length >= 1 && c.centers.length <= MAX_CENTERS, "centers");
  for (const p of c.centers) point(p, "center");
  check(c.mode === "route" || c.mode === "orbit" || c.mode === "split", "mode");
  range(c.speed, 20, 300, "speed");
  range(c.radius, 10, 200, "radius");
  for (const key of ["pull", "cohesion", "alignment", "separation"]) range(c[key], 0, 2, key);
  return c;
}

// Stable identities let a flock grow without respawning its existing birds.
const wave = Float32Array.from({length: 1024}, (_, i) => Math.sin(i * Math.PI / 512));
function mix(x) {
  x = Math.imul(x ^ (x >>> 16), 0x7feb352d);
  x = Math.imul(x ^ (x >>> 15), 0x846ca68b);
  return (x ^ (x >>> 16)) >>> 0;
}

function spawn(data, first, config, target) {
  const {start, spread, centers, seed, mode, speed} = config;
  for (let i = first; i < data.length / 4; i++) {
    const hash = mix(Math.imul(i + 1, 0x9e3779b1) ^ seed);
    const angle = hash & 1023;
    const distance = spread * Math.sqrt((hash >>> 10) / 4194304);
    // Fold the disk at borders instead of stacking birds on an edge.
    let x = Math.abs(start.x + wave[angle] * distance);
    let y = Math.abs(start.y + wave[(angle + 256) & 1023] * distance);
    if (x > WIDTH) x = 2 * WIDTH - x;
    if (y > HEIGHT) y = 2 * HEIGHT - y;
    const center = centers[mode === "route" ? target : i % centers.length];
    const dx = center.x - x, dy = center.y - y;
    const scale = 1 / Math.sqrt(1 + dx * dx + dy * dy);
    const heading = mix(hash) & 1023;
    const vx = dx * scale + 0.52 * wave[heading];
    const vy = dy * scale + 0.52 * wave[(heading + 256) & 1023];
    const gain = speed / Math.sqrt(0.01 + vx * vx + vy * vy);
    data[4 * i] = x;
    data[4 * i + 1] = y;
    data[4 * i + 2] = vx * gain;
    data[4 * i + 3] = vy * gain;
  }
}

export function createFlock(config) {
  validateConfig(config);
  const data = new Float32Array(4 * config.count);
  spawn(data, 0, config, 0);
  return {config, data, tick: 0, target: 0};
}

export function resetFlock(flock) {
  const c = validateConfig(flock.config);
  if (flock.data.length !== 4 * c.count) flock.data = new Float32Array(4 * c.count);
  flock.tick = flock.target = 0;
  spawn(flock.data, 0, c, 0);
  return flock;
}

export function resizeFlock(flock, count) {
  const c = validateConfig({...flock.config, count});
  const target = flock.target < c.centers.length ? flock.target : 0;
  if (4 * count !== flock.data.length) {
    const next = new Float32Array(4 * count);
    next.set(flock.data.subarray(0, next.length));
    spawn(next, flock.data.length / 4, c, target);
    flock.data = next;
  }
  flock.target = target;
  flock.config.count = count;
  return flock;
}

// One scratch grid per JS realm, shared across sequential flock steps. The
// extra ring of empty cells makes the neighborhood sum branch-free at edges.
// Only occupied cells are cleared. Even a million birds in one bin require
// two linear passes, with no per-bird objects, lists or neighbor scans.
const CELL = 16;
const STRIDE = Math.ceil(WIDTH / CELL) + 3;
const SIZE = STRIDE * (Math.ceil(HEIGHT / CELL) + 3);
const used = new Uint16Array(SIZE), count = new Uint32Array(SIZE);
const field = () => new Float64Array(SIZE);
const sumX = field(), sumY = field(), sumVX = field(), sumVY = field();
const meanX = field(), meanY = field(), meanVX = field(), meanVY = field();
const avoidX = field(), avoidY = field();

// Assemble the spatial field before updating any positions. The full 3x3
// neighborhood sets direction and cohesion. The smaller occupied cell sets
// short-range separation, with no self force on single occupants.
function neighborhoods(length) {
  for (let i = 0; i < length; i++) {
    const c = used[i];
    let n = 0, x = 0, y = 0, vx = 0, vy = 0;
    for (let row = c - STRIDE; row <= c + STRIDE; row += STRIDE) {
      for (let k = row - 1; k <= row + 1; k++) {
        n += count[k];
        x += sumX[k];
        y += sumY[k];
        vx += sumVX[k];
        vy += sumVY[k];
      }
    }
    meanX[c] = x / n;
    meanY[c] = y / n;
    meanVX[c] = vx / n;
    meanVY[c] = vy / n;
    avoidX[c] = sumX[c] / count[c];
    avoidY[c] = sumY[c] / count[c];
  }
}

export function stepFlock(flock) {
  const {config, data, tick} = flock;
  const {speed, radius, mode, centers, seed} = config;
  // Shift the sampling grid by a reproducible sub-cell offset each tick so
  // a dense flock cannot lock to the screen's horizontal and vertical axes.
  const ox = ((tick * 13) & 31) * 0.5, oy = ((tick * 23) & 31) * 0.5;
  let cells = 0, totalX = 0, totalY = 0;
  for (let i = 0; i < data.length; i += 4) {
    const x = data[i], y = data[i + 1];
    const cell = 1 + (((x + ox) / CELL) | 0) + STRIDE * (1 + (((y + oy) / CELL) | 0));
    if (!count[cell]++) used[cells++] = cell;
    sumX[cell] += x;
    sumY[cell] += y;
    sumVX[cell] += data[i + 2];
    sumVY[cell] += data[i + 3];
    totalX += x;
    totalY += y;
  }
  neighborhoods(cells);

  const route = mode === "route" && centers.length > 1;
  const orbit = mode === "orbit";
  let target = route && flock.target < centers.length ? flock.target : 0;
  if (route) {
    const dx = totalX / config.count - centers[target].x;
    const dy = totalY / config.count - centers[target].y;
    if (dx * dx + dy * dy <= radius * radius) target = (target + 1) % centers.length;
  }
  flock.target = target;
  const align = config.alignment * 0.052;
  const gather = config.cohesion * speed * 0.018 / CELL;
  const repel = config.separation * speed * 0.093 / CELL;
  const turn = Math.min(0.8, config.pull * (0.046 + 0.00025 * speed + 0.8 * speed * DT / radius));
  // A circular course needs inward acceleration in addition to a tangent.
  // Compensate for velocity lag, especially in tight, fast turns.
  const bank = Math.min(1, (1 / Math.max(turn, 0.01) - 0.5) * speed * DT / radius);
  const maxSpeed = 1.35 * speed;
  const margin = Math.max(6, speed * 0.16);
  let group = 0;
  for (let i = 0; i < data.length; i += 4) {
    let x = data[i], y = data[i + 1], vx = data[i + 2], vy = data[i + 3];
    const cell = 1 + (((x + ox) / CELL) | 0) + STRIDE * (1 + (((y + oy) / CELL) | 0));
    const p = centers[route ? target : group];
    if (++group === centers.length) group = 0;
    const hash = Math.imul((i >>> 2) ^ seed, 0x9e3779b1);
    const phase = hash >>> 22;
    const cruise = speed * (0.90 + 0.20 * ((hash >>> 8) & 1023) / 1024);
    const sway = wave[(phase + 3 * tick) & 1023];
    let dx = p.x - x, dy = p.y - y;
    if (route) {
      // Each bird has a place in the formation. The centroid, not a lone
      // scout, advances the route for the entire flock.
      dx += radius * 0.38 * wave[phase];
      dy += radius * 0.38 * wave[hash & 1023];
    } else {
      // Orbit holds a ring. Split and a single waypoint allow birds to
      // wheel on a looser set of paths while waiting for the next edit.
      const r = orbit ? radius : radius * (0.67 + 0.26 * wave[(phase + tick) & 1023]);
      const radial = 1.6 * ((dx * dx + dy * dy) / (r * r) - 1) + bank;
      const toX = dx;
      dx = dx * radial + dy;
      dy = dy * radial - toX;
    }
    const gain = cruise / Math.sqrt(0.01 + dx * dx + dy * dy);
    const drift = turn * (orbit ? 0.035 : 0.16) * sway;
    const ax = (dx * gain - vx) * turn - vy * drift
      + (meanVX[cell] - vx) * align + (meanX[cell] - x) * gather + (x - avoidX[cell]) * repel;
    const ay = (dy * gain - vy) * turn + vx * drift
      + (meanVY[cell] - vy) * align + (meanY[cell] - y) * gather + (y - avoidY[cell]) * repel;
    vx += ax;
    vy += ay;
    const speed2 = vx * vx + vy * vy;
    if (speed2 > maxSpeed * maxSpeed) {
      const limit = maxSpeed / Math.sqrt(speed2);
      vx *= limit;
      vy *= limit;
    }
    // Buffer the walls before reflecting the remaining outward component.
    if (x < margin && vx < 0) vx *= 0.8 + 0.2 * x / margin;
    if (x > WIDTH - margin && vx > 0) vx *= 0.8 + 0.2 * (WIDTH - x) / margin;
    if (y < margin && vy < 0) vy *= 0.8 + 0.2 * y / margin;
    if (y > HEIGHT - margin && vy > 0) vy *= 0.8 + 0.2 * (HEIGHT - y) / margin;
    x += vx * DT;
    y += vy * DT;
    if (x < 0 || x > WIDTH) { x = x < 0 ? -x : 2 * WIDTH - x; vx = -vx; }
    if (y < 0 || y > HEIGHT) { y = y < 0 ? -y : 2 * HEIGHT - y; vy = -vy; }
    data[i] = x;
    data[i + 1] = y;
    data[i + 2] = vx;
    data[i + 3] = vy;
  }
  for (let i = 0; i < cells; i++) {
    const cell = used[i];
    count[cell] = sumX[cell] = sumY[cell] = sumVX[cell] = sumVY[cell] = 0;
  }
  flock.tick++;
  return flock;
}
