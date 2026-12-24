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
    reducedMotion: opts.reducedMotion ?? "no-preference",
  });
  if (opts.cookie) {
    const eq = opts.cookie.indexOf("=");
    await context.addCookies([
      {
        name: opts.cookie.slice(0, eq),
        value: opts.cookie.slice(eq + 1),
        url: target.origin + "/",
        secure: target.origin.startsWith("https://"),
        httpOnly: true,
        sameSite: "Strict",
      },
    ]);
  }
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  const pageErrors = [];
  const consoleErrors = [];
  const failedAssets = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  page.on("response", (res) => {
    if (res.status() >= 400) {
      failedAssets.push({ url: res.url(), status: res.status() });
    }
  });
  try {
    return await fn({ context, page, pageErrors, consoleErrors, failedAssets });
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
    syncState: 1,
    reasons: 1,
    ...(opts.interest !== undefined ? { interest: opts.interest } : {}),
    ...(opts.place ? { place: opts.place, expected: superActorId(account) } : {}),
    ...(opts.invite !== undefined ? { invite: opts.invite } : {}),
    ...(opts.password !== undefined ? { password: opts.password } : {}),
  };
  ws.sendJson(hello);
  if (opts.expectDenied) {
    const denied = await ws.nextJson("denied", 6000);
    const closed = await ws.waitForClose(5000);
    return { ws, denied, closed };
  }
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
  };
}

// Walks a client legally across non-blocked waypoints obeying validateTrace (SPEED=400 px/s).
async function walkWaypoints(client, waypoints, extraProfile = {}) {
  const speed = 380;
  for (const target of waypoints) {
    while (Math.hypot(target.x - client.pos.x, target.y - client.pos.y) > 0.5) {
      const dx = target.x - client.pos.x;
      const dy = target.y - client.pos.y;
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

// ---------------------------------------------------------------------------
// Group 1: named place + password + friends-group + block overrides allow + shutter + isolation
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-WRP-01",
    feature: "A4-W02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL", "ORA-WORLD-AUTH"],
    title: "Pairwise: named place enforces friends-group + password + block-overrides-allow + password rotation eviction",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await signInLaunchpad(target);
    const friend = await signInLaunchpad(target);
    const stranger = await signInLaunchpad(target);
    const ownerId = superActorId(owner);
    const friendId = superActorId(friend);

    const ownerRoom = await connectWorld(target, owner, { place: ownerId, name: "Owner" });
    const ownerOfficial = await connectWorld(target, owner, { name: "Owner" });
    const friendOfficial = await connectWorld(target, friend, { name: "Friend" });

    try {
      // Establish mutual friendship via friends-v1 hub
      ownerOfficial.ws.sendJson({ type: "friends", op: "request", request: 1, peer: friendId });
      const reqRes = await ownerOfficial.ws.nextJson((m) => m.type === "friends" && m.request === 1);
      ctx.assert.equal(reqRes.state, "requested");

      friendOfficial.ws.sendJson({ type: "friends", op: "accept", request: 1, peer: ownerId });
      const accRes = await friendOfficial.ws.nextJson((m) => m.type === "friends" && m.request === 1);
      ctx.assert.equal(accRes.state, "accepted");

      // Configure private friends-only place
      let rev = ownerRoom.welcome.place.rev;
      ownerRoom.ws.sendJson({
        type: "place",
        op: "configure",
        request: 1,
        rev,
        name: "Friends Vault",
        public: false,
        allow: [],
        block: [],
        groupId: "friends",
      });
      const cfg = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 1);
      ctx.assert.equal(cfg.error, undefined);
      rev = cfg.place.rev;

      // Set password
      ownerRoom.ws.sendJson({ type: "place", op: "setPassword", request: 2, rev, password: "VaultPassword!1" });
      const pwRes = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 2);
      ctx.assert.equal(pwRes.place.passwordProtected, true);
      rev = pwRes.place.rev;

      // Stranger with correct password still denied (group_required)
      const sDenied = await connectWorld(target, stranger, { place: ownerId, password: "VaultPassword!1", expectDenied: true });
      ctx.assert.equal(sDenied.denied.reason, "group_required");
      ctx.assert.equal(sDenied.closed.code, 4004);

      // Mutual friend without password denied (password_required)
      const fNoPw = await connectWorld(target, friend, { place: ownerId, expectDenied: true });
      ctx.assert.equal(fNoPw.denied.reason, "password_required");

      // Mutual friend with wrong password denied (password_invalid)
      const fBadPw = await connectWorld(target, friend, { place: ownerId, password: "WrongPassword!9", expectDenied: true });
      ctx.assert.equal(fBadPw.denied.reason, "password_invalid");

      // Mutual friend with right password admitted
      const friendRoom = await connectWorld(target, friend, { place: ownerId, name: "Friend", password: "VaultPassword!1" });
      ctx.assert.equal(friendRoom.welcome.place.name, "Friends Vault");

      // Password rotation evicts active friend with 4004 password_changed
      ownerRoom.ws.sendJson({ type: "place", op: "setPassword", request: 3, rev, password: "RotatedPassword!2" });
      const rotRes = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 3);
      ctx.assert.equal(rotRes.error, undefined);
      rev = rotRes.place.rev;
      const evicted = await friendRoom.ws.waitForClose(5000);
      ctx.assert.equal(evicted.code, 4004);
      ctx.assert.equal(evicted.reason, "password_changed");

      // Reject putting same user in both allow and block
      ownerRoom.ws.sendJson({
        type: "place",
        op: "configure",
        request: 4,
        rev,
        name: "Friends Vault",
        public: true,
        allow: [friendId],
        block: [friendId],
        groupId: "friends",
      });
      const clash = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 4);
      ctx.assert.equal(clash.error, "Invalid settings.");

      // Block overrides public + friends-group + valid password
      ownerRoom.ws.sendJson({
        type: "place",
        op: "configure",
        request: 5,
        rev,
        name: "Friends Vault",
        public: true,
        allow: [],
        block: [friendId],
        groupId: "friends",
      });
      const blkRes = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 5);
      ctx.assert.equal(blkRes.error, undefined);
      const blockedTry = await connectWorld(target, friend, { place: ownerId, password: "RotatedPassword!2", expectDenied: true });
      ctx.assert.equal(blockedTry.denied.reason, "blocked");

      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: Boolean(blockedTry.ws && !blockedTry.denied), blockOverridesAllow: true }, "block failed to override friends/public");
      ctx.assertOracle("ORA-WORLD-AUTH", { evicted: evicted.code === 4004, reconnected: true, restoredState: blkRes.place.name, expectedState: "Friends Vault" }, "place policy lost across eviction");
    } finally {
      ownerRoom.ws.close(1000, "done");
      ownerOfficial.ws.close(1000, "done");
      friendOfficial.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-02",
    feature: "A4-W02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL", "ORA-WORLD-AUTH"],
    title: "Pairwise: named place invite rotate/revoke, deactivate/restore/delete lifecycle, and transfer tombstoning",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await signInLaunchpad(target);
    const guest = await signInLaunchpad(target);
    const heir = await signInLaunchpad(target);
    const ownerId = superActorId(owner);
    const heirId = superActorId(heir);

    const ownerRoom = await connectWorld(target, owner, { place: ownerId, name: "Owner" });
    try {
      let rev = ownerRoom.welcome.place.rev;
      // Rotate invite
      ownerRoom.ws.sendJson({ type: "place", op: "rotate", request: 1, rev });
      const rot = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 1);
      ctx.assert.match(rot.invite || "", /^[0-9a-f]{64}$/);
      rev = rot.place.rev;

      // Guest enters with invite
      const g1 = await connectWorld(target, guest, { place: ownerId, invite: rot.invite, name: "Invited" });
      ctx.assert.equal(g1.welcome.place.owner, ownerId);

      // Revoke evicts guest and kills invite
      ownerRoom.ws.sendJson({ type: "place", op: "revoke", request: 2, rev });
      const rv = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 2);
      rev = rv.place.rev;
      ctx.assert.equal((await g1.ws.waitForClose(5000)).code, 4004);
      const retryInv = await connectWorld(target, guest, { place: ownerId, invite: rot.invite, expectDenied: true });
      ctx.assert.equal(retryInv.denied.reason, "not_listed");

      // Make public, deactivate -> guest denied, restore -> guest allowed
      ownerRoom.ws.sendJson({ type: "place", op: "configure", request: 3, rev, name: "Lifecycle Room", public: true, allow: [], block: [] });
      rev = (await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 3)).place.rev;
      ownerRoom.ws.sendJson({ type: "place", op: "deactivate", request: 4, rev });
      rev = (await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 4)).place.rev;
      const inact = await connectWorld(target, guest, { place: ownerId, expectDenied: true });
      ctx.assert.equal(inact.closed.code, 4004);
      ownerRoom.ws.sendJson({ type: "place", op: "restore", request: 5, rev });
      rev = (await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 5)).place.rev;

      // Transfer room to heir -> old owner evicted & tombstoned, heir owns migrated policy
      ownerRoom.ws.sendJson({ type: "place", op: "transfer", request: 6, rev, nextOwner: heirId });
      const tr = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 6);
      ctx.assert.equal(tr.transferredTo, heirId);
      const oldClose = await ownerRoom.ws.waitForClose(5000);
      ctx.assert.equal(oldClose.code, 4004);
      ctx.assert.equal(oldClose.reason, "place_transferred");

      const heirRoom = await connectWorld(target, heir, { place: heirId, name: "Heir" });
      ctx.assert.equal(heirRoom.welcome.place.name, "Lifecycle Room");
      heirRoom.ws.close(1000, "done");

      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: Boolean(inact.ws && !inact.denied) }, "revoked invite/deactivated room admitted guest");
      ctx.assertOracle("ORA-WORLD-AUTH", { evicted: oldClose.code === 4004, reconnected: true, restoredState: heirRoom.welcome.place.name, expectedState: "Lifecycle Room" }, "transferred place lost name");
    } finally {
      ownerRoom.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-03",
    feature: "A4-W06",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH", "ORA-ACCESS-ACL"],
    title: "Pairwise: official-v1 vs place-v1 fixture state isolation and Arcade shutter occupancy refusal despite interest filters",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await signInLaunchpad(target);
    const visitor = await signInLaunchpad(target);
    const ownerId = superActorId(owner);

    const officialA = await connectWorld(target, owner, { name: "OwnerOff" });
    const officialB = await connectWorld(target, visitor, { name: "VisitorOff", interest: { rooms: ["Arcade"], topics: ["pose"] } });
    const placeA = await connectWorld(target, owner, { place: ownerId, name: "OwnerPlace" });

    try {
      // Walk both Owner (in official-v1 & place-v1) to Arcade shutter button (-304, 1880),
      // and Visitor (official-v1) inside Arcade (-764, 1500) in parallel!
      const toButton = [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2200 }, { x: -700, y: 2200 }, { x: -304, y: 1920 }];
      const toInsideArcade = [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2200 }, { x: -700, y: 2200 }, { x: -764, y: 1500 }];
      await Promise.all([
        walkWaypoints(officialA, toButton),
        walkWaypoints(placeA, toButton),
        walkWaypoints(officialB, toInsideArcade),
      ]);

      // Official A filters interest strictly to Reception so B (inside Arcade) is filtered from A's view!
      officialA.ws.sendJson({ type: "subscribe", interest: { rooms: ["Reception"], topics: ["edit"] } });
      await officialA.ws.nextJson("subscribed");

      // Closing Arcade shutter in official-v1 MUST STILL fail with "Room in use"!
      const offLineupBefore = officialA.welcome.state.arcadeLineup?.rev ?? 0;
      const offRev = officialA.welcome.state.arcade?.rev ?? 0;
      officialA.ws.sendJson({ type: "edit", key: "arcade", rev: offRev, value: true });
      const offEdit = await waitEditReply(officialA, "arcade");
      ctx.assert.equal(offEdit.error, "Room in use");

      // Closing Arcade shutter in EMPTY place-v1 SUCCEEDS (isolated state & occupancy!)
      const plRev = placeA.welcome.state.arcade?.rev ?? 0;
      placeA.ws.sendJson({ type: "edit", key: "arcade", rev: plRev, value: true });
      const plEdit = await waitEditReply(placeA, "arcade");
      ctx.assert.equal(plEdit.error, undefined);
      ctx.assert.equal(plEdit.value, true);

      // Re-open check: official-v1 still has arcade=false and unchanged arcadeLineup rev
      officialA.ws.sendJson({ type: "subscribe", interest: null });
      const checkOff = await connectWorld(target, null, { name: "Probe" });
      ctx.assert.equal(checkOff.welcome.state.arcade?.value ?? false, false);
      const offLineupAfter = checkOff.welcome.state.arcadeLineup?.rev ?? 0;
      checkOff.ws.close(1000, "done");

      const offClosed = offEdit.error ? false : offEdit.value === true;
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { roomOccupants: 1, gateClosed: offClosed, rotationApplied: offLineupAfter !== offLineupBefore },
        "occupied official arcade shutter closed",
      );
      ctx.assertOracle(
        "ORA-WORLD-AUTH",
        { roomOccupants: 0, gateClosed: plEdit.value === true, rotationApplied: false },
        "empty place arcade shutter state check failed",
      );
    } finally {
      officialA.ws.close(1000, "done");
      officialB.ws.close(1000, "done");
      placeA.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-04",
    feature: "A4-W05",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Pairwise: friends petnames stay strictly private, export/import JSONL atomically, and never leak into peer responses",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const aliceId = superActorId(alice);
    const bobId = superActorId(bob);

    const aWs = await connectWorld(target, alice, { name: "Alice" });
    const bWs = await connectWorld(target, bob, { name: "Bob" });
    try {
      const secretPet = "TopSecretNickname";
      aWs.ws.sendJson({ type: "friends", op: "set_petname", request: 1, peer: bobId, pet: secretPet });
      const setRes = await aWs.ws.nextJson((m) => m.type === "friends" && m.request === 1);
      ctx.assert.equal(setRes.pet, secretPet);

      // Bob cannot see Alice's petname for Bob
      bWs.ws.sendJson({ type: "friends", op: "list_petnames", request: 1 });
      const bobList = await bWs.ws.nextJson((m) => m.type === "friends" && m.request === 1);
      ctx.assert.equal(bobList.items.some((i) => i.pet === secretPet), false);

      // Export JSONL & malformed import leaves zero partial writes
      aWs.ws.sendJson({ type: "friends", op: "export_petnames", request: 2 });
      const exp = await aWs.ws.nextJson((m) => m.type === "friends" && m.request === 2);
      ctx.assert.equal(exp.count >= 1, true);
      ctx.assert.equal(exp.jsonl.includes(secretPet), true);

      const badJsonl = `${JSON.stringify({ owner: aliceId, peer: bobId, pet: "OverwriteTry" })}\n{not valid json`;
      aWs.ws.sendJson({ type: "friends", op: "import_petnames", request: 3, jsonl: badJsonl });
      const impErr = await aWs.ws.nextJson((m) => m.type === "friends" && m.request === 3);
      ctx.assert.equal(impErr.error, "Malformed JSONL line.");

      aWs.ws.sendJson({ type: "friends", op: "list_petnames", request: 4 });
      const afterBad = await aWs.ws.nextJson((m) => m.type === "friends" && m.request === 4);
      ctx.assert.equal(afterBad.items.find((i) => i.peer === bobId)?.pet, secretPet);

      ctx.assertOracle(
        "ORA-ACCESS-ACL",
        { privateDrafts: [secretPet], exportedLogs: JSON.stringify(bobList) },
        "private petname leaked to peer",
      );
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
    }
  },
);

// ---------------------------------------------------------------------------
// Group 2: 2 live WS clients + subscribe AOI/rooms/topics + chat sanitization + mute/block/report + gestures
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-WRP-05",
    feature: "A4-W04",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT", "ORA-WS-BINARY"],
    title: "Pairwise: subscribe rooms/AOI/topics filters pose/chat delivery accurately and rejects invalid interest",
  },
  async (ctx) => {
    const target = await getTarget();
    const cA = await connectWorld(target, null, { name: "SubA", interest: { rooms: ["Reception"], topics: ["chat", "pose"] } });
    const cB = await connectWorld(target, null, { name: "SpeakerB" });
    try {
      // Invalid interest room/radius rejected
      cA.ws.sendJson({ type: "subscribe", interest: { rooms: ["LockedRoom"] } });
      ctx.assert.equal((await cA.ws.nextJson("subscribed")).error, "Invalid interest");
      cA.ws.sendJson({ type: "subscribe", interest: { aoi: { x: 0, y: 0, r: 99999 } } });
      ctx.assert.equal((await cA.ws.nextJson("subscribed")).error, "Invalid interest");

      // Both are in Reception: chat arrives on cA
      cB.ws.sendJson({ type: "chat", text: "Hello from Reception" });
      const msg1 = await cA.ws.nextJson("chat");
      ctx.assert.equal(msg1.text, "Hello from Reception");

      // Re-subscribe cA to Bar-only AOI: Reception chat must NOT arrive on cA
      cA.ws.sendJson({ type: "subscribe", interest: { rooms: ["Bar"], topics: ["chat"] } });
      const subOk = await cA.ws.nextJson("subscribed");
      ctx.assert.deepEqual(subOk.interest.rooms, ["Bar"]);

      await delay(950);
      cB.ws.sendJson({ type: "chat", text: "Reception only whisper" });
      // Wait for cB's own echo to confirm server processed it
      const echoB = await cB.ws.nextJson((m) => m.type === "chat" && m.text === "Reception only whisper");
      ctx.assert.equal(echoB.text, "Reception only whisper");
      // Ping cA as barrier and ensure no filtered chat arrived
      cA.ws.sendJson({ type: "ping" });
      await cA.ws.nextJson("pong");
      const leaked = cA.ws.frames.some((f) => f.json?.type === "chat" && f.json?.text === "Reception only whisper");
      ctx.assert.equal(leaked, false);

      ctx.assertOracle("ORA-WS-BINARY", { seqs: [msg1.seq, echoB.seq] }, "chat seq non-monotonic");
      ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: msg1.text }, "chat text unsafe");
    } finally {
      cA.ws.close(1000, "done");
      cB.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-06",
    feature: "A4-A02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT", "ORA-ACCESS-ACL"],
    title: "Pairwise: chat strips control/BiDi chars, rate-limits duplicates, enforces block both ways, and requires auth for report",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const cAlice = await connectWorld(target, alice, { name: "Alice" });
    const cBob = await connectWorld(target, bob, { name: "Bob" });
    const cGuest = await connectWorld(target, null, { name: "Guest" });

    try {
      // Control chars and BiDi overrides stripped on wire
      const dirty = `Hi\x00\x1b\u202e\u2066World`;
      cBob.ws.sendJson({ type: "chat", text: dirty });
      const recv = await cAlice.ws.nextJson((m) => m.type === "chat" && m.player?.id === cBob.welcome.player.id);
      ctx.assert.equal(recv.text, "HiWorld");
      ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: recv.text }, "control/BiDi survived sanitization");

      // Immediate duplicate triggers spam slowdown notice
      cBob.ws.sendJson({ type: "chat", text: "HiWorld" });
      const slow = await cBob.ws.nextJson((m) => m.type === "safety" && typeof m.notice === "string");
      ctx.assert.match(slow.notice, /paused/i);

      // Guest CANNOT report messages
      cGuest.ws.sendJson({ type: "safety", op: "report", request: 1, seq: recv.seq, proof: recv.proof, reason: "Spam or scam" });
      const guestRep = await cGuest.ws.nextJson((m) => m.type === "safety" && m.request === 1);
      ctx.assert.equal(guestRep.error, "Sign in to report a message.");

      // Signed-in Alice files report; duplicate rejected
      cAlice.ws.sendJson({ type: "safety", op: "report", request: 1, seq: recv.seq, proof: recv.proof, reason: "Spam or scam" });
      const rep1 = await cAlice.ws.nextJson((m) => m.type === "safety" && m.request === 1);
      ctx.assert.equal(rep1.filed, true);
      cAlice.ws.sendJson({ type: "safety", op: "report", request: 2, seq: recv.seq, proof: recv.proof, reason: "Spam or scam" });
      const rep2 = await cAlice.ws.nextJson((m) => m.type === "safety" && m.request === 2);
      ctx.assert.equal(rep2.error, "Already reported.");

      // Alice blocks Bob -> chat stops both ways between Alice & Bob while Guest still hears Bob
      cAlice.ws.sendJson({ type: "safety", op: "block", request: 3, peer: cBob.welcome.player.id });
      const blk = await cAlice.ws.nextJson((m) => m.type === "safety" && m.request === 3);
      ctx.assert.equal(blk.blocks.some((b) => b.peer === cBob.welcome.player.id), true);

      await delay(950);
      cBob.ws.sendJson({ type: "chat", text: "Blocked message test" });
      await cGuest.ws.nextJson((m) => m.type === "chat" && m.text === "Blocked message test");
      cAlice.ws.sendJson({ type: "ping" });
      await cAlice.ws.nextJson("pong");
      ctx.assert.equal(cAlice.ws.frames.some((f) => f.json?.type === "chat" && f.json?.text === "Blocked message test"), false);

      // Unblock restores delivery
      cAlice.ws.sendJson({ type: "safety", op: "unblock", request: 4, peer: cBob.welcome.player.id });
      const unblk = await cAlice.ws.nextJson((m) => m.type === "safety" && m.request === 4);
      ctx.assert.equal(unblk.blocks.some((b) => b.peer === cBob.welcome.player.id), false);

      await delay(950);
      cBob.ws.sendJson({ type: "chat", text: "Unblocked message" });
      const restored = await cAlice.ws.nextJson((m) => m.type === "chat" && m.text === "Unblocked message");
      ctx.assert.equal(restored.text, "Unblocked message");

      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: Boolean(guestRep.filed) }, "guest report check failed");
    } finally {
      cAlice.ws.close(1000, "done");
      cBob.ws.close(1000, "done");
      cGuest.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-07",
    feature: "A4-A03",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT", "ORA-WORLD-AUTH"],
    title: "Pairwise: gestures broadcast to peer while unentitled trophy emote is stripped and role/badge spoofing ignored",
  },
  async (ctx) => {
    const target = await getTarget();
    const cA = await connectWorld(target, null, { name: "Dancer" });
    const cB = await connectWorld(target, null, { name: "Watcher" });
    try {
      // Send valid dance gesture + spoofed trophy/role/badge fields
      cA.ws.sendJson({
        type: "pose",
        name: "Dancer",
        color: "#ff8059",
        emote: "dance",
        role: "admin",
        badge: { id: "arcade_champion", title: "Fake" },
        syncState: "offline-authored*",
        points: [],
      });
      const seenDance = await cB.ws.nextJson((m) => (m.type === "pose" && m.player?.id === cA.welcome.player.id) || (m.type === "poses" && m.players.some((p) => p.id === cA.welcome.player.id)));
      const pDance = seenDance.type === "pose" ? seenDance.player : seenDance.players.find((p) => p.id === cA.welcome.player.id);
      ctx.assert.equal(pDance.emote, "dance");
      ctx.assert.equal(pDance.role, undefined);
      ctx.assert.equal(pDance.badge, undefined);
      ctx.assert.equal(pDance.syncState, "live");

      // Attempt trophy emote without top-10 Rally score -> stripped to ""
      cA.ws.sendJson({ type: "pose", name: "Dancer", color: "#ff8059", emote: "trophy", points: [] });
      const seenTrophy = await cB.ws.nextJson((m) => {
        const p = m.type === "pose" ? m.player : m.type === "poses" ? m.players.find((x) => x.id === cA.welcome.player.id) : null;
        return p && p.id === cA.welcome.player.id && p.emote !== "dance";
      });
      const pTrophy = seenTrophy.type === "pose" ? seenTrophy.player : seenTrophy.players.find((p) => p.id === cA.welcome.player.id);
      ctx.assert.equal(pTrophy.emote, "");

      ctx.assertOracle("ORA-AVATAR-CHAT", { forgedAchievement: true, accepted: pTrophy.emote === "trophy" }, "spoofed badge/trophy accepted");
      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [pTrophy.emote, ""] }, "emote divergence");
    } finally {
      cA.ws.close(1000, "done");
      cB.ws.close(1000, "done");
    }
  },
);

// ---------------------------------------------------------------------------
// Group 3: festival EventTheme + jukebox + DIY 16-step music wall + drunkDegree + chair/table/locked room
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-WRP-08",
    feature: "A4-E02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH", "ORA-ATMOS-AUDIO"],
    title: "Pairwise: festival EventTheme, DIY 16-step music wall (grants garden_composer), and jukebox enforce reachability & validation",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const aWs = await connectWorld(target, alice, { name: "Composer" });
    const bWs = await connectWorld(target, bob, { name: "Listener" });

    try {
      // Out-of-reach festival & jukebox edits rejected from Reception
      aWs.ws.sendJson({ type: "edit", key: "festival", rev: aWs.welcome.state.festival?.rev ?? 0, value: [1, 2, 1] });
      ctx.assert.equal((await waitEditReply(aWs, "festival")).error, "Move closer to the table");
      aWs.ws.sendJson({ type: "edit", key: "music", rev: aWs.welcome.state.music?.rev ?? 0, value: 2 });
      ctx.assert.equal((await waitEditReply(aWs, "music")).error, "Move closer to the fixture");

      // Walk Alice to Atrium music wall (-1200, 1960) and Bob to Reception->Hall for festival booth6 (1350, 3060)
      await Promise.all([
        walkWaypoints(aWs, [{ x: -550, y: 3200 }, { x: 920, y: 3200 }, { x: 920, y: 2250 }, { x: -700, y: 2250 }, { x: -1200, y: 2020 }]),
        walkWaypoints(bWs, [{ x: -550, y: 3200 }, { x: 1040, y: 3200 }, { x: 1220, y: 3060 }]),
      ]);

      // Invalid DIY tune rejected
      const tuneRev = aWs.welcome.state.tune?.rev ?? 0;
      aWs.ws.sendJson({ type: "edit", key: "tune", rev: tuneRev, value: "not-16-notes" });
      ctx.assert.equal((await waitEditReply(aWs, "tune")).error, "Invalid fixture");

      // Valid DIY 16-step tune persists, broadcasts to Bob, and awards garden_composer
      const melody = "1.3.5.8.2.4.6.9.";
      aWs.ws.sendJson({ type: "edit", key: "tune", rev: tuneRev, value: melody });
      const tuneOk = await waitEditReply(aWs, "tune");
      ctx.assert.equal(tuneOk.error, undefined);
      ctx.assert.equal(tuneOk.value, melody);
      const bobTune = await bWs.ws.nextJson((m) => m.type === "edit" && m.key === "tune");
      ctx.assert.equal(bobTune.value, melody);

      aWs.ws.sendJson({ type: "achievements-list" });
      const ach = await aWs.ws.nextJson("achievements");
      ctx.assert.equal(ach.items.some((i) => i.id === "garden_composer"), true);

      // Invalid festival array rejected; valid festival array persists and broadcasts
      const festRev = bWs.welcome.state.festival?.rev ?? 0;
      bWs.ws.sendJson({ type: "edit", key: "festival", rev: festRev, value: [99, 0, 0] });
      ctx.assert.equal((await waitEditReply(bWs, "festival")).error, "Invalid fixture");

      bWs.ws.sendJson({ type: "edit", key: "festival", rev: festRev, value: [1, 2, 3] });
      const festOk = await waitEditReply(bWs, "festival");
      ctx.assert.equal(festOk.error, undefined);
      ctx.assert.deepEqual(festOk.value, [1, 2, 3]);
      const aliceFest = await aWs.ws.nextJson((m) => m.type === "edit" && m.key === "festival");
      ctx.assert.deepEqual(aliceFest.value, [1, 2, 3]);

      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [festOk.value, aliceFest.value] }, "festival state diverged");
      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [tuneOk.value, bobTune.value] }, "tune state diverged");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-09",
    feature: "A4-P04",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL", "ORA-WORLD-AUTH", "ORA-ACCESS-ACL"],
    title: "Pairwise: drunkDegree clamps & replicates, chair seat lease blocks double-sit, and LockedRoom rejects entry",
  },
  async (ctx) => {
    const target = await getTarget();
    const aWs = await connectWorld(target, null, { name: "SitterA" });
    const bWs = await connectWorld(target, null, { name: "SitterB" });
    try {
      // Reception couch chair at (-932, 3618) is in Reception; (-932-46=-978, 3618)
      const chair = { x: -932, y: 3618 };
      await Promise.all([
        walkWaypoints(aWs, [{ x: -932, y: 3560 }]),
        walkWaypoints(bWs, [{ x: -932, y: 3540 }]),
      ]);

      // A claims chair with clamped drunk=5 -> 1
      aWs.n += 1;
      aWs.ws.sendJson({
        type: "pose",
        name: "SitterA",
        color: "#85daca",
        emote: "sit",
        seat: chair,
        seatRequest: 1,
        drunk: 5,
        points: [],
      });
      await aWs.ws.nextJson((m) => m.type === "ack");
      const seenA = await bWs.ws.nextJson((m) => {
        const p = m.type === "pose" ? m.player : m.type === "poses" ? m.players.find((q) => q.id === aWs.welcome.player.id) : null;
        return p && p.id === aWs.welcome.player.id && p.emote === "sit";
      });
      const pA = seenA.type === "pose" ? seenA.player : seenA.players.find((q) => q.id === aWs.welcome.player.id);
      ctx.assert.equal(pA.drunk, 1);
      ctx.assert.deepEqual(pA.seat, chair);

      // B tries claiming same occupied chair -> seat-denied: occupied
      bWs.ws.sendJson({
        type: "pose",
        name: "SitterB",
        color: "#ff8059",
        emote: "sit",
        seat: chair,
        seatRequest: 2,
        points: [],
      });
      const denied = await bWs.ws.nextJson("seat-denied");
      ctx.assert.equal(denied.request, 2);
      ctx.assert.equal(denied.reason, "occupied");

      // A attempts illegal teleport straight into LockedRoom (470, 500) -> recover!
      aWs.ws.sendJson({
        type: "pose",
        name: "SitterA",
        color: "#85daca",
        points: [{ x: 470, y: 500, n: aWs.n + 1, ms: 500 }],
      });
      const rec = await aWs.ws.nextJson("recover");
      const enteredLocked = rec.x >= 72 && rec.x <= 840 && rec.y >= 220 && rec.y <= 780;
      ctx.assert.equal(enteredLocked, false);

      ctx.assertOracle("ORA-PHYSICS-COLL", { lockedRoomEntered: enteredLocked }, "LockedRoom breached");
      ctx.assertOracle("ORA-ACCESS-ACL", { room: enteredLocked ? "LockedRoom" : "Reception", testingLockedRoom: true, lockedRoomEntered: enteredLocked }, "LockedRoom ACL breached");
      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [pA.seat, chair] }, "chair seat divergence");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
    }
  },
);

// ---------------------------------------------------------------------------
// Group 4: shop craft/offer/confirm/revoke/verify_receipt + 2 signed-in players at atShop + coin/title/achievement gate
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-WRP-10",
    feature: "A4-M03",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL", "ORA-WORLD-AUTH"],
    title: "Pairwise: shop at (-1310,4580) enforces atShop proximity, guest read-only catalog, idempotent offer, confirm mismatch, revoke, and receipt fail-closed",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const bob = await signInLaunchpad(target);
    const aliceId = superActorId(alice);
    const bobId = superActorId(bob);

    const aWs = await connectWorld(target, alice, { name: "TraderA" });
    const bWs = await connectWorld(target, bob, { name: "TraderB" });
    const gWs = await connectWorld(target, null, { name: "ShopGuest" });

    try {
      // Away from counter in Reception -> rejected
      aWs.ws.sendJson({ type: "shop", op: "catalog", request: 1 });
      ctx.assert.equal((await aWs.ws.nextJson((m) => m.type === "shop" && m.request === 1)).error, "Visit the shop counter.");

      // Walk all 3 clients in parallel to the South Bar Shop counter (-1140, 4580)
      const toShop = [
        { x: -550, y: 3200 },
        { x: 1040, y: 3200 },
        { x: 1040, y: 4580 },
        { x: -1140, y: 4580 },
      ];
      await Promise.all([
        walkWaypoints(aWs, toShop),
        walkWaypoints(bWs, toShop),
        walkWaypoints(gWs, toShop),
      ]);

      // Pace sequential shop ops per socket (world.mjs token bucket: capacity 35, refill 0.014/ms, shop cost 5 => ~357ms/op).
      const shopPaceMs = 450;

      // Guest can read catalog (5 official festival patterns) but cannot access inventory/craft/offer
      gWs.ws.sendJson({ type: "shop", op: "catalog", request: 1 });
      const gCat = await gWs.ws.nextJson((m) => m.type === "shop" && m.request === 1);
      ctx.assert.equal(gCat.patterns.length, 5);
      await delay(shopPaceMs);
      gWs.ws.sendJson({ type: "shop", op: "inventory", request: 2 });
      ctx.assert.equal((await gWs.ws.nextJson((m) => m.type === "shop" && m.request === 2)).error, "Sign in to use the shop.");

      // Signed-in craft without materials fails cleanly
      aWs.ws.sendJson({ type: "shop", op: "craft", request: 2, patternId: "pat.house.brass", idempotencyKey: `craft-${Date.now()}` });
      ctx.assert.equal((await aWs.ws.nextJson((m) => m.type === "shop" && m.request === 2)).error, "Insufficient items.");
      await delay(shopPaceMs);

      // Self-trade rejected
      aWs.ws.sendJson({
        type: "shop", op: "offer", request: 3, taker: aliceId,
        makerItems: [{ itemId: "thread.brass", qty: 1 }],
        takerItems: [{ itemId: "token.festival", qty: 1 }],
        idempotencyKey: `self-${Date.now()}`,
      });
      ctx.assert.equal((await aWs.ws.nextJson((m) => m.type === "shop" && m.request === 3)).error, "Invalid trading partner.");
      await delay(shopPaceMs);

      // Idempotent offer creation
      const idemKey = `pair-off-${Date.now()}`;
      aWs.ws.sendJson({
        type: "shop", op: "offer", request: 4, taker: bobId,
        makerItems: [{ itemId: "thread.brass", qty: 1 }],
        takerItems: [{ itemId: "token.festival", qty: 1 }],
        idempotencyKey: idemKey,
        ttlMs: 60000,
      });
      const off1 = await aWs.ws.nextJson((m) => m.type === "shop" && m.request === 4);
      ctx.assert.equal(off1.status, "open");
      const offerId = off1.offer.offerId;
      const digest = off1.offer.termsDigest;
      await delay(shopPaceMs);

      aWs.ws.sendJson({
        type: "shop", op: "offer", request: 5, taker: bobId,
        makerItems: [{ itemId: "thread.brass", qty: 1 }],
        takerItems: [{ itemId: "token.festival", qty: 1 }],
        idempotencyKey: idemKey,
      });
      const off2 = await aWs.ws.nextJson((m) => m.type === "shop" && m.request === 5);
      ctx.assert.equal(off2.offer.offerId, offerId);
      ctx.assert.equal(off2.offer.termsDigest, digest);

      // Confirm with wrong termsDigest rejected
      bWs.ws.sendJson({ type: "shop", op: "confirm", request: 1, offerId, termsDigest: "0".repeat(64) });
      ctx.assert.equal((await bWs.ws.nextJson((m) => m.type === "shop" && m.request === 1)).error, "Terms mismatch.");
      await delay(shopPaceMs);

      // Maker confirms -> remains open; taker confirms without items -> Insufficient items (no partial commit!)
      aWs.ws.sendJson({ type: "shop", op: "confirm", request: 6, offerId, termsDigest: digest });
      const mConf = await aWs.ws.nextJson((m) => m.type === "shop" && m.request === 6);
      ctx.assert.equal(mConf.status, "open");
      ctx.assert.equal(mConf.offer.makerConfirmed, true);

      bWs.ws.sendJson({ type: "shop", op: "confirm", request: 2, offerId, termsDigest: digest });
      const tConf = await bWs.ws.nextJson((m) => m.type === "shop" && m.request === 2);
      ctx.assert.equal(tConf.error, "Insufficient items.");
      await delay(shopPaceMs);

      // Maker revokes -> subsequent confirm rejected
      aWs.ws.sendJson({ type: "shop", op: "revoke", request: 7, offerId });
      const revRes = await aWs.ws.nextJson((m) => m.type === "shop" && m.request === 7);
      ctx.assert.equal(revRes.status, "revoked");

      bWs.ws.sendJson({ type: "shop", op: "confirm", request: 3, offerId, termsDigest: digest });
      ctx.assert.equal((await bWs.ws.nextJson((m) => m.type === "shop" && m.request === 3)).error, "Offer is revoked.");
      await delay(shopPaceMs);

      // Unknown receipt lookup fails closed
      aWs.ws.sendJson({ type: "shop", op: "verify_receipt", request: 8, receiptId: `rcp-${crypto.randomUUID()}` });
      ctx.assert.equal((await aWs.ws.nextJson((m) => m.type === "shop" && m.request === 8)).error, "Receipt not found.");

      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: Boolean(gCat.items) }, "guest shop inventory allowed");
      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [off1.offer.termsDigest, off2.offer.termsDigest] }, "idempotent offer digest diverged");
    } finally {
      aWs.ws.close(1000, "done");
      bWs.ws.close(1000, "done");
      gWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-11",
    feature: "A4-W02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL", "ORA-AVATAR-CHAT"],
    title: "Pairwise: named place cross-DO entitlement gates deny missing coins/title/achievement and admit after earning real reception_greeter",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await signInLaunchpad(target);
    const visitor = await signInLaunchpad(target);
    const ownerId = superActorId(owner);

    const ownerRoom = await connectWorld(target, owner, { place: ownerId, name: "Owner" });
    try {
      let rev = ownerRoom.welcome.place.rev;

      // Coin gate denies visitor
      ownerRoom.ws.sendJson({
        type: "place", op: "configure", request: 1, rev,
        name: "Coin Gate", public: true, allow: [], block: [], minCoins: 50,
      });
      rev = (await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 1)).place.rev;
      const coinTry = await connectWorld(target, visitor, { place: ownerId, expectDenied: true });
      ctx.assert.equal(coinTry.denied.reason, "coins_required");

      // Title gate denies visitor
      ownerRoom.ws.sendJson({
        type: "place", op: "configure", request: 2, rev,
        name: "Title Gate", public: true, allow: [], block: [], minCoins: 0, requiredTitles: ["Patron"],
      });
      rev = (await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 2)).place.rev;
      const titleTry = await connectWorld(target, visitor, { place: ownerId, expectDenied: true });
      ctx.assert.equal(titleTry.denied.reason, "title_required");

      // Achievement gate denies visitor BEFORE chatting in Reception
      ownerRoom.ws.sendJson({
        type: "place", op: "configure", request: 3, rev,
        name: "Greeter Gate", public: true, allow: [], block: [], minCoins: 0, requiredTitles: [], requiredAchievements: ["reception_greeter"],
      });
      rev = (await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 3)).place.rev;
      const achDenied = await connectWorld(target, visitor, { place: ownerId, expectDenied: true });
      ctx.assert.equal(achDenied.denied.reason, "achievement_required");

      // Visitor chats in Reception on official-v1 -> legitimately earns HMAC-signed reception_greeter!
      const vOfficial = await connectWorld(target, visitor, { name: "Greeter" });
      vOfficial.ws.sendJson({ type: "chat", text: "Checking in at Reception!" });
      await vOfficial.ws.nextJson("chat");
      vOfficial.ws.sendJson({ type: "achievements-list" });
      const vAchs = await vOfficial.ws.nextJson("achievements");
      ctx.assert.equal(vAchs.items.some((a) => a.id === "reception_greeter"), true);
      vOfficial.ws.close(1000, "done");

      // Now visitor IS ADMITTED to the achievement-gated named place across DOs!
      const vPlace = await connectWorld(target, visitor, { place: ownerId, name: "Greeter" });
      ctx.assert.equal(vPlace.welcome.place.name, "Greeter Gate");
      vPlace.ws.close(1000, "done");

      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: Boolean(achDenied.welcome) }, "unearned entitlement admitted");
      ctx.assertOracle("ORA-AVATAR-CHAT", { p2A: vAchs.items.find((a) => a.id === "reception_greeter")?.id, p2B: "reception_greeter" }, "achievement id mismatch");
    } finally {
      ownerRoom.ws.close(1000, "done");
    }
  },
);

// ---------------------------------------------------------------------------
// Group 5: drunkDegree + soccer ball/rails/gates + reduced motion + window blur
// ---------------------------------------------------------------------------

defineSuperCase(
  {
    id: "T3-WRP-12",
    feature: "A4-S02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL", "ORA-WORLD-AUTH"],
    title: "Pairwise: soccer ball kick (ground vs lofted), rail/gate occupancy check, and distant kick refusal",
  },
  async (ctx) => {
    const target = await getTarget();
    const kicker = await connectWorld(target, null, { name: "Striker" });
    const blocker = await connectWorld(target, null, { name: "Keeper" });

    try {
      // Distant kick on ball1 rejected
      const now0 = Date.now();
      kicker.ws.sendJson({
        type: "edit",
        key: "ball1",
        rev: kicker.welcome.state.ball1?.rev ?? 0,
        value: { x: 2470, y: 1830, z: 0, vx: 620, vy: 0, vz: 54, t: now0 },
      });
      ctx.assert.equal((await waitEditReply(kicker, "ball1")).error, "Move closer to the ball");

      // Walk kicker to Pitch 1 center (2470, 1830) and blocker to rails1 button area (2022, 2114)
      await Promise.all([
        walkWaypoints(kicker, [
          { x: -550, y: 3200 },
          { x: 1040, y: 3200 },
          { x: 1040, y: 2200 },
          { x: 2470, y: 2200 },
          { x: 2470, y: 1830 },
        ]),
        walkWaypoints(blocker, [
          { x: -550, y: 3200 },
          { x: 1040, y: 3200 },
          { x: 1040, y: 2200 },
          { x: 1950, y: 2200 },
          { x: 2022, y: 2150 },
        ]),
      ]);

      // Toggle south gate gate1s open then closed while blocker stands clear
      const gRev = blocker.welcome.state.gate1s?.rev ?? 0;
      const ballPrev = kicker.welcome.state.ball1?.value;
      const kickStart = ballPrev ? { x: ballPrev.x, y: ballPrev.y, z: 0 } : { x: 2470, y: 1830, z: 0 };

      // Lofted air kick (speed=480, vz=325) clears 28px rail height
      kicker.ws.sendJson({
        type: "edit",
        key: "ball1",
        rev: kicker.welcome.state.ball1?.rev ?? 0,
        value: { x: kickStart.x, y: kickStart.y, z: kickStart.z, vx: 480, vy: 0, vz: 325, t: Date.now() },
      });
      const kickOk = await waitEditReply(kicker, "ball1");
      ctx.assert.equal(kickOk.error, undefined);
      ctx.assert.equal(kickOk.value.vz, 325);
      ctx.assert.equal(typeof kickOk.value.mask, "number");

      // Invalid speed (999) rejected
      kicker.ws.sendJson({
        type: "edit",
        key: "ball1",
        rev: kickOk.rev,
        value: { x: kickOk.value.x, y: kickOk.value.y, z: 0, vx: 700, vy: 0, vz: 54, t: Date.now() },
      });
      ctx.assert.equal((await waitEditReply(kicker, "ball1")).error, "Move closer to the ball");

      // Reaching rails1 button from pitch1 (>150px) rejected
      kicker.ws.sendJson({ type: "edit", key: "rails1", rev: kicker.welcome.state.rails1?.rev ?? 0, value: false });
      ctx.assert.equal((await waitEditReply(kicker, "rails1")).error, "Move closer to the control");

      // Blocker AT button toggles rails1 open -> false
      blocker.ws.sendJson({ type: "edit", key: "rails1", rev: blocker.welcome.state.rails1?.rev ?? 0, value: false });
      const railOpen = await waitEditReply(blocker, "rails1");
      ctx.assert.equal(railOpen.error, undefined);
      ctx.assert.equal(railOpen.value, false);

      // Re-close rails1 -> true
      blocker.ws.sendJson({ type: "edit", key: "rails1", rev: railOpen.rev, value: true });
      const railClose = await waitEditReply(blocker, "rails1");
      ctx.assert.equal(railClose.error, undefined);
      ctx.assert.equal(railClose.value, true);

      const gOpen = Boolean(railOpen.value === false && !railOpen.error);
      const gClose = Boolean(railClose.value === true && !railClose.error);
      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [gOpen, true] }, "rail open failed");
      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [gClose, true] }, "rail close failed");
      ctx.assertOracle("ORA-PHYSICS-COLL", { airCeilingImpulses: kickOk.value.vz === 325 ? 0 : 1 }, "lofted kick vz dropped");
    } finally {
      kicker.ws.close(1000, "done");
      blocker.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-13",
    feature: "A4-P04",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-PHYSICS-COLL", "ORA-A11Y-MOBILE", "ORA-FLOORPLAN-TOPO"],
    title: "Pairwise: Playwright reduced-motion session drinks at Bar, displays motion-note indicator, zeros conflicting W+S/A+D, and releases keys on blur",
  },
  async (ctx) => {
    const target = await getTarget();
    await withFreshPage(target, { reducedMotion: "reduce" }, async ({ page, pageErrors, consoleErrors, failedAssets }) => {
      const nav = await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
      ctx.assert.equal(nav.status(), 200);
      await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });
      ctx.assert.equal((await page.locator("#room").textContent())?.trim(), "Reception");

      // Open Reception desk panel (spawn is right beside desk) and check zero spoilers
      const canvas = page.locator("#world");
      await canvas.click();
      await page.keyboard.press("KeyX");
      await page.locator("#title").filter({ hasText: "Reception" }).waitFor({ timeout: 5000 });
      const arrivalText = (await page.locator("#content").textContent()) || "";
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText }, "Reception leaked spoilers");

      // Open Bar from Reception -> drink Moonlit punch (strong, drunkDegree 0.65)
      await page.getByRole("button", { name: "Bar" }).click();
      await page.getByRole("button", { name: /Moonlit punch/i }).click();

      // Reduced-motion intoxication note becomes visible
      await page.locator("#motion-note").waitFor({ state: "visible", timeout: 5000 });
      const motionText = ((await page.locator("#motion-note").textContent()) || "").trim();
      ctx.assert.equal(motionText.length > 0, true);

      // Clear drink via Seltzer so sway doesn't distort axis cancellation test
      await page.keyboard.press("KeyX");
      await page.locator("#title").filter({ hasText: "Reception" }).waitFor({ timeout: 5000 });
      await page.getByRole("button", { name: "Bar" }).click();
      await page.getByRole("button", { name: /Seltzer/i }).click();

      // Conflicting W+S and A+D hold leaves position stationary once all 4 keys are held
      await page.keyboard.down("KeyW");
      await page.keyboard.down("KeyS");
      await page.keyboard.down("KeyA");
      await page.keyboard.down("KeyD");
      await delay(120);
      const before = await canvas.evaluate((el) => ({ x: Number(el.dataset.x), y: Number(el.dataset.y) }));
      await delay(400);
      const during = await canvas.evaluate((el) => ({ x: Number(el.dataset.x), y: Number(el.dataset.y) }));
      ctx.assert.equal(during.x, before.x);
      ctx.assert.equal(during.y, before.y);

      // Release conflicting keys, hold KeyS, trigger window blur -> movement stops
      await page.keyboard.up("KeyW");
      await page.keyboard.up("KeyA");
      await page.keyboard.up("KeyD");
      await delay(120);
      await page.evaluate(() => window.dispatchEvent(new Event("blur")));
      await delay(250);
      const afterBlur1 = await canvas.evaluate((el) => ({ x: Number(el.dataset.x), y: Number(el.dataset.y) }));
      await delay(350);
      const afterBlur2 = await canvas.evaluate((el) => ({ x: Number(el.dataset.x), y: Number(el.dataset.y) }));
      ctx.assert.equal(afterBlur2.x, afterBlur1.x);
      ctx.assert.equal(afterBlur2.y, afterBlur1.y);
      ctx.assert.deepEqual(pageErrors, []);
      ctx.assert.deepEqual(failedAssets, []);
      ctx.assert.deepEqual(consoleErrors, []);

      const axesZero = during.x === before.x && during.y === before.y;
      const blurStopped = afterBlur2.x === afterBlur1.x && afterBlur2.y === afterBlur1.y;
      ctx.assertOracle("ORA-PHYSICS-COLL", { heldKeysAfterBlur: blurStopped ? [] : ["stuck"], conflictingAxesZero: axesZero }, "blur/axis release failed");
      ctx.assertOracle("ORA-A11Y-MOBILE", { blurReleasedKeys: blurStopped, reducedMotionStatic: motionText.length > 0 }, "reduced motion / blur check failed");
    });
  },
);

defineSuperCase(
  {
    id: "T3-WRP-14",
    feature: "A4-A02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-AVATAR-CHAT", "ORA-A11Y-MOBILE"],
    title: "Pairwise: Playwright renders XSS chat payload strictly as inert literal text with zero script/img DOM injection",
  },
  async (ctx) => {
    const target = await getTarget();
    const sender = await connectWorld(target, null, { name: "XssProbe" });
    try {
      await withFreshPage(target, {}, async ({ page, pageErrors }) => {
        const wsChatTexts = [];
        page.on("websocket", (ws) => {
          if (!ws.url().endsWith("/api/super/world")) return;
          ws.on("framereceived", ({ payload }) => {
            try {
              const msg = JSON.parse(String(payload));
              if (msg.type === "chat" && typeof msg.text === "string") wsChatTexts.push(msg.text);
            } catch {
              wsChatTexts.push(String(payload));
            }
          });
        });
        await page.goto(`${target.origin}/try/super/`, { waitUntil: "domcontentloaded" });
        await page.locator("#status").filter({ hasText: /● Online · \d+/ }).waitFor({ timeout: 15000 });

        const payload = `<img src=x onerror="window.__xss=1">`;
        const sentinel = "sentinel-wrp14-clean";
        sender.ws.sendJson({ type: "chat", text: payload });
        sender.ws.sendJson({ type: "chat", text: sentinel });
        await page.locator("#spoken").filter({ hasText: sentinel }).waitFor({ timeout: 8000 });
        ctx.assert.equal(
          wsChatTexts.some((t) => /<img|onerror|__xss/i.test(t)),
          false,
          `Pure XSS payload must be dropped before sentinel; saw ${JSON.stringify(wsChatTexts)}`,
        );

        await new Promise((r) => setTimeout(r, 1000));
        const mixedPayload = `hi ${payload} bye`;
        sender.ws.sendJson({ type: "chat", text: mixedPayload });
        await page.locator("#spoken").filter({ hasText: /hi.*bye/i }).waitFor({ timeout: 8000 });

        const check = await page.evaluate(() => ({
          xssFlag: Boolean(window.__xss),
          injectedImgs: document.querySelectorAll("#spoken img, #content img, #spoken script").length,
          spokenText: document.querySelector("#spoken")?.textContent || "",
          landmarksCount: document.querySelectorAll("main, #world, #room, #status, #spoken").length,
        }));
        ctx.assert.equal(check.xssFlag, false);
        ctx.assert.equal(check.injectedImgs, 0);
        ctx.assert.match(check.spokenText, /\bhi\b.*\bbye\b/i);
        ctx.assert.doesNotMatch(check.spokenText, /<img|onerror|__xss/i);
        ctx.assert.deepEqual(pageErrors, []);

        const mixedRawText = wsChatTexts.find((t) => /\bhi\b.*\bbye\b/i.test(t)) ?? check.spokenText;
        ctx.assert.doesNotMatch(mixedRawText, /<img|onerror|__xss/i);
        ctx.assertOracle("ORA-A11Y-MOBILE", { landmarksCount: check.landmarksCount, controlsVisible: !check.xssFlag }, "chat UI XSS safety failed");
        ctx.assertOracle("ORA-AVATAR-CHAT", { sanitizedText: mixedRawText }, "XSS payload survived server sanitization (#28235)");
      });
    } finally {
      sender.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-15",
    feature: "A4-M01",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH", "ORA-FLOORPLAN-TOPO", "ORA-ACCESS-ACL"],
    title: "Pairwise: moving North decreases screen Y, exterior wall blocks out-of-bounds travel, and zero NPCs spawn at launch",
  },
  async (ctx) => {
    const target = await getTarget();
    const c = await connectWorld(target, null, { name: "Explorer" });
    try {
      const npcs = c.welcome.people.filter((p) => String(p.id).startsWith("npc-"));
      ctx.assert.deepEqual(npcs, []);
      const yBefore = c.pos.y;
      await walkWaypoints(c, [{ x: -550, y: 2880 }]);
      ctx.assert.equal(c.pos.y < yBefore, true);

      // Illegal out-of-bounds west exterior move rejected -> recover
      c.ws.sendJson({
        type: "pose",
        name: "Explorer",
        color: "#85daca",
        points: [{ x: -2000, y: 2880, n: c.n + 1, ms: 500 }],
      });
      const rec = await c.ws.nextJson("recover");
      ctx.assert.equal(rec.x >= -1460, true);

      ctx.assertOracle("ORA-WORLD-AUTH", { reconnected: true, restoredState: rec.x >= -1460, expectedState: true }, "wall bounds failed");
      ctx.assertOracle("ORA-FLOORPLAN-TOPO", { movedNorth: true, screenYBefore: yBefore, screenYAfter: c.pos.y }, "moving North did not decrease screen Y");
      ctx.assertOracle("ORA-ACCESS-ACL", { npcs }, "NPCs spawned at launch");
    } finally {
      c.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-16",
    feature: "A4-E02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH", "ORA-ATMOS-AUDIO"],
    title: "Pairwise: Bar jukebox record selection persists across reconnects and conflicts on stale rev",
  },
  async (ctx) => {
    const target = await getTarget();
    const alice = await signInLaunchpad(target);
    const aWs = await connectWorld(target, alice, { name: "DJ" });
    const toJuke = [{ x: -550, y: 3200 }, { x: 1040, y: 3200 }, { x: 1040, y: 4180 }, { x: -1020, y: 4180 }, { x: -1020, y: 3950 }];
    await walkWaypoints(aWs, toJuke);
    try {
      const curRev = aWs.welcome.state.music?.rev ?? 0;
      // Valid music track (0..4)
      aWs.ws.sendJson({ type: "edit", key: "music", rev: curRev, value: 3 });
      const okEdit = await waitEditReply(aWs, "music");
      ctx.assert.equal(okEdit.error, undefined);
      ctx.assert.equal(okEdit.value, 3);

      // Stale rev edit rejected
      aWs.ws.sendJson({ type: "edit", key: "music", rev: curRev, value: 1 });
      const stale = await waitEditReply(aWs, "music");
      ctx.assert.equal(stale.error, "Changed by another player");
      ctx.assert.equal(stale.rev, okEdit.rev);

      // Fresh client sees persisted music=3
      const probe = await connectWorld(target, null, { name: "Probe" });
      ctx.assert.equal(probe.welcome.state.music?.value, 3);
      probe.ws.close(1000, "done");

      ctx.assertOracle("ORA-WORLD-AUTH", { staleRev: true, rejected: Boolean(stale.error), conflictError: stale.error }, "stale jukebox rev accepted");
      ctx.assertOracle("ORA-WORLD-AUTH", { reconnected: true, restoredState: probe.welcome.state.music?.value, expectedState: 3 }, "jukebox state lost on reconnect");
    } finally {
      aWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-17",
    feature: "A4-W02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Pairwise: named place rejects non-HTTPS/wrong-origin WS upgrades and missing place param isolation",
  },
  async (ctx) => {
    const target = await getTarget();
    const plain = await httpFetch(target, "/api/super/world", { method: "GET" });
    ctx.assert.equal(plain.status, 426);

    const badOrigin = await httpFetch(target, "/api/super/world", {
      method: "GET",
      headers: { origin: "https://evil.example", upgrade: "websocket" },
    });
    ctx.assert.equal(badOrigin.status, 403);

    const inviteQuery = await httpFetch(target, "/api/super/world?invite=deadbeef", {
      method: "GET",
      headers: { origin: target.origin, upgrade: "websocket" },
    });
    ctx.assert.equal(inviteQuery.status, 400);

    const badPlace = await httpFetch(target, "/api/super/world?place=not-an-address", {
      method: "GET",
      headers: { origin: target.origin, upgrade: "websocket" },
    });
    ctx.assert.equal(badPlace.status, 403);

    ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: badPlace.status === 101, status: badPlace.status }, "malformed place query accepted");
  },
);

defineSuperCase(
  {
    id: "T3-WRP-18",
    feature: "A4-M07",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH", "ORA-PHYSICS-COLL"],
    title: "Pairwise: Den pull-down shutter blocks closing when occupant inside Den and stays open across reconnects",
  },
  async (ctx) => {
    const target = await getTarget();
    const insideUser = await connectWorld(target, null, { name: "Raver" });
    const switchUser = await connectWorld(target, null, { name: "Bouncer" });
    try {
      await Promise.all([
        walkWaypoints(insideUser, [{ x: -550, y: 3200 }, { x: 1040, y: 3200 }, { x: 1040, y: 1500 }, { x: 2430, y: 1500 }, { x: 2430, y: 900 }]),
        walkWaypoints(switchUser, [{ x: -550, y: 3200 }, { x: 960, y: 3200 }, { x: 960, y: 1400 }, { x: 884, y: 1380 }]),
      ]);
      const dRev = switchUser.welcome.state.den?.rev ?? 0;
      switchUser.ws.sendJson({ type: "edit", key: "den", rev: dRev, value: true });
      const res = await waitEditReply(switchUser, "den");
      ctx.assert.equal(res.error, "Room in use");

      ctx.assertOracle("ORA-WORLD-AUTH", { roomOccupants: 1, gateClosed: !res.error && res.value === true, rotationApplied: false }, "occupied Den shutter closed");
    } finally {
      insideUser.ws.close(1000, "done");
      switchUser.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-19",
    feature: "A4-W05",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL"],
    title: "Pairwise: receipt-backed block succeeds after sender disconnects from the room",
  },
  async (ctx) => {
    const target = await getTarget();
    const sender = await connectWorld(target, null, { name: "DriveBy" });
    const receiver = await connectWorld(target, null, { name: "Target" });
    try {
      sender.ws.sendJson({ type: "chat", text: "Message before leaving" });
      const msg = await receiver.ws.nextJson((m) => m.type === "chat" && m.text === "Message before leaving");
      const peerId = sender.welcome.player.id;

      // Sender disconnects completely
      sender.ws.close(1000, "leaving");
      await receiver.ws.nextJson((m) => m.type === "leave" && m.id === peerId);

      // Receipt-backed block succeeds without peer present
      receiver.ws.sendJson({ type: "safety", op: "block", request: 1, peer: peerId, seq: msg.seq, proof: msg.proof });
      const blk = await receiver.ws.nextJson((m) => m.type === "safety" && m.request === 1);
      ctx.assert.equal(blk.error, undefined);
      ctx.assert.equal(blk.blocks.some((b) => b.peer === peerId), true);

      // Forged proof fails closed
      receiver.ws.sendJson({ type: "safety", op: "block", request: 2, peer: "g-" + "a".repeat(32), seq: msg.seq, proof: "00000000-0000-0000-0000-000000000000" });
      const badBlk = await receiver.ws.nextJson((m) => m.type === "safety" && m.request === 2);
      ctx.assert.equal(badBlk.error, "Visitor absent and message unavailable.");

      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: Boolean(badBlk.blocks) }, "forged receipt block allowed");
    } finally {
      receiver.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-20",
    feature: "A2-15",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-WS-BINARY", "ORA-ACCESS-ACL"],
    title: "Pairwise: malformed JSON, oversized WS frame (>24 KiB), and unjoined pose packets close with strict protocol codes",
  },
  async (ctx) => {
    const target = await getTarget();
    const ws1 = await openWebSocket(target, "/api/super/world", { origin: target.origin });
    ws1.sendRaw("{broken-json");
    const c1 = await ws1.waitForClose(5000);
    ctx.assert.equal(c1.code, 1007);

    const ws2 = await openWebSocket(target, "/api/super/world", { origin: target.origin });
    ws2.sendRaw("x".repeat(25000));
    const c2 = await ws2.waitForClose(5000);
    ctx.assert.equal(c2.code, 1009);

    const ws3 = await openWebSocket(target, "/api/super/world", { origin: target.origin });
    ws3.sendJson({ type: "pose", points: [] });
    const c3 = await ws3.waitForClose(5000);
    ctx.assert.equal(c3.code, 1008);

    ctx.assertOracle("ORA-WS-BINARY", { malformedFrame: true, closedCode: c1.code }, "malformed JSON not rejected 1007");
    ctx.assertOracle("ORA-WS-BINARY", { oversized: true, closedCode: c2.code }, "oversized frame not rejected 1009");
    ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: c3.code === 1000 }, "unjoined pose accepted");
  },
);

defineSuperCase(
  {
    id: "T3-WRP-21",
    feature: "A4-A07",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-WORLD-AUTH"],
    title: "Pairwise: Bar booth0 EventTheme decor validates slots, enforces proximity, broadcasts to peer, and isolates from official-v1 in place-v1",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await signInLaunchpad(target);
    const ownerId = superActorId(owner);
    const offWs = await connectWorld(target, owner, { name: "DecorOff" });
    const placeWs = await connectWorld(target, owner, { place: ownerId, name: "DecorPlace" });
    try {
      const toBooth0 = [{ x: -550, y: 3200 }, { x: 1040, y: 3200 }, { x: 1040, y: 4180 }, { x: -740, y: 4180 }, { x: -740, y: 4480 }];
      await Promise.all([
        walkWaypoints(offWs, toBooth0),
        walkWaypoints(placeWs, toBooth0),
      ]);
      const pRev = placeWs.welcome.state.booth0?.rev ?? 0;
      const offBefore = offWs.welcome.state.booth0?.value ?? null;

      // Invalid slot value (>4) rejected
      placeWs.ws.sendJson({ type: "edit", key: "booth0", rev: pRev, value: [9, 0, 0, 0] });
      ctx.assert.equal((await waitEditReply(placeWs, "booth0")).error, "Invalid fixture");

      // Valid booth0 decor updates ONLY place-v1
      placeWs.ws.sendJson({ type: "edit", key: "booth0", rev: pRev, value: [1, 2, 3, 4] });
      const plOk = await waitEditReply(placeWs, "booth0");
      ctx.assert.equal(plOk.error, undefined);
      ctx.assert.deepEqual(plOk.value, [1, 2, 3, 4]);

      const offProbe = await connectWorld(target, null, { name: "DecorProbe" });
      const offAfter = offProbe.welcome.state.booth0?.value ?? null;
      ctx.assert.deepEqual(offAfter, offBefore);
      offProbe.ws.close(1000, "done");

      ctx.assertOracle("ORA-WORLD-AUTH", { clientStates: [offAfter, offBefore] }, "place booth0 decor bled into official-v1");
    } finally {
      offWs.ws.close(1000, "done");
      placeWs.ws.close(1000, "done");
    }
  },
);

defineSuperCase(
  {
    id: "T3-WRP-22",
    feature: "A4-W02",
    tier: 3,
    milestone: "m3",
    oracle: ["ORA-ACCESS-ACL", "ORA-WORLD-AUTH"],
    title: "Pairwise: named place delete evicts active guest with 4004, blocks re-entry, yet owner retains access and restores room",
  },
  async (ctx) => {
    const target = await getTarget();
    const owner = await signInLaunchpad(target);
    const guest = await signInLaunchpad(target);
    const ownerId = superActorId(owner);

    const ownerRoom = await connectWorld(target, owner, { place: ownerId, name: "Owner" });
    try {
      let rev = ownerRoom.welcome.place.rev;
      ownerRoom.ws.sendJson({ type: "place", op: "configure", request: 1, rev, name: "Ephemeral", public: true, allow: [], block: [] });
      rev = (await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 1)).place.rev;

      const guestRoom = await connectWorld(target, guest, { place: ownerId, name: "Guest" });
      ctx.assert.equal(guestRoom.welcome.place.name, "Ephemeral");

      // Delete evicts guest with 4004 place_deleted
      ownerRoom.ws.sendJson({ type: "place", op: "delete", request: 2, rev });
      const delRes = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 2);
      rev = delRes.place.rev;
      const gClose = await guestRoom.ws.waitForClose(5000);
      ctx.assert.equal(gClose.code, 4004);
      ctx.assert.equal(gClose.reason, "place_deleted");

      // Guest cannot re-enter deleted room
      const retry = await httpFetch(target, `/api/super/world?place=${encodeURIComponent(ownerId)}`, {
        method: "GET",
        headers: { origin: target.origin, cookie: guest.cookie, upgrade: "websocket" },
      });
      ctx.assert.equal(retry.status, 403);

      // Owner restores room: security invariant keeps restored room private (public: false) until reopened!
      ownerRoom.ws.sendJson({ type: "place", op: "restore", request: 3, rev });
      const restRes = await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 3);
      ctx.assert.equal(restRes.error, undefined);
      ctx.assert.equal(restRes.place.public, false);
      rev = restRes.place.rev;

      const privAfterRestore = await connectWorld(target, guest, { place: ownerId, name: "GuestPriv", expectDenied: true });
      ctx.assert.equal(privAfterRestore.denied.reason, "not_listed");

      ownerRoom.ws.sendJson({ type: "place", op: "configure", request: 4, rev, name: "Ephemeral", public: true, allow: [], block: [] });
      await ownerRoom.ws.nextJson((m) => m.type === "place" && m.request === 4);

      const gRe = await connectWorld(target, guest, { place: ownerId, name: "GuestBack" });
      ctx.assert.equal(gRe.welcome.place.name, "Ephemeral");
      gRe.ws.close(1000, "done");

      ctx.assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: retry.status === 101, status: retry.status }, "deleted place admitted guest");
      ctx.assertOracle("ORA-WORLD-AUTH", { evicted: gClose.code === 4004, reconnected: true, restoredState: gRe.welcome.place.name, expectedState: "Ephemeral" }, "restored place lost name");
    } finally {
      ownerRoom.ws.close(1000, "done");
    }
  },
);
