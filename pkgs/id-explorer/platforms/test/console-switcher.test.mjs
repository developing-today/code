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
