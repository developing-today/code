// Tier 2 — Area 1: Shared Core & Registry Boundary, Negative & Seeded PBT Cases.
// Covers Contract #1, #2, #4 and Console Switcher adversarial bounds.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import {
  createSeededRng,
  importRepoModule,
  oracleName,
  repoPath,
} from "../helpers/env.mjs";

test(
  oracleName(
    "ORA-REG-CONTRACT1",
    "validateSystemDescriptor rejects NC/GPL SPDX, bad kebab-case, mismatched cabinetRoute, and non-positive limits",
  ),
  async () => {
    const { BUILTIN_SYSTEMS, validateSystemDescriptor } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const base = structuredClone(BUILTIN_SYSTEMS[0]);

    for (const badSpdx of [
      "CC-BY-NC-4.0",
      "CC-BY-NC-SA-4.0",
      "GPL-3.0-only",
      "LGPL-2.1-or-later",
      "AGPL-3.0-only",
      "SSPL-1.0",
      "BUSL-1.1",
      "MIT OR GPL-3.0-only",
      "proprietary",
      "unknown",
    ]) {
      const candidate = structuredClone(base);
      candidate.license.spdx = badSpdx;
      const res = validateSystemDescriptor(candidate);
      assert.equal(res.ok, false, `must reject forbidden SPDX '${badSpdx}'`);
    }

    const badKebab = structuredClone(base);
    badKebab.systemId = "Bad_System";
    badKebab.cabinetRoute = "/try/system/Bad_System/";
    assert.equal(validateSystemDescriptor(badKebab).ok, false);

    const badRoute = structuredClone(base);
    badRoute.cabinetRoute = "/try/system/other/";
    assert.equal(validateSystemDescriptor(badRoute).ok, false);

    for (const limitKey of [
      "maxRomBytes",
      "maxMemoryBytes",
      "maxFuelPerFrame",
      "targetHz",
      "width",
      "height",
    ]) {
      for (const badVal of [0, -1, Number.NaN, Number.POSITIVE_INFINITY]) {
        const badLim = structuredClone(base);
        badLim.limits[limitKey] = badVal;
        assert.equal(
          validateSystemDescriptor(badLim).ok,
          false,
          `must reject limits.${limitKey}=${String(badVal)}`,
        );
      }
    }
  },
);

test(
  oracleName(
    "ORA-REG-CONTRACT1",
    "PBT (seeded, 64 trials): checkSpdxPolicy rejects compound expressions containing any NC/GPL/forbidden token",
  ),
  async () => {
    const { ALLOWED_SPDX_TOKENS, checkSpdxPolicy } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const rng = createSeededRng(0x3181301);
    const forbidden = [
      "GPL-2.0-only",
      "GPL-3.0-or-later",
      "LGPL-2.1-only",
      "LGPL-3.0-only",
      "AGPL-3.0-only",
      "CC-BY-NC-4.0",
      "CC-BY-NC-SA-3.0",
      "CC-BY-NC-ND-4.0",
      "SSPL-1.0",
      "BUSL-1.1",
      "CommonsClause",
      "Proprietary",
      "Unlicensed",
    ];
    const ops = ["AND", "OR"];

    for (let i = 0; i < 64; i += 1) {
      const good = rng.pick(ALLOWED_SPDX_TOKENS);
      const bad = rng.pick(forbidden);
      const op = rng.pick(ops);
      const expr = i % 2 === 0 ? `(${good} ${op} ${bad})` : `${bad} ${op} ${good}`;
      const res = checkSpdxPolicy(expr);
      assert.equal(res.ok, false, `trial ${i}: must reject compound SPDX '${expr}'`);
    }
  },
);

test(
  oracleName(
    "ORA-MAN-CONTRACT2",
    "validateCartridgeManifest rejects impossible calendar dates, deepLink hash mismatch, and oversized sizeBytes",
  ),
  async () => {
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const { validateCartridgeManifest } = await importRepoModule(
      "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
    );
    const wasm4 = defaultRegistry.get("wasm4");
    const valid = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/wasm4/manifest.json"), "utf8"),
    )[0];

    for (const fakeDate of ["2026-02-30", "2025-02-29", "2026-13-01", "2026-00-10"]) {
      const c = structuredClone(valid);
      c.releaseDate = fakeDate;
      assert.equal(
        validateCartridgeManifest(c, wasm4).ok,
        false,
        `must reject invalid calendar date '${fakeDate}'`,
      );
    }

    const badLink = structuredClone(valid);
    badLink.deepLink = `/try/system/wasm4/cart/beacon/?sha256=${"0".repeat(12)}`;
    assert.equal(validateCartridgeManifest(badLink, wasm4).ok, false);

    const oversized = structuredClone(valid);
    oversized.sizeBytes = wasm4.limits.maxRomBytes + 1;
    assert.equal(validateCartridgeManifest(oversized, wasm4).ok, false);
  },
);

test(
  oracleName(
    "ORA-MAN-CONTRACT2",
    "validateCartridgeManifest rejects prototype-pollution keys and circular quirks objects",
  ),
  async () => {
    const { validateCartridgeManifest } = await importRepoModule(
      "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
    );
    const valid = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/wasm4/manifest.json"), "utf8"),
    )[0];

    for (const key of ["__proto__", "constructor", "prototype"]) {
      const poisoned = structuredClone(valid);
      poisoned.quirks = JSON.parse(`{"${key}":{"polluted":true}}`);
      assert.equal(
        validateCartridgeManifest(poisoned).ok,
        false,
        `must reject dangerous quirks key '${key}'`,
      );
    }

    const cyclic = structuredClone(valid);
    const loop = {};
    loop.self = loop;
    cyclic.quirks = loop;
    assert.equal(validateCartridgeManifest(cyclic).ok, false);
  },
);

test(
  oracleName(
    "ORA-SAV-CONTRACT4",
    "save-envelope rejects cross-system, cross-profile, and cross-digest restores without corrupting prior save",
  ),
  async () => {
    const { createSaveEnvelope, validateSaveEnvelope, createMemorySaveStore } =
      await importRepoModule("pkgs/id-explorer/platforms/save-envelope.mjs");

    const shaA = "1".repeat(64);
    const shaB = "2".repeat(64);
    const envA = createSaveEnvelope({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/beacon",
      sha256: shaA,
      stateVersion: 1,
      payload: { level: 9 },
    });
    const store = createMemorySaveStore();
    assert.equal(store.put(envA).ok, true);

    assert.equal(
      validateSaveEnvelope(envA, { systemId: "tic80", profileId: "wasm4-v1", sha256: shaA }).code,
      "system_mismatch",
    );
    assert.equal(
      validateSaveEnvelope(envA, { systemId: "wasm4", profileId: "wasm4-v2", sha256: shaA }).code,
      "profile_mismatch",
    );
    assert.equal(
      validateSaveEnvelope(envA, { systemId: "wasm4", profileId: "wasm4-v1", sha256: shaB }).code,
      "digest_mismatch",
    );

    // Invalid write attempt must leave existing save completely intact.
    const badPut = store.put({ ...envA, schema: "wrong.schema/v0" });
    assert.equal(badPut.ok, false);
    assert.equal(store.get("wasm4", "wasm4-v1", shaA).payload.level, 9);
  },
);

test(
  oracleName(
    "ORA-SAV-CONTRACT4",
    "migrateSaveEnvelope refuses future_state_version and missing_migration non-destructively",
  ),
  async () => {
    const { createSaveEnvelope, migrateSaveEnvelope } = await importRepoModule(
      "pkgs/id-explorer/platforms/save-envelope.mjs",
    );
    const futureEnv = createSaveEnvelope({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/beacon",
      sha256: "3".repeat(64),
      stateVersion: 5,
      payload: { marker: "future" },
    });

    const futureRes = migrateSaveEnvelope(futureEnv, { currentVersion: 2 });
    assert.equal(futureRes.ok, false);
    assert.equal(futureRes.code, "future_state_version");
    assert.equal(futureEnv.stateVersion, 5);
    assert.equal(futureEnv.payload.marker, "future");

    const oldEnv = createSaveEnvelope({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/beacon",
      sha256: "3".repeat(64),
      stateVersion: 1,
      payload: { marker: "v1" },
    });
    const missingMig = migrateSaveEnvelope(oldEnv, { currentVersion: 3, migrations: {} });
    assert.equal(missingMig.ok, false);
    assert.equal(missingMig.code, "missing_migration");
  },
);

test(
  oracleName(
    "ORA-SAV-CONTRACT4",
    "save-envelope rejects circular payload, >10,000 clone nodes, colon injection, and store_full overflow",
  ),
  async () => {
    const { buildSaveKey, createSaveEnvelope, validateSaveEnvelope, createMemorySaveStore } =
      await importRepoModule("pkgs/id-explorer/platforms/save-envelope.mjs");

    // Colon injection in key components
    assert.throws(() => buildSaveKey("wasm4:evil", "wasm4-v1", "a".repeat(64)));
    assert.throws(() => buildSaveKey("wasm4", "v1:extra", "a".repeat(64)));
    assert.throws(() => buildSaveKey("wasm4", "wasm4-v1", "not-a-sha256"));

    // Circular payload
    const circ = {};
    circ.self = circ;
    const circRes = validateSaveEnvelope({
      schema: "id.vm-save/v1",
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/x",
      sha256: "a".repeat(64),
      stateVersion: 1,
      payload: circ,
    });
    assert.equal(circRes.ok, false);
    assert.equal(circRes.code, "circular_payload");

    // >10,000 clone nodes
    const huge = Array.from({ length: 10050 }, (_, i) => ({ i }));
    const hugeRes = validateSaveEnvelope({
      schema: "id.vm-save/v1",
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: "wasm4/x",
      sha256: "a".repeat(64),
      stateVersion: 1,
      payload: huge,
    });
    assert.equal(hugeRes.ok, false);
    assert.equal(hugeRes.code, "payload_too_complex");

    // Bounded memory store overflow
    const smallStore = createMemorySaveStore({ maxEntries: 1 });
    assert.equal(
      smallStore.put(
        createSaveEnvelope({
          systemId: "wasm4",
          profileId: "wasm4-v1",
          cartId: "wasm4/a",
          sha256: "a".repeat(64),
          payload: { n: 1 },
        }),
      ).ok,
      true,
    );
    const overflow = smallStore.put(
      createSaveEnvelope({
        systemId: "wasm4",
        profileId: "wasm4-v1",
        cartId: "wasm4/b",
        sha256: "b".repeat(64),
        payload: { n: 2 },
      }),
    );
    assert.equal(overflow.ok, false);
    assert.equal(overflow.code, "store_full");
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "PBT (seeded): parseConsoleRoute rejects path traversal, encoded separators, duplicate/invalid sha256, and unknown query params",
  ),
  async () => {
    const { parseConsoleRoute } = await importRepoModule(
      "pkgs/id-explorer/platforms/console-switcher.mjs",
    );
    const rng = createSeededRng(0x3181302);

    const maliciousRoutes = [
      ["/try/system/../admin/", ""],
      ["/try/system/%2e%2e/admin/", ""],
      ["/try/system/wasm4%2fcart/", ""],
      ["/try/system/wasm4\\cart/", ""],
      ["/try/system/wasm4%5ccart/", ""],
      ["/try/system/wasm4/cart/beacon/", "?sha256=abcdef12&sha256=abcdef12"],
      ["/try/system/wasm4/cart/beacon/", "?sha256=1234567"],
      ["/try/system/wasm4/cart/beacon/", `?sha256=${"a".repeat(65)}`],
      ["/try/system/wasm4/cart/beacon/", "?sha256=ABCDEF12"],
      ["/try/system/wasm4/cart/beacon/", "?sha256=abcdef12&evil=1"],
      ["/try/player/?app=chip8", ""],
    ];
    for (const [pathname, search] of maliciousRoutes) {
      assert.equal(
        parseConsoleRoute(pathname, search).ok,
        false,
        `must reject malicious route '${pathname}${search}'`,
      );
    }

    // Seeded fuzzing of random non-hex / wrong-length sha256 prefixes.
    for (let i = 0; i < 40; i += 1) {
      const badLen = i % 2 === 0 ? rng.int(1, 7) : rng.int(65, 80);
      const prefix = rng.hex(badLen);
      assert.equal(
        parseConsoleRoute("/try/system/wasm4/cart/beacon/", `?sha256=${prefix}`).ok,
        false,
        `trial ${i}: must reject sha256 length ${badLen}`,
      );
    }
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "console-switcher atomic rollback preserves active adapter when next ROM fails validation or reuses adapter instance",
  ),
  async () => {
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const { createCartridgeCatalog } = await importRepoModule(
      "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
    );
    const { createConsoleSwitcher } = await importRepoModule(
      "pkgs/id-explorer/platforms/console-switcher.mjs",
    );
    const { createWasm4Adapter } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapters/wasm4.mjs",
    );

    const fixDir = repoPath("pkgs/id-explorer/platforms/fixtures/wasm4");
    const entries = JSON.parse(readFileSync(path.join(fixDir, "manifest.json"), "utf8"));
    const beaconBytes = new Uint8Array(readFileSync(path.join(fixDir, "beacon.wasm")));
    const badImportBytes = new Uint8Array(readFileSync(path.join(fixDir, "bad-import.wasm")));

    const catalog = createCartridgeCatalog(entries, defaultRegistry);
    const switcher = createConsoleSwitcher({
      registry: defaultRegistry,
      catalog,
      adapterFactories: { wasm4: (desc) => createWasm4Adapter(desc) },
    });

    assert.equal(
      switcher.switchTo({ systemId: "wasm4", cartridgeId: "wasm4/beacon", romBytes: beaconBytes }).ok,
      true,
    );
    const activeBefore = switcher.getState().adapter;
    activeBefore.runFrame();
    const frameCountBefore = activeBefore.getDiagnostics().frameCount;

    // Switching to invalid ROM must fail AND preserve active adapter untouched.
    const badSwitch = switcher.switchTo({ systemId: "wasm4", romBytes: badImportBytes });
    assert.equal(badSwitch.ok, false);
    assert.equal(switcher.getState().adapter, activeBefore);
    assert.equal(switcher.getState().adapter.getDiagnostics().loaded, true);
    assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, frameCountBefore);

    // Reusing the same adapter instance must also fail atomically.
    const sharedAdapter = createWasm4Adapter();
    const reuseSwitcher = createConsoleSwitcher({
      registry: defaultRegistry,
      catalog,
      adapterFactories: { wasm4: () => sharedAdapter },
    });
    assert.equal(
      reuseSwitcher.switchTo({ systemId: "wasm4", cartridgeId: "wasm4/beacon", romBytes: beaconBytes }).ok,
      true,
    );
    const reuseRes = reuseSwitcher.switchTo({
      systemId: "wasm4",
      cartridgeId: "wasm4/beacon",
      romBytes: beaconBytes,
    });
    assert.equal(reuseRes.ok, false);
    assert.equal(reuseRes.code, "reused_adapter_instance");
  },
);
