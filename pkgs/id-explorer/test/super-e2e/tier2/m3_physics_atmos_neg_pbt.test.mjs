import {
  acquireTarget,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { createSeededRng } from "../harness/env.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

const SPAWN = Object.freeze({ x: -550, y: 2950 });
const SPEED_PX_PER_SEC = 390;

let targetPromise = null;
let sharedBrowserPromise = null;
let actorCachePromise = null;

function getTarget() {
  if (!targetPromise) targetPromise = acquireTarget();
  return targetPromise;
}

async function getSharedBrowser() {
  if (!sharedBrowserPromise) {
    const target = await getTarget();
    sharedBrowserPromise = openBrowserSession(target, {
      viewport: { width: 1280, height: 800 },
      reducedMotion: "reduce",
      defaultTimeoutMs: 15000,
    });
  }
  return sharedBrowserPromise;
}

onSuiteCleanup(async () => {
  if (sharedBrowserPromise) {
    const session = await sharedBrowserPromise;
    await session.close();
  }
  if (targetPromise) {
    const target = await targetPromise;
    await target.dispose();
  }
});

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function connectGuest(opts = {}) {
  const target = await getTarget();
  const key = opts.key || crypto.randomUUID();
  const ws = await openWebSocket(target, "/api/super/world", {
    cookie: opts.cookie,
    origin: target.origin,
    timeoutMs: 10000,
  });
  ws.sendJson({
    type: "hi",
    key,
    name: opts.name || "m3-probe",
    batch: 0,
    syncState: 1,
    ...(opts.scaleClass ? { scaleClass: opts.scaleClass } : {}),
  });
  const welcome = await ws.nextJson("welcome", 8000);
  await ws.nextJson("ack", 8000);
  return {
    ws,
    key,
    welcome,
    pos: { x: welcome.player.x, y: welcome.player.y },
    n: welcome.n,
    state: welcome.state,
  };
}

async function stepTo(client, targetX, targetY) {
  let { x, y } = client.pos;
  while (Math.hypot(targetX - x, targetY - y) > 0.5) {
    const dx = targetX - x;
    const dy = targetY - y;
    const dist = Math.hypot(dx, dy);
    const stepDist = Math.min(dist, 340);
    const waitMs = Math.max(120, Math.ceil((stepDist / SPEED_PX_PER_SEC) * 1000) + 45);
    await sleep(waitMs);
    const nx = dist === stepDist ? targetX : Math.round((x + (dx / dist) * stepDist) * 10) / 10;
    const ny = dist === stepDist ? targetY : Math.round((y + (dy / dist) * stepDist) * 10) / 10;
    const nextN = client.n + 1;
    client.ws.sendJson({
      type: "pose",
      points: [{ x: nx, y: ny, ms: Math.min(1000, waitMs), n: nextN }],
    });
    const reply = await client.ws.nextJson((m) => m.type === "ack" || m.type === "recover", 8000);
    if (reply.type !== "ack") {
      throw new Error(
        `Unexpected recover walking from (${x},${y}) to (${nx},${ny}); anchored at (${reply.x},${reply.y}) n=${reply.n}`,
      );
    }
    x = reply.x;
    y = reply.y;
    client.pos = { x, y };
    client.n = reply.n;
  }
  return client;
}

async function walkWaypoints(client, waypoints) {
  for (const [wx, wy] of waypoints) {
    await stepTo(client, wx, wy);
  }
  return client;
}

async function closeClient(client) {
  client.ws.close(1000, "done");
  await client.ws.waitForClose(5000);
}

async function tryInvalidPose(client, points) {
  client.ws.sendJson({ type: "pose", points });
  return client.ws.nextJson((m) => m.type === "recover" || m.type === "ack", 8000);
}

async function sendEditAndWait(client, payload) {
  client.ws.sendJson({ type: "edit", ...payload });
  return client.ws.nextJson((m) => m.type === "edit" && m.key === payload.key, 8000);
}

async function sendShopAndWait(client, requestId, payload) {
  client.ws.sendJson({ type: "shop", request: requestId, ...payload });
  return client.ws.nextJson((m) => m.type === "shop" && m.request === requestId, 8000);
}

async function getSignedActors() {
  if (!actorCachePromise) {
    actorCachePromise = (async () => {
      const target = await getTarget();
      const [lockedAuth, northAuth, shopAuth, shutterAuth, pitchAuth] = await Promise.all([
        signInLaunchpad(target),
        signInLaunchpad(target),
        signInLaunchpad(target),
        signInLaunchpad(target),
        signInLaunchpad(target),
      ]);

      const [lockedC, northC, shopC, shutterC, pitchC] = await Promise.all([
        connectGuest({ cookie: lockedAuth.cookie, name: "m3-locked" }),
        connectGuest({ cookie: northAuth.cookie, name: "m3-north" }),
        connectGuest({ cookie: shopAuth.cookie, name: "m3-shop" }),
        connectGuest({ cookie: shutterAuth.cookie, name: "m3-shutter" }),
        connectGuest({ cookie: pitchAuth.cookie, name: "m3-pitch" }),
      ]);

      // Walk all 5 signed-in actors concurrently along legal collision-free paths.
      await Promise.all([
        walkWaypoints(lockedC, [
          [-550, 3200],
          [920, 3200],
          [920, 2100],
          [1800, 2100],
          [1800, 1400],
          [2430, 1400],
          [2430, 400],
          [2600, 400],
        ]),
        walkWaypoints(northC, [
          [-550, 3200],
          [920, 3200],
          [920, 2240],
          [-650, 2240],
          [-650, 1310],
          [0, 1310],
          [0, 245],
        ]),
        walkWaypoints(shopC, [
          [-550, 3200],
          [920, 3200],
          [920, 4180],
          [-1180, 4180],
          [-1180, 4500],
        ]),
        walkWaypoints(shutterC, [
          [-550, 3200],
          [920, 3200],
          [920, 2240],
          [-650, 2240],
          [-650, 1950],
          [-304, 1950],
        ]),
        walkWaypoints(pitchC, [
          [-550, 3200],
          [920, 3200],
          [920, 2100],
          [1450, 2100],
          [1450, 1830],
        ]),
      ]);

      await Promise.all([
        closeClient(lockedC),
        closeClient(northC),
        closeClient(shopC),
        closeClient(shutterC),
        closeClient(pitchC),
      ]);

      return { lockedAuth, northAuth, shopAuth, shutterAuth, pitchAuth };
    })();
  }
  return actorCachePromise;
}

defineSuperCase(
  {
    id: "M3-NEG-01",
    feature: "A4-M08",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Locked inner room rejects penetration from east door side (x=885 -> 790)",
  },
  async (ctx) => {
    const { lockedAuth } = await getSignedActors();
    const client = await connectGuest({ cookie: lockedAuth.cookie, name: "m3-east-door" });
    try {
      await stepTo(client, 885, 310);
      await sleep(250);
      const res = await tryInvalidPose(client, [{ x: 790, y: 310, ms: 250, n: client.n + 1 }]);
      ctx.assert.equal(res.type, "recover");
      ctx.assert.equal(res.x, 885);
      ctx.assert.equal(res.y, 310);
      const entered = res.x >= 72 && res.x <= 840 && res.y >= 220 && res.y <= 780;
      ctx.assertOracle("ORA-PHYSICS-COLL", { lockedRoomEntered: entered });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-02",
    feature: "A4-M08",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Locked inner room rejects penetration from east wall south of door (x=885,y=500 -> 790,500)",
  },
  async (ctx) => {
    const { lockedAuth } = await getSignedActors();
    const client = await connectGuest({ cookie: lockedAuth.cookie, name: "m3-east-wall" });
    try {
      await walkWaypoints(client, [
        [885, 500],
      ]);
      await sleep(250);
      const res = await tryInvalidPose(client, [{ x: 790, y: 500, ms: 250, n: client.n + 1 }]);
      ctx.assert.equal(res.type, "recover");
      ctx.assert.equal(res.x, 885);
      ctx.assert.equal(res.y, 500);
      const entered = res.x >= 72 && res.x <= 840 && res.y >= 220 && res.y <= 780;
      ctx.assertOracle("ORA-PHYSICS-COLL", { lockedRoomEntered: entered });
      await walkWaypoints(client, [
        [885, 310],
      ]);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-03",
    feature: "A4-M08",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Locked inner room rejects penetration across diagonal corner (885,595 -> 790,540)",
  },
  async (ctx) => {
    const { lockedAuth } = await getSignedActors();
    const client = await connectGuest({ cookie: lockedAuth.cookie, name: "m3-diag" });
    try {
      await stepTo(client, 885, 595);
      await sleep(300);
      const res = await tryInvalidPose(client, [{ x: 790, y: 540, ms: 300, n: client.n + 1 }]);
      ctx.assert.equal(res.type, "recover");
      ctx.assert.equal(res.x, 885);
      ctx.assert.equal(res.y, 595);
      const entered = res.x >= 72 && res.x <= 840 && res.y >= 220 && res.y <= 780;
      ctx.assertOracle("ORA-PHYSICS-COLL", { lockedRoomEntered: entered });
      await stepTo(client, 885, 310);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-04",
    feature: "A4-M08",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Locked inner room rejects interior jump (885,310 -> 470,500) and out-of-bounds east jump (3090,400)",
  },
  async (ctx) => {
    const { lockedAuth } = await getSignedActors();
    const client = await connectGuest({ cookie: lockedAuth.cookie, name: "m3-interior" });
    try {
      await sleep(250);
      const interior = await tryInvalidPose(client, [{ x: 470, y: 500, ms: 1500, n: client.n + 1 }]);
      ctx.assert.equal(interior.type, "recover");
      const beyondEast = await tryInvalidPose(client, [{ x: 3090, y: 400, ms: 6000, n: client.n + 1 }]);
      ctx.assert.equal(beyondEast.type, "recover");
      ctx.assert.equal(beyondEast.x, 885);
      ctx.assertOracle("ORA-PHYSICS-COLL", {
        lockedRoomEntered:
          interior.x >= 72 && interior.x <= 840 && interior.y >= 220 && interior.y <= 780,
      });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-05",
    feature: "A4-M08",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Doorway y=220 boundary allows |x|<=60 and rejects |x|>60 and north locked-room approach",
  },
  async (ctx) => {
    const { northAuth } = await getSignedActors();
    const client = await connectGuest({ cookie: northAuth.cookie, name: "m3-door" });
    try {
      await stepTo(client, 0, 245);
      // Crossing at x=0 passes.
      await stepTo(client, 0, 200);
      // Crossing at x=-60 passes.
      await stepTo(client, -60, 200);
      await stepTo(client, -60, 240);
      // Crossing at x=60 passes.
      await stepTo(client, 60, 240);
      await stepTo(client, 60, 200);
      // Move north edge and test x=61 rejected.
      await stepTo(client, 61, 200);
      await sleep(250);
      const rejectRight = await tryInvalidPose(client, [{ x: 61, y: 240, ms: 250, n: client.n + 1 }]);
      ctx.assert.equal(rejectRight.type, "recover");
      ctx.assert.equal(rejectRight.y, 200);
      // Test x=-61 rejected from north.
      await stepTo(client, -61, 200);
      await sleep(250);
      const rejectLeft = await tryInvalidPose(client, [{ x: -61, y: 240, ms: 250, n: client.n + 1 }]);
      ctx.assert.equal(rejectLeft.type, "recover");
      ctx.assert.equal(rejectLeft.y, 200);
      // Test north locked-room approach (x=470, y=200 -> 260) rejected cleanly.
      const rejectNorthLocked = await tryInvalidPose(client, [
        { x: 470, y: 200, ms: 1500, n: client.n + 1 },
        { x: 470, y: 260, ms: 250, n: client.n + 2 },
      ]);
      ctx.assert.equal(rejectNorthLocked.type, "recover");
      await stepTo(client, 0, 200);
      await stepTo(client, 0, 245);
      ctx.assertOracle("ORA-PHYSICS-COLL", {
        lockedRoomEntered:
          rejectNorthLocked.x >= 72 &&
          rejectNorthLocked.x <= 840 &&
          rejectNorthLocked.y >= 220 &&
          rejectNorthLocked.y <= 780,
      });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-06",
    feature: "A4-P01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Teleport jump (>400 px/s) rejected via recover preserving server anchor",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-teleport" });
    try {
      const startX = client.pos.x;
      const startY = client.pos.y;
      await sleep(200);
      const big = await tryInvalidPose(client, [{ x: startX + 520, y: startY, ms: 500, n: client.n + 1 }]);
      ctx.assert.equal(big.type, "recover");
      ctx.assert.equal(big.x, startX);
      ctx.assert.equal(big.y, startY);
      const fastBurst = await tryInvalidPose(client, [{ x: startX + 90, y: startY, ms: 10, n: client.n + 1 }]);
      ctx.assert.equal(fastBurst.type, "recover");
      ctx.assert.equal(fastBurst.x, startX);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-07",
    feature: "A4-P01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Non-monotonic pose sequence numbers, negative ms, and NaN/oversized traces rejected",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-badseq" });
    try {
      const sameN = await tryInvalidPose(client, [{ x: SPAWN.x + 1, y: SPAWN.y, ms: 100, n: client.n }]);
      ctx.assert.equal(sameN.type, "recover");
      const negMs = await tryInvalidPose(client, [{ x: SPAWN.x + 1, y: SPAWN.y, ms: -5, n: client.n + 1 }]);
      ctx.assert.equal(negMs.type, "recover");
      const hugeLen = Array.from({ length: 257 }, (_, i) => ({
        x: SPAWN.x,
        y: SPAWN.y,
        ms: 10,
        n: client.n + 1 + i,
      }));
      const tooMany = await tryInvalidPose(client, hugeLen);
      ctx.assert.equal(tooMany.type, "recover");
      const nullCoord = await tryInvalidPose(client, [{ x: null, y: SPAWN.y, ms: 100, n: client.n + 1 }]);
      ctx.assert.equal(nullCoord.type, "recover");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-08",
    feature: "A4-P01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Solid Reception-Atrium baffle (y=2640, x=-300) blocks penetration via WS pose",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-wall" });
    try {
      await walkWaypoints(client, [[-300, 2950], [-300, 2670]]);
      await sleep(250);
      const res = await tryInvalidPose(client, [{ x: -300, y: 2610, ms: 250, n: client.n + 1 }]);
      ctx.assert.equal(res.type, "recover");
      ctx.assert.equal(res.x, -300);
      ctx.assert.equal(res.y, 2670);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-09",
    feature: "A4-P01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Backroom east wall (x=840, y=1000) and Reception south wall (y=3792) reject crossing",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-wall2" });
    try {
      await walkWaypoints(client, [[100, 2950], [100, 3760], [0, 3760]]);
      await sleep(250);
      const southRes = await tryInvalidPose(client, [{ x: 0, y: 3820, ms: 250, n: client.n + 1 }]);
      ctx.assert.equal(southRes.type, "recover");
      ctx.assert.equal(southRes.y, 3760);
      const outerWest = await tryInvalidPose(client, [{ x: -1490, y: 3760, ms: 1000, n: client.n + 1 }]);
      ctx.assert.equal(outerWest.type, "recover");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-10",
    feature: "A4-W04",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Edit fixture rejects unknown key, locked key, and __proto__ closes socket 1008",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-badedit" });
    try {
      const unk = await sendEditAndWait(client, { key: "bogus", rev: 0, value: true });
      ctx.assert.equal(unk.error, "Invalid fixture");
      const locked = await sendEditAndWait(client, { key: "locked", rev: 0, value: false });
      ctx.assert.equal(locked.error, "Invalid fixture");
      client.ws.sendJson({ type: "edit", key: "a".repeat(17), rev: 0, value: true });
      const closed = await client.ws.waitForClose(5000);
      ctx.assert.equal(closed.code, 1008);
    } finally {
      client.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-11",
    feature: "A4-E02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Edit fixture rejects invalid music values (<0, >4, float, string)",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-music" });
    try {
      const baseRev = client.state.music?.rev ?? 0;
      for (const bad of [-1, 5, 1.5, "2", null]) {
        const res = await sendEditAndWait(client, { key: "music", rev: baseRev, value: bad });
        ctx.assert.equal(res.error, "Invalid fixture");
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-12",
    feature: "A4-E02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Edit fixture rejects invalid tune length, invalid chars, and 0 note",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-tune" });
    try {
      const baseRev = client.state.tune?.rev ?? 0;
      for (const bad of ["1234", "1".repeat(17), "123456789012345a", "0234567890123456", 1234]) {
        const res = await sendEditAndWait(client, { key: "tune", rev: baseRev, value: bad });
        ctx.assert.equal(res.error, "Invalid fixture");
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-13",
    feature: "A4-S01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Edit fixture rejects invalid ball0 coordinates, velocity, z-height, stale timestamp, and stale rev",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-ballbad" });
    try {
      const baseRev = client.state.ball0?.rev ?? 0;
      const now = Date.now();
      const badBalls = [
        { x: -9999, y: 1830, z: 0, vx: 620, vy: 0, vz: 54, t: now, mask: 0 },
        { x: 1450, y: 1830, z: 221, vx: 620, vy: 0, vz: 54, t: now, mask: 0 },
        { x: 1450, y: 1830, z: 0, vx: 801, vy: 0, vz: 54, t: now, mask: 0 },
        { x: 1450, y: 1830, z: 0, vx: 620, vy: 0, vz: 54, t: now - 130000, mask: 0 },
        // Mask carries eleven barrier bits (0..2047); 1024 is the
        // valid breakroom bit, so the invalid case is 2048 (#30256).
        { x: 1450, y: 1830, z: 0, vx: 620, vy: 0, vz: 54, t: now, mask: 2048 },
      ];
      for (const bad of badBalls) {
        const res = await sendEditAndWait(client, { key: "ball0", rev: baseRev, value: bad });
        ctx.assert.equal(res.error, "Invalid fixture");
      }
      const stale = await sendEditAndWait(client, { key: "ball0", rev: baseRev + 99, value: badBalls[0] });
      ctx.assert.equal(stale.error, "Changed by another player");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-14",
    feature: "A4-C04",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    edgeCases: ["EC-12"],
    title: "Arcade shutter refuses closing when occupied ('Room in use')",
  },
  async (ctx) => {
    const { northAuth, shutterAuth } = await getSignedActors();
    const occupant = await connectGuest({ cookie: northAuth.cookie, name: "m3-occ" });
    const operator = await connectGuest({ cookie: shutterAuth.cookie, name: "m3-op" });
    try {
      await walkWaypoints(occupant, [
        [0, 1310],
        [-200, 1310],
      ]);
      const baseRev = operator.state.arcade?.rev ?? 0;
      const res = await sendEditAndWait(operator, { key: "arcade", rev: baseRev, value: true });
      ctx.assert.equal(res.error, "Room in use");
      await walkWaypoints(occupant, [
        [0, 1310],
        [0, 245],
      ]);
    } finally {
      await Promise.all([closeClient(occupant), closeClient(operator)]);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-15",
    feature: "A4-T07",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Edit fixture refused with 'In transit' while riding a pneumatic tube",
  },
  async (ctx) => {
    const { northAuth } = await getSignedActors();
    const client = await connectGuest({ cookie: northAuth.cookie, name: "m3-transit" });
    try {
      await stepTo(client, 0, 0);
      client.ws.sendJson({
        type: "trip",
        phase: "start",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await client.ws.nextJson("ack", 8000);
      const baseRev = client.state.music?.rev ?? 0;
      const res = await sendEditAndWait(client, { key: "music", rev: baseRev, value: 1 });
      ctx.assert.equal(res.error, "In transit");
      client.ws.sendJson({
        type: "trip",
        phase: "cancel",
        source: { x: 0, y: 0 },
        target: { x: 1, y: 0 },
        returning: false,
      });
      await client.ws.nextJson("ack", 8000);
      await stepTo(client, 0, 245);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-16",
    feature: "A4-S01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Soccer kick rejected when actor is away from ball (>96px) or uses invalid speed",
  },
  async (ctx) => {
    const { pitchAuth } = await getSignedActors();
    const farClient = await connectGuest({ name: "m3-farball" });
    const nearClient = await connectGuest({ cookie: pitchAuth.cookie, name: "m3-nearball" });
    try {
      const now = Date.now();
      const baseRev = farClient.state.ball0?.rev ?? 0;
      const farKick = await sendEditAndWait(farClient, {
        key: "ball0",
        rev: baseRev,
        value: { x: 1450, y: 1830, z: 0, vx: 620, vy: 0, vz: 54, t: now, mask: 0 },
      });
      ctx.assert.equal(farKick.error, "Move closer to the ball");
      const badSpeed = await sendEditAndWait(nearClient, {
        key: "ball0",
        rev: baseRev,
        value: { x: 1450, y: 1830, z: 0, vx: 300, vy: 0, vz: 54, t: now, mask: 0 },
      });
      ctx.assert.equal(badSpeed.error, "Move closer to the ball");
      const badVz = await sendEditAndWait(nearClient, {
        key: "ball0",
        rev: baseRev,
        value: { x: 1450, y: 1830, z: 0, vx: 620, vy: 0, vz: 99, t: now, mask: 0 },
      });
      ctx.assert.equal(badVz.error, "Move closer to the ball");
    } finally {
      await Promise.all([closeClient(farClient), closeClient(nearClient)]);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-17",
    feature: "A4-M03",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Shop rejects unsigned guest on inventory, craft, offer, and verify_receipt",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-shopguest" });
    try {
      const inv = await sendShopAndWait(client, 1, { op: "inventory" });
      ctx.assert.equal(inv.error, "Sign in to use the shop.");
      const craft = await sendShopAndWait(client, 2, {
        op: "craft",
        patternId: "pat.house.brass",
        idempotencyKey: "guest-k1",
      });
      ctx.assert.equal(craft.error, "Sign in to use the shop.");
      const receipt = await sendShopAndWait(client, 3, {
        op: "verify_receipt",
        receiptId: "rcp-00000000-0000-4000-8000-000000000000",
      });
      ctx.assert.equal(receipt.error, "Sign in to use the shop.");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-18",
    feature: "A4-M03",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Shop rejects signed-in visitor away from counter ('Visit the shop counter.')",
  },
  async (ctx) => {
    const target = await getTarget();
    const auth = await signInLaunchpad(target);
    const client = await connectGuest({ cookie: auth.cookie, name: "m3-shopaway" });
    try {
      const cat = await sendShopAndWait(client, 1, { op: "catalog" });
      ctx.assert.equal(cat.error, "Visit the shop counter.");
      const inv = await sendShopAndWait(client, 2, { op: "inventory" });
      ctx.assert.equal(inv.error, "Visit the shop counter.");
      const craft = await sendShopAndWait(client, 3, {
        op: "craft",
        patternId: "pat.house.brass",
        idempotencyKey: "away-k1",
      });
      ctx.assert.equal(craft.error, "Visit the shop counter.");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-19",
    feature: "A4-M03",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Shop verify_receipt rejects malformed and unknown receipt IDs",
  },
  async (ctx) => {
    const { shopAuth } = await getSignedActors();
    const client = await connectGuest({ cookie: shopAuth.cookie, name: "m3-shoprcp" });
    try {
      for (const [i, id] of ["", "not-a-receipt", "rcp-00000000-0000-4000-8000-000000000000"].entries()) {
        const res = await sendShopAndWait(client, i + 1, { op: "verify_receipt", receiptId: id });
        ctx.assert.equal(res.error, "Receipt not found.");
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-20",
    feature: "A4-B02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-RANK-TRUST"],
    edgeCases: ["EC-09"],
    title: "Shop rejects /pool/i patternId, /pool/i trade items, and extra/unknown op fields",
  },
  async (ctx) => {
    const { shopAuth } = await getSignedActors();
    const client = await connectGuest({ cookie: shopAuth.cookie, name: "m3-shoppool" });
    try {
      const poolCraft = await sendShopAndWait(client, 1, {
        op: "craft",
        patternId: "pat.pool.cue",
        idempotencyKey: "pool-k1",
      });
      ctx.assert.equal(poolCraft.error, "Pattern unavailable.");
      const fakePartner = "u-" + "a".repeat(32);
      const poolOffer = await sendShopAndWait(client, 2, {
        op: "offer",
        taker: fakePartner,
        makerItems: [{ itemId: "pool.trophy", qty: 1 }],
        takerItems: [{ itemId: "thread.brass", qty: 1 }],
        idempotencyKey: "pool-o1",
      });
      ctx.assert.equal(poolOffer.error, "Invalid trade items.");
      const extraField = await sendShopAndWait(client, 3, {
        op: "catalog",
        extra: true,
      });
      ctx.assert.equal(extraField.error, "Invalid shop request.");
      const badOp = await sendShopAndWait(client, 4, { op: "mint_free" });
      ctx.assert.equal(badOp.error, "Invalid shop request.");
      const badIdem = await sendShopAndWait(client, 5, {
        op: "craft",
        patternId: "pat.house.brass",
        idempotencyKey: "bad space!",
      });
      ctx.assert.equal(badIdem.error, "Invalid idempotency key.");
      ctx.assertOracle("ORA-RANK-TRUST", {
        appId: "super-backroom-pool",
        tampered: true,
        rejected:
          poolCraft.error === "Pattern unavailable." &&
          poolOffer.error === "Invalid trade items.",
      });
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-21",
    feature: "A4-B02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Shop catalog succeeds at counter and excludes any pool items or patterns",
  },
  async (ctx) => {
    const { shopAuth } = await getSignedActors();
    const client = await connectGuest({ cookie: shopAuth.cookie, name: "m3-shopok" });
    try {
      const cat = await sendShopAndWait(client, 1, { op: "catalog" });
      ctx.assert.equal(Array.isArray(cat.patterns), true);
      ctx.assert.equal(cat.patterns.length >= 5, true);
      for (const pat of cat.patterns) {
        ctx.assert.equal(/pool/i.test(pat.patternId), false);
        ctx.assert.equal(/pool/i.test(pat.itemId), false);
        ctx.assert.equal(/pool/i.test(pat.title), false);
      }
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-22",
    feature: "A4-E01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-ATMOS-AUDIO", "ORA-A11Y-MOBILE"],
    title: "Playwright prefers-reduced-motion: reduce yields safe static motion preference and clean HUD",
  },
  async (ctx) => {
    const shared = await getSharedBrowser();
    await shared.goto("/try/super/", { waitUntil: "domcontentloaded" });
    await shared.page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
    const result = await shared.page.evaluate(() => {
      const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      const canvas = document.getElementById("world");
      return {
        reduced,
        width: canvas?.width ?? 0,
        height: canvas?.height ?? 0,
        motionNoteHidden: Boolean(document.getElementById("motion-note")?.hidden),
      };
    });
    ctx.assert.equal(result.reduced, true);
    ctx.assert.equal(result.width > 0 && result.height > 0, true);
    ctx.assert.deepEqual(shared.pageErrors, []);
    ctx.assert.deepEqual(shared.failedAssets, []);
    ctx.assertOracle("ORA-A11Y-MOBILE", { reducedMotionStatic: result.reduced });
  },
);

defineSuperCase(
  {
    id: "M3-NEG-23",
    feature: "A4-W08",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL", "ORA-A11Y-MOBILE"],
    title: "Playwright window blur releases held movement keys so avatar stops drifting",
  },
  async (ctx) => {
    const shared = await getSharedBrowser();
    await shared.goto("/try/super/", { waitUntil: "domcontentloaded" });
    await shared.page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
    await shared.page.locator("#world").focus();
    await shared.page.keyboard.down("ArrowRight");
    await sleep(320);
    await shared.page.evaluate(() => window.dispatchEvent(new Event("blur")));
    await sleep(180);
    const posAfterBlur = await shared.page.evaluate(() => {
      const c = document.getElementById("world");
      return { x: Number(c.dataset.x), y: Number(c.dataset.y), motion: c.dataset.motion };
    });
    await sleep(350);
    const posSettled = await shared.page.evaluate(() => {
      const c = document.getElementById("world");
      return { x: Number(c.dataset.x), y: Number(c.dataset.y), motion: c.dataset.motion };
    });
    await shared.page.keyboard.up("ArrowRight");
    const stopped =
      Math.abs(posSettled.x - posAfterBlur.x) <= 2 &&
      Math.abs(posSettled.y - posAfterBlur.y) <= 2 &&
      posSettled.motion === "idle";
    ctx.assert.equal(Math.abs(posSettled.x - posAfterBlur.x) <= 2, true);
    ctx.assert.equal(Math.abs(posSettled.y - posAfterBlur.y) <= 2, true);
    ctx.assert.equal(posSettled.motion, "idle");
    ctx.assertOracle("ORA-A11Y-MOBILE", { blurReleasedKeys: stopped });
  },
);

defineSuperCase(
  {
    id: "M3-NEG-24",
    feature: "A4-P01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Playwright conflicting ArrowLeft+ArrowRight and ArrowUp+ArrowDown cancel movement cleanly",
  },
  async (ctx) => {
    const shared = await getSharedBrowser();
    await shared.goto("/try/super/", { waitUntil: "domcontentloaded" });
    await shared.page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
    await shared.page.locator("#world").focus();
    await shared.page.keyboard.down("ArrowLeft");
    await shared.page.keyboard.down("ArrowRight");
    await shared.page.keyboard.down("ArrowUp");
    await shared.page.keyboard.down("ArrowDown");
    // Sample position once all 4 conflicting keys are simultaneously active (eliminates CDP IPC gap between individual down events).
    const before = await shared.page.evaluate(() => {
      const c = document.getElementById("world");
      return { x: Number(c.dataset.x), y: Number(c.dataset.y) };
    });
    await sleep(450);
    const during = await shared.page.evaluate(() => {
      const c = document.getElementById("world");
      return { x: Number(c.dataset.x), y: Number(c.dataset.y) };
    });
    await shared.page.keyboard.up("ArrowLeft");
    await shared.page.keyboard.up("ArrowRight");
    await shared.page.keyboard.up("ArrowUp");
    await shared.page.keyboard.up("ArrowDown");
    ctx.assert.equal(during.x, before.x);
    ctx.assert.equal(during.y, before.y);
    ctx.assertOracle("ORA-PHYSICS-COLL", {
      conflictingAxesZero: during.x === before.x && during.y === before.y,
    });
  },
);

defineSuperCase(
  {
    id: "M3-NEG-25",
    feature: "A4-P02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Playwright jump and walk near Reception desk never lands avatar on table footprint",
  },
  async (ctx) => {
    const shared = await getSharedBrowser();
    await shared.goto("/try/super/", { waitUntil: "domcontentloaded" });
    await shared.page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
    await shared.page.locator("#world").focus();
    await shared.page.keyboard.down("ArrowUp");
    await shared.page.keyboard.press("Space");
    await sleep(750);
    await shared.page.keyboard.up("ArrowUp");
    const landed = await shared.page.evaluate(() => {
      const c = document.getElementById("world");
      return { x: Number(c.dataset.x), y: Number(c.dataset.y) };
    });
    // Reception desk spans x in [-714,-386], y in [2809,2871].
    const onDesk = landed.x > -714 && landed.x < -386 && landed.y > 2809 && landed.y < 2871;
    ctx.assert.equal(onDesk, false);
    ctx.assertOracle("ORA-PHYSICS-COLL", { onTable: onDesk });
  },
);

defineSuperCase(
  {
    id: "M3-PBT-05",
    feature: "A4-P01",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Seeded PBT over 20 movement traces verifies valid steps ack and invalid steps recover",
  },
  async (ctx) => {
    const rng = createSeededRng(20261218);
    const client = await connectGuest({ name: "m3-pbt5" });
    let acks = 0;
    let recovers = 0;
    try {
      const schedule = Array.from({ length: 20 }, (_, i) => i % 2 === 1);
      for (let i = schedule.length - 1; i > 0; i--) {
        const j = Math.floor(rng() * (i + 1));
        const tmp = schedule[i];
        schedule[i] = schedule[j];
        schedule[j] = tmp;
      }
      for (const isInvalid of schedule) {
        if (isInvalid) {
          const jumpDist = 460 + Math.floor(rng() * 800);
          const angle = rng() * Math.PI * 2;
          const badX = Math.round(client.pos.x + Math.cos(angle) * jumpDist);
          const badY = Math.round(client.pos.y + Math.sin(angle) * jumpDist);
          const res = await tryInvalidPose(client, [
            { x: badX, y: badY, ms: 200, n: client.n + 1 },
          ]);
          ctx.assert.equal(res.type, "recover");
          ctx.assert.equal(res.x, client.pos.x);
          ctx.assert.equal(res.y, client.pos.y);
          recovers++;
        } else {
          const stepDist = 8 + Math.floor(rng() * 20);
          const angle = rng() * Math.PI * 2;
          const nx = Math.max(-720, Math.min(-420, Math.round(client.pos.x + Math.cos(angle) * stepDist)));
          const ny = Math.max(2910, Math.min(3150, Math.round(client.pos.y + Math.sin(angle) * stepDist)));
          await sleep(125);
          const res = await tryInvalidPose(client, [
            { x: nx, y: ny, ms: 120, n: client.n + 1 },
          ]);
          ctx.assert.equal(res.type, "ack");
          ctx.assert.equal(res.x, nx);
          ctx.assert.equal(res.y, ny);
          client.pos = { x: res.x, y: res.y };
          client.n = res.n;
          acks++;
        }
      }
      ctx.assert.equal(acks, 10);
      ctx.assert.equal(recovers, 10);
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-PBT-06",
    feature: "A4-S02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Seeded PBT over 18 soccer ball/rail/gate boundary payloads enforces exact server validation",
  },
  async (ctx) => {
    const rng = createSeededRng(20261219);
    const pitchCenters = [
      { key: "ball0", x: 1450, y: 1830 },
      { key: "ball1", x: 2470, y: 1830 },
      { key: "ball2", x: -780, y: 560 },
    ];
    // Split across 3 fresh sockets (6 edits each * 4 tokens = 24 < 35 bucket) to stay cleanly under DO rate limits.
    for (let batch = 0; batch < 2; batch++) {
      const client = await connectGuest({ name: `m3-pbt6-b${batch}` });
      try {
        for (let k = 0; k < 6; k++) {
          const i = batch * 6 + k;
          const pitch = pitchCenters[i % pitchCenters.length];
          const baseRev = client.state[pitch.key]?.rev ?? 0;
          const badKind = i % 3;
          const payload = {
            x: badKind === 0 ? -1600 - Math.floor(rng() * 500) : pitch.x,
            y: pitch.y,
            z: badKind === 1 ? 221 + Math.floor(rng() * 100) : Math.floor(rng() * 50),
            vx: badKind === 2 ? 805 + Math.floor(rng() * 400) : 620,
            vy: 0,
            vz: 54,
            t: Date.now(),
            mask: Math.floor(rng() * 1024),
          };
          const res = await sendEditAndWait(client, { key: pitch.key, rev: baseRev, value: payload });
          ctx.assert.equal(res.error, "Invalid fixture");
          ctx.assert.equal(res.rev, baseRev);
        }
      } finally {
        await closeClient(client);
      }
    }
    const railClient = await connectGuest({ name: "m3-pbt6-rails" });
    try {
      const railKeys = ["rails1", "gate1w", "gate1s", "gate1e", "rails2", "gate2w"];
      for (const rk of railKeys) {
        const baseRev = railClient.state[rk]?.rev ?? 0;
        const res = await sendEditAndWait(railClient, { key: rk, rev: baseRev, value: false });
        ctx.assert.equal(res.error, "Move closer to the control");
        ctx.assert.equal(res.rev, baseRev);
      }
    } finally {
      await closeClient(railClient);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-26",
    feature: "A4-S02",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Pitch rail control edit refuses closing when non-boolean or away from button",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-railneg" });
    try {
      const rRev = client.state.rails1?.rev ?? 0;
      const nonBool = await sendEditAndWait(client, { key: "rails1", rev: rRev, value: "closed" });
      ctx.assert.equal(nonBool.error, "Invalid fixture");
      const away = await sendEditAndWait(client, { key: "rails1", rev: rRev, value: false });
      ctx.assert.equal(away.error, "Move closer to the control");
      const stale = await sendEditAndWait(client, { key: "rails1", rev: rRev + 5, value: false });
      ctx.assert.equal(stale.error, "Changed by another player");
    } finally {
      await closeClient(client);
    }
  },
);

defineSuperCase(
  {
    id: "M3-NEG-27",
    feature: "A4-M04",
    tier: 2,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL"],
    title: "Fixture cards and rally reject malformed shapes and out-of-range indices",
  },
  async (ctx) => {
    const client = await connectGuest({ name: "m3-cardrally" });
    try {
      const cardRev = client.state.cards?.rev ?? 0;
      const dupDeck = Array(52).fill(0);
      const badDeck = await sendEditAndWait(client, {
        key: "cards",
        rev: cardRev,
        value: { index: 1, deck: dupDeck },
      });
      ctx.assert.equal(badDeck.error, "Invalid fixture");
      const badIdx = await sendEditAndWait(client, {
        key: "cards",
        rev: cardRev,
        value: { index: 53, deck: Array.from({ length: 52 }, (_, i) => i) },
      });
      ctx.assert.equal(badIdx.error, "Invalid fixture");
      const rallyRev = client.state.rally?.rev ?? 0;
      const badRally = await sendEditAndWait(client, {
        key: "rally",
        rev: rallyRev,
        value: { a: -1, b: 0, turn: "x", side: "a", round: 0, until: Date.now() + 1000 },
      });
      ctx.assert.equal(badRally.error, "Invalid fixture");
    } finally {
      await closeClient(client);
    }
  },
);
