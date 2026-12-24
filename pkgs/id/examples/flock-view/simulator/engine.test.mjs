// Pure-JS Node test oracle for `./engine.mjs`; invokes no Wasm guest ABI
// exports (see `../../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).
import assert from "node:assert/strict";
import {test} from "node:test";
import {performance} from "node:perf_hooks";
import {
  WIDTH, HEIGHT, MAX_BIRDS, MAX_CENTERS, createFlock, stepFlock, stepScene, settleScene, bodyDiameter,
  resizeFlock, resetFlock, validateConfig,
} from "./engine.mjs";

function config(overrides = {}) {
  return {
    name: "Swifts", color: "#9BCEf3", count: 257, seed: 41,
    start: {x: 100, y: 375}, spread: 22,
    centers: [{x: 310, y: 375}, {x: 955, y: 375}],
    mode: "route", speed: 160, pull: 1, alignment: 1, cohesion: 1,
    separation: 1, radius: 55,
    ...overrides,
  };
}

function advance(flock, n) {
  for (let i = 0; i < n; i++) stepFlock(flock);
}

function centroid(flock) {
  let x = 0, y = 0;
  for (let i = 0; i < flock.data.length; i += 4) {
    x += flock.data[i];
    y += flock.data[i + 1];
  }
  return {x: x / flock.config.count, y: y / flock.config.count};
}

function meanDistance(flock, center, first = 0, stride = 1) {
  let n = 0, total = 0;
  for (let i = first * 4; i < flock.data.length; i += 4 * stride) {
    total += Math.hypot(flock.data[i] - center.x, flock.data[i + 1] - center.y);
    n++;
  }
  return total / n;
}

function bounded(flock) {
  const a = flock.data;
  assert.equal(a.length, 4 * flock.config.count);
  assert.ok(flock.target >= 0 && flock.target < flock.config.centers.length);
  const max = 1.351 * flock.config.speed;
  for (let i = 0; i < a.length; i += 4) {
    if (!(a[i] >= 0 && a[i] <= WIDTH && a[i + 1] >= 0 && a[i + 1] <= HEIGHT
        && a[i + 2] ** 2 + a[i + 3] ** 2 <= max * max)) {
      assert.fail("Out-of-bounds or nonfinite bird " + i / 4 + " on tick " + flock.tick);
    }
  }
}

test("input oracle: exact numeric domains, valid points and nonempty center lists", () => {
  const edges = config({
    count: MAX_BIRDS, seed: 0xffffffff, spread: 250, speed: 300,
    centers: Array.from({length: MAX_CENTERS}, () => ({x: WIDTH, y: HEIGHT})),
    start: {x: 0, y: 0}, radius: 200, pull: 0, separation: 2,
  });
  assert.equal(validateConfig(edges), edges);
  for (const key of Object.keys(edges)) {
    const missing = {...edges};
    delete missing[key];
    assert.throws(() => validateConfig(missing), RangeError, key);
  }
  for (const [key, values] of Object.entries({
    count: [0, 2.5, MAX_BIRDS + 1, "6", Infinity], seed: [-1, 2 ** 32, 0.5],
    name: [null, "x".repeat(33)], color: ["#f00", "red", "#rrggbb"],
    spread: [4, 251], speed: [19, 301], radius: [9, 201], mode: ["migrate", {}],
    pull: [NaN, -1], alignment: [3, undefined], cohesion: [null, Infinity], separation: ["1", -0.01],
    start: [null, {x: -1, y: 2}, {x: 4, y: HEIGHT + 1}],
    centers: [[], [null], [{x: 1, y: NaN}], [{x: WIDTH + 1, y: 0}], [...edges.centers, edges.start]],
  })) {
    for (const value of values) {
      assert.throws(() => createFlock(config({[key]: value})), RangeError, key);
    }
  }
});

test("route oracle: the centroid crosses each waypoint in order, without teleporting", () => {
  const f = createFlock(config());
  const arrivals = [];
  for (let k = 0; k < 800; k++) {
    const {x, y} = centroid(f);
    const target = f.target, goal = f.config.centers[target];
    const reached = Math.hypot(x - goal.x, y - goal.y) <= f.config.radius;
    stepFlock(f);
    assert.equal(f.target, reached ? 1 - target : target);
    if (reached) arrivals.push(target);
    const next = centroid(f);
    assert.ok(Math.hypot(next.x - x, next.y - y) <= f.config.speed * 1.351 / 60);
  }
  assert.deepEqual(arrivals.slice(0, 3), [0, 1, 0]);
  f.config.centers.pop();
  stepFlock(f);
  assert.equal(f.target, 0);
});

test("split oracle: interleaved subgroups track separate centers and respond to a drag", () => {
  const f = createFlock(config({mode: "split", start: {x: 600, y: 375}}));
  const [a, b] = f.config.centers;
  advance(f, 260);
  assert.ok(meanDistance(f, a, 0, 2) < 90);
  assert.ok(meanDistance(f, b, 1, 2) < 90);
  a.y = 125;
  assert.ok(meanDistance(f, a, 0, 2) > 180);
  advance(f, 220);
  assert.ok(meanDistance(f, a, 0, 2) < 90);
  assert.ok(meanDistance(f, b, 1, 2) < 90);
});

test("orbit oracle: flight circles at the requested radius with positive signed area", () => {
  const center = {x: 600, y: 375};
  const f = createFlock(config({
    centers: [center], start: {x: 760, y: 375}, mode: "orbit", radius: 120, speed: 110,
  }));
  for (const radius of [120, 50]) {
    f.config.radius = radius;
    advance(f, 240);
    const distance = meanDistance(f, center);
    assert.ok(Math.abs(distance - radius) < radius * 0.25, "mean radius " + distance);
    let cross = 0;
    for (let i = 0; i < f.data.length; i += 4) {
      cross += (f.data[i] - center.x) * f.data[i + 3] - (f.data[i + 1] - center.y) * f.data[i + 2];
    }
    assert.ok(cross > f.config.count * radius * 40);
  }
});

test("state oracle: resize keeps existing birds, moving a spawn only affects a reset", () => {
  const f = createFlock(config());
  advance(f, 100);
  const old = structuredClone(f);
  f.config.start = {x: 1100, y: 720};
  assert.deepEqual(f.data, old.data);
  assert.throws(() => resizeFlock(f, 0), RangeError);
  assert.equal(f.config.count, old.config.count);
  resizeFlock(f, 1133);
  assert.deepEqual(f.data.subarray(0, old.data.length), old.data);
  assert.equal(f.tick, old.tick);
  assert.equal(f.target, old.target);
  resizeFlock(f, 83);
  assert.deepEqual(f.data, old.data.slice(0, 4 * 83));
  resetFlock(f);
  assert.ok(meanDistance(f, f.config.start) <= f.config.spread);
  assert.deepEqual(f, createFlock(f.config));
});

test("continuation oracle: exact next states survive a checkpoint and interleaved other flocks", () => {
  const f = createFlock(config());
  const other = createFlock(config({count: 131, mode: "split", seed: 987}));
  advance(f, 110);
  const saved = {
    config: structuredClone(f.config), tick: f.tick, target: f.target, data: f.data.slice(),
  };
  assert.equal(saved.target, 1);
  for (let i = 0; i < 300; i++) {
    stepFlock(f);
    stepFlock(other);
    if (i === 100) resetFlock(other);
    stepFlock(saved);
  }
  assert.deepEqual(f, saved);
});

test("steering oracle: each independent rule changes the same initial state", () => {
  for (const field of ["pull", "alignment", "cohesion", "separation"]) {
    const a = createFlock(config({[field]: 0}));
    const b = createFlock(config({[field]: 2}));
    assert.deepEqual(a.data, b.data);
    stepFlock(a);
    stepFlock(b);
    assert.notDeepEqual(a.data, b.data, field);
  }
});

test("generated invariant: finite state, wall bounds and speed limit across 6,144 ticks", () => {
  let seed = 11;
  const rand = () => ((seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32);
  const position = () => ({
    x: rand() < 0.5 ? Math.round(rand()) * WIDTH : rand() * WIDTH,
    y: rand() < 0.5 ? Math.round(rand()) * HEIGHT : rand() * HEIGHT,
  });
  for (let sample = 0; sample < 64; sample++) {
    const f = createFlock(config({
      seed, count: 1 + Math.floor(rand() * 190), start: position(), spread: 5 + rand() * 245,
      centers: Array.from({length: 1 + sample % MAX_CENTERS}, position),
      mode: ["route", "split", "orbit"][sample % 3], speed: 20 + rand() * 280,
      pull: rand() * 2, alignment: rand() * 2, separation: rand() * 2, cohesion: rand() * 2,
      radius: 10 + rand() * 190,
    }));
    bounded(f);
    for (let k = 0; k < 96; k++) {
      if (k % 16 === 0) f.config.centers[0] = position();
      stepFlock(f);
      bounded(f);
    }
  }
});

test("dense oracle: every bird advances within bounds at the input limit", () => {
  for (const count of [10_000, 100_000, MAX_BIRDS]) {
    const f = createFlock(config({count, spread: 5, start: {x: 100, y: 100}}));
    advance(f, 3);
    const samples = [];
    for (let i = 0; i < 9; i++) {
      const then = performance.now();
      stepFlock(f);
      samples.push(performance.now() - then);
    }
    samples.sort((a, b) => a - b);
    console.log(count, "birds, median physics ms/tick", samples[4].toFixed(3));
    bounded(f);
    for (let i = 0; i < f.data.length; i += 4) {
      if (Math.hypot(f.data[i] - 100, f.data[i + 1] - 100) <= f.config.spread) {
        assert.fail("Bird still in spawn disk " + i / 4);
      }
    }
  }
});

// Deliberately independent of the production grid. Check every pair,
// including birds that happen to share a flock or identical coordinates.
function separated(flocks) {
  const points = [];
  for (const f of flocks) {
    bounded(f);
    for (let i = 0; i < f.data.length; i += 4) points.push([f.data[i], f.data[i+1]]);
  }
  const d = bodyDiameter(points.length);
  for (let i = 0; i < points.length; i++) for (let j = 0; j < i; j++) {
    const dx = points[i][0] - points[j][0], dy = points[i][1] - points[j][1];
    if (dx*dx + dy*dy < d*d) assert.fail("Overlap at " + i + ", " + j);
  }
}

test("scene oracle: identical seeds, wall starts and zero soft separation still exclude bodies", () => {
  for (let seed = 0; seed < 8; seed++) {
    const start = {x: seed % 2 ? WIDTH : 0, y: seed % 3 ? HEIGHT : 0};
    const flocks = Array.from({length: 3}, () => createFlock(config({
      seed, count: 36, start, spread: 5, separation: 0, speed: 300,
      mode: ["orbit", "route", "split"][seed % 3],
    })));
    settleScene(flocks);
    separated(flocks);
    const saved = structuredClone(flocks);
    settleScene(saved);
    assert.deepEqual(flocks, saved, "settling an already valid save changes nothing");
    for (let tick = 0; tick < 120; tick++) {
      stepScene(flocks);
      separated(flocks);
      stepScene(saved);
    }
    assert.deepEqual(flocks, saved, "deterministic continuation with fresh scratch state");
  }
});

test("scene oracle: opposed flights yield sideways, isolated birds keep ideal steering", () => {
  const one = () => createFlock(config({count: 1, pull: 0, alignment: 0, cohesion: 0, separation: 0}));
  const a = one(), b = one(), far = one();
  a.data.set([590,375,160,0]);
  b.data.set([610,375,-160,0]);
  far.data.set([100,100,40,0]);
  const ideal = structuredClone(far);
  const flocks = [a,b,far];
  for (let i = 0; i < 10; i++) {
    stepScene(flocks);
    stepFlock(ideal);
    separated(flocks);
    assert.deepEqual(far, ideal);
  }
  assert.ok(a.data[1] !== 375 || b.data[1] !== 375, "a crossing changed course");
});

test("scene oracle: dense coincident legacy stack becomes valid, empty state does not leak", () => {
  const f = createFlock(config({count: 1600}));
  f.data.fill(0);
  settleScene([f]);
  separated([f]);
  stepScene([f]);
  separated([f]);
});

test("encounter oracle: head-on and crossing birds bank before contact within and across flocks",()=>{
  for(const together of [false,true])for(const crossing of [false,true]){
    const one=count=>createFlock(config({count,pull:0,alignment:0,cohesion:0,separation:0}))
    const birds=together?[one(2)]:[one(1),one(1)]
    const a=birds[0].data.subarray(0,4), b=birds.at(-1).data.subarray(together?4:0)
    a.set([565,375,150,0])
    b.set(crossing?[600,340,0,150]:[635,375,-150,0])
    let closest=Infinity
    for(let tick=0;tick<36;tick++){
      const before=[a[2],a[3],b[2],b[3]]
      stepScene(birds)
      if(!tick)assert.ok(Math.abs(a[3])>1,"bank on approach, not after impact")
      assert.ok(Math.hypot(a[2]-before[0],a[3]-before[1])<19)
      assert.ok(Math.hypot(b[2]-before[2],b[3]-before[3])<19)
      closest=Math.min(closest,Math.hypot(a[0]-b[0],a[1]-b[1]))
      separated(birds)
    }
    assert.ok(closest>bodyDiameter(2)*1.22,"preserve air gap: "+closest)
    console.log({together,crossing,closest,ax:a[0],bx:b[0],by:b[1]})
    assert.ok(a[0]>620 && (crossing?b[1]>395:b[0]<580),"pass without stopping or reversing")
  }
})

test("default flight oracle: two crossing flocks stay separated and mobile through twelve seconds",()=>{
  const defaults={pull:.76,alignment:1.12,cohesion:.84,separation:1.37,spread:145}
  const birds=[createFlock(config({...defaults,seed:137,count:196,speed:130,radius:104,
    start:{x:212,y:298},centers:[{x:696,y:136},{x:1031,y:337},{x:305,y:451}]})),
    createFlock(config({...defaults,seed:870,count:92,speed:99,radius:140,mode:"orbit",
      start:{x:938,y:232},centers:[{x:590,y:349}]}))]
  settleScene(birds)
  let stops=0, snaps=0
  for(let tick=0;tick<720;tick++){
    const prior=birds.map(f=>f.data.slice())
    stepScene(birds)
    if(tick%10===0)separated(birds)
    birds.forEach(({data:a,config:c},index)=>{
      for(let k=0;k<a.length;k+=4){
        if(!a[k+2]&&!a[k+3])stops++
        if(Math.hypot(a[k+2]-prior[index][k+2],a[k+3]-prior[index][k+3])>c.speed*.5)snaps++
      }
    })
  }
  console.log({stops,snaps,samples:720*288})
  assert.ok(stops<720*288*.003 && snaps<720*288*.007)
})

test("formation oracle: leaders vacate their old positions without forcing followers to turn", () => {
  // A five-bird line in free flight. Every bird except the leader would
  // touch its predecessor's old position, even though the line is opening.
  for (const order of [[0,1,2,3,4], [4,3,2,1,0], [1,4,2,0,3]]) {
    const line = order.map(slot => {
      const f = createFlock(config({count: 1, speed: 300, pull: 0, alignment: 0, cohesion: 0, separation: 0}));
      f.data.set([500 + slot * 16, 330, 300, 0]);
      return f;
    });
    const replay = structuredClone(line);
    for (let frame = 0; frame < 12; frame++) {
      stepScene(line);
      stepScene(replay);
      separated(line);
      for (const {data} of line) {
        assert.equal(data[1], 330);
        assert.equal(data[3], 0);
        assert.ok(data[2] > 250, "a moving leader should not make a follower brake");
      }
    }
    assert.deepEqual(line, replay);
  }
});
