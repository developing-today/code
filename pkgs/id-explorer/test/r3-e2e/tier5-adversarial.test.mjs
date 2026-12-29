// Round 3 E2E — Tier 5: White-Box Adversarial Hardening & Regression Suite.
// Covers all 14 Challenger A & B defects (A-01..A-10, B-1..B-4) plus all B-5
// adversarial hardening specs across Warehouse Placement, Catalog/SuperWorld DOs,
// Provenance Graph, Live Source Compile, and all 12 Zig->wasm32-freestanding VM cores.

import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { deflateRawSync } from "node:zlib";

import {
  ALL_11_REWRITTEN_SYSTEMS,
  POSITIVE_FIXTURES,
  REPO_ROOT,
  createMockCatalogDb,
  createMockSuperWorldDb,
  createMockWebSocket,
  loadContractModule,
  loadFixtureBytes,
  makeActor,
  makeStoreRequest,
  readExplorerBytes,
  sha256Hex,
} from "./harness.mjs";

import {
  MAX_GRID_COORD,
  MAX_WORLD_COORD,
  createPlacementState,
  moveCabinetManual,
  placeNextCabinet,
  rerollAllCabinets,
  shuffleWarehouse,
  syncCabinetRegistration,
  worldToStation,
} from "../../super/warehouse-placement.mjs";
import { createSimController } from "../../warehouse-sim/app.mjs";
import { Catalog } from "../../src/catalog.mjs";
import { storeResponse } from "../../src/store.mjs";
import { SuperWorld } from "../../super/world.mjs";
import {
  buildProvenanceGraph,
  createProvenanceBuilder,
  dtRepoNode,
  gitCommitNode,
  githubRepoNode,
  sourceBundleNode,
} from "../../src/provenance-graph.mjs";
import {
  normalizeLicenseInputs,
  normalizeRepoCommitInputs,
} from "../../src/source-compile.mjs";
import {
  admitCartridgeIsolatedBuild,
  compileCartridgeSource,
  prepareCartridgeBuildPlan,
  prepareCartridgeIsolatedBuild,
  validateCartridgeArtifact,
} from "../../platforms/cartridge-compiler.mjs";
import { defaultRegistry } from "../../platforms/system-registry.mjs";

const ALL_12_WASM_SYSTEMS = Object.freeze(["chip8", ...ALL_11_REWRITTEN_SYSTEMS]);

const CORE_WASM_REL = Object.freeze({
  uxn: "platforms/fixtures/uxn/core/uxn_core.wasm",
  vircon32: "platforms/fixtures/vircon32/core/vircon32_core.wasm",
  zmachine: "platforms/fixtures/zmachine/core/zmachine_core.wasm",
  glulx: "platforms/fixtures/glulx/core/glulx_core.wasm",
  chip8: "platforms/fixtures/chip8/core/chip8_core.wasm",
  zzt: "platforms/fixtures/zzt/core/zzt_core.wasm",
  "makecode-arcade": "platforms/fixtures/makecode-arcade/core/makecode_arcade_core.wasm",
  "lowres-nx": "platforms/fixtures/lowres-nx/core/lowres_nx_core.wasm",
  tic80: "platforms/fixtures/tic80/core/tic80_core.wasm",
  pico8: "platforms/fixtures/pico8/core/pico8_core.wasm",
  liko12: "platforms/fixtures/liko12/core/liko12_core.wasm",
  pyxel: "platforms/fixtures/pyxel/core/pyxel_core.wasm",
});

const CORE_EXPORT_PREFIX = Object.freeze({
  uxn: "uxn",
  vircon32: "v32",
  zmachine: "zmachine",
  glulx: "glulx",
  chip8: "chip8",
  zzt: "zzt",
  "makecode-arcade": "makecode",
  "lowres-nx": "lowres_nx",
  tic80: "tic80",
  pico8: "pico8",
  liko12: "liko12",
  pyxel: "pyxel",
});

const ADMIN_ID = "u-" + "a".repeat(64);
const USER_ID = "u-" + "b".repeat(64);

function makePackagePayload(name, namespace = ADMIN_ID) {
  const bytes = new TextEncoder().encode(`pkg:${name}:1.0.0`).buffer;
  return {
    listing: {
      namespace,
      name,
      title: `Title ${name}`,
      description: "Tier 5 adversarial test app",
      version: "1.0.0",
      shards: 1,
      kind: "app",
      primaryGenre: "arcade",
      genres: ["arcade"],
    },
    bytes,
    sha256: sha256Hex(new Uint8Array(bytes)),
    filename: `${name}.wasm`,
  };
}

async function createSuperWorldHarness() {
  const storage = createMockSuperWorldDb();
  const sockets = [];
  const ctx = {
    storage,
    getWebSockets: () => sockets,
    acceptWebSocket: (ws) => sockets.push(ws),
  };
  const world = new SuperWorld(ctx, {});
  const adminWs = createMockWebSocket(ADMIN_ID, { rootAdmin: true, attachment: { tokens: 35 } });
  sockets.push(adminWs);
  await world.webSocketMessage(
    adminWs,
    JSON.stringify({ type: "hi", key: "00000000-0000-4000-8000-000000000001", name: "Root Admin" }),
  );
  adminWs.packets.length = 0;

  let reqSeq = 1;
  const sendAdmin = async (op, extra = {}) => {
    const request = reqSeq++;
    const before = adminWs.packets.length;
    await world.webSocketMessage(adminWs, JSON.stringify({ type: "admin", request, op, ...extra }));
    const replies = adminWs.packets.slice(before);
    return replies.find((r) => r.type === "admin" && r.request === request) || replies[replies.length - 1];
  };
  return { world, storage, adminWs, sendAdmin };
}

function buildZipWithEntries(entries) {
  const te = new TextEncoder();
  const crcTable = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crcTable[i] = c >>> 0;
  }
  const crc32 = (buf) => {
    let c = 0xffffffff;
    for (let i = 0; i < buf.length; i++) c = crcTable[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const localParts = [];
  const cdParts = [];
  let offset = 0;
  for (const e of entries) {
    const nameBytes = te.encode(e.name);
    const raw = e.rawData instanceof Uint8Array ? e.rawData : te.encode(e.rawData);
    const method = e.method ?? 0;
    const compData = e.compData instanceof Uint8Array ? e.compData : method === 8 ? deflateRawSync(raw) : raw;
    const uncompLen = e.overrideUncompLen !== undefined ? e.overrideUncompLen : raw.length;
    const crc = crc32(raw);

    const lh = new Uint8Array(30 + nameBytes.length + compData.length);
    const ldv = new DataView(lh.buffer);
    ldv.setUint32(0, 0x04034b50, true);
    ldv.setUint16(4, 20, true);
    ldv.setUint16(8, method, true);
    ldv.setUint32(14, crc, true);
    ldv.setUint32(18, compData.length, true);
    ldv.setUint32(22, uncompLen, true);
    ldv.setUint16(26, nameBytes.length, true);
    lh.set(nameBytes, 30);
    lh.set(compData, 30 + nameBytes.length);
    localParts.push(lh);

    const cd = new Uint8Array(46 + nameBytes.length);
    const cdv = new DataView(cd.buffer);
    cdv.setUint32(0, 0x02014b50, true);
    cdv.setUint16(4, 20, true);
    cdv.setUint16(6, 20, true);
    cdv.setUint16(10, method, true);
    cdv.setUint32(16, crc, true);
    cdv.setUint32(20, compData.length, true);
    cdv.setUint32(24, uncompLen, true);
    cdv.setUint16(28, nameBytes.length, true);
    cdv.setUint32(42, offset, true);
    cd.set(nameBytes, 46);
    cdParts.push(cd);

    offset += lh.length;
  }
  const cdSize = cdParts.reduce((s, p) => s + p.length, 0);
  const eocd = new Uint8Array(22);
  const edv = new DataView(eocd.buffer);
  edv.setUint32(0, 0x06054b50, true);
  edv.setUint16(8, entries.length, true);
  edv.setUint16(10, entries.length, true);
  edv.setUint32(12, cdSize, true);
  edv.setUint32(16, offset, true);

  const total = offset + cdSize + 22;
  const out = new Uint8Array(total);
  let pos = 0;
  for (const p of localParts) { out.set(p, pos); pos += p.length; }
  for (const p of cdParts) { out.set(p, pos); pos += p.length; }
  out.set(eocd, pos);
  return out;
}

// ============================================================================
// A-01: Object.prototype Key Collisions in warehouse-placement.mjs & SuperWorld
// ============================================================================

test("T5-A01 oracle: Object.prototype keys (toString/constructor/__proto__/valueOf) never collide in warehouse-placement.mjs or SuperWorld", async () => {
  const empty = createPlacementState();
  const protoKeys = ["toString", "constructor", "__proto__", "valueOf", "hasOwnProperty"];

  for (const key of protoKeys) {
    assert.throws(
      () => moveCabinetManual(empty, key, { worldPos: { x: 100, y: -100 } }),
      /not found/i,
      `moveCabinetManual(empty, "${key}") must throw not found, never TypeError`,
    );
    assert.throws(
      () => syncCabinetRegistration(empty, key),
      /not found/i,
      `syncCabinetRegistration(empty, "${key}") must throw not found, never TypeError`,
    );
  }

  let state = empty;
  for (const key of protoKeys) {
    const placed = placeNextCabinet(state, { id: key, kind: "roc", origin: "web" });
    assert.equal(placed.placement.id, key, `placeNextCabinet must accept "${key}" on empty state`);
    state = placed.state;
  }
  const moved = moveCabinetManual(state, "toString", { worldPos: { x: 350, y: -250 } });
  assert.equal(moved.placement.worldPos.x, 350);
  const synced = syncCabinetRegistration(moved.state, "toString");
  assert.equal(synced.placement.worldPos.x, 350);
  const shuffled = shuffleWarehouse(synced.state, { mode: "nudge", cycles: 1 });
  assert.equal(shuffled.placements.length, protoKeys.length);

  // SuperWorld DO WebSocket admin handlers
  const sw = await createSuperWorldHarness();
  try {
    const dropMissing = await sw.sendAdmin("cabinet-drop", { cabinetId: "constructor", x: 100, y: -100 });
    assert.match(dropMissing.error, /not found/i, "cabinet-drop(constructor) on empty world must return Cabinet not found");

    const syncMissing = await sw.sendAdmin("cabinet-sync-registration", { cabinetId: "toString" });
    assert.match(syncMissing.error, /not found/i, "cabinet-sync-registration(toString) on empty world must return Cabinet not found");

    const placedSw = await sw.sendAdmin("cabinet-place", {
      cabinet: { id: "toString", kind: "roc", origin: "web" },
    });
    assert.equal(placedSw.ok, true);
    assert.equal(placedSw.existed, false, "cabinet-place(toString) on empty world must not falsely report existed: true");
    assert.equal(placedSw.placement?.id, "toString");

    const dropOk = await sw.sendAdmin("cabinet-drop", { cabinetId: "toString", x: 250, y: -150 });
    assert.equal(dropOk.ok, true);
    assert.equal(dropOk.placement?.worldPos?.x, 250);

    const syncOk = await sw.sendAdmin("cabinet-sync-registration", { cabinetId: "toString" });
    assert.equal(syncOk.ok, true);
    assert.equal(syncOk.placement?.worldPos?.x, 250);
  } finally {
    sw.storage.close();
  }
});

// ============================================================================
// A-02: Spoofed URLs & Host Injection in githubRepoNode / gitCommitNode
// ============================================================================

test("T5-A02 oracle: githubRepoNode, gitCommitNode, and POST /try/store/api compile_source reject spoofed URLs and host injection", async () => {
  const sha = "a".repeat(40);

  // Valid URLs continue to pass
  const validGh = githubRepoNode({
    org: "developing-today",
    repo: "code",
    url: "https://github.com/developing-today/code.git/",
  });
  assert.equal(validGh.record.host, "github.com");

  const validCommit = gitCommitNode({
    sha,
    repoFullName: "developing-today/code",
    url: `https://github.com/developing-today/code/commit/${sha}`,
  });
  assert.equal(validCommit.record.sha, sha);

  // Spoofed URLs & host injection must throw TypeError
  assert.throws(
    () => githubRepoNode({ org: "developing-today", repo: "code", url: "https://evil.example/phish?x=1#frag" }),
    TypeError,
  );
  assert.throws(
    () => githubRepoNode({ org: "developing-today", repo: "code", url: "https://github.com/other-org/other-repo" }),
    TypeError,
  );
  assert.throws(
    () => githubRepoNode({ org: "developing-today", repo: "code", url: "https://github.com/developing-today/code?tab=readme" }),
    TypeError,
  );
  assert.throws(
    () => githubRepoNode({ org: "developing-today", repo: "code", host: "evil.example/foo?bar=1#" }),
    TypeError,
  );
  assert.throws(
    () => gitCommitNode({ sha, repoFullName: "developing-today/code", url: `https://evil.example/phish?sha=${sha}` }),
    TypeError,
  );
  assert.throws(
    () => gitCommitNode({ sha, repoFullName: "developing-today/code", url: `https://github.com/developing-today/code/commit/${sha}#diff` }),
    TypeError,
  );

  // End-to-end storeResponse compile_source returns HTTP 400 on spoofed githubRepo.url
  const storage = createMockCatalogDb();
  try {
    const actor = makeActor({ id: USER_ID, name: "User One" });
    const req = makeStoreRequest("compile_source", {
      targetKind: "cartridge",
      systemId: "chip8",
      files: [{ path: "main.ch8asm", content: "LD V0, 1\nJP 0x200\n" }],
      spdx: "MIT",
      githubRepo: { org: "developing-today", repo: "code", url: "https://evil.example/phish?x=1" },
    });
    const res = await storeResponse(req, storage, actor, null, null, []);
    assert.equal(res.status, 400, "compile_source with spoofed githubRepo.url must return HTTP 400");
  } finally {
    storage.close();
  }
});

// ============================================================================
// A-03: Catalog.rerollCabinets Preserves Hidden Releases' Placements
// ============================================================================

test("T5-A03 oracle: Catalog.rerollCabinets preserves cabinet_placements for hidden releases across hide -> reroll -> unhide", async () => {
  const storage = createMockCatalogDb();
  try {
    const catalog = new Catalog(storage.sql, []);
    const admin = makeActor({ id: ADMIN_ID, name: "Admin", admin: true });
    const { id: releaseId } = storage.transactionSync(() =>
      catalog.publish(admin, makePackagePayload("hidden-survivor", ADMIN_ID)),
    );
    assert.ok(catalog.getPlacement(releaseId), "published release must have initial cabinet placement");

    // Hide release
    const hideRes = await storeResponse(makeStoreRequest("hide", { id: releaseId, hidden: true }), storage, admin, null, null, []);
    assert.equal(hideRes.status, 200);

    // Reroll all cabinets while release is hidden
    const rerollRes = await storeResponse(makeStoreRequest("cabinet_reroll", { seed: "a03-reroll" }), storage, admin, null, null, []);
    assert.equal(rerollRes.status, 200);

    // Unhide release
    const unhideRes = await storeResponse(makeStoreRequest("hide", { id: releaseId, hidden: false }), storage, admin, null, null, []);
    assert.equal(unhideRes.status, 200);

    const after = catalog.getPlacement(releaseId);
    assert.ok(after && after.slot && after.worldPos, "unhidden release must retain a valid cabinetPlacement after cabinet_reroll");
  } finally {
    storage.close();
  }
});

// ============================================================================
// A-04: Bounded worldPos, Clamped worldToStation, & HTTP 400 (Never 500)
// ============================================================================

test("T5-A04 oracle: unbounded worldPos is rejected by moveCabinetManual/SuperWorld cabinet-drop, worldToStation clamps to MAX_GRID_COORD, and cabinet_sync never returns 500", async () => {
  const clamped = worldToStation(1e20, -1e20);
  assert.equal(clamped.x, MAX_GRID_COORD);
  assert.equal(clamped.y, MAX_GRID_COORD);

  const placed = placeNextCabinet(createPlacementState(), { id: "cab-bound", kind: "roc", origin: "web" });
  assert.throws(
    () => moveCabinetManual(placed.state, "cab-bound", { worldPos: { x: 1e15, y: -1e15 } }),
    /exceeds maximum coordinate bound/i,
  );
  assert.throws(
    () => moveCabinetManual(placed.state, "cab-bound", { worldPos: { x: MAX_WORLD_COORD + 1, y: 0 } }),
    /exceeds maximum coordinate bound/i,
  );

  // SuperWorld cabinet-drop rejects out-of-bounds coordinates
  const sw = await createSuperWorldHarness();
  try {
    const p = await sw.sendAdmin("cabinet-place", { cabinet: { id: "cab-sw", kind: "roc", origin: "web" } });
    assert.equal(p.ok, true);
    const farDrop = await sw.sendAdmin("cabinet-drop", { cabinetId: "cab-sw", x: 1e15, y: -1e15 });
    assert.ok(farDrop.error, "SuperWorld cabinet-drop must reject extreme coordinates");
  } finally {
    sw.storage.close();
  }

  // Store API cabinet_move + cabinet_sync never returns HTTP 500
  const storage = createMockCatalogDb();
  try {
    const catalog = new Catalog(storage.sql, []);
    const admin = makeActor({ id: ADMIN_ID, name: "Admin", admin: true });
    const { id } = storage.transactionSync(() =>
      catalog.publish(admin, makePackagePayload("bound-app", ADMIN_ID)),
    );

    const badMove = await storeResponse(
      makeStoreRequest("cabinet_move", { id, worldPos: { x: 1e15, y: -1e15 } }),
      storage,
      admin,
      null,
      null,
      [],
    );
    assert.equal(badMove.status, 400, "cabinet_move with extreme coordinates must return HTTP 400");

    const okMove = await storeResponse(
      makeStoreRequest("cabinet_move", { id, worldPos: { x: 5000, y: -4000 } }),
      storage,
      admin,
      null,
      null,
      [],
    );
    assert.equal(okMove.status, 200);
    const okSync = await storeResponse(makeStoreRequest("cabinet_sync", { id }), storage, admin, null, null, []);
    assert.equal(okSync.status, 200);
  } finally {
    storage.close();
  }
});

// ============================================================================
// A-05: SuperWorld._setArcadeLayout Rejects Duplicate game_ids
// ============================================================================

test("T5-A05 oracle: SuperWorld arcade-layout-set rejects duplicate non-null game_ids and preserves existing layout", async () => {
  const sw = await createSuperWorldHarness();
  try {
    const initial = await sw.sendAdmin("arcade-layout-set", { slots: ["flight", "tetris"] });
    assert.equal(initial.ok, true);
    assert.equal(initial.slots[0], "flight");
    assert.equal(initial.slots[1], "tetris");

    const dup = await sw.sendAdmin("arcade-layout-set", { slots: ["flight", "flight", "tetris"] });
    assert.ok(dup.error, "duplicate game_id in arcade-layout-set must return an error");

    const after = await sw.sendAdmin("arcade-layout-get");
    assert.equal(after.ok, true);
    assert.equal(after.slots[0], "flight");
    assert.equal(after.slots[1], "tetris");
    assert.equal(after.slots[2], null);
  } finally {
    sw.storage.close();
  }
});

// ============================================================================
// A-06: source-compile.mjs Rejects Explicit Empty/Invalid spdx & commit
// ============================================================================

test("T5-A06 oracle: normalizeLicenseInputs and normalizeRepoCommitInputs reject explicit empty/whitespace/non-string spdx and commit with HTTP 400", () => {
  for (const bad of ["", "   ", 123, {}]) {
    assert.throws(
      () => normalizeLicenseInputs({ spdx: bad }),
      (err) => err.status === 400,
      `spdx=${JSON.stringify(bad)} must throw 400`,
    );
    assert.throws(
      () => normalizeLicenseInputs({ spdxExpression: bad }),
      (err) => err.status === 400,
      `spdxExpression=${JSON.stringify(bad)} must throw 400`,
    );
  }
  assert.throws(
    () =>
      normalizeLicenseInputs({
        licenseFiles: [{ filename: "LICENSE", content: "MIT License", spdxIds: ["", "   ", 123] }],
      }),
    (err) => err.status === 400,
  );
  for (const badCommit of ["", "   ", { sha: "" }, { sha: "   " }, 42]) {
    assert.throws(
      () => normalizeRepoCommitInputs({ repo: "developing-today/code", commit: badCommit }),
      (err) => err.status === 400,
      `commit=${JSON.stringify(badCommit)} must throw 400`,
    );
  }
});

// ============================================================================
// A-07: sourceBundleNode Rejects Path Traversal in files[].path & entry
// ============================================================================

test("T5-A07 oracle: sourceBundleNode rejects traversal, absolute, backslash, and NUL paths in files[].path and entry", () => {
  const badPaths = ["../../etc/passwd", "/etc/passwd", "a\\b.roc", "a\0b.roc", "./main.roc", "dir/../main.roc"];
  for (const bad of badPaths) {
    assert.throws(
      () => sourceBundleNode({ targetKind: "roc", files: [{ path: bad, bytes: "hi" }] }),
      TypeError,
      `sourceBundleNode must reject file path "${bad}"`,
    );
    assert.throws(
      () => sourceBundleNode({ targetKind: "roc", entry: bad, files: [{ path: "main.roc", bytes: "hi" }] }),
      TypeError,
      `sourceBundleNode must reject entry path "${bad}"`,
    );
  }
});

// ============================================================================
// A-08: warehouse-sim/app.mjs Camera Guards Against NaN / Infinity
// ============================================================================

test("T5-A08 oracle: warehouse-sim panBy and zoomAt ignore NaN, Infinity, and non-positive factors without poisoning camera", () => {
  const ctrl = createSimController({ seed: "a08-sim" });
  const before = { ...ctrl.getSnapshot().camera };
  const vp = { width: 800, height: 600 };

  ctrl.panBy(NaN, Infinity);
  ctrl.panBy(-Infinity, 10);
  ctrl.zoomAt(NaN, 400, 300, vp);
  ctrl.zoomAt(0, 400, 300, vp);
  ctrl.zoomAt(-2, 400, 300, vp);
  ctrl.zoomAt(Infinity, 400, 300, vp);
  ctrl.zoomAt(1.5, NaN, 300, vp);

  const after = ctrl.getSnapshot().camera;
  assert.ok(Number.isFinite(after.x) && Number.isFinite(after.y) && Number.isFinite(after.zoom));
  assert.deepEqual(after, before);
});

// ============================================================================
// A-09: Mutable Reference Aliasing in warehouse-placement.mjs
// ============================================================================

test("T5-A09 oracle: mutating returned placement does not corrupt state.placements or historyEntry", () => {
  const r1 = placeNextCabinet(createPlacementState(), { id: "alias-1", kind: "roc", origin: "web" });
  const origX = r1.state.placements["alias-1"].worldPos.x;
  const origSlotX = r1.state.placements["alias-1"].slot.x;

  r1.placement.worldPos.x = -999999;
  r1.placement.slot.x = 7777;
  r1.placement.slotOffset.dx = 8888;

  assert.equal(r1.state.placements["alias-1"].worldPos.x, origX);
  assert.equal(r1.historyEntry.nextWorldPos.x, origX);
  assert.equal(r1.state.placements["alias-1"].slot.x, origSlotX);
  assert.equal(r1.historyEntry.nextSlot.x, origSlotX);

  const r2 = moveCabinetManual(r1.state, "alias-1", { worldPos: { x: 400, y: -300 } });
  r2.placement.worldPos.x = -12345;
  assert.equal(r2.state.placements["alias-1"].worldPos.x, 400);
  assert.equal(r2.historyEntry.nextWorldPos.x, 400);

  const r3 = syncCabinetRegistration(r2.state, "alias-1");
  r3.placement.worldPos.x = -54321;
  assert.equal(r3.state.placements["alias-1"].worldPos.x, 400);
  assert.equal(r3.historyEntry.nextWorldPos.x, 400);
});

// ============================================================================
// A-10: Catalog.moveCabinet Direct-Call Atomicity on Occupied Target Slot
// ============================================================================

test("T5-A10 oracle: Catalog.moveCabinet direct call on unplaced seed targeting occupied slot throws 409 without partial writes", () => {
  const storage = createMockCatalogDb();
  try {
    const seedA = { id: "seed-alpha", namespace: "id", name: "seed-alpha", title: "Seed Alpha", kind: "game", programKind: "roc-world" };
    const seedB = { id: "seed-beta", namespace: "id", name: "seed-beta", title: "Seed Beta", kind: "game", programKind: "roc-world" };
    const catalog = new Catalog(storage.sql, [seedA, seedB]);
    const admin = makeActor({ id: ADMIN_ID, name: "Admin", admin: true });

    // Place seedA at a known slot
    const placedA = catalog.moveCabinet(admin, { id: seedA.id, slot: { x: 0, y: 0, slotIndex: 0 } });
    assert.equal(placedA.ok, true);
    assert.equal(catalog.getPlacement(seedB.id), null);

    // Direct moveCabinet call for unplaced seedB targeting seedA's occupied slot must throw 409
    assert.throws(
      () => catalog.moveCabinet(admin, { id: seedB.id, slot: { x: 0, y: 0, slotIndex: 0 } }),
      (err) => err.status === 409,
    );

    // Verify zero partial SQLite writes for seedB
    assert.equal(catalog.getPlacement(seedB.id), null, "failed direct moveCabinet must leave no placement row");
    assert.equal(
      catalog.cabinetHistory(seedB.id).history.length,
      0,
      "failed direct moveCabinet must leave no history rows",
    );
  } finally {
    storage.close();
  }
});

// ============================================================================
// B-1: 1-Arg & 2-Arg createAdapter Parity Across All 12 Rewritten Adapters
// ============================================================================

test("T5-B1 oracle: all 12 rewritten adapters accept both createAdapter({ coreWasmBytes }) and createAdapter(descriptor, { coreWasmBytes })", async () => {
  for (const systemId of ALL_12_WASM_SYSTEMS) {
    const mod = await loadContractModule(`platforms/adapters/${systemId}.mjs`, ["createAdapter"]);
    const coreWasmBytes = await readExplorerBytes(CORE_WASM_REL[systemId]);
    const romBytes = loadFixtureBytes(POSITIVE_FIXTURES[systemId]);
    const descriptor = defaultRegistry.get(systemId);
    assert.ok(descriptor, `defaultRegistry must have descriptor for ${systemId}`);

    const a1 = mod.createAdapter({ coreWasmBytes });
    const r1 = a1.load(romBytes);
    assert.equal(r1.ok, true, `${systemId} 1-arg load failed: ${r1.code} ${r1.reason}`);
    assert.equal(a1.getDiagnostics().executionTier, "browser-wasm-sync");

    const a2 = mod.createAdapter(descriptor, { coreWasmBytes });
    const r2 = a2.load(romBytes);
    assert.equal(r2.ok, true, `${systemId} 2-arg load failed: ${r2.code} ${r2.reason}`);
    assert.equal(a2.getDiagnostics().executionTier, "browser-wasm-sync");
  }
});

// ============================================================================
// B-2 & B-3 & B-5.4: compileCartridgeSource / admitCartridgeIsolatedBuild Adversarial
// ============================================================================

test("T5-B2/B3/B5 oracle: compileCartridgeSource & admitCartridgeIsolatedBuild handle null/non-object args, Pyxel startup traversal, and adversarial inputs cleanly", async () => {
  for (const bad of [null, undefined, "bad", 42, []]) {
    const r1 = await compileCartridgeSource(bad);
    assert.equal(r1.ok, false);
    assert.equal(r1.code, "invalid_request");

    const r2 = await admitCartridgeIsolatedBuild(bad);
    assert.equal(r2.ok, false);
    assert.equal(r2.code, "invalid_request");
  }

  // B-3: Pyxel .pyxapp_startup_script path traversal & missing target
  const pyxelTrav = await compileCartridgeSource({
    systemId: "pyxel",
    files: [
      { path: ".pyxapp_startup_script", content: "../../etc/passwd\n" },
      { path: "main.py", content: "x = 1\n" },
    ],
  });
  assert.equal(pyxelTrav.ok, false, "compilePyxel must reject traversal in .pyxapp_startup_script");

  const pyxelMissing = await compileCartridgeSource({
    systemId: "pyxel",
    files: [
      { path: ".pyxapp_startup_script", content: "missing.py\n" },
      { path: "main.py", content: "x = 1\n" },
    ],
  });
  assert.equal(pyxelMissing.ok, false, "compilePyxel must reject missing .pyxapp_startup_script target");

  // validatePyxelPure also rejects raw ZIP with traversal inside .pyxapp_startup_script
  const badPyxapp = buildZipWithEntries([
    { name: ".pyxapp_startup_script", rawData: "../../etc/passwd\n", method: 0 },
    { name: "main.py", rawData: "x = 1\n", method: 0 },
  ]);
  const valRes = validateCartridgeArtifact("pyxel", badPyxapp);
  assert.equal(valRes.ok, false, "validatePyxelPure must reject traversal in .pyxapp_startup_script");

  // Unknown system, path traversal, duplicate paths, oversized source, malformed assembler
  const unknownSys = await compileCartridgeSource({ systemId: "nonexistent-console", files: [] });
  assert.equal(unknownSys.ok, false);
  assert.equal(unknownSys.code, "unknown_system");

  const travFile = await compileCartridgeSource({
    systemId: "chip8",
    files: [{ path: "../escape.ch8asm", content: "CLS\n" }],
  });
  assert.equal(travFile.ok, false);

  const dupFiles = await compileCartridgeSource({
    systemId: "chip8",
    files: [
      { path: "main.ch8asm", content: "CLS\n" },
      { path: "main.ch8asm", content: "RET\n" },
    ],
  });
  assert.equal(dupFiles.ok, false);

  const badAsm = await compileCartridgeSource({
    systemId: "chip8",
    files: [{ path: "main.ch8asm", content: "LD V0\n" }],
  });
  assert.equal(badAsm.ok, false);
});

// ============================================================================
// B-4: genesis/.gitattributes Binary vs Text Attributes
// ============================================================================

test("T5-B4 oracle: git check-attr marks genesis/README.md text & -binary while genesis/homebrew.md stays binary & -text", () => {
  const out = execFileSync(
    "git",
    [
      "check-attr",
      "binary",
      "text",
      "--",
      "pkgs/id-explorer/platforms/fixtures/genesis/README.md",
      "pkgs/id-explorer/platforms/fixtures/genesis/homebrew.md",
    ],
    { cwd: REPO_ROOT, encoding: "utf8" },
  );
  assert.match(out, /README\.md: binary: unset/);
  assert.match(out, /README\.md: text: set/);
  assert.match(out, /homebrew\.md: binary: set/);
  assert.match(out, /homebrew\.md: text: unset/);
});

// ============================================================================
// B-5.1: Direct WASM *_load_state Binary Corruption Across All 12 Cores
// ============================================================================

test("T5-B5.1 oracle: direct WASM *_load_state binary corruption across all 12 cores causes 0 WASM traps and terminates within 500ms", async () => {
  for (const systemId of ALL_12_WASM_SYSTEMS) {
    const coreBytes = await readExplorerBytes(CORE_WASM_REL[systemId]);
    const romBytes = loadFixtureBytes(POSITIVE_FIXTURES[systemId]);
    const pfx = CORE_EXPORT_PREFIX[systemId];

    const mod = new WebAssembly.Module(coreBytes);
    const inst = new WebAssembly.Instance(mod, {});
    const ex = inst.exports;
    const mem = new Uint8Array(ex.memory.buffer);

    const resetFn = ex[`${pfx}_reset`];
    const loadRomFn = ex[`${pfx}_load_rom`] || ex[`${pfx}_load_program`];
    const romPtr = ex[`${pfx}_get_rom_ptr`]();
    const romCap = ex[`${pfx}_get_rom_cap`]();
    const statePtr = ex[`${pfx}_get_state_ptr`]();
    const stateCap = ex[`${pfx}_get_state_len`]();
    const saveStateFn = ex[`${pfx}_save_state`];
    const loadStateFn = ex[`${pfx}_load_state`];
    const runFrameFn = ex[`${pfx}_run_frame`];
    const stepFn = ex[`${pfx}_step_instruction`] || ex[`${pfx}_step`];
    const readByteFn = ex[`${pfx}_read_byte`];

    resetFn();
    const copyLen = Math.min(romBytes.length, romCap);
    mem.set(romBytes.subarray(0, copyLen), romPtr);
    loadRomFn(copyLen);
    runFrameFn(5000);

    const savedLen = saveStateFn();
    const baselineState = mem.slice(statePtr, statePtr + Math.max(0, Math.min(savedLen, stateCap)));
    const effectiveLen = baselineState.length > 0 ? baselineState.length : Math.min(64, stateCap);

    const mutations = [
      { label: "empty-0", bytes: new Uint8Array(0), passLen: 0 },
      { label: "trunc-4", bytes: baselineState.slice(0, Math.min(4, effectiveLen)), passLen: Math.min(4, effectiveLen) },
      { label: "trunc-half", bytes: baselineState.slice(0, Math.floor(effectiveLen / 2)), passLen: Math.floor(effectiveLen / 2) },
      { label: "oversized", bytes: baselineState, passLen: stateCap + 100 },
    ];

    // All-0xFF after 8-byte header
    const ffTail = new Uint8Array(baselineState);
    for (let i = Math.min(8, ffTail.length); i < ffTail.length; i++) ffTail[i] = 0xff;
    mutations.push({ label: "ff-after-magic", bytes: ffTail, passLen: ffTail.length });

    // Mutated header/body 32-bit words
    for (const wordVal of [0xffffffff, 0x7fffffff, 0x80000000]) {
      const m = new Uint8Array(baselineState);
      const dv = new DataView(m.buffer, m.byteOffset, m.byteLength);
      for (const off of [0, 4, 8, 16, 32, Math.max(0, (m.length - 4) & ~3)]) {
        if (off + 4 <= m.length) dv.setUint32(off, wordVal, true);
      }
      mutations.push({ label: `word-0x${wordVal.toString(16)}`, bytes: m, passLen: m.length });
    }

    for (const mut of mutations) {
      const t0 = performance.now();
      if (mut.bytes.length > 0) {
        mem.set(mut.bytes.subarray(0, Math.min(mut.bytes.length, stateCap)), statePtr);
      }
      loadStateFn(mut.passLen);
      runFrameFn(2000);
      stepFn(10);
      readByteFn(0);
      const elapsed = performance.now() - t0;
      assert.ok(
        elapsed < 500,
        `${systemId} direct load_state(${mut.label}) exceeded 500ms (${elapsed.toFixed(1)}ms)`,
      );
    }
  }
});

// ============================================================================
// B-5.2: Bounded Fuel / Anti-Hang & Adversarial Bytecode/Script Execution
// ============================================================================

test("T5-B5.2 oracle: adversarial infinite loops, arithmetic edge cases, deep nesting, and Pyxel DEFLATE bombs terminate within 500ms with 0 WASM traps", async () => {
  const cases = [
    {
      systemId: "chip8",
      label: "infinite-jump",
      rom: new Uint8Array([0x12, 0x00]), // JP 0x200
    },
    {
      systemId: "uxn",
      label: "infinite-loop-and-div0",
      // LIT 0, LIT 0, DIV, LIT2 0x0100, JMP2 (self loop)
      rom: new Uint8Array([0x80, 0x00, 0x80, 0x00, 0x1b, 0x80, 0xfe, 0x0c]),
    },
    {
      systemId: "lowres-nx",
      label: "infinite-goto-and-div0",
      rom: new TextEncoder().encode("10 A = 1 / 0\n20 GOTO 10\n"),
    },
    {
      systemId: "lowres-nx",
      label: "deep-paren-nesting",
      rom: new TextEncoder().encode("10 X = " + "(".repeat(250) + "1" + ")".repeat(250) + "\n"),
    },
    {
      systemId: "pico8",
      label: "lua-infinite-loop-and-div0",
      rom: new TextEncoder().encode("pico-8 cartridge // http://www.pico-8.com\nversion 16\n__lua__\nfunction _update()\n  local x = -2147483648 / -1\n  local y = 1 / 0\n  while true do end\nend\n"),
    },
    {
      systemId: "pico8",
      label: "lua-deep-nesting",
      rom: new TextEncoder().encode("pico-8 cartridge // http://www.pico-8.com\nversion 16\n__lua__\nlocal x = " + "(".repeat(300) + "1" + ")".repeat(300) + "\n"),
    },
    {
      systemId: "liko12",
      label: "lua-infinite-loop",
      rom: new TextEncoder().encode("LK12;OSData;DiskOS;GPU;0x0;\n___luacode___\nfunction _update()\n  while true do end\nend\n"),
    },
    {
      systemId: "tic80",
      label: "tic80-lua-infinite-loop",
      rom: (await compileCartridgeSource({
        systemId: "tic80",
        files: [{ path: "main.lua", content: "function TIC()\n  while true do end\nend\n" }],
      })).artifactBytes,
    },
    {
      systemId: "pyxel",
      label: "python-infinite-loop-and-div0",
      rom: buildZipWithEntries([
        { name: ".pyxapp_startup_script", rawData: "main.py\n", method: 0 },
        { name: "main.py", rawData: "a = 1 // 0\nwhile True:\n    pass\n", method: 0 },
      ]),
    },
    {
      systemId: "pyxel",
      label: "honest-2mb-deflate-bomb",
      rom: buildZipWithEntries([
        { name: ".pyxapp_startup_script", rawData: "main.py\n", method: 0 },
        { name: "main.py", rawData: new Uint8Array(2 * 1024 * 1024).fill(0x20), method: 8 },
      ]),
    },
    {
      systemId: "pyxel",
      label: "lying-uncompLen-deflate-bomb",
      rom: buildZipWithEntries([
        { name: ".pyxapp_startup_script", rawData: "main.py\n", method: 0 },
        {
          name: "main.py",
          rawData: new Uint8Array(2 * 1024 * 1024).fill(0x20),
          method: 8,
          overrideUncompLen: 16,
        },
      ]),
    },
  ];

  for (const tc of cases) {
    const mod = await loadContractModule(`platforms/adapters/${tc.systemId}.mjs`, ["createAdapter"]);
    const coreWasmBytes = await readExplorerBytes(CORE_WASM_REL[tc.systemId]);
    const adapter = mod.createAdapter({ coreWasmBytes });
    const t0 = performance.now();
    const loadRes = adapter.load(tc.rom);
    if (loadRes.ok) {
      adapter.runFrame();
      adapter.step(10);
    }
    const elapsed = performance.now() - t0;
    assert.ok(elapsed < 500, `${tc.systemId}/${tc.label} exceeded 500ms (${elapsed.toFixed(1)}ms)`);
  }
});

// ============================================================================
// B-5.3: Contract #4 readMemory Bounds & Pre-Load / Post-Eject Lifecycle
// ============================================================================

test("T5-B5.3 oracle: all 12 rewritten adapters enforce readMemory bounds and safe pre-load / post-eject lifecycle", async () => {
  for (const systemId of ALL_12_WASM_SYSTEMS) {
    const mod = await loadContractModule(`platforms/adapters/${systemId}.mjs`, ["createAdapter"]);
    const coreWasmBytes = await readExplorerBytes(CORE_WASM_REL[systemId]);
    const romBytes = loadFixtureBytes(POSITIVE_FIXTURES[systemId]);
    const adapter = mod.createAdapter({ coreWasmBytes });

    // Pre-load lifecycle safety
    assert.equal(adapter.runFrame().ok, false, `${systemId}: pre-load runFrame must return ok:false`);
    assert.equal(adapter.step(1).ok, false, `${systemId}: pre-load step must return ok:false`);
    assert.ok(adapter.getDebugState(), `${systemId}: pre-load getDebugState must not throw`);
    assert.equal(adapter.snapshot().ok, false, `${systemId}: pre-load snapshot must return ok:false`);
    assert.equal(adapter.restore(null).ok, false, `${systemId}: pre-load restore(null) must return ok:false`);
    adapter.setInput(null);

    // Load and test readMemory bounds
    const loadRes = adapter.load(romBytes);
    assert.equal(loadRes.ok, true, `${systemId}: positive fixture load failed`);
    adapter.runFrame();

    const mNeg = adapter.readMemory(-1, 16);
    assert.ok(mNeg instanceof Uint8Array && mNeg.length === 0, `${systemId}: readMemory(-1, 16) must return empty Uint8Array`);

    const mNan = adapter.readMemory(NaN, NaN);
    assert.ok(mNan instanceof Uint8Array && mNan.length === 0, `${systemId}: readMemory(NaN, NaN) must return empty Uint8Array`);

    const mZero = adapter.readMemory(0, 0);
    assert.ok(mZero instanceof Uint8Array && mZero.length === 0, `${systemId}: readMemory(0, 0) must return empty Uint8Array`);

    const mNegLen = adapter.readMemory(0, -5);
    assert.ok(mNegLen instanceof Uint8Array && mNegLen.length === 0, `${systemId}: readMemory(0, -5) must return empty Uint8Array`);

    const mHuge = adapter.readMemory(0, 10_000_000);
    assert.ok(mHuge instanceof Uint8Array && mHuge.length <= 1024 * 1024, `${systemId}: readMemory(0, 10M) must be bounded <= 1 MiB`);

    const mWrap = adapter.readMemory(0x100000000, 16);
    assert.ok(mWrap instanceof Uint8Array && mWrap.length === 0, `${systemId}: readMemory(0x100000000, 16) must not wrap around 32-bit address`);

    // Post-eject lifecycle safety
    adapter.eject();
    assert.equal(adapter.getDiagnostics().loaded, false, `${systemId}: loaded must be false after eject`);
    assert.equal(adapter.runFrame().ok, false, `${systemId}: post-eject runFrame must return ok:false`);
    assert.equal(adapter.step(1).ok, false, `${systemId}: post-eject step must return ok:false`);
    assert.ok(adapter.getDebugState(), `${systemId}: post-eject getDebugState must not throw`);
    assert.equal(adapter.snapshot().ok, false, `${systemId}: post-eject snapshot must return ok:false`);
    assert.equal(adapter.restore(null).ok, false, `${systemId}: post-eject restore(null) must return ok:false`);
    adapter.setInput(null);
  }
});

// ============================================================================
// Round 2 Challenger A & B Regressions (R2-A01..R2-A05, B2-1, B2-2)
// ============================================================================

test("T5-R2-A01/A02 oracle: dtRepoNode, gitCommitNode, parseHttpsUrl, and compile_source reject host injection, host/URL mismatch, query/fragment, non-default ports, and spoofed commit domains/repos", async () => {
  const sha = "a".repeat(40);

  // Valid default :443 and dtRepo commit host continue to pass
  const validGh443 = githubRepoNode({
    org: "developing-today",
    repo: "code",
    url: "https://github.com:443/developing-today/code",
  });
  assert.equal(validGh443.record.host, "github.com");

  const validDt = dtRepoNode({
    org: "developing-today",
    repo: "code",
    host: "git.security.cab",
    url: "https://git.security.cab:443/developing-today/code.git",
  });
  assert.equal(validDt.record.host, "git.security.cab");

  const validDtCommitGraph = buildProvenanceGraph({
    repo: { fullName: "developing-today/code" },
    dtRepo: { url: "https://git.security.cab/developing-today/code.git" },
    commit: { sha, url: `https://git.security.cab/developing-today/code.git/commit/${sha}` },
  });
  assert.ok(validDtCommitGraph.ids.commitId);

  // R2-A01: dtRepoNode host injection, mismatch, query, fragment
  assert.throws(
    () => dtRepoNode({ org: "developing-today", repo: "code", host: "evil.example/foo?bar=1#", url: "https://git.security.cab/developing-today/code.git" }),
    TypeError,
  );
  assert.throws(
    () => dtRepoNode({ org: "developing-today", repo: "code", host: "git.security.cab", url: "https://evil.example/developing-today/code.git" }),
    TypeError,
  );
  assert.throws(
    () => dtRepoNode({ org: "developing-today", repo: "code", url: "https://git.security.cab/developing-today/code.git?phish=1" }),
    TypeError,
  );
  assert.throws(
    () => dtRepoNode({ org: "developing-today", repo: "code", url: "https://git.security.cab/developing-today/code.git#frag" }),
    TypeError,
  );

  // R2-A02: non-default ports across githubRepoNode, dtRepoNode, gitCommitNode
  assert.throws(
    () => githubRepoNode({ org: "developing-today", repo: "code", url: "https://github.com:8443/developing-today/code" }),
    TypeError,
  );
  assert.throws(
    () => dtRepoNode({ org: "developing-today", repo: "code", url: "https://git.security.cab:8443/developing-today/code.git" }),
    TypeError,
  );
  assert.throws(
    () => gitCommitNode({ sha, repoFullName: "developing-today/code", url: `https://github.com:8443/developing-today/code/commit/${sha}` }),
    TypeError,
  );

  // R2-A02: gitCommitNode arbitrary domain & wrong-repo path
  assert.throws(
    () => gitCommitNode({ sha, repoFullName: "developing-today/code", url: `https://evil.example/phish/${sha}` }),
    TypeError,
  );
  assert.throws(
    () => gitCommitNode({ sha, repoFullName: "developing-today/code", url: `https://evil.example/developing-today/code/commit/${sha}` }),
    TypeError,
  );
  assert.throws(
    () => gitCommitNode({ sha, repoFullName: "developing-today/code", url: `https://github.com/attacker/evil-repo/commit/${sha}` }),
    TypeError,
  );

  // End-to-end compile_source returns HTTP 400 for R2-A01 & R2-A02 bypass payloads
  const storage = createMockCatalogDb();
  try {
    const actor = makeActor({ id: USER_ID, name: "User One" });
    const baseBody = {
      targetKind: "cartridge",
      systemId: "chip8",
      files: [{ path: "main.ch8asm", content: "LD V0, 1\nJP 0x200\n" }],
      spdx: "MIT",
    };
    const badPayloads = [
      { ...baseBody, repo: "developing-today/code", dtRepo: { host: "git.security.cab", url: "https://evil.example/developing-today/code.git" } },
      { ...baseBody, repo: "developing-today/code", commit: { sha, url: `https://evil.example/phish/${sha}` } },
      { ...baseBody, repo: "developing-today/code", commit: { sha, url: `https://github.com/attacker/evil-repo/commit/${sha}` } },
      { ...baseBody, githubRepo: { org: "developing-today", repo: "code", url: "https://github.com:8443/developing-today/code" } },
    ];
    for (const payload of badPayloads) {
      const res = await storeResponse(makeStoreRequest("compile_source", payload), storage, actor, null, null, []);
      assert.equal(res.status, 400, `compile_source must reject spoofed provenance payload with HTTP 400`);
    }
  } finally {
    storage.close();
  }
});

test("T5-R2-A03 oracle: mutating returned historyEntry or history array elements never corrupts state.history", () => {
  const r1 = placeNextCabinet(createPlacementState(), { id: "hist-1", kind: "roc", origin: "web" });
  const origX = r1.state.history[0].nextWorldPos.x;
  r1.historyEntry.nextWorldPos.x = -555555;
  r1.historyEntry.nextSlot.x = 9999;
  assert.equal(r1.state.history[0].nextWorldPos.x, origX);
  assert.notEqual(r1.state.history[0].nextSlot.x, 9999);

  const r2 = moveCabinetManual(r1.state, "hist-1", { worldPos: { x: 420, y: -210 } });
  r2.historyEntry.nextWorldPos.x = -666666;
  assert.equal(r2.state.history[r2.state.history.length - 1].nextWorldPos.x, 420);

  const r3 = syncCabinetRegistration(r2.state, "hist-1");
  r3.historyEntry.nextWorldPos.x = -777777;
  assert.equal(r3.state.history[r3.state.history.length - 1].nextWorldPos.x, 420);

  const shuf = shuffleWarehouse(r3.state, { mode: "nudge", cycles: 1 });
  const shufOrigX = shuf.state.history[shuf.state.history.length - 1].nextWorldPos.x;
  shuf.history[shuf.history.length - 1].nextWorldPos.x = -888888;
  assert.equal(shuf.state.history[shuf.state.history.length - 1].nextWorldPos.x, shufOrigX);

  const rerolled = rerollAllCabinets([{ id: "hist-2", kind: "roc", origin: "web" }]);
  const rerollOrigX = rerolled.state.history[0].nextWorldPos.x;
  rerolled.history[0].nextWorldPos.x = -999999;
  assert.equal(rerolled.state.history[0].nextWorldPos.x, rerollOrigX);
});

test("T5-R2-A04 oracle: normalizeLicenseInputs validates BOTH spdx and spdxExpression and rejects disallowed or conflicting values with HTTP 400", () => {
  assert.throws(
    () => normalizeLicenseInputs({ spdx: "MIT", spdxExpression: "GPL-3.0-only" }),
    (err) => err.status === 400,
    "disallowed spdxExpression must not be skipped when spdx is also provided",
  );
  assert.throws(
    () => normalizeLicenseInputs({ spdx: "MIT", spdxExpression: "Apache-2.0" }),
    (err) => err.status === 400,
    "conflicting spdx and spdxExpression must be rejected with HTTP 400",
  );
  const matching = normalizeLicenseInputs({ spdx: "MIT", spdxExpression: "MIT" });
  assert.equal(matching.spdxExpression, "MIT");
  assert.deepEqual(matching.spdxIds, ["MIT"]);
});

test("T5-R2-A05 oracle: warehouse-sim panBy rejects post-division Infinity overflow without poisoning camera", () => {
  const ctrl = createSimController({ seed: "r2-a05-sim" });
  const before = { ...ctrl.getSnapshot().camera };
  ctrl.panBy(1e308, 1e308);
  ctrl.panBy(-1e308, -1e308);
  const after = ctrl.getSnapshot().camera;
  assert.ok(Number.isFinite(after.x) && Number.isFinite(after.y) && Number.isFinite(after.zoom));
  assert.deepEqual(after, before);
});

test("T5-R2-B2-1/B2-2 oracle: compilePyxel & validatePyxelPure reject multi-line, subdir, missing-target, and method-8 traversal .pyxapp_startup_script, and prepareCartridgeIsolatedBuild guards non-object args", async () => {
  // B2-2: prepareCartridgeIsolatedBuild / prepareCartridgeBuildPlan non-object guard
  for (const bad of [null, undefined, "bad", 42, []]) {
    const p1 = prepareCartridgeIsolatedBuild(bad);
    assert.equal(p1.ok, false);
    assert.equal(p1.code, "invalid_request");

    const p2 = prepareCartridgeBuildPlan(bad);
    assert.equal(p2.ok, false);
    assert.equal(p2.code, "invalid_request");
  }

  // B2-1: compilePyxel rejects multi-line .pyxapp_startup_script
  for (const badStartup of ["main.py\n../../etc/passwd\n", "main.py\nother.py\n"]) {
    const res = await compileCartridgeSource({
      systemId: "pyxel",
      files: [
        { path: ".pyxapp_startup_script", content: badStartup },
        { path: "main.py", content: "x = 1\n" },
        { path: "other.py", content: "y = 2\n" },
      ],
    });
    assert.equal(res.ok, false, `compilePyxel must reject multi-line startup script: ${JSON.stringify(badStartup)}`);
  }

  // B2-1: validatePyxelPure rejects multi-line, missing-target, <topdir>/.pyxapp_startup_script traversal, and method-8 traversal
  const badZips = [
    {
      label: "method0-multiline-traversal",
      zip: buildZipWithEntries([
        { name: ".pyxapp_startup_script", rawData: "main.py\n../../etc/passwd\n", method: 0 },
        { name: "main.py", rawData: "x = 1\n", method: 0 },
      ]),
    },
    {
      label: "method0-missing-target",
      zip: buildZipWithEntries([
        { name: ".pyxapp_startup_script", rawData: "missing.py\n", method: 0 },
        { name: "main.py", rawData: "x = 1\n", method: 0 },
      ]),
    },
    {
      label: "subdir-startup-traversal",
      zip: buildZipWithEntries([
        { name: "app/.pyxapp_startup_script", rawData: "../../etc/passwd\n", method: 0 },
        { name: "app/main.py", rawData: "x = 1\n", method: 0 },
      ]),
    },
    {
      label: "method8-traversal",
      zip: buildZipWithEntries([
        { name: ".pyxapp_startup_script", rawData: "../../etc/passwd\n", method: 8 },
        { name: "main.py", rawData: "x = 1\n", method: 8 },
      ]),
    },
  ];
  for (const c of badZips) {
    const v = validateCartridgeArtifact("pyxel", c.zip);
    assert.equal(v.ok, false, `validatePyxelPure must reject ${c.label}`);
  }

  // Positive control: valid beacon.pyxapp (subdir + method 8) still passes validateCartridgeArtifact
  const beaconBytes = loadFixtureBytes(POSITIVE_FIXTURES.pyxel);
  const beaconVal = validateCartridgeArtifact("pyxel", beaconBytes);
  assert.equal(beaconVal.ok, true, "validatePyxelPure must continue accepting valid beacon.pyxapp");
});

// ============================================================================
// Round 3 Challenger A Regressions (R3-A01, R3-A02)
// ============================================================================

test("T5-R3-A01 oracle: buildProvenanceGraph, addGitCommit, and POST /try/store/api compile_source reject mismatched commit.repoFullName / commit.repo against owning repo", async () => {
  const sha = "a".repeat(40);

  // Positive control: case-insensitive matching commit.repoFullName continues to succeed
  const okGraph = buildProvenanceGraph({
    repo: "developing-today/code",
    commit: {
      sha,
      repoFullName: "DEVELOPING-TODAY/CODE",
      url: `https://github.com/developing-today/code/commit/${sha}`,
    },
  });
  assert.ok(okGraph.ids.commitId);

  // Direct buildProvenanceGraph rejection on commit.repoFullName mismatch
  assert.throws(
    () =>
      buildProvenanceGraph({
        repo: "developing-today/code",
        commit: {
          sha,
          repoFullName: "attacker/evil-repo",
          url: `https://github.com/attacker/evil-repo/commit/${sha}`,
        },
      }),
    TypeError,
    "buildProvenanceGraph must reject conflicting commit.repoFullName",
  );

  // Direct buildProvenanceGraph rejection on commit.repo mismatch
  assert.throws(
    () =>
      buildProvenanceGraph({
        repo: "developing-today/code",
        commit: {
          sha,
          repo: "attacker/evil-repo",
          url: `https://github.com/developing-today/code/commit/${sha}`,
        },
      }),
    TypeError,
    "buildProvenanceGraph must reject conflicting commit.repo",
  );

  // Direct createProvenanceBuilder().addGitCommit rejection on repoFullName mismatch
  const builder = createProvenanceBuilder();
  assert.throws(
    () =>
      builder.addGitCommit({
        sha,
        repo: "developing-today/code",
        repoFullName: "attacker/evil-repo",
        url: `https://github.com/developing-today/code/commit/${sha}`,
      }),
    TypeError,
    "addGitCommit must reject conflicting repoFullName alongside repo",
  );

  // End-to-end POST /try/store/api compile_source returns HTTP 400
  const storage = createMockCatalogDb();
  try {
    const actor = makeActor({ id: USER_ID, name: "User One" });
    const res = await storeResponse(
      makeStoreRequest("compile_source", {
        targetKind: "cartridge",
        systemId: "chip8",
        files: [{ path: "main.ch8asm", content: "LD V0, 1\nJP 0x200\n" }],
        spdx: "MIT",
        repo: "developing-today/code",
        commit: {
          sha,
          repoFullName: "attacker/evil-repo",
          url: `https://github.com/attacker/evil-repo/commit/${sha}`,
        },
      }),
      storage,
      actor,
      null,
      null,
      [],
    );
    assert.equal(res.status, 400, "compile_source with mismatched commit.repoFullName must return HTTP 400");
  } finally {
    storage.close();
  }
});

test("T5-R3-A02 oracle: dtRepoNode, addRepo, buildProvenanceGraph, and POST /try/store/api compile_source reject mismatched dtRepo URL pathname and conflicting dtRepo/githubRepo org/repo", async () => {
  // Positive controls: valid DT repo URL forms (bare, .git, trailing slash) and case-insensitive match
  for (const url of [
    "https://git.security.cab/developing-today/code",
    "https://git.security.cab/developing-today/code.git",
    "https://git.security.cab/developing-today/code.git/",
  ]) {
    const node = dtRepoNode({ org: "developing-today", repo: "code", url });
    assert.equal(node.record.org, "developing-today");
    assert.equal(node.record.repo, "code");
  }

  const okCaseGraph = buildProvenanceGraph({
    repo: "developing-today/code",
    githubRepo: { org: "DEVELOPING-TODAY", repo: "CODE" },
    dtRepo: { org: "DEVELOPING-TODAY", repo: "CODE", url: "https://git.security.cab/developing-today/code.git" },
  });
  assert.ok(okCaseGraph.ids.dtRepoId);

  // dtRepoNode rejects mismatched pathname or extra path segments
  assert.throws(
    () => dtRepoNode({ org: "developing-today", repo: "code", url: "https://git.security.cab/attacker/evil-repo.git" }),
    TypeError,
    "dtRepoNode must reject mismatched org/repo pathname",
  );
  assert.throws(
    () => dtRepoNode({ org: "developing-today", repo: "code", url: "https://git.security.cab/developing-today/code/extra" }),
    TypeError,
    "dtRepoNode must reject extra pathname segments",
  );

  // addRepo rejects conflicting dtRepo and githubRepo org/repo
  const b1 = createProvenanceBuilder();
  assert.throws(
    () =>
      b1.addRepo({
        fullName: "developing-today/code",
        dtRepo: { org: "attacker", repo: "evil-repo", url: "https://git.security.cab/attacker/evil-repo.git" },
      }),
    TypeError,
    "addRepo must reject conflicting dtRepo.org/repo",
  );
  const b2 = createProvenanceBuilder();
  assert.throws(
    () =>
      b2.addRepo({
        fullName: "developing-today/code",
        githubRepo: { org: "attacker", repo: "evil-repo", url: "https://github.com/developing-today/code" },
      }),
    TypeError,
    "addRepo must reject conflicting githubRepo.org/repo",
  );

  // buildProvenanceGraph rejects dtRepo path mismatch, dtRepo org/repo override, and githubRepo org/repo override
  assert.throws(
    () =>
      buildProvenanceGraph({
        repo: "developing-today/code",
        dtRepo: { url: "https://git.security.cab/attacker/evil-repo.git" },
      }),
    TypeError,
  );
  assert.throws(
    () =>
      buildProvenanceGraph({
        repo: "developing-today/code",
        dtRepo: { org: "attacker", repo: "evil-repo", url: "https://git.security.cab/attacker/evil-repo.git" },
      }),
    TypeError,
  );
  assert.throws(
    () =>
      buildProvenanceGraph({
        repo: "developing-today/code",
        githubRepo: { org: "attacker", repo: "evil-repo" },
      }),
    TypeError,
  );

  // End-to-end POST /try/store/api compile_source returns HTTP 400 for all three R3-A02 bypass payloads
  const storage = createMockCatalogDb();
  try {
    const actor = makeActor({ id: USER_ID, name: "User One" });
    const baseBody = {
      targetKind: "cartridge",
      systemId: "chip8",
      files: [{ path: "main.ch8asm", content: "LD V0, 1\nJP 0x200\n" }],
      spdx: "MIT",
      repo: "developing-today/code",
    };
    const badPayloads = [
      { ...baseBody, dtRepo: { url: "https://git.security.cab/attacker/evil-repo.git" } },
      { ...baseBody, dtRepo: { org: "attacker", repo: "evil-repo", url: "https://git.security.cab/attacker/evil-repo.git" } },
      { ...baseBody, githubRepo: { org: "attacker", repo: "evil-repo" } },
    ];
    for (const payload of badPayloads) {
      const res = await storeResponse(makeStoreRequest("compile_source", payload), storage, actor, null, null, []);
      assert.equal(res.status, 400, "compile_source must reject R3-A02 cross-field repo bypass with HTTP 400");
    }
  } finally {
    storage.close();
  }
});


