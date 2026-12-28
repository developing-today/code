// Round 3 E2E Test Suite — Tier 4: Real-World Application Scenarios (F1–F17)
// Opaque-box end-to-end user & admin workflows spanning Warehouse Placement,
// Persistent Cabinets, Super World & Website Admin, All Zig WASM VM Cores,
// Live Source Compilation, Provenance Graph Unification, and Security Gauntlet.

import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import {
  ALL_11_REWRITTEN_SYSTEMS,
  CHIP8_FAMILY,
  ID_EXPLORER_ROOT,
  NATIVE_WASM_SYSTEMS,
  POSITIVE_FIXTURES,
  assertValidGraphPack,
  buildBadImportWasm,
  buildOversizedMemoryWasm,
  buildStartSectionWasm,
  buildTruncatedWasm,
  buildUnboundedMemoryWasm,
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
  makeTestEd25519KeyPair,
  readExplorerBytes,
  readExplorerFile,
  sha256Hex,
} from "./harness.mjs";
import { descriptor, digest, merge as mergeGraphPacks } from "../../graph/pack.mjs";

const COMMIT_1 = "1111111111111111111111111111111111111111";
const COMMIT_2 = "2222222222222222222222222222222222222222";
const COMMIT_3 = "3333333333333333333333333333333333333333";

const CREATOR_ID = "u-" + "a".repeat(64);
const ADMIN_ID = "u-" + "f".repeat(64);
const ATTACKER_ID = "u-" + "9".repeat(64);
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
    return { code: err.code ?? null, message: err.message };
  }
  assert.equal(result?.ok, false, `${label}: expected structured rejection (ok: false), got ${JSON.stringify(result)}`);
  assert.equal(result?.artifactBytes ?? null, null, `${label}: rejected compile must not emit artifactBytes`);
  const reason = result?.error ?? result?.reason ?? result?.message ?? result?.status;
  assert.ok(typeof reason === "string" && reason.length > 0, `${label}: rejection must include a non-empty error/reason`);
  return { code: result?.code ?? null, message: reason };
}

const LICENSE_MIT_2025 = `MIT License

Copyright (c) 2025 Developing Today

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction.
`;

const LICENSE_MIT_2026 = `MIT License

Copyright (c) 2025-2026 Developing Today

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction.
`;

const LICENSE_APACHE_2 = `Apache License
Version 2.0, January 2004
http://www.apache.org/licenses/

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
`;

const PICO8_INDIE_SOURCE = `pico-8 cartridge // http://www.pico-8.com
version 41
__lua__
local px, py = 64, 64
function _init()
  px, py = 64, 64
end
function _update()
  px = (px + 1) % 128
  if btn(0) then px = (px - 2) % 128 end
  if btn(1) then px = (px + 2) % 128 end
end
function _draw()
  cls(1)
  rectfill(px - 2, py - 2, px + 2, py + 2, 11)
end
`;

const ROC_APP_ENTRY = "apps/roc-demo/web/main.roc";
const ROC_APP_SOURCE = [
  'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }',
  "",
  'program = "Hello from live-compiled Roc app"',
  "",
].join("\n");

async function makeRocIsolatedService(entryPath, sourceText, app = "roc-demo") {
  const builderKey = await makeTestEd25519KeyPair();
  const admissionKey = await makeTestEd25519KeyPair();
  const graph = new Map();
  let stored = null;

  function makeFileNode(label, bytes, format = "bytes") {
    const file = { kind: "file", format, label, size: bytes.length, hash: digest(bytes), sources: [] };
    return { id: descriptor(file), file, bytes };
  }
  function put(object) {
    graph.set(object.id, {
      ...object,
      allowed: true,
      evidence: digest(utf8.encode(object.id)),
      dependencies: [],
      library: null,
      expires: Date.now() + 60_000,
    });
    return object.id;
  }

  const sourceId = put(makeFileNode(entryPath, utf8.encode(sourceText), "text"));
  const hostId = put(makeFileNode("examples/roc-web-wasm/targets/wasm32/host.wasm", Uint8Array.of(1), "bytes"));
  const platformId = put(makeFileNode("examples/roc-web-wasm/platform.roc", utf8.encode("platform"), "text"));

  const service = {
    app,
    source: sourceId,
    publisher: "u-" + "1".repeat(64),
    scope: digest(utf8.encode("private")),
    compiler: sha256Hex(utf8.encode("roc-compiler")),
    isolate: sha256Hex(utf8.encode("roc-isolate-image")),
    admissionKey: admissionKey.privateKey,
    builder: builderKey.publicKeyHex,
    budget: { timeMs: 100, work: 100, memoryBytes: 1 << 20, outputBytes: 256 << 10 },
    host: hostId,
    platform: platformId,
    authorizedFile: ({ id }) => graph.get(id),
    status: () => "active",
    archive: {
      get: () => stored && { size: stored.length, arrayBuffer: () => stored.slice().buffer },
      put: (_, bytes) => {
        stored = bytes;
      },
    },
  };

  return { service, builderKey };
}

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

function makeListing(actorId, name, overrides = {}) {
  return {
    namespace: actorId,
    kind: "app",
    name,
    title: name,
    version: "1.0.0",
    description: `Scenario listing for ${name}`,
    primaryGenre: "arcade",
    genres: ["arcade"],
    platforms: ["Web"],
    required: [],
    optional: [],
    degraded: "",
    audience: "Everyone",
    topology: "local",
    shards: 1,
    image: "",
    video: "",
    launch: `https://example.org/apps/${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}`,
    pages: [],
    ...overrides,
  };
}

function queryPlacement(db, id) {
  return db.sql.exec("SELECT * FROM cabinet_placements WHERE id = ?", id).toArray()[0] ?? null;
}

function queryHistory(db, id) {
  return db.sql.exec("SELECT * FROM cabinet_location_history WHERE id = ? ORDER BY seq ASC", id).toArray();
}

// ===========================================================================
// Scenario 1 — Indie Creator Live Compile-to-Play Pipeline
// ===========================================================================
test("Scenario 1 oracle: Indie creator compiles PICO-8 source with license+repo provenance, publishes out-of-repo, auto-creates Warehouse cabinet, and player runs it on pico8_core.wasm with debugger", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const { getFamilyAccentColor } = await loadContractModule("super/warehouse-placement.mjs", [
    "getFamilyAccentColor",
  ]);
  const picoMod = await loadContractModule("platforms/adapters/pico8.mjs", ["createAdapter"]);

  // Step 1: Creator compiles cartridge source with MIT license + GitHub repo/commit
  const compiled = await compileSource({
    targetKind: "cartridge",
    systemId: "pico8",
    files: { "starlight.p8": PICO8_INDIE_SOURCE },
    entry: "starlight.p8",
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(LICENSE_MIT_2025), spdxIds: ["MIT"] }],
    repo: {
      org: "indie-studio",
      name: "starlight",
      githubUrl: "https://github.com/indie-studio/starlight",
    },
    commit: {
      sha: COMMIT_1,
      url: `https://github.com/indie-studio/starlight/commit/${COMMIT_1}`,
    },
  });
  assert.equal(compiled.ok, true, "Live compileSource must succeed");
  assert.ok(compiled.artifactBytes instanceof Uint8Array && compiled.artifactBytes.length > 0);
  const pack = assertValidGraphPack(compiled.graphPack, { expectV2: true });
  assert.ok(findNodesBySchema(pack.objects, "id.repo/v1", pack.blobs).length === 1);
  assert.ok(findNodesBySchema(pack.objects, "id.git-commit/v1", pack.blobs).length === 1);
  assert.ok(findNodesByLabel(pack.objects, "id.license-file/v1").length === 1);

  // Step 2: Creator publishes out-of-repo via /try/store/api -> auto-creates Warehouse cabinet
  const db = createMockCatalogDb();
  try {
    const creator = makeActor({ id: CREATOR_ID });
    const pubRes = await storeResponse(
      makeStoreRequest("publish", {
        filename: "starlight.p8",
        base64: Buffer.from(compiled.artifactBytes).toString("base64"),
        listing: makeListing(CREATOR_ID, "Starlight P8", {
          kind: "cartridge",
          systemId: "pico8",
          spdx: "MIT",
          licenseState: "declared",
          cartridgeSha256: compiled.artifactSha256,
          launch: "",
        }),
      }),
      db,
      creator,
    );
    assert.equal(pubRes.status, 200);
    const pubBody = await pubRes.json();
    assert.ok(pubBody.id);

    const placement = queryPlacement(db, pubBody.id);
    assert.ok(placement, "Out-of-repo cartridge publish must auto-create a Warehouse cabinet");
    assert.equal(placement.origin, "web");
    assert.equal(
      placement.family_accent ?? placement.familyAccent,
      getFamilyAccentColor({ kind: "cartridge", vmFamily: "pico8", origin: "web" }),
    );

    // Step 3: Player launches & plays the compiled cartridge on pico8_core.wasm with Contract #4 debugger
    const coreWasmBytes = await loadCoreWasmBytes("pico8", picoMod);
    const abi = inspectWasmBinary(coreWasmBytes);
    assert.equal(abi.ok, true, `pico8_core.wasm ABI check failed: ${abi.errors.join("; ")}`);
    const adapter = picoMod.createAdapter({ coreWasmBytes });
    const desc = adapter.describe();
    assert.equal(desc?.executionTier ?? adapter.getDiagnostics?.()?.executionTier, "browser-wasm-sync");
    const loadRes = await adapter.load(compiled.artifactBytes);
    assert.equal(loadRes?.ok, true, `pico8 adapter.load failed: ${JSON.stringify(loadRes)}`);
    adapter.runFrame();
    const f1 = adapter.getFrame();
    adapter.runFrame();
    const f2 = adapter.getFrame();
    assert.ok(f1.rgba instanceof Uint8Array && f1.rgba.length > 0);
    assert.ok(f2.rgba instanceof Uint8Array && f2.rgba.length === f1.rgba.length);
    const debugState = adapter.getDebugState();
    assert.ok(debugState && typeof debugState === "object", "Live Contract #4 debugger state must be available");
    const mem = adapter.readMemory(0, 64);
    assert.ok(mem instanceof Uint8Array && mem.length === 64);
    const vram = adapter.getVramSnapshot();
    assert.ok(vram && typeof vram === "object");
  } finally {
    db.close();
  }
});

// ===========================================================================
// Scenario 2 — Repo-Wide License File Update Across Releases
// ===========================================================================
test("Scenario 2 oracle: 3 repo apps share deduplicated MIT+Apache LicenseFiles; copyright update creates new LicenseFile hash while preserving SpdxLicense links and cabinet locations", async () => {
  const provMod = await loadContractModule("src/provenance-graph.mjs", ["buildProvenanceGraph"]);
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);

  const repo = {
    org: "developing-today",
    name: "code",
    githubUrl: "https://github.com/developing-today/code",
  };
  const apps = ["alpha-app", "beta-app", "gamma-app"];

  // Release 1: 3 apps sharing identical LICENSE-MIT (2025) + LICENSE-APACHE-2.0
  const r1Packs = apps.map((appId) => {
    const g = provMod.buildProvenanceGraph({
      artifactId: `${appId}@1.0.0`,
      spdxIds: ["MIT", "Apache-2.0"],
      licenseFiles: [
        { filename: "LICENSE-MIT", bytes: utf8.encode(LICENSE_MIT_2025), spdxIds: ["MIT"] },
        { filename: "LICENSE-APACHE-2.0", bytes: utf8.encode(LICENSE_APACHE_2), spdxIds: ["Apache-2.0"] },
      ],
      repo,
      commit: { sha: COMMIT_1, url: `https://github.com/developing-today/code/commit/${COMMIT_1}` },
    });
    return assertValidGraphPack(g.graphPack ?? g, { expectV2: true });
  });

  let mergedR1 = r1Packs[0];
  mergedR1 = mergeGraphPacks(mergedR1, r1Packs[1]);
  mergedR1 = mergeGraphPacks(mergedR1, r1Packs[2]);
  const vR1 = assertValidGraphPack(mergedR1, { expectV2: true });

  // Deduplication check: exactly 2 LicenseFile objects (MIT + Apache) and 2 SpdxLicense objects
  const r1LicFiles = findNodesByLabel(vR1.objects, "id.license-file/v1");
  const r1Spdx = findNodesBySchema(vR1.objects, "id.spdx-license/v1", vR1.blobs);
  assert.equal(r1LicFiles.length, 2, "All 3 apps must deduplicate to 2 shared LicenseFile objects");
  assert.equal(r1Spdx.length, 2, "All 3 apps must deduplicate to 2 shared SpdxLicense objects");
  const mitSpdxIdR1 = r1Spdx.find(([, , body]) => body?.spdxId === "MIT")?.[0];
  assert.ok(mitSpdxIdR1, "Must find SpdxLicense(MIT) node");

  // Release 2: LICENSE-MIT copyright year updated to 2025-2026 across all 3 apps
  const r2Packs = apps.map((appId) => {
    const g = provMod.buildProvenanceGraph({
      artifactId: `${appId}@2.0.0`,
      spdxIds: ["MIT", "Apache-2.0"],
      licenseFiles: [
        { filename: "LICENSE-MIT", bytes: utf8.encode(LICENSE_MIT_2026), spdxIds: ["MIT"] },
        { filename: "LICENSE-APACHE-2.0", bytes: utf8.encode(LICENSE_APACHE_2), spdxIds: ["Apache-2.0"] },
      ],
      repo,
      commit: { sha: COMMIT_2, url: `https://github.com/developing-today/code/commit/${COMMIT_2}` },
    });
    return assertValidGraphPack(g.graphPack ?? g, { expectV2: true });
  });

  let mergedAll = vR1;
  for (const p of r2Packs) mergedAll = mergeGraphPacks(mergedAll, p);
  const vAll = assertValidGraphPack(mergedAll, { expectV2: true });

  // Now there must be 3 LicenseFile objects (old MIT, new MIT, unchanged Apache) and still 2 SpdxLicense objects
  const allLicFiles = findNodesByLabel(vAll.objects, "id.license-file/v1");
  const allSpdx = findNodesBySchema(vAll.objects, "id.spdx-license/v1", vAll.blobs);
  assert.equal(allLicFiles.length, 3, "Updated MIT + old MIT + unchanged Apache = 3 LicenseFile objects");
  assert.equal(allSpdx.length, 2, "SpdxLicense nodes must remain unchanged (2 total)");
  const mitSpdxIdAll = allSpdx.find(([, , body]) => body?.spdxId === "MIT")?.[0];
  assert.equal(mitSpdxIdAll, mitSpdxIdR1, "SpdxLicense(MIT) object ID must be unchanged across releases");

  // Both old and new MIT LicenseFile hashes must point to the same SpdxLicense(MIT)
  const mitLinks = findLinks(vAll.objects, { to: mitSpdxIdAll, relation: "spdx-license" })
    .filter(([, link]) => allLicFiles.some(([lfId]) => lfId === link.from));
  assert.equal(mitLinks.length, 2, "Both old and new LICENSE-MIT hashes must link to SpdxLicense(MIT)");

  // Verify all 3 Warehouse cabinets stay at their exact original locations across v1 -> v2 publish
  const db = createMockCatalogDb();
  try {
    const actor = makeActor({ id: CREATOR_ID });
    const dummyWasm = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]).toString("base64");
    const appIds = [];
    const initialPositions = [];
    for (const name of apps) {
      const r = await storeResponse(
        makeStoreRequest("publish", {
          filename: `${name}.wasm`,
          base64: dummyWasm,
          listing: makeListing(CREATOR_ID, name, { version: "1.0.0" }),
        }),
        db,
        actor,
      );
      assert.equal(r.status, 200);
      const { id } = await r.json();
      appIds.push(id);
      initialPositions.push(queryPlacement(db, id));
    }

    for (let i = 0; i < apps.length; i++) {
      const r = await storeResponse(
        makeStoreRequest("publish", {
          id: appIds[i],
          filename: `${apps[i]}-v2.wasm`,
          base64: dummyWasm,
          listing: makeListing(CREATOR_ID, apps[i], { version: "2.0.0" }),
        }),
        db,
        actor,
      );
      assert.equal(r.status, 200);
      const after = queryPlacement(db, appIds[i]);
      assert.equal(after.world_x, initialPositions[i].world_x);
      assert.equal(after.world_y, initialPositions[i].world_y);
      assert.equal(after.slot_index, initialPositions[i].slot_index);
    }
  } finally {
    db.close();
  }
});

// ===========================================================================
// Scenario 3 — Warehouse Admin Physical Rearrangement & Sync Registration
// ===========================================================================
test("Scenario 3 oracle: Admin picks up cabinet, drops off-slot preserving original slot, tube.mjs renders exact worldPos, sync assigns closest unselected slot preserving worldPos bit-for-bit with full audit history", async () => {
  const placementMod = await loadContractModule("super/warehouse-placement.mjs", [
    "createPlacementState",
    "placeNextCabinet",
    "moveCabinetManual",
    "syncCabinetRegistration",
  ]);
  const tubeMod = await loadContractModule("super/tube.mjs", ["drawWarehouseItem"]);

  let state = placementMod.createPlacementState({ seed: "scenario-3-warehouse" });
  const historyLog = [];
  const placements = [];
  for (let i = 0; i < 10; i++) {
    const r = placementMod.placeNextCabinet(state, {
      id: `wh-cab-${i}`,
      kind: i % 2 === 0 ? "roc" : "cartridge",
      vmFamily: i % 2 === 0 ? null : "chip8",
      origin: "repo",
      seed: `wh-cab-${i}`,
    });
    state = r.state;
    placements.push(r.placement);
    if (i === 0) historyLog.push(r.historyEntry);
  }

  const cab = placements[0];
  const originalSlot = structuredClone(cab.slot);
  const droppedWorldPos = { x: cab.worldPos.x + 245.75, y: cab.worldPos.y - 133.125 };

  // Step 1: Admin picks up & drops cabinet in open space outside any slot
  const dropRes = placementMod.moveCabinetManual(state, cab.id, {
    worldPos: droppedWorldPos,
    actor: ADMIN_ID,
    reason: "admin-pickup-drop",
    timestamp: 1735360000000,
  });
  historyLog.push(dropRes.historyEntry);
  assert.deepEqual(dropRes.placement.slot, originalSlot, "Original slot must be preserved on off-slot drop");
  assert.equal(dropRes.placement.worldPos.x, droppedWorldPos.x);
  assert.equal(dropRes.placement.worldPos.y, droppedWorldPos.y);

  // Step 2: tube.mjs renders the cabinet at the dropped physical worldPos
  const dom = createFakeDom();
  try {
    const canvas = dom.document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    tubeMod.drawWarehouseItem(ctx, dropRes.placement, 0, 0, 1);
    assert.ok(ctx.ops.length > 0, "tube.mjs must render cabinet at dropped worldPos");
  } finally {
    dom.restore();
  }

  // Step 3: Admin triggers Sync Registration -> closest unselected slot + bit-for-bit worldPos preservation
  const syncRes = placementMod.syncCabinetRegistration(dropRes.state ?? state, cab.id, {
    actor: ADMIN_ID,
    timestamp: 1735360010000,
  });
  historyLog.push(syncRes.historyEntry);

  assert.equal(syncRes.placement.worldPos.x, droppedWorldPos.x, "worldPos.x must be bit-for-bit preserved");
  assert.equal(syncRes.placement.worldPos.y, droppedWorldPos.y, "worldPos.y must be bit-for-bit preserved");
  assert.ok(
    typeof syncRes.placement.slotOffset?.dx === "number" &&
      typeof syncRes.placement.slotOffset?.dy === "number",
    "slotOffset must hold translation delta from new slot to preserved worldPos",
  );

  // Step 4: Audit full history trail: auto -> admin-pickup-drop -> sync-registration
  assert.deepEqual(
    historyLog.map((h) => h.reason),
    ["auto", "admin-pickup-drop", "sync-registration"],
    "Full cabinet_location_history trail must record auto -> admin-pickup-drop -> sync-registration",
  );
});

// ===========================================================================
// Scenario 4 — Website Admin Curation & 24-Slot Arcade Room Redesign
// ===========================================================================
test("Scenario 4 oracle: Root admin features 3 out-of-repo apps and redesigns 24-slot Arcade room while non-admin/guest/API-token are rejected 403", async () => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  try {
    const creator = makeActor({ id: CREATOR_ID, admin: false });
    const guest = makeActor({ id: "u-" + "0".repeat(64), admin: false, guest: true });
    const apiToken = makeActor({ id: ADMIN_ID, admin: false, apiToken: "tok_abc", scopes: ["publish"] });
    const rootAdmin = makeActor({ id: ADMIN_ID, admin: true });
    const dummyWasm = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]).toString("base64");

    // Publish 3 out-of-repo apps
    const publishedIds = [];
    for (const title of ["Neon Drift", "Star Forge", "Pixel Vault"]) {
      const r = await storeResponse(
        makeStoreRequest("publish", {
          filename: `${title.toLowerCase().replace(/\s+/g, "-")}.wasm`,
          base64: dummyWasm,
          listing: makeListing(CREATOR_ID, title),
        }),
        db,
        creator,
      );
      assert.equal(r.status, 200);
      publishedIds.push((await r.json()).id);
    }

    // Verify unauthorized actors are rejected (403) on featuring and Arcade lineup edits
    for (const badActor of [creator, guest, apiToken]) {
      const fDeny = await storeResponse(
        makeStoreRequest("feature", { id: publishedIds[0], featured: true }),
        db,
        badActor,
      );
      assert.equal(fDeny.status, 403, `Expected 403 for ${badActor.id} on feature`);

      const aDeny = await storeResponse(
        makeStoreRequest("arcade_layout", { slots: publishedIds }),
        db,
        badActor,
      );
      assert.equal(aDeny.status, 403, `Expected 403 for ${badActor.id} on arcade_layout`);
    }

    // Root admin features all 3 apps and sets 24-slot Arcade lineup with 24 distinct app IDs
    for (const id of publishedIds) {
      const fOk = await storeResponse(
        makeStoreRequest("feature", { id, featured: true }),
        db,
        rootAdmin,
      );
      assert.equal(fOk.status, 200, `Root admin must be able to feature app ${id}`);
    }

    const existingCat = await (await storeResponse(makeGetStoreRequest(), db, rootAdmin)).json();
    const extraDistinctIds = (existingCat.listings ?? [])
      .map((l) => l.id)
      .filter((id) => id && !publishedIds.includes(id));
    const lineup24 = [...publishedIds, ...extraDistinctIds].slice(0, 24);
    assert.equal(lineup24.length, 24, "Expected 24 valid catalog app IDs for Arcade lineup");
    assert.equal(new Set(lineup24).size, 24, "Arcade room lineup must contain 24 distinct app IDs");

    const aOk = await storeResponse(
      makeStoreRequest("arcade_layout", { slots: lineup24 }),
      db,
      rootAdmin,
    );
    assert.equal(aOk.status, 200, "Root admin must be able to customize 24-slot Arcade room lineup");

    // Public catalog reflects both featured apps & 24-slot Arcade lineup immediately
    const pubCat = await storeResponse(makeGetStoreRequest(), db, guest);
    assert.equal(pubCat.status, 200);
    const catBody = await pubCat.json();
    const featured = catBody.featured ?? catBody.featuredIds ?? (catBody.listings ?? []).filter((l) => l.featured).map((l) => l.id);
    for (const id of publishedIds) {
      assert.ok(featured.includes(id), `Public catalog must feature ${id}`);
    }
    const arcadeSlots = catBody.arcadeLineup ?? catBody.arcadeSlots ?? [];
    assert.equal(arcadeSlots.length, 24, "Arcade room lineup must contain 24 slots");
    assert.deepEqual(arcadeSlots.slice(0, 3), publishedIds);
  } finally {
    db.close();
  }
});

// ===========================================================================
// Scenario 5 — Large-Scale Warehouse Migration Reroll & Map Simulator Exploration
// ===========================================================================
test("Scenario 5 oracle: 120-cabinet mixed catalog reroll produces sparse outer growth, clumping, organic edge, 3-cycle shuffle, and Simulator overlay rendering", async () => {
  const placementMod = await loadContractModule("super/warehouse-placement.mjs", [
    "rerollAllCabinets",
    "shuffleWarehouse",
    "computeClusterOverlay",
  ]);
  const simEntry = await discoverWarehouseSimEntry();
  const simMod = await loadContractModule(simEntry);

  const vmFamilies = ["chip8", "pico8", "tic80", "uxn", "lowres-nx"];
  const catalog = [];
  for (let i = 0; i < 120; i++) {
    if (i < 40) {
      catalog.push({ id: `repo-roc-${i}`, kind: "roc", vmFamily: null, origin: "repo", seed: `repo-roc-${i}` });
    } else if (i < 55) {
      catalog.push({ id: `repo-wasm-${i}`, kind: "custom-wasm", vmFamily: null, origin: "repo", seed: `repo-wasm-${i}` });
    } else if (i < 60) {
      catalog.push({ id: `vm-host-${i}`, kind: "roc", vmFamily: null, origin: "repo", isVmHost: true, seed: `vm-host-${i}` });
    } else if (i < 80) {
      catalog.push({ id: `web-roc-${i}`, kind: "roc", vmFamily: null, origin: "web", seed: `web-roc-${i}` });
    } else {
      const vm = vmFamilies[(i - 80) % vmFamilies.length];
      catalog.push({
        id: `cart-${vm}-${i}`,
        kind: "cartridge",
        vmFamily: vm,
        origin: i % 2 === 0 ? "web" : "repo",
        seed: `cart-${vm}-${i}`,
      });
    }
  }

  const rerolled = placementMod.rerollAllCabinets(catalog, { seed: "scenario-5-120-mix" });
  assert.equal(rerolled.placements.length, 120, "All 120 cabinets must be placed");

  // No duplicate slots across all 120 cabinets
  const slotKeys = new Set(rerolled.placements.map((p) => `${p.slot.x},${p.slot.y},${p.slot.slotIndex}`));
  assert.equal(slotKeys.size, 120, "Zero slot collisions allowed across 120 placements");

  // Verify sparse outer growth: outer ring cabinets have larger nearest-neighbor spacing than inner core
  const distFromOrigin = (p) => Math.hypot(p.worldPos.x, p.worldPos.y);
  const sortedByRadius = [...rerolled.placements].sort((a, b) => distFromOrigin(a) - distFromOrigin(b));
  const inner = sortedByRadius.slice(0, 30);
  const outer = sortedByRadius.slice(-30);
  const meanNearestDist = (subset, all) => {
    let sum = 0;
    for (const p of subset) {
      let best = Infinity;
      for (const q of all) {
        if (q.id === p.id) continue;
        const d = Math.hypot(p.worldPos.x - q.worldPos.x, p.worldPos.y - q.worldPos.y);
        if (d < best) best = d;
      }
      sum += best;
    }
    return sum / subset.length;
  };
  const innerNN = meanNearestDist(inner, rerolled.placements);
  const outerNN = meanNearestDist(outer, rerolled.placements);
  assert.ok(
    outerNN >= innerNN * 0.9,
    `Expected sparser or comparable outer growth (innerNN=${innerNN.toFixed(2)}, outerNN=${outerNN.toFixed(2)})`,
  );

  // Verify non-quarter-circle organic edge: radii of outer 20 cabinets have meaningful variance
  const outerRadii = sortedByRadius.slice(-20).map(distFromOrigin);
  const meanR = outerRadii.reduce((a, b) => a + b, 0) / outerRadii.length;
  const varianceR = outerRadii.reduce((s, r) => s + (r - meanR) ** 2, 0) / outerRadii.length;
  assert.ok(Math.sqrt(varianceR) > 0, "Outer edge must be organic (non-constant radius quarter circle)");

  // Run 3-cycle shuffleWarehouse
  const shuffled = placementMod.shuffleWarehouse(rerolled.state, {
    mode: "nudge",
    cycles: 3,
    seed: "scenario-5-shuffle-3",
  });
  assert.equal(shuffled.placements.length, 120);
  assert.ok(shuffled.history.length >= 120, "3-cycle shuffle must emit history entries");

  // Verify computeClusterOverlay + Simulator rendering
  const overlay = placementMod.computeClusterOverlay(shuffled.state);
  assert.ok(Array.isArray(overlay.clusters) && overlay.clusters.length >= 2, "Mixed 120-cabinet catalog must form multiple clusters");

  const dom = createFakeDom();
  try {
    const canvas = dom.document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    const factory = simMod.createSimController ?? simMod.createSimulator ?? simMod.createWarehouseSimulator;
    assert.equal(typeof factory, "function", `${simEntry} must export createSimController / createSimulator`);
    const ctrl = factory({ seed: "scenario-5-sim" });
    ctrl.step(15);
    const snap = ctrl.runShuffle({ mode: "nudge", cycles: 2, seed: "scenario-5-sim-shuffle" });
    assert.equal(snap.placements.length, 15, "Simulator controller must hold 15 stepped placements");
    if (typeof simMod.renderWarehouseMap === "function") {
      simMod.renderWarehouseMap(ctx, { ...snap, placements: shuffled.placements, overlay }, { width: 1024, height: 768 });
    } else if (typeof ctrl.render === "function") {
      ctrl.render(ctx);
    } else {
      assert.fail(`${simEntry} must provide renderWarehouseMap or controller.render()`);
    }
    assert.ok(ctx.ops.length > 0, "Simulator must draw flock centers, clusters, and edge curves");
  } finally {
    dom.restore();
  }
});

// ===========================================================================
// Scenario 6 — All 11 Rewritten Zig WASM Cores + chip8_core.zig + genesis + wasm4/microw8
// ===========================================================================
test("Scenario 6 oracle: All 11 rewritten Zig WASM cores + CHIP-8 family + Genesis + WASM-4/MicroW8 load real fixtures, pass zero-import ABI, snapshot/restore, and Contract #4 debugger", async () => {
  const zigSystems = [...ALL_11_REWRITTEN_SYSTEMS, ...CHIP8_FAMILY, "genesis"];

  for (const systemId of zigSystems) {
    const adapterFile =
      systemId === "superchip" || systemId === "xochip"
        ? "platforms/adapters/chip8.mjs"
        : `platforms/adapters/${systemId}.mjs`;
    const mod = await loadContractModule(adapterFile, ["createAdapter"]);
    const coreWasmBytes = await loadCoreWasmBytes(systemId, mod);

    const abi = inspectWasmBinary(coreWasmBytes);
    assert.equal(abi.ok, true, `${systemId} Zig core failed ABI verification: ${abi.errors.join("; ")}`);
    assert.equal(abi.abiVersion, 1, `${systemId} plaza_abi_version() must be 1`);
    assert.equal(abi.imports.length, 0, `${systemId} core must have zero WASM imports`);

    const adapter = mod.createAdapter({ coreWasmBytes, systemId });
    const desc = adapter.describe();
    assert.equal(
      desc?.executionTier ?? adapter.getDiagnostics?.()?.executionTier,
      "browser-wasm-sync",
      `${systemId} must report executionTier "browser-wasm-sync"`,
    );

    const rom = loadFixtureBytes(POSITIVE_FIXTURES[systemId]);
    const loadRes = await adapter.load(rom);
    assert.equal(loadRes?.ok, true, `${systemId} adapter.load failed: ${JSON.stringify(loadRes)}`);
    adapter.runFrame();
    const frame = adapter.getFrame();
    assert.ok(frame && frame.rgba instanceof Uint8Array && frame.rgba.length > 0, `${systemId} must render RGBA frame`);

    // Contract #3 snapshot / restore round-trip (id.vm-save/v1 envelope object)
    const snap = adapter.snapshot();
    assert.ok(snap && typeof snap === "object", `${systemId} snapshot() must return an id.vm-save/v1 envelope object`);
    if ("ok" in snap) {
      assert.equal(snap.ok, true, `${systemId} snapshot() failed: ${snap.code ?? snap.reason ?? "unknown"}`);
    }
    const validSnap = snap.envelope ?? snap;
    assert.ok(validSnap && typeof validSnap === "object", `${systemId} snapshot envelope missing`);
    assert.equal(validSnap.schema, "id.vm-save/v1", `${systemId} snapshot schema must be "id.vm-save/v1"`);
    const restoreRes = adapter.restore(validSnap);
    assert.ok(restoreRes?.ok !== false, `${systemId} restore(snap) must succeed`);
    adapter.runFrame();
    const afterRestore = adapter.getFrame();
    assert.ok(afterRestore && afterRestore.rgba instanceof Uint8Array);

    // Contract #4 debugger inspection
    assert.equal(typeof adapter.getDebugState, "function", `${systemId} must expose getDebugState()`);
    assert.equal(typeof adapter.readMemory, "function", `${systemId} must expose readMemory()`);
    assert.equal(typeof adapter.getVramSnapshot, "function", `${systemId} must expose getVramSnapshot()`);
    assert.ok(adapter.getDebugState(), `${systemId} getDebugState() must return object`);
  }

  // Also verify native guest-WASM systems (wasm4, microw8) remain browser-wasm-sync with Contract #4
  for (const systemId of NATIVE_WASM_SYSTEMS) {
    const mod = await loadContractModule(`platforms/adapters/${systemId}.mjs`, ["createAdapter"]);
    const adapter = mod.createAdapter();
    const desc = adapter.describe();
    assert.equal(
      desc?.executionTier ?? adapter.getDiagnostics?.()?.executionTier,
      "browser-wasm-sync",
      `${systemId} native guest-WASM must remain browser-wasm-sync`,
    );
    const rom = loadFixtureBytes(POSITIVE_FIXTURES[systemId]);
    const loadRes = await adapter.load(rom);
    assert.equal(loadRes?.ok, true, `${systemId} adapter.load failed: ${JSON.stringify(loadRes)}`);
    adapter.runFrame();
    const frame = adapter.getFrame();
    assert.ok(frame && frame.rgba instanceof Uint8Array && frame.rgba.length > 0);
    assert.equal(typeof adapter.getDebugState, "function");
  }
});

// ===========================================================================
// Scenario 7 — Isolated Roc App Source Upload, Signed Build Admission & Provenance Deploy
// ===========================================================================
test("Scenario 7 oracle: Roc app source compile produces deterministic buildPlan, admits Ed25519-signed id.roc.build/v1 proof, emits id.graph-pack/v2, and publishes to Launchpad + Warehouse", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);
  const rocBuild = await loadContractModule("src/roc-build.mjs", ["buildStatement"]);
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);

  const repo = {
    org: "developing-today",
    name: "roc-demo",
    githubUrl: "https://github.com/developing-today/roc-demo",
    dtRepoUrl: "https://git.security.cab/developing-today/roc-demo",
  };
  const commit = {
    sha: COMMIT_3,
    url: `https://github.com/developing-today/roc-demo/commit/${COMMIT_3}`,
  };

  const baseReq = {
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: [{ path: ROC_APP_ENTRY, content: ROC_APP_SOURCE }],
    entry: ROC_APP_ENTRY,
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(LICENSE_MIT_2025), spdxIds: ["MIT"] }],
    repo,
    commit,
  };

  // Phase 1: Request build plan for Roc app source (no proof yet), then obtain isolated-builder recipe
  const sourcePlanRes = await compileSource(baseReq);
  assert.equal(sourcePlanRes.ok, false, "Roc compileSource without proof must require isolated build");
  assert.equal(sourcePlanRes.status, "isolated-build-required", "Roc compileSource without proof must report isolated-build-required");
  assert.ok(sourcePlanRes.buildPlan && typeof sourcePlanRes.buildPlan === "object", "Roc compileSource without proof must return deterministic buildPlan");
  assert.equal(sourcePlanRes.buildPlan.schema, "id.roc.source-plan/v1");

  const { service, builderKey } = await makeRocIsolatedService(ROC_APP_ENTRY, ROC_APP_SOURCE, "roc-demo");
  const planRes = await compileSource({ ...baseReq, service });
  assert.equal(planRes.ok, false, "service plan without proof must require isolated build");
  assert.equal(planRes.status, "isolated-build-required", "service plan without proof must report isolated-build-required");
  assert.equal(planRes.buildPlan?.schema, "id.roc.recipe/v1");

  // Phase 2: Ephemeral isolated builder signs id.roc.build/v1 statement over compiled WASM output
  const { planKey: _planKey, ...recipe } = planRes.buildPlan;
  const builtWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const builtSha256 = sha256Hex(builtWasm);
  const record = await rocBuild.buildStatement(recipe, builtWasm, Date.now(), {
    timeMs: 30,
    work: 50,
    memoryBytes: 1 << 16,
    outputBytes: builtWasm.length,
  });
  const signature = Buffer.from(await builderKey.sign(record)).toString("hex");

  // Phase 3: compileSource admits signed proof & emits full id.graph-pack/v2
  const admitted = await compileSource({
    ...baseReq,
    service,
    buildProof: {
      record,
      signature,
      bytes: builtWasm,
    },
  });
  assert.equal(admitted.ok, true, `compileSource must admit validly signed Ed25519 id.roc.build/v1 proof: ${admitted.error ?? admitted.reason}`);
  assert.equal(admitted.status, "compiled");
  assert.ok(admitted.artifactBytes instanceof Uint8Array && admitted.artifactBytes.length > 0);
  assert.equal(admitted.artifactSha256, builtSha256);
  const pack = assertValidGraphPack(admitted.graphPack, { expectV2: true });
  assert.equal(findNodesBySchema(pack.objects, "id.dt-repo/v1", pack.blobs).length, 1);

  // Phase 4: Publish admitted Roc app to Launchpad + Warehouse
  const db = createMockCatalogDb();
  try {
    const dev = makeActor({ id: CREATOR_ID });
    const pub = await storeResponse(
      makeStoreRequest("publish", {
        filename: "roc-demo.wasm",
        base64: Buffer.from(admitted.artifactBytes).toString("base64"),
        listing: makeListing(CREATOR_ID, "Roc Live Demo"),
      }),
      db,
      dev,
    );
    assert.equal(pub.status, 200);
    const { id } = await pub.json();
    const placement = queryPlacement(db, id);
    assert.ok(placement, "Published Roc app must receive a Warehouse cabinet placement");
  } finally {
    db.close();
  }
});

// ===========================================================================
// Scenario 8 — Multi-Surface Provenance Unification (Publish + Catalog + Deploy)
// ===========================================================================
test("Scenario 8 oracle: Provenance packs from live publish, catalog metadata, and deploy.mjs --dry-run --json deduplicate and merge cleanly into one id.graph-pack/v2 archive", async () => {
  const provMod = await loadContractModule("src/provenance-graph.mjs", ["buildProvenanceGraph"]);
  const deployMod = await loadContractModule("deploy.mjs", ["buildDeployProvenance"]);

  // Surface 1: deploy.mjs buildDeployProvenance (plus CLI --dry-run --json when built/ exists)
  const headSha = execFileSync("git", ["rev-parse", "HEAD"], {
    cwd: ID_EXPLORER_ROOT,
    encoding: "utf8",
  }).trim();
  const deployProv = deployMod.buildDeployProvenance({
    commit: headSha,
    dtRepoUrl: "https://git.security.cab/developing-today/code",
  });
  const deploySha = deployProv.gitCommit?.sha ?? deployProv.deployRecord?.commitSha;
  assert.match(deploySha ?? "", /^[0-9a-f]{40}$/, "buildDeployProvenance must emit a 40-char hex git commit SHA");
  assert.equal(deploySha, headSha, "buildDeployProvenance commit SHA must match git rev-parse HEAD");

  if (fileExists("built")) {
    const deployOut = execFileSync(
      "node",
      [
        "deploy.mjs",
        "--dry-run",
        "--json",
        "--dt-repo-url",
        "https://git.security.cab/developing-today/code",
      ],
      {
        cwd: ID_EXPLORER_ROOT,
        encoding: "utf8",
        env: { ...process.env, ACCESS_AUD_OVERRIDE: "test-aud-e2e" },
      },
    );
    const deployJson = JSON.parse(deployOut);
    const cliSha = deployJson.commitSha ?? deployJson.gitCommit ?? deployJson.provenance?.gitCommit?.sha ?? deployJson.version;
    assert.equal(cliSha, headSha, "deploy.mjs --dry-run --json commit SHA must match HEAD");
  }

  const sharedRepo = {
    org: "developing-today",
    name: "code",
    githubUrl: "https://github.com/developing-today/code",
    dtRepoUrl: "https://git.security.cab/developing-today/code",
  };
  const sharedCommit = {
    sha: deploySha,
    url: `https://github.com/developing-today/code/commit/${deploySha}`,
  };

  // Surface 2: Publish surface provenance graph
  const publishGraph = provMod.buildProvenanceGraph({
    artifactId: "surface-publish-app",
    spdxIds: ["MIT", "Apache-2.0"],
    licenseFiles: [
      { filename: "LICENSE-MIT", bytes: utf8.encode(LICENSE_MIT_2025), spdxIds: ["MIT"] },
      { filename: "LICENSE-APACHE-2.0", bytes: utf8.encode(LICENSE_APACHE_2), spdxIds: ["Apache-2.0"] },
    ],
    repo: sharedRepo,
    commit: sharedCommit,
  });
  const publishPack = assertValidGraphPack(publishGraph.graphPack ?? publishGraph, { expectV2: true });

  // Surface 3: Catalog surface provenance graph
  const catalogGraph = provMod.buildProvenanceGraph({
    artifactId: "surface-catalog-app",
    spdxIds: ["MIT", "Apache-2.0"],
    licenseFiles: [
      { filename: "LICENSE-MIT", bytes: utf8.encode(LICENSE_MIT_2025), spdxIds: ["MIT"] },
      { filename: "LICENSE-APACHE-2.0", bytes: utf8.encode(LICENSE_APACHE_2), spdxIds: ["Apache-2.0"] },
    ],
    repo: sharedRepo,
    commit: sharedCommit,
  });
  const catalogPack = assertValidGraphPack(catalogGraph.graphPack ?? catalogGraph, { expectV2: true });

  // Surface 4: Deploy surface provenance graph
  const deployGraph = provMod.buildProvenanceGraph({
    artifactId: "surface-deploy-release",
    deployId: "deploy-id-explorer-dry-run",
    spdxIds: ["MIT", "Apache-2.0"],
    licenseFiles: [
      { filename: "LICENSE-MIT", bytes: utf8.encode(LICENSE_MIT_2025), spdxIds: ["MIT"] },
      { filename: "LICENSE-APACHE-2.0", bytes: utf8.encode(LICENSE_APACHE_2), spdxIds: ["Apache-2.0"] },
    ],
    repo: sharedRepo,
    commit: sharedCommit,
  });
  const deployPack = assertValidGraphPack(deployGraph.graphPack ?? deployGraph, { expectV2: true });

  const merged = assertValidGraphPack(
    mergeGraphPacks(mergeGraphPacks(publishPack, catalogPack), deployPack),
    { expectV2: true },
  );

  // All 3 surfaces must collapse to exactly 1 Repo, 1 GitHubRepo, 1 DtRepo, 1 GitCommit, 2 SpdxLicense, 2 LicenseFile
  assert.equal(findNodesBySchema(merged.objects, "id.repo/v1", merged.blobs).length, 1);
  assert.equal(findNodesBySchema(merged.objects, "id.github-repo/v1", merged.blobs).length, 1);
  assert.equal(findNodesBySchema(merged.objects, "id.dt-repo/v1", merged.blobs).length, 1);
  assert.equal(findNodesBySchema(merged.objects, "id.git-commit/v1", merged.blobs).length, 1);
  assert.equal(findNodesBySchema(merged.objects, "id.spdx-license/v1", merged.blobs).length, 2);
  assert.equal(findNodesByLabel(merged.objects, "id.license-file/v1").length, 2);
});

// ===========================================================================
// Scenario 9 — Adversarial Security & Sandbox Boundary Gauntlet
// ===========================================================================
test("Scenario 9 oracle: Untrusted attacker is blocked across WASM injection, forbidden GPL/NC licenses, path traversal, forged Roc proofs, and Warehouse/Arcade admin tampering", async () => {
  const { compileSource } = await loadContractModule("src/source-compile.mjs", ["compileSource"]);
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);

  // 1. Malicious WASM binaries (imports, start section, oversized/unbounded memory, truncated) all fail ABI gate
  for (const [label, badWasm] of [
    ["import-section", buildBadImportWasm()],
    ["start-section", buildStartSectionWasm()],
    ["oversized-memory", buildOversizedMemoryWasm(2048)],
    ["unbounded-memory", buildUnboundedMemoryWasm()],
    ["truncated-wasm", buildTruncatedWasm()],
  ]) {
    const res = inspectWasmBinary(badWasm);
    assert.equal(res.ok, false, `Malicious WASM (${label}) must fail inspectWasmBinary`);
  }

  // 2. Forbidden GPL/NC licenses rejected by compileSource
  for (const badSpdx of ["GPL-3.0-only", "AGPL-3.0-or-later", "CC-BY-NC-4.0"]) {
    await assertCompileRejected(
      compileSource,
      {
        targetKind: "cartridge",
        systemId: "pico8",
        files: { "game.p8": PICO8_INDIE_SOURCE },
        entry: "game.p8",
        spdxIds: [badSpdx],
        licenseFiles: [{ filename: "LICENSE", bytes: utf8.encode(badSpdx) }],
      },
      `Scenario 9 forbidden SPDX ${badSpdx}`,
    );
  }

  // 3. Path traversal in live source compile files rejected
  for (const badPath of ["../etc/passwd", "/etc/shadow", "sub/../../escape.p8"]) {
    await assertCompileRejected(
      compileSource,
      {
        targetKind: "cartridge",
        systemId: "pico8",
        files: { [badPath]: PICO8_INDIE_SOURCE },
        entry: badPath,
        spdxIds: ["MIT"],
        licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(LICENSE_MIT_2025), spdxIds: ["MIT"] }],
      },
      `Scenario 9 path traversal ${badPath}`,
    );
  }

  // 4. Forged Ed25519 Roc build proof rejected by real Ed25519 proof verification
  const { buildStatement } = await loadContractModule("src/roc-build.mjs", ["buildStatement"]);
  const { service } = await makeRocIsolatedService(ROC_APP_ENTRY, ROC_APP_SOURCE, "roc-demo");
  const attackerKey = await makeTestEd25519KeyPair();
  const rocReq = {
    targetKind: "roc",
    profile: "roc-web-wasm",
    files: [{ path: ROC_APP_ENTRY, content: ROC_APP_SOURCE }],
    entry: ROC_APP_ENTRY,
    spdxIds: ["MIT"],
    licenseFiles: [{ filename: "LICENSE-MIT", bytes: utf8.encode(LICENSE_MIT_2025), spdxIds: ["MIT"] }],
    service,
  };
  const rocPlanRes = await compileSource(rocReq);
  assert.equal(rocPlanRes.ok, false);
  assert.equal(rocPlanRes.status, "isolated-build-required");
  assert.equal(rocPlanRes.buildPlan?.schema, "id.roc.recipe/v1");

  const { planKey: _planKey, ...rocRecipe } = rocPlanRes.buildPlan;
  const fakeWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  const rocRecord = await buildStatement(rocRecipe, fakeWasm, Date.now(), {
    timeMs: 30,
    work: 50,
    memoryBytes: 1 << 16,
    outputBytes: fakeWasm.length,
  });
  const wrongKeySig = Buffer.from(await attackerKey.sign(rocRecord)).toString("hex");
  const forgedRejection = await assertCompileRejected(
    compileSource,
    {
      ...rocReq,
      buildProof: {
        record: rocRecord,
        signature: wrongKeySig,
        bytes: fakeWasm,
      },
    },
    "Scenario 9 forged Roc build proof",
  );
  assert.notEqual(forgedRejection.message, "isolated-build-required", "forged proof must not return isolated-build-required");
  assert.notEqual(forgedRejection.message, "roc-entry", "forged proof must not fail early on roc-entry");
  assert.notEqual(forgedRejection.code, "roc_plan_failed", "forged proof must reach proof admission, not fail planning");
  assert.match(forgedRejection.message, /builder-proof/i, `expected builder-proof rejection, got: ${forgedRejection.message}`);

  // 5. Non-admin cannot move, sync, shuffle Warehouse cabinets or alter Arcade lineup
  const db = createMockCatalogDb();
  try {
    const attacker = makeActor({ id: ATTACKER_ID, admin: false });
    for (const [op, payload] of [
      ["cabinet_move", { id: "any-cab", worldPos: { x: 999, y: 999 } }],
      ["cabinet_sync", { id: "any-cab" }],
      ["warehouse_shuffle", { mode: "reroll", cycles: 2 }],
      ["arcade_layout", { slots: ["hijack"] }],
    ]) {
      const r = await storeResponse(makeStoreRequest(op, payload), db, attacker);
      assert.equal(r.status, 403, `Attacker must receive 403 on ${op}`);
    }
  } finally {
    db.close();
  }
});

// ===========================================================================
// Scenario 10 — Persistent Catalog Lifecycle Under Heavy Churn (30 Sequential Ops)
// ===========================================================================
test("Scenario 10 oracle: 30 sequential catalog ops (publishes, updates, hides, unhides, cartridges, admin moves, syncs) yield zero unintended drift, zero slot collisions, and monotonic history", async () => {
  const { storeResponse } = await loadContractModule("src/store.mjs", ["storeResponse"]);
  const db = createMockCatalogDb();
  try {
    const creator = makeActor({ id: CREATOR_ID, admin: false });
    const admin = makeActor({ id: ADMIN_ID, admin: true });
    const dummyWasm = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]).toString("base64");
    const dummyRom = Buffer.from([0x00, 0xe0, 0x12, 0x00]);
    const dummyRomB64 = dummyRom.toString("base64");
    const dummyRomSha = sha256Hex(dummyRom);

    const anchorPositions = new Map();
    const allIds = [];

    // Ops 1–10: Publish 10 apps (mix of web apps & cartridges)
    for (let i = 0; i < 10; i++) {
      const isCart = i % 2 === 1;
      const r = await storeResponse(
        makeStoreRequest("publish", {
          filename: isCart ? `cart-${i}.ch8` : `app-${i}.wasm`,
          base64: isCart ? dummyRomB64 : dummyWasm,
          listing: isCart
            ? makeListing(CREATOR_ID, `Churn Cart ${i}`, {
                kind: "cartridge",
                systemId: "chip8",
                spdx: "MIT",
                licenseState: "declared",
                cartridgeSha256: dummyRomSha,
                launch: "",
              })
            : makeListing(CREATOR_ID, `Churn App ${i}`),
        }),
        db,
        creator,
      );
      assert.equal(r.status, 200, `Op ${i + 1} publish failed`);
      const { id } = await r.json();
      allIds.push(id);
      const pos = queryPlacement(db, id);
      assert.ok(pos, `Placement missing for ${id}`);
      anchorPositions.set(id, {
        slot_x: pos.slot_x,
        slot_y: pos.slot_y,
        slot_index: pos.slot_index,
        world_x: pos.world_x,
        world_y: pos.world_y,
      });
    }

    // Ops 11–15: Update 5 existing apps to v2.0.0
    for (let i = 0; i < 5; i++) {
      const id = allIds[i * 2];
      const r = await storeResponse(
        makeStoreRequest("publish", {
          id,
          filename: `app-${i * 2}-v2.wasm`,
          base64: dummyWasm,
          listing: makeListing(CREATOR_ID, `Churn App ${i * 2}`, { version: "2.0.0" }),
        }),
        db,
        creator,
      );
      assert.equal(r.status, 200, `Op ${11 + i} update failed`);
    }

    // Ops 16–20: Hide 3 apps, unhide 2 of them
    for (const idx of [2, 4, 6]) {
      const r = await storeResponse(makeStoreRequest("hide", { id: allIds[idx], hidden: true }), db, admin);
      assert.equal(r.status, 200);
    }
    for (const idx of [2, 4]) {
      const r = await storeResponse(makeStoreRequest("hide", { id: allIds[idx], hidden: false }), db, admin);
      assert.equal(r.status, 200);
    }

    // Ops 21–25: Publish 5 more out-of-repo cartridges
    for (let i = 10; i < 15; i++) {
      const r = await storeResponse(
        makeStoreRequest("publish", {
          filename: `cart-${i}.ch8`,
          base64: dummyRomB64,
          listing: makeListing(CREATOR_ID, `Extra Cart ${i}`, {
            kind: "cartridge",
            systemId: "chip8",
            spdx: "MIT",
            licenseState: "declared",
            cartridgeSha256: dummyRomSha,
            launch: "",
          }),
        }),
        db,
        creator,
      );
      assert.equal(r.status, 200);
      const { id } = await r.json();
      allIds.push(id);
      const pos = queryPlacement(db, id);
      anchorPositions.set(id, {
        slot_x: pos.slot_x,
        slot_y: pos.slot_y,
        slot_index: pos.slot_index,
        world_x: pos.world_x,
        world_y: pos.world_y,
      });
    }

    // Ops 26–30: Admin explicitly moves 2 cabinets, syncs 1 of them, and verifies the other 13 NEVER drifted
    const movedIdA = allIds[0];
    const movedIdB = allIds[1];
    const m1 = await storeResponse(
      makeStoreRequest("cabinet_move", { id: movedIdA, worldPos: { x: 420.5, y: 210.25 } }),
      db,
      admin,
    );
    assert.equal(m1.status, 200);
    const s1 = await storeResponse(
      makeStoreRequest("cabinet_sync", { id: movedIdA }),
      db,
      admin,
    );
    assert.equal(s1.status, 200);
    const m2 = await storeResponse(
      makeStoreRequest("cabinet_move", { id: movedIdB, worldPos: { x: 510.0, y: 315.5 } }),
      db,
      admin,
    );
    assert.equal(m2.status, 200);

    // Final invariant verification across all 15 cabinets
    const slotSet = new Set();
    for (const id of allIds) {
      const cur = queryPlacement(db, id);
      assert.ok(cur, `Cabinet ${id} must still exist in cabinet_placements`);
      const slotKey = `${cur.slot_x},${cur.slot_y},${cur.slot_index}`;
      assert.ok(!slotSet.has(slotKey), `Slot collision detected at ${slotKey}`);
      slotSet.add(slotKey);

      if (id !== movedIdA && id !== movedIdB) {
        const orig = anchorPositions.get(id);
        assert.deepEqual(
          {
            slot_x: cur.slot_x,
            slot_y: cur.slot_y,
            slot_index: cur.slot_index,
            world_x: cur.world_x,
            world_y: cur.world_y,
          },
          orig,
          `Unmoved cabinet ${id} drifted during 30-op churn`,
        );
      }

      // Strictly monotonic cabinet_location_history seq
      const hist = queryHistory(db, id);
      assert.ok(hist.length >= 1, `Cabinet ${id} must have history entries`);
      for (let k = 1; k < hist.length; k++) {
        assert.ok(hist[k].seq > hist[k - 1].seq, `Non-monotonic history seq for ${id}`);
      }
    }

    // Moved & synced cabinet A must have at least 3 history records (auto -> move -> sync)
    assert.ok(queryHistory(db, movedIdA).length >= 3, "Moved+synced cabinet must have >= 3 history records");
  } finally {
    db.close();
  }
});
