// Two dispatches with one stable index per bird and two storage bindings.
// Workgroup size is a pipeline constant so both passes use the same width.
// WGSL compute shader consumed by `probe.mjs`; invokes no Wasm guest ABI
// exports (see `../../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).
export const shader = `
struct Cell {
  n: atomic<i32>,
  x: atomic<i32>,
  y: atomic<i32>,
  vx: atomic<i32>,
  vy: atomic<i32>,
}
struct Rule {
  width: i32,
  cohesion: i32,
  alignment: i32,
  separation: i32,
  wind: vec2i,
}
@group(0) @binding(0) var<storage, read_write> birds: array<vec4i>;
@group(0) @binding(1) var<storage, read_write> grid: array<Cell>;
@group(0) @binding(2) var<uniform> rule: Rule;
override lanes: u32;

fn cell(pos: vec2i) -> i32 {
  return pos.y * rule.width + pos.x;
}

@compute @workgroup_size(lanes)
fn accumulate(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= arrayLength(&birds)) { return; }
  let b = birds[id.x];
  let c = cell(b.xy / vec2i(256));
  atomicAdd(&grid[c].n, 1);
  atomicAdd(&grid[c].x, b.x % 256);
  atomicAdd(&grid[c].y, b.y % 256);
  atomicAdd(&grid[c].vx, b.z);
  atomicAdd(&grid[c].vy, b.w);
}

fn sum(c: i32) -> vec2i {
  return vec2i(atomicLoad(&grid[c].x), atomicLoad(&grid[c].y));
}

@compute @workgroup_size(lanes)
fn advance(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= arrayLength(&birds)) { return; }
  let b = birds[id.x];
  let home = b.xy / vec2i(256);
  let localPos = b.xy % vec2i(256);
  let c = cell(home);
  var n = 0;
  var pos = vec2i(0);
  var vel = vec2i(0);
  for (var y = -1; y <= 1; y++) {
    for (var x = -1; x <= 1; x++) {
      let shift = vec2i(x, y);
      let w = vec2i(rule.width);
      let j = cell((home + shift + w) % w);
      let count = atomicLoad(&grid[j].n);
      n += count;
      pos += sum(j) + shift * (256 * count);
      vel += vec2i(atomicLoad(&grid[j].vx), atomicLoad(&grid[j].vy));
    }
  }
  let nearPos = sum(c) / vec2i(atomicLoad(&grid[c].n));
  let force = (pos / vec2i(n) - localPos) * rule.cohesion
    + (vel / vec2i(n) - b.zw) * (rule.alignment * 8)
    + (localPos - nearPos) * (rule.separation * 4);
  let accel = clamp(force / vec2i(512), vec2i(-6), vec2i(6));
  let v = clamp(b.zw + accel + rule.wind, vec2i(-40), vec2i(40));
  let side = vec2i(rule.width * 256);
  birds[id.x] = vec4i((b.xy + v + side) % side, v);
}
`;
