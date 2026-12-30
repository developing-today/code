// Browser reference for ../flock-lab/src/model.rs. Keep tick math integral.
// Only initialization uses BigInt, to reproduce the native SplitMix64 sequence.
// Parses `FLOCK1` steering rows emitted by `flock-roc`; invokes no Wasm32 ABI
// exports (`../roc-web-wasm/ABI.md`, `../roc-world/ABI.md`) or stdio callbacks
// (`../roc-stdio/platform.roc`) directly.
function splitMix64(seed) {
  const wrap = n => BigInt.asUintN(64, n);
  return n => {
    seed = wrap(seed + 0x9e3779b97f4a7c15n);
    const x = wrap((seed ^ (seed >> 30n)) * 0xbf58476d1ce4e5b9n);
    const y = wrap((x ^ (x >> 27n)) * 0x94d049bb133111ebn);
    return Number((y ^ (y >> 31n)) % BigInt(n));
  };
}

export function parseRow(line, tick) {
  const invalid = () => new Error("Invalid Roc steering row for tick " + tick);
  if (line.length > 96 || !/^FLOCK1 \d+ \d+ \d+ \d+ -?\d+ -?\d+$/.test(line)) throw invalid();
  const [stamp, cohesion, alignment, separation, windX, windY] = line.split(" ").slice(1).map(Number);
  if (stamp !== (tick >>> 0) || Math.max(cohesion, alignment, separation) > 16 ||
      Math.max(Math.abs(windX), Math.abs(windY)) > 8) throw invalid();
  return { cohesion, alignment, separation, windX, windY };
}

const CELL = 256;
const clamp = (n, max) => Math.max(-max, Math.min(max, n));

function steer(rule, local, velocity, center, mean, near, wind) {
  const force = (center - local) * rule.cohesion +
    (mean - velocity) * rule.alignment * 8 + (local - near) * rule.separation * 4;
  return clamp(velocity + clamp(Math.trunc(force / 512), 6) + wind, 40);
}

export class Flock {
  constructor(count, seed = 7n) {
    if (!Number.isInteger(count) || count < 1 || count > 50000) throw new RangeError("Invalid bird count");
    this.width = Math.max(3, Math.floor(Math.sqrt((count - 1) / 4))) + 1;
    this.side = this.width * CELL;
    const array = () => new Int32Array(this.width * this.width);
    this.n = array();
    this.x = array();
    this.y = array();
    this.vx = array();
    this.vy = array();
    this.centerX = array();
    this.centerY = array();
    this.meanX = array();
    this.meanY = array();
    this.positions = new Int32Array(count * 2);
    this.velocities = new Int32Array(count * 2);
    const draw = splitMix64(seed);
    for (let i = 0; i < count * 2; i += 2) {
      this.positions[i] = draw(this.side);
      this.positions[i + 1] = draw(this.side);
      this.velocities[i] = draw(41) - 20;
      this.velocities[i + 1] = draw(41) - 20;
    }
  }

  // Match flock-lab/src/feedback.rs. Read completed positions rather than
  // reusing the previous step's cell moments. All sums fit exactly in Number.
  observation(stamp) {
    const { positions: p, velocities: v, n, width } = this;
    n.fill(0);
    let occupied = 0, peak = 0, pairs = 0, vx = 0, vy = 0;
    for (let i = 0; i < p.length; i += 2) {
      const c = Math.floor(p[i + 1] / CELL) * width + Math.floor(p[i] / CELL);
      if (n[c] === 0) occupied++;
      pairs += n[c];
      peak = Math.max(peak, ++n[c]);
      vx += v[i];
      vy += v[i + 1];
    }
    return ["observe", stamp, p.length / 2, occupied, peak, pairs, vx, vy].join(":");
  }

  step(rule) {
    const { width: w, side, positions: p, velocities: v, n, x, y, vx, vy,
      centerX, centerY, meanX, meanY } = this;
    for (const a of [n, x, y, vx, vy]) a.fill(0);
    for (let i = 0; i < p.length; i += 2) {
      const c = Math.floor(p[i + 1] / CELL) * w + Math.floor(p[i] / CELL);
      n[c]++;
      x[c] += p[i] % CELL;
      y[c] += p[i + 1] % CELL;
      vx[c] += v[i];
      vy[c] += v[i + 1];
    }
    // Resolve all neighborhoods from the previous frame before moving any bird.
    // Int32Array stores truncate toward zero, just like Rust integer division.
    for (let c = 0; c < n.length; c++) {
      if (!n[c]) continue;
      const row = Math.floor(c / w), col = c % w;
      let total = 0, sx = 0, sy = 0, svx = 0, svy = 0;
      for (let dy = -1; dy <= 1; dy++) {
        const base = ((row + dy + w) % w) * w;
        for (let dx = -1; dx <= 1; dx++) {
          const j = base + ((col + dx + w) % w);
          total += n[j];
          sx += x[j] + dx * CELL * n[j];
          sy += y[j] + dy * CELL * n[j];
          svx += vx[j];
          svy += vy[j];
        }
      }
      centerX[c] = sx / total;
      centerY[c] = sy / total;
      meanX[c] = svx / total;
      meanY[c] = svy / total;
    }
    for (let i = 0; i < p.length; i += 2) {
      const c = Math.floor(p[i + 1] / CELL) * w + Math.floor(p[i] / CELL);
      // For a single occupant the cell center equals the local position.
      v[i] = steer(rule, p[i] % CELL, v[i], centerX[c], meanX[c], Math.trunc(x[c] / n[c]), rule.windX);
      v[i + 1] = steer(rule, p[i + 1] % CELL, v[i + 1], centerY[c], meanY[c], Math.trunc(y[c] / n[c]), rule.windY);
      p[i] = (p[i] + v[i] + side) % side;
      p[i + 1] = (p[i + 1] + v[i + 1] + side) % side;
    }
  }
}

// A fixed-size ring keeps exports and trails bounded, even in a long flight.
export class History {
  constructor(flock) {
    this.side = flock.side;
    this.frames = Array.from({ length: 120 }, () => new Int32Array(flock.positions.length));
    this.tick = 0;
  }

  add(positions) {
    this.frames[this.tick++ % this.frames.length].set(positions);
  }

  get length() {
    return Math.min(this.tick, this.frames.length);
  }

  previous(age) {
    return this.frames[(this.tick - 1 - age) % this.frames.length];
  }

  recording() {
    if (!this.tick) throw new Error("Step the flock before recording.");
    const header = new DataView(new ArrayBuffer(20));
    new Uint8Array(header.buffer).set(new TextEncoder().encode("IDFLOCK1"));
    header.setUint32(8, this.frames[0].length / 2, true);
    header.setUint32(12, this.length, true);
    header.setUint32(16, this.side, true);
    const little = new Uint8Array(new Uint16Array([1]).buffer)[0] === 1;
    const parts = [header.buffer];
    for (let i = this.length - 1; i >= 0; i--) {
      const frame = this.previous(i);
      if (little) parts.push(frame);
      else {
        const copy = new DataView(new ArrayBuffer(frame.byteLength));
        frame.forEach((value, index) => copy.setInt32(index * 4, value, true));
        parts.push(copy.buffer);
      }
    }
    return new Blob(parts, { type: "application/octet-stream" });
  }
}
