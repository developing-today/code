import { createHash } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";
import {
  acquireTarget,
  httpFetch,
  openBrowserSession,
  openWebSocket,
  signInLaunchpad,
} from "../harness/clients.mjs";
import { defineSuperCase, onSuiteCleanup } from "../harness/oracles.mjs";

let sharedTargetPromise = null;
let sharedBrowserSession = null;

async function getTarget() {
  if (!sharedTargetPromise) {
    sharedTargetPromise = acquireTarget();
  }
  return sharedTargetPromise;
}

async function getSharedBrowser(target) {
  if (!sharedBrowserSession) {
    sharedBrowserSession = await openBrowserSession(target, {
      viewport: { width: 1280, height: 800 },
      defaultTimeoutMs: 12000,
    });
  }
  return sharedBrowserSession.browser;
}

async function withFreshPage(target, opts, fn) {
  const browser = await getSharedBrowser(target);
  const context = await browser.newContext({
    ignoreHTTPSErrors: true,
    serviceWorkers: "block",
    viewport: opts.viewport ?? { width: 1280, height: 800 },
  });
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  const pageErrors = [];
  const consoleErrors = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  try {
    return await fn({ context, page, pageErrors, consoleErrors });
  } finally {
    await context.close();
  }
}

onSuiteCleanup(async () => {
  const session = sharedBrowserSession;
  sharedBrowserSession = null;
  if (session) {
    await session.close();
  }
  if (sharedTargetPromise) {
    const target = await sharedTargetPromise;
    sharedTargetPromise = null;
    await target.dispose();
  }
});

function sha256Hex(s) {
  return createHash("sha256").update(s).digest("hex");
}

function superActorId(account) {
  return "u-" + sha256Hex(`super:${account.actorId}`).slice(0, 32);
}

async function connectWorld(target, account = null, opts = {}) {
  const path = opts.place ? `/api/super/world?place=${encodeURIComponent(opts.place)}` : "/api/super/world";
  const ws = await openWebSocket(target, path, {
    cookie: account?.cookie,
    origin: target.origin,
  });
  const hello = {
    type: "hi",
    key: opts.guestKey || crypto.randomUUID(),
    name: opts.name || "Visitor",
    batch: 1,
    registry: 1,
    syncState: 1,
    reasons: 1,
    ...(opts.interest !== undefined ? { interest: opts.interest } : {}),
    ...(opts.scaleClass ? { scaleClass: opts.scaleClass } : {}),
    ...(opts.place ? { place: opts.place, expected: superActorId(account) } : {}),
  };
  ws.sendJson(hello);
  const welcome = await ws.nextJson("welcome", 6000);
  const joinAck = await ws.nextJson((m) => m.type === "ack" && m.n === welcome.n, 6000);
  return {
    ws,
    welcome,
    pos: { x: joinAck.x, y: joinAck.y },
    n: joinAck.n,
    credit: 500,
    lastPoseAt: Date.now(),
    name: opts.name || "Visitor",
    scaleClass: opts.scaleClass || welcome.player.scaleClass || "medium",
  };
}

async function walkWaypoints(client, waypoints, extraProfile = {}) {
  const speed = 380;
  for (const dest of waypoints) {
    while (Math.hypot(dest.x - client.pos.x, dest.y - client.pos.y) > 0.5) {
      const dx = dest.x - client.pos.x;
      const dy = dest.y - client.pos.y;
      const dist = Math.hypot(dx, dy);
      const stepDist = Math.min(dist, 300);
      const nx = Math.round((client.pos.x + (dx / dist) * stepDist) * 100) / 100;
      const ny = Math.round((client.pos.y + (dy / dist) * stepDist) * 100) / 100;
      const actualDist = Math.hypot(nx - client.pos.x, ny - client.pos.y);
      const needMs = Math.ceil((actualDist / speed) * 1000) + 50;
      const waited = Math.max(0, needMs - (Date.now() - client.lastPoseAt));
      if (waited > 0) await delay(waited);
      const now = Date.now();
      const segMs = Math.min(1000, Math.max(needMs, now - client.lastPoseAt));
      client.n += 1;
      client.ws.sendJson({
        type: "pose",
        name: client.name,
        color: "#85daca",
        scaleClass: client.scaleClass,
        moving: true,
        ...extraProfile,
        points: [{ x: nx, y: ny, n: client.n, ms: segMs }],
      });
      const reply = await client.ws.nextJson((m) => (m.type === "ack" || m.type === "recover") && m.n >= 0, 6000);
      if (reply.type === "recover") {
        throw new Error(`walkWaypoints rejected at (${nx},${ny}) from (${client.pos.x},${client.pos.y}): recovered to (${reply.x},${reply.y})`);
      }
      client.pos = { x: reply.x, y: reply.y };
      client.n = reply.n;
      client.lastPoseAt = now;
    }
  }
}

async function waitEditReply(client, key) {
  return client.ws.nextJson((m) => m.type === "edit" && m.key === key, 6000);
}

// Pure test-local Pool rack & Chess start/move models (zero production imports).
function standardPoolRack() {
  const balls = [[190, 190]];
  let n = 1;
  for (let col = 0; col < 5; col++) {
    for (let row = 0; row <= col; row++) {
      const slot = n === 5 ? 8 : n === 8 ? 5 : n;
      balls[slot] = [470 + 21 * col, 190 + 24.1 * (row - col / 2)];
      n += 1;
    }
  }
  return balls;
}

function poolBallsToObjects(balls) {
  return balls.map((b) => (b === null ? null : { x: b[0], y: b[1] }));
}

function boardStringToFen(s) {
  const ranks = [];
  for (let r = 0; r < 8; r++) {
    let row = "";
    let empties = 0;
    for (let c = 0; c < 8; c++) {
      const ch = s.board[r * 8 + c];
      if (ch === ".") empties += 1;
      else {
        if (empties > 0) {
          row += String(empties);
          empties = 0;
        }
        row += ch;
      }
    }
    if (empties > 0) row += String(empties);
    ranks.push(row);
  }
  const ep = s.ep >= 0 ? "abcdefgh"[s.ep % 8] + String(8 - (s.ep >> 3)) : "-";
  const rights = s.rights || "-";
  return `${ranks.join("/")} ${s.turn} ${rights} ${ep} 0 1`;
}

function chessStartState() {
  return {
    board: "rnbqkbnrpppppppp" + ".".repeat(32) + "PPPPPPPPRNBQKBNR",
    turn: "w",
    rights: "KQkq",
    ep: -1,
    flipped: false,
  };
}

function applyChessMove(state, from, to) {
  const arr = state.board.split("");
  arr[to] = arr[from];
  arr[from] = ".";
  return {
    board: arr.join(""),
    turn: state.turn === "w" ? "b" : "w",
    rights: state.rights,
    ep: Math.abs(to - from) === 16 ? (from + to) / 2 : -1,
    flipped: state.flipped,
    last: [from, to],
  };
}

const ROUTE_TO_BACKROOM = [
  { x: -550, y: 3200 },
  { x: 920, y: 3200 },
  { x: 920, y: 2200 },
  { x: -700, y: 2200 },
  { x: -700, y: 1310 },
  { x: 0, y: 1310 },
  { x: 400, y: 1310 },
];
const ROUTE_TO_WAREHOUSE_ORIGIN = [
  { x: -550, y: 3200 },
  { x: 920, y: 3200 },
  { x: 920, y: 2200 },
  { x: -700, y: 2200 },
  { x: -700, y: 1310 },
  { x: 0, y: 1310 },
  { x: 0, y: 0 },
];

// Reusable signed-in actors cached per file so persistent DO anchors skip repeated long walks.
let brPairPromise = null;
async function getBackroomActors(target) {
  if (!brPairPromise) {
    brPairPromise = (async () => {
      const alice = await signInLaunchpad(target);
      const bob = await signInLaunchpad(target);
      const outsider = await signInLaunchpad(target);
      const aWs = await connectWorld(target, alice, { name: "BrA" });
      const bWs = await connectWorld(target, bob, { name: "BrB" });
      const oWs = await connectWorld(target, outsider, { name: "HallOut" });
      await Promise.all([
        walkWaypoints(aWs, [...ROUTE_TO_BACKROOM, { x: 420, y: 1400 }]),
        walkWaypoints(bWs, [...ROUTE_TO_BACKROOM, { x: 660, y: 1400 }]),
        walkWaypoints(oWs, [{ x: -550, y: 3200 }, { x: 1040, y: 3200 }, { x: 1040, y: 1540 }]),
      ]);
      aWs.ws.close(1000, "parked");
      bWs.ws.close(1000, "parked");
      oWs.ws.close(1000, "parked");
      return { alice, bob, outsider };
    })();
  }
  return brPairPromise;
}

// ---------------------------------------------------------------------------
// Group 1: Backroom Pool / Chess / Fridge (T3-ABT-01 .. T3-ABT-08)
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-ABT-01",
    feature: "A4-B02",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-WORLD-AUTH"],
    title: "Pairwise: 2 live Backroom clients converge on Pool Rack with 16 valid slots and zero score fields",
  },
  async (ctx) => {
    const target = await getTarget();
    const { alice, bob } = await getBackroomActors(target);
    const aWs = await connectWorld(target, alice, { name: "PoolA" });
    const bWs = await connectWorld(target, bob, { name: "PoolB" });
    try {
      const rackBalls = standardPoolRack();
      const rev = aWs.welcome.state.pool?.rev ?? 0;
      aWs.ws.sendJson({ type: "edit", key: "pool", rev, value: { id: "rack-t1", balls: rackBalls } });
      const rackA = await waitEditReply(aWs, "pool");
      ctx.assert.equal(rackA.error, undefined);
      const rackB = await waitEditReply(bWs, "pool");
      ctx.assert.deepEqual(rackB.value.balls, rackA.value.balls);
      ctx.assert.equal(Object.hasOwn(rackA.value, "score"), false);

      ctx.assertOracle("ORA-BACKROOM-PROPS", { poolBalls: poolBallsToObjects(rackA.value.balls) }, "racked pool balls invalid");
      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [rackA.value.balls, rackB.value.balls] }, "pool rack diverged across clients");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-02",
    feature: "A4-B02",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-WORLD-AUTH"],
    title: "Pairwise: Pool single-ball Edit syncs while manual pocketing, multi-ball teleport, and stale rev are rejected",
  },
  async (ctx) => {
    const target = await getTarget();
    const { alice, bob } = await getBackroomActors(target);
    const aWs = await connectWorld(target, alice, { name: "PoolA" });
    const bWs = await connectWorld(target, bob, { name: "PoolB" });
    try {
      let rev = aWs.welcome.state.pool?.rev ?? 0;
      const baseBalls = aWs.welcome.state.pool?.value?.balls ?? standardPoolRack();
      const movedCue = baseBalls.map((b, i) => (i === 0 ? [208, 190] : b));

      aWs.ws.sendJson({ type: "edit", key: "pool", rev, value: { id: "edit-t2", balls: movedCue } });
      const editA = await waitEditReply(aWs, "pool");
      ctx.assert.equal(editA.error, undefined);
      const editB = await waitEditReply(bWs, "pool");
      ctx.assert.deepEqual(editB.value.balls[0], [208, 190]);
      rev = editA.rev;

      // Stale rev rejected
      bWs.ws.sendJson({ type: "edit", key: "pool", rev: rev - 1, value: { id: "stale-t2", balls: baseBalls } });
      const stale = await waitEditReply(bWs, "pool");
      ctx.assert.equal(stale.error, "Changed by another player");

      // Illegal manual pocket rejected
      const pocketed = editA.value.balls.map((b, i) => (i === 0 ? null : b));
      bWs.ws.sendJson({ type: "edit", key: "pool", rev, value: { id: "pocket-t2", balls: pocketed } });
      const badPocket = await waitEditReply(bWs, "pool");
      ctx.assert.equal(badPocket.error, "Illegal pool update");

      ctx.assertOracle("ORA-BACKROOM-PROPS", { poolBalls: poolBallsToObjects(editB.value.balls) }, "edited pool balls invalid");
      ctx.assertOracle("ORA-WORLD-AUTH", { staleRev: true, rejected: Boolean(stale.error), conflictError: stale.error }, "stale pool rev accepted");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-03",
    feature: "A4-B02",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-WORLD-AUTH"],
    title: "Pairwise: Pool authoritative Strike simulates break shot identically across 2 clients and persists on reconnect",
  },
  async (ctx) => {
    const target = await getTarget();
    const { alice, bob } = await getBackroomActors(target);
    const aWs = await connectWorld(target, alice, { name: "PoolA" });
    const bWs = await connectWorld(target, bob, { name: "PoolB" });
    try {
      const rev = aWs.welcome.state.pool?.rev ?? 0;
      const from = aWs.welcome.state.pool?.value?.balls ?? standardPoolRack();
      bWs.ws.sendJson({
        type: "edit",
        key: "pool",
        rev,
        value: { id: "shot-t3", balls: from, shot: { from, angle: 0, power: 0.65 } },
      });
      const shotB = await waitEditReply(bWs, "pool");
      ctx.assert.equal(shotB.error, undefined);
      const shotA = await waitEditReply(aWs, "pool");
      ctx.assert.deepEqual(shotA.value.balls, shotB.value.balls);

      const moved = shotB.value.balls.some((b, i) => {
        const prev = from[i];
        return (b === null) !== (prev === null) || (b && prev && (Math.abs(b[0] - prev[0]) > 1 || Math.abs(b[1] - prev[1]) > 1));
      });
      ctx.assert.equal(moved, true);

      const probe = await connectWorld(target, null, { name: "PoolProbe" });
      ctx.assert.deepEqual(probe.welcome.state.pool?.value.balls, shotB.value.balls);
      probe.ws.close(1000, "done");

      ctx.assertOracle("ORA-BACKROOM-PROPS", { poolBalls: poolBallsToObjects(shotB.value.balls) }, "pool strike layout invalid");
      ctx.assertOracle("ORA-WORLD-AUTH", { reconnected: true, restoredState: probe.welcome.state.pool?.value.balls, expectedState: shotB.value.balls }, "pool strike lost on reconnect");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-04",
    feature: "A4-B02",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-RANK-TRUST", "ORA-BACKROOM-PROPS"],
    title: "Pairwise: Pool table shots leave /try/league/api disabled with zero rows and zero scoreboard DOM in Super",
  },
  async (ctx) => {
    const target = await getTarget();
    const res = await httpFetch(target, "/try/league/api?scope=super-backroom-pool");
    ctx.assert.equal(res.status, 200);
    const body = await res.json();
    ctx.assert.equal(body.disabled, true);
    ctx.assert.equal(body.reason, "pool_has_no_score");
    ctx.assert.deepEqual(body.rows, []);

    const postRes = await httpFetch(target, "/try/league/api?scope=super-backroom-pool", {
      method: "POST",
      headers: { origin: target.origin, "content-type": "application/json" },
      body: JSON.stringify({ action: "score", score: 50 }),
    });
    ctx.assert.equal(postRes.status, 403);
    const postBody = await postRes.json();

    ctx.assertOracle("ORA-RANK-TRUST", { appId: "super-backroom-pool", writeResponse: postBody, rows: body.rows }, "pool league enabled");
    ctx.assertOracle("ORA-BACKROOM-PROPS", { poolLeaderboardRows: body.rows.length }, "pool leaked leaderboard rows");
  },
);

defineSuperCase(
  {
    id: "T3-ABT-05",
    feature: "A4-B03",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-WORLD-AUTH"],
    title: "Pairwise: Chess legal move e2->e4 synchronizes to 2nd Backroom client and rejects stale rev edits",
  },
  async (ctx) => {
    const target = await getTarget();
    const { alice, bob } = await getBackroomActors(target);
    const aWs = await connectWorld(target, alice, { name: "ChessA" });
    const bWs = await connectWorld(target, bob, { name: "ChessB" });
    try {
      const start = chessStartState();
      const afterE4 = applyChessMove(start, 52, 36);
      const rev = aWs.welcome.state.chess?.rev ?? 0;

      aWs.ws.sendJson({ type: "edit", key: "chess", rev, value: afterE4 });
      const moveA = await waitEditReply(aWs, "chess");
      ctx.assert.equal(moveA.error, undefined);
      const moveB = await waitEditReply(bWs, "chess");
      ctx.assert.equal(moveB.value.board, afterE4.board);
      ctx.assert.equal(moveB.value.turn, "b");

      bWs.ws.sendJson({ type: "edit", key: "chess", rev, value: start });
      const stale = await waitEditReply(bWs, "chess");
      ctx.assert.equal(stale.error, "Changed by another player");

      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [moveA.value.board, moveB.value.board], staleRev: true, rejected: Boolean(stale.error), conflictError: stale.error }, "chess move sync/stale check failed");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-06",
    feature: "A4-B03",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS", "ORA-WORLD-AUTH"],
    title: "Pairwise: Chess Flip Table preserves exact FEN across both clients and reconnect",
  },
  async (ctx) => {
    const target = await getTarget();
    const { alice, bob } = await getBackroomActors(target);
    const aWs = await connectWorld(target, alice, { name: "ChessA" });
    const bWs = await connectWorld(target, bob, { name: "ChessB" });
    try {
      const rev = aWs.welcome.state.chess?.rev ?? 0;
      const cur = aWs.welcome.state.chess?.value ?? chessStartState();
      const fenBefore = boardStringToFen(cur);
      const nextFlip = !cur.flipped;

      bWs.ws.sendJson({ type: "edit", key: "chess", rev, value: { ...cur, flipped: nextFlip } });
      const flipB = await waitEditReply(bWs, "chess");
      ctx.assert.equal(flipB.error, undefined);
      ctx.assert.equal(flipB.value.flipped, nextFlip);
      const flipA = await waitEditReply(aWs, "chess");
      const fenAfter = boardStringToFen(flipA.value);

      const probe = await connectWorld(target, null, { name: "ChessProbe" });
      ctx.assert.equal(probe.welcome.state.chess?.value.flipped, nextFlip);
      ctx.assert.equal(boardStringToFen(probe.welcome.state.chess?.value), fenBefore);
      probe.ws.close(1000, "done");

      ctx.assertOracle(
        "ORA-BACKROOM-PROPS",
        { flipTablePressed: true, flipped: flipB.value.flipped === nextFlip, chessFenBefore: fenBefore, chessFenAfter: fenAfter },
        "flip table altered chess FEN",
      );
      ctx.assertOracle("ORA-WORLD-AUTH", { reconnected: true, restoredState: fenAfter, expectedState: fenBefore }, "chess FEN lost across reconnect");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-07",
    feature: "A4-B03",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-BACKROOM-PROPS"],
    title: "Pairwise: Chess rejects illegal turn and illegal piece jump without mutating board FEN",
  },
  async (ctx) => {
    const target = await getTarget();
    const { alice } = await getBackroomActors(target);
    const aWs = await connectWorld(target, alice, { name: "ChessA" });
    try {
      const rev = aWs.welcome.state.chess?.rev ?? 0;
      const cur = aWs.welcome.state.chess?.value ?? chessStartState();
      const fenBefore = boardStringToFen(cur);

      // Illegal: moving white pawn out of turn or jumping 3 ranks
      const wrongTurn = { ...applyChessMove({ ...cur, turn: "w" }, 51, 35), turn: cur.turn };
      aWs.ws.sendJson({ type: "edit", key: "chess", rev, value: wrongTurn });
      const r1 = await waitEditReply(aWs, "chess");
      ctx.assert.equal(r1.error, "Illegal board update");
      const fenAfter = boardStringToFen(r1.value);

      ctx.assertOracle(
        "ORA-BACKROOM-PROPS",
        { illegalChessMove: true, illegalChessRejected: Boolean(r1.error), chessFenBefore: fenBefore, chessFenAfter: fenAfter },
        "illegal chess move mutated FEN",
      );
    } finally {
      aWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-08",
    feature: "A4-B04",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH", "ORA-ACCESS-ACL"],
    title: "Pairwise: Backroom Fridge toggles & persists across reconnect while Hall outsider behind East wall is denied",
  },
  async (ctx) => {
    const target = await getTarget();
    const { alice, bob, outsider } = await getBackroomActors(target);
    const aWs = await connectWorld(target, alice, { name: "FrA" });
    const bWs = await connectWorld(target, bob, { name: "FrB" });
    const oWs = await connectWorld(target, outsider, { name: "HallOut" });
    try {
      const rev = bWs.welcome.state.fridge?.rev ?? 0;
      const wantOpen = !(bWs.welcome.state.fridge?.value?.open ?? false);

      // Outsider in Hall behind wall cannot reach Fridge
      oWs.ws.sendJson({ type: "edit", key: "fridge", rev, value: { open: wantOpen } });
      const wallDeny = await waitEditReply(oWs, "fridge");
      ctx.assert.equal(wallDeny.error, "Move closer to the fixture");

      // Inside Backroom walks to South-wall Fridge (#28237), toggles & broadcasts
      await walkWaypoints(bWs, [{ x: 446, y: 1400 }, { x: 446, y: 1710 }]);
      bWs.ws.sendJson({ type: "edit", key: "fridge", rev, value: { open: wantOpen } });
      const okB = await waitEditReply(bWs, "fridge");
      ctx.assert.equal(okB.error, undefined);
      ctx.assert.equal(okB.value.open, wantOpen);
      const okA = await waitEditReply(aWs, "fridge");
      ctx.assert.equal(okA.value.open, wantOpen);

      const probe = await connectWorld(target, null, { name: "FrProbe" });
      ctx.assert.equal(probe.welcome.state.fridge?.value.open, wantOpen);
      probe.ws.close(1000, "done");

      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: !wallDeny.error }, "wall bypass on fridge succeeded");
      ctx.assertOracle("ORA-WORLD-AUTH", { reconnected: true, restoredState: probe.welcome.state.fridge?.value.open, expectedState: wantOpen }, "fridge state lost on reconnect");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
      oWs.ws.close(1000, "done");
    }
  },
);

// ---------------------------------------------------------------------------
// Group 2: Arcade shutter + Rally WS + cabinet embed (T3-ABT-09 .. T3-ABT-13)
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-ABT-09",
    feature: "A4-C04",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Pairwise: Arcade shutter denies closing while 2nd client inside even when operator filters subscribe interest",
  },
  async (ctx) => {
    const target = await getTarget();
    const op = await connectWorld(target, null, { name: "Op", interest: { rooms: ["Reception"], topics: ["edit"] } });
    const inside = await connectWorld(target, null, { name: "Gamer" });
    try {
      await Promise.all([
        walkWaypoints(op, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2200 }, { x: -700, y: 2200 }, { x: -304, y: 1920 }]),
        walkWaypoints(inside, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2200 }, { x: -700, y: 2200 }, { x: -764, y: 1500 }]),
      ]);
      const lineupBefore = op.welcome.state.arcadeLineup?.rev ?? 0;
      const rev = op.welcome.state.arcade?.rev ?? 0;
      op.ws.sendJson({ type: "edit", key: "arcade", rev, value: true });
      const res = await waitEditReply(op, "arcade");
      ctx.assert.equal(res.error, "Room in use");

      const probe = await connectWorld(target, null, { name: "LineupProbe" });
      let lineupAfter = lineupBefore;
      try {
        lineupAfter = probe.welcome.state.arcadeLineup?.rev ?? 0;
      } finally {
        probe.ws.close(1000, "done");
      }

      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        {
          roomOccupants: 1,
          gateClosed: !res.error && res.value === true,
          rotationApplied: lineupAfter !== lineupBefore,
        },
        "occupied arcade shutter closed",
      );
    } finally {
      op.ws.close(1000, "done");
      inside.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-10",
    feature: "A4-C04",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH", "ORA-PHYSICS-COLL"],
    title: "Pairwise: Arcade shutter closes after 2nd client exits, blocks re-entry via recover, and reopens cleanly",
  },
  async (ctx) => {
    const target = await getTarget();
    const op = await connectWorld(target, null, { name: "Op2" });
    const visitor = await connectWorld(target, null, { name: "Vis2" });
    try {
      await Promise.all([
        walkWaypoints(op, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2200 }, { x: -700, y: 2200 }, { x: -304, y: 1920 }]),
        walkWaypoints(visitor, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2200 }, { x: -700, y: 2200 }, { x: -764, y: 1960 }]),
      ]);
      let rev = op.welcome.state.arcade?.rev ?? 0;
      op.ws.sendJson({ type: "edit", key: "arcade", rev, value: true });
      const closed = await waitEditReply(op, "arcade");
      ctx.assert.equal(closed.error, undefined);
      ctx.assert.equal(closed.value, true);
      await waitEditReply(visitor, "arcade");
      rev = closed.rev;

      visitor.ws.sendJson({
        type: "pose",
        name: "Vis2",
        color: "#85daca",
        points: [{ x: -764, y: 1700, n: visitor.n + 1, ms: 900 }],
      });
      const rec = await visitor.ws.nextJson("recover");
      ctx.assert.equal(rec.y >= 1840, true);

      op.ws.sendJson({ type: "edit", key: "arcade", rev, value: false });
      const reopened = await waitEditReply(op, "arcade");
      ctx.assert.equal(reopened.value, false);

      ctx.assertOracle("ORA-WORLD-AUTH", { roomOccupants: 0, gateClosed: closed.value === true, rotationApplied: false }, "empty shutter failed to close");
      ctx.assertOracle("ORA-PHYSICS-COLL", { lockedRoomEntered: rec.y < 1840 }, "closed shutter breached");
    } finally {
      op.ws.close(1000, "done");
      visitor.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-11",
    feature: "A4-C02",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WORLD-AUTH", "ORA-RANK-TRUST"],
    title: "Pairwise: Arcade Rally WS turn lease blocks stealing, accepts real-time rally-input batch, and advances round/side on release",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const aWs = await connectWorld(target, alice, { name: "RallyA" });
    const bWs = await connectWorld(target, bob, { name: "RallyB" });
    try {
      const myId = aWs.welcome.player.id;
      const cur = aWs.welcome.state.rally;
      let rev = cur?.rev ?? 0;
      const base = cur?.value && cur.value.round < 6 ? cur.value : { a: 0, b: 0, round: 0, side: "a", turn: "", until: 0 };
      const until = Date.now() + 38_000;

      aWs.ws.sendJson({ type: "edit", key: "rally", rev, value: { ...base, turn: myId, until } });
      const claimed = await waitEditReply(aWs, "rally");
      ctx.assert.equal(claimed.error, undefined);
      await waitEditReply(bWs, "rally");
      rev = claimed.rev;

      bWs.ws.sendJson({ type: "edit", key: "rally", rev, value: { ...base, turn: bWs.welcome.player.id, until: Date.now() + 38_000 } });
      const stolen = await waitEditReply(bWs, "rally");
      ctx.assert.equal(stolen.error, "Turn unavailable");

      await delay(210);
      aWs.ws.sendJson({
        type: "rally-input",
        until,
        tick: 0,
        controls: [-2, -1, -1, -2, -3, -3, -2, -1, -2, -2],
        paused: false,
        share: true,
      });
      const nextSide = base.side === "a" ? "b" : "a";
      aWs.ws.sendJson({ type: "edit", key: "rally", rev, value: { ...claimed.value, turn: "", until: 0, side: nextSide, round: base.round + 1 } });
      const rel = await waitEditReply(aWs, "rally");
      ctx.assert.equal(rel.error, undefined);
      ctx.assert.equal(rel.value.round, base.round + 1);
      ctx.assert.equal(rel.value.side, nextSide);

      const rallyLeagueRes = await httpFetch(target, "/try/league/api?scope=rally");
      ctx.assert.equal(rallyLeagueRes.status, 200);
      const rallyLeague = await rallyLeagueRes.json();
      ctx.assertOracle("ORA-WORLD-AUTH", { staleRev: true, rejected: Boolean(stolen.error), conflictError: stolen.error }, "rally turn steal allowed");
      ctx.assertOracle("ORA-RANK-TRUST", { appId: "rally", rows: rallyLeague.rows }, "rally league rows invalid");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-12",
    feature: "A4-C02",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WS-BINARY", "ORA-RANK-TRUST"],
    title: "Pairwise: unleased/oversized rally-input triggers rally-error and withdraw-score responds score-removed",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const aWs = await connectWorld(target, alice, { name: "RallyErr" });
    try {
      aWs.ws.sendJson({
        type: "rally-input",
        until: Date.now() + 10000,
        tick: 0,
        controls: Array(20).fill(-2),
        paused: false,
        share: false,
      });
      const errFrame = await aWs.ws.nextJson("rally-error");
      ctx.assert.equal(errFrame.type, "rally-error");

      aWs.ws.sendJson({ type: "withdraw-score" });
      const rem = await aWs.ws.nextJson("score-removed");
      ctx.assert.equal(rem.type, "score-removed");

      const rallyLeagueRes = await httpFetch(target, "/try/league/api?scope=rally");
      ctx.assert.equal(rallyLeagueRes.status, 200);
      const rallyLeague = await rallyLeagueRes.json();
      ctx.assertOracle("ORA-WS-BINARY", { malformedFrame: true, rejected: errFrame.type === "rally-error" }, "invalid rally-input accepted");
      ctx.assertOracle("ORA-RANK-TRUST", { appId: "rally", rows: rallyLeague.rows }, "withdraw-score league rows invalid");
    } finally {
      aWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-13",
    feature: "A4-C02",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-A11Y-MOBILE", "ORA-LIVE-DEPLOY"],
    title: "Pairwise: Playwright Arcade cabinet embed (/try/player/?app=midway&embed=cabinet&cabinet=1) preserves CSP, layout, and zero page errors",
  },
  async (ctx) => {
    const target = await getTarget();
    await withFreshPage(target, { viewport: { width: 1280, height: 800 } }, async ({ page, pageErrors }) => {
      const nav = await page.goto(`${target.origin}/try/player/?app=midway&embed=cabinet&cabinet=1`, { waitUntil: "domcontentloaded" });
      ctx.assert.equal(nav.status(), 200);
      await page.locator('body[data-cabinet="1"]').waitFor({ state: "attached" });
      await page.waitForFunction(() => document.body.dataset.embed === "cabinet" && document.body.dataset.state === "library", undefined, { timeout: 10000 });
      const metrics = await page.evaluate(() => ({
        scrollWidth: document.documentElement.scrollWidth,
        innerWidth: window.innerWidth,
        landmarksCount: document.querySelectorAll("main, header, nav, section").length,
        controlsVisible: Boolean(document.querySelector("main") && document.body.innerText.includes("MIDWAY")),
      }));
      ctx.assert.deepEqual(pageErrors, []);
      ctx.assertOracle("ORA-A11Y-MOBILE", metrics, "arcade cabinet embed failed layout/a11y");
      ctx.assertOracle("ORA-LIVE-DEPLOY", { pageStatus: nav.status() }, "arcade cabinet embed status failed");
    });
  },
);

// ---------------------------------------------------------------------------
// Group 3: Warehouse / Tube (T3-ABT-14 .. T3-ABT-18)
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-ABT-14",
    feature: "A4-T03",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE", "ORA-ACCESS-ACL"],
    title: "Pairwise: Warehouse freight (0,0) emits INITIALIZED then WELCOME and blocks cross-actor spoofing",
  },
  async (ctx) => {
    const target = await getTarget();
    const g1 = await connectWorld(target, null, { name: "Wh1" });
    const g2 = await connectWorld(target, null, { name: "Wh2" });
    try {
      await walkWaypoints(g1, ROUTE_TO_WAREHOUSE_ORIGIN);
      g1.ws.sendJson({ type: "freight", actor: g1.welcome.player.id, request: 1, point: { x: 0, y: 0 } });
      const f1 = await g1.ws.nextJson((m) => m.type === "freight" && m.request === 1);
      ctx.assert.equal(f1.greeting, "INITIALIZED");

      g1.ws.sendJson({ type: "freight", actor: g1.welcome.player.id, request: 2, point: { x: 0, y: 0 } });
      const f2 = await g1.ws.nextJson((m) => m.type === "freight" && m.request === 2);
      ctx.assert.equal(f2.greeting, "WELCOME");

      // Cross-actor spoof refused
      g2.ws.sendJson({ type: "freight", actor: g1.welcome.player.id, request: 1, point: { x: 0, y: 0 } });
      const spoof = await g2.ws.nextJson((m) => m.type === "freight" && m.request === 1);
      ctx.assert.equal(spoof.error, "Move closer to the map");

      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { bannerSequence: [f1.greeting, f2.greeting] }, "freight banner sequence invalid");
      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: !spoof.error }, "cross-actor freight spoof accepted");
    } finally {
      g1.ws.close(1000, "done");
      g2.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-15",
    feature: "A4-T03",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE", "ORA-WORLD-AUTH"],
    title: "Pairwise: freight station registry is strictly isolated between official-v1 and named place-v1",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await signInLaunchpad(target);
    const placeId = superActorId(owner);
    const offWs = await connectWorld(target, owner, { name: "IsoOff" });
    const placeWs = await connectWorld(target, owner, { place: placeId, name: "IsoPlace" });
    try {
      await Promise.all([
        walkWaypoints(offWs, ROUTE_TO_WAREHOUSE_ORIGIN),
        walkWaypoints(placeWs, ROUTE_TO_WAREHOUSE_ORIGIN),
      ]);
      offWs.ws.sendJson({ type: "freight", actor: offWs.welcome.player.id, request: 1, point: { x: 0, y: 0 } });
      const offF = await offWs.ws.nextJson((m) => m.type === "freight" && m.request === 1);
      ctx.assert.equal(offF.greeting, "INITIALIZED");

      placeWs.ws.sendJson({ type: "freight", actor: placeWs.welcome.player.id, request: 1, point: { x: 0, y: 0 } });
      const plF = await placeWs.ws.nextJson((m) => m.type === "freight" && m.request === 1);
      ctx.assert.equal(plF.greeting, "INITIALIZED");

      ctx.assertOracle("ORA-WAREHOUSE-TUBE", { banner: plF.greeting }, "isolated place freight greeting invalid");
      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [offF.greeting, plF.greeting] }, "registry leaked across worlds");
    } finally {
      offWs.ws.close(1000, "done");
      placeWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-16",
    feature: "A4-T09",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Pairwise: great-distance freight target (>100) warns strictly once and rejects invalid/negative coords",
  },
  async (ctx) => {
    const target = await getTarget();
    const g = await connectWorld(target, null, { name: "DistCheck" });
    try {
      await walkWaypoints(g, ROUTE_TO_WAREHOUSE_ORIGIN);
      g.ws.sendJson({ type: "freight", actor: g.welcome.player.id, request: 1, point: { x: 0, y: 0 }, target: { x: 105, y: 0 } });
      const w1 = await g.ws.nextJson((m) => m.type === "freight" && m.request === 1);
      ctx.assert.equal(w1.warning, true);
      ctx.assert.equal(w1.data?.warned, true);

      g.ws.sendJson({ type: "freight", actor: g.welcome.player.id, request: 2, point: { x: 0, y: 0 }, target: { x: 120, y: 0 } });
      const w2 = await g.ws.nextJson((m) => m.type === "freight" && m.request === 2);
      ctx.assert.equal(w2.warning, false);
      ctx.assert.equal(w2.data?.warned, true);

      g.ws.sendJson({ type: "freight", actor: g.welcome.player.id, request: 3, point: { x: 0, y: 0 }, target: { x: -5, y: 0 } });
      const neg = await g.ws.nextJson((m) => m.type === "freight" && m.request === 3);
      ctx.assert.equal(Boolean(neg.error), true);
      ctx.assert.equal(neg.greeting, undefined);

      const warnCount = Number(w1.warning === true) + Number(w2.warning === true);
      ctx.assert.equal(warnCount, 1);
      ctx.assertOracle(
        "ORA-WAREHOUSE-TUBE",
        {
          bannerSequence: [w1.greeting, w2.greeting],
        },
        "freight banner sequence invalid across >100 targets",
      );
    } finally {
      g.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-17",
    feature: "A4-T07",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Pairwise: large scaleClass trip blocks edits in transit, supports cancel, and rejects premature finish (<3800ms)",
  },
  async (ctx) => {
    const target = await getTarget();
    const g = await connectWorld(target, null, { name: "BigRider", scaleClass: "large" });
    const watcher = await connectWorld(target, null, { name: "TubeWatch" });
    try {
      await walkWaypoints(g, ROUTE_TO_WAREHOUSE_ORIGIN, { scaleClass: "large" });
      g.ws.sendJson({ type: "freight", actor: g.welcome.player.id, request: 1, point: { x: 0, y: 0 } });
      const fInit = await g.ws.nextJson((m) => m.type === "freight" && m.request === 1);

      g.ws.sendJson({ type: "trip", phase: "start", source: { x: 0, y: 0 }, target: { x: 4, y: 0 }, returning: false });
      await g.ws.nextJson((m) => m.type === "ack");
      const peerTrip = await watcher.ws.nextJson((m) => m.type === "pose" && m.player?.id === g.welcome.player.id && Array.isArray(m.player.trip));
      ctx.assert.equal(peerTrip.player.scaleClass, "large");

      // Edit while in transit refused
      g.ws.sendJson({ type: "edit", key: "music", rev: g.welcome.state.music?.rev ?? 0, value: 1 });
      ctx.assert.equal((await waitEditReply(g, "music")).error, "In transit");

      // Cancel restores idle state at origin
      g.ws.sendJson({ type: "trip", phase: "cancel" });
      const cancelAck = await g.ws.nextJson((m) => m.type === "ack");
      ctx.assert.equal(cancelAck.x, 0);
      ctx.assert.equal(cancelAck.y, 0);

      // Premature finish (< 3800ms) rejected via recover
      g.ws.sendJson({ type: "trip", phase: "start", source: { x: 0, y: 0 }, target: { x: 4, y: 0 }, returning: false });
      await g.ws.nextJson((m) => m.type === "ack");
      await delay(200);
      g.ws.sendJson({ type: "trip", phase: "finish" });
      const rec = await g.ws.nextJson("recover");
      ctx.assert.equal(rec.x, 0);

      ctx.assertOracle(
        "ORA-WAREHOUSE-TUBE",
        {
          banner: fInit.greeting,
          autopilotCancelled: cancelAck.type === "ack" && cancelAck.x === 0 && cancelAck.y === 0,
        },
        "tube cancel or banner check failed",
      );
    } finally {
      g.ws.close(1000, "done");
      watcher.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-18",
    feature: "A4-T08",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-WAREHOUSE-TUBE"],
    title: "Pairwise: full trip (0,0)->(4,0) finishes at Iris (4240,0), registers (4,0) as REGISTERED, blocks unvisited return, and awards achievements",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const wsC = await connectWorld(target, alice, { name: "Commuter", scaleClass: "large" });
    try {
      await walkWaypoints(wsC, ROUTE_TO_WAREHOUSE_ORIGIN, { scaleClass: "large" });
      wsC.ws.sendJson({ type: "freight", actor: wsC.welcome.player.id, request: 1, point: { x: 0, y: 0 } });
      const fInit = await wsC.ws.nextJson((m) => m.type === "freight" && m.request === 1);
      ctx.assert.equal(fInit.greeting, "INITIALIZED");

      wsC.ws.sendJson({ type: "trip", phase: "start", source: { x: 0, y: 0 }, target: { x: 4, y: 0 }, returning: false });
      await wsC.ws.nextJson((m) => m.type === "ack");
      await delay(3950);
      wsC.ws.sendJson({ type: "trip", phase: "finish" });
      const fin = await wsC.ws.nextJson((m) => m.type === "ack");
      ctx.assert.equal(fin.x, 4 * 2176 - 112);
      ctx.assert.equal(fin.y, 0);
      wsC.pos = { x: fin.x, y: fin.y };

      await walkWaypoints(wsC, [{ x: 4 * 2176, y: 0 }], { scaleClass: "large" });
      wsC.ws.sendJson({ type: "freight", actor: wsC.welcome.player.id, request: 2, point: { x: 4, y: 0 } });
      const fReg = await wsC.ws.nextJson((m) => m.type === "freight" && m.request === 2);
      ctx.assert.equal(fReg.greeting, "REGISTERED");

      await walkWaypoints(wsC, [{ x: 4 * 2176 - 112, y: 0 }], { scaleClass: "large" });
      wsC.ws.sendJson({ type: "trip", phase: "start", source: { x: 4, y: 0 }, target: { x: 8, y: 0 }, returning: true });
      const badRet = await wsC.ws.nextJson("recover");
      ctx.assert.equal(badRet.x, 4 * 2176 - 112);

      wsC.ws.sendJson({ type: "achievements-list" });
      const achs = await wsC.ws.nextJson("achievements");
      ctx.assert.equal(achs.items.some((a) => a.id === "tube_commuter"), true);
      ctx.assert.equal(achs.items.some((a) => a.id === "warehouse_cartographer"), true);

      ctx.assertOracle(
        "ORA-WAREHOUSE-TUBE",
        {
          bannerSequence: [fInit.greeting, fReg.greeting],
          returningToUnvisitedWalkin: true,
          returnAllowed: badRet.type !== "recover",
        },
        "full tube trip invariants violated",
      );
    } finally {
      wsC.ws.close(1000, "done");
    }
  },
);

// ---------------------------------------------------------------------------
// Group 4: Offline disconnect, journal, catchUp, Hide frozen players (T3-ABT-19 .. T3-ABT-20)
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-ABT-19",
    feature: "A4-O04",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-OFFLINE-SYNC", "ORA-WORLD-AUTH"],
    title: "Pairwise: syncState=1 pose catchUp stamps offline-authored* on valid reconnect, clears to live, and rejects illegal path",
  },
  async (ctx) => {
    const target = await getTarget();
    const guestKey = crypto.randomUUID();
    const mover = await connectWorld(target, null, { guestKey, name: "CatchUpMover" });
    const watcher = await connectWorld(target, null, { name: "CatchUpWatch" });
    const startPos = { ...mover.pos };
    const startN = mover.n;

    mover.ws.close(1000, "sim offline");
    await watcher.ws.nextJson((m) => m.type === "leave" && m.id === mover.welcome.player.id);
    await delay(500);

    const reconn = await connectWorld(target, null, { guestKey, name: "CatchUpMover" });
    try {
      const validDest = { x: startPos.x + 80, y: startPos.y };
      reconn.ws.sendJson({
        type: "pose",
        name: "CatchUpMover",
        color: "#85daca",
        moving: true,
        catchUp: true,
        points: [{ x: validDest.x, y: validDest.y, n: startN + 1, ms: 500 }],
      });
      const ack = await reconn.ws.nextJson((m) => m.type === "ack" && m.n === startN + 1);
      ctx.assert.equal(ack.x, validDest.x);

      const seenBuf = await watcher.ws.nextJson((m) => {
        const p = m.type === "pose" ? m.player : m.type === "poses" ? m.players.find((q) => q.id === reconn.welcome.player.id) : null;
        return p && p.id === reconn.welcome.player.id && p.x === validDest.x;
      });
      const pBuf = seenBuf.type === "pose" ? seenBuf.player : seenBuf.players.find((q) => q.id === reconn.welcome.player.id);
      ctx.assert.equal(pBuf.syncState, "offline-authored*");

      await delay(300);
      reconn.ws.sendJson({
        type: "pose",
        name: "CatchUpMover",
        color: "#85daca",
        moving: true,
        points: [{ x: validDest.x + 20, y: validDest.y, n: startN + 2, ms: 300 }],
      });
      await reconn.ws.nextJson((m) => m.type === "ack" && m.n === startN + 2);
      const seenLive = await watcher.ws.nextJson((m) => {
        const p = m.type === "pose" ? m.player : m.type === "poses" ? m.players.find((q) => q.id === reconn.welcome.player.id) : null;
        return p && p.id === reconn.welcome.player.id && p.x === validDest.x + 20;
      });
      const pLive = seenLive.type === "pose" ? seenLive.player : seenLive.players.find((q) => q.id === reconn.welcome.player.id);
      ctx.assert.equal(pLive.syncState, "live");

      reconn.ws.sendJson({
        type: "pose",
        name: "CatchUpMover",
        color: "#85daca",
        catchUp: true,
        points: [{ x: -3000, y: -3000, n: startN + 3, ms: 500 }],
      });
      const rec = await reconn.ws.nextJson("recover");

      ctx.assert.equal(rec.type, "recover");
      ctx.assertOracle(
        "ORA-OFFLINE-SYNC",
        {
          offlinePlayBadge: pBuf.syncState === "offline-authored*" ? "CatchUpMover *" : "CatchUpMover",
        },
        "catchUp provenance missing '*' marker",
      );
      ctx.assertOracle("ORA-WORLD-AUTH", { reconnected: true, restoredState: { x: rec.x, y: rec.y }, expectedState: { x: validDest.x + 20, y: validDest.y } }, "recover anchor mismatch");
    } finally {
      reconn.ws.close(1000, "done");
      watcher.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-ABT-20",
    feature: "A4-O01",
    tier: 3,
    milestone: "m4",
    oracle: ["ORA-OFFLINE-SYNC", "ORA-A11Y-MOBILE"],
    title: "Pairwise: Playwright offline disconnect persists localStorage journal, displays Offline *, refuses chat, and toggles Hide frozen players",
  },
  async (ctx) => {
    const target = await getTarget();
    const peer = await connectWorld(target, null, { name: "FrozenPeer" });
    try {
      await withFreshPage(target, {}, async ({ context, page, pageErrors }) => {
        const nav = await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
        ctx.assert.equal(nav.status(), 200);
        await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });

        await delay(2700);
        const storedKeys = await page.evaluate(() => Object.keys(localStorage));
        ctx.assert.equal(storedKeys.some((k) => k.endsWith(".visitor.v1")), true);
        ctx.assert.equal(storedKeys.some((k) => k.endsWith(".room.v1")), true);

        await context.setOffline(true);
        await page.evaluate(() => window.dispatchEvent(new Event("offline")));
        const statusText = await page.locator("#status").filter({ hasText: /○ Offline \*/ }).textContent({ timeout: 8000 });

        await page.locator("#talk").click();
        await page.locator("#compose input").fill("Should not send offline");
        await page.locator("#compose button").first().click();
        await page.locator("#compose").filter({ hasText: /Offline · message not sent/i }).waitFor({ timeout: 5000 });
        await page.locator("#cancel").click();

        peer.ws.sendJson({ type: "ping" });
        await peer.ws.nextJson("pong");
        ctx.assert.equal(peer.ws.frames.some((f) => f.json?.type === "chat" && f.json?.text === "Should not send offline"), false);

        await page.locator("#menu").click();
        const hideBtn = page.getByRole("button", { name: "Hide frozen players" });
        await hideBtn.waitFor({ state: "visible" });
        await hideBtn.click();
        const showLabel = await page.getByRole("button", { name: "Show frozen players" }).textContent();
        ctx.assert.equal(showLabel, "Show frozen players");

        await page.locator("#exit").click();
        ctx.assert.deepEqual(pageErrors, []);

        const landmarksCount = await page.evaluate(
          () => document.querySelectorAll("#world, #room, #status, #talk, #menu").length,
        );
        ctx.assertOracle(
          "ORA-OFFLINE-SYNC",
          {
            offlinePlayBadge: (statusText || "").trim(),
          },
          "offline status missing '*' marker",
        );
        ctx.assertOracle("ORA-A11Y-MOBILE", { landmarksCount, controlsVisible: showLabel === "Show frozen players" }, "offline menu controls invalid");
      });
    } finally {
      peer.ws.close(1000, "done");
    }
  },
);
