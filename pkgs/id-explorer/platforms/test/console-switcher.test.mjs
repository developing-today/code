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
import { buildSaveKey } from "../save-envelope.mjs";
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
