// M3a Super 2.5D Core Engine Tests (Zero external npm dependencies; node:test + node:assert/strict).
// Doctrine: Every test names its oracle (`oracle: ...`) and covers PBT invariants, MBT state machines,
// floorplan flood-fill reachability against PNGs 01-05, Canvas 2D recorder balance, and <10ms/<1ms perf.
import test from "node:test";
import assert from "node:assert/strict";
import {
  TILE_PX,
  HOTEL_WIDTH,
  HOTEL_HEIGHT,
  FACINGS,
  GRAVITY,
  JUMP_VZ,
  WALK_SPEED,
  RUN_SPEED,
  CHAIR_FALL_PROBABILITY,
  FALL_STUN_MS,
  SOCCER_WALL_HEIGHT,
  SEAT_HEIGHT,
  DRUNK_DECAY_PER_SEC,
  MAX_BALL_SPEED,
  MAX_SUBSTEPS,
  HOTEL_ROOMS,
  STATIC_WALLS,
  RECEPTION_SPAWN,
  BASE_COLLIDERS,
  SKYLIGHTS,
  WINDOWS,
  worldToWarehouse,
  warehouseToWorld,
  vectorToFacing,
  facingToVector,
  resolveCircleAabb,
  circleIntersectsAabb,
  aabbContains,
  aabbIntersects,
  clamp,
  dist2D,
  createTopology,
  getSpawnMetadata,
  createAvatarState,
  avatarRadius,
  computeAlcoholEffects,
  stepAvatar,
  createBall,
  kickBall,
  stepBall,
  stepSoccerWorld,
  computeViewportScale,
  createCameraState,
  stepCamera,
  worldToScreen,
  screenToWorld,
  createInputController,
  attachInputDom,
  detectTouchControlsMode,
  createAccessibleControls,
  renderAccessibleLandmarks,
  getNearbyAccessibleTargets,
  createFrameScheduler,
  shouldRequestIdleRaf,
  renderWorld,
  mountEngineLoop,
  createSuperEngine,
} from "../super/engine/index.mjs";

function makeLcg(initialSeed = 20261218) {
  let s = initialSeed >>> 0;
  return () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s;
  };
}

// Canvas 2D recorder pattern matching test/playhouse-art.test.mjs & test/reach-sea.test.mjs.
function recorder() {
  const calls = [];
  const colors = new Set();
  const labels = [];
  let currentColor = null;
  let depth = 0;
  const ctx = {
    imageSmoothingEnabled: true,
    save() {
      depth += 1;
      calls.push(["save"]);
    },
    restore() {
      assert.ok(depth > 0, "restore without matching save");
      depth -= 1;
      calls.push(["restore"]);
    },
    set fillStyle(v) {
      if (typeof v === "string") {
        colors.add(v);
        currentColor = v;
      }
    },
    get fillStyle() {
      return currentColor;
    },
    set strokeStyle(v) {
      if (typeof v === "string") colors.add(v);
    },
    fillText(text, ...args) {
      assert.equal(typeof text, "string");
      assert.ok(args.every(Number.isFinite), "fillText finite coordinates");
      labels.push(text);
    },
  };
  for (const name of [
    "translate",
    "scale",
    "rotate",
    "beginPath",
    "moveTo",
    "lineTo",
    "closePath",
    "fillRect",
    "strokeRect",
    "rect",
    "ellipse",
    "arc",
    "fill",
    "stroke",
  ]) {
    ctx[name] = (...args) => {
      assert.ok(args.every(Number.isFinite), `${name} requires finite arguments, got ${args}`);
      calls.push([name, ...args, ...(name === "fillRect" ? [currentColor] : [])]);
    };
  }
  return {
    ctx,
    calls,
    colors,
    labels,
    balanced: () => assert.equal(depth, 0, `unbalanced save/restore depth: ${depth}`),
  };
}

// Minimal DOM mock for EventTarget-based input & accessible landmarks verification.
function makeFakeDom() {
  const listeners = { win: new EventTarget(), doc: new EventTarget() };
  const makeNode = (tagName) => {
    const node = new EventTarget();
    node.tagName = tagName.toUpperCase();
    node.attributes = new Map();
    node.dataset = {};
    node.children = [];
    node.parentNode = null;
    node.isConnected = true;
    node.style = {};
    node.className = "";
    node.textContent = "";
    node.setAttribute = (k, v) => node.attributes.set(k, String(v));
    node.getAttribute = (k) => node.attributes.get(k) ?? null;
    node.hasAttribute = (k) => node.attributes.has(k);
    node.appendChild = (c) => {
      c.parentNode = node;
      node.children.push(c);
      return c;
    };
    node.removeChild = (c) => {
      const idx = node.children.indexOf(c);
      if (idx >= 0) node.children.splice(idx, 1);
      c.parentNode = null;
      return c;
    };
    node.remove = () => node.parentNode?.removeChild(node);
    Object.defineProperty(node, "firstChild", {
      get() {
        return node.children[0] ?? null;
      },
    });
    node.focus = () => {};
    node.setPointerCapture = () => {};
    node.releasePointerCapture = () => {};
    node.hasPointerCapture = () => false;
    node.closest = (sel) => {
      if (sel.includes("button") && node.tagName === "BUTTON") return node;
      if (sel.includes("input") && (node.tagName === "INPUT" || node.tagName === "TEXTAREA")) return node;
      return null;
    };
    node.querySelectorAll = (sel) => {
      const out = [];
      const walk = (cur) => {
        for (const ch of cur.children) {
          if (sel === "button[data-action]" && ch.tagName === "BUTTON" && ch.dataset?.action) out.push(ch);
          if (sel === "[data-landmark-id]" && ch.hasAttribute("data-landmark-id")) out.push(ch);
          walk(ch);
        }
      };
      walk(node);
      return out;
    };
    node.querySelector = (sel) => {
      const walk = (cur) => {
        for (const ch of cur.children) {
          if (sel === "[data-super-landmarks]" && ch.hasAttribute("data-super-landmarks")) return ch;
          if (sel === "[data-super-room]" && ch.hasAttribute("data-super-room")) return ch;
          const found = walk(ch);
          if (found) return found;
        }
        return null;
      };
      return walk(node);
    };
    return node;
  };

  let modalOpen = false;
  const win = Object.assign(listeners.win, {
    matchMedia: (q) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {} }),
  });
  const doc = Object.assign(listeners.doc, {
    hidden: false,
    defaultView: win,
    createElement: (tag) => makeNode(tag),
    querySelector: (sel) => (modalOpen && sel.includes("dialog[open]") ? makeNode("dialog") : null),
  });
  const canvas = Object.assign(makeNode("canvas"), { ownerDocument: doc });
  const root = Object.assign(makeNode("div"), { ownerDocument: doc });
  return {
    win,
    doc,
    canvas,
    root,
    makeNode,
    setModalOpen: (v) => {
      modalOpen = v;
    },
  };
}

// ============================================================================
// 1. Coords & Geometry PBT
// ============================================================================

test("oracle: worldToWarehouse and warehouseToWorld form exact bijection across 1000 seeded coordinates and sanitize non-finite inputs", () => {
  const rand = makeLcg(101);
  for (let i = 0; i < 1000; i++) {
    const x = ((rand() % 20000) - 10000) / 16;
    const y = ((rand() % 20000) - 10000) / 16;
    const wh = worldToWarehouse(x, y);
    assert.equal(wh.x, x - 19);
    assert.equal(wh.y, y === 0 ? 0 : -y);
    const back = warehouseToWorld(wh.x, wh.y);
    assert.equal(back.x, x);
    assert.equal(back.y, y);
  }
  assert.deepEqual(worldToWarehouse(19, 0), { x: 0, y: 0 });
  assert.deepEqual(worldToWarehouse(19, -9.5), { x: 0, y: 9.5 });
  assert.deepEqual(worldToWarehouse(NaN, Infinity), { x: -19, y: 0 });
  assert.deepEqual(warehouseToWorld(NaN, -Infinity), { x: 19, y: 0 });
});

test("oracle: vectorToFacing maps 8 directions and resolveCircleAabb leaves disjoint circles unmoved & pushes overlaps tangent across 1000 trials", () => {
  assert.equal(vectorToFacing(0, -1), "N");
  assert.equal(vectorToFacing(1, -1), "NE");
  assert.equal(vectorToFacing(1, 0), "E");
  assert.equal(vectorToFacing(1, 1), "SE");
  assert.equal(vectorToFacing(0, 1), "S");
  assert.equal(vectorToFacing(-1, 1), "SW");
  assert.equal(vectorToFacing(-1, 0), "W");
  assert.equal(vectorToFacing(-1, -1), "NW");
  for (const f of FACINGS) {
    const v = facingToVector(f);
    assert.ok(Math.abs(Math.hypot(v.x, v.y) - 1) < 1e-6);
    assert.equal(vectorToFacing(v.x, v.y), f);
  }

  const rand = makeLcg(202);
  let hitCount = 0;
  let missCount = 0;
  for (let i = 0; i < 1000; i++) {
    const rect = {
      x: ((rand() % 400) - 200) / 10,
      y: ((rand() % 400) - 200) / 10,
      w: 0.5 + (rand() % 50) / 10,
      h: 0.5 + (rand() % 50) / 10,
    };
    const r = 0.25 + (rand() % 10) / 20;
    const cx = rect.x - 1 + (rand() % 80) / 10;
    const cy = rect.y - 1 + (rand() % 80) / 10;
    const wasIntersecting = circleIntersectsAabb(cx, cy, r, rect);
    const res = resolveCircleAabb(cx, cy, r, rect);
    assert.ok(Number.isFinite(res.x) && Number.isFinite(res.y));
    assert.equal(circleIntersectsAabb(res.x, res.y, r, rect), false);
    if (!wasIntersecting) {
      missCount += 1;
      assert.equal(res.hit, false);
      assert.equal(res.x, cx);
      assert.equal(res.y, cy);
      assert.equal(res.nx, 0);
      assert.equal(res.ny, 0);
    } else {
      hitCount += 1;
      assert.equal(res.hit, true);
      assert.ok(Math.abs(Math.hypot(res.nx, res.ny) - 1) < 1e-9, "Normal vector must be unit length");
      const qx = clamp(res.x, rect.x, rect.x + rect.w);
      const qy = clamp(res.y, rect.y, rect.y + rect.h);
      const edgeDist = Math.hypot(res.x - qx, res.y - qy);
      assert.ok(Math.abs(edgeDist - r) < 1e-6, `Resolved circle must sit tangent at r=${r}, got ${edgeDist}`);
    }
  }
  assert.ok(hitCount > 100 && missCount > 100, "Both intersecting and disjoint cases covered");
  assert.equal(resolveCircleAabb(NaN, 5, 0.35, { x: 0, y: 0, w: 2, h: 2 }).hit, false);
});

// ============================================================================
// 2. Floorplan Topology & Independent Flood-Fill Reachability Oracle
// ============================================================================

function floodFillReachable(topo, radius = 0.35, start = RECEPTION_SPAWN) {
  const step = 0.25;
  const minX = 0;
  const maxX = 64;
  const minY = -14;
  const maxY = 64;
  const cols = Math.round((maxX - minX) / step);
  const rows = Math.round((maxY - minY) / step);
  const visited = new Uint8Array(cols * rows);
  const toIdx = (gx, gy) => gy * cols + gx;
  const gx0 = Math.round((start.x - minX) / step);
  const gy0 = Math.round((start.y - minY) / step);
  const queue = [[gx0, gy0]];
  visited[toIdx(gx0, gy0)] = 1;

  for (let head = 0; head < queue.length; head++) {
    const [gx, gy] = queue[head];
    for (const [dx, dy] of [
      [1, 0],
      [-1, 0],
      [0, 1],
      [0, -1],
    ]) {
      const nx = gx + dx;
      const ny = gy + dy;
      if (nx < 0 || ny < 0 || nx >= cols || ny >= rows) continue;
      const idx = toIdx(nx, ny);
      if (visited[idx]) continue;
      const wx = minX + nx * step;
      const wy = minY + ny * step;
      if (!topo.isWalkable(wx, wy, radius, 0)) continue;
      visited[idx] = 1;
      queue.push([nx, ny]);
    }
  }

  return (wx, wy) => {
    const gx = Math.round((wx - minX) / step);
    const gy = Math.round((wy - minY) / step);
    if (gx < 0 || gy < 0 || gx >= cols || gy >= rows) return false;
    return visited[toIdx(gx, gy)] === 1;
  };
}

test("oracle: independent flood-fill reaches every open room, PNG 01-05 landmark, and 360deg pillar while reaching 0 cells of LockedRoom", () => {
  const topo = createTopology();
  for (const radius of [0.35, 0.45]) {
    const reached = floodFillReachable(topo, radius);
    // All open Hotel rooms & landmarks reachable for both medium (0.35) and large (0.45) avatars!
    assert.ok(reached(10, 40.5), `spawn reachable (${radius})`);
    assert.ok(reached(22, 33), `Reception east half north baffle open (no fake east wall!) (${radius})`);
    assert.ok(reached(30, 42), `Reception <-> BigRoom east open (${radius})`);
    assert.ok(reached(10, 56), `SouthBar bar floor reachable (${radius})`);
    assert.ok(reached(4, 56), `SouthBar shop reachable (${radius})`);
    assert.ok(reached(24, 54), `SouthBar jukebox reachable (${radius})`);
    assert.ok(reached(15, 28), `PlantHall central spine reachable (${radius})`);
    assert.ok(reached(15.75, 24.5), `PlantHall DIY Music Wall reachable (${radius})`);
    assert.ok(reached(9, 20), `Arcade south foyer reachable (${radius})`);
    assert.ok(reached(1.5, 15), `Arcade west aisle reachable (${radius})`);
    assert.ok(reached(16.5, 15), `Arcade east aisle reachable (${radius})`);
    assert.ok(reached(9, 15), `Arcade center cross-aisle reachable (${radius})`);
    assert.ok(reached(6.5, 11.5), `Arcade row2 inner aisle W reachable (${radius})`);
    assert.ok(reached(11.5, 11.5), `Arcade row2 inner aisle E reachable (${radius})`);
    assert.ok(reached(3.0, 2.5), `Arcade rear NW seats reachable (${radius})`);
    assert.ok(reached(12.5, 3.2), `Arcade NE bumper soccer court reachable (${radius})`);
    assert.ok(reached(22, 15), `Backroom interior reachable through plain door (${radius})`);
    assert.ok(reached(24.5, 14), `Backroom Pool table reachable (${radius})`);
    assert.ok(reached(28.8, 14.0), `Backroom East passage behind Pool reachable (${radius})`);
    assert.ok(reached(25.5, 18), `Backroom Chess table reachable (${radius})`);
    assert.ok(reached(25, 20.5), `Backroom Fridge/Sink counter reachable (${radius})`);
    assert.ok(reached(27.5, 10), `Backroom NE CRT desk reachable (${radius})`);
    assert.ok(reached(19, 4), `Backroom NW corridor reachable (${radius})`);
    assert.ok(reached(19, -2), `Warehouse entry past 3 pink flowers reachable (${radius})`);
    assert.ok(reached(19, -9.5), `Warehouse (0,0) oval walk-in reachable (${radius})`);
    // 360 degrees around SE oscilloscope pillar (21.0, -7.6, r=0.5)
    for (const [px, py] of [
      [21.0, -9.1],
      [22.5, -7.6],
      [21.0, -6.1],
      [19.5, -7.6],
    ]) {
      assert.ok(reached(px, py), `360deg walkability around map pillar (${px},${py}) for r=${radius}`);
    }
    assert.ok(reached(40, 30), `BigRoom FieldA reachable (${radius})`);
    assert.ok(reached(55, 30), `BigRoom FieldB reachable through 3 gates (${radius})`);
    assert.ok(reached(63, 30), `BigRoom east path behind FieldB net reachable (${radius})`);
    assert.ok(reached(45, 12), `NERoom reachable when pull-down gate open (${radius})`);
    assert.ok(reached(30.75, 20.0), `NERoom gap west of ne_gate_button clear (${radius})`);

    // LockedRoom MUST have 0 reachable cells across the entire 0.25-tile grid
    for (let lx = 20.25; lx <= 29.75; lx += 0.25) {
      for (let ly = 0.25; ly <= 7.75; ly += 0.25) {
        assert.equal(reached(lx, ly), false, `LockedRoom (${lx},${ly}) unreachable`);
      }
    }
  }
});

test("oracle: floorplan PNG 01-05 geometry matches dynamic Arcade 2x6+3x4 aisles, columns, Reception spawn/plants, Backroom empty SW, skylights & SE windows", () => {
  const topo = createTopology();
  assert.equal(topo.canEnterRoom("LockedRoom"), false);
  assert.equal(topo.canEnterRoom("Reception"), true);

  // 1. Spawn camera non-spoiler check across 16:9, 16:10, and 4:3
  const spawnMeta = getSpawnMetadata();
  assert.deepEqual(spawnMeta.hints, []);
  for (const [w, h] of [
    [1920, 1080],
    [3840, 2160],
    [3840, 2400],
    [1600, 1200],
  ]) {
    const vp = computeViewportScale(w, h);
    const cam = stepCamera(createCameraState(vp), spawnMeta, vp, topo, 0, { snap: true }).camState;
    assert.ok(cam.y >= 22, `${w}x${h} spawn camera top (y=${cam.y}) must stay south of y=22`);
  }

  // 2. Reception: 8 plants (4 rosettes + 4 palms), clear of reception_desk and RECEPTION_SPAWN
  const recPlants = BASE_COLLIDERS.filter((c) => c.kind === "plant" && c.id.startsWith("plant_rec_"));
  assert.equal(recPlants.length, 8);
  assert.equal(recPlants.filter((p) => p.variant === "rosette").length, 4);
  assert.equal(recPlants.filter((p) => p.variant === "palm").length, 4);
  const desk = BASE_COLLIDERS.find((c) => c.id === "reception_desk");
  for (const p of recPlants) {
    assert.equal(aabbIntersects(p, desk), false, `${p.id} must not overlap desk`);
    assert.equal(circleIntersectsAabb(RECEPTION_SPAWN.x, RECEPTION_SPAWN.y, 0.45, p), false);
  }

  // 3. Backroom SW corner (18..25.8, 16..22) strictly empty across ALL BASE_COLLIDERS
  const swBox = HOTEL_ROOMS.Backroom.unusedSWCorner;
  const swColliders = BASE_COLLIDERS.filter((c) => aabbIntersects(c, swBox));
  assert.equal(swColliders.length, 0, "Backroom SW corner must stay strictly empty");

  // 4. Arcade: 24 cabinets (2x6 Row 1 + 3x4 Row 2), dynamic >= 2.0 side aisles, >= 3.0 cross aisles, unobstructed fronts
  const cabs = BASE_COLLIDERS.filter((c) => c.kind === "cabinet" && c.room === "Arcade");
  assert.equal(cabs.length, 24);
  const row1 = cabs.filter((c) => c.row === 1);
  const row2 = cabs.filter((c) => c.row === 2);
  assert.equal(row1.length, 12);
  assert.equal(row2.length, 12);

  const groupSpans = (list) => {
    const map = new Map();
    for (const c of list) {
      const g = map.get(c.group) ?? {
        group: c.group,
        count: 0,
        minX: Infinity,
        maxX: -Infinity,
        minY: Infinity,
        maxY: -Infinity,
      };
      g.count += 1;
      g.minX = Math.min(g.minX, c.x);
      g.maxX = Math.max(g.maxX, c.x + c.w);
      g.minY = Math.min(g.minY, c.y);
      g.maxY = Math.max(g.maxY, c.y + c.h);
      map.set(c.group, g);
    }
    return [...map.values()].sort((a, b) => a.minX - b.minX);
  };
  const r1Groups = groupSpans(row1);
  const r2Groups = groupSpans(row2);
  assert.equal(r1Groups.length, 2);
  assert.ok(r1Groups.every((g) => g.count === 6), "Row 1 has 2 groups of 6");
  assert.equal(r2Groups.length, 3);
  assert.ok(r2Groups.every((g) => g.count === 4), "Row 2 has 3 groups of 4");

  const westWall = STATIC_WALLS.find((w) => w.id === "wall_west_exterior");
  const arcadeLeft = westWall.x + westWall.w;
  const arcadeRight = Math.min(
    ...STATIC_WALLS.filter((w) => w.room === "Arcade" && w.x >= HOTEL_ROOMS.Arcade.w - 0.5 && w.w < 1).map((w) => w.x)
  );
  const arcadeBottom = Math.min(
    ...STATIC_WALLS.filter((w) => w.room === "Arcade" && w.y >= HOTEL_ROOMS.Arcade.h - 0.5 && w.h < 1).map((w) => w.y)
  );

  const r1AislesX = [
    r1Groups[0].minX - arcadeLeft,
    r1Groups[1].minX - r1Groups[0].maxX,
    arcadeRight - r1Groups[1].maxX,
  ];
  const r2AislesX = [
    r2Groups[0].minX - arcadeLeft,
    r2Groups[1].minX - r2Groups[0].maxX,
    r2Groups[2].minX - r2Groups[1].maxX,
    arcadeRight - r2Groups[2].maxX,
  ];
  for (const gap of [...r1AislesX, ...r2AislesX]) {
    assert.ok(gap >= 2.0, `Arcade side aisle ${gap} must be >= 2.0 tiles`);
  }

  const arcadeCols = BASE_COLLIDERS.filter((c) => c.kind === "column" && c.room === "Arcade");
  assert.equal(arcadeCols.length, 2);
  const r1MinY = Math.min(...row1.map((c) => c.y));
  const r1MaxY = Math.max(...row1.map((c) => c.y + c.h));
  const r2MinY = Math.min(...row2.map((c) => c.y));
  const r2MaxY = Math.max(...row2.map((c) => c.y + c.h));
  const colMinY = Math.min(...arcadeCols.map((c) => c.y));
  const rearBottom = HOTEL_ROOMS.Arcade.rearZone.y + HOTEL_ROOMS.Arcade.rearZone.h;

  assert.ok(colMinY - r2MaxY >= 3.0, "Arcade Row 2 to columns cross aisle >= 3.0 tiles");
  assert.ok(r1MinY - r2MaxY >= 3.0, "Arcade Row 2 to Row 1 cross aisle >= 3.0 tiles");
  assert.ok(r2MinY - rearBottom >= 3.0, "Arcade rearZone to Row 2 cross aisle >= 3.0 tiles");
  assert.ok(arcadeBottom - r1MaxY >= 2.0, "Arcade south entrance foyer >= 2.0 tiles");

  for (let i = 0; i < cabs.length; i++) {
    const cab = cabs[i];
    assert.equal(aabbIntersects(cab, HOTEL_ROOMS.Arcade.rearZone), false, `${cab.id} clear of rearZone`);
    const frontX = cab.x + cab.w / 2;
    const frontY = cab.facing === "N" ? cab.y - 0.5 : cab.y + cab.h + 0.5;
    for (const col of arcadeCols) {
      assert.equal(aabbIntersects(cab, col), false);
      assert.equal(
        circleIntersectsAabb(frontX, frontY, 0.45, col),
        false,
        `${cab.id} center front (${frontX},${frontY}) must stay clear of ${col.id}`
      );
    }
    for (const w of STATIC_WALLS) assert.equal(aabbIntersects(cab, w), false);
    for (let j = i + 1; j < cabs.length; j++) assert.equal(aabbIntersects(cab, cabs[j]), false);
  }

  // 5. BigRoom: skylights inside BigRoom, SouthBar + BigRoom S & SE windows, fireplaces abutting walls, non-overlapping colliders
  assert.equal(SKYLIGHTS.length, 3);
  assert.ok(SKYLIGHTS.every((s) => s.room === "BigRoom" && aabbContains(HOTEL_ROOMS.BigRoom, s.x, s.y)));
  assert.equal(topo.getNets().length, 4);
  assert.equal(topo.getSoccerGates().length, 3);
  const indoorSides = new Set(topo.getSoccerWalls({ indoorOnly: true }).map((w) => w.wallSide));
  assert.deepEqual([...indoorSides].sort(), ["S", "W"]);
  assert.ok(WINDOWS.some((w) => w.wall === "S" && w.room === "SouthBar" && w.y >= 64));
  assert.ok(WINDOWS.some((w) => w.wall === "S" && w.room === "BigRoom" && w.y >= 64));
  assert.ok(WINDOWS.some((w) => w.wall === "E" && w.room === "BigRoom" && w.x >= 64 && w.y >= 40));

  const fireplaces = BASE_COLLIDERS.filter((c) => c.kind === "fireplace");
  assert.ok(fireplaces.length >= 2);
  for (const f of fireplaces) {
    assert.ok(f.x > 31, "No fireplace floating on open x=30 threshold");
    const abutsWall = STATIC_WALLS.some((w) => {
      const gx = Math.max(w.x - (f.x + f.w), f.x - (w.x + w.w), 0);
      const gy = Math.max(w.y - (f.y + f.h), f.y - (w.y + w.h), 0);
      return Math.hypot(gx, gy) <= 0.15;
    });
    assert.equal(abutsWall, true, `${f.id} must abut a solid STATIC_WALL`);
  }

  const solids = BASE_COLLIDERS.filter((c) => c.solid !== false);
  for (let i = 0; i < solids.length; i++) {
    for (let j = i + 1; j < solids.length; j++) {
      if (solids[i].id === "backroom_counter_south" && solids[j].id === "backroom_counter_east") continue;
      assert.equal(aabbIntersects(solids[i], solids[j]), false, `Unexpected overlap ${solids[i].id} <-> ${solids[j].id}`);
    }
  }
});

test("oracle: gate closures fail closed on unverified Arcade occupancy, keep cached stateVersion identities, occlude wall-blocked interactables, and safely nudge all scaleClasses", () => {
  const topo = createTopology({ neGateClosed: false, arcadeGateClosed: false });
  const v0 = topo.getStateVersion();

  // Fail-closed occupancy enforcement (atomic against partial patches)
  for (const badOpts of [undefined, {}, { occupants: null }, { occupants: -1 }, { occupants: NaN }]) {
    const res = topo.setGates({ arcadeGateClosed: true, neGateClosed: true }, badOpts);
    assert.equal(res.ok, false);
    assert.equal(res.reason, "occupancy_unverified");
    assert.equal(topo.getState().arcadeGateClosed, false);
    assert.equal(topo.getState().neGateClosed, false);
    assert.equal(topo.getStateVersion(), v0);
  }
  const denyOccupied = topo.setGates({ arcadeGateClosed: true }, { occupants: () => 2 });
  assert.equal(denyOccupied.ok, false);
  assert.equal(denyOccupied.reason, "room_occupied");
  assert.equal(topo.getStateVersion(), v0);

  // Reference identity stability across repeated steady-state queries
  assert.equal(topo.getWalls(), topo.getWalls());
  assert.equal(topo.getColliders(), topo.getColliders());
  assert.equal(topo.getColliders({ room: "Arcade" }), topo.getColliders({ room: "Arcade" }));
  assert.equal(topo.getAllObjects(), topo.getAllObjects());
  assert.equal(topo.getNets(), topo.getNets());
  assert.equal(topo.getSoccerGates(), topo.getSoccerGates());
  assert.equal(topo.getSoccerWalls(), topo.getSoccerWalls());

  // No-op setGates does not increment stateVersion
  const noop = topo.setGates({ neGateClosed: false });
  assert.equal(noop.ok, true);
  assert.equal(topo.getStateVersion(), v0);

  // Valid force:true and occupants===0 closure updates stateVersion
  const wallsBefore = topo.getWalls();
  const forceAllow = topo.setGates({ arcadeGateClosed: true }, { force: true });
  assert.equal(forceAllow.ok, true);
  assert.notEqual(topo.getWalls(), wallsBefore);
  assert.equal(topo.setGates({ arcadeGateClosed: false }).ok, true);

  const allow = topo.setGates({ arcadeGateClosed: true, neGateClosed: true }, { occupants: () => 0 });
  assert.equal(allow.ok, true);
  assert.equal(topo.getState().arcadeGateClosed, true);
  assert.equal(topo.getState().neGateClosed, true);

  // registerRoomFixtures & clearRoomFixtures invalidate cache cleanly
  const vBeforeReg = topo.getStateVersion();
  const collBeforeReg = topo.getColliders();
  topo.registerRoomFixtures("BigRoom", {
    colliders: [{ id: "tmp_crate", kind: "table", x: 35, y: 35, w: 1, h: 1 }],
  });
  assert.equal(topo.getStateVersion(), vBeforeReg + 1);
  assert.notEqual(topo.getColliders(), collBeforeReg);
  topo.clearRoomFixtures("BigRoom");
  assert.equal(topo.getStateVersion(), vBeforeReg + 2);

  // Non-crushing gate ejection across small/medium/large without passing radius explicitly,
  // including next to ne_gate_button and wall corners + spiral fallback around tight fixtures.
  const gateTestPts = [
    { x: 40, y: 21.5, expectNorth: true },
    { x: 40, y: 21.95, expectNorth: true },
    { x: 40, y: 22.05, expectNorth: false },
    { x: 31.6, y: 21.95, expectNorth: true },
    { x: 31.6, y: 21.85, expectNorth: true },
    { x: 30.6, y: 21.95, expectNorth: true },
    { x: 5.5, y: 21.95, expectNorth: true },
    { x: 9.0, y: 21.95, expectNorth: true },
    { x: 12.5, y: 21.95, expectNorth: true },
  ];
  for (const scaleClass of ["small", "medium", "large"]) {
    const r = avatarRadius(scaleClass);
    for (const pt of gateTestPts) {
      const nudged = topo.nudgeOutOfClosedGates(createAvatarState({ x: pt.x, y: pt.y, scaleClass }));
      assert.equal(
        topo.isWalkable(nudged.x, nudged.y, r, 0),
        true,
        `scale=${scaleClass} at (${pt.x},${pt.y}) -> (${nudged.x},${nudged.y}) must be walkable`
      );
      if (pt.expectNorth) assert.ok(nudged.y < 22, `North side preserved (${nudged.y})`);
      else assert.ok(nudged.y > 22, `South side preserved (${nudged.y})`);
    }

    // Engine action press on ne_gate_button from (31.6, 21.95) & (31.6, 21.85) never traps inside button
    for (const py of [21.95, 21.85]) {
      const engTopo = createTopology({ neGateClosed: false });
      const engine = createSuperEngine({
        topology: engTopo,
        avatar: { x: 31.6, y: py, scaleClass, room: "NERoom" },
      });
      const stepRes = engine.step(1 / 60, { input: { moveX: 0, moveY: 0, action: true } });
      assert.equal(engTopo.getState().neGateClosed, true);
      assert.equal(
        engTopo.isWalkable(stepRes.avatar.x, stepRes.avatar.y, r, 0),
        true,
        `engine action close at (31.6,${py}) for ${scaleClass} must remain walkable`
      );
    }
  }

  // Tight fixture blocking immediate north push triggers same-side spiral fallback
  topo.registerRoomFixtures("NERoom", {
    colliders: [{ id: "gate_blocker", kind: "table", x: 39.2, y: 20.9, w: 1.6, h: 0.9 }],
  });
  const spiralNudged = topo.nudgeOutOfClosedGates(createAvatarState({ x: 40, y: 21.95, scaleClass: "large" }));
  assert.equal(topo.isWalkable(spiralNudged.x, spiralNudged.y, 0.45, 0), true);
  assert.ok(spiralNudged.y < 22, "Spiral fallback prefers same side of gate");
  topo.clearRoomFixtures("NERoom");

  // Un-touched chair rider is NOT displaced by nudgeOutOfClosedGates
  const untouched = topo.nudgeOutOfClosedGates(
    createAvatarState({ x: 21.45, y: 43.6, z: SEAT_HEIGHT, onChairId: "reception_chair_1" })
  );
  assert.equal(untouched.x, 21.45);
  assert.equal(untouched.y, 43.6);
  assert.equal(untouched.onChairId, "reception_chair_1");

  // Wall-occluded interactable rejection vs includeOccluded opt-out
  const neTargets = topo.getInteractables(31.0, 21.95, 2.5);
  assert.equal(neTargets.some((t) => t.id === "backroom_counter_south" || t.id === "backroom_counter_east"), false);
  assert.equal(topo.getInteractables(31.0, 21.95, 2.5, { includeOccluded: true }).some((t) => t.id === "backroom_counter_south"), true);
  assert.equal(topo.getInteractables(26.4, 22.8, 2.0).some((t) => t.id === "backroom_fridge"), false);
  assert.equal(topo.getInteractables(15.0, 21.2, 2.0).some((t) => t.id === "planthall_music_wall"), false);
  assert.equal(topo.getInteractables(27.5, 20.5, 2.0).some((t) => t.id === "backroom_counter_south"), true);

  // Flood-fill isolation behind closed gates
  const reached = floodFillReachable(topo, 0.35);
  assert.equal(reached(45, 12), false, "NERoom isolated behind closed NE gate");
  assert.equal(reached(9, 15), false, "Arcade isolated behind closed giant gate");

  // Raycast obstacle counting across open floor, solid STATIC_WALL, and closed gates
  assert.equal(topo.raycastWalls(35, 35, 45, 35).wallCount, 0);
  const baffleRay = topo.raycastWalls(10, 35, 10, 30);
  assert.ok(baffleRay.wallCount >= 1 && baffleRay.hits[0].id === "wall_reception_baffle");
  const lockedRay = topo.raycastWalls(25, 2.5, 35, 2.5);
  assert.equal(lockedRay.hits[0].id, "locked_room_door");
  assert.equal(lockedRay.hits[0].locked, true);
  assert.ok(topo.raycastWalls(45, 12, 45, 35).closedGateCount >= 1);
});

// ============================================================================
// 3. Avatar Physics: Walk/Run/Jump, Table Prohibition, Chair Fall, Alcohol, Soccer Wall Jump
// ============================================================================

test("oracle: sustained directional wall/door/gate hammering + 1200 LCG steps never breach LockedRoom/walls across small/medium/large, and null/NaN stepAvatar sanitizes", () => {
  const topo = createTopology();
  const rand = makeLcg(303);
  let av = createAvatarState({ x: 10, y: 40.5 });

  for (let i = 0; i < 1200; i++) {
    const r = rand();
    const dirs = [-1, 0, 1];
    const res = stepAvatar(
      av,
      { moveX: dirs[r % 3], moveY: dirs[(r >>> 2) % 3], run: Boolean((r >>> 4) & 1), jump: (r & 0x1f) === 0 },
      topo,
      1 / 60,
      { nowMs: (i + 1) * 16.6667, seed: r }
    );
    av = res.avatar;
    assert.equal(av.onTable, false);
    assert.notEqual(av.room, "LockedRoom");
    assert.equal(circleIntersectsAabb(av.x, av.y, 0.35, HOTEL_ROOMS.LockedRoom), false);
    assert.ok(Number.isFinite(av.x) && Number.isFinite(av.y) && Number.isFinite(av.z));
  }

  // Direct sustained runs hammering LockedRoom walls/locked door, thin x=18 wall, and closed gates
  const lockedAttacks = [
    { start: [31.2, 2.5], dx: -1, dy: 0 }, // NERoom -> locked_room_door (x=30)
    { start: [31.2, 6.0], dx: -1, dy: 0 }, // NERoom -> wall_locked_east_s
    { start: [19.0, 4.0], dx: 1, dy: 0 }, // NW corridor -> wall_locked_west (x=20)
    { start: [25.0, 9.2], dx: 0, dy: -1 }, // Backroom -> wall_locked_south (y=8)
    { start: [31.2, 9.0], dx: -1, dy: -1 }, // Diagonal corner push at (30, 8)
    { start: [16.8, 10.0], dx: 1, dy: 0 }, // Arcade -> thin wall x=18
    { start: [19.2, 10.0], dx: -1, dy: 0 }, // Backroom -> thin wall x=18
  ];
  for (const scaleClass of ["small", "medium", "large"]) {
    const r = avatarRadius(scaleClass);
    for (const dt of [1 / 60, 0.05, 0.1]) {
      for (const atk of lockedAttacks) {
        let cur = createAvatarState({ x: atk.start[0], y: atk.start[1], scaleClass });
        for (let f = 0; f < 30; f++) {
          cur = stepAvatar(cur, { moveX: atk.dx, moveY: atk.dy, run: true, jump: f % 6 === 0 }, topo, dt, {
            nowMs: f * dt * 1000,
          }).avatar;
          assert.notEqual(cur.room, "LockedRoom");
          assert.equal(circleIntersectsAabb(cur.x, cur.y, r, HOTEL_ROOMS.LockedRoom), false);
          if (atk.start[0] < 18 && atk.dx > 0) assert.ok(cur.x < 18, `Cannot tunnel thin x=18 East (${cur.x})`);
          if (atk.start[0] > 18 && atk.start[0] < 20 && atk.dx < 0) {
            assert.ok(cur.x > 18, `Cannot tunnel thin x=18 West (${cur.x})`);
          }
        }
      }
    }
  }

  // Closed gates resist direct run+jump hammering
  const closedTopo = createTopology({ neGateClosed: true, arcadeGateClosed: true });
  for (const [sx, sy, dy] of [
    [40, 23.0, -1],
    [9, 23.0, -1],
  ]) {
    let cur = createAvatarState({ x: sx, y: sy, scaleClass: "large" });
    for (let f = 0; f < 30; f++) {
      cur = stepAvatar(cur, { moveX: 0, moveY: dy, run: true, jump: f % 5 === 0 }, closedTopo, 0.05, {
        nowMs: f * 50,
      }).avatar;
      assert.ok(cur.y > 22.125, `Closed gate at y=22 blocks entry (y=${cur.y})`);
    }
  }

  // Null / NaN / Infinity inputs sanitize cleanly without throwing
  const safeNull = stepAvatar(createAvatarState(), null, topo, 1 / 60);
  assert.ok(Number.isFinite(safeNull.avatar.x) && Number.isFinite(safeNull.avatar.y));
  const poisoned = stepAvatar(
    {
      ...createAvatarState({ posture: "fall" }),
      x: NaN,
      y: Infinity,
      z: -Infinity,
      vx: NaN,
      vy: Infinity,
      vz: -Infinity,
      drunkDegree: 99,
      stunUntilMs: Infinity,
      simTimeMs: NaN,
    },
    null,
    topo,
    NaN,
    null
  ).avatar;
  for (const k of ["x", "y", "z", "vx", "vy", "vz", "drunkDegree", "stunUntilMs", "simTimeMs"]) {
    assert.ok(Number.isFinite(poisoned[k]), `stepAvatar poisoned ${k} must be finite, got ${poisoned[k]}`);
  }
  assert.equal(poisoned.onTable, false);
});

test("oracle: table jump prohibition prevents jumping onto or crossing desk, table, pool, counter, and fridge across all scaleClasses", () => {
  const topo = createTopology();
  const targets = [
    { id: "reception_desk", x: 10, startY: 39.2, dx: 0, dy: -1 },
    { id: "southbar_table_1", x: 7.5, startY: 60.8, dx: 0, dy: -1 },
    { id: "backroom_chess_table", x: 27.3, startY: 19.3, dx: 0, dy: -1 },
    { id: "backroom_pool_table", x: 25.5, startY: 14.2, dx: 1, dy: 0 },
    { id: "southbar_counter", x: 15.0, startY: 56.2, dx: 0, dy: -1 },
    { id: "backroom_fridge", x: 26.4, startY: 20.1, dx: 0, dy: 1 },
  ];

  for (const t of targets) {
    const collider = BASE_COLLIDERS.find((c) => c.id === t.id);
    assert.ok(collider, `Target ${t.id} exists`);
    for (const scaleClass of ["small", "medium", "large"]) {
      const r = avatarRadius(scaleClass);
      for (const offset of [0, 8, 16, 24]) {
        let av = createAvatarState({ x: t.x, y: t.startY, scaleClass });
        for (let f = 0; f < 45; f++) {
          av = stepAvatar(av, { moveX: t.dx, moveY: t.dy, run: true, jump: f === offset }, topo, 1 / 60, {
            nowMs: f * 16.6667,
            seed: 777 + offset,
          }).avatar;
          assert.equal(av.onTable, false, `${t.id} (${collider.kind}) keeps onTable=false`);
          assert.equal(
            circleIntersectsAabb(av.x, av.y, r - 1e-4, collider),
            false,
            `${scaleClass} must never enter ${t.id} (${collider.kind}) footprint`
          );
        }
      }
    }
  }
});

test("oracle: chair, stool, and booth jump landing keeps stationary avatar safe while horizontal move triggers >=0.85 heavy fall with 1200ms stun & 'fall' SFX", () => {
  const topo = createTopology();
  const seatTargets = [
    { id: "reception_chair_1", sx: 21.45, sy: 44.4, ty: 43.75, dy: -1 },
    { id: "southbar_stool_1", sx: 12.15, sy: 56.7, ty: 55.75, dy: -1 },
    { id: "southbar_booth_1s", sx: 7.5, sy: 61.5, ty: 60.55, dy: -1 },
  ];

  let receptionLanded = null;
  for (const s of seatTargets) {
    let landed = createAvatarState({ x: s.sx, y: s.sy, facing: "N" });
    for (let f = 0; f < 50; f++) {
      const moveY = !landed.onChair && landed.y > s.ty ? s.dy : 0;
      landed = stepAvatar(landed, { moveX: 0, moveY, run: false, jump: f === 0 }, topo, 1 / 60, {
        nowMs: f * 16.6667,
        seed: 42,
      }).avatar;
      if (landed.onChair) break;
    }
    assert.equal(landed.onChair, true, `Avatar landed on ${s.id}`);
    assert.equal(landed.onChairId, s.id);
    assert.equal(landed.z, SEAT_HEIGHT);
    if (s.id === "reception_chair_1") receptionLanded = landed;

    const slipRes = stepAvatar(landed, { moveX: 0.25, moveY: 0 }, topo, 1 / 60, { nowMs: 2000, seed: 1 });
    assert.equal(slipRes.avatar.posture, "fall", `Slip falls off ${s.id}`);
  }

  // Standing still on chair never falls
  let still = { ...receptionLanded };
  for (let f = 0; f < 60; f++) {
    still = stepAvatar(still, { moveX: 0, moveY: 0, run: false, jump: false }, topo, 1 / 60, {
      nowMs: 1000 + f * 16.6667,
      seed: 100 + f,
    }).avatar;
    assert.equal(still.posture, "stand");
    assert.equal(still.onChair, true);
  }

  // 1000 seeded LCG trials moving horizontally from chair: empirical fall rate >= 0.85 + 1200ms stun + survival keeps onChairId
  let falls = 0;
  let survivals = 0;
  let verifiedSurvivorKeep = false;
  let verifiedFallStun = false;
  const rand = makeLcg(9001);

  for (let i = 0; i < 1000; i++) {
    const trialSeed = rand();
    const res = stepAvatar(receptionLanded, { moveX: 0.2, moveY: 0, run: false, jump: false }, topo, 1 / 60, {
      nowMs: 5000,
      seed: trialSeed,
    });
    if (res.avatar.posture === "fall") {
      falls += 1;
      assert.equal(res.avatar.stunUntilMs, 5000 + FALL_STUN_MS);
      assert.equal(res.avatar.onChair, false);
      assert.equal(res.avatar.onChairId, null);
      assert.equal(res.avatar.z, 0);
      assert.equal(res.events.some((e) => e.type === "fall" && e.sfx === "fall" && e.peerBroadcast), true);
      verifiedFallStun = true;
    } else {
      survivals += 1;
      if (res.avatar.onChairId === "reception_chair_1") {
        verifiedSurvivorKeep = true;
      }
    }
  }
  const empiricalRate = falls / 1000;
  assert.ok(empiricalRate >= 0.85, `Expected chair fall rate >= 0.85, got ${empiricalRate}`);
  assert.ok(CHAIR_FALL_PROBABILITY >= 0.85);
  assert.ok(falls > 800 && survivals > 50, "Both fall and rare survival paths exercised");
  assert.ok(verifiedFallStun && verifiedSurvivorKeep, "Survivors preserve onChairId while overlapping footprint");

  // Stun lasts full 1200ms before recovering
  const fallen = stepAvatar(receptionLanded, { moveX: 1, moveY: 0 }, topo, 1 / 60, { nowMs: 5000, seed: 1 }).avatar;
  assert.equal(fallen.posture, "fall");
  const midStun = stepAvatar(fallen, { moveX: 1, moveY: 0 }, topo, 1 / 60, { nowMs: 5800 }).avatar;
  assert.equal(midStun.posture, "fall");
  assert.equal(midStun.x, fallen.x, "Cannot move while stunned");
  const recovered = stepAvatar(midStun, { moveX: 0, moveY: 0 }, topo, 1 / 60, { nowMs: 6250 }).avatar;
  assert.equal(recovered.posture, "stand");
});

test("oracle: alcohol intoxication scales tells monotonically, decays by DRUNK_DECAY_PER_SEC, drifts controls, suppresses reduced-motion VFX, and rotates renderWorld", () => {
  const degrees = [0, 0.05, 0.2, 0.5, 0.9];
  const samples = degrees.map((d) => computeAlcoholEffects(d, 3.25, false));
  for (let i = 1; i < samples.length; i++) {
    assert.ok(samples[i].tellLevel >= samples[i - 1].tellLevel, "tellLevel monotonic in drunkDegree");
    assert.ok(samples[i].rosyTintAlpha >= samples[i - 1].rosyTintAlpha, "rosyTintAlpha monotonic in drunkDegree");
  }
  assert.deepEqual(
    samples.map((s) => s.tellLevel),
    [0, 0, 1, 2, 3]
  );

  const fxA = computeAlcoholEffects(0.8, 3.25, false);
  const fxB = computeAlcoholEffects(0.8, 3.25, false);
  assert.deepEqual(fxA, fxB, "Deterministic strictly from simulation time");
  assert.ok(Math.hypot(fxA.swayVx, fxA.swayVy) > 0.1);
  assert.ok(Math.abs(fxA.wobbleRad) > 0 && fxA.chromaPx > 0 && fxA.blurPx > 0);

  // Reduced motion suppresses wobble/chroma/blur while keeping input sway & peer tells + accessible indicator
  const fxReduced = computeAlcoholEffects(0.8, 3.25, true);
  assert.equal(fxReduced.wobbleRad, 0);
  assert.equal(fxReduced.chromaPx, 0);
  assert.equal(fxReduced.blurPx, 0);
  assert.ok(fxReduced.reducedMotionIndicator !== null);
  assert.equal(fxReduced.swayVx, fxA.swayVx);
  assert.equal(fxReduced.tellLevel, 3);

  // StepAvatar decay + zero-input drift
  const topo = createTopology();
  let drunkWalk = createAvatarState({ x: 40, y: 40, drunkDegree: 0.8 });
  const initX = drunkWalk.x;
  const initY = drunkWalk.y;
  for (let i = 0; i < 30; i++) {
    drunkWalk = stepAvatar(drunkWalk, { moveX: 0, moveY: 0 }, topo, 1 / 60, {
      nowMs: (i + 1) * 16.6667,
    }).avatar;
  }
  assert.ok(
    Math.abs(drunkWalk.drunkDegree - (0.8 - DRUNK_DECAY_PER_SEC * 0.5)) < 1e-6,
    "drunkDegree decays by DRUNK_DECAY_PER_SEC * dt"
  );
  assert.ok(Math.hypot(drunkWalk.x - initX, drunkWalk.y - initY) > 0.05, "Zero-input drunk drift moves avatar");

  // renderWorld emits ctx.rotate(wobbleRad) when normal motion, 0 rotate calls under prefersReducedMotion
  const vp = computeViewportScale(1280, 720);
  const av = createAvatarState(RECEPTION_SPAWN);
  const cam = stepCamera(createCameraState(vp), av, vp, topo, 0, { snap: true }).camState;
  const recMotion = recorder();
  renderWorld(
    recMotion.ctx,
    { avatar: av, balls: [], entities: [], topology: topo, localEffects: fxA },
    vp,
    cam,
    { prefersReducedMotion: false }
  );
  assert.equal(
    recMotion.calls.some((c) => c[0] === "rotate" && Math.abs(c[1] - fxA.wobbleRad) < 1e-6),
    true
  );
  const recReduced = recorder();
  renderWorld(
    recReduced.ctx,
    { avatar: av, balls: [], entities: [], topology: topo, localEffects: fxA },
    vp,
    cam,
    { prefersReducedMotion: true }
  );
  assert.equal(
    recReduced.calls.some((c) => c[0] === "rotate"),
    false,
    "prefersReducedMotion suppresses canvas rotation wobble"
  );

  // Being drunk on a chair with ZERO directional input still sways and triggers chair fall!
  let drunkChair = createAvatarState({
    x: 21.45,
    y: 43.6,
    z: SEAT_HEIGHT,
    onChairId: "reception_chair_1",
    drunkDegree: 0.9,
  });
  let fell = false;
  for (let i = 0; i < 10; i++) {
    const res = stepAvatar(drunkChair, { moveX: 0, moveY: 0 }, topo, 1 / 60, {
      nowMs: (i + 1) * 200,
      seed: 12345 + i,
    });
    drunkChair = res.avatar;
    if (drunkChair.posture === "fall") {
      fell = true;
      break;
    }
  }
  assert.equal(fell, true, "Drunk sway on chair triggers heavy fall even with zero directional input");
});

test("oracle: FieldB walls enforce takeoff-only running+timed jump (blocking mid-air Shift latch) while all 3 gates traverse cleanly", () => {
  const topo = createTopology({ soccerWallRaised: true });

  // 1. Running + timed jump clears FieldB West AND South walls
  let runner = createAvatarState({ x: 47.0, y: 24.5, facing: "E" });
  let crossedWest = false;
  for (let f = 0; f < 45; f++) {
    runner = stepAvatar(runner, { moveX: 1, moveY: 0, run: true, jump: f === 0 }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    }).avatar;
    assert.notEqual(runner.posture, "fall");
    if (runner.x > 49.5) crossedWest = true;
  }
  assert.equal(crossedWest, true, "Running + timed jump vaults FieldB West wall");

  let southRunner = createAvatarState({ x: 52.0, y: 37.8, facing: "N" });
  let crossedSouth = false;
  for (let f = 0; f < 45; f++) {
    southRunner = stepAvatar(southRunner, { moveX: 0, moveY: -1, run: true, jump: f === 0 }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    }).avatar;
    assert.notEqual(southRunner.posture, "fall");
    if (southRunner.y < 35.3) crossedSouth = true;
  }
  assert.equal(crossedSouth, true, "Running + timed jump vaults FieldB South wall");

  // 2. Genuine running jump (run=true at takeoff) releasing Shift mid-air STILL clears wall
  let releaseRunner = createAvatarState({ x: 47.0, y: 24.5, facing: "E" });
  let releaseCleared = false;
  for (let f = 0; f < 45; f++) {
    releaseRunner = stepAvatar(
      releaseRunner,
      { moveX: 1, moveY: 0, run: f === 0, jump: f === 0 },
      topo,
      1 / 60,
      { nowMs: f * 16.6667 }
    ).avatar;
    assert.notEqual(releaseRunner.posture, "fall");
    if (releaseRunner.x > 49.5) releaseCleared = true;
  }
  assert.equal(releaseCleared, true, "Takeoff run persists over wall even if Shift released mid-air");

  // 3. Walking jump (run=false at takeoff) CANNOT cheese clearance by holding Shift mid-air (A4-S03)!
  let latchWalk = createAvatarState({ x: 47.5, y: 24.5, facing: "E" });
  let latchTripped = false;
  for (let f = 0; f < 45; f++) {
    latchWalk = stepAvatar(
      latchWalk,
      { moveX: 1, moveY: 0, run: f >= 1, jump: f === 0 },
      topo,
      1 / 60,
      { nowMs: f * 16.6667 }
    ).avatar;
    if (latchWalk.posture === "fall") {
      latchTripped = true;
      assert.equal(latchWalk.z, 0);
      assert.equal(latchWalk.vz, 0);
      assert.ok(latchWalk.x < 48.9);
      break;
    }
  }
  assert.equal(latchTripped, true, "Walking takeoff cannot latch Shift mid-air to bypass FieldB wall");

  // 4. Walking jump against FieldB South wall also trips & drops cleanly to z=0
  let southWalker = createAvatarState({ x: 52.0, y: 37.2, facing: "N" });
  let southTripped = false;
  for (let f = 0; f < 45; f++) {
    southWalker = stepAvatar(southWalker, { moveX: 0, moveY: -1, run: false, jump: f === 0 }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    }).avatar;
    if (southWalker.posture === "fall") {
      southTripped = true;
      assert.equal(southWalker.z, 0);
      break;
    }
  }
  assert.equal(southTripped, true, "Walking jump against FieldB South wall triggers fall");

  // 5. Mistimed late running jump (z < 1.1 at wall) falls too
  let lateRunner = createAvatarState({ x: 48.45, y: 24.5, facing: "E" });
  let lateTripped = false;
  for (let f = 0; f < 10; f++) {
    lateRunner = stepAvatar(lateRunner, { moveX: 1, moveY: 0, run: true, jump: f === 0 }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    }).avatar;
    if (lateRunner.posture === "fall") {
      lateTripped = true;
      assert.equal(lateRunner.z, 0);
      break;
    }
  }
  assert.equal(lateTripped, true, "Mistimed late running jump falls safely");

  // 6. All 3 FieldB gates traverse cleanly without falling & slower than running jump
  let gate1Steps = 0;
  let gw1 = createAvatarState({ x: 47.0, y: 26.1, facing: "E" });
  for (let f = 0; f < 60; f++) {
    gw1 = stepAvatar(gw1, { moveX: 1, moveY: 0, run: true }, topo, 1 / 60, { nowMs: f * 16.6667 }).avatar;
    assert.notEqual(gw1.posture, "fall");
    gate1Steps += 1;
    if (gw1.x > 49.5) break;
  }
  assert.ok(gw1.x > 49.5, "fieldb_gate_w_n crosses cleanly");

  let gw2 = createAvatarState({ x: 47.0, y: 33.9, facing: "E" });
  for (let f = 0; f < 60; f++) {
    gw2 = stepAvatar(gw2, { moveX: 1, moveY: 0, run: true }, topo, 1 / 60, { nowMs: f * 16.6667 }).avatar;
    assert.notEqual(gw2.posture, "fall");
    if (gw2.x > 49.5) break;
  }
  assert.ok(gw2.x > 49.5, "fieldb_gate_w_s crosses cleanly");

  let gw3 = createAvatarState({ x: 55.5, y: 37.8, facing: "N" });
  for (let f = 0; f < 60; f++) {
    gw3 = stepAvatar(gw3, { moveX: 0, moveY: -1, run: true }, topo, 1 / 60, { nowMs: f * 16.6667 }).avatar;
    assert.notEqual(gw3.posture, "fall");
    if (gw3.y < 35.3) break;
  }
  assert.ok(gw3.y < 35.3, "fieldb_gate_s crosses cleanly");

  let jumpRunner = createAvatarState({ x: 47.0, y: 24.5, facing: "E" });
  let jumpSteps = 0;
  for (let f = 0; f < 60; f++) {
    jumpRunner = stepAvatar(jumpRunner, { moveX: 1, moveY: 0, run: true, jump: f === 0 }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    }).avatar;
    jumpSteps += 1;
    if (jumpRunner.x > 49.5) break;
  }
  assert.ok(gate1Steps > jumpSteps, `Gate crossing (${gate1Steps}) slower than running jump (${jumpSteps})`);
});

// ============================================================================
// 4. 2D+Z Soccer Physics & Zero Invisible Air Ceilings
// ============================================================================

test("oracle: soccer balls travel across rooms, score in 4 nets (rejecting rear-net shots), dribble, clear air walls, and sanitize NaN/Infinity/1e6", () => {
  const topo = createTopology({ soccerWallRaised: true });

  // 1. All 4 nets detect front-mouth goals cleanly
  const shots = [
    { start: [35.5, 30.0], dx: -1, expectedNet: "net_a_west" },
    { start: [44.5, 30.0], dx: 1, expectedNet: "net_a_east" },
    { start: [51.2, 30.0], dx: -1, expectedNet: "net_b_west" },
    { start: [59.8, 30.0], dx: 1, expectedNet: "net_b_east" },
  ];
  for (const shot of shots) {
    let ball = createBall(`b-${shot.expectedNet}`, shot.start[0], shot.start[1], 0);
    ball = kickBall(ball, createAvatarState({ x: shot.start[0] - shot.dx * 0.5, y: shot.start[1] }), {
      dx: shot.dx,
      dy: 0,
      speed: 10,
      force: true,
    }).ball;
    let scored = null;
    for (let f = 0; f < 60; f++) {
      const res = stepBall(ball, topo, 1 / 60);
      ball = res.ball;
      const g = res.events.find((e) => e.type === "goal");
      if (g) scored = g.netId;
    }
    assert.equal(scored, shot.expectedNet, `Scored in ${shot.expectedNet}`);
  }

  // 1b. Rear-of-net shot (into back of net_a_west from x=32.5 heading East) deflects without scoring
  let rearBall = createBall("b-rear", 32.5, 30.0, 0, { vx: 10, vy: 0 });
  let rearGoals = 0;
  for (let f = 0; f < 30; f++) {
    const res = stepBall(rearBall, topo, 1 / 60);
    rearBall = res.ball;
    rearGoals += res.events.filter((e) => e.type === "goal").length;
  }
  assert.equal(rearGoals, 0, "Rear-of-net exterior hit must not award a goal");
  assert.ok(rearBall.x <= 33.2, "Rear-of-net hit deflects west of net exterior");

  // 2. Ground ball rebounds off raised FieldB wall; airborne lofted ball clears cleanly; lowered wall lets ground pass
  let groundBall = createBall("ground", 48.0, 24.5, 0, { vx: 8, vy: 0 });
  for (let f = 0; f < 25; f++) groundBall = stepBall(groundBall, topo, 1 / 60).ball;
  assert.ok(groundBall.x < 48.9 && groundBall.vx < 0, "Ground ball rebounds off raised FieldB wall");

  const loweredTopo = createTopology({ soccerWallRaised: false });
  let freeBall = createBall("free", 48.0, 24.5, 0, { vx: 8, vy: 0 });
  for (let f = 0; f < 25; f++) freeBall = stepBall(freeBall, loweredTopo, 1 / 60).ball;
  assert.ok(freeBall.x > 49.5, "Lowered FieldB walls allow ground balls straight across");

  let airBall = createBall("air", 47.2, 24.5, 0);
  airBall = kickBall(airBall, createAvatarState({ x: 46.8, y: 24.5 }), {
    dx: 1,
    dy: 0,
    speed: 11,
    loft: true,
    vz: 10.5,
  }).ball;
  for (let f = 0; f < 40; f++) airBall = stepBall(airBall, topo, 1 / 60).ball;
  assert.ok(airBall.x > 50.0, `Airborne lofted ball cleared FieldB wall cleanly (x=${airBall.x})`);

  // 3. Cross-room ball travel: BigRoom -> Reception
  let wanderBall = createBall("wander", 31.5, 42.0, 0, { vx: -12, vy: 0 });
  let enteredReception = false;
  for (let f = 0; f < 90; f++) {
    wanderBall = stepBall(wanderBall, topo, 1 / 60).ball;
    if (wanderBall.room === "Reception") enteredReception = true;
  }
  assert.equal(enteredReception, true, "Ball travels freely across open rooms into Reception");

  // 4. Double-lobbed extreme Z ball MUST NOT tunnel through solid walls (height: Infinity) or LockedRoom
  let lobBall = createBall("double-lob", 31.2, 4.0, 1.5, { vx: -10, vy: 0, vz: 14 });
  lobBall = kickBall(lobBall, createAvatarState({ x: 31.8, y: 4.0, z: 1.5 }), {
    dx: -1,
    dy: 0,
    speed: 14,
    loft: true,
    vz: 10,
    force: true,
  }).ball;
  let maxZ = 0;
  for (let f = 0; f < 90; f++) {
    lobBall = stepBall(lobBall, topo, 1 / 60).ball;
    maxZ = Math.max(maxZ, lobBall.z);
    assert.notEqual(lobBall.room, "LockedRoom");
    assert.ok(lobBall.x >= 30.0);
  }
  assert.ok(maxZ > 3.5);

  // 5. stepSoccerWorld dribbling + ignoring NaN avatars cleanly
  const dribbleRes = stepSoccerWorld(
    [createBall("drib", 40.3, 30.0, 0)],
    [
      { id: "bad-av", x: NaN, y: Infinity, vx: NaN },
      createAvatarState({ id: "hero", x: 40.0, y: 30.0, vx: 6, vy: 0, facing: "E" }),
    ],
    topo,
    1 / 60
  );
  assert.equal(dribbleRes.events.some((e) => e.type === "dribble" && e.avatarId === "hero"), true);
  assert.ok(Number.isFinite(dribbleRes.balls[0].x) && dribbleRes.balls[0].vx > 4.0);

  // 6. Degenerate NaN / Infinity / 1e6 velocity sanitization & MAX_SUBSTEPS anti-DoS
  const badBall = createBall("bad", NaN, Infinity, -5, { vx: NaN, vy: Infinity, vz: -Infinity });
  for (const k of ["x", "y", "z", "vx", "vy", "vz"]) {
    assert.ok(Number.isFinite(badBall[k]), `createBall ${k} must be finite`);
  }
  const badKick = kickBall(badBall, createAvatarState({ x: 39.5, y: 30 }), {
    dx: 1,
    dy: 0,
    vz: NaN,
    speed: Infinity,
    loft: false,
    force: true,
  });
  assert.ok(Number.isFinite(badKick.ball.vz) && Number.isFinite(badKick.ball.vx));
  assert.equal(kickBall({ id: "x", x: NaN, y: NaN, z: 0 }, createAvatarState()).kicked, false);

  const infStep = stepBall({ ...createBall("inf", 40, 30, 0), vx: NaN, vy: Infinity, z: Infinity }, topo, 1 / 60).ball;
  assert.ok(Number.isFinite(infStep.x) && Number.isFinite(infStep.y) && Number.isFinite(infStep.z));

  const t0 = performance.now();
  const extremeStep = stepBall({ ...createBall("fast", 40, 30, 0), vx: 1e6, vy: 1e6 }, topo, 0.1).ball;
  const elapsedMs = performance.now() - t0;
  assert.ok(elapsedMs < 25, `Extreme velocity stepBall capped by MAX_SUBSTEPS=${MAX_SUBSTEPS} (${elapsedMs.toFixed(2)}ms)`);
  assert.ok(Number.isFinite(extremeStep.x) && Number.isFinite(extremeStep.y));
  assert.ok(Math.hypot(extremeStep.vx, extremeStep.vy) <= MAX_BALL_SPEED + 1e-6);
});

// ============================================================================
// 5. Camera Wall-Clamp & Arcade/Backroom Thin-Wall Pan
// ============================================================================

test("oracle: camera clamps walls & 16:10/4:3 spawns, executes smooth Arcade<->Backroom pan, matches renderWorld transform, and handles degenerate inputs", () => {
  const topo = createTopology();

  // Desktop 1280x720 -> viewW = 20 (> 12 tiles Backroom width)
  const vpDesktop = computeViewportScale(1280, 720);
  let cam = createCameraState({ ...vpDesktop, room: "Arcade" });
  cam = stepCamera(cam, { x: 16, y: 15, room: "Arcade" }, vpDesktop, topo, 16.6, { snap: true }).camState;
  assert.equal(cam.x, 0, "Arcade clamps inside [0..18] so Backroom stays occluded");

  // Cross threshold x=18 into Backroom
  const midPan = stepCamera(cam, { x: 18.4, y: 15, room: "Backroom" }, vpDesktop, topo, 210).camState;
  assert.equal(midPan.panActive, true, "Threshold pan active midway across thin wall");
  assert.ok(midPan.x > 0 && midPan.x < 10);

  const endPan = stepCamera(midPan, { x: 18.4, y: 15, room: "Backroom" }, vpDesktop, topo, 250).camState;
  assert.equal(endPan.panActive, false);
  assert.equal(endPan.x + endPan.viewW, 30, "Backroom East wall x=30 flush without overshooting into BigRoom");
  assert.ok(18.4 >= endPan.x && 18.4 <= endPan.x + endPan.viewW);

  // Reverse Backroom -> Arcade smooth pan returns smoothly back to x = 0
  const revMid = stepCamera(endPan, { x: 16.5, y: 15, room: "Arcade" }, vpDesktop, topo, 210).camState;
  assert.equal(revMid.panActive, true);
  assert.ok(revMid.x > 0 && revMid.x < 10);
  const revEnd = stepCamera(revMid, { x: 16.5, y: 15, room: "Arcade" }, vpDesktop, topo, 250).camState;
  assert.equal(revEnd.panActive, false);
  assert.equal(revEnd.x, 0);

  // Narrow portrait phone (360x640 -> viewW < 12 tiles)
  const vpPhone = computeViewportScale(360, 640);
  assert.ok(vpPhone.viewW < 12);
  let phoneCam = createCameraState({ ...vpPhone, room: "Arcade" });
  phoneCam = stepCamera(phoneCam, { x: 17.5, y: 15, room: "Arcade" }, vpPhone, topo, 16.6, { snap: true }).camState;
  phoneCam = stepCamera(phoneCam, { x: 18.3, y: 15, room: "Backroom" }, vpPhone, topo, 500).camState;
  assert.ok(phoneCam.x >= 18);
  assert.ok(18.3 >= phoneCam.x && 18.3 <= phoneCam.x + phoneCam.viewW);

  // Closed NERoom gate clamps camera inside [30..64] x [0..22]
  const closedNeTopo = createTopology({ neGateClosed: true });
  const neCam = stepCamera(
    createCameraState(vpDesktop),
    { x: 45, y: 18, room: "NERoom" },
    vpDesktop,
    closedNeTopo,
    0,
    { snap: true }
  ).camState;
  assert.ok(neCam.x >= 30 && neCam.x + neCam.viewW <= HOTEL_WIDTH);
  assert.ok(neCam.y >= 0 && neCam.y + neCam.viewH <= 22);

  // Tall 16:10 (3840x2400 -> viewH = 37.5) & 4:3 (viewW = 60, viewH = 45) spawn clamps keep y >= 22
  // and release smoothly when stepping North into PlantHall
  for (const vp of [
    computeViewportScale(3840, 2400),
    { scale: 1, width: 1920, height: 1440, viewW: 60, viewH: 45 },
  ]) {
    const initState = createCameraState({ ...vp, room: "Reception" });
    assert.ok(initState.y >= 22);
    const snapped = stepCamera(initState, { ...RECEPTION_SPAWN }, vp, topo, 0, { snap: true }).camState;
    assert.ok(snapped.y >= 22, `Spawn camera top ${snapped.y} stays >= 22`);
    const movedPlantHall = stepCamera(snapped, { x: 20, y: 27, room: "PlantHall" }, vp, topo, 100).camState;
    assert.ok(movedPlantHall.y < snapped.y, "Entering PlantHall transitions camera north smoothly");
  }

  // Reduced motion snaps immediately in 1 frame
  const snapCam = stepCamera(
    createCameraState({ ...vpDesktop, room: "Arcade", x: 0 }),
    { x: 18.4, y: 15, room: "Backroom" },
    vpDesktop,
    topo,
    16.6,
    { prefersReducedMotion: true }
  ).camState;
  assert.equal(snapCam.x, 10);
  assert.equal(snapCam.panActive, false);

  // worldToScreen parity against actual renderWorld Canvas 2D transform (avoids formula tautology)
  const rec = recorder();
  const av = createAvatarState({ id: "cam-hero", x: 24.5, y: 16.0, z: 0.75, room: "Backroom" });
  renderWorld(rec.ctx, { avatar: av, balls: [], entities: [], topology: topo }, vpDesktop, endPan);
  rec.balanced();
  const expectedScreen = worldToScreen(endPan, av.x, av.y, av.z);
  const avatarTranslate = rec.calls.find(
    (c) => c[0] === "translate" && Math.abs(c[1] - av.x * TILE_PX) < 1e-6 && Math.abs(c[2] - (av.y - av.z) * TILE_PX) < 1e-6
  );
  assert.ok(avatarTranslate, "renderWorld draws avatar body at world coords matching worldToScreen + camera origin");
  assert.ok(Math.abs(avatarTranslate[1] - endPan.x * TILE_PX - expectedScreen.screenX) < 1e-9);
  assert.ok(Math.abs(avatarTranslate[2] - endPan.y * TILE_PX - expectedScreen.screenY) < 1e-9);

  // screenToWorld CSS-scaled round-trip + zero-width degenerate safety
  const cssMetrics = {
    rectLeft: 40,
    rectTop: 20,
    rectWidth: 320,
    rectHeight: 180,
    offsetWidth: 320,
    offsetHeight: 180,
    clientWidth: 320,
    clientHeight: 180,
    canvasWidth: vpDesktop.width,
    canvasHeight: vpDesktop.height,
    clientLeft: 0,
    clientTop: 0,
  };
  const ptZeroZ = worldToScreen(endPan, 24.5, 16.0, 0);
  const clientX = cssMetrics.rectLeft + ptZeroZ.screenX * (cssMetrics.clientWidth / cssMetrics.canvasWidth);
  const clientY = cssMetrics.rectTop + ptZeroZ.screenY * (cssMetrics.clientHeight / cssMetrics.canvasHeight);
  const back = screenToWorld(endPan, clientX, clientY, cssMetrics);
  assert.ok(Math.abs(back.tileX - 24.5) < 1e-9 && Math.abs(back.tileY - 16.0) < 1e-9);

  // Degenerate camera / metric resilience
  const negCam = createCameraState({ viewW: -10, viewH: 0 });
  assert.ok(negCam.viewW > 0 && negCam.viewH > 0);
  const badStep = stepCamera({ x: NaN, y: Infinity, viewW: -5, panActive: true, panDurationMs: NaN }, null, null, null, NaN, {
    panDurationMs: NaN,
  });
  assert.ok(Number.isFinite(badStep.camState.x) && Number.isFinite(badStep.camState.y) && Number.isFinite(badStep.ox));
  const badWts = worldToScreen({ x: NaN, y: Infinity }, NaN, 10, Infinity);
  assert.ok(Number.isFinite(badWts.screenX) && Number.isFinite(badWts.screenY));
  const zeroClient = screenToWorld(endPan, 100, 100, { rectWidth: 100, rectHeight: 100, clientWidth: 0, clientHeight: 0 });
  assert.ok(Number.isFinite(zeroClient.tileX) && Number.isFinite(zeroClient.tileY));
});

// ============================================================================
// 6. Multi-Source Input, Release Safety, 200% Zoom & Accessible DOM Landmarks
// ============================================================================

test("oracle: input handles multi-source owners, setPointerCapture failures, touch-only modal recovery, detached buttons, Enter buttons, and stick NaN", () => {
  const ctrl = createInputController();
  ctrl.press("key:ShiftLeft", "run");
  ctrl.press("key:ShiftRight", "run");
  ctrl.release("key:ShiftLeft");
  assert.equal(ctrl.sample().run, true, "Releasing ShiftLeft keeps ShiftRight run active");
  ctrl.release("key:ShiftRight");
  assert.equal(ctrl.sample().run, false);

  // Opposite-key cancellation
  ctrl.press("key:KeyW", "N");
  ctrl.press("key:KeyS", "S");
  assert.equal(ctrl.sample().moveY, 0);
  ctrl.release("key:KeyS");
  assert.equal(ctrl.sample().moveY, -1);

  // Stick deadzone (<10px), sprint (>=48px), and NaN/Infinity reset
  ctrl.cancelAll();
  ctrl.setStick(5, 6);
  assert.deepEqual([ctrl.sample().moveX, ctrl.sample().moveY, ctrl.sample().run], [0, 0, false]);
  ctrl.setStick(52, 0);
  assert.equal(ctrl.sample().moveX, 1);
  assert.equal(ctrl.sample().run, true);
  ctrl.setStick(NaN, 15);
  assert.deepEqual([ctrl.sample().moveX, ctrl.sample().moveY, ctrl.sample().stickActive], [0, 0, false]);
  ctrl.setStick(Infinity, Infinity);
  assert.deepEqual([ctrl.sample().moveX, ctrl.sample().moveY, ctrl.sample().stickActive], [0, 0, false]);
  ctrl.setStick(Number.MAX_VALUE, Number.MAX_VALUE);
  assert.deepEqual([ctrl.sample().moveX, ctrl.sample().moveY, ctrl.sample().stickActive], [0, 0, false]);

  // DOM blur / bfcache pagehide / visibilitychange / modal / disconnect release
  for (const trigger of [
    (dom) => dom.win.dispatchEvent(new Event("blur")),
    (dom) => dom.win.dispatchEvent(Object.assign(new Event("pagehide"), { persisted: true })),
    (dom) => {
      dom.doc.hidden = true;
      dom.doc.dispatchEvent(new Event("visibilitychange"));
    },
    (dom) => {
      dom.setModalOpen(true);
      dom.doc.dispatchEvent(Object.assign(new Event("keydown"), { code: "KeyW", key: "w" }));
    },
    (dom) => {
      dom.canvas.isConnected = false;
      dom.doc.dispatchEvent(Object.assign(new Event("keydown"), { code: "KeyW", key: "w" }));
    },
  ]) {
    const dom = makeFakeDom();
    const localCtrl = createInputController();
    const binding = attachInputDom({ controller: localCtrl, canvas: dom.canvas, win: dom.win, doc: dom.doc });
    dom.doc.dispatchEvent(Object.assign(new Event("keydown"), { code: "KeyD", key: "d" }));
    assert.equal(localCtrl.sample().moveX, 1);
    trigger(dom);
    assert.equal(localCtrl.sample().moveX, 0);
    assert.equal(localCtrl.getOwnersSize(), 0);
    binding.destroy();
  }

  // setPointerCapture failure deduplication on run_toggle, jump, and N + keyboard Enter/Space on buttons
  const domCap = makeFakeDom();
  const capCtrl = createInputController();
  const capAcc = createAccessibleControls(domCap.doc, domCap.root, capCtrl, { canvas: domCap.canvas, win: domCap.win });
  const capBtns = capAcc.element.querySelectorAll("button[data-action]");
  const runToggleBtn = capBtns.find((b) => b.dataset.action === "run_toggle");
  const jumpCapBtn = capBtns.find((b) => b.dataset.action === "jump");
  const northCapBtn = capBtns.find((b) => b.dataset.action === "N");
  for (const b of [runToggleBtn, jumpCapBtn, northCapBtn]) {
    b.setPointerCapture = () => {
      throw new Error("InvalidStateError");
    };
  }

  // run_toggle: pointerdown -> pointerup -> click(detail:1) must NOT double-toggle back to false!
  runToggleBtn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 3 }));
  runToggleBtn.dispatchEvent(Object.assign(new Event("pointerup"), { button: 0, pointerId: 3 }));
  runToggleBtn.dispatchEvent(Object.assign(new Event("click"), { detail: 1 }));
  assert.equal(runToggleBtn.getAttribute("aria-pressed"), "true");
  assert.equal(capCtrl.sample().run, true, "run_toggle stays active when setPointerCapture throws");

  // jump: pointerdown -> pointerup -> consumeEdges -> click(detail:1) suppressed; click(detail:0) fires once!
  jumpCapBtn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 4 }));
  jumpCapBtn.dispatchEvent(Object.assign(new Event("pointerup"), { button: 0, pointerId: 4 }));
  assert.equal(capCtrl.consumeEdges().jump, true);
  jumpCapBtn.dispatchEvent(Object.assign(new Event("click"), { detail: 1 }));
  assert.equal(capCtrl.sample().jumpPressed, false, "Synthetic pointer click deduplicated even when setPointerCapture throws");
  jumpCapBtn.dispatchEvent(Object.assign(new Event("click"), { detail: 0 }));
  assert.equal(capCtrl.consumeEdges().jump, true, "Keyboard click (detail=0) activates jump");

  // N button holds despite throwing setPointerCapture and clears on pointerup
  northCapBtn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 5 }));
  assert.equal(capCtrl.sample().moveY, -1);
  northCapBtn.dispatchEvent(Object.assign(new Event("pointerup"), { button: 0, pointerId: 5 }));
  assert.equal(capCtrl.sample().moveY, 0);

  // Keyboard Enter & Space on button-like targets must NOT be prevented from triggering click
  for (const [code, key] of [
    ["Enter", "Enter"],
    ["Space", " "],
  ]) {
    let prevented = false;
    const ev = Object.assign(new Event("keydown"), {
      code,
      key,
      preventDefault: () => {
        prevented = true;
      },
    });
    Object.defineProperty(ev, "target", { value: runToggleBtn, configurable: true });
    domCap.doc.dispatchEvent(ev);
    assert.equal(prevented, false, `${code} on button target must let browser emit click`);
  }
  // Keyboard Enter on non-button canvas triggers action cleanly
  const enterEv = Object.assign(new Event("keydown"), { code: "Enter", key: "Enter", preventDefault() {} });
  Object.defineProperty(enterEv, "target", { value: domCap.canvas, configurable: true });
  domCap.doc.dispatchEvent(enterEv);
  assert.equal(capCtrl.consumeEdges().action, true, "Enter on canvas fires action");
  domCap.doc.dispatchEvent(Object.assign(new Event("keyup"), { code: "Enter", key: "Enter" }));

  // Touch-only modal recovery (zero keydown events!)
  domCap.setModalOpen(true);
  domCap.canvas.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 7, clientX: 50, clientY: 50 }));
  assert.equal(capCtrl.sample().moveY, 0);
  domCap.setModalOpen(false);
  northCapBtn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 8 }));
  assert.equal(capCtrl.sample().moveY, -1, "Touch button recovers immediately after modal closes without keydown");
  northCapBtn.dispatchEvent(Object.assign(new Event("pointerup"), { button: 0, pointerId: 8 }));
  domCap.canvas.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 9, clientX: 100, clientY: 100 }));
  domCap.canvas.dispatchEvent(Object.assign(new Event("pointermove"), { pointerId: 9, clientX: 124, clientY: 100 }));
  assert.equal(capCtrl.sample().moveX, 1, "Canvas touch stick recovers cleanly without keydown");
  assert.equal(capCtrl.sample().stickActive, true);
  domCap.canvas.dispatchEvent(Object.assign(new Event("pointerup"), { pointerId: 9 }));

  // Detached control button / disconnected controlsRoot cleanup
  northCapBtn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 21 }));
  assert.equal(capCtrl.sample().moveY, -1);
  northCapBtn.isConnected = false;
  assert.equal(capCtrl.sample().moveY, 0, "Detached button releases held pointer automatically");
  assert.equal(capCtrl.getOwnersSize(), 0);
  northCapBtn.isConnected = true;

  northCapBtn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 22 }));
  capAcc.element.isConnected = false;
  assert.equal(capCtrl.getOwnersSize(), 0, "Disconnected controlsRoot releases all held buttons");
  capAcc.destroy();

  // Simultaneous multi-touch + keyboard retention
  const dom = makeFakeDom();
  const multiCtrl = createInputController();
  const acc = createAccessibleControls(dom.doc, dom.root, multiCtrl, { canvas: dom.canvas, win: dom.win });
  const northBtn = acc.element.querySelectorAll("button[data-action]").find((b) => b.dataset.action === "N");
  const jumpBtn = acc.element.querySelectorAll("button[data-action]").find((b) => b.dataset.action === "jump");
  northBtn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 11 }));
  dom.doc.dispatchEvent(Object.assign(new Event("keydown"), { code: "KeyW", key: "w" }));
  jumpBtn.dispatchEvent(Object.assign(new Event("pointerdown"), { button: 0, pointerId: 12 }));
  assert.equal(multiCtrl.sample().moveY, -1);
  assert.equal(multiCtrl.sample().jumpPressed, true);
  northBtn.dispatchEvent(Object.assign(new Event("pointerup"), { button: 0, pointerId: 11 }));
  assert.equal(multiCtrl.sample().moveY, -1, "Releasing pointer 11 preserves keyboard KeyW North");
  acc.destroy();
});

test("oracle: 200% desktop zoom stays desktop mode, thumbstick is aria-hidden, and accessible landmarks handle announce/interact/discovery filter", () => {
  const desktopZoomWin = {
    innerWidth: 640,
    matchMedia: (q) => ({ matches: q === "(hover: none) and (pointer: coarse)" ? false : false }),
  };
  assert.equal(detectTouchControlsMode({ win: desktopZoomWin }), "desktop");

  const phoneTouchWin = {
    innerWidth: 390,
    matchMedia: (q) => ({ matches: q === "(hover: none) and (pointer: coarse)" }),
  };
  assert.equal(detectTouchControlsMode({ win: phoneTouchWin }), "touch");

  const dom = makeFakeDom();
  const ctrl = createInputController();
  const controls = createAccessibleControls(dom.doc, dom.root, ctrl, { canvas: dom.canvas, win: dom.win });
  assert.equal(controls.stickEl.getAttribute("aria-hidden"), "true");
  controls.announce("Entered Reception");
  assert.equal(controls.statusEl.textContent, "Entered Reception");

  const topo = createTopology();
  const nearbyUndiscovered = getNearbyAccessibleTargets({ x: 17.5, y: 15 }, topo, 4.5, {
    discoveredRooms: new Set(["Arcade"]),
    excludeUndiscovered: true,
  });
  assert.equal(nearbyUndiscovered.some((t) => t.room === "Backroom" || t.room === "LockedRoom"), false);

  const nearbyDiscovered = getNearbyAccessibleTargets({ x: 25.0, y: 14.0 }, topo, 4.5, {
    discoveredRooms: new Set(["Arcade", "Backroom"]),
    excludeUndiscovered: true,
  });
  assert.ok(nearbyDiscovered.some((t) => t.id === "backroom_pool_table"), "Discovered Backroom target visible");
  assert.equal(nearbyDiscovered.some((t) => t.room === "LockedRoom"), false, "LockedRoom always hidden");

  let interactedId = null;
  const list = renderAccessibleLandmarks(dom.doc, dom.root, {
    room: "Reception",
    landmarks: topo.getLandmarks({ room: "Reception" }),
    onInteract: (lm) => {
      interactedId = lm.id;
    },
  });
  assert.equal(dom.root.getAttribute("data-super-room"), "Reception");
  assert.ok(list.hasAttribute("data-super-landmarks"));
  const items = list.querySelectorAll("[data-landmark-id]");
  const deskItem = items.find((el) => el.getAttribute("data-landmark-id") === "reception_desk");
  assert.ok(deskItem);
  deskItem.children[0].dispatchEvent(new Event("click"));
  assert.equal(interactedId, "reception_desk");
  controls.destroy();
});

// ============================================================================
// 7. Renderer Balance, Occlusion Shroud, 60Hz/30Hz Scheduler, Reduced-Motion Loop, Snapshot & Latency
// ============================================================================

test("oracle: renderer culls NaN/Infinity items, paints Backroom shroud distinctively, recovers 30Hz->60Hz at 0ms, and halts reduced-motion RAF loop", () => {
  const topo = createTopology();
  const vp = computeViewportScale(1920, 1080);

  // 1. Distinct Backroom shroud verification: painted in Arcade, omitted in Backroom (LockedRoom always shrouded)
  const palette = { LockedRoom: "#111111", shroud: "#dead01" };
  const arcadeRec = recorder();
  const arcAv = createAvatarState({ id: "hero", room: "Arcade", x: 16, y: 15 });
  const arcCam = stepCamera(createCameraState(vp), arcAv, vp, topo, 0, { snap: true }).camState;
  renderWorld(
    arcadeRec.ctx,
    {
      avatar: arcAv,
      balls: [{ id: "bad-ball", x: NaN, y: 15, z: 0 }, createBall("ok-ball", 12, 3, 0)],
      entities: [{ id: "bad-ent", x: 12, y: Infinity }],
      topology: topo,
    },
    vp,
    arcCam,
    { palette }
  );
  arcadeRec.balanced();
  const shroudIdx = arcadeRec.calls.findIndex(
    (c) => c[0] === "fillRect" && c[1] === 18 * TILE_PX && c[2] === 8 * TILE_PX && c[5] === "#dead01"
  );
  const lastPropIdx = arcadeRec.calls.reduce((acc, c, idx) => (c[0] === "fillRect" && c[5] !== "#dead01" ? idx : acc), -1);
  assert.ok(shroudIdx > lastPropIdx, "Backroom shroud covers unentered Backroom AFTER props");
  assert.equal(
    arcadeRec.calls.some((c) => c[0] === "arc" && c[1] === 0 && c[2] === 0),
    false,
    "NaN ball culled cleanly instead of drawing phantom ball at (0,0)"
  );
  assert.equal(
    arcadeRec.calls.some((c) => c[0] === "translate" && c[1] === 0 && c[2] === 0),
    false,
    "Infinity entity culled cleanly instead of drawing phantom avatar at (0,0)"
  );

  const brRec = recorder();
  const brAv = createAvatarState({ id: "hero", room: "Backroom", x: 24, y: 14 });
  const brCam = stepCamera(createCameraState(vp), brAv, vp, topo, 0, { snap: true }).camState;
  renderWorld(brRec.ctx, { avatar: brAv, balls: [], entities: [], topology: topo }, vp, brCam, { palette });
  brRec.balanced();
  assert.equal(
    brRec.calls.some(
      (c) => c[0] === "fillRect" && c[1] === 18 * TILE_PX && c[2] === 8 * TILE_PX && c[5] === "#dead01"
    ),
    false,
    "Backroom shroud lifted once inside Backroom"
  );
  assert.equal(
    brRec.calls.some(
      (c) => c[0] === "fillRect" && c[1] === 20 * TILE_PX && c[2] === 0 && c[5] === "#dead01"
    ),
    true,
    "LockedRoom remains shrouded even inside Backroom"
  );

  // Y-sorted draw order: North -> South
  const yOrder = [];
  const sortRec = recorder();
  renderWorld(
    sortRec.ctx,
    {
      avatar: brAv,
      balls: [],
      entities: [
        createAvatarState({ id: "peer-south", room: "Backroom", x: 24, y: 17 }),
        createAvatarState({ id: "peer-north", room: "Backroom", x: 24, y: 9 }),
      ],
      topology: topo,
    },
    vp,
    brCam,
    { drawAvatar: (_c, ent) => yOrder.push(ent.id) }
  );
  sortRec.balanced();
  assert.deepEqual(yOrder, ["peer-north", "hero", "peer-south"]);

  // Null/zero canvas degrades cleanly
  assert.equal(renderWorld(null, {}, vp, brCam).skipped, true);
  assert.equal(renderWorld(brRec.ctx, {}, { width: 0, height: 0 }, brCam).skipped, true);

  // 2. FrameScheduler 60Hz -> 30Hz alternation -> 0ms fast-frame recovery -> 60Hz
  const sched = createFrameScheduler();
  assert.equal(sched.getEffectiveHz(), 60);
  sched.step(0, null, true);
  sched.step(17, 22, true);
  sched.step(34, 25, true);
  const slowed = sched.step(51, 21, true);
  assert.equal(slowed.effectiveHz, 30, "Auto-fallback to 30Hz after 3 slow frames");
  // Verify 30Hz actually alternates draw/skip across 16.7ms intervals (lastDrawMs=34 -> skip@51, draw@67.7, skip@84.4, draw@101.1)
  const alt1 = sched.step(67.7, 0, true);
  const alt2 = sched.step(84.4, 0, true);
  const alt3 = sched.step(101.1, 0, true);
  assert.deepEqual([slowed.shouldDraw, alt1.shouldDraw, alt2.shouldDraw, alt3.shouldDraw], [false, true, false, true]);
  for (let i = 1; i <= 15; i++) {
    sched.step(101.1 + i * 16.7, 0, true);
  }
  assert.equal(sched.getEffectiveHz(), 60, "0ms fast frames recover 30Hz -> 60Hz");

  // 3. Reduced-motion scheduler & mountEngineLoop halt RAF cleanly (even after resize & dynamic query change!)
  const rmSched = createFrameScheduler({ prefersReducedMotion: true });
  const f0 = rmSched.step(0, 0, false);
  const f1 = rmSched.step(100, 0, false);
  const f2 = rmSched.step(116.7, 0, false);
  assert.equal(f0.requestIdleStop, true);
  assert.equal(f1.requestIdleStop, true);
  assert.equal(f1.shouldDraw, false);
  assert.equal(f2.requestIdleStop, true);
  rmSched.markDirty();
  const f3 = rmSched.step(133.4, 0, false);
  assert.equal(f3.shouldDraw, true);
  assert.equal(f3.requestIdleStop, true);
  assert.equal(shouldRequestIdleRaf({ prefersReducedMotion: true, moving: false, activeAnimation: false }), false);
  assert.equal(shouldRequestIdleRaf({ prefersReducedMotion: true, moving: true, activeAnimation: false }), true);

  // Real mountEngineLoop RAF mock test
  const rafQueue = [];
  let rafSeq = 1;
  let reducedMatches = true;
  let mqListener = null;
  let fakeTimeMs = 0;
  let drawCount = 0;
  const fakeWin = {
    performance: { now: () => fakeTimeMs },
    requestAnimationFrame: (cb) => {
      const id = rafSeq++;
      rafQueue.push({ id, cb });
      return id;
    },
    cancelAnimationFrame: (id) => {
      const idx = rafQueue.findIndex((r) => r.id === id);
      if (idx >= 0) rafQueue.splice(idx, 1);
    },
    matchMedia: () => ({
      get matches() {
        return reducedMatches;
      },
      addEventListener: (_t, fn) => {
        mqListener = fn;
      },
      removeEventListener: () => {
        mqListener = null;
      },
    }),
  };
  const loopRec = recorder();
  const fakeCanvas = {
    clientWidth: 1280,
    clientHeight: 720,
    width: 1280,
    height: 720,
    ownerDocument: { hidden: false, defaultView: fakeWin },
    getContext: () => loopRec.ctx,
  };
  let loopMoving = false;
  const loop = mountEngineLoop({
    canvas: fakeCanvas,
    win: fakeWin,
    doc: fakeCanvas.ownerDocument,
    onDraw: () => {
      drawCount += 1;
    },
    getFrame: () => ({
      avatar: brAv,
      balls: [],
      entities: [],
      topology: topo,
      camera: brCam,
      moving: loopMoving,
      activeAnimation: false,
    }),
  });
  const drainOne = (t) => {
    fakeTimeMs = t;
    const item = rafQueue.shift();
    if (item) item.cb(t);
  };
  assert.equal(rafQueue.length, 1);
  drainOne(0);
  assert.equal(drawCount, 1);
  assert.equal(rafQueue.length, 0, "Idle reduced-motion stops RAF after initial paint");

  fakeTimeMs = 100;
  loop.resize();
  assert.equal(rafQueue.length, 1);
  drainOne(116.7);
  assert.equal(drawCount, 2);
  assert.equal(rafQueue.length, 0, "resize() paints 1 dirty frame and stops RAF under reduced-motion");

  // Dynamic reduced-motion toggle false -> continuous RAF -> true -> stops RAF
  reducedMatches = false;
  mqListener?.();
  drainOne(133.4);
  assert.equal(rafQueue.length, 1, "Motion mode keeps continuous RAF running");
  reducedMatches = true;
  mqListener?.();
  drainOne(150.1);
  assert.equal(rafQueue.length, 0, "Dynamic reduced-motion enable stops RAF after 1 frame");
  loop.destroy();
});

test("oracle: createSuperEngine.getSnapshot() matches Contract 6 schema, installs debug hook, and meets <1ms p50 & <10ms p99 step latency", () => {
  const engine = createSuperEngine({
    clientWidth: 1280,
    clientHeight: 720,
    avatar: { onChairId: "reception_chair_1", x: 21.45, y: 43.6, z: SEAT_HEIGHT },
  });
  const fakeWin = {};
  engine.installPublicDebugHook(fakeWin);
  assert.ok(fakeWin.__superPublicDebug && typeof fakeWin.__superPublicDebug.getSnapshot === "function");

  const snap = fakeWin.__superPublicDebug.getSnapshot();
  const cam = engine.getCamera();
  const expectedScreen = worldToScreen(cam, snap.avatar.x, snap.avatar.y, snap.avatar.z);
  assert.equal(snap.instanceId, "super:official:v1");
  assert.equal(snap.room, "Reception");
  assert.ok(Number.isFinite(snap.avatar.x) && Number.isFinite(snap.avatar.y) && Number.isFinite(snap.avatar.z));
  assert.ok(Number.isFinite(snap.avatar.screenX) && Number.isFinite(snap.avatar.screenY));
  assert.equal(snap.avatar.screenX, expectedScreen.screenX);
  assert.equal(snap.avatar.screenY, expectedScreen.screenY);
  assert.equal(snap.avatar.onChair, true);
  assert.equal(snap.avatar.onTable, false);
  assert.ok(snap.camera.viewW > 0 && snap.camera.viewH > 0);
  assert.ok(Array.isArray(snap.landmarks) && snap.landmarks.length > 20);
  assert.ok(snap.landmarks.every((l) => l.id && l.kind && l.room && Number.isFinite(l.bbox?.w)));
  assert.deepEqual(snap.tube, { statusBanner: null, offlineMaintenance: false });

  // setBalls normalizes degenerate inputs via createBall
  engine.setBalls([{ id: "b-bad", x: NaN, vx: Infinity, vz: -Infinity }]);
  const normBall = engine.getBalls()[0];
  assert.ok(Number.isFinite(normBall.x) && Number.isFinite(normBall.vx) && Number.isFinite(normBall.vz));

  // Warm up JIT before measuring 1,000 simulation ticks
  engine.setAvatar({ onChairId: null, x: RECEPTION_SPAWN.x, y: RECEPTION_SPAWN.y, z: 0 });
  const benchInput = { moveX: 0.7, moveY: -0.7, run: true, jump: false };
  const benchCtx = { input: benchInput };
  for (let i = 0; i < 200; i++) {
    benchInput.jump = i % 30 === 0;
    engine.step(1 / 60, benchCtx);
  }
  const samples = [];
  for (let i = 0; i < 1000; i++) {
    benchInput.jump = i % 30 === 0;
    const t0 = performance.now();
    engine.step(1 / 60, benchCtx);
    samples.push(performance.now() - t0);
  }
  samples.sort((a, b) => a - b);
  const p50 = samples[Math.floor(samples.length * 0.5)];
  const p99 = samples[Math.floor(samples.length * 0.99)];
  assert.ok(p50 < 1.0, `Expected p50 < 1.0 ms, measured ${p50.toFixed(3)} ms`);
  assert.ok(p99 < 10.0, `Expected p99 < 10.0 ms, measured ${p99.toFixed(3)} ms`);
});

// ============================================================================
// 8. MBT End-to-End Multi-Room Walkthrough State Machine
// ============================================================================

test("oracle: MBT walkthrough verifies Reception -> BigRoom -> SouthBar -> PlantHall -> Arcade -> Backroom -> Warehouse (0,0), setAvatar sync, and both gate buttons", () => {
  const engine = createSuperEngine({ clientWidth: 1280, clientHeight: 720 });
  const topo = engine.getTopology();
  const walkTo = (targetX, targetY, opts = {}) => {
    for (let i = 0; i < 400; i++) {
      const av = engine.getAvatar();
      const dx = targetX - av.x;
      const dy = targetY - av.y;
      if (Math.hypot(dx, dy) <= 0.4) return true;
      engine.step(1 / 60, { input: { moveX: dx, moveY: dy, run: true, jump: Boolean(opts.jump && i === 0) } });
    }
    return false;
  };

  assert.equal(engine.getSnapshot().room, "Reception");
  assert.ok(walkTo(35, 42), "Walk Reception -> BigRoom");
  assert.equal(engine.getSnapshot().room, "BigRoom");
  assert.ok(walkTo(35, 56), "Walk South inside BigRoom past y=50 wall");
  assert.ok(walkTo(20, 56), "Walk BigRoom -> SouthBar");
  assert.equal(engine.getSnapshot().room, "SouthBar");
  assert.ok(walkTo(32, 56), "Walk SouthBar -> BigRoom");
  assert.ok(walkTo(32, 27), "Walk North inside BigRoom");
  assert.ok(walkTo(9, 27), "Walk BigRoom -> PlantHall");
  assert.equal(engine.getSnapshot().room, "PlantHall");
  assert.ok(walkTo(9, 15), "Walk PlantHall -> Arcade");
  assert.equal(engine.getSnapshot().room, "Arcade");
  assert.ok(walkTo(22, 15), "Cross thin wall x=18 into Backroom");
  assert.equal(engine.getSnapshot().room, "Backroom");
  assert.ok(walkTo(19, 15), "Align with NW corridor axis x=19");
  assert.ok(walkTo(19, 1), "Walk up Backroom NW corridor");
  assert.ok(walkTo(19, -9.5), "Exit to Warehouse (0,0) oval");
  assert.equal(engine.getSnapshot().room, "Warehouse");
  assert.deepEqual(worldToWarehouse(19, -9.5), { x: 0, y: 9.5 });

  // setAvatar updates room immediately without waiting for step()
  engine.setAvatar({ x: 47.2, y: 37.3 });
  assert.equal(engine.getSnapshot().room, "BigRoom");

  // soccer_wall_button toggles FieldB walls OFF and back ON cleanly
  assert.equal(topo.getSoccerWalls().length > 0, true);
  const btnOff = engine.step(1 / 60, { input: { moveX: 0, moveY: 0, action: true } });
  assert.equal(btnOff.events.some((e) => e.type === "toggle_soccer_walls" && e.raised === false), true);
  assert.equal(topo.getSoccerWalls().length, 0);
  const btnOn = engine.step(1 / 60, { input: { moveX: 0, moveY: 0, action: true } });
  assert.equal(btnOn.events.some((e) => e.type === "toggle_soccer_walls" && e.raised === true), true);
  assert.ok(topo.getSoccerWalls().length > 0);

  // ne_gate_button closes & opens neGateClosed safely even for large avatar standing near y=22
  engine.setAvatar({ x: 31.6, y: 21.95, scaleClass: "large" });
  assert.equal(engine.getSnapshot().room, "NERoom");
  const neClose = engine.step(1 / 60, { input: { moveX: 0, moveY: 0, action: true } });
  assert.equal(neClose.events.some((e) => e.type === "toggle_ne_gate" && e.closed === true), true);
  assert.equal(topo.getState().neGateClosed, true);
  assert.equal(topo.isWalkable(neClose.avatar.x, neClose.avatar.y, avatarRadius("large"), 0), true);
  const neOpen = engine.step(1 / 60, { input: { moveX: 0, moveY: 0, action: true } });
  assert.equal(neOpen.events.some((e) => e.type === "toggle_ne_gate" && e.closed === false), true);
  assert.equal(topo.getState().neGateClosed, false);
});

test("oracle: mountEngineLoop resumes scheduling after visibilitychange unhides document", async () => {
  const { mountEngineLoop } = await import("../super/engine/renderer.mjs");
  const docHandlers = new Map();
  let hidden = false;
  const doc = {
    get hidden() { return hidden; },
    addEventListener(type, fn) { docHandlers.set(type, fn); },
    removeEventListener(type) { docHandlers.delete(type); },
  };
  let nextRafId = 1;
  const rafQueue = new Map();
  const win = {
    devicePixelRatio: 1,
    innerWidth: 640,
    innerHeight: 480,
    performance: { now: () => 0 },
    requestAnimationFrame(fn) { const id = nextRafId++; rafQueue.set(id, fn); return id; },
    cancelAnimationFrame(id) { rafQueue.delete(id); },
    matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
  };
  const ctx = new Proxy({ imageSmoothingEnabled: false }, { get: (o, k) => o[k] ?? (() => {}) });
  const canvas = {
    width: 640, height: 480,
    clientWidth: 640, clientHeight: 480,
    getBoundingClientRect: () => ({ width: 640, height: 480 }),
    getContext: () => ctx,
  };
  const loop = mountEngineLoop({
    canvas, win, doc,
    getFrame: () => ({ avatar: { x: 10, y: 10 }, camera: { x: 10, y: 10, w: 640, h: 480 }, moving: true }),
    onStep() {}, onDraw() {},
  });
  assert.ok(rafQueue.size > 0, "initial RAF must be scheduled");
  // Simulate tab hide during RAF callback -> RAF stops without rescheduling.
  hidden = true;
  const [firstId, firstFn] = [...rafQueue.entries()][0];
  rafQueue.delete(firstId);
  firstFn(16);
  assert.equal(rafQueue.size, 0, "hidden tick must not reschedule RAF");
  // Returning to the tab triggers visibilitychange -> RAF resumes.
  hidden = false;
  docHandlers.get("visibilitychange")?.();
  assert.ok(rafQueue.size > 0, "visibilitychange must resume RAF scheduling");
  loop.destroy();
  assert.equal(docHandlers.has("visibilitychange"), false, "destroy must remove visibilitychange listener");
});

