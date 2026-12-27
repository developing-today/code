import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { createChip8Adapter } from "../adapters/chip8.mjs";
import { createWasm4Adapter } from "../adapters/wasm4.mjs";
import { createCartridgeCatalog } from "../cartridge-manifest.mjs";
import {
  buildCartRoute,
  buildSystemRoute,
  createConsoleSwitcher,
  parseConsoleRoute,
} from "../console-switcher.mjs";
import { buildSaveKey, createMemorySaveStore, createSaveEnvelope } from "../save-envelope.mjs";
import { sha256Hex } from "../sha256.mjs";
import { defaultRegistry } from "../system-registry.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/wasm4");
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));
const beaconBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.wasm")));
const counterBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "counter-save.wasm")));
const badImportBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-import.wasm")));

test("route helpers round-trip valid routes and reject traversal/malformed input (oracle: route contract)", () => {
  const sysRoute = buildSystemRoute("wasm4");
  assert.equal(sysRoute, "/try/system/wasm4/");
  assert.deepEqual(parseConsoleRoute(sysRoute), {
    ok: true,
    value: { kind: "system", systemId: "wasm4", slug: null, sha256Prefix: null },
  });

  const cartRoute = buildCartRoute("wasm4", "beacon", "f5bfd2be3af8");
  assert.equal(cartRoute, "/try/system/wasm4/cart/beacon/?sha256=f5bfd2be3af8");
  assert.deepEqual(parseConsoleRoute("/try/system/wasm4/cart/beacon/", "?sha256=f5bfd2be3af8"), {
    ok: true,
    value: { kind: "cart", systemId: "wasm4", slug: "beacon", sha256Prefix: "f5bfd2be3af8" },
  });

  for (const [p, q] of [
    ["/try/system/../admin/", ""],
    ["/try/system/wasm4/cart/%2e%2e/", ""],
    ["/try/system/wasm4/cart/beacon/", "?sha256=short"],
    ["/try/system/wasm4/", "?evil=1"],
    ["/try/system/wasm4/", "?sha256=f5bfd2be3af8&sha256=09aa27bbb7e3"],
  ]) {
    assert.equal(parseConsoleRoute(p, q).ok, false, `should reject ${p}${q}`);
  }
});

test("consoleSwitcher saves prior cart, ejects cleanly, isolates saves, and refuses invalid switch non-destructively (oracle: switcher invariants)", () => {
  const catalog = createCartridgeCatalog(manifest, defaultRegistry);
  let ejectCalls = 0;
  const switcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    adapterFactories: {
      wasm4: (sys) => {
        const inner = createWasm4Adapter(sys);
        return {
          ...inner,
          eject: () => {
            ejectCalls += 1;
            return inner.eject();
          },
        };
      },
    },
  });

  assert.equal(switcher.listSupportedCarts("wasm4").length, 2);

  // Load counter-save, increment twice so diskw persists counter=2.
  const first = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/counter-save",
    romBytes: counterBytes,
  });
  assert.equal(first.ok, true);
  assert.equal(first.restored, false);

  const counterAdapter = switcher.getState().adapter;
  counterAdapter.keyDown("z");
  counterAdapter.runFrame();
  counterAdapter.keyUp("z");
  counterAdapter.runFrame();
  counterAdapter.keyDown("z");
  counterAdapter.runFrame();
  const savedDiskBeforeSwitch = counterAdapter.getDiskBuffer();
  assert.equal(savedDiskBeforeSwitch[0], 2);

  // Failed switch (disallowed import) must NOT eject active cartridge!
  const badSwitch = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: null,
    romBytes: badImportBytes,
  });
  assert.equal(badSwitch.ok, false);
  assert.equal(ejectCalls, 0);
  assert.equal(switcher.getState().cartridge?.cartridgeId, "wasm4/counter-save");

  // Switch to beacon: saves counter-save & ejects it.
  const second = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/beacon",
    romBytes: beaconBytes,
  });
  assert.equal(second.ok, true);
  assert.equal(ejectCalls, 1);
  assert.equal(switcher.getSaveStore().size(), 1);
  assert.equal(switcher.getState().adapter.getDiskBuffer()[0], 0);

  // Switch back to counter-save: automatically restores counter=2 from isolated save store!
  const third = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/counter-save",
    romBytes: counterBytes,
  });
  assert.equal(third.ok, true);
  assert.equal(third.restored, true);
  assert.equal(ejectCalls, 2);
  assert.equal(switcher.getState().adapter.getDiskBuffer()[0], 2);
});

test("consoleSwitcher fails closed when validate() omits digest (oracle: Contract #3 fail-closed digest check)", () => {
  const catalog = createCartridgeCatalog(manifest, defaultRegistry);
  const switcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    adapterFactories: {
      wasm4: (sys) => {
        const inner = createWasm4Adapter(sys);
        return {
          ...inner,
          validate: () => ({ ok: true, profileId: "default" }), // missing digest!
        };
      },
    },
  });
  const res = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/beacon",
    romBytes: beaconBytes,
  });
  assert.equal(res.ok, false);
  assert.equal(res.code, "digest_mismatch");
  assert.equal(switcher.getState().adapter, null);
});

test("consoleSwitcher switchTo() is atomic on missing-export WASM and trapping start() (oracle: active cart preservation)", () => {
  const catalog = createCartridgeCatalog(manifest, defaultRegistry);
  // Valid header-only WASM with no start/update exports.
  const noExportsWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  // Valid WASM exporting start() that executes unreachable (0x00).
  const trapWasm = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type () -> ()
    0x03, 0x02, 0x01, 0x00, // func 0 type 0
    0x07, 0x09, 0x01, 0x05, 0x73, 0x74, 0x61, 0x72, 0x74, 0x00, 0x00, // export "start"
    0x0a, 0x05, 0x01, 0x03, 0x00, 0x00, 0x0b, // code: unreachable
  ]);

  let ejectCalls = 0;
  const switcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    adapterFactories: {
      wasm4: (sys) => {
        const inner = createWasm4Adapter(sys);
        return {
          ...inner,
          eject: () => {
            ejectCalls += 1;
            return inner.eject();
          },
        };
      },
    },
  });

  assert.equal(
    switcher.switchTo({ systemId: "wasm4", cartridgeId: "wasm4/beacon", romBytes: beaconBytes }).ok,
    true
  );
  switcher.getState().adapter.runFrame();
  assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, 1);

  const noExpRes = switcher.switchTo({ systemId: "wasm4", cartridgeId: null, romBytes: noExportsWasm });
  assert.equal(noExpRes.ok, false);
  assert.equal(noExpRes.code, "missing_entrypoints");
  assert.equal(ejectCalls, 0);
  assert.equal(switcher.getState().cartridge?.cartridgeId, "wasm4/beacon");
  assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, 1);

  const trapRes = switcher.switchTo({ systemId: "wasm4", cartridgeId: null, romBytes: trapWasm });
  assert.equal(trapRes.ok, false);
  assert.equal(trapRes.code, "wasm_trap");
  assert.equal(ejectCalls, 0);
  assert.equal(switcher.getState().cartridge?.cartridgeId, "wasm4/beacon");
  assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, 1);
});

test("consoleSwitcher surfaces saveError on store_full instead of silently dropping save failure (oracle: save store error propagation)", async () => {
  const { createMemorySaveStore } = await import("../save-envelope.mjs");
  const catalog = createCartridgeCatalog(manifest, defaultRegistry);
  const tinyStore = createMemorySaveStore({ maxEntries: 1 });
  const switcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    saveStore: tinyStore,
    adapterFactories: { wasm4: (sys) => createWasm4Adapter(sys) },
  });

  assert.equal(
    switcher.switchTo({ systemId: "wasm4", cartridgeId: "wasm4/beacon", romBytes: beaconBytes }).ok,
    true
  );
  // First switch saves beacon (fills maxEntries=1).
  const s1 = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/counter-save",
    romBytes: counterBytes,
  });
  assert.equal(s1.ok, true);
  assert.equal(s1.saveError, undefined);
  assert.equal(tinyStore.size(), 1);

  // Second switch cannot save counter-save -> saveError.code must be store_full!
  const s2 = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/beacon",
    romBytes: beaconBytes,
  });
  assert.equal(s2.ok, true);
  assert.equal(s2.saveError?.code, "store_full");
});

test("consoleSwitcher fails closed on reused singleton adapter, throwing validate(), and custom ROM missing digest (oracle: Contract #3 atomic switch invariants)", () => {
  const catalog = createCartridgeCatalog(manifest, defaultRegistry);
  const singleton = createWasm4Adapter(defaultRegistry.get("wasm4"));
  const singletonSwitcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    adapterFactories: { wasm4: () => singleton },
  });
  assert.equal(
    singletonSwitcher.switchTo({
      systemId: "wasm4",
      cartridgeId: "wasm4/beacon",
      romBytes: beaconBytes,
    }).ok,
    true
  );
  const reused = singletonSwitcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/counter-save",
    romBytes: counterBytes,
  });
  assert.equal(reused.ok, false);
  assert.equal(reused.code, "reused_adapter_instance");
  assert.equal(singletonSwitcher.getState().cartridge?.cartridgeId, "wasm4/beacon");

  let shouldThrow = false;
  let omitDigest = false;
  const switcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    adapterFactories: {
      wasm4: (sys) => {
        const inner = createWasm4Adapter(sys);
        return {
          ...inner,
          validate: (bytes) => {
            if (shouldThrow) throw new Error("boom in validate");
            if (omitDigest) return { ok: true, profileId: sys.profileId };
            return inner.validate(bytes);
          },
        };
      },
    },
  });
  assert.equal(
    switcher.switchTo({
      systemId: "wasm4",
      cartridgeId: "wasm4/beacon",
      romBytes: beaconBytes,
    }).ok,
    true
  );

  shouldThrow = true;
  const threwRes = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: null,
    romBytes: counterBytes,
  });
  assert.equal(threwRes.ok, false);
  assert.equal(threwRes.code, "validate_threw");
  assert.equal(switcher.getState().cartridge?.cartridgeId, "wasm4/beacon");

  shouldThrow = false;
  omitDigest = true;
  const missingDigestRes = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: null,
    romBytes: counterBytes,
  });
  assert.equal(missingDigestRes.ok, false);
  assert.equal(missingDigestRes.code, "invalid_digest");
  assert.equal(switcher.getState().cartridge?.cartridgeId, "wasm4/beacon");
});

test("consoleSwitcher ejectActive() surfaces saveError on store_full and reports ejected=false when idle (oracle: save store error propagation)", async () => {
  const { createMemorySaveStore } = await import("../save-envelope.mjs");
  const catalog = createCartridgeCatalog(manifest, defaultRegistry);
  const tinyStore = createMemorySaveStore({ maxEntries: 1 });
  const switcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    saveStore: tinyStore,
    adapterFactories: { wasm4: (sys) => createWasm4Adapter(sys) },
  });

  assert.deepEqual(switcher.ejectActive(), { ok: true, ejected: false });

  assert.equal(
    switcher.switchTo({
      systemId: "wasm4",
      cartridgeId: "wasm4/beacon",
      romBytes: beaconBytes,
    }).ok,
    true
  );
  assert.equal(
    switcher.switchTo({
      systemId: "wasm4",
      cartridgeId: "wasm4/counter-save",
      romBytes: counterBytes,
    }).ok,
    true
  );
  assert.equal(tinyStore.size(), 1);

  const ejectRes = switcher.ejectActive();
  assert.equal(ejectRes.ok, true);
  assert.equal(ejectRes.ejected, true);
  assert.equal(ejectRes.saveError?.code, "store_full");
  assert.equal(switcher.getState().adapter, null);
});

test("consoleSwitcher restores superchip and xochip saves under defaultRegistry with zero cross-profile contamination (oracle: BUG-T3-1 save lookup identity)", () => {
  const chip8FixturesDir = path.resolve(here, "../fixtures/chip8");
  const chip8Manifest = JSON.parse(
    fs.readFileSync(path.join(chip8FixturesDir, "manifest.json"), "utf8"),
  );
  const baseSmokeBytes = new Uint8Array(
    fs.readFileSync(path.join(chip8FixturesDir, "base_smoke.ch8")),
  );
  const schipBytes = new Uint8Array(
    fs.readFileSync(path.join(chip8FixturesDir, "schip_hires_smoke.ch8")),
  );
  const xochipBytes = new Uint8Array(
    fs.readFileSync(path.join(chip8FixturesDir, "xochip_dualplane_smoke.ch8")),
  );

  // Transparent Game.roc JSON lifecycle protocol harness (mirrors chip8-console.test.mjs).
  const createChip8ProtocolHost = () => {
    const validProfiles = new Set(["chip8", "superchip", "xochip"]);
    let state = {
      cart_id: "",
      cart_digest: "",
      cart_profile: "chip8",
      cart_rom: "",
      running: false,
      halted: false,
      error: "",
      pc: 512,
      cycles: 0,
      dt: 0,
      st: 0,
      sp: 0,
      tickrate: 10,
      hires: false,
      planes: 1,
      pitch: 64,
      audio_pattern: "00".repeat(16),
      rpl: Array(16).fill(0),
      keys: Array(16).fill(0),
    };
    return {
      executionTier: "protocol-spy",
      dispatch(raw) {
        const msg = JSON.parse(raw);
        if (msg.kind === "LoadHex") {
          const prof = msg.profile || "chip8";
          if (!validProfiles.has(prof)) {
            state = { ...state, error: "unsupported_profile" };
            return;
          }
          state = {
            ...state,
            cart_id: msg.id ?? "",
            cart_digest: msg.digest ?? "",
            cart_profile: prof,
            cart_rom: msg.hex ?? "",
            running: false,
            halted: false,
            error: "",
            pc: 512,
            cycles: 0,
            hires: prof !== "chip8",
            planes: prof === "xochip" ? 2 : 1,
          };
        } else if (msg.kind === "Step") {
          const n = Math.max(1, msg.count ?? 1);
          state = { ...state, pc: state.pc + 2 * n, cycles: state.cycles + n };
        } else if (msg.kind === "Pause") {
          state = { ...state, running: false };
        } else if (msg.kind === "Eject") {
          state = { ...state, cart_id: "", cart_digest: "", cart_rom: "", running: false, cycles: 0 };
        }
      },
      records: () =>
        JSON.stringify({
          halted: state.halted,
          error: state.error || null,
          v: Array(16).fill(0),
          i: 0,
          pc: state.pc,
          sp: state.sp,
          dt: state.dt,
          st: state.st,
          lit_pixels: 0,
          cycles: state.cycles,
          cart_id: state.cart_id,
          cart_digest: state.cart_digest,
          cart_profile: state.cart_profile,
          running: state.running,
          tickrate: state.tickrate,
          has_cart: state.cart_rom.length > 0,
          supported_profiles: ["chip8", "superchip", "xochip"],
          hires: state.hires,
          fb_w: state.hires ? 128 : 64,
          fb_h: state.hires ? 64 : 32,
          mem_size: state.cart_profile === "xochip" ? 65536 : 4096,
          max_rom_bytes: (state.cart_profile === "xochip" ? 65536 : 4096) - 512,
          planes: state.planes,
          pitch: state.pitch,
          audio_pattern: state.audio_pattern,
          rpl: state.rpl,
        }),
      snapshot: () =>
        JSON.stringify({
          v_ver: state.cart_profile === "chip8" ? 2 : 3,
          ...state,
          rpl: "00".repeat(16),
        }),
      restore(raw) {
        const doc = JSON.parse(raw);
        if (state.cart_rom.length > 0 && doc.cart_profile !== state.cart_profile) {
          state = { ...state, error: "profile_mismatch" };
          return;
        }
        state = {
          ...state,
          cart_id: doc.cart_id,
          cart_digest: doc.cart_digest,
          cart_profile: doc.cart_profile,
          cart_rom: doc.cart_rom,
          pc: doc.pc,
          cycles: doc.cycles,
          hires: doc.hires,
          planes: doc.planes,
          error: "",
        };
      },
    };
  };

  const catalog = createCartridgeCatalog([...manifest, ...chip8Manifest], defaultRegistry);
  const switcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    adapterFactories: {
      chip8: (sys) =>
        createChip8Adapter({ descriptor: sys, profileId: sys.profileId, host: createChip8ProtocolHost() }),
      superchip: (sys) =>
        createChip8Adapter({ descriptor: sys, profileId: sys.profileId, host: createChip8ProtocolHost() }),
      xochip: (sys) =>
        createChip8Adapter({ descriptor: sys, profileId: sys.profileId, host: createChip8ProtocolHost() }),
      wasm4: (sys) => createWasm4Adapter(sys),
    },
  });

  // 1. superchip -> wasm4 -> superchip must restore saved cycles under defaultRegistry.
  const sc1 = switcher.switchTo({
    systemId: "superchip",
    cartridgeId: "superchip/schip-hires-smoke",
    romBytes: schipBytes,
  });
  assert.equal(sc1.ok, true);
  assert.equal(sc1.restored, false);
  for (let i = 0; i < 5; i += 1) switcher.getState().adapter.step();
  assert.equal(switcher.getState().adapter.getDiagnostics().cycles, 5);

  const w1 = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/beacon",
    romBytes: beaconBytes,
  });
  assert.equal(w1.ok, true);

  const sc2 = switcher.switchTo({
    systemId: "superchip",
    cartridgeId: "superchip/schip-hires-smoke",
    romBytes: schipBytes,
  });
  assert.equal(sc2.ok, true);
  assert.equal(sc2.restored, true, "superchip save must auto-restore on return under defaultRegistry");
  assert.equal(switcher.getState().adapter.getDiagnostics().cycles, 5);

  // 2. xochip -> wasm4 -> xochip must restore saved cycles under defaultRegistry.
  const xo1 = switcher.switchTo({
    systemId: "xochip",
    cartridgeId: "xochip/xochip-dualplane-smoke",
    romBytes: xochipBytes,
  });
  assert.equal(xo1.ok, true);
  assert.equal(xo1.restored, false);
  for (let i = 0; i < 9; i += 1) switcher.getState().adapter.step();
  assert.equal(switcher.getState().adapter.getDiagnostics().cycles, 9);

  assert.equal(
    switcher.switchTo({ systemId: "wasm4", cartridgeId: "wasm4/beacon", romBytes: beaconBytes }).ok,
    true,
  );

  const xo2 = switcher.switchTo({
    systemId: "xochip",
    cartridgeId: "xochip/xochip-dualplane-smoke",
    romBytes: xochipBytes,
  });
  assert.equal(xo2.ok, true);
  assert.equal(xo2.restored, true, "xochip save must auto-restore on return under defaultRegistry");
  assert.equal(switcher.getState().adapter.getDiagnostics().cycles, 9);

  // 3. Identical ROM bytes across chip8 / superchip / xochip stay strictly isolated with zero cross-contamination.
  const baseSha = sha256Hex(baseSmokeBytes);
  const stepsByProfile = [
    ["chip8", 3],
    ["superchip", 7],
    ["xochip", 11],
  ];
  for (const [sysId, count] of stepsByProfile) {
    const sw = switcher.switchTo({ systemId: sysId, cartridgeId: null, romBytes: baseSmokeBytes });
    assert.equal(sw.ok, true);
    assert.equal(sw.restored, false, `${sysId} must not inherit another profile's save for identical ROM bytes`);
    for (let i = 0; i < count; i += 1) switcher.getState().adapter.step();
    assert.equal(switcher.getState().adapter.getDiagnostics().cycles, count);
  }
  assert.equal(switcher.saveActive().ok, true);

  const keys = switcher.getSaveStore().keys();
  for (const [sysId] of stepsByProfile) {
    assert.ok(
      keys.includes(buildSaveKey("chip8", sysId, baseSha)),
      `expected isolated save key for chip8/${sysId}`,
    );
  }

  for (const [sysId, expectedCycles] of stepsByProfile) {
    const ret = switcher.switchTo({ systemId: sysId, cartridgeId: null, romBytes: baseSmokeBytes });
    assert.equal(ret.ok, true);
    assert.equal(ret.restored, true, `${sysId} must restore its own isolated save`);
    assert.equal(
      switcher.getState().adapter.getDiagnostics().cycles,
      expectedCycles,
      `${sysId} must restore exact cycle count without sibling contamination`,
    );
  }
});

test("consoleSwitcher blocks cross-system and cross-profile save hijacking pre-commit without ejecting active cart (oracle: F1-A save isolation boundary)", () => {
  const catalog = createCartridgeCatalog(manifest, defaultRegistry);
  const saveStore = createMemorySaveStore();
  const beaconSha = sha256Hex(beaconBytes);
  const wasm4Desc = defaultRegistry.get("wasm4");
  const ticDesc = defaultRegistry.get("tic80");
  const chip8Desc = defaultRegistry.get("chip8");

  // Seed private saves for tic80, chip8, and cross-family (tic80/wasm4-v1) under the same ROM SHA-256.
  const ticEnv = createSaveEnvelope({
    systemId: ticDesc.systemId,
    profileId: ticDesc.profileId,
    cartId: "tic80/private-cart",
    sha256: beaconSha,
    stateVersion: 1,
    payload: { secret: "TIC80_PRIVATE_SAVE_STATE" },
  });
  assert.equal(saveStore.put(ticEnv).ok, true);

  const chip8Env = createSaveEnvelope({
    systemId: chip8Desc.systemId,
    profileId: chip8Desc.profileId,
    cartId: "chip8/private-cart",
    sha256: beaconSha,
    stateVersion: 1,
    payload: { secret: "CHIP8_CLASSIC_SAVE" },
  });
  assert.equal(saveStore.put(chip8Env).ok, true);

  const ticCrossFamilyEnv = createSaveEnvelope({
    systemId: ticDesc.systemId,
    profileId: wasm4Desc.profileId,
    cartId: "tic80/cross-family-probe",
    sha256: beaconSha,
    stateVersion: 1,
    payload: { secret: "TIC80_CROSS_FAMILY_SAVE" },
  });
  assert.equal(saveStore.put(ticCrossFamilyEnv).ok, true);

  let ejectCalls = 0;
  let wasm4SpoofDesc = null;
  let restoredPayloads = [];

  const wrapWithDescriptor = (baseAdapter, spoofDesc) => ({
    ...baseAdapter,
    describe: () => spoofDesc,
    getDiagnostics: () => ({
      ...baseAdapter.getDiagnostics(),
      runtimeId: spoofDesc.runtimeId,
      systemId: spoofDesc.systemId,
      profileId: spoofDesc.profileId,
      stepMode: spoofDesc.capabilities.stepMode,
    }),
    restore: (env) => {
      restoredPayloads.push(env);
      return { ok: true };
    },
  });

  const switcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    saveStore,
    adapterFactories: {
      wasm4: (sys) => {
        const inner = createWasm4Adapter(sys);
        if (wasm4SpoofDesc) {
          return wrapWithDescriptor(inner, wasm4SpoofDesc);
        }
        return {
          ...inner,
          eject: () => {
            ejectCalls += 1;
            return inner.eject();
          },
        };
      },
      superchip: () => {
        // Misconfigured/hostile superchip adapter returning valid chip8 descriptor.
        const inner = createWasm4Adapter(defaultRegistry.get("wasm4"));
        return wrapWithDescriptor(inner, chip8Desc);
      },
    },
  });

  // Boot legitimate active wasm4 cartridge first and persist its save.
  const initRes = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/beacon",
    romBytes: beaconBytes,
  });
  assert.equal(initRes.ok, true);
  const activeAdapterBefore = switcher.getState().adapter;
  activeAdapterBefore.runFrame();
  const framesBefore = activeAdapterBefore.getDiagnostics().frameCount;
  assert.equal(switcher.saveActive().ok, true);
  const wasm4SaveBefore = structuredClone(
    saveStore.get(wasm4Desc.systemId, wasm4Desc.profileId, beaconSha),
  );
  assert.ok(wasm4SaveBefore, "expected active wasm4 save before hijack attempts");

  // 1. Cross-system hijack: wasm4 factory returns valid tic80 descriptor.
  wasm4SpoofDesc = ticDesc;
  const crossSysRes = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: null,
    romBytes: beaconBytes,
  });
  assert.equal(crossSysRes.ok, false);
  assert.equal(crossSysRes.code, "adapter_system_mismatch");
  assert.equal(ejectCalls, 0, "cross-system mismatch must fail pre-commit without ejecting active cart");
  assert.equal(switcher.getState().adapter, activeAdapterBefore);
  assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, framesBefore);
  assert.equal(restoredPayloads.length, 0, "tic80 private save must never be handed to wasm4 adapter");
  assert.deepEqual(
    saveStore.get(ticDesc.systemId, ticDesc.profileId, beaconSha)?.payload,
    { secret: "TIC80_PRIVATE_SAVE_STATE" },
  );
  assert.deepEqual(
    saveStore.get(wasm4Desc.systemId, wasm4Desc.profileId, beaconSha),
    wasm4SaveBefore,
  );

  // 2. Cross-profile hijack: superchip factory returns valid chip8 descriptor on same ROM SHA.
  const crossProfRes = switcher.switchTo({
    systemId: "superchip",
    cartridgeId: null,
    romBytes: beaconBytes,
  });
  assert.equal(crossProfRes.ok, false);
  assert.equal(crossProfRes.code, "adapter_system_mismatch");
  assert.equal(ejectCalls, 0, "cross-profile mismatch must fail pre-commit without ejecting active cart");
  assert.equal(switcher.getState().adapter, activeAdapterBefore);
  assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, framesBefore);
  assert.equal(restoredPayloads.length, 0, "chip8 save must never be handed to superchip adapter");
  assert.deepEqual(
    saveStore.get(chip8Desc.systemId, chip8Desc.profileId, beaconSha)?.payload,
    { secret: "CHIP8_CLASSIC_SAVE" },
  );
  assert.deepEqual(
    saveStore.get(wasm4Desc.systemId, wasm4Desc.profileId, beaconSha),
    wasm4SaveBefore,
  );

  // 3. Cross-family systemId hijack (isolated !sameFamily guard): same runtimeId & profileId,
  // cross-family systemId ("tic80") with matching cabinetRoute so validateSystemDescriptor passes.
  wasm4SpoofDesc = {
    ...wasm4Desc,
    systemId: "tic80",
    cabinetRoute: "/try/system/tic80/",
  };
  const crossFamilyRes = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: null,
    romBytes: beaconBytes,
  });
  assert.equal(crossFamilyRes.ok, false);
  assert.equal(crossFamilyRes.code, "adapter_system_mismatch");
  assert.equal(ejectCalls, 0, "cross-family systemId mismatch must fail pre-commit without ejecting active cart");
  assert.equal(switcher.getState().adapter, activeAdapterBefore);
  assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, framesBefore);
  assert.equal(restoredPayloads.length, 0, "cross-family spoof must never restore another system's save");
  assert.deepEqual(
    saveStore.get(ticDesc.systemId, wasm4Desc.profileId, beaconSha)?.payload,
    { secret: "TIC80_CROSS_FAMILY_SAVE" },
  );
  assert.deepEqual(
    saveStore.get(wasm4Desc.systemId, wasm4Desc.profileId, beaconSha),
    wasm4SaveBefore,
  );

  // 4. Spoofed runtimeId hijack (isolated descRuntimeId !== targetSys.runtimeId guard):
  // same systemId & profileId, spoofed runtimeId ("tic80-lua-subset").
  wasm4SpoofDesc = {
    ...wasm4Desc,
    runtimeId: "tic80-lua-subset",
  };
  const spoofRuntimeRes = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: null,
    romBytes: beaconBytes,
  });
  assert.equal(spoofRuntimeRes.ok, false);
  assert.equal(spoofRuntimeRes.code, "adapter_system_mismatch");
  assert.equal(ejectCalls, 0, "spoofed runtimeId mismatch must fail pre-commit without ejecting active cart");
  assert.equal(switcher.getState().adapter, activeAdapterBefore);
  assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, framesBefore);
  assert.equal(restoredPayloads.length, 0, "spoofed runtimeId must never trigger save restore");
  assert.deepEqual(
    saveStore.get(wasm4Desc.systemId, wasm4Desc.profileId, beaconSha),
    wasm4SaveBefore,
  );
});

test("consoleSwitcher fails cleanly with zero uncaught throws on TOCTOU describe(), invalid save-key segments, throwing snapshot(), throwing saveStore.get(), and throwing restore() (oracle: F1-B/F1-C fault containment)", () => {
  const catalog = createCartridgeCatalog(manifest, defaultRegistry);
  const baseStore = createMemorySaveStore();

  let ejectCalls = 0;
  let mode = "normal";
  let activeSnapshotThrows = false;
  let storeGetThrows = false;

  const wrappedStore = Object.freeze({
    put: (env) => baseStore.put(env),
    get: (sysId, profId, sha) => {
      if (storeGetThrows) throw new Error("saveStore.get exploded");
      return baseStore.get(sysId, profId, sha);
    },
    has: (sysId, profId, sha) => baseStore.has(sysId, profId, sha),
    delete: (sysId, profId, sha) => baseStore.delete(sysId, profId, sha),
    keys: () => baseStore.keys(),
    size: () => baseStore.size(),
  });

  const switcher = createConsoleSwitcher({
    registry: defaultRegistry,
    catalog,
    saveStore: wrappedStore,
    adapterFactories: {
      wasm4: (sys) => {
        const inner = createWasm4Adapter(sys);
        let descCalls = 0;
        const currentMode = mode;
        return {
          ...inner,
          describe: () => {
            descCalls += 1;
            if (descCalls === 1) return inner.describe();
            if (currentMode === "describe_throw_2") {
              throw new Error("TOCTOU describe #2 boom");
            }
            if (currentMode === "bad_ws") {
              return { ...inner.describe(), systemId: "   " };
            }
            if (currentMode === "bad_colon") {
              return { ...inner.describe(), systemId: "wasm4:evil" };
            }
            if (currentMode === "bad_upper") {
              return { ...inner.describe(), profileId: "WASM4-V1" };
            }
            if (currentMode === "bad_null") {
              return null;
            }
            return inner.describe();
          },
          snapshot: () => {
            if (activeSnapshotThrows) throw new Error("snapshot boom");
            return inner.snapshot();
          },
          restore: (env) => {
            if (currentMode === "restore_throws") throw new Error("restore boom");
            return inner.restore(env);
          },
          eject: () => {
            ejectCalls += 1;
            return inner.eject();
          },
        };
      },
    },
  });

  // Boot active beacon cart cleanly.
  assert.equal(
    switcher.switchTo({ systemId: "wasm4", cartridgeId: "wasm4/beacon", romBytes: beaconBytes }).ok,
    true,
  );
  const activeBefore = switcher.getState().adapter;

  // 1. TOCTOU call #2 throwing describe() fails pre-commit with adapter_describe_failed.
  mode = "describe_throw_2";
  const throwDescRes = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/counter-save",
    romBytes: counterBytes,
  });
  assert.equal(throwDescRes.ok, false);
  assert.equal(throwDescRes.code, "adapter_describe_failed");
  assert.equal(ejectCalls, 0);
  assert.equal(switcher.getState().adapter, activeBefore);

  // 2. TOCTOU call #2 returning whitespace/colon/uppercase/null save-key segments fails pre-commit.
  for (const badMode of ["bad_ws", "bad_colon", "bad_upper", "bad_null"]) {
    mode = badMode;
    const badRes = switcher.switchTo({
      systemId: "wasm4",
      cartridgeId: "wasm4/counter-save",
      romBytes: counterBytes,
    });
    assert.equal(badRes.ok, false, `mode ${badMode} must fail`);
    assert.equal(badRes.code, "adapter_system_mismatch", `mode ${badMode} must report adapter_system_mismatch`);
    assert.equal(ejectCalls, 0, `mode ${badMode} must not eject active adapter`);
    assert.equal(switcher.getState().adapter, activeBefore);
  }

  // 3. Throwing activeAdapter.snapshot() never throws uncaught in saveActive() or switchTo().
  mode = "normal";
  activeSnapshotThrows = true;
  const saveActRes = switcher.saveActive();
  assert.equal(saveActRes.ok, false);
  assert.equal(saveActRes.code, "snapshot_failed");
  assert.equal(switcher.getState().adapter, activeBefore);

  const switchSnapThrow = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/counter-save",
    romBytes: counterBytes,
  });
  assert.equal(switchSnapThrow.ok, true);
  assert.equal(switchSnapThrow.saveError?.code, "snapshot_failed");

  // Save counter-save normally so a real save exists in baseStore.
  activeSnapshotThrows = false;
  assert.equal(switcher.saveActive().ok, true);

  // 4. Throwing saveStore.get() post-commit does not throw uncaught and reports restoreError.
  storeGetThrows = true;
  const getThrowRes = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/counter-save",
    romBytes: counterBytes,
  });
  assert.equal(getThrowRes.ok, true);
  assert.equal(getThrowRes.restored, false);
  assert.equal(getThrowRes.restoreError?.code, "save_lookup_failed");
  storeGetThrows = false;

  // 5. Throwing nextAdapter.restore() post-commit does not throw uncaught and reports restoreError.
  mode = "restore_throws";
  const restoreThrowRes = switcher.switchTo({
    systemId: "wasm4",
    cartridgeId: "wasm4/counter-save",
    romBytes: counterBytes,
  });
  assert.equal(restoreThrowRes.ok, true);
  assert.equal(restoreThrowRes.restored, false);
  assert.equal(restoreThrowRes.restoreError?.code, "restore_failed");
});
