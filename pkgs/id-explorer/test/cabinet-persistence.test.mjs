// Oracle-named tests for persistent warehouse cabinet placements, append-only
// location history, sync registration, shuffle/reroll, 24-slot arcade layout,
// and admin auth on /try/store/api (Round 3 M2: F5, F6, F8, F9).
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";
import { Catalog } from "../src/catalog.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { storeActor, storeResponse, storeCatalog } from "../src/store.mjs";
import { warehouse } from "../super/tube.mjs";
import { catalogDb } from "./catalog-db.mjs";

const ORIGIN = "https://id.test";
const OWNER = "owner@example.org";
const MEMBER = "artist@example.org";
const GUEST = { id: "u-" + "0".repeat(64), admin: false, guest: true };
const ASSETS = { fetch: () => new Response(null, { status: 404 }) };

function makeCall(db, actor) {
  return (cmdOrQuery, { method, origin = ORIGIN, headers = {} } = {}) => {
    if (typeof cmdOrQuery === "string") {
      return storeResponse(new Request(ORIGIN + "/try/store/api" + cmdOrQuery, { headers }), db, actor, ASSETS);
    }
    if (!cmdOrQuery) {
      return storeResponse(new Request(ORIGIN + "/try/store/api", { headers }), db, actor, ASSETS);
    }
    return storeResponse(
      new Request(ORIGIN + "/try/store/api", {
        method: method ?? "POST",
        headers: { origin, "content-type": "application/json", ...headers },
        body: JSON.stringify(cmdOrQuery),
      }),
      db,
      actor,
      ASSETS,
    );
  };
}

function sha256Hex(buf) {
  return createHash("sha256").update(buf).digest("hex");
}

function baseListing(namespace, name, extra = {}) {
  return {
    kind: "app",
    namespace,
    name,
    description: `Description for ${name}`,
    platforms: ["Web"],
    version: "1.0.0",
    topology: "local",
    primaryGenre: "arcade",
    ...extra,
  };
}

test("oracle: F5+F6 atomic cabinet creation on publish for out-of-repo apps and cartridges with telemetry and anti-spoofing", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const member = await storeActor("issuer/sub", MEMBER, OWNER, MEMBER);
  const callMember = makeCall(db, member);

  // Publish an out-of-repo web app with a spoofed cabinetPlacement field in manifest.
  const spoofedPlacement = { slot: { x: 99, y: 99, slotIndex: 0 }, worldPos: { x: 0, y: 0 } };
  const appRes = await callMember({
    op: "publish",
    listing: baseListing(member.id, "Sky Hopper", { cabinetPlacement: spoofedPlacement }),
    filename: "sky-hopper.html",
    base64: Buffer.from("<h1>Sky Hopper</h1>").toString("base64"),
  });
  assert.equal(appRes.status, 200);
  const appBody = await appRes.json();
  assert.ok(appBody.id);
  assert.ok(appBody.placement, "publish returns newly created cabinet placement");
  assert.notEqual(appBody.placement.slot.x, 99, "spoofed cabinetPlacement must be ignored");
  assert.equal(appBody.placement.origin, "web");
  assert.equal(appBody.placement.kind, "roc");
  assert.ok(appBody.placement.telemetry && typeof appBody.placement.telemetry.mode === "string");
  assert.ok(appBody.placement.telemetry.epicenters && typeof appBody.placement.telemetry.epicenters === "object");

  // Publish an out-of-repo NES cartridge.
  const romBytes = Buffer.from("NES\x1a" + "\x01\x01\x00\x00" + "A".repeat(64));
  const cartSha = sha256Hex(romBytes);
  const cartRes = await callMember({
    op: "publish",
    listing: baseListing(member.id, "Pixel Quest ROM", {
      kind: "cartridge",
      systemId: "nes",
      cartridgeSha256: cartSha,
      spdx: "MIT",
      licenseState: "declared",
      upstreamUrl: `https://github.com/developing-today/code/tree/${"a".repeat(40)}/roms`,
      upstreamRevision: "a".repeat(40),
    }),
    filename: "pixel-quest.nes",
    base64: romBytes.toString("base64"),
  });
  assert.equal(cartRes.status, 200);
  const cartBody = await cartRes.json();
  assert.ok(cartBody.id);
  assert.equal(cartBody.placement.kind, "cartridge");
  assert.equal(cartBody.placement.vmFamily, "nes");
  assert.equal(cartBody.placement.origin, "web");
  assert.ok(typeof cartBody.placement.familyAccent === "string" && cartBody.placement.familyAccent.startsWith("#"));

  // Standard catalog list attaches cabinetPlacement.
  const listRes = await callMember();
  assert.equal(listRes.status, 200);
  const listBody = await listRes.json();
  const appListing = listBody.listings.find((x) => x.id === appBody.id);
  const cartListing = listBody.listings.find((x) => x.id === cartBody.id);
  assert.deepEqual(appListing.cabinetPlacement.slot, appBody.placement.slot);
  assert.deepEqual(cartListing.cabinetPlacement.slot, cartBody.placement.slot);

  // warehouse-sim seed is present in catalog.
  const simListing = listBody.listings.find((x) => x.id === "warehouse-sim");
  assert.ok(simListing, "warehouse-sim seed should be present in catalog");
  assert.equal(simListing.launch, "/try/warehouse-sim/");

  // GET ?placements=1&overlay=1 returns all built-in seeds plus both published placements and cluster overlay.
  const seedCount = storeCatalog(db).seeds.size;
  const plRes = await callMember("?placements=1&overlay=1");
  assert.equal(plRes.status, 200);
  const plBody = await plRes.json();
  assert.equal(plBody.placements.length, seedCount + 2);
  assert.ok(plBody.placements.some((p) => p.id === appBody.id));
  assert.ok(plBody.placements.some((p) => p.id === cartBody.id));
  assert.ok(plBody.overlay && Array.isArray(plBody.overlay.clusters));
  assert.ok(plBody.overlay.epicenters && typeof plBody.overlay.epicenters === "object");

  // GET ?cabinet_history=<id> returns seq=1 auto entry ordered seq ASC.
  const histRes = await callMember(`?cabinet_history=${encodeURIComponent(appBody.id)}`);
  assert.equal(histRes.status, 200);
  const histBody = await histRes.json();
  assert.equal(histBody.id, appBody.id);
  assert.equal(histBody.history.length, 1);
  assert.equal(histBody.history[0].seq, 1);
  assert.equal(histBody.history[0].reason, "auto");
  assert.equal(histBody.history[0].prevSlot, null);
  assert.deepEqual(histBody.history[0].nextSlot, appBody.placement.slot);
  assert.ok(histBody.history[0].telemetry);
});

test("oracle: F6 first-location preservation across version updates, hides, restores, and sibling additions", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const admin = await storeActor("issuer/admin", OWNER, OWNER);
  const member = await storeActor("issuer/member", MEMBER, OWNER, MEMBER);
  const callAdmin = makeCall(db, admin);
  const callMember = makeCall(db, member);

  const pub1 = await (
    await callMember({
      op: "publish",
      listing: baseListing(member.id, "Alpha App", { version: "1.0.0" }),
      filename: "alpha-v1.html",
      base64: Buffer.from("v1").toString("base64"),
    })
  ).json();

  const pub2 = await (
    await callMember({
      op: "publish",
      listing: baseListing(member.id, "Beta App", { version: "1.0.0" }),
      filename: "beta-v1.html",
      base64: Buffer.from("beta").toString("base64"),
    })
  ).json();

  const alphaInitialSlot = structuredClone(pub1.placement.slot);
  const alphaInitialWorld = structuredClone(pub1.placement.worldPos);
  const betaInitialSlot = structuredClone(pub2.placement.slot);

  // Update Alpha App to v2.0.0: placement MUST stay identical and no extra auto entry added.
  const pub1v2 = await (
    await callMember({
      op: "publish",
      listing: baseListing(member.id, "Alpha App", { version: "2.0.0" }),
      filename: "alpha-v2.html",
      base64: Buffer.from("v2-updated").toString("base64"),
    })
  ).json();
  assert.equal(pub1v2.id, pub1.id);
  assert.deepEqual(pub1v2.placement.slot, alphaInitialSlot);
  assert.deepEqual(pub1v2.placement.worldPos, alphaInitialWorld);

  // Admin hides Alpha App: cabinet_placements and cabinet_location_history MUST NOT be deleted,
  // and Beta App's location MUST NOT shift.
  const hideRes = await callAdmin({ op: "hide", id: pub1.id, hidden: true });
  assert.equal(hideRes.status, 200);

  const seedCount = storeCatalog(db).seeds.size;
  const plAfterHide = await (await callAdmin("?placements=1")).json();
  assert.equal(plAfterHide.placements.length, seedCount + 2, "hide never deletes cabinet_placements");
  assert.deepEqual(
    plAfterHide.placements.find((p) => p.id === pub1.id).slot,
    alphaInitialSlot,
  );
  assert.deepEqual(
    plAfterHide.placements.find((p) => p.id === pub2.id).slot,
    betaInitialSlot,
    "hiding sibling never shifts remaining cabinets",
  );

  // Restore Alpha App and add Gamma App: Alpha and Beta still keep their first locations.
  assert.equal((await callAdmin({ op: "hide", id: pub1.id, hidden: false })).status, 200);
  await callMember({
    op: "publish",
    listing: baseListing(member.id, "Gamma App", { version: "1.0.0" }),
    filename: "gamma.html",
    base64: Buffer.from("gamma").toString("base64"),
  });

  const histAlpha = await (await callAdmin(`?cabinet_history=${encodeURIComponent(pub1.id)}`)).json();
  assert.equal(histAlpha.history.length, 1, "version update and hide/restore did not mutate or delete history");
  assert.deepEqual(histAlpha.history[0].nextSlot, alphaInitialSlot);
});

test("oracle: F8 admin pickup/drop preserves original slot and cabinet_sync preserves worldPos bit-for-bit", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const admin = await storeActor("issuer/admin", OWNER, OWNER);
  const member = await storeActor("issuer/member", MEMBER, OWNER, MEMBER);
  const callAdmin = makeCall(db, admin);
  const callMember = makeCall(db, member);

  const pubA = await (
    await callMember({
      op: "publish",
      listing: baseListing(member.id, "Drop Target A"),
      filename: "a.html",
      base64: Buffer.from("A").toString("base64"),
    })
  ).json();

  const pubB = await (
    await callMember({
      op: "publish",
      listing: baseListing(member.id, "Drop Target B"),
      filename: "b.html",
      base64: Buffer.from("B").toString("base64"),
    })
  ).json();

  const origSlot = structuredClone(pubA.placement.slot);

  // Admin picks up cabinet A and drops it far away in station (3, 2) without changing slot.
  const dropWorldPos = { x: 3 * 2176 + 123.5, y: -2 * 1792 - 45.25 };
  const dropRes = await callAdmin({
    op: "cabinet_move",
    id: pubA.id,
    worldPos: dropWorldPos,
    reason: "admin-pickup-drop",
  });
  assert.equal(dropRes.status, 200);
  const dropBody = await dropRes.json();
  assert.equal(dropBody.ok, true);
  assert.deepEqual(dropBody.placement.slot, origSlot, "pickup/drop keeps original assigned slot");
  assert.deepEqual(dropBody.placement.worldPos, dropWorldPos);
  assert.ok(
    dropBody.placement.slotOffset.dx !== 0 || dropBody.placement.slotOffset.dy !== 0,
    "non-slot drop produces non-zero slotOffset",
  );
  assert.equal(dropBody.historyEntry.reason, "admin-pickup-drop");
  assert.equal(dropBody.historyEntry.seq, 2);
  assert.deepEqual(dropBody.historyEntry.prevSlot, origSlot);
  assert.deepEqual(dropBody.historyEntry.nextSlot, origSlot);

  // Admin triggers Sync Registration: closest unselected slot is assigned while worldPos is bit-exact.
  const syncRes = await callAdmin({ op: "cabinet_sync", id: pubA.id });
  assert.equal(syncRes.status, 200);
  const syncBody = await syncRes.json();
  assert.equal(syncBody.ok, true);
  assert.equal(syncBody.placement.worldPos.x, dropWorldPos.x, "worldPos.x bit-exact after sync");
  assert.equal(syncBody.placement.worldPos.y, dropWorldPos.y, "worldPos.y bit-exact after sync");
  assert.equal(syncBody.placement.slot.x, 3, "synced to station x=3");
  assert.equal(syncBody.placement.slot.y, 2, "synced to station y=2");
  assert.equal(syncBody.historyEntry.reason, "sync-registration");
  assert.equal(syncBody.historyEntry.seq, 3);

  // Moving cabinet A onto cabinet B's occupied slot fails with HTTP 409.
  const conflictRes = await callAdmin({
    op: "cabinet_move",
    id: pubA.id,
    slot: pubB.placement.slot,
  });
  assert.equal(conflictRes.status, 409);

  // History for A has 3 strictly ordered entries: auto -> admin-pickup-drop -> sync-registration.
  const hist = await (await callAdmin(`?cabinet_history=${encodeURIComponent(pubA.id)}`)).json();
  assert.deepEqual(
    hist.history.map((h) => [h.seq, h.reason]),
    [
      [1, "auto"],
      [2, "admin-pickup-drop"],
      [3, "sync-registration"],
    ],
  );
});

test("oracle: F3+F6 multi-cycle cabinet_shuffle and repeated cabinet_reroll preserve append-only history without UNIQUE collisions", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const admin = await storeActor("issuer/admin", OWNER, OWNER);
  const member = await storeActor("issuer/member", MEMBER, OWNER, MEMBER);
  const callAdmin = makeCall(db, admin);
  const callMember = makeCall(db, member);

  const ids = [];
  for (let i = 1; i <= 5; i++) {
    const res = await (
      await callMember({
        op: "publish",
        listing: baseListing(member.id, `Shuffle App ${i}`),
        filename: `s${i}.html`,
        base64: Buffer.from(`app-${i}`).toString("base64"),
      })
    ).json();
    ids.push(res.id);
  }

  // Invalid cycles rejected with 400.
  assert.equal((await callAdmin({ op: "cabinet_shuffle", mode: "nudge", cycles: 0 })).status, 400);
  assert.equal((await callAdmin({ op: "cabinet_shuffle", mode: "nudge", cycles: 4 })).status, 400);
  assert.equal((await callAdmin({ op: "cabinet_shuffle", mode: "bogus", cycles: 1 })).status, 400);

  const seedCount = storeCatalog(db).seeds.size;
  const expectedTotal = seedCount + 5;

  // 2-cycle nudge shuffle succeeds and appends history.
  const shufNudge = await (
    await callAdmin({ op: "cabinet_shuffle", mode: "nudge", cycles: 2, seed: "test-nudge-1" })
  ).json();
  assert.equal(shufNudge.ok, true);
  assert.equal(shufNudge.count, expectedTotal);
  assert.ok(shufNudge.historyCount >= expectedTotal);

  // 2-cycle reroll shuffle succeeds without UNIQUE(slot_x, slot_y, slot_index) failure.
  const shufReroll = await (
    await callAdmin({ op: "cabinet_shuffle", mode: "reroll", cycles: 2, seed: "test-reroll-1" })
  ).json();
  assert.equal(shufReroll.ok, true);
  assert.equal(shufReroll.count, expectedTotal);
  assert.equal(shufReroll.historyCount, expectedTotal * 2);

  // Repeated cabinet_reroll (includeSeeds: false) must NOT violate UNIQUE(id, seq)
  // and must preserve prevSlot / prevWorldPos / prevSlotOffset.
  const rr1 = await (
    await callAdmin({ op: "cabinet_reroll", includeSeeds: false, seed: "rr-1" })
  ).json();
  assert.equal(rr1.ok, true);
  assert.equal(rr1.count, 5);

  const rr2 = await (
    await callAdmin({ op: "cabinet_reroll", includeSeeds: false, seed: "rr-2" })
  ).json();
  assert.equal(rr2.ok, true);
  assert.equal(rr2.count, 5);

  const hist0 = await (await callAdmin(`?cabinet_history=${encodeURIComponent(ids[0])}`)).json();
  assert.ok(hist0.history.length >= 5, "all shuffle and reroll steps appended to history");
  for (let i = 1; i < hist0.history.length; i++) {
    assert.ok(hist0.history[i].seq > hist0.history[i - 1].seq, "seq strictly increasing");
  }
  const lastEntry = hist0.history[hist0.history.length - 1];
  assert.equal(lastEntry.reason, "reroll");
  assert.ok(lastEntry.prevSlot !== null, "repeated reroll preserves prevSlot");
  assert.ok(lastEntry.prevWorldPos !== null, "repeated reroll preserves prevWorldPos");
  assert.ok(lastEntry.prevSlotOffset !== null, "repeated reroll preserves prevSlotOffset");
});

test("oracle: F9 24-slot arcade_layout validation, persistence, and reset", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const admin = await storeActor("issuer/admin", OWNER, OWNER);
  const callAdmin = makeCall(db, admin);

  // Initial layout is 24 nulls.
  const initRes = await callAdmin("?arcade_layout=1");
  assert.equal(initRes.status, 200);
  const initBody = await initRes.json();
  assert.equal(initBody.slots.length, 24);
  assert.ok(initBody.slots.every((s) => s === null));

  // Save valid custom layout.
  const saveRes = await callAdmin({
    op: "arcade_layout",
    slots: ["flight", null, "warehouse-sim", "table-workshop"],
  });
  assert.equal(saveRes.status, 200);
  const saveBody = await saveRes.json();
  assert.equal(saveBody.ok, true);
  assert.equal(saveBody.slots.length, 24);
  assert.equal(saveBody.slots[0], "flight");
  assert.equal(saveBody.slots[1], null);
  assert.equal(saveBody.slots[2], "warehouse-sim");
  assert.equal(saveBody.slots[3], "table-workshop");

  // Reloading GET ?arcade_layout=1 returns persisted slots.
  const reloadBody = await (await callAdmin("?arcade_layout=1")).json();
  assert.deepEqual(reloadBody.slots, saveBody.slots);

  // Duplicate non-empty IDs rejected with 400.
  assert.equal(
    (await callAdmin({ op: "arcade_layout", slots: ["flight", "flight"] })).status,
    400,
  );
  // More than 24 slots rejected with 400.
  assert.equal(
    (await callAdmin({ op: "arcade_layout", slots: new Array(25).fill(null) })).status,
    400,
  );
  // Unknown listing ID rejected with 400.
  assert.equal(
    (await callAdmin({ op: "arcade_layout", slots: ["does-not-exist-xyz"] })).status,
    400,
  );

  // Reset with slots: null clears all 24 slots.
  const resetBody = await (await callAdmin({ op: "arcade_layout", slots: null })).json();
  assert.equal(resetBody.ok, true);
  assert.ok(resetBody.slots.every((s) => s === null));
});

test("oracle: F9 strict HTTP 403 for guests, non-admins, and API tokens vs HTTP 200 for root admins", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const admin = await storeActor("issuer/admin", OWNER, OWNER);
  const member = await storeActor("issuer/member", MEMBER, OWNER, MEMBER);
  const callAdmin = makeCall(db, admin);
  const callMember = makeCall(db, member);
  const callGuest = makeCall(db, GUEST);

  const pub = await (
    await callMember({
      op: "publish",
      listing: baseListing(member.id, "Auth Test App"),
      filename: "auth.html",
      base64: Buffer.from("auth").toString("base64"),
    })
  ).json();

  // Create a publisher API token with all scopes (read, publish, rollback).
  const tokRes = await callMember({
    op: "token_create",
    label: "ci-bot",
    scopes: ["read", "publish", "rollback"],
  });
  assert.equal(tokRes.status, 200);
  const { token } = await tokRes.json();
  const tokenActor = {
    id: member.id,
    admin: false,
    guest: false,
    apiToken: true,
    scopes: ["read", "publish", "rollback"],
  };
  const callToken = makeCall(db, tokenActor);

  const adminCommands = [
    { op: "cabinet_move", id: pub.id, worldPos: { x: 100, y: 100 } },
    { op: "cabinet_sync", id: pub.id },
    { op: "cabinet_shuffle", mode: "nudge", cycles: 1 },
    { op: "cabinet_reroll", includeSeeds: false },
    { op: "arcade_layout", slots: ["flight"] },
    { op: "feature", id: pub.id, featured: true },
  ];

  for (const cmd of adminCommands) {
    assert.equal((await callGuest(cmd)).status, 403, `guest must get 403 on ${cmd.op}`);
    assert.equal((await callMember(cmd)).status, 403, `non-admin must get 403 on ${cmd.op}`);
    assert.equal(
      (await callToken(cmd, { headers: { authorization: `Bearer ${token}` } })).status,
      403,
      `API token must get 403 on ${cmd.op}`,
    );
  }

  // Admin succeeds on every op.
  for (const cmd of adminCommands) {
    assert.equal((await callAdmin(cmd)).status, 200, `admin must get 200 on ${cmd.op}`);
  }

  // Public reads remain accessible to guests.
  assert.equal((await callGuest("?placements=1")).status, 200);
  assert.equal((await callGuest(`?cabinet_history=${encodeURIComponent(pub.id)}`)).status, 200);
  assert.equal((await callGuest("?arcade_layout=1")).status, 200);

  // PublisherAccounts.isSuperRootAdmin honors SUPER_ADMIN_EMAILS and rejects non-admin emails.
  const accDb = catalogDb();
  t.after(accDb.close);
  const accounts = new PublisherAccounts(accDb);
  const rootId = "u-" + "a".repeat(64);
  const normalId = "u-" + "b".repeat(64);
  accDb.sql.exec(
    "INSERT INTO google_emails(publisher, email, verified, updated_at) VALUES (?, ?, 1, ?)",
    rootId,
    "root@example.org",
    1,
  );
  accDb.sql.exec(
    "INSERT INTO google_emails(publisher, email, verified, updated_at) VALUES (?, ?, 1, ?)",
    normalId,
    "user@example.org",
    1,
  );
  assert.equal(accounts.isSuperRootAdmin(rootId, "root@example.org"), true);
  assert.equal(accounts.isSuperRootAdmin(normalId, "root@example.org"), false);
});

test("oracle: G7 cold-boot publish of 1 user app preserves ALL built-in repo cabinets in listPlacements() and tube.mjs without moving existing placements", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const member = await storeActor("issuer/member", MEMBER, OWNER, MEMBER);
  const callMember = makeCall(db, member);
  const cat = storeCatalog(db);
  const allSeedIds = [...cat.seeds.keys()];
  assert.ok(allSeedIds.length > 100, "catalog must contain built-in repo seeds");

  // Publish 1 user app on a completely fresh Catalog DO (no manual reroll ever run).
  const pubRes = await callMember({
    op: "publish",
    listing: baseListing(member.id, "Cold Boot User App"),
    filename: "cold-boot.html",
    base64: Buffer.from("<h1>Cold Boot</h1>").toString("base64"),
  });
  assert.equal(pubRes.status, 200);
  const pubBody = await pubRes.json();

  // Every built-in seed AND the newly published app must be present in listPlacements().
  const { placements } = cat.listPlacements();
  assert.equal(placements.length, allSeedIds.length + 1, "all built-in seeds + 1 user app must be placed");
  const placedMap = new Map(placements.map((p) => [p.id, p]));
  assert.ok(placedMap.has(pubBody.id), "newly published app must be placed");
  for (const seedId of allSeedIds) {
    assert.ok(placedMap.has(seedId), `built-in seed "${seedId}" must not vanish on cold boot`);
  }

  // Calling listPlacements() again is idempotent and never shifts already-placed cabinets.
  const second = cat.listPlacements().placements;
  assert.equal(second.length, placements.length);
  for (const p of second) {
    assert.deepEqual(p.slot, placedMap.get(p.id).slot);
    assert.deepEqual(p.worldPos, placedMap.get(p.id).worldPos);
  }

  // Defense-in-depth in super/tube.mjs: even if only 1 persistent placement is supplied
  // alongside a 5-entry catalog, all 5 catalog entries + the 1 persistent placement render with zero duplicates.
  const miniCatalog = [
    { id: "seed-a", title: "Seed A", kind: "roc", origin: "repo" },
    { id: "seed-b", title: "Seed B", kind: "roc", origin: "repo" },
    { id: "seed-c", title: "Seed C", kind: "cartridge", vmFamily: "nes", origin: "repo" },
    { id: "seed-d", title: "Seed D", kind: "roc", origin: "repo" },
    { id: "seed-e", title: "Seed E", kind: "roc", origin: "repo" },
  ];
  const singlePlacement = [
    {
      id: "user-only-app",
      title: "User Only App",
      kind: "roc",
      origin: "web",
      slot: { x: 0, y: 0, slotIndex: 0 },
      worldPos: { x: 0, y: 0 },
      slotOffset: { dx: 0, dy: 0 },
    },
  ];
  const wh = warehouse({
    catalog: miniCatalog,
    player: { x: 0, y: 0 },
    cabinetPlacements: singlePlacement,
    local: (_k, d) => d,
  });
  const items = wh.objects(0, 0);
  const renderedIds = items.filter((it) => it.kind === "cabinet").map((it) => it.game?.id);
  const uniqueIds = new Set(renderedIds);
  assert.equal(uniqueIds.size, renderedIds.length, "tube.mjs must render zero duplicate cabinets");
  assert.ok(uniqueIds.has("user-only-app"), "persistent user placement must render");
  for (const entry of miniCatalog) {
    assert.ok(uniqueIds.has(entry.id), `tube.mjs defense-in-depth must preserve unplaced catalog entry "${entry.id}"`);
  }
});

test("oracle: G6 Catalog applyExternalPlacements and applyExternalArcadeLayout persist SuperWorld writebacks cleanly", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const cat = storeCatalog(db);
  const { placements } = cat.listPlacements();
  const target = placements[0];
  assert.ok(target);

  const movedPos = { x: 4352 + 88.5, y: -3584 - 42.25 };
  const updated = {
    ...target,
    worldPos: movedPos,
    slotOffset: { dx: 88.5, dy: -42.25 },
  };
  const historyEntry = {
    id: target.id,
    seq: 99,
    timestamp: new Date().toISOString(),
    actor: "u-admin",
    reason: "admin-pickup-drop",
    prevSlot: target.slot,
    nextSlot: target.slot,
    prevWorldPos: target.worldPos,
    nextWorldPos: movedPos,
    prevSlotOffset: target.slotOffset,
    nextSlotOffset: { dx: 88.5, dy: -42.25 },
  };

  const wb = cat.applyExternalPlacements([updated], { history: [historyEntry] });
  assert.equal(wb.ok, true);
  assert.equal(wb.count, 1);
  assert.equal(wb.historyCount, 1);

  const reloaded = cat.getPlacement(target.id);
  assert.deepEqual(reloaded.worldPos, movedPos);
  const hist = cat.cabinetHistory(target.id).history;
  assert.equal(hist[hist.length - 1].reason, "admin-pickup-drop");
  assert.ok(hist.length >= 2 && hist[hist.length - 1].seq > hist[hist.length - 2].seq);

  const arcRes = cat.applyExternalArcadeLayout(["flight", null, "warehouse-sim"], "u-admin");
  assert.equal(arcRes.ok, true);
  assert.equal(cat.getArcadeLayout().slots[0], "flight");
  assert.equal(cat.getArcadeLayout().slots[2], "warehouse-sim");
});

test("oracle: F16 Catalog maxHistoryRowId/historyAfterRowId and Catalog->SuperWorld /internal/cabinets/sync history mirroring with idempotent dedup", async (t) => {
  const sqlite = await import("node:sqlite").catch(() => null);
  if (!sqlite) return t.skip("Requires built-in sqlite");
  const { SuperWorld } = await import("../super/world.mjs");

  const db = catalogDb();
  t.after(db.close);
  const worldDb = new sqlite.DatabaseSync(":memory:");
  t.after(() => worldDb.close());

  const admin = await storeActor("issuer/admin", OWNER, OWNER);
  const member = await storeActor("issuer/member", MEMBER, OWNER, MEMBER);
  const callAdmin = makeCall(db, admin);
  const callMember = makeCall(db, member);
  const cat = storeCatalog(db);

  // Snapshot before any mutation
  const initialRowId = cat.maxHistoryRowId();
  assert.equal(typeof initialRowId, "number");
  assert.deepEqual(cat.historyAfterRowId(initialRowId), []);

  // Publish an out-of-repo app -> creates new cabinet_location_history row
  const pubRes = await callMember({
    op: "publish",
    listing: baseListing(member.id, "History Parity App"),
    filename: "history-parity.html",
    base64: Buffer.from("<h1>History Parity</h1>").toString("base64"),
  });
  assert.equal(pubRes.status, 200);
  const pubBody = await pubRes.json();

  const afterPublishRowId = cat.maxHistoryRowId();
  assert.ok(afterPublishRowId > initialRowId, "maxHistoryRowId must advance after publish");
  const publishDelta = cat.historyAfterRowId(initialRowId);
  assert.ok(publishDelta.some((h) => h.id === pubBody.id && h.reason === "auto"));

  // Admin moves cabinet via website API -> creates admin-move history row
  const movePos = { x: 2 * 2176 + 150, y: -1 * 1792 - 90 };
  const moveRes = await callAdmin({
    op: "cabinet_move",
    id: pubBody.id,
    worldPos: movePos,
    reason: "admin-move",
  });
  assert.equal(moveRes.status, 200);

  const moveDelta = cat.historyAfterRowId(afterPublishRowId);
  assert.equal(moveDelta.length, 1);
  assert.equal(moveDelta[0].id, pubBody.id);
  assert.equal(moveDelta[0].reason, "admin-move");
  assert.deepEqual(moveDelta[0].nextWorldPos, movePos);

  // Forward sync to SuperWorld DO with placements + history (track zero writeback loop!)
  let writebackCalls = 0;
  const worldSql = { exec: (q, ...args) => worldDb.prepare(q).all(...args) };
  const world = new SuperWorld(
    { storage: { sql: worldSql, transactionSync: (fn) => fn() }, getWebSockets: () => [] },
    {
      STORE: {
        idFromName: (n) => n,
        get: () => ({
          async fetch() {
            writebackCalls += 1;
            return Response.json({ ok: true });
          },
        }),
      },
    },
  );

  const allNewHistory = cat.historyAfterRowId(initialRowId);
  const placements = cat.listPlacements().placements;

  const sync1 = await world.fetch(
    new Request("https://super.internal/internal/cabinets/sync", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ placements, history: allNewHistory, replace: false }),
    }),
  );
  assert.equal(sync1.status, 200);
  const sync1Body = await sync1.json();
  assert.equal(sync1Body.ok, true);
  assert.equal(sync1Body.historyInserted, allNewHistory.length);
  assert.equal(writebackCalls, 0, "Forward sync into SuperWorld MUST NOT trigger a writeback loop");

  const mirrored = world._listCabinetHistory(pubBody.id);
  assert.equal(mirrored.length, 2, "SuperWorld super_cabinet_history must mirror both auto and admin-move rows");
  assert.equal(mirrored[0].reason, "auto");
  assert.equal(mirrored[0].seq, 1);
  assert.equal(mirrored[1].reason, "admin-move");
  assert.equal(mirrored[1].seq, 2);
  assert.deepEqual(mirrored[1].nextWorldPos, movePos);

  // Re-syncing the exact same payload MUST be strictly idempotent (0 duplicate history rows!)
  const sync2 = await world.fetch(
    new Request("https://super.internal/internal/cabinets/sync", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ placements, history: allNewHistory, replace: false }),
    }),
  );
  assert.equal(sync2.status, 200);
  const sync2Body = await sync2.json();
  assert.equal(sync2Body.historyInserted, 0, "Retry of identical sync payload must insert 0 duplicate history rows");
  assert.equal(world._listCabinetHistory(pubBody.id).length, 2);
  assert.equal(writebackCalls, 0);
});


