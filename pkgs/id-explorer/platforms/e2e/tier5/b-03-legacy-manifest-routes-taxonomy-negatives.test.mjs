// Tier 5 (challenger B) — Legacy manifests, catalog/console negative inputs, routes, taxonomy gate.
// Existing pre-#32083 manifests, system IDs, routes and save keys must stay valid and compatible.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { importRepoModule, oracleName, repoPath } from "../helpers/env.mjs";
import { ALL_SYSTEM_IDS } from "../helpers/systems.mjs";

const PLAT = "pkgs/id-explorer/platforms";

function chip8Manifest() {
  return JSON.parse(readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/manifest.json"), "utf8"));
}

test(
  oracleName("ORA-MAN-CONTRACT2", "legacy 76-cart chip8 manifest (no runtimeKind fields) loads into the default registry catalog unchanged"),
  async () => {
    const { createCartridgeCatalog, CARTRIDGE_MANIFEST_SCHEMA } = await importRepoModule(`${PLAT}/cartridge-manifest.mjs`);
    const { defaultRegistry } = await importRepoModule(`${PLAT}/system-registry.mjs`);
    const man = chip8Manifest();
    assert.equal(man.cartridges.length, 76);
    for (const e of man.cartridges) {
      assert.equal(e.schema, CARTRIDGE_MANIFEST_SCHEMA);
      assert.ok(!("runtimeKind" in e), "legacy entries predate #32083 and carry no runtimeKind");
    }
    const cat = createCartridgeCatalog(man.cartridges, defaultRegistry);
    assert.equal(cat.list().length, 76);
    assert.equal(cat.findBySystem("chip8").length, 40);
    assert.equal(cat.findBySystem("superchip").length, 17);
    assert.equal(cat.findBySystem("xochip").length, 19);
    for (const e of cat.list()) assert.equal(cat.get(e.cartridgeId).sha256, e.sha256);
  },
);

test(
  oracleName("ORA-MAN-CONTRACT2", "single-field corruption of each legacy manifest entry is refused by validate and by catalog creation"),
  async () => {
    const { validateCartridgeManifest, createCartridgeCatalog } = await importRepoModule(`${PLAT}/cartridge-manifest.mjs`);
    const { defaultRegistry } = await importRepoModule(`${PLAT}/system-registry.mjs`);
    const entry = chip8Manifest().cartridges[0];
    const corruptions = {
      schema: "id.cartridge-manifest/v2",
      cartridgeId: "Bad ID!",
      systemId: "CHIP8",
      profileId: "../x",
      sha256: "A".repeat(64),
      sizeBytes: -1,
      releaseDate: "2014-02-30",
      spdx: "GPL-3.0-only",
      upstreamUrl: "javascript:alert(1)",
      title: "",
    };
    for (const [field, bad] of Object.entries(corruptions)) {
      const c = { ...entry, [field]: bad };
      const r = validateCartridgeManifest(c);
      assert.equal(r.ok, false, `${field}=${String(bad)} must be refused`);
      assert.ok(Array.isArray(r.errors) && r.errors.length > 0);
      assert.throws(() => createCartridgeCatalog([c], defaultRegistry), `catalog must refuse corrupted ${field}`);
    }
    for (const field of ["schema", "cartridgeId", "systemId", "sha256", "title", "creator", "spdx"]) {
      const c = { ...entry };
      delete c[field];
      assert.equal(validateCartridgeManifest(c).ok, false, `missing ${field}`);
    }
    const unknownKey = { ...entry, totallyUnknownField: 1 };
    assert.equal(validateCartridgeManifest(unknownKey).ok, false, "unknown keys must not pass silently");
  },
);

test(
  oracleName("ORA-MAN-CONTRACT2", "validateCartridgeManifest/createCartridgeCatalog fail closed on hostile inputs and duplicates, without throwing from validate"),
  async () => {
    const { validateCartridgeManifest, createCartridgeCatalog } = await importRepoModule(`${PLAT}/cartridge-manifest.mjs`);
    const { defaultRegistry } = await importRepoModule(`${PLAT}/system-registry.mjs`);
    const entry = chip8Manifest().cartridges[0];
    const hostile = new Proxy({}, { get() { throw new Error("trap"); }, ownKeys() { throw new Error("trap"); } });
    for (const x of [null, undefined, 0, "x", [], [entry], new Uint8Array(1), hostile, { get schema() { throw new Error("g"); } }]) {
      let r;
      assert.doesNotThrow(() => { r = validateCartridgeManifest(x); });
      assert.equal(r.ok, false);
    }
    for (const x of [null, undefined, {}, "x", 5]) {
      if (x === undefined) continue; // default []
      assert.throws(() => createCartridgeCatalog(x, defaultRegistry), TypeError);
    }
    assert.throws(() => createCartridgeCatalog([entry, { ...entry }], defaultRegistry), /Duplicate/);
    assert.throws(() => createCartridgeCatalog([{ ...entry, systemId: "not-a-system" }], defaultRegistry), /Unknown systemId/);
    assert.throws(() => createCartridgeCatalog([entry], { get: () => { throw new Error("reg"); } }));
    assert.throws(() => createCartridgeCatalog([entry], [])), TypeError;
    assert.equal(createCartridgeCatalog([], defaultRegistry).list().length, 0);
  },
);

test(
  oracleName("ORA-MAN-CONTRACT2", "catalog.search/get/findBySystem tolerate null, primitive and hostile query arguments (no TypeError)"),
  async () => {
    const { createCartridgeCatalog } = await importRepoModule(`${PLAT}/cartridge-manifest.mjs`);
    const { defaultRegistry } = await importRepoModule(`${PLAT}/system-registry.mjs`);
    const cat = createCartridgeCatalog(chip8Manifest().cartridges, defaultRegistry);
    const total = cat.list().length;
    for (const f of [null, undefined, 0, "chip8", 5, true, [], {}, { query: null }, { query: 5 }, { query: {} }, { systemId: 5 }, { profileId: [] }]) {
      let r;
      assert.doesNotThrow(() => { r = cat.search(f); }, `search(${JSON.stringify(f)})`);
      assert.ok(Array.isArray(r) || Object.isFrozen(r));
    }
    assert.equal(cat.search(null).length, total, "null filter means no filter");
    assert.equal(cat.search({ query: "   " }).length, total);
    assert.equal(cat.search({ systemId: "nes" }).length, 0);
    for (const q of ["%", "\\", ".*", "[", "\u0000", "💥".repeat(1000)]) assert.doesNotThrow(() => cat.search({ query: q }));
    for (const id of [null, undefined, 5, {}, [], "__proto__", "constructor", "toString", "hasOwnProperty"]) {
      assert.equal(cat.get(id), null, `get(${String(id)})`);
    }
    for (const s of [null, undefined, 5, {}, "__proto__"]) assert.doesNotThrow(() => cat.findBySystem(s));
  },
);

test(
  oracleName("ORA-CHIP8-31684", "chip8 console browse/highlight/profile controls tolerate null and primitive arguments"),
  async () => {
    const { createChip8Console } = await importRepoModule(`${PLAT}/chip8-console.mjs`);
    const c = createChip8Console({ manifest: chip8Manifest().cartridges });
    const total = c.browse().length;
    assert.equal(total, 40);
    for (const a of [null, 5, "x", true, [], {}, { query: null }, { query: {} }, { creator: 5 }, { profileId: "all" }]) {
      assert.doesNotThrow(() => c.browse(a), `browse(${JSON.stringify(a)})`);
    }
    assert.equal(c.browse({ query: "", creator: "", profileId: "chip8" }).length, total);
    assert.equal(c.browse(null).length, total, "null options must be a no-op, not a TypeError");
    for (const m of ["highlight", "selectProfile", "resolveDeepLink", "insertCartridge", "playCartridge"]) {
      for (const a of [null, undefined, 5, "x", [], {}, "__proto__", "chip8/does-not-exist"]) {
        let r;
        assert.doesNotThrow(() => { r = c[m](a); }, `console.${m}(${JSON.stringify(a)})`);
        if (r && typeof r === "object" && "ok" in r) assert.equal(r.ok, false);
      }
    }
    for (const m of ["runFrame", "step", "tickTimer", "eject", "pause", "stop", "resetSameRom", "saveCurrent"]) {
      assert.doesNotThrow(() => c[m](), `console.${m}() with nothing inserted`);
    }
  },
);

test(
  oracleName("ORA-SWI-ATOMIC", "parseConsoleRoute/buildSystemRoute/buildCartRoute reject traversal, encodings, case and oversize input; golden routes stay stable"),
  async () => {
    const { parseConsoleRoute, buildSystemRoute, buildCartRoute } = await importRepoModule(`${PLAT}/console-switcher.mjs`);
    for (const id of ALL_SYSTEM_IDS) {
      const route = buildSystemRoute(id);
      assert.equal(route, `/try/system/${id}/`);
      const p = parseConsoleRoute(route);
      assert.equal(p.ok, true);
      assert.equal(p.value.systemId, id);
      assert.equal(p.value.kind, "system");
    }
    const hostile = [
      null, undefined, 5, "", "/", "//", "/try/system/", "/try/system//", "/try/system/%00/", "/try/system/chip8/%2e%2e/",
      "/try/system/chip8/cart/../x/", "/try/system/CHIP8/", "/try/system/__proto__/", "/try/system/chip8%2fcart/",
      "/try/system/chip8/cart/a%2fb/", "/try/system/chip8/cart/%E0%A4%A/",
      "https://evil.example/try/system/chip8/", "/try/system/chip8\n/", "/try/system/ch ip8/", "/try/system/chip8/cart/ok/?sha256=zz",
    ];
    for (const h of hostile) {
      let r;
      assert.doesNotThrow(() => { r = parseConsoleRoute(h); }, `route ${String(h).slice(0, 40)}`);
      assert.equal(r.ok, false, `route ${String(h).slice(0, 60)} must be refused`);
    }
    // Oversize slugs: syntactically valid kebab, so parse may accept — but it must be linear-time and never throw.
    const t0 = Date.now();
    assert.doesNotThrow(() => parseConsoleRoute(`/try/system/chip8/cart/${"a".repeat(200000)}/`));
    assert.doesNotThrow(() => parseConsoleRoute(`/try/system/chip8/cart/${"a-".repeat(100000)}x/`));
    assert.ok(Date.now() - t0 < 2000, "route parsing must be linear time");
    for (const s of [null, 5, "?" + "a=b&".repeat(10000), "?sha256=%ZZ"]) {
      assert.doesNotThrow(() => parseConsoleRoute("/try/system/chip8/cart/ok/", s));
    }
    for (const bad of [null, 5, "", "chip8:x", "a/b", "__proto__", "CHIP8"]) assert.throws(() => buildSystemRoute(bad));
    for (const [sys, slug] of [["chip8", "../x"], ["chip8", "a b"], ["chip8", ""], ["bad id", "ok"]]) assert.throws(() => buildCartRoute(sys, slug));
    assert.throws(() => buildCartRoute("chip8", "ok", "zz"));
    const sha = "a".repeat(64);
    assert.equal(buildCartRoute("chip8", "ok", sha), `/try/system/chip8/cart/ok/?sha256=${sha}`);
  },
);

test(
  oracleName("ORA-TAX-32083", "taxonomy gate: no descriptor can claim id-roc-platform without #21467 evidence; stripped/legacy-shaped descriptors are refused, never auto-promoted"),
  async () => {
    const { BUILTIN_SYSTEMS, validateSystemDescriptor, defaultRegistry } = await importRepoModule(`${PLAT}/system-registry.mjs`);
    assert.equal(BUILTIN_SYSTEMS.length >= 20, true);
    const ids = BUILTIN_SYSTEMS.map((s) => s.systemId);
    for (const id of ALL_SYSTEM_IDS) assert.ok(ids.includes(id), `golden systemId ${id} must persist`);
    for (const s of BUILTIN_SYSTEMS) {
      assert.equal(s.runtimeKind, "cartridge-machine", `${s.systemId}`);
      assert.equal(s.rocAppPlatform, false);
      assert.equal(s.cabinetRoute, `/try/system/${s.systemId}/`);
    }
    const base = structuredClone(BUILTIN_SYSTEMS[0]);
    const attempts = [
      { runtimeKind: "id-roc-platform", rocAppPlatform: true },
      { runtimeKind: "id-roc-platform", rocAppPlatform: true, rocPlatformConformance: { issue: "#21467", numerator: 1, denominator: 1 } },
      { runtimeKind: "id-roc-platform", rocAppPlatform: true, rocPlatformConformance: null },
      { runtimeKind: "id-roc-platform", rocAppPlatform: true, rocPlatformConformance: "yes" },
      { runtimeKind: "cartridge-machine", rocAppPlatform: true },
      { runtimeKind: "cartridge-machine", rocAppPlatform: "false" },
      { runtimeKind: "cartridge-machine", rocAppPlatform: 0 },
      { runtimeKind: "Cartridge-Machine", rocAppPlatform: false },
      { runtimeKind: "platform", rocAppPlatform: true },
      { runtimeKind: undefined, rocAppPlatform: false },
      { runtimeKind: "fixture-subset", rocAppPlatform: true },
    ];
    for (const a of attempts) {
      const d = { ...structuredClone(base), ...a };
      let r;
      assert.doesNotThrow(() => { r = validateSystemDescriptor(d); });
      assert.equal(r.ok, false, `must refuse ${JSON.stringify(a)}`);
    }
    for (const x of [null, undefined, 5, "x", [], new Proxy({}, { get() { throw new Error("t"); } })]) {
      let r;
      assert.doesNotThrow(() => { r = validateSystemDescriptor(x); });
      assert.equal(r.ok, false);
    }
    for (const id of [null, undefined, 5, {}, "__proto__", "constructor", "toString"]) {
      assert.equal(defaultRegistry.get(id), null, `registry.get(${String(id)})`);
      assert.equal(defaultRegistry.has(id), false);
    }
    // Registry output is immutable: nothing can flip the claim after the fact.
    const first = defaultRegistry.get("chip8");
    assert.throws(() => { "use strict"; first.rocAppPlatform = true; }, TypeError);
    assert.equal(defaultRegistry.get("chip8").rocAppPlatform, false);
  },
);
