// Usage: node test/hollow-mine.mjs (no arguments).
import assert from "node:assert/strict";
import { createMine, step, validMine, pressOre, locateOre } from "../realms/mine-engine.mjs";

if (process.argv.length !== 2) throw new Error("Usage: node test/hollow-mine.mjs");

const town = {layer:1, drill:0, store:0, garden:0, boots:0, clinic:0, pulses:1, flares:1, tonics:1};
const frames = (m, n, input, t = town) => {
  const events = [];
  for (let i = 0; i < n && !m.ended; i++) events.push(...step(m,input,t));
  return events;
};
const copy = x => JSON.parse(JSON.stringify(x));
const count = b => b.stone + b.copper + b.cap + b.crystal;

// Oracle: a new miner can pay for the store after a single gesture.
// Layer generation must leave a navigable path through every bedrock rib.
for (let seed = 0; seed < 96; seed++) {
  const layer = seed === 95 ? 1e12 : seed + 1;
  const mode = seed % 3;
  const m = createMine(seed,mode,layer);
  const t = {...town,layer};
  assert.ok(validMine(m,t));
  assert.deepEqual(m,createMine(seed,mode,layer));
  const at = m.heart.y * m.w + m.heart.x;
  const start = Math.floor(m.p.y) * m.w + Math.floor(m.p.x);
  const routes = new Set([start]);
  for (const i of routes) {
    for (const j of [i-1,i+1,i-m.w,i+m.w]) if (m.tiles[j] !== 7) routes.add(j);
  }
  assert.ok(routes.has(at), "the heart is not walled in");
  frames(m,60,{down:true},t);
  assert.ok(m.bag.stone >= 2 && m.bag.copper >= 1);
  assert.equal(m.p.hp,5);
  assert.ok(validMine(m,t));
  if (mode === 1) {
    const events = frames(m,2500,{down:true},t);
    assert.equal(m.ended,"finish");
    assert.equal(m.bag.heart,1);
    assert.equal(m.p.energy,100);
    assert.ok(count(m.bag) <= 12);
    assert.equal(events.filter(e => e.type === "finish").length,1);
    assert.deepEqual(step(m,{down:true},t),[]);
    assert.ok(!validMine(m,t));
  }
}

// Oracle: no passage through solid tiles or jumps in the saved state.
// Arbitrary buttons and tap targets replay identically after a cold reload.
let state = 13983;
const rnd = n => {
  state = Math.imul(state, 1664525) + 1013904223 >>> 0;
  return Math.floor(state / 4294967296 * n);
};
let total = 0;
for (let seed = 0; seed < 18; seed++) {
  const t = {...town, layer:seed + 1, drill:rnd(4), store:rnd(4), garden:rnd(4), clinic:rnd(4), boots:rnd(4)};
  const m = createMine(seed,seed%3,t.layer,t);
  let restored = copy(m);
  for (let span = 0; span < 80 && !m.ended; span++) {
    const input = {
      down:rnd(2) === 0, up:!rnd(6), left:!rnd(4), right:!rnd(4), dig:!rnd(3),
      flare:!rnd(12), pulse:!rnd(15), heal:!rnd(10),
      aim:rnd(6) ? null : {x:Math.floor(m.p.x)+rnd(5)-2, y:Math.floor(m.p.y)+rnd(5)-2},
    };
    const n = 1 + rnd(36);
    for (let i = 0; i < n && !m.ended; i++) {
      const { x,y } = m.p;
      assert.deepEqual(step(m,input,t),step(restored,input,t));
      assert.ok(Math.abs(m.p.x - x) <= 0.101 && Math.abs(m.p.y - y) <= 0.185);
      assert.ok(count(m.bag) <= 12 + 6 * t.store);
      if (!m.ended) assert.ok(validMine(m,t), JSON.stringify({seed, frame:m.elapsed, p:m.p}));
      total++;
    }
    assert.deepEqual(m,restored);
    restored = copy(m);
  }
}

// Oracle: a short tap selects exactly one reachable tile. Equipment
// reduces effort, and upgraded capacity is applied to a fresh descent.
// Oracle: only real, carried items can be exchanged. The beacon
// follows the next seam after the nearest block is removed.
const pack = createMine(4);
assert.deepEqual(locateOre(pack,"stone"),{dx:0,dy:1});
assert.equal(locateOre(pack,"heart"),null);
assert.equal(pressOre(pack,"stone"),false);
frames(pack,8,{down:true});
assert.notDeepEqual(locateOre(pack,"stone"),{dx:0,dy:1});
assert.equal(pressOre(pack,"coins"),false);
assert.equal(pressOre(pack,"stone"),true);
assert.equal(pressOre(pack,"stone"),false);
assert.equal(pack.bag.coins,2);
assert.equal(pack.bag.stone,0);
assert.ok(validMine(pack,town));

const shortPress = createMine(4);
frames(shortPress,1,{down:true});
frames(shortPress,60,{});
assert.equal(shortPress.bag.stone,1);
assert.equal(shortPress.tiles[6*shortPress.w+21],2);
const tapped = createMine(4);
step(tapped,{aim:{x:21,y:5}},town);
frames(tapped,65,{});
assert.equal(tapped.bag.stone,1);
const ore = tapped.tiles.slice();
frames(tapped,30,{aim:tapped.heart});
assert.deepEqual(tapped.tiles,ore);
const basic = createMine(77), equipped = createMine(77);
const upgrades = {...town, drill:3, clinic:2, garden:1, boots:2};
frames(basic,4,{down:true});
frames(equipped,4,{down:true},upgrades);
assert.deepEqual([basic.bag.stone,equipped.bag.stone,equipped.p.hp],[0,1,7]);
const e1 = basic.p.energy, e2 = equipped.p.energy;
frames(basic,60,{up:true});
frames(equipped,60,{up:true},upgrades);
assert.ok(e1 - basic.p.energy > e2 - equipped.p.energy);
assert.ok(basic.p.y < 3 && equipped.p.y < 3);

// Oracle: abilities trigger once per press, never without supplies. A
// flare can neutralize a vent. Vent damage is limited by invulnerability.
const miner = createMine(551);
const tools = {pulse:true, flare:true, heal:true};
assert.deepEqual(step(miner,tools,{...town,pulses:0,flares:0,tonics:0}),[]);
step(miner,{},town);
miner.p.hp = 1;
miner.p.energy = 20;
// Isolate tonic recovery from random glowcaps in the pulse radius.
miner.tiles = miner.tiles.map(id => id === 4 ? 2 : id);
const events = frames(miner,12,tools);
for (const key of ["pulse","flare","heal"]) assert.equal(events.filter(e=>e.type === key).length,1);
assert.equal(miner.p.hp,3);
assert.equal(miner.p.energy,55);
assert.ok(miner.light > 0 && miner.mobs.every(a=>a.stun > 0));
assert.ok(miner.bag.stone >= 2);
for (const flare of [false,true]) {
  const danger = createMine(45);
  danger.tiles[5 * danger.w + 21] = 8;
  frames(danger,10,{down:true,flare});
  assert.equal(danger.p.hp,flare ? 5 : 4);
}

// Oracle: stomp and touch have different effects, while a flare
// converts dangerous contact into safe coin collection.
for (const kind of [0,1,2]) {
  for (const action of ["touch","stomp","flare"]) {
    const m = createMine(17);
    m.mobs = [{kind, x:21.5, y:5, vx:0, vy:0, face:1, phase:10, ground:true, stun:0}];
    if (action === "stomp") {
      m.p.y = 4.3;
      m.p.vy = 8;
      m.p.ground = false;
    }
    const events = step(m,{flare:action === "flare"},town);
    const safe = action !== "touch";
    assert.equal(m.p.hp,safe ? 5 : 4);
    assert.equal(m.bag.coins,safe ? 3 : 0);
    assert.equal(events.at(-1).type,safe ? "stomp" : "hit");
  }
}

const rush = createMine(3,2);
frames(rush,5399,{});
assert.equal(rush.ended,"");
assert.ok(validMine(rush,town));
const expiry = step(rush,{},town);
assert.equal(expiry.at(-1).reason,"time");
assert.equal(rush.ended,"rescue");
const dark = createMine(7);
step(dark,{},town);
dark.p.energy = 0.5;
assert.equal(frames(dark,12,{down:true}).at(-1).reason,"energy");

// Oracle: malformed, completed and impossible saves cannot resume.
for (const mutate of [
  m => { m.bag.cap = 10000; },
  m => { m.p.hp = 6; },
  m => { m.p.x = NaN; },
  m => { m.tiles[0] = 0; },
  m => { m.tiles[5*m.w + 21] = 6; },
  m => { m.tiles.length--; },
  m => { m.mobs[0].kind = 4; },
  m => { m.elapsed = -1; },
  m => { m.chip = {}; },
  m => { m.layer++; },
]) {
  const m = createMine(13);
  mutate(m);
  assert.equal(validMine(m,town),false);
}
assert.equal(validMine(null),false);
console.log("BELL HOLLOW MINE verified 96 generated maps, 32 guided clears, saves, controls, effects, Rush and rescue", {frames:total});
