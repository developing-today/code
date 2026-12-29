// Round 3 E2E Test Suite — Tier 3: Cross-Feature Pairwise Combinations (F1–F17)
// Opaque-box requirement-driven tests exercising 16 distinct pairwise chains across
// Warehouse Placement, Persistent Cabinets & Admin, Zig WASM VM Cores, Live Source
// Compilation, and Content-Addressed Provenance Graphs.

import test from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { readFileSync } from "node:fs";
import {
  assertValidGraphPack,
  createFakeDom,
  createMockCatalogDb,
  fileExists,
  findLinks,
  findNodesByLabel,
  findNodesBySchema,
  inspectWasmBinary,
  loadContractModule,
  loadFixtureBytes,
  makeActor,
  makeGetStoreRequest,
  makeStoreRequest,
  readExplorerBytes,
  readExplorerFile,
  sha256Hex,
} from "./harness.mjs";
import { merge as mergeGraphPacks } from "../../graph/pack.mjs";
import { assertAdapterContract } from "../../platforms/adapter-contract.mjs";
import { checkSpdxPolicy } from "../../platforms/system-registry.mjs";

const COMMIT_A = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
const COMMIT_B = "b2c3d4e5f60718293a4b5c6d7e8f90123456789a";
const USER_ID = "u-" + "1".repeat(64);
const ADMIN_ID = "u-" + "f".repeat(64);
const OTHER_USER_ID = "u-" + "2".repeat(64);
const utf8 = new TextEncoder();

async function discoverWarehouseSimEntry() {
  assert.ok(fileExists("warehouse-sim/index.html"), "warehouse-sim/index.html must exist");
  const html = await readExplorerFile("warehouse-sim/index.html");
  const match = html.match(/<script\b[^>]*type=["']module["'][^>]*src=["']([^"']+)["'][^>]*>/i);
  assert.ok(match && match[1], "warehouse-sim/index.html must load an external ES module script");
  return `warehouse-sim/${match[1].replace(/^\.\//, "")}`;
}

async function assertCompileRejected(compileSource, input, label) {
  let result;
  try {
    result = await compileSource(input);
  } catch (err) {
    assert.ok(err instanceof Error && err.message.length > 0, `${label}: thrown error must have message`);
    return;
  }
  assert.equal(result?.ok, false, `${label}: expected structured rejection (ok: false), got ${JSON.stringify(result)}`);
  assert.equal(result?.artifactBytes ?? null, null, `${label}: rejected compile must not emit artifactBytes`);
  const reason = result?.error ?? result?.reason ?? result?.message ?? result?.status;
  assert.ok(typeof reason === "string" && reason.length > 0, `${label}: rejection must include a non-empty error/reason`);
}

const MIT_LICENSE_V1 = `MIT License

Copyright (c) 2025 Developing Today Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction.
`;

const MIT_LICENSE_V2 = `MIT License

Copyright (c) 2025-2026 Developing Today Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction.
`;

// Minimal deterministic cartridge sources for live compilation tests
const CHIP8_MINIMAL_SOURCE = `; Minimal CHIP-8 source that clears screen and draws a sprite
CLS
LD V0, 0x04
LD V1, 0x04
LD I, 0x220
DRW V0, V1, 0x01
JP 0x20A
`;

const UXN_MINIMAL_SOURCE = `|0100 ( Minimal UXN ROM )
#0f #10 DEO
BRK
`;

const PICO8_MINIMAL_SOURCE = `pico-8 cartridge // http://www.pico-8.com
version 41
__lua__
function _init()
  x = 64
  y = 64
end
function _update()
  x = (x + 1) % 128
end
function _draw()
  cls(1)
  pset(x, y, 7)
end
`;

const TIC80_MINIMAL_SOURCE = `-- title: Minimal TIC-80
-- author: E2E
-- script: lua
local t = 0
function TIC()
  cls(0)
  pix(t % 240, 68, 12)
  t = t + 1
end
`;

/**
 * Resolves the compiled Zig core WASM bytes for a given systemId using either
 * the adapter's exported *_CORE_WASM_URL or canonical fixtures/<sys>/core/<sys>_core.wasm.
 */
async function loadCoreWasmBytes(systemId, adapterMod = null) {
  if (adapterMod) {
    for (const [key, val] of Object.entries(adapterMod)) {
      if (key.endsWith("_CORE_WASM_URL") && val) {
        const abs = val instanceof URL ? fileURLToPath(val) : String(val);
        const buf = readFileSync(abs);
        return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
      }
    }
  }
  const dirSys = systemId === "superchip" || systemId === "xochip" ? "chip8" : systemId;
  const snake = dirSys.replace(/-/g, "_");
  const candidates = [
    `platforms/fixtures/${dirSys}/core/${snake}_core.wasm`,
    `platforms/fixtures/${dirSys}/core/${dirSys}_core.wasm`,
  ];
  for (const rel of candidates) {
    if (fileExists(rel)) {
      return readExplorerBytes(rel);
    }
  }
  assert.fail(
    `Core WASM binary not yet built for system "${systemId}". Checked: ${candidates.join(", ")}`,
  );
}

/**
 * Loads a system adapter module and verifies its Contract #3 + #4 + WASM ABI compliance.
 */
async function loadAndVerifyWasmAdapter(systemId) {
  const adapterFile =
    systemId === "superchip" || systemId === "xochip"
      ? "platforms/adapters/chip8.mjs"
      : `platforms/adapters/${systemId}.mjs`;
  const mod = await loadContractModule(adapterFile, ["createAdapter"]);
  const coreWasmBytes = await loadCoreWasmBytes(systemId, mod);
  const inspection = inspectWasmBinary(coreWasmBytes);
  assert.equal(
    inspection.ok,
    true,
    `WASM ABI verification failed for ${systemId}: ${inspection.errors.join("; ")}`,
  );
  assert.equal(inspection.abiVersion, 1, `${systemId} must export plaza_abi_version() === 1`);
  assert.equal(inspection.imports.length, 0, `${systemId} core must have zero imports`);

  const adapter = mod.createAdapter({ coreWasmBytes, systemId });
  const desc = adapter.describe();
  assert.equal(
    desc?.executionTier ?? adapter.getDiagnostics?.()?.executionTier,
    "browser-wasm-sync",
    `${systemId} adapter must report executionTier "browser-wasm-sync"`,
  );
  return { mod, adapter, coreWasmBytes, inspection };
}

/**
 * Helper to create a valid store publish listing payload.
 */
function makeCartridgePublishListing(actorId, systemId, name, sha256, overrides = {}) {
  return {
    namespace: actorId,
    kind: "cartridge",
    name,
    title: name,
    version: "1.0.0",
    description: `E2E ${systemId} cartridge ${name}`,
    primaryGenre: "arcade",
    genres: ["arcade"],
    platforms: ["Web"],
    required: [],
    optional: [],
    degraded: "",
    audience: "Everyone",
    topology: "local",
    shards: 1,
    capacity: null,
    tickRate: null,
    serverFps: null,
    minFps: null,
    recommendedFps: null,
    image: "",
    video: "",
    launch: "",
    pages: [],
    systemId,
    spdx: "MIT",
    licenseState: "declared",
    cartridgeSha256: sha256,
    ...overrides,
  };
}

function makeAppPublishListing(actorId, name, overrides = {}) {
  return {
    namespace: actorId,
    kind: "app",
    name,
    title: name,
    version: "1.0.0",
    description: `E2E out-of-repo app ${name}`,
    primaryGenre: "utility",
    genres: ["utility"],
    platforms: ["Web"],
    required: [],
    optional: [],
    degraded: "",
    audience: "Everyone",
    topology: "local",
    shards: 1,
    image: "",
    video: "",
    launch: `https://example.org/apps/${name.toLowerCase().replace(/\s+/g, "-")}`,
    pages: [],
    ...overrides,
  };
}

/**
 * Helper to query cabinet placement rows from Catalog DO SQLite DB.
 */
function queryCabinetPlacement(db, appId) {
  const rows = db.sql
    .exec("SELECT * FROM cabinet_placements WHERE id = ?", appId)
    .toArray();
  return rows[0] ?? null;
}

function queryCabinetHistory(db, appId) {
  return db.sql
    .exec("SELECT * FROM cabinet_location_history WHERE id = ? ORDER BY seq ASC", appId)
    .toArray();
}

// ===========================================================================
// T3-01: F17 + F15 — Live source compile + exact LicenseFile & SpdxLicense graph
// ===========================================================================
test("T3-01 (F17+F15) oracle: compileSource links Artifact -> SourceBundle and Artifact -> LicenseFile -> SpdxLicense in id.graph-pack/v2", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);

  const res = await compileSource({
    targetKind: "cartridge",
    systemId: "chip8",
    files: { "main.ch8.asm": CHIP8_MINIMAL_SOURCE },
    entry: "main.ch8.asm",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(MIT_LICENSE_V1), spdxIds: ["MIT"] }],
  });

  assert.equal(res.ok, true, `Expected compileSource to succeed: ${JSON.stringify(res.errors ?? res.error)}`);
  assert.ok(res.artifactBytes instanceof Uint8Array && res.artifactBytes.length > 0, "Expected non-empty compiled artifactBytes");
  assert.equal(res.artifactSha256, sha256Hex(res.artifactBytes), "artifactSha256 must match SHA-256 of artifactBytes");

  const pack = assertValidGraphPack(res.graphPack, { expectV2: true });
  const { sourceId, artifactId, licenseFileIds, spdxIds } = res.graphIds;
  assert.ok(sourceId && artifactId, "graphIds must include sourceId and artifactId");

  const spdxMitId =
    spdxIds && typeof spdxIds === "object" && !Array.isArray(spdxIds)
      ? spdxIds.MIT
      : Array.isArray(spdxIds)
        ? spdxIds[0]
        : null;
  const lfEntry = Array.isArray(licenseFileIds) ? licenseFileIds[0] : null;
  const lfId = typeof lfEntry === "string" ? lfEntry : lfEntry?.id;
  assert.ok(lfId, "Expected 1 LicenseFile ID");
  assert.ok(spdxMitId, "Expected 1 SpdxLicense ID");

  // Verify directed provenance links per Interface Contract #3
  const compiledFrom = findLinks(pack.objects, {
    from: artifactId,
    to: sourceId,
    relation: "compiled-from",
  });
  assert.equal(compiledFrom.length, 1, "Artifact must link to SourceBundle via compiled-from");

  const artToLicFile = findLinks(pack.objects, {
    from: artifactId,
    to: lfId,
    relation: "license-file",
  });
  assert.equal(artToLicFile.length, 1, "Artifact must link to LicenseFile via license-file");

  const artToSpdx = findLinks(pack.objects, {
    from: artifactId,
    to: spdxMitId,
    relation: "spdx-license",
  });
  assert.equal(artToSpdx.length, 1, "Artifact must link to SpdxLicense via spdx-license");

  const licFileToSpdx = findLinks(pack.objects, {
    from: lfId,
    to: spdxMitId,
    relation: "spdx-license",
  });
  assert.equal(licFileToSpdx.length, 1, "LicenseFile must link to SpdxLicense via spdx-license");
});

// ===========================================================================
// T3-02: F17 + F16 — Live source compile with Repo/GitHubRepo/DtRepo/GitCommit
// ===========================================================================
test("T3-02 (F17+F16) oracle: compileSource emits deduplicated Repo/GitHubRepo/DtRepo/GitCommit graph pack", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);

  const repoSpec = {
    org: "developing-today",
    name: "retro-carts",
    githubUrl: "https://github.com/developing-today/retro-carts",
    dtRepoUrl: "https://git.security.cab/developing-today/retro-carts",
  };
  const commitSpec = {
    sha: COMMIT_A,
    url: `https://github.com/developing-today/retro-carts/commit/${COMMIT_A}`,
  };

  const res1 = await compileSource({
    targetKind: "cartridge",
    systemId: "uxn",
    files: { "main.tal": UXN_MINIMAL_SOURCE },
    entry: "main.tal",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(MIT_LICENSE_V1), spdxIds: ["MIT"] }],
    repo: repoSpec,
    commit: commitSpec,
  });
  assert.equal(res1.ok, true, "First compileSource with repo+commit must succeed");

  const res2 = await compileSource({
    targetKind: "cartridge",
    systemId: "pico8",
    files: { "game.p8": PICO8_MINIMAL_SOURCE },
    entry: "game.p8",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(MIT_LICENSE_V1), spdxIds: ["MIT"] }],
    repo: repoSpec,
    commit: commitSpec,
  });
  assert.equal(res2.ok, true, "Second compileSource with same repo+commit must succeed");

  // Content-addressed IDs for shared repo, GitHubRepo, DtRepo, GitCommit, LicenseFile, SpdxLicense must match identically
  assert.equal(res1.graphIds.repoId, res2.graphIds.repoId, "Shared Repo node must deduplicate to same ID");
  assert.equal(res1.graphIds.githubRepoId, res2.graphIds.githubRepoId, "Shared GitHubRepo node must deduplicate to same ID");
  assert.equal(res1.graphIds.dtRepoId, res2.graphIds.dtRepoId, "Shared DtRepo node must deduplicate to same ID");
  assert.equal(res1.graphIds.commitId, res2.graphIds.commitId, "Shared GitCommit node must deduplicate to same ID");
  assert.deepEqual(res1.graphIds.licenseFileIds, res2.graphIds.licenseFileIds, "Shared LICENSE-MIT must deduplicate");

  const pack1 = assertValidGraphPack(res1.graphPack, { expectV2: true });
  const pack2 = assertValidGraphPack(res2.graphPack, { expectV2: true });
  const merged = mergeGraphPacks(pack1, pack2);
  const mergedVerified = assertValidGraphPack(merged, { expectV2: true });

  assert.equal(findNodesBySchema(mergedVerified.objects, "id.repo/v1", mergedVerified.blobs).length, 1);
  assert.equal(findNodesBySchema(mergedVerified.objects, "id.github-repo/v1", mergedVerified.blobs).length, 1);
  assert.equal(findNodesBySchema(mergedVerified.objects, "id.dt-repo/v1", mergedVerified.blobs).length, 1);
  assert.equal(findNodesBySchema(mergedVerified.objects, "id.git-commit/v1", mergedVerified.blobs).length, 1);
  assert.equal(
    findLinks(mergedVerified.objects, { from: res1.graphIds.repoId, to: res1.graphIds.githubRepoId, relation: "github-repo" }).length,
    1,
  );
  assert.equal(
    findLinks(mergedVerified.objects, { from: res1.graphIds.repoId, to: res1.graphIds.dtRepoId, relation: "dt-repo" }).length,
    1,
  );
  assert.equal(
    findLinks(mergedVerified.objects, { from: res1.graphIds.commitId, to: res1.graphIds.githubRepoId, relation: "in-repo" }).length,
    1,
  );
});

// ===========================================================================
// T3-03: F17 + F11 — Compile CHIP-8 or UXN source -> execute on Zig WASM core
// ===========================================================================
test("T3-03 (F17+F11) oracle: compiled UXN cartridge executes directly on uxn_core.wasm with Contract #3/#4", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);

  const compiled = await compileSource({
    targetKind: "cartridge",
    systemId: "uxn",
    files: { "beacon.tal": UXN_MINIMAL_SOURCE },
    entry: "beacon.tal",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(MIT_LICENSE_V1), spdxIds: ["MIT"] }],
  });
  assert.equal(compiled.ok, true, "UXN compileSource must succeed");
  assert.ok(compiled.artifactBytes.length > 0, "Compiled UXN ROM must be non-empty");

  const { adapter } = await loadAndVerifyWasmAdapter("uxn");
  const loadRes = await adapter.load(compiled.artifactBytes);
  assert.equal(loadRes?.ok, true, `UXN adapter.load failed: ${JSON.stringify(loadRes)}`);
  adapter.runFrame();
  const frame = adapter.getFrame();
  assert.ok(frame && frame.rgba instanceof Uint8Array, "runFrame/getFrame must produce RGBA framebuffer");
  assert.equal(typeof adapter.getDebugState, "function", "Contract #4 getDebugState required");
  assert.equal(typeof adapter.readMemory, "function", "Contract #4 readMemory required");
  const dbg = adapter.getDebugState();
  assert.ok(dbg && typeof dbg === "object", "getDebugState must return structured debug snapshot");
  const mem = adapter.readMemory(0, 16);
  assert.ok(mem instanceof Uint8Array && mem.length === 16, "readMemory(0, 16) must return 16 bytes");
});

// ===========================================================================
// T3-04: F17 + F14 — Compile PICO-8 source -> execute on pico8_core.wasm
// ===========================================================================
test("T3-04 (F17+F14) oracle: compiled PICO-8 cartridge executes directly on pico8_core.wasm and renders frames", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);

  const compiled = await compileSource({
    targetKind: "cartridge",
    systemId: "pico8",
    files: { "demo.p8": PICO8_MINIMAL_SOURCE },
    entry: "demo.p8",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(MIT_LICENSE_V1), spdxIds: ["MIT"] }],
  });
  assert.equal(compiled.ok, true, "PICO-8 compileSource must succeed");
  assert.ok(compiled.artifactBytes.length > 0, "Compiled PICO-8 cartridge must be non-empty");

  const { adapter } = await loadAndVerifyWasmAdapter("pico8");
  const loadRes = await adapter.load(compiled.artifactBytes);
  assert.equal(loadRes?.ok, true, `PICO-8 adapter.load failed: ${JSON.stringify(loadRes)}`);
  adapter.runFrame();
  const frame1 = adapter.getFrame();
  adapter.runFrame();
  const frame2 = adapter.getFrame();
  assert.ok(frame1 && frame1.rgba instanceof Uint8Array && frame1.rgba.length > 0, "PICO-8 frame1 must have RGBA pixels");
  assert.ok(frame2 && frame2.rgba instanceof Uint8Array && frame2.rgba.length === frame1.rgba.length);
  const dbg = adapter.getDebugState();
  assert.ok(dbg && typeof dbg === "object", "PICO-8 adapter must expose Contract #4 debug state");
});

// ===========================================================================
// T3-05: F17 + F5 — Live compile -> publish out-of-repo -> atomic Warehouse cabinet
// ===========================================================================
test("T3-05 (F17+F5) oracle: compiling and publishing a cartridge via /try/store/api atomically creates a Warehouse cabinet with VM accent", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const { getFamilyAccentColor } = await loadContractModule("super/warehouse-placement.mjs", [
    "getFamilyAccentColor",
  ]);

  const compiled = await compileSource({
    targetKind: "cartridge",
    systemId: "tic80",
    files: { "main.lua": TIC80_MINIMAL_SOURCE },
    entry: "main.lua",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(MIT_LICENSE_V1), spdxIds: ["MIT"] }],
  });
  assert.equal(compiled.ok, true, "TIC-80 compileSource must succeed");

  const db = createMockCatalogDb();
  try {
    const actor = makeActor({ id: USER_ID });
    const req = makeStoreRequest("publish", {
      filename: "tic-demo.tic",
      base64: Buffer.from(compiled.artifactBytes).toString("base64"),
      listing: makeCartridgePublishListing(USER_ID, "tic80", "TIC Live Demo", compiled.artifactSha256),
    });

    const res = await storeResponse(req, db, actor);
    assert.equal(res.status, 200, `Publish failed with status ${res.status}`);
    const body = await res.json();
    assert.ok(body.id, "Publish response must return app id");

    const placement = queryCabinetPlacement(db, body.id);
    assert.ok(placement, "Catalog.publish() must atomically insert a row into cabinet_placements");
    assert.equal(placement.origin, "web", "Out-of-repo publish must record origin 'web'");
    assert.equal(placement.vm_family ?? placement.vmFamily, "tic80", "Cartridge placement must record vmFamily 'tic80'");

    const expectedAccent = getFamilyAccentColor({ kind: "cartridge", vmFamily: "tic80", origin: "web" });
    assert.equal(
      placement.family_accent ?? placement.familyAccent,
      expectedAccent,
      "Cabinet family accent must match getFamilyAccentColor for tic80",
    );

    const history = queryCabinetHistory(db, body.id);
    assert.equal(history.length, 1, "Initial publish must record exactly 1 cabinet_location_history entry");
    assert.equal(history[0].reason, "auto");
  } finally {
    db.close();
  }
});

// ===========================================================================
// T3-06: F5 + F2 + F7 — Two VM families: accents, attraction/repulsion, tube rendering
// ===========================================================================
test("T3-06 (F5+F2+F7) oracle: pico8 vs uxn cartridges have distinct accents, cluster by VM family, and render in tube.mjs with offsets", async () => {
  const placementMod = await loadContractModule("super/warehouse-placement.mjs", [
    "createPlacementState",
    "placeNextCabinet",
    "getFamilyAccentColor",
  ]);
  const tubeMod = await loadContractModule("super/tube.mjs", ["drawWarehouseItem"]);

  const picoAccent = placementMod.getFamilyAccentColor({ kind: "cartridge", vmFamily: "pico8", origin: "web" });
  const uxnAccent = placementMod.getFamilyAccentColor({ kind: "cartridge", vmFamily: "uxn", origin: "web" });
  assert.equal(typeof picoAccent, "string");
  assert.equal(typeof uxnAccent, "string");
  assert.notEqual(picoAccent, uxnAccent, "Different VM families (pico8 vs uxn) must have distinct family accent colors");

  // Place 8 pico8 and 8 uxn cartridges to verify same-family cohesion vs cross-family separation
  let state = placementMod.createPlacementState({ seed: "t3-06-vm-families" });
  const picoPositions = [];
  const uxnPositions = [];
  for (let i = 0; i < 8; i++) {
    const p1 = placementMod.placeNextCabinet(state, {
      id: `pico8-cart-${i}`,
      kind: "cartridge",
      vmFamily: "pico8",
      origin: "web",
      seed: `pico8-cart-${i}`,
    });
    state = p1.state;
    picoPositions.push(p1.placement);

    const p2 = placementMod.placeNextCabinet(state, {
      id: `uxn-cart-${i}`,
      kind: "cartridge",
      vmFamily: "uxn",
      origin: "web",
      seed: `uxn-cart-${i}`,
    });
    state = p2.state;
    uxnPositions.push(p2.placement);
  }

  // Compute centroids of both families — cross-VM repulsion + same-VM attraction should separate centroids
  const centroid = (arr) => ({
    x: arr.reduce((s, p) => s + p.worldPos.x, 0) / arr.length,
    y: arr.reduce((s, p) => s + p.worldPos.y, 0) / arr.length,
  });
  const cPico = centroid(picoPositions);
  const cUxn = centroid(uxnPositions);
  const centroidDist = Math.hypot(cPico.x - cUxn.x, cPico.y - cUxn.y);
  assert.ok(centroidDist > 0, "pico8 and uxn family centroids must be distinct");

  // Render both with persisted offsets & accents via tube.mjs on FakeDom canvas
  const dom = createFakeDom();
  try {
    const canvas = dom.document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    const samplePico = {
      ...picoPositions[0],
      title: "PICO Demo",
      slotOffset: { dx: 12, dy: -8 },
      familyAccent: picoAccent,
    };
    const sampleUxn = {
      ...uxnPositions[0],
      title: "UXN Demo",
      slotOffset: { dx: -10, dy: 6 },
      familyAccent: uxnAccent,
    };
    // drawWarehouseItem must accept persisted placement records without throwing and issue Canvas ops
    tubeMod.drawWarehouseItem(ctx, samplePico, 0, 0, 1);
    const opsAfterFirst = ctx.ops.length;
    assert.ok(opsAfterFirst > 0, "drawWarehouseItem must emit Canvas 2D draw calls for pico8 cabinet");
    tubeMod.drawWarehouseItem(ctx, sampleUxn, 0, 0, 1);
    assert.ok(ctx.ops.length > opsAfterFirst, "drawWarehouseItem must emit Canvas 2D draw calls for uxn cabinet");
  } finally {
    dom.restore();
  }
});

// ===========================================================================
// T3-07: F5 + F6 — Out-of-repo app stays put across v2 update, +5 apps, & hide
// ===========================================================================
test("T3-07 (F5+F6) oracle: first cabinet slot & worldPos never move across v2 update, 5 new apps, and hiding another app", async () => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  try {
    const actor = makeActor({ id: USER_ID });
    const admin = makeActor({ id: ADMIN_ID, admin: true });
    const dummyWasm = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]).toString("base64");

    // 1. Publish initial app A (v1.0.0)
    const pubA1 = await storeResponse(
      makeStoreRequest("publish", {
        filename: "app-a.wasm",
        base64: dummyWasm,
        listing: makeAppPublishListing(USER_ID, "Anchor App A", { version: "1.0.0" }),
      }),
      db,
      actor,
    );
    assert.equal(pubA1.status, 200);
    const { id: appAId } = await pubA1.json();
    const initialA = queryCabinetPlacement(db, appAId);
    assert.ok(initialA, "Anchor App A must have a persisted cabinet placement");

    // 2. Publish v2.0.0 update for App A
    const pubA2 = await storeResponse(
      makeStoreRequest("publish", {
        id: appAId,
        filename: "app-a-v2.wasm",
        base64: dummyWasm,
        listing: makeAppPublishListing(USER_ID, "Anchor App A", { version: "2.0.0" }),
      }),
      db,
      actor,
    );
    assert.equal(pubA2.status, 200);

    // 3. Publish 5 other apps
    const otherIds = [];
    for (let i = 1; i <= 5; i++) {
      const r = await storeResponse(
        makeStoreRequest("publish", {
          filename: `other-${i}.wasm`,
          base64: dummyWasm,
          listing: makeAppPublishListing(USER_ID, `Neighbor App ${i}`),
        }),
        db,
        actor,
      );
      assert.equal(r.status, 200);
      otherIds.push((await r.json()).id);
    }

    // 4. Hide one of the other apps as admin
    const hideRes = await storeResponse(
      makeStoreRequest("hide", { id: otherIds[0], hidden: true }),
      db,
      admin,
    );
    assert.equal(hideRes.status, 200);

    // 5. Verify Anchor App A never moved and has zero spurious history moves
    const finalA = queryCabinetPlacement(db, appAId);
    assert.deepEqual(
      {
        slot_x: finalA.slot_x,
        slot_y: finalA.slot_y,
        slot_index: finalA.slot_index,
        world_x: finalA.world_x,
        world_y: finalA.world_y,
      },
      {
        slot_x: initialA.slot_x,
        slot_y: initialA.slot_y,
        slot_index: initialA.slot_index,
        world_x: initialA.world_x,
        world_y: initialA.world_y,
      },
      "Anchor App A must keep its exact first slot and worldPos across churn",
    );

    const historyA = queryCabinetHistory(db, appAId);
    assert.equal(historyA.length, 1, "Anchor App A must have zero spurious location history moves");
  } finally {
    db.close();
  }
});

// ===========================================================================
// T3-08: F6 + F8 — Auto-place -> admin pickup & off-slot drop -> sync registration
// ===========================================================================
test("T3-08 (F6+F8) oracle: off-slot admin pickup/drop preserves original slot, and syncCabinetRegistration assigns closest unselected slot preserving worldPos bit-for-bit", async () => {
  const placementMod = await loadContractModule("super/warehouse-placement.mjs", [
    "createPlacementState",
    "placeNextCabinet",
    "moveCabinetManual",
    "syncCabinetRegistration",
  ]);

  let state = placementMod.createPlacementState({ seed: "t3-08-pickup-sync" });
  const placed = [];
  for (let i = 0; i < 6; i++) {
    const res = placementMod.placeNextCabinet(state, {
      id: `cab-${i}`,
      kind: "roc",
      origin: "repo",
      seed: `cab-${i}`,
    });
    state = res.state;
    placed.push(res.placement);
  }

  const target = placed[0];
  const origSlot = structuredClone(target.slot);

  // Admin picks up target and drops it at an open off-slot physical coordinate far from original slot
  const droppedPos = { x: target.worldPos.x + 173.25, y: target.worldPos.y + 91.5 };
  const moveRes = placementMod.moveCabinetManual(state, target.id, {
    worldPos: droppedPos,
    actor: ADMIN_ID,
    reason: "admin-pickup-drop",
    timestamp: 1735350000000,
  });

  assert.deepEqual(
    moveRes.placement.slot,
    origSlot,
    "Off-slot admin pickup/drop must preserve original slot until syncCabinetRegistration",
  );
  assert.equal(moveRes.placement.worldPos.x, droppedPos.x, "worldPos.x must match dropped coordinate");
  assert.equal(moveRes.placement.worldPos.y, droppedPos.y, "worldPos.y must match dropped coordinate");
  assert.equal(moveRes.historyEntry.reason, "admin-pickup-drop");

  // Admin triggers Sync Registration
  const syncRes = placementMod.syncCabinetRegistration(moveRes.state ?? state, target.id, {
    actor: ADMIN_ID,
    timestamp: 1735350005000,
  });

  assert.equal(syncRes.historyEntry.reason, "sync-registration");
  assert.equal(
    syncRes.placement.worldPos.x,
    droppedPos.x,
    "syncCabinetRegistration must preserve worldPos.x bit-for-bit",
  );
  assert.equal(
    syncRes.placement.worldPos.y,
    droppedPos.y,
    "syncCabinetRegistration must preserve worldPos.y bit-for-bit",
  );

  // Verify assigned slot is not colliding with any other placed cabinet's slot
  const otherSlotKeys = new Set(
    placed.slice(1).map((p) => `${p.slot.x},${p.slot.y},${p.slot.slotIndex}`),
  );
  const syncedSlotKey = `${syncRes.placement.slot.x},${syncRes.placement.slot.y},${syncRes.placement.slot.slotIndex}`;
  assert.ok(!otherSlotKeys.has(syncedSlotKey), "Synced slot must be an unselected slot");
});

// ===========================================================================
// T3-09: F8 + F9 — Website admin auth moves cabinet, syncs, & updates Arcade lineup
// ===========================================================================
test("T3-09 (F8+F9) oracle: root admin /try/store/api mutations succeed & invalidate cache while non-admin/guest/API-token are rejected 403", async () => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  try {
    const user = makeActor({ id: USER_ID, admin: false });
    const guest = makeActor({ id: "u-" + "0".repeat(64), admin: false, guest: true });
    const apiTokenActor = makeActor({ id: ADMIN_ID, admin: false, apiToken: "tok_123", scopes: ["publish"] });
    const rootAdmin = makeActor({ id: ADMIN_ID, admin: true });
    const dummyWasm = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]).toString("base64");

    const pub = await storeResponse(
      makeStoreRequest("publish", {
        filename: "arcade-cand.wasm",
        base64: dummyWasm,
        listing: makeAppPublishListing(USER_ID, "Arcade Candidate"),
      }),
      db,
      user,
    );
    assert.equal(pub.status, 200);
    const { id: appId } = await pub.json();

    // Non-admin, guest, and API-token actors must all be rejected with 403 on admin cabinet move & arcade lineup
    for (const unauthorized of [user, guest, apiTokenActor]) {
      const moveDeny = await storeResponse(
        makeStoreRequest("cabinet_move", { id: appId, worldPos: { x: 250, y: 120 } }),
        db,
        unauthorized,
      );
      assert.equal(moveDeny.status, 403, `Expected 403 for unauthorized actor ${unauthorized.id} on cabinet_move`);

      const arcadeDeny = await storeResponse(
        makeStoreRequest("arcade_layout", { slots: [appId] }),
        db,
        unauthorized,
      );
      assert.equal(arcadeDeny.status, 403, `Expected 403 for unauthorized actor ${unauthorized.id} on arcade_layout`);
    }

    // Root admin moves cabinet and syncs registration
    const moveOk = await storeResponse(
      makeStoreRequest("cabinet_move", { id: appId, worldPos: { x: 250.5, y: 120.25 } }),
      db,
      rootAdmin,
    );
    assert.equal(moveOk.status, 200, "Root admin cabinet_move must succeed");

    const syncOk = await storeResponse(
      makeStoreRequest("cabinet_sync", { id: appId }),
      db,
      rootAdmin,
    );
    assert.equal(syncOk.status, 200, "Root admin cabinet_sync must succeed");

    // Root admin updates 24-slot Arcade room lineup
    const arcadeOk = await storeResponse(
      makeStoreRequest("arcade_layout", { slots: [appId] }),
      db,
      rootAdmin,
    );
    assert.equal(arcadeOk.status, 200, "Root admin arcade_layout must succeed");

    // Public GET catalog reflects updated state immediately (cache invalidated)
    const catRes = await storeResponse(makeGetStoreRequest({ includePlacements: "1" }), db, guest);
    assert.equal(catRes.status, 200);
    const catJson = await catRes.json();
    const lineup = catJson.arcadeLineup ?? catJson.arcadeSlots ?? [];
    assert.ok(lineup.includes(appId), "Public catalog must immediately reflect updated Arcade lineup");
  } finally {
    db.close();
  }
});

// ===========================================================================
// T3-10: F1 + F3 + F4 — Reroll + 2-cycle shuffle -> computeClusterOverlay -> Simulator
// ===========================================================================
test("T3-10 (F1+F3+F4) oracle: rerollAllCabinets + 2-cycle shuffleWarehouse feeds computeClusterOverlay matching Simulator rendering", async () => {
  const placementMod = await loadContractModule("super/warehouse-placement.mjs", [
    "rerollAllCabinets",
    "shuffleWarehouse",
    "computeClusterOverlay",
  ]);
  const simEntry = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(simEntry);

  const cabinets = [];
  for (let i = 0; i < 36; i++) {
    const isCart = i % 3 === 0;
    cabinets.push({
      id: `sim-cab-${i}`,
      kind: isCart ? "cartridge" : i % 3 === 1 ? "roc" : "custom-wasm",
      vmFamily: isCart ? (i % 6 === 0 ? "pico8" : "chip8") : null,
      origin: i % 4 === 0 ? "web" : "repo",
      seed: `sim-cab-${i}`,
    });
  }

  const rerolled = placementMod.rerollAllCabinets(cabinets, { seed: "t3-10-reroll" });
  assert.equal(rerolled.placements.length, 36);
  const shuffled = placementMod.shuffleWarehouse(rerolled.state, {
    mode: "nudge",
    cycles: 2,
    seed: "t3-10-shuffle",
  });
  assert.equal(shuffled.placements.length, 36);
  assert.ok(shuffled.history.length >= 36, "2-cycle shuffle must record history entries");

  const overlay = placementMod.computeClusterOverlay(shuffled.state);
  assert.ok(Array.isArray(overlay.clusters) && overlay.clusters.length > 0, "computeClusterOverlay must return clusters");
  assert.ok(overlay.epicenters && typeof overlay.epicenters === "object", "computeClusterOverlay must return epicenters");
  assert.ok(overlay.edgeCurves && typeof overlay.edgeCurves === "object", "computeClusterOverlay must return edgeCurves");

  // Verify warehouse-sim controller & Canvas 2D renderer work via discovered entrypoint
  const dom = createFakeDom();
  try {
    const canvas = dom.document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    const factory = simMod.createSimController ?? simMod.createSimulator ?? simMod.createWarehouseSimulator;
    assert.equal(typeof factory, "function", `${simEntry} must export createSimController / createSimulator`);
    const ctrl = factory({ seed: "t3-10-sim" });
    ctrl.step(12);
    const snap = ctrl.runShuffle({ mode: "nudge", cycles: 2, seed: "t3-10-sim-shuffle" });
    assert.equal(snap.placements.length, 12, "Simulator controller must hold 12 stepped placements");
    assert.ok(Array.isArray(snap.overlay?.clusters) && snap.overlay.clusters.length > 0, "Simulator snapshot must expose cluster overlay");
    if (typeof simMod.renderWarehouseMap === "function") {
      simMod.renderWarehouseMap(ctx, { ...snap, placements: shuffled.placements, overlay }, { width: 800, height: 600 });
    } else if (typeof ctrl.render === "function") {
      ctrl.render(ctx);
    } else {
      assert.fail(`${simEntry} must provide renderWarehouseMap or controller.render()`);
    }
    assert.ok(ctx.ops.length > 0, "Simulator render must draw dots/curves on Canvas 2D");
  } finally {
    dom.restore();
  }
});

// ===========================================================================
// T3-11: F2 + F11 — VM host lands as roc (vmFamily: null) while cartridges run on chip8_core.wasm
// ===========================================================================
test("T3-11 (F2+F11) oracle: VM host cabinet classifies as roc (vmFamily: null) while CHIP-8 cartridges cluster by vmFamily and run on chip8_core.wasm", async () => {
  const placementMod = await loadContractModule("super/warehouse-placement.mjs", [
    "createPlacementState",
    "placeNextCabinet",
    "getFamilyAccentColor",
  ]);

  let state = placementMod.createPlacementState({ seed: "t3-11-vm-host" });
  const hostRes = placementMod.placeNextCabinet(state, {
    id: "chip8-host-app",
    kind: "roc",
    vmFamily: null,
    origin: "repo",
    isVmHost: true,
    title: "CHIP-8 Console",
    seed: "chip8-host-app",
  });
  state = hostRes.state;
  assert.equal(hostRes.placement.kind, "roc", "VM host must land as kind 'roc'");
  assert.equal(hostRes.placement.vmFamily, null, "VM host must have vmFamily === null");

  const cartRes = placementMod.placeNextCabinet(state, {
    id: "chip8-cart-smoke",
    kind: "cartridge",
    vmFamily: "chip8",
    origin: "web",
    title: "CHIP-8 Smoke Cart",
    seed: "chip8-cart-smoke",
  });
  assert.equal(cartRes.placement.kind, "cartridge");
  assert.equal(cartRes.placement.vmFamily, "chip8");
  assert.notEqual(
    hostRes.placement.familyAccent,
    cartRes.placement.familyAccent,
    "VM host (roc) and CHIP-8 cartridge must have distinct family accent colors",
  );

  // Execute CHIP-8 positive fixture on chip8_core.wasm
  const { adapter } = await loadAndVerifyWasmAdapter("chip8");
  const rom = loadFixtureBytes("chip8/base_smoke.ch8");
  const loadRes = await adapter.load(rom);
  assert.equal(loadRes?.ok, true, `CHIP-8 adapter.load failed: ${JSON.stringify(loadRes)}`);
  adapter.runFrame();
  const frame = adapter.getFrame();
  assert.ok(frame && frame.rgba instanceof Uint8Array && frame.rgba.length > 0);
});

// ===========================================================================
// T3-12: F10 + F12 — Fixed Genesis .md fixture + Contract #3/#4 + determinism parity
// ===========================================================================
test("T3-12 (F10+F12) oracle: fixed genesis/homebrew.md runs cleanly on genesis_core.wasm with Contract #3/#4 & deterministic frame parity", async () => {
  const { adapter, coreWasmBytes, mod } = await loadAndVerifyWasmAdapter("genesis");
  const rom = loadFixtureBytes("genesis/homebrew.md");
  // Verify binary .md fixture was not LF-corrupted by git text normalization
  assert.ok(rom.length >= 0x200, "genesis/homebrew.md must be a valid binary Genesis ROM (>= 512 bytes)");

  assertAdapterContract(adapter);

  // Run two independent instances to prove bit-exact determinism
  const a1 = mod.createAdapter({ coreWasmBytes });
  const a2 = mod.createAdapter({ coreWasmBytes });
  const l1 = await a1.load(rom);
  const l2 = await a2.load(rom);
  assert.equal(l1?.ok, true, `Genesis a1.load failed: ${JSON.stringify(l1)}`);
  assert.equal(l2?.ok, true, `Genesis a2.load failed: ${JSON.stringify(l2)}`);
  let f1, f2;
  for (let i = 0; i < 5; i++) {
    a1.runFrame();
    a2.runFrame();
    f1 = a1.getFrame();
    f2 = a2.getFrame();
  }
  assert.deepEqual(f1.rgba, f2.rgba, "Genesis core must produce bit-identical RGBA frames across runs");

  // Contract #4 debug inspection
  const dbg = a1.getDebugState();
  assert.ok(dbg && typeof dbg === "object", "Genesis adapter must return debug state");
  const mem = a1.readMemory(0, 32);
  assert.ok(mem instanceof Uint8Array && mem.length === 32);
  const vram = a1.getVramSnapshot();
  assert.ok(vram && typeof vram === "object", "Genesis adapter must return VRAM snapshot");
});

// ===========================================================================
// T3-13: F11 + F13 + F14 — Cross-wave ABI uniformity (Wave 1, Wave 2, Wave 3)
// ===========================================================================
test("T3-13 (F11+F13+F14) oracle: Wave 1 (uxn), Wave 2 (lowres-nx), and Wave 3 (pico8) satisfy identical WASM ABI & Contract #4", async () => {
  const crossWave = [
    { systemId: "uxn", fixture: "uxn/beacon.rom" },
    { systemId: "lowres-nx", fixture: "lowres-nx/starbox.nx" },
    { systemId: "pico8", fixture: "pico8/beacon.p8" },
  ];

  for (const { systemId, fixture } of crossWave) {
    const { adapter, inspection } = await loadAndVerifyWasmAdapter(systemId);
    assert.equal(inspection.abiVersion, 1);
    assert.equal(inspection.imports.length, 0);
    assert.ok(inspection.exports.includes("memory"), `${systemId} must export linear memory`);
    assert.ok(inspection.exports.includes("plaza_abi_version"), `${systemId} must export plaza_abi_version`);

    const rom = loadFixtureBytes(fixture);
    const loadRes = await adapter.load(rom);
    assert.equal(loadRes?.ok, true, `${systemId} adapter.load failed: ${JSON.stringify(loadRes)}`);
    adapter.runFrame();
    const frame = adapter.getFrame();
    assert.ok(frame && frame.rgba instanceof Uint8Array && frame.rgba.length > 0, `${systemId} runFrame/getFrame must emit RGBA`);
    assert.equal(typeof adapter.getDebugState, "function", `${systemId} must implement Contract #4 getDebugState`);
    assert.equal(typeof adapter.readMemory, "function", `${systemId} must implement Contract #4 readMemory`);
    assert.equal(typeof adapter.getVramSnapshot, "function", `${systemId} must implement Contract #4 getVramSnapshot`);
    assert.ok(adapter.getDebugState(), `${systemId} getDebugState() must be truthy`);
  }
});

// ===========================================================================
// T3-14: F15 + F16 + F5 — v1 -> v2 license & commit update preserves SpdxLicense & cabinet location
// ===========================================================================
test("T3-14 (F15+F16+F5) oracle: v1->v2 LICENSE-MIT & GitCommit update links both LicenseFiles to same SpdxLicense while cabinet never moves", async () => {
  const provMod = await loadContractModule("src/provenance-graph.mjs", [
    "buildProvenanceGraph",
  ]);
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);

  const repo = {
    org: "developing-today",
    name: "code",
    githubUrl: "https://github.com/developing-today/code",
  };
  const g1 = provMod.buildProvenanceGraph({
    artifactId: "app-license-v1",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(MIT_LICENSE_V1), spdxIds: ["MIT"] }],
    repo,
    commit: { sha: COMMIT_A, url: `https://github.com/developing-today/code/commit/${COMMIT_A}` },
  });
  const g2 = provMod.buildProvenanceGraph({
    artifactId: "app-license-v2",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(MIT_LICENSE_V2), spdxIds: ["MIT"] }],
    repo,
    commit: { sha: COMMIT_B, url: `https://github.com/developing-today/code/commit/${COMMIT_B}` },
  });

  const p1 = assertValidGraphPack(g1.graphPack ?? g1, { expectV2: true });
  const p2 = assertValidGraphPack(g2.graphPack ?? g2, { expectV2: true });
  const merged = assertValidGraphPack(mergeGraphPacks(p1, p2), { expectV2: true });

  const spdxNodes = findNodesBySchema(merged.objects, "id.spdx-license/v1", merged.blobs);
  assert.equal(spdxNodes.length, 1, "Both releases must share exactly 1 SpdxLicense(MIT) node");
  const spdxId = spdxNodes[0][0];

  const licFiles = findNodesByLabel(merged.objects, "id.license-file/v1");
  assert.equal(licFiles.length, 2, "Old and updated LICENSE-MIT must produce 2 distinct LicenseFile hashes");
  for (const [lfId] of licFiles) {
    assert.equal(
      findLinks(merged.objects, { from: lfId, to: spdxId, relation: "spdx-license" }).length,
      1,
      `LicenseFile ${lfId} must link to shared SpdxLicense(MIT)`,
    );
  }

  const ghRepos = findNodesBySchema(merged.objects, "id.github-repo/v1", merged.blobs);
  const commits = findNodesBySchema(merged.objects, "id.git-commit/v1", merged.blobs);
  assert.equal(ghRepos.length, 1, "Both commits must share 1 GitHubRepo node");
  assert.equal(commits.length, 2, "v1 and v2 must have 2 distinct GitCommit nodes");
  for (const [cId] of commits) {
    assert.equal(
      findLinks(merged.objects, { from: cId, to: ghRepos[0][0], relation: "in-repo" }).length,
      1,
    );
  }

  // Also verify cabinet location stability across v1 -> v2 publish in Catalog DO
  const db = createMockCatalogDb();
  try {
    const actor = makeActor({ id: USER_ID });
    const dummyWasm = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]).toString("base64");
    const r1 = await storeResponse(
      makeStoreRequest("publish", {
        filename: "prov-app.wasm",
        base64: dummyWasm,
        listing: makeAppPublishListing(USER_ID, "Prov App", { version: "1.0.0" }),
      }),
      db,
      actor,
    );
    assert.equal(r1.status, 200);
    const { id } = await r1.json();
    const pos1 = queryCabinetPlacement(db, id);

    const r2 = await storeResponse(
      makeStoreRequest("publish", {
        id,
        filename: "prov-app-v2.wasm",
        base64: dummyWasm,
        listing: makeAppPublishListing(USER_ID, "Prov App", { version: "2.0.0" }),
      }),
      db,
      actor,
    );
    assert.equal(r2.status, 200);
    const pos2 = queryCabinetPlacement(db, id);
    assert.equal(pos2.world_x, pos1.world_x, "Cabinet world_x must not move on v2 release");
    assert.equal(pos2.world_y, pos1.world_y, "Cabinet world_y must not move on v2 release");
  } finally {
    db.close();
  }
});

// ===========================================================================
// T3-15: F17 + F15 (negative) — Forbidden SPDX fails closed & creates no cabinet
// ===========================================================================
test("T3-15 (F17+F15 negative) oracle: forbidden SPDX (CC-BY-NC-4.0 OR MIT) fails closed in compileSource and /try/store/api with zero cabinet created", async () => {
  const policyCheck = checkSpdxPolicy("CC-BY-NC-4.0 OR MIT");
  assert.equal(policyCheck.ok, false, "SPDX policy must reject CC-BY-NC-4.0 OR MIT");

  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);

  await assertCompileRejected(
    compileSource,
    {
      targetKind: "cartridge",
      systemId: "chip8",
      files: { "main.ch8.asm": CHIP8_MINIMAL_SOURCE },
      entry: "main.ch8.asm",
      spdxIds: ["CC-BY-NC-4.0 OR MIT"],
      licenseFiles: [{ filename: "LICENSE", bytes: utf8.encode("Non-commercial license") }],
    },
    "T3-15 forbidden SPDX",
  );

  const db = createMockCatalogDb();
  try {
    const actor = makeActor({ id: USER_ID });
    const dummyRom = Buffer.from([0x00, 0xe0, 0x12, 0x00]);
    const res = await storeResponse(
      makeStoreRequest("publish", {
        filename: "forbidden.ch8",
        base64: dummyRom.toString("base64"),
        listing: makeCartridgePublishListing(USER_ID, "chip8", "Forbidden Cart", sha256Hex(dummyRom), {
          spdx: "CC-BY-NC-4.0 OR MIT",
        }),
      }),
      db,
      actor,
    );
    assert.ok(res.status >= 400 && res.status < 500, `Expected 4xx rejection, got ${res.status}`);

    // Ensure zero cabinet_placements rows were created
    let count = 0;
    try {
      count = db.sql.exec("SELECT COUNT(*) AS n FROM cabinet_placements").one().n;
    } catch (err) {
      if (!/no such table/i.test(String(err?.message ?? err))) {
        throw err;
      }
      // Table may not even be initialized if publish failed before DB write — still 0 rows
      count = 0;
    }
    assert.equal(count, 0, "Rejected forbidden-license publish must create zero cabinet placements");
  } finally {
    db.close();
  }
});

// ===========================================================================
// T3-16: F1 + F2 + F3 — Repo vs web origin force differentiation & deterministic replay
// ===========================================================================
test("T3-16 (F1+F2+F3) oracle: repo vs web origin forces differentiate placement while remaining 100% deterministic from state+seed", async () => {
  const placementMod = await loadContractModule("super/warehouse-placement.mjs", [
    "createPlacementState",
    "placeNextCabinet",
  ]);

  const runSequence = (originForLast) => {
    let state = placementMod.createPlacementState({ seed: "t3-16-origin" });
    for (let i = 0; i < 15; i++) {
      state = placementMod.placeNextCabinet(state, {
        id: `base-roc-${i}`,
        kind: "roc",
        origin: "repo",
        seed: `base-roc-${i}`,
      }).state;
    }
    return placementMod.placeNextCabinet(state, {
      id: "probe-roc",
      kind: "roc",
      origin: originForLast,
      seed: "probe-roc-seed",
    });
  };

  const repoRun1 = runSequence("repo");
  const repoRun2 = runSequence("repo");
  const webRun = runSequence("web");

  // Determinism check
  assert.deepEqual(repoRun1.placement.slot, repoRun2.placement.slot, "Identical state + seed must yield identical slot");
  assert.deepEqual(repoRun1.placement.worldPos, repoRun2.placement.worldPos, "Identical state + seed must yield identical worldPos");

  // Telemetry & force model check
  assert.ok(repoRun1.placement.telemetry && typeof repoRun1.placement.telemetry === "object");
  assert.ok(webRun.placement.telemetry && typeof webRun.placement.telemetry === "object");
  assert.notDeepEqual(
    webRun.placement.telemetry.forces,
    repoRun1.placement.telemetry.forces,
    "Web-published cabinet must record distinct majority-edge force vector compared to repo-published cabinet",
  );
});
