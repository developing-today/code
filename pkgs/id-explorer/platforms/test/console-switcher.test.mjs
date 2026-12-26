import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { createWasm4Adapter } from "../adapters/wasm4.mjs";
import { createCartridgeCatalog } from "../cartridge-manifest.mjs";
import {
  buildCartRoute,
  buildSystemRoute,
  createConsoleSwitcher,
  parseConsoleRoute,
} from "../console-switcher.mjs";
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
