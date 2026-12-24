// Bell Hollow. The simulation advances exactly one 60 Hz frame per step.
// Coordinates measure tiles. Both miners and creatures stand on (x, y).
const WIDTH = 43, SURFACE = 5, RUSH = 90 * 60;
const AIR = 0, SOIL = 1, STONE = 2, COPPER = 3, CAP = 4, CRYSTAL = 5;
const HEART = 6, ROCK = 7, VENT = 8, CACHE = 9;
const cargo = ["stone", "copper", "cap", "crystal"];
const hardness = [0, 5, 8, 10, 5, 14, 16, Infinity, 9, 6];
const clamp = (a, low, high) => Math.min(high, Math.max(low, a));
const height = layer => 45 + Math.min(40, (layer - 1) * 4);
const health = t => 5 + (t.clinic || 0);
const energy = t => 100 + 20 * (t.garden || 0);
const capacity = t => 12 + 6 * (t.store || 0);
const load = b => b.stone + b.copper + b.cap + b.crystal;

function generator(seed, layer) {
  let state = (seed ^ Math.imul(layer, 0x7feb352d)) >>> 0;
  return n => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return Math.floor(state / 4294967296 * n);
  };
}

function tile(m, x, y) {
  return x < 0 || x >= m.w || y < 0 || y >= m.h ? ROCK : m.tiles[y * m.w + x];
}

export function createMine(seed, mode = 0, layer = 1, town = {}) {
  const roll = generator(seed, layer);
  const w = WIDTH, h = height(layer), middle = Math.floor(w / 2);
  const tiles = Array(w * h).fill(ROCK);
  const put = (x, y, id) => {
    if (x > 0 && y > 0 && x < w - 1 && y < h - 1) tiles[y * w + x] = id;
  };
  const rect = (x, y, width, rows, id) => {
    for (let j = y; j < y + rows; j++)
      for (let i = x; i < x + width; i++) put(i, j, id);
  };

  // Mixed seams with a higher frequency of crystals near the bottom.
  for (let x = 1; x < w - 1; x++) {
    const top = Math.abs(x - middle) < 5 ? SURFACE : 4 + roll(3);
    for (let y = 1; y < h - 1; y++) {
      const material = roll(100);
      put(x, y, y < top ? AIR : material < 44 ? SOIL : material < 72 ? STONE :
        material < 85 ? COPPER : material < 93 ? CAP : y >= 12 ? CRYSTAL : SOIL);
    }
  }
  for (let n = 0; n < h; n++) {
    const x = 2 + roll(w - 5), y = 9 + roll(h - 11);
    const id = y >= 12 && roll(h) < y ? CRYSTAL : COPPER;
    for (let i = 0; i < 4; i++) put(x + i, y + roll(2), id);
  }

  // Galleries connect via two breaches through each rib. A shallow
  // approach from the centre is always available, even before upgrading.
  const mobs = [];
  function spawn(x, y, kind) {
    mobs.push({ x: x + 0.5, y, kind, vx: 0, vy: 0, face: roll(2) ? 1 : -1,
      ground: false, phase: roll(180), stun: 0 });
  }
  for (let y = 14, i = 0; y < h - 5; y += 10, i++) {
    const side = (i + seed) % 2 ? 1 : -1;
    const chute = middle + side * (3 + roll(4));
    const second = middle - side * (8 + roll(6));
    rect(1, y - 4, w - 2, 4, AIR);
    rect(1, y, w - 2, 1, ROCK);
    for (const x of [chute, second]) {
      rect(x - 1, y, 3, 1, SOIL);
      put(x, y, i % 2 ? COPPER : CAP);
      put(x, y + 1, STONE);
    }
    // Guided mode keeps the starting shaft open for players who
    // prefer to dig straight down and learn steering at their own pace.
    if (mode === 1) put(middle, y, SOIL);
    // Broken ledges to jump across and a concealed geode with a cache.
    const pocket = side > 0 ? 5 : w - 6;
    rect(pocket - 2, y - 2, 5, 1, STONE);
    put(pocket, y - 3, CAP);
    for (let j = 0; j < 4; j++) put(chute + side * (3 + j), y - 1 - Math.floor(j / 2), COPPER);
    rect(pocket - 2, y + 1, 5, 4, CRYSTAL);
    rect(pocket - 1, y + 1, 3, 3, AIR);
    put(pocket, y + 3, CACHE);
    if (i) {
      put(chute + side * 3, y + 2, VENT);
      put(second - side * 2, y + 3, VENT);
    }
    spawn(second, y, i % 3);
    if (i) spawn(chute + side * 7, y - 2, (i + 1) % 3);
  }

  // A fixed first seam gives a new town enough for its first store.
  rect(middle - 3, 8, 7, 4, AIR);
  put(middle, 5, STONE);
  put(middle, 6, STONE);
  put(middle, 7, COPPER);
  rect(middle - 1, 12, 3, 1, CAP);
  put(middle + 4, 10, CACHE);
  const heart = { x: mode === 1 ? middle : middle + roll(17) - 8, y: h - 2 };
  rect(1, h - 4, w - 2, 3, AIR);
  rect(heart.x - 1, h - 2, 3, 1, CRYSTAL);
  put(heart.x, heart.y, HEART);
  return {
    seed, mode, layer, w, h, tiles, mobs, heart, depth: 0, elapsed: 0,
    p: { x: middle + 0.5, y: SURFACE, vx: 0, vy: 0, face: 1, ground: true,
      hp: health(town), energy: energy(town), hurt: 0, grace: 0, jump: 0, jet: false },
    bag: { stone: 0, copper: 0, cap: 0, crystal: 0, heart: 0, coins: 0 },
    chip: null, light: 0, full: 0, keys: 0, ended: "",
  };
}

const EPS = 0.00001;
const half = a => a.kind == null ? 0.32 : 0.35;
const tall = a => a.kind == null ? 0.92 : 0.65;

// The speed limits guarantee less than a tile per axis per frame. Resolve
// each swept face at the tile boundary so diagonal corners cannot clip.
function collides(m, a, x, y) {
  const left = Math.floor(x - half(a) + EPS), right = Math.floor(x + half(a) - EPS);
  const top = Math.floor(y - tall(a) + EPS), bottom = Math.floor(y - EPS);
  return tile(m, left, top) || tile(m, right, top) ||
    tile(m, left, bottom) || tile(m, right, bottom);
}

function move(m, a) {
  const nx = a.x + a.vx / 60;
  if (a.vx && collides(m, a, nx, a.y)) {
    a.x = a.vx > 0 ? Math.floor(nx + half(a)) - half(a) : Math.ceil(nx - half(a)) + half(a);
    a.vx = 0;
  } else a.x = nx;
  const ny = a.y + a.vy / 60;
  a.ground = false;
  if (a.vy && collides(m, a, a.x, ny)) {
    a.ground = a.vy > 0;
    a.y = a.ground ? Math.floor(ny) : Math.ceil(ny - tall(a)) + tall(a);
    a.vy = 0;
  } else a.y = ny;
}

function target(m, input, walk) {
  const p = m.p;
  const active = (x, y) => {
    const id = tile(m, x, y);
    return id !== AIR && id !== ROCK;
  };
  // A tap on a tile or a dig button commits one block. Continuous
  // excavation requires holding the button.
  // Walking, a directional action or the target leaving reach cancels it.
  const tap = input.aim || (!input.down && !input.dig && !walk && !input.up && m.chip?.tap && m.chip);
  if (tap) {
    const {x,y} = tap;
    if (Number.isInteger(x) && Number.isInteger(y) &&
        Math.hypot(p.x - x - 0.5, p.y - y - 0.95) <= 2.25 && active(x, y))
      return {x,y,tap:true};
    return null;
  }
  if (input.down) {
    const y = Math.floor(p.y + 0.28);
    for (const dx of [0, -half(p) + EPS, half(p) - EPS]) {
      const x = Math.floor(p.x + dx);
      if (active(x, y)) return {x,y,tap:true};
    }
  }
  if (input.dig || walk) {
    const x = Math.floor(p.x + p.face * (input.dig ? 0.98 : 0.41));
    for (const dy of [0.1, 0.85]) {
      const y = Math.floor(p.y - dy);
      if (active(x, y)) return {x,y,tap:!!input.dig};
    }
  }
  return null;
}

function hurt(m, events, side) {
  const p = m.p;
  if (p.hurt || m.mode === 1) return;
  p.hurt = 80;
  p.hp--;
  p.vx = 6 * side;
  p.vy = -5;
  events.push({type:"hit", x:p.x, y:p.y - 0.5});
}

// Recover the same small coin value as overflow. A return to the
// village market still pays more for copper, glowcaps and crystals.
export function pressOre(m, key) {
  if (m.ended || !cargo.includes(key) || !m.bag[key]) return false;
  const value = key === "crystal" ? 3 : 1;
  if (m.bag.coins + value > 100000) return false;
  m.bag[key]--;
  m.bag.coins += value;
  return true;
}

// Nearest requested resource, measured from the miner, including veins
// under rock. Use the vector as a hint, never as an automatic route.
export function locateOre(m, key) {
  if (!cargo.includes(key)) return null;
  const id = STONE + cargo.indexOf(key);
  let nearest = null, distance = Infinity;
  for (let i=0; i<m.tiles.length; i++) {
    if (m.tiles[i] !== id) continue;
    const dx = i%m.w + .5 - m.p.x;
    const dy = Math.floor(i/m.w) + 1 - m.p.y;
    if (dx*dx + dy*dy < distance) {
      distance = dx*dx + dy*dy;
      nearest = {dx,dy};
    }
  }
  return nearest;
}

function breakTile(m, x, y, town, events, pulse) {
  const id = tile(m, x, y);
  if (!id || id === ROCK) return;
  const { bag, p } = m;
  const at = {x:x+0.5, y:y+0.5};
  m.tiles[y * m.w + x] = AIR;
  events.push({type:"dig", ...at, tile:id});
  if (!pulse && m.mode !== 1) p.energy -= (id === SOIL ? 0.65 : 1.15);
  if (id === VENT) {
    if (!pulse && !m.light) hurt(m, events, p.x > x + 0.5 ? 1 : -1);
    return;
  }
  if (id === HEART) {
    bag.heart = 1;
    return;
  }
  if (id === CAP) p.energy = Math.min(energy(town), p.energy + 6);
  if (id === SOIL) return;
  const item = cargo[id - STONE];
  const coins = id === CACHE ? 8 + (x + y) % 5 : id === CRYSTAL ? 3 : 1;
  bag.coins += coins;
  if (id === CACHE) {
    events.push({type:"loot", ...at, item:"coins", amount:coins});
  } else if (load(bag) < capacity(town)) {
    bag[item]++;
    events.push({type:"loot", ...at, item, amount:1});
  } else {
    bag.coins += coins;
    if (!m.full) events.push({type:"full", ...at, item, amount:coins});
    m.full = 60;
  }
}

function mine(m, input, town, events, walk) {
  const dst = target(m, input, walk);
  if (!dst) {
    m.chip = null;
    return;
  }
  const {x,y} = dst;
  if (!m.chip || x !== m.chip.x || y !== m.chip.y) m.chip = {x,y, progress:0};
  m.chip.tap = !!dst.tap;
  const speed = (1 + 0.35 * (town.drill || 0)) * (m.mode === 1 ? 1.5 : 1);
  m.chip.progress += speed / hardness[tile(m,x,y)];
  if (m.chip.progress >= 1 - EPS) {
    breakTile(m, x, y, town, events, false);
    m.chip = null;
  }
}

function walkMiner(m, input, town, events, edge) {
  const p = m.p;
  const walk = Number(!!input.right) - Number(!!input.left);
  if (walk) p.face = walk;
  // Grace at a ledge and a buffered jump just before landing keep the
  // controls responsive even when a touch lands between two steps.
  p.grace = p.ground ? 6 : Math.max(0, p.grace - 1);
  p.jump = edge & 1 ? 7 : Math.max(0, p.jump - 1);
  if (p.jump && p.grace) {
    p.vy = -11;
    p.jump = p.grace = 0;
    events.push({type:"jump",x:p.x,y:p.y});
  }
  p.jet = !!input.up && !p.ground && p.vy >= -6;
  if (p.jet) {
    p.vy = Math.max(-6, p.vy - 0.7);
    if (m.mode !== 1) p.energy -= 0.095 / (1 + 0.4 * (town.boots || 0));
  } else p.vy = Math.min(11, p.vy + 32 / 60);
  const accel = p.ground ? 1.2 : 0.72;
  p.vx += clamp(5.5 * walk - p.vx, -accel, accel);
  mine(m, input, town, events, walk);
  move(m,p);
  m.depth = Math.max(m.depth, Math.floor(p.y) - SURFACE);
}

function tools(m, town, events, edge) {
  const p = m.p;
  const at = {x:p.x, y:p.y - 0.5};
  if (edge & 2 && town.pulses > 0) {
    events.push({type:"pulse", ...at});
    const x = Math.floor(at.x), y = Math.floor(at.y);
    for (let dx = -2; dx <= 2; dx++) {
      for (let dy = -2; dy <= 2; dy++) {
        if (dx * dx + dy * dy <= 5) breakTile(m, x + dx, y + dy, town, events, true);
      }
    }
    m.chip = null;
  }
  if (edge & 4 && town.flares > 0 && !m.light) {
    m.light = 480;
    events.push({type:"flare", ...at});
  }
  if (edge & 8 && town.tonics > 0 && (p.hp < health(town) || p.energy < energy(town))) {
    p.hp = Math.min(health(town), p.hp + 2);
    p.energy = Math.min(energy(town), p.energy + 35);
    events.push({type:"heal", ...at});
  }
}

function creatures(m, events, lastY) {
  const p = m.p;
  for (let i = m.mobs.length - 1; i >= 0; i--) {
    const a = m.mobs[i];
    const dx = p.x - a.x, dy = p.y - a.y;
    a.stun = m.light;
    if (a.stun) {
      a.vx = a.vy = 0;
    } else if (a.kind === 1) {
      // Bats glide along the ceiling until the miner nears their roost.
      const chase = Math.abs(dx) < 5 && Math.abs(dy) < 2.5;
      if (chase && Math.abs(dx) > 0.1) a.face = Math.sign(dx);
      a.vx = a.face * (chase ? 2.3 : 1.3);
      a.vy = chase ? clamp(dy * 2, -2, 2) : ((m.elapsed + a.phase) % 120 < 60 ? 1 : -1);
    } else {
      // Beetles rush along a shelf. Slimes jump and can tumble down
      // freshly opened shafts. Both can be bounced on for a bounty.
      const charge = a.kind === 2 && Math.abs(dx) < 6 && Math.abs(dy) < 0.7;
      if (charge && Math.abs(dx) > 0.1) a.face = Math.sign(dx);
      if (a.kind === 2 && a.ground && !tile(m, Math.floor(a.x + 0.46 * a.face), Math.floor(a.y)))
        a.face *= -1;
      if (a.kind === 0 && a.ground && (m.elapsed + a.phase) % 85 === 0) a.vy = -7;
      a.vx = a.face * (charge ? 4.4 : 1.35);
      a.vy = Math.min(11, a.vy + 32 / 60);
    }
    move(m,a);
    if (!a.vx && !a.stun) a.face *= -1;
    if (Math.abs(p.x - a.x) > 0.66 || p.y < a.y - 0.65 || p.y > a.y + 0.92) continue;
    const stomp = p.vy > 0 && lastY <= a.y - 0.42;
    if (stomp || a.stun) {
      m.mobs.splice(i,1);
      m.bag.coins += 3;
      if (stomp) p.vy = -8;
      events.push({type:"stomp", x:a.x, y:a.y, amount:3});
    } else hurt(m, events, p.x < a.x ? -1 : 1);
  }
}

export function step(m, input, town) {
  if (m.ended) return [];
  const {p} = m;
  const lastY = p.y;
  if (!m.elapsed) {
    p.hp = health(town);
    p.energy = energy(town);
  }
  m.elapsed++;
  if (p.hurt) p.hurt--;
  if (m.full) m.full--;
  if (m.light) m.light--;
  const keys = (input.up ? 1 : 0) | (input.pulse ? 2 : 0) | (input.flare ? 4 : 0) | (input.heal ? 8 : 0);
  const edge = keys & ~m.keys;
  m.keys = keys;
  const events = [];
  tools(m, town, events, edge);
  walkMiner(m, input, town, events, edge);
  creatures(m, events, lastY);
  p.energy = Math.max(0, p.energy);
  const reason = p.hp <= 0 ? "health" : p.energy <= 0 ? "energy" :
    m.mode === 2 && m.elapsed >= RUSH ? "time" : "";
  // Touching the heart on the last frame is a win.
  if (m.bag.heart || reason) {
    m.ended = m.bag.heart ? "finish" : "rescue";
    events.push({type:m.ended, x:p.x, y:p.y, reason:m.bag.heart ? "" : reason});
  }
  return events;
}

const record = x => x != null && typeof x === "object" && !Array.isArray(x);
const number = (x,low,high) => Number.isFinite(x) && x >= low && x <= high;
const integer = (x,low,high) => Number.isSafeInteger(x) && number(x,low,high);

function validBody(m, a) {
  return record(a) && number(a.x,1,m.w - 1) && number(a.y,1,m.h - 1 + EPS) &&
    number(a.vx,-6,6) && number(a.vy,-11,11) && (a.face === 1 || a.face === -1) &&
    typeof a.ground === "boolean" && !collides(m,a,a.x,a.y);
}

// Save files are private game state, not an attestation of a score. Only
// live worlds can resume. Terminal hauls must be committed exactly once.
export function validMine(m, town) {
  if (!record(m) || !integer(m.seed,0,Number.MAX_SAFE_INTEGER) ||
      !integer(m.mode,0,2) || !integer(m.layer,1,1000000000001) ||
      m.w !== WIDTH || m.h !== height(m.layer) || m.ended !== "" ||
      !integer(m.depth,0,m.h - 1 - SURFACE) || !integer(m.elapsed,0,m.mode === 2 ? RUSH - 1 : 1e12) ||
      !integer(m.full,0,60) || !integer(m.light,0,480) || !integer(m.keys,0,15) ||
      !Array.isArray(m.tiles) || m.tiles.length !== m.w * m.h ||
      !record(m.heart) || !integer(m.heart.x,1,m.w - 2) || m.heart.y !== m.h - 2) return false;
  const {bag, p, chip} = m;
  for (let i = 0; i < m.tiles.length; i++) {
    const id = m.tiles[i];
    if (!integer(id,0,9) || (id === HEART) !== (i === m.heart.y * m.w + m.heart.x)) return false;
    if ((i < m.w || i >= m.w * (m.h - 1) || i % m.w === 0 || i % m.w === m.w - 1) && id !== ROCK)
      return false;
  }
  if (!record(bag) || bag.heart !== 0 || !integer(bag.coins,0,100000) ||
      !cargo.every(key => integer(bag[key],0,30)) || load(bag) > (town ? capacity(town) : 30) ||
      (town && m.layer !== town.layer) ||
      !validBody(m,p) || p.kind != null || typeof p.jet !== "boolean" ||
      !integer(p.grace,0,6) || !integer(p.hurt,0,80) || !integer(p.jump,0,7) ||
      !integer(p.hp,1,town ? health(town) : 8) || !number(p.energy,0,town ? energy(town) : 160) ||
      p.energy === 0) return false;
  if (chip !== null && !(record(chip) && integer(chip.x,1,m.w-2) && integer(chip.y,1,m.h-2) &&
      typeof chip.tap === "boolean" && number(chip.progress,0,1) && ![AIR,ROCK].includes(tile(m,chip.x,chip.y)))) return false;
  if (!Array.isArray(m.mobs) || m.mobs.length > 16) return false;
  for (const a of m.mobs) {
    if (!validBody(m,a) || !integer(a.kind,0,2) ||
        !integer(a.phase,0,179) || !integer(a.stun,0,480)) return false;
  }
  return true;
}
