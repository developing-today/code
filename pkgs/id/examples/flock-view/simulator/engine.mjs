// Physics is in world units and seconds. Rendering scale and wall time never
// enter the integrator. A checkpoint needs just config, data, tick and target.
// ABI boundary: pure JS browser physics simulator; invokes no Wasm guest
// exports from ../../roc-world/ABI.md (`plaza_*`, v1), ../../roc-web-wasm/ABI.md
// (`web_*`, v1), or ../../roc-stdio/platform.roc.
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


// Flock steering expresses intent. One shared reservation grid then gives
// every body a footprint in the same airspace, regardless of flock or color.
// Scale in world units only, never from viewport size or rendering fidelity.
export function bodyDiameter(n) {
  return Math.min(15, 216 / Math.sqrt(n));
}

let grid;
function reservations(flocks) {
  let n = 0;
  for (const f of flocks) n += f.config.count;
  const d = bodyDiameter(n);
  const cell = Math.max(1.5, d + .001);
  const stride = Math.floor(WIDTH / cell) + 3;
  const size = stride * (Math.floor(HEIGHT / cell) + 3);
  if (!grid || grid.x.length <= n || grid.head.length < size) {
    grid = {
      head: new Int32Array(size), next: new Int32Array(n + 1),
      x: new Float32Array(n + 1), y: new Float32Array(n + 1),
      vx: new Float32Array(n + 1), vy: new Float32Array(n + 1),
      ax: new Float32Array(n + 1), ay: new Float32Array(n + 1),
      owner: new Uint8Array(n + 1), parent: new Int32Array(n + 1),
      start: new Int32Array(MAX_FLOCKS),
    };
  } else grid.head.fill(0, 0, size);
  const {head, next, x, y} = grid;
  const key = (u,v) => 1 + Math.floor(u / cell) + stride * (1 + Math.floor(v / cell));
  function place(i,u,v) {
    x[i] = u;
    y[i] = v;
    const k = key(u,v);
    next[i] = head[k];
    head[k] = i;
  }
  function move(i,u,v) {
    const k = key(x[i], y[i]);
    if (k === key(u,v)) { x[i] = u; y[i] = v; return; }
    if (head[k] === i) head[k] = next[i];
    else {
      let j = head[k];
      while (next[j] !== i) j = next[j];
      next[j] = next[i];
    }
    place(i,u,v);
  }
  // At high population the minimum cell is wider than a body. In that
  // case, visit only buckets intersecting the candidate disk's bounds.
  // Padding preserves the existing order and covers boundary rounding.
  const compact = d * 1.5 < cell;
  const reach = d + 1e-6;
  const d2 = d*d;
  function blocker(i,u,v) {
    const k = key(u,v);
    let from = k - stride, to = k + stride, left = -1, right = 1;
    if (compact) {
      const col = Math.floor(u / cell), row = Math.floor(v / cell);
      if (Math.floor((v - reach) / cell) === row) from = k;
      if (Math.floor((v + reach) / cell) === row) to = k;
      if (Math.floor((u - reach) / cell) === col) left = 0;
      if (Math.floor((u + reach) / cell) === col) right = 0;
    }
    for (let row = from; row <= to; row += stride) {
      for (let b = row + left; b <= row + right; b++) {
        for (let j = head[b]; j; j = next[j]) {
          if (i === j) continue;
          const dx = x[j] - u, dy = y[j] - v;
          if (dx*dx + dy*dy < d2) return j;
        }
      }
    }
    return 0;
  }
  return {d, x, y, place, move, blocker, cell, stride};
}

// Repair overlaps once on spawn, population edits and legacy imports. Keep
// unaffected flocks first, and try short offsets before wider displacements.
// For pathological stacks each occupied point can block at most one fallback
// slot (spacing > 2d). There are more slots than birds even at the limit.
export function settleScene(flocks, edited = null) {
  const {d, place, blocker} = reservations(flocks);
  const spacing = 2.1 * d, columns = Math.floor(WIDTH / spacing);
  let cursor = 0, i = 0;
  const order = edited ? [...flocks.filter(f => f !== edited), edited] : flocks;
  for (const f of order) {
    const a = f.data;
    for (let k = 0; k < a.length; k += 4) {
      let u = a[k], v = a[k+1];
      const phase = mix(++i ^ f.config.seed);
      let probe = 0;
      while (blocker(0,u,v)) {
        if (probe < 18) {
          const angle = (phase + probe * 391) & 1023;
          // Last probes spread even coincident birds around their own start.
          const r = probe < 9 ? d*(1.01 + probe*.32) :
            d * Math.sqrt(i) * (.6 + (mix(phase + probe) & 1023)/700);
          u = Math.fround(Math.abs(a[k] + r * wave[angle]));
          v = Math.fround(Math.abs(a[k+1] + r * wave[(angle+256)&1023]));
          if (u > WIDTH) u = Math.fround(2*WIDTH-u);
          if (v > HEIGHT) v = Math.fround(2*HEIGHT-v);
          probe++;
        } else {
          u = Math.fround((cursor % columns + .5) * spacing);
          v = Math.fround((Math.floor(cursor / columns) + .5) * spacing);
          cursor++;
        }
      }
      place(i,u,v);
      a[k] = u;
      a[k+1] = v;
    }
  }
}

// A shared velocity snapshot keeps the response reciprocal across flocks.
// Look ahead several body lengths, with a shorter horizon in very dense
// point clouds. A pair contributes once, before either position moves.
function anticipate(flocks, n, d, cell, stride) {
  if (n < 2) return;
  const {x,y,head,next,vx,vy,ax,ay} = grid;
  const reach = d * (n <= 4096 ? 5.5 : n <= 22000 ? 3.5 : 2.1);
  const radius2 = reach * reach, comfort = 1.65 * d;
  const columns = Math.floor(WIDTH / cell), rows = Math.floor(HEIGHT / cell);
  ax.fill(0,0,n+1);
  ay.fill(0,0,n+1);
  let i = 0;
  for (const f of flocks) {
    const a = f.data;
    for (let k=0; k<a.length; k+=4) {
      vx[++i] = a[k+2];
      vy[i] = a[k+3];
    }
  }
  for (i=1; i<=n; i++) {
    const left = Math.max(0,Math.floor((x[i]-reach)/cell));
    const right = Math.min(columns,Math.floor((x[i]+reach)/cell));
    const bottom = Math.min(rows,Math.floor((y[i]+reach)/cell));
    for (let row=Math.max(0,Math.floor((y[i]-reach)/cell)); row<=bottom; row++) {
      const base = 1 + (row+1)*stride;
      for (let b=base+left; b<=base+right; b++) {
        for (let j=head[b]; j; j=next[j]) {
          if (j <= i) continue;
          const dx = x[j]-x[i], dy = y[j]-y[i];
          const r2 = dx*dx + dy*dy;
          if (r2 >= radius2 || r2 === 0) continue;
          const ux = vx[i]-vx[j], uy = vy[i]-vy[j];
          const closing = dx*ux+dy*uy;
          let tx=0, ty=0;
          if (closing > 0) {
            const vv = ux*ux + uy*uy;
            const t = closing/vv;
            if (t < .42) {
              const speed = Math.sqrt(vv);
              // Signed miss distance at closest approach. Keep the side
              // already opening up, yielding right for an exact head-on.
              const miss = (ux*dy-uy*dx)/speed;
              if (Math.abs(miss) < comfort) {
                const urgency = (1-t/.42)*(1-Math.abs(miss)/comfort);
                const bank = (miss > 0 ? -1 : 1)*urgency*.145;
                tx -= uy*bank;
                ty += ux*bank;
              }
            }
          }
          if (r2 < comfort*comfort) {
            // Make breathing room even for parallel neighbors. Damp only
            // inward relative speed so a separating pair can coast away.
            const r = Math.sqrt(r2);
            const push = (1-r/comfort)*(15 + .21*Math.max(0,closing/r))/r;
            tx -= dx*push;
            ty -= dy*push;
          }
          ax[i]+=tx; ay[i]+=ty;
          ax[j]-=tx; ay[j]-=ty;
        }
      }
    }
  }
  i=0;
  for (const f of flocks) {
    const a=f.data, limit=f.config.speed*.11, max=f.config.speed*1.35;
    for (let k=0; k<a.length; k+=4) {
      i++;
      if (!ax[i] && !ay[i]) continue;
      const gain = Math.min(1,limit/Math.sqrt(ax[i]*ax[i]+ay[i]*ay[i]));
      const u=vx[i]+gain*ax[i], v=vy[i]+gain*ay[i];
      // Prefer changing heading to losing lift in a crossing. Preserve
      // part of the requested speed while retaining room to brake.
      const wanted=Math.sqrt(vx[i]*vx[i]+vy[i]*vy[i]);
      const steered=Math.sqrt(u*u+v*v);
      const cap=steered>0 ? Math.min(max,steered+.46*(wanted-steered))/steered : 1;
      const px=x[i]+u*cap*DT, py=y[i]+v*cap*DT;
      if (px<0 || px>WIDTH || py<0 || py>HEIGHT) continue;
      a[k]=px; a[k+1]=py; a[k+2]=u*cap; a[k+3]=v*cap;
    }
  }
}

// Reserve every old position before integrating. A bird may use its ideal
// step, slide along a neighbor, or keep its own protected position. Every
// accepted point is checked at Float32 precision. Even an entirely jammed
// bird therefore has a legal fallback. No history outside a save is needed.
export function stepScene(flocks) {
  const {d, x, y, place, move, blocker, cell, stride} = reservations(flocks);
  const {owner, parent, start} = grid;
  let n = 0;
  for (let index = 0; index < flocks.length; index++) {
    const f = flocks[index], a = f.data;
    start[index] = n + 1;
    for (let k = 0; k < a.length; k += 4) {
      place(++n,a[k],a[k+1]);
      owner[n] = index;
    }
    stepFlock(f);
  }
  anticipate(flocks,n,d,cell,stride);

  // A leader's old position is only a temporary obstacle. Resolve the bird
  // ahead first, then check the follower against the space it actually left.
  // The iterative stack handles long queues without recursion. Zero means
  // unvisited, -1 is a stack root and -2 marks a committed position. Cycles
  // use the protected positions below rather than trusting uncommitted moves.
  parent.fill(0, 0, n + 1);
  for (let first = 1; first <= n; first++) {
    if (parent[first]) continue;
    parent[first] = -1;
    let i = first;
    while (i > 0) {
      const index = owner[i], a = flocks[index].data;
      const k = 4 * (i - start[index]);
      let u = a[k], v = a[k+1];
      const j = blocker(i,u,v);
      if (j && !parent[j]) {
        parent[j] = i;
        i = j;
        continue;
      }
      if (j) {
        const dx = u - x[i], dy = v - y[i];
        const nx = x[i] - x[j], ny = y[i] - y[j];
        const length = Math.max(d, Math.sqrt(nx*nx + ny*ny));
        // Project the desired velocity onto the tangent. Opposing birds
        // both keep right for a head-on encounter. Try the other side if
        // the preferred lane is occupied, then brake without teleporting.
        const along = (dy*nx - dx*ny) / length;
        const speed = Math.sqrt(dx*dx + dy*dy);
        // Use most of the safe forward gap while leaving a little room to
        // turn next tick. Round and check each candidate as it will be saved.
        const advance = Math.min(Math.max(0, (length - d)*.8 - .0002), speed);
        const lateral = Math.sqrt(Math.max(0, speed*speed - advance*advance));
        const slide = (along <= 0 ? -1 : 1) * Math.min(lateral, Math.max(Math.abs(along), lateral*.65));
        let accepted = false;
        // Try both sides while advancing, then a tangent at full and
        // reduced speed. A half step can still fit in a narrow queue.
        for (let trial = 0; trial < 7; trial++) {
          if (trial === 6) {
            u = Math.fround(x[i] + dx*.5);
            v = Math.fround(y[i] + dy*.5);
          } else {
            const t = (trial % 2 ? -slide : slide) * (trial < 4 ? 1 : .45) / length;
            const inward = trial < 2 ? advance / length : 0;
            u = Math.fround(x[i] - nx*inward - ny*t);
            v = Math.fround(y[i] - ny*inward + nx*t);
          }
          if (u >= 0 && u <= WIDTH && v >= 0 && v <= HEIGHT && !blocker(i,u,v)) {
            accepted = true;
            break;
          }
        }
        if (!accepted) { u = x[i]; v = y[i]; }
        a[k] = u;
        a[k+1] = v;
        a[k+2] = (u-x[i]) / DT;
        a[k+3] = (v-y[i]) / DT;
      }
      move(i,u,v);
      const previous = parent[i];
      parent[i] = -2;
      i = previous;
    }
  }
}
