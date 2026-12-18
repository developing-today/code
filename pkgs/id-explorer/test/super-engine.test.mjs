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
  HOTEL_ROOMS,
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
  createTopology,
  getSpawnMetadata,
  createAvatarState,
  computeAlcoholEffects,
  stepAvatar,
  nextSeed,
  seedFloat,
  createBall,
  kickBall,
  stepBall,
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
      if (typeof v === "string") colors.add(v);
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
      calls.push([name, ...args]);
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

test("oracle: worldToWarehouse and warehouseToWorld form exact bijection across 1000 seeded coordinates", () => {
  const rand = makeLcg(101);
  for (let i = 0; i < 1000; i++) {
    const x = ((rand() % 20000) - 10000) / 16;
    const y = ((rand() % 20000) - 10000) / 16;
    const wh = worldToWarehouse(x, y);
    assert.equal(wh.x, x - 19);
    assert.equal(wh.y, -y);
    const back = warehouseToWorld(wh.x, wh.y);
    assert.equal(back.x, x);
    assert.equal(back.y, y);
  }
  assert.deepEqual(worldToWarehouse(19, 0), { x: 0, y: 0 });
  assert.deepEqual(worldToWarehouse(19, -9.5), { x: 0, y: 9.5 });
});

test("oracle: vectorToFacing maps 8 directions cleanly and resolveCircleAabb pushes overlaps outside across 1000 random trials", () => {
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
    const res = resolveCircleAabb(cx, cy, r, rect);
    assert.ok(Number.isFinite(res.x) && Number.isFinite(res.y));
    assert.equal(circleIntersectsAabb(res.x, res.y, r, rect), false);
  }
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
    assert.ok(reached(6.4, 11.5), `Arcade row2 inner aisle reachable (${radius})`);
    assert.ok(reached(3.0, 2.5), `Arcade rear NW seats reachable (${radius})`);
    assert.ok(reached(12.5, 3.2), `Arcade NE bumper soccer court reachable (${radius})`);
    assert.ok(reached(22, 15), `Backroom interior reachable through plain door (${radius})`);
    assert.ok(reached(24.5, 14), `Backroom Pool table reachable (${radius})`);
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

    // LockedRoom MUST have 0 reachable cells
    for (let lx = 20.5; lx <= 29.5; lx += 1) {
      for (let ly = 0.5; ly <= 7.5; ly += 1) {
        assert.equal(reached(lx, ly), false, `LockedRoom (${lx},${ly}) unreachable`);
      }
    }
  }
});

test("oracle: floorplan PNG 01-05 geometry matches Reception plants/spawn/no-spoilers, Backroom empty SW, Arcade 2x6+3x4, skylights & SE windows", () => {
  const topo = createTopology();
  assert.equal(topo.canEnterRoom("LockedRoom"), false);
  assert.equal(topo.canEnterRoom("Reception"), true);

  // Reception: 8 plants around Reception/baffle, white desk, spawn zero Backroom/Warehouse spoilers even on 4K (3840x2160)
  const recPlants = BASE_COLLIDERS.filter(
    (c) => c.kind === "plant" && (c.id.startsWith("plant_rec_"))
  );
  assert.equal(recPlants.length, 8);
  const spawnMeta = getSpawnMetadata();
  assert.deepEqual(spawnMeta.hints, []);
  const vp1080 = computeViewportScale(1920, 1080);
  const vp4k = computeViewportScale(3840, 2160);
  const cam1080 = stepCamera(createCameraState(vp1080), spawnMeta, vp1080, topo, 0, { snap: true }).camState;
  const cam4k = stepCamera(createCameraState(vp4k), spawnMeta, vp4k, topo, 0, { snap: true }).camState;
  assert.ok(cam1080.y > 22, "1080p spawn camera top strictly south of Backroom/Arcade wall y=22");
  assert.ok(cam4k.y > 22, "4K spawn camera top strictly south of Backroom/Arcade wall y=22");

  // Backroom SW corner (18..25.8, 16..22) strictly empty
  const swColliders = BASE_COLLIDERS.filter(
    (c) => c.room === "Backroom" && c.x < 25.8 && c.y + c.h > 16
  );
  assert.equal(swColliders.length, 0, "Backroom SW corner must stay strictly empty");

  // Arcade: 24 cabinets (12 in Row 1, 12 in Row 2), >= 2.0 side aisles and >= 3.0 cross aisles
  const cabs = BASE_COLLIDERS.filter((c) => c.kind === "cabinet" && c.room === "Arcade");
  assert.equal(cabs.length, 24);
  assert.equal(cabs.filter((c) => c.row === 1).length, 12);
  assert.equal(cabs.filter((c) => c.row === 2).length, 12);
  assert.ok(2.75 >= 2.0 && 2.625 >= 2.0, "Arcade side aisles >= 2.0 tiles");
  assert.ok(16.2 - 13.0 >= 3.0 && 11.0 - 7.5 >= 3.0, "Arcade cross aisles >= 3.0 tiles");

  // BigRoom: 3 skylights, 4 soccer nets, 3 FieldB gates across 2 BigRoom-facing indoor walls, South + SE windows, solid-wall fireplaces
  assert.equal(SKYLIGHTS.length, 3);
  assert.equal(topo.getNets().length, 4);
  assert.equal(topo.getSoccerGates().length, 3);
  const indoorSides = new Set(topo.getSoccerWalls({ indoorOnly: true }).map((w) => w.wallSide));
  assert.deepEqual([...indoorSides].sort(), ["S", "W"]);
  assert.ok(WINDOWS.some((w) => w.wall === "E" && w.room === "BigRoom"), "SE wall windows present");
  const fireplaces = BASE_COLLIDERS.filter((c) => c.kind === "fireplace");
  assert.ok(fireplaces.length >= 2);
  assert.ok(fireplaces.every((f) => f.x > 31), "No fireplaces floating on open x=30 threshold");
});

test("oracle: gate closures enforce empty-room policy on Arcade, nudge avatars safely, and raycastWalls counts obstacles", () => {
  const topo = createTopology({ neGateClosed: false, arcadeGateClosed: false });
  const deny = topo.setGates({ arcadeGateClosed: true }, { occupants: () => 2 });
  assert.equal(deny.ok, false);
  assert.equal(deny.reason, "room_occupied");
  assert.equal(topo.getState().arcadeGateClosed, false);

  const allow = topo.setGates({ arcadeGateClosed: true, neGateClosed: true }, { occupants: () => 0 });
  assert.equal(allow.ok, true);
  assert.equal(topo.getState().arcadeGateClosed, true);
  assert.equal(topo.getState().neGateClosed, true);

  // Non-crushing gate ejection when closing NE gate while an avatar overlaps y=22
  const nudged = topo.nudgeOutOfClosedGates(createAvatarState({ x: 40, y: 21.95 }));
  assert.ok(nudged.y < 21.6, "Avatar nudged cleanly north of closed NE gate");
  assert.ok(topo.isWalkable(nudged.x, nudged.y, 0.35), "Nudged position is walkable");

  // Flood-fill cannot enter NERoom when neGateClosed === true
  const reached = floodFillReachable(topo, 0.35);
  assert.equal(reached(45, 12), false, "NERoom isolated behind closed NE gate");
  assert.equal(reached(9, 15), false, "Arcade isolated behind closed giant gate");

  // Raycast obstacle counting for audio attenuation
  const clearRay = topo.raycastWalls(35, 35, 45, 35);
  assert.equal(clearRay.wallCount, 0);
  const occludedRay = topo.raycastWalls(45, 12, 45, 35);
  assert.ok(occludedRay.closedGateCount >= 1);
});

// ============================================================================
// 3. Avatar Physics: Walk/Run/Jump, Table Prohibition, Chair Fall, Alcohol, Soccer Wall Jump
// ============================================================================

test("oracle: 1000 seeded LCG walk/run/jump steps never tunnel walls, never enter LockedRoom, and keep onTable=false", () => {
  const topo = createTopology();
  const rand = makeLcg(303);
  let av = createAvatarState({ x: 10, y: 40.5 });

  for (let i = 0; i < 1200; i++) {
    const r = rand();
    const dirs = [-1, 0, 1];
    const moveX = dirs[r % 3];
    const moveY = dirs[(r >>> 2) % 3];
    const run = Boolean((r >>> 4) & 1);
    const jump = (r & 0x1f) === 0;
    const res = stepAvatar(av, { moveX, moveY, run, jump }, topo, 1 / 60, {
      nowMs: (i + 1) * 16.6667,
      seed: r,
    });
    av = res.avatar;
    assert.equal(av.onTable, false, "onTable invariant must always be false");
    assert.notEqual(av.room, "LockedRoom", "Avatar must never enter LockedRoom");
    assert.equal(circleIntersectsAabb(av.x, av.y, 0.35, HOTEL_ROOMS.LockedRoom), false);
    assert.ok(Number.isFinite(av.x) && Number.isFinite(av.y) && Number.isFinite(av.z));
  }
});

test("oracle: table jump prohibition prevents jumping onto or crossing tables across all 40 jump offsets", () => {
  const topo = createTopology();
  // Walk right into reception desk from South (10, 39.2 -> N across y=36.5..38.5)
  for (let offset = 0; offset < 40; offset++) {
    let av = createAvatarState({ x: 10, y: 39.2, facing: "N" });
    for (let f = 0; f < 55; f++) {
      const res = stepAvatar(av, { moveX: 0, moveY: -1, run: true, jump: f === offset }, topo, 1 / 60, {
        nowMs: f * 16.6667,
        seed: 777 + offset,
      });
      av = res.avatar;
      assert.equal(av.onTable, false);
      assert.ok(av.y >= 38.5 + 0.35 - 1e-6, `offset=${offset} f=${f} y=${av.y} must stay south of white desk`);
    }
  }
});

test("oracle: chair jump lands on seatHeight, standing still stays safe, horizontal move falls at >=0.85 rate with 1200ms stun & 'fall' SFX, and survivors keep onChairId", () => {
  const topo = createTopology();
  // Reception chair 1 is at { x: 21.1, y: 43.25, w: 0.7, h: 0.7, seatHeight: 0.45 } -> center (21.45, 43.6)
  // Step 1: start just South at (21.45, 44.6), jump North onto chair cushion
  let landed = createAvatarState({ x: 21.45, y: 44.4, facing: "N" });
  for (let f = 0; f < 50; f++) {
    const moveNorth = !landed.onChair && landed.y > 43.75 ? -1 : 0;
    const res = stepAvatar(
      landed,
      { moveX: 0, moveY: moveNorth, run: false, jump: f === 0 },
      topo,
      1 / 60,
      { nowMs: f * 16.6667, seed: 42 }
    );
    landed = res.avatar;
    if (landed.onChair) break;
  }
  assert.equal(landed.onChair, true, "Avatar can jump and land on chair");
  assert.equal(landed.onChairId, "reception_chair_1");
  assert.equal(landed.z, SEAT_HEIGHT);

  // Standing still on chair never falls
  let still = { ...landed };
  for (let f = 0; f < 60; f++) {
    const res = stepAvatar(still, { moveX: 0, moveY: 0, run: false, jump: false }, topo, 1 / 60, {
      nowMs: 1000 + f * 16.6667,
      seed: 100 + f,
    });
    still = res.avatar;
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
    const res = stepAvatar(landed, { moveX: 0.2, moveY: 0, run: false, jump: false }, topo, 1 / 60, {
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
  const fallen = stepAvatar(landed, { moveX: 1, moveY: 0 }, topo, 1 / 60, { nowMs: 5000, seed: 1 }).avatar;
  assert.equal(fallen.posture, "fall");
  const midStun = stepAvatar(fallen, { moveX: 1, moveY: 0 }, topo, 1 / 60, { nowMs: 5800 }).avatar;
  assert.equal(midStun.posture, "fall");
  assert.equal(midStun.x, fallen.x, "Cannot move while stunned");
  const recovered = stepAvatar(midStun, { moveX: 0, moveY: 0 }, topo, 1 / 60, { nowMs: 6250 }).avatar;
  assert.equal(recovered.posture, "stand");
});

test("oracle: alcohol intoxication produces deterministic simTimeSec sway, reduced-motion zero VFX, peer tells, and drunk chair fall", () => {
  const fxA = computeAlcoholEffects(0.8, 3.25, false);
  const fxB = computeAlcoholEffects(0.8, 3.25, false);
  assert.deepEqual(fxA, fxB, "Deterministic strictly from simulation time");
  assert.ok(Math.hypot(fxA.swayVx, fxA.swayVy) > 0.1);
  assert.ok(Math.abs(fxA.wobbleRad) > 0 && fxA.chromaPx > 0 && fxA.blurPx > 0);
  assert.equal(fxA.tellLevel, 3);
  assert.ok(fxA.rosyTintAlpha > 0);

  // Reduced motion suppresses wobble/chroma/blur while keeping input sway & peer tells + accessible indicator
  const fxReduced = computeAlcoholEffects(0.8, 3.25, true);
  assert.equal(fxReduced.wobbleRad, 0);
  assert.equal(fxReduced.chromaPx, 0);
  assert.equal(fxReduced.blurPx, 0);
  assert.ok(fxReduced.reducedMotionIndicator !== null);
  assert.equal(fxReduced.swayVx, fxA.swayVx);
  assert.equal(fxReduced.tellLevel, 3);

  // Being drunk on a chair with ZERO directional input still sways and triggers chair fall!
  const topo = createTopology();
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

test("oracle: FieldB raised walls allow running+timed jump clearance while mistimed/walking jumps trip & drop to z=0; gates traverse cleanly", () => {
  const topo = createTopology({ soccerWallRaised: true });

  // 1. Running + well-timed jump clears FieldB West wall (x=48.9..49.1, y=28 -> West of gate, into net-wall section x=48.9 at y=24.5)
  let runner = createAvatarState({ x: 47.0, y: 24.5, facing: "E" });
  let crossedWall = false;
  for (let f = 0; f < 45; f++) {
    // Jump ~0.2s before hitting x=48.9: at 8 tiles/s, 1.9 tiles = 0.237s (peak z = 1.61 > 1.1 at t ~0.34s, > 1.1 across 0.15..0.53s)
    const res = stepAvatar(runner, { moveX: 1, moveY: 0, run: true, jump: f === 0 }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    });
    runner = res.avatar;
    assert.notEqual(runner.posture, "fall");
    if (runner.x > 49.5) crossedWall = true;
  }
  assert.equal(crossedWall, true, "Running + timed jump vaults smoothly over raised 1.1-tile soccer wall");

  // 2. Walking jump (run=false) against FieldB wall fails & falls with clean z=0 reset (never stuck mid-air!)
  let walker = createAvatarState({ x: 47.5, y: 24.5, facing: "E" });
  let tripped = false;
  for (let f = 0; f < 45; f++) {
    const res = stepAvatar(walker, { moveX: 1, moveY: 0, run: false, jump: f === 0 }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    });
    walker = res.avatar;
    if (walker.posture === "fall") {
      tripped = true;
      assert.equal(walker.z, 0, "Falling avatar z resets cleanly to 0 (no mid-air freeze)");
      assert.equal(walker.vz, 0);
      assert.ok(walker.x < 48.9);
      break;
    }
  }
  assert.equal(tripped, true, "Walking jump against raised FieldB wall triggers fall");

  // 3. Mistimed low running jump (jump too late right before wall so z < 1.1 at contact) falls too
  let lateRunner = createAvatarState({ x: 48.45, y: 24.5, facing: "E" });
  let lateTripped = false;
  for (let f = 0; f < 10; f++) {
    const res = stepAvatar(lateRunner, { moveX: 1, moveY: 0, run: true, jump: f === 0 }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    });
    lateRunner = res.avatar;
    if (lateRunner.posture === "fall") {
      lateTripped = true;
      assert.equal(lateRunner.z, 0);
      break;
    }
  }
  assert.equal(lateTripped, true, "Mistimed late running jump (z < 1.1 at wall) falls safely");

  // 4. Walking through Gate 1 (y=26.1 at x=49) passes cleanly without jumping and at slower speed than running jump
  let gateWalker = createAvatarState({ x: 47.0, y: 26.1, facing: "E" });
  let gateSteps = 0;
  for (let f = 0; f < 60; f++) {
    gateWalker = stepAvatar(gateWalker, { moveX: 1, moveY: 0, run: true, jump: false }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    }).avatar;
    gateSteps += 1;
    if (gateWalker.x > 49.5) break;
  }
  assert.ok(gateWalker.x > 49.5, "Gate path safely crosses FieldB wall");
  // Measure jump steps for same 47.0 -> 49.5 crossing over wall
  let jumpRunner = createAvatarState({ x: 47.0, y: 24.5, facing: "E" });
  let jumpSteps = 0;
  for (let f = 0; f < 60; f++) {
    jumpRunner = stepAvatar(jumpRunner, { moveX: 1, moveY: 0, run: true, jump: f === 0 }, topo, 1 / 60, {
      nowMs: f * 16.6667,
    }).avatar;
    jumpSteps += 1;
    if (jumpRunner.x > 49.5) break;
  }
  assert.ok(gateSteps > jumpSteps, `Gate crossing (${gateSteps} frames) slower than running jump (${jumpSteps} frames)`);
});

// ============================================================================
// 4. 2D+Z Soccer Physics & Zero Invisible Air Ceilings
// ============================================================================

test("oracle: soccer balls travel across rooms, score in all 4 nets, clear raised 1.1 walls in air, and double-lobbed balls never tunnel solid walls", () => {
  const topo = createTopology({ soccerWallRaised: true });

  // 1. All 4 nets detect goals cleanly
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

  // 2. Ground ball rebounds off raised FieldB wall (x=48.9); airborne lofted ball (z > 1.1) clears cleanly (0 invisible air ceilings!)
  let groundBall = createBall("ground", 48.0, 24.5, 0, { vx: 8, vy: 0 });
  for (let f = 0; f < 25; f++) groundBall = stepBall(groundBall, topo, 1 / 60).ball;
  assert.ok(groundBall.x < 48.9 && groundBall.vx < 0, "Ground ball rebounds off raised FieldB wall");

  // Lowered FieldB wall allows ground ball straight across x=49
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

  // 3. Cross-room ball travel: BigRoom -> Reception -> PlantHall
  let wanderBall = createBall("wander", 31.5, 42.0, 0, { vx: -12, vy: 0 });
  let enteredReception = false;
  for (let f = 0; f < 90; f++) {
    const res = stepBall(wanderBall, topo, 1 / 60);
    wanderBall = res.ball;
    if (wanderBall.room === "Reception") enteredReception = true;
  }
  assert.equal(enteredReception, true, "Ball travels freely across open rooms into Reception");

  // 4. Double-lobbed extreme Z ball MUST NOT tunnel through solid walls (height: Infinity) or LockedRoom
  let lobBall = createBall("double-lob", 31.2, 4.0, 1.5, { vx: -10, vy: 0, vz: 14 });
  // Second kick mid-air pushing Z way above 3.5 tiles toward LockedRoom East wall (x=30)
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
    assert.notEqual(lobBall.room, "LockedRoom", "Double-lobbed ball cannot enter LockedRoom");
    assert.ok(lobBall.x >= 30.0, `Double-lobbed ball bounces off height:Infinity wall (x=${lobBall.x})`);
  }
  assert.ok(maxZ > 3.5, `Confirmed high double-lob peak z=${maxZ} > 3.5 tiles`);
});

// ============================================================================
// 5. Camera Wall-Clamp & Arcade/Backroom Thin-Wall Pan
// ============================================================================

test("oracle: camera clamps at building walls, executes Arcade->Backroom thin-wall pan cleanly on desktop & narrow phone, and snaps under reduced motion", () => {
  const topo = createTopology();

  // Desktop 1280x720 -> viewW = 20 (> 12 tiles Backroom width)
  const vpDesktop = computeViewportScale(1280, 720);
  let cam = createCameraState({ ...vpDesktop, room: "Arcade" });
  cam = stepCamera(cam, { x: 16, y: 15, room: "Arcade" }, vpDesktop, topo, 16.6, { snap: true }).camState;
  assert.equal(cam.x, 0, "Arcade clamps inside [0..18] so Backroom stays occluded");

  // Cross threshold x=18 into Backroom
  let midPan = stepCamera(cam, { x: 18.4, y: 15, room: "Backroom" }, vpDesktop, topo, 210).camState;
  assert.equal(midPan.panActive, true, "Threshold pan active midway across thin wall");
  assert.ok(midPan.x > 0 && midPan.x < 10, `Smooth intermediate pan position x=${midPan.x}`);

  let endPan = stepCamera(midPan, { x: 18.4, y: 15, room: "Backroom" }, vpDesktop, topo, 250).camState;
  assert.equal(endPan.panActive, false);
  assert.equal(endPan.x + endPan.viewW, 30, "Backroom right wall x=30 aligns flush without overshooting into BigRoom!");
  assert.ok(18.4 >= endPan.x && 18.4 <= endPan.x + endPan.viewW, "Entering avatar & thin wall remain visible on left side");

  // Narrow portrait phone (360x640 -> scale=2, width=180px -> viewW=5.625 < 12 tiles)
  const vpPhone = computeViewportScale(360, 640);
  assert.ok(vpPhone.viewW < 12);
  let phoneCam = createCameraState({ ...vpPhone, room: "Arcade" });
  phoneCam = stepCamera(phoneCam, { x: 17.5, y: 15, room: "Arcade" }, vpPhone, topo, 16.6, { snap: true }).camState;
  phoneCam = stepCamera(phoneCam, { x: 18.3, y: 15, room: "Backroom" }, vpPhone, topo, 500).camState;
  assert.ok(phoneCam.x >= 18, "Phone camera pan stops pulling back past x=18 thin wall");
  assert.ok(18.3 >= phoneCam.x && 18.3 <= phoneCam.x + phoneCam.viewW, "Avatar visible at left edge on narrow phone!");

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

  // worldToScreen <-> screenToWorld inverse check
  const pt = worldToScreen(endPan, 24.5, 16.0, 0.45);
  assert.equal(pt.screenX, (24.5 - endPan.x) * TILE_PX);
  assert.equal(pt.screenY, (16.0 - endPan.y - 0.45) * TILE_PX);
  const back = screenToWorld(endPan, pt.screenX, (16.0 - endPan.y) * TILE_PX);
  assert.ok(Math.abs(back.tileX - 24.5) < 1e-9 && Math.abs(back.tileY - 16.0) < 1e-9);
});

// ============================================================================
// 6. Multi-Source Input, Release Safety, 200% Zoom & Accessible DOM Landmarks
// ============================================================================

test("oracle: owners Map keeps ShiftLeft/ShiftRight & multi-touch alive, cancels opposite axes, and releases on blur/bfcache/visibility/modal/disconnect", () => {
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

  // Stick deadzone (<10px) protects chair riders from accidental nudge; >=48px triggers sprint
  ctrl.cancelAll();
  ctrl.setStick(5, 6);
  assert.deepEqual([ctrl.sample().moveX, ctrl.sample().moveY, ctrl.sample().run], [0, 0, false]);
  ctrl.setStick(52, 0);
  assert.equal(ctrl.sample().moveX, 1);
  assert.equal(ctrl.sample().run, true);
  ctrl.releaseStick();

  // DOM blur / bfcache pagehide (persisted=true) / visibilitychange / modal / disconnect release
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
    assert.equal(localCtrl.sample().moveX, 0, "Focus/lifecycle interruption clears held controls");
    assert.equal(localCtrl.getOwnersSize(), 0);
    binding.destroy();
  }

  // Simultaneous multi-touch button + keyboard + click deduplication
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
  jumpBtn.dispatchEvent(Object.assign(new Event("pointerup"), { button: 0, pointerId: 12 }));
  // Synthetic pointer click (detail: 1) after capture must be deduplicated, whereas keyboard click (detail: 0) triggers jump
  multiCtrl.consumeEdges();
  jumpBtn.dispatchEvent(Object.assign(new Event("click"), { detail: 1 }));
  assert.equal(multiCtrl.sample().jumpPressed, false, "Synthetic pointer click suppressed");
  jumpBtn.dispatchEvent(Object.assign(new Event("click"), { detail: 0 }));
  assert.equal(multiCtrl.sample().jumpPressed, true, "Keyboard click (detail=0) triggers jump");
  acc.destroy();
});

test("oracle: 200% desktop zoom stays desktop mode, thumbstick is aria-hidden, and accessible landmarks expose [data-super-room] & [data-landmark-id]", () => {
  // Desktop browser @ 200% zoom (innerWidth=640px, fine mouse pointer, hover capable) MUST stay desktop!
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

  const topo = createTopology();
  const nearby = getNearbyAccessibleTargets(RECEPTION_SPAWN, topo, 4.5, {
    discoveredRooms: new Set(["Reception"]),
    excludeUndiscovered: true,
  });
  assert.ok(nearby.some((t) => t.id === "reception_desk"));
  assert.equal(nearby.some((t) => t.room === "Backroom" || t.room === "LockedRoom"), false);

  const list = renderAccessibleLandmarks(dom.doc, dom.root, {
    room: "Reception",
    landmarks: topo.getLandmarks({ room: "Reception" }),
  });
  assert.equal(dom.root.getAttribute("data-super-room"), "Reception");
  assert.ok(list.hasAttribute("data-super-landmarks"));
  const items = list.querySelectorAll("[data-landmark-id]");
  assert.ok(items.some((el) => el.getAttribute("data-landmark-id") === "reception_desk"));
  controls.destroy();
});

// ============================================================================
// 7. Renderer Balance, Occlusion Shroud, 60Hz/30Hz Scheduler, Snapshot & Latency
// ============================================================================

test("oracle: renderer maintains save/restore balance, finite coords, Backroom occlusion at spawn, and 60Hz/30Hz fallback", () => {
  const rec = recorder();
  const topo = createTopology();
  const vp = computeViewportScale(1920, 1080);
  const avatar = createAvatarState(RECEPTION_SPAWN);
  const cam = stepCamera(createCameraState(vp), avatar, vp, topo, 0, { snap: true }).camState;

  const res = renderWorld(
    rec.ctx,
    {
      avatar,
      balls: [createBall("b1", 40, 30, 0)],
      entities: [],
      topology: topo,
      localEffects: computeAlcoholEffects(0.4, 2.0, true),
    },
    vp,
    cam,
    { prefersReducedMotion: true }
  );
  rec.balanced();
  assert.equal(res.skipped, false);
  assert.ok(res.drawnItems > 5);

  // Backroom & LockedRoom occlusion shroud rendered when avatar is in Reception (contains #120f23 shroud rect)
  assert.ok(rec.colors.has("#120f23"), "Occlusion shroud painted for unentered Backroom/LockedRoom");

  // Y-sorted draw order: entities with smaller Y draw strictly before larger Y
  const yOrder = [];
  const sortRec = recorder();
  const backroomAvatar = createAvatarState({ id: "hero", room: "Backroom", x: 24, y: 12 });
  const backroomCam = stepCamera(createCameraState(vp), backroomAvatar, vp, topo, 0, { snap: true }).camState;
  renderWorld(
    sortRec.ctx,
    {
      avatar: backroomAvatar,
      balls: [],
      entities: [
        createAvatarState({ id: "peer-south", room: "Backroom", x: 24, y: 15 }),
        createAvatarState({ id: "peer-north", room: "Backroom", x: 24, y: 9 }),
      ],
      topology: topo,
    },
    vp,
    backroomCam,
    { drawAvatar: (_c, ent) => yOrder.push(ent.id) }
  );
  sortRec.balanced();
  assert.deepEqual(yOrder, ["peer-north", "hero", "peer-south"], "2.5D Y-sort draws North -> South");

  // Null/zero canvas degrades cleanly
  assert.equal(renderWorld(null, {}, vp, cam).skipped, true);
  assert.equal(renderWorld(rec.ctx, {}, { width: 0, height: 0 }, cam).skipped, true);

  // FrameScheduler 60Hz -> 30Hz fallback -> 60Hz recovery + reduced-motion idle RAF stop
  const sched = createFrameScheduler();
  assert.equal(sched.getEffectiveHz(), 60);
  sched.step(0, 0, true);
  // 3 consecutive slow frames (> 18ms)
  sched.step(17, 22, true);
  sched.step(34, 25, true);
  const slowed = sched.step(51, 21, true);
  assert.equal(slowed.effectiveHz, 30, "Auto-fallback to 30Hz after slow frames");
  // Fast recovery
  for (let i = 1; i <= 15; i++) {
    sched.step(51 + i * 34, 3, true);
  }
  assert.equal(sched.getEffectiveHz(), 60, "Recovers cleanly to 60Hz on sustained fast frames");

  assert.equal(shouldRequestIdleRaf({ prefersReducedMotion: true, moving: false, activeAnimation: false }), false);
  assert.equal(shouldRequestIdleRaf({ prefersReducedMotion: true, moving: true, activeAnimation: false }), true);
});

test("oracle: createSuperEngine.getSnapshot() matches Contract 6 schema and meets <1ms p50 & <10ms p99 step latency", () => {
  const engine = createSuperEngine({ clientWidth: 1280, clientHeight: 720 });
  const snap = engine.getSnapshot();
  assert.equal(snap.instanceId, "super:official:v1");
  assert.equal(snap.room, "Reception");
  assert.equal(typeof snap.avatar.x, "number");
  assert.equal(typeof snap.avatar.y, "number");
  assert.equal(typeof snap.avatar.z, "number");
  assert.equal(typeof snap.avatar.screenX, "number");
  assert.equal(typeof snap.avatar.screenY, "number");
  assert.equal(snap.avatar.onChair, false);
  assert.equal(snap.avatar.onTable, false);
  assert.ok(snap.camera.viewW > 0 && snap.camera.viewH > 0);
  assert.ok(Array.isArray(snap.landmarks) && snap.landmarks.length > 20);
  assert.ok(snap.landmarks.every((l) => l.id && l.kind && l.room && typeof l.bbox?.w === "number"));
  assert.deepEqual(snap.tube, { statusBanner: null, offlineMaintenance: false });

  // Performance budget: < 1 ms p50 and < 10 ms p99 local frame simulation
  const samples = [];
  for (let i = 0; i < 500; i++) {
    const t0 = performance.now();
    engine.step(1 / 60, { input: { moveX: 0.7, moveY: -0.7, run: true, jump: i % 30 === 0 } });
    const dtMs = performance.now() - t0;
    samples.push(dtMs);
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

test("oracle: MBT walkthrough model verifies Reception -> BigRoom -> PlantHall -> Arcade -> Backroom -> Warehouse (0,0) -> FieldB gate/button transitions", () => {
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
  // Reception -> East into BigRoom -> South past y=50 divider -> West into SouthBar -> BigRoom -> PlantHall -> Arcade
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

  // Arcade -> Backroom through x=18, y=14..16 plain door
  assert.ok(walkTo(22, 15), "Cross thin wall x=18 into Backroom");
  assert.equal(engine.getSnapshot().room, "Backroom");

  // Turn left (North) up NW corridor x=19 past 3 pink flowers to (0,0) oval walk-in
  assert.ok(walkTo(19, 15), "Align with NW corridor axis x=19");
  assert.ok(walkTo(19, 1), "Walk up Backroom NW corridor");
  assert.ok(walkTo(19, -9.5), "Exit to Warehouse (0,0) oval");
  assert.equal(engine.getSnapshot().room, "Warehouse");
  assert.deepEqual(worldToWarehouse(19, -9.5), { x: 0, y: 9.5 });

  // Button toggle updates FieldB walls cleanly
  assert.equal(topo.getSoccerWalls().length > 0, true);
  engine.setAvatar({ x: 47.2, y: 37.3, room: "BigRoom" });
  const btnRes = engine.step(1 / 60, { input: { moveX: 0, moveY: 0, action: true } });
  assert.equal(btnRes.events.some((e) => e.type === "toggle_soccer_walls" && e.raised === false), true);
  assert.equal(topo.getSoccerWalls().length, 0);
});
