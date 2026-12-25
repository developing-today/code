import test from "node:test";
import assert from "node:assert/strict";

import {
  BUILTIN_SYSTEMS,
  checkSpdxPolicy,
  createSystemRegistry,
  defaultRegistry,
  validateSystemDescriptor,
} from "../system-registry.mjs";

function sampleDescriptor(overrides = {}) {
  return {
    ...BUILTIN_SYSTEMS[0],
    limits: { ...BUILTIN_SYSTEMS[0].limits },
    capabilities: { ...BUILTIN_SYSTEMS[0].capabilities },
    license: { ...BUILTIN_SYSTEMS[0].license },
    extensions: [...BUILTIN_SYSTEMS[0].extensions],
    ...overrides,
  };
}

test("defaultRegistry exposes immutable wasm4 pilot descriptor (oracle: Contract #1)", () => {
  const wasm4 = defaultRegistry.get("wasm4");
  assert.ok(wasm4);
  assert.equal(wasm4.systemId, "wasm4");
  assert.equal(wasm4.profileId, "wasm4-v1");
  assert.equal(wasm4.status, "active");
  assert.equal(wasm4.limits.width, 160);
  assert.equal(wasm4.limits.height, 160);
  assert.equal(wasm4.limits.targetHz, 60);
  assert.equal(wasm4.limits.maxRomBytes, 65536);
  assert.equal(wasm4.limits.maxMemoryBytes, 65536);
  assert.equal(wasm4.capabilities.display, "framebuffer");
  assert.equal(wasm4.capabilities.displayFormat, "2bpp-4color");
  assert.deepEqual(wasm4.capabilities.input, ["gamepad-4", "mouse"]);
  assert.equal(wasm4.capabilities.stepMode, "frame");
  assert.equal(wasm4.capabilities.save, true);
  assert.equal(wasm4.capabilities.resetSameRom, true);
  assert.equal(wasm4.cabinetRoute, "/try/system/wasm4/");
  assert.equal(Object.isFrozen(wasm4), true);
  assert.equal(Object.isFrozen(wasm4.limits), true);
  assert.equal(Object.isFrozen(wasm4.capabilities), true);
  assert.equal(Object.isFrozen(wasm4.capabilities.input), true);
  assert.equal(Object.isFrozen(wasm4.license), true);
  assert.throws(() => {
    wasm4.limits.width = 999;
  }, TypeError);
});

test("validateSystemDescriptor rejects non-kebab ids, bad routes, enums, and limits (oracle: Contract #1)", () => {
  const badId = validateSystemDescriptor(sampleDescriptor({ systemId: "WASM_4" }));
  assert.equal(badId.ok, false);

  const badRoute = validateSystemDescriptor(sampleDescriptor({ cabinetRoute: "/games/wasm4" }));
  assert.equal(badRoute.ok, false);

  const badStatus = validateSystemDescriptor(sampleDescriptor({ status: "shipped" }));
  assert.equal(badStatus.ok, false);

  const badDisplay = validateSystemDescriptor(
    sampleDescriptor({ capabilities: { ...BUILTIN_SYSTEMS[0].capabilities, display: "vector" } })
  );
  assert.equal(badDisplay.ok, false);

  const badInput = validateSystemDescriptor(
    sampleDescriptor({ capabilities: { ...BUILTIN_SYSTEMS[0].capabilities, input: "gamepad" } })
  );
  assert.equal(badInput.ok, false);

  const badStep = validateSystemDescriptor(
    sampleDescriptor({ capabilities: { ...BUILTIN_SYSTEMS[0].capabilities, stepMode: "cycle" } })
  );
  assert.equal(badStep.ok, false);

  const badLimit = validateSystemDescriptor(
    sampleDescriptor({ limits: { ...BUILTIN_SYSTEMS[0].limits, maxRomBytes: 0 } })
  );
  assert.equal(badLimit.ok, false);

  const badUrl = validateSystemDescriptor(
    sampleDescriptor({
      license: { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: "javascript:alert(1)" },
    })
  );
  assert.equal(badUrl.ok, false);
});

test("SPDX policy rejects NC, GPL, LGPL, AGPL, SSPL, BUSL, and compound leaks (oracle: #31678 C3)", () => {
  for (const spdx of [
    "CC-BY-NC-4.0",
    "CC-BY-NC-SA-4.0",
    "CC-BY-NC-4.0 OR MIT",
    "GPL-2.0-only",
    "GPL-3.0-or-later",
    "LGPL-2.1",
    "AGPL-3.0",
    "MIT AND GPL-3.0",
    "SSPL-1.0",
    "BUSL-1.1",
    "Apache-2.0 AND CommonsClause",
    "LicenseRef-Unknown",
  ]) {
    const res = checkSpdxPolicy(spdx);
    assert.equal(res.ok, false, `expected reject for ${spdx}`);
    const descRes = validateSystemDescriptor(
      sampleDescriptor({ license: { ...BUILTIN_SYSTEMS[0].license, spdx } })
    );
    assert.equal(descRes.ok, false, `expected descriptor reject for ${spdx}`);
  }
  assert.equal(checkSpdxPolicy("MIT OR Apache-2.0").ok, true);
});

test("createSystemRegistry rejects duplicates and supports status/extension queries (oracle: registry uniqueness)", () => {
  assert.throws(
    () => createSystemRegistry([BUILTIN_SYSTEMS[0], sampleDescriptor()]),
    /Duplicate systemId/
  );
  const reg = createSystemRegistry(BUILTIN_SYSTEMS);
  assert.equal(reg.list().length, 20);
  assert.equal(BUILTIN_SYSTEMS[0].systemId, "wasm4");
  assert.equal(reg.listByStatus("active").length, 10);
  assert.equal(reg.listByStatus("experimental").length, 10);
  assert.equal(reg.listByStatus("blocked-license").length, 0);
  assert.equal(reg.findByExtension(".WASM").length, 2);
  assert.equal(reg.findByExtension(".gb").length, 2);
});

test("defaultRegistry registers all 20 systems with deep parity against adapter descriptors (oracle: Contract #1 20-system parity)", async () => {
  const expectedIds = [
    "wasm4",
    "chip8",
    "superchip",
    "xochip",
    "tic80",
    "uxn",
    "zmachine",
    "glulx",
    "pico8",
    "microw8",
    "pyxel",
    "vircon32",
    "liko12",
    "zzt",
    "makecode-arcade",
    "lowres-nx",
    "nes",
    "gb",
    "gbc",
    "gba",
  ];
  assert.deepEqual(
    defaultRegistry.list().map((entry) => entry.systemId),
    expectedIds
  );

  const adapterChecks = [
    ["chip8", "../adapters/chip8.mjs", "CHIP8_SYSTEM_DESCRIPTOR"],
    ["tic80", "../adapters/tic80.mjs", "TIC80_SYSTEM_DESCRIPTOR"],
    ["uxn", "../adapters/uxn.mjs", "UXN_SYSTEM_DESCRIPTOR"],
    ["zmachine", "../adapters/zmachine.mjs", "ZMACHINE_SYSTEM_DESCRIPTOR"],
    ["glulx", "../adapters/glulx.mjs", "GLULX_SYSTEM_DESCRIPTOR"],
    ["pico8", "../adapters/pico8.mjs", "PICO8_SYSTEM_DESCRIPTOR"],
    ["microw8", "../adapters/microw8.mjs", "MICROW8_SYSTEM_DESCRIPTOR"],
    ["pyxel", "../adapters/pyxel.mjs", "PYXEL_SYSTEM_DESCRIPTOR"],
    ["vircon32", "../adapters/vircon32.mjs", "VIRCON32_SYSTEM_DESCRIPTOR"],
    ["liko12", "../adapters/liko12.mjs", "LIKO12_SYSTEM_DESCRIPTOR"],
    ["zzt", "../adapters/zzt.mjs", "ZZT_SYSTEM_DESCRIPTOR"],
    ["makecode-arcade", "../adapters/makecode-arcade.mjs", "MAKECODE_ARCADE_SYSTEM_DESCRIPTOR"],
    ["lowres-nx", "../adapters/lowres-nx.mjs", "LOWRES_NX_SYSTEM_DESCRIPTOR"],
    ["nes", "../adapters/nes.mjs", "NES_SYSTEM_DESCRIPTOR"],
    ["gb", "../adapters/gb.mjs", "GB_SYSTEM_DESCRIPTOR"],
    ["gbc", "../adapters/gb.mjs", "GBC_SYSTEM_DESCRIPTOR"],
    ["gba", "../adapters/gba.mjs", "GBA_SYSTEM_DESCRIPTOR"],
  ];

  for (const [systemId, modPath, exportName] of adapterChecks) {
    const mod = await import(modPath);
    assert.deepEqual(
      defaultRegistry.get(systemId),
      mod[exportName],
      `registry descriptor mismatch for ${systemId}`
    );
  }

  const chip8Mod = await import("../adapters/chip8.mjs");
  for (const profileId of ["superchip", "xochip"]) {
    const regEntry = defaultRegistry.get(profileId);
    const chip8Built = chip8Mod.buildChip8Descriptor(profileId);
    assert.deepEqual(regEntry, {
      ...chip8Built,
      systemId: profileId,
      cabinetRoute: `/try/system/${profileId}/`,
    });
  }
});

test("validateSystemDescriptor defeats TOCTOU getters, throwing proxies, dangerous keys, and non-data types (oracle: M7 single-read hardening)", () => {
  let romReads = 0;
  const toctouLimits = {
    ...BUILTIN_SYSTEMS[0].limits,
    get maxRomBytes() {
      romReads += 1;
      return romReads === 1 ? 65536 : Number.NaN;
    },
  };
  const toctouRes = validateSystemDescriptor(sampleDescriptor({ limits: toctouLimits }));
  assert.equal(toctouRes.ok, true);
  assert.equal(romReads, 1, "getter must be read exactly once");
  assert.equal(toctouRes.value.limits.maxRomBytes, 65536);

  const throwingDesc = sampleDescriptor({
    limits: {
      ...BUILTIN_SYSTEMS[0].limits,
      get width() {
        throw new Error("getter bomb");
      },
    },
  });
  const throwRes = validateSystemDescriptor(throwingDesc);
  assert.equal(throwRes.ok, false);
  assert.ok(throwRes.errors.length >= 1);

  const throwingProxy = new Proxy(sampleDescriptor(), {
    get() {
      throw new Error("proxy trap");
    },
  });
  assert.equal(validateSystemDescriptor(throwingProxy).ok, false);

  const pollutedLimits = JSON.parse(
    JSON.stringify(BUILTIN_SYSTEMS[0].limits).replace("{", '{"__proto__":{"p":1},')
  );
  assert.equal(validateSystemDescriptor(sampleDescriptor({ limits: pollutedLimits })).ok, false);

  const circular = sampleDescriptor();
  circular.self = circular;
  assert.equal(validateSystemDescriptor(circular).ok, false);

  for (const badVal of [() => 1, Symbol("s"), 42n]) {
    const withBad = sampleDescriptor({ extra: badVal });
    assert.equal(validateSystemDescriptor(withBad).ok, false);
  }
});

test("deepFreeze handles 15,000-deep chains iteratively without stack overflow (oracle: iterative freeze bound)", async () => {
  const { deepFreeze } = await import("../system-registry.mjs");
  const root = { depth: 0 };
  let cur = root;
  for (let i = 1; i <= 15_000; i += 1) {
    cur.next = { depth: i };
    cur = cur.next;
  }
  const frozen = deepFreeze(root);
  assert.equal(Object.isFrozen(frozen), true);
  assert.equal(Object.isFrozen(cur), true);
});

test("validateSystemDescriptor reads Proxy array .length strictly once, fails closed on revoked Proxy, and deepFreeze traverses shallowly frozen containers (oracle: R2 single-read & immutability hardening)", async () => {
  const { deepFreeze } = await import("../system-registry.mjs");

  // 1. Flipping Proxy .length getter on capabilities.input and extensions must read .length strictly once.
  let inputLenReads = 0;
  const evilInput = new Proxy(["gamepad-4"], {
    get(target, prop, receiver) {
      if (prop === "length") {
        inputLenReads += 1;
        return inputLenReads === 1 ? 1 : 100_000;
      }
      return Reflect.get(target, prop, receiver);
    },
  });
  let extLenReads = 0;
  const evilExt = new Proxy([".wasm"], {
    get(target, prop, receiver) {
      if (prop === "length") {
        extLenReads += 1;
        return extLenReads === 1 ? 1 : 50_000;
      }
      return Reflect.get(target, prop, receiver);
    },
  });
  const res = validateSystemDescriptor(
    sampleDescriptor({
      extensions: evilExt,
      capabilities: { ...BUILTIN_SYSTEMS[0].capabilities, input: evilInput },
    }),
  );
  assert.equal(res.ok, true);
  assert.equal(inputLenReads, 1, "capabilities.input.length must be read exactly once");
  assert.equal(extLenReads, 1, "extensions.length must be read exactly once");
  assert.equal(res.value.capabilities.input.length, 1);
  assert.equal(res.value.extensions.length, 1);

  // 2. Top-level revoked Proxy must fail closed with zero uncaught TypeError.
  const { proxy: revoked, revoke } = Proxy.revocable(sampleDescriptor(), {});
  revoke();
  const revokedRes = validateSystemDescriptor(revoked);
  assert.equal(revokedRes.ok, false);
  assert.ok(Array.isArray(revokedRes.errors) && revokedRes.errors.length >= 1);

  // 3. deepFreeze must descend into shallowly frozen objects and arrays.
  const mutableLeaf = { x: 1 };
  const mutableArr = [{ y: 2 }];
  const shallowParent = Object.freeze({ child: mutableLeaf, items: Object.freeze(mutableArr) });
  deepFreeze(shallowParent);
  assert.equal(Object.isFrozen(mutableLeaf), true);
  assert.equal(Object.isFrozen(mutableArr[0]), true);
  assert.throws(() => {
    mutableLeaf.x = 999;
  }, TypeError);
  assert.throws(() => {
    mutableArr[0].y = 999;
  }, TypeError);
});

test("all 20 registered systems support standard Contract #3 createAdapter call shapes and reject mismatched systemId (oracle: Contract #3 factory parity)", async () => {
  const { assertAdapterContract } = await import("../adapter-contract.mjs");
  const { createWasm4Adapter } = await import("../adapters/wasm4.mjs");

  // wasm4 createWasm4Adapter must validate custom descriptors (never return silently corrupted adapter).
  assert.throws(() => createWasm4Adapter({ systemId: "wasm4" }), /Invalid WASM-4 system descriptor/);
  assert.throws(
    () => createWasm4Adapter(defaultRegistry.get("tic80")),
    /Unsupported systemId 'tic80' for WASM-4 adapter/,
  );

  const strictSystemIdChecks = new Set([
    "wasm4",
    "tic80",
    "uxn",
    "zmachine",
    "glulx",
    "pico8",
    "microw8",
    "vircon32",
    "zzt",
    "makecode-arcade",
    "gb",
    "gbc",
    "gba",
  ]);

  for (const sys of defaultRegistry.list()) {
    const relMod = sys.adapterModule.replace(/^pkgs\/id-explorer\/platforms\//, "../");
    const mod = await import(relMod);
    assert.equal(typeof mod.createAdapter, "function", `${sys.systemId} must export createAdapter`);

    for (const args of [
      [],
      [null],
      [{}],
      [{ seed: 99 }],
      [{ systemId: sys.systemId }],
      [{ descriptor: sys }],
      [sys],
    ]) {
      const adapter = mod.createAdapter(...args);
      const desc = assertAdapterContract(adapter);
      if (args.length > 0 && args[0] && typeof args[0] === "object" && args[0].systemId === sys.systemId) {
        if (sys.systemId === "superchip" || sys.systemId === "xochip") {
          assert.equal(desc.profileId, sys.profileId);
        } else {
          assert.equal(desc.systemId, sys.systemId);
        }
      }
    }

    if (strictSystemIdChecks.has(sys.systemId)) {
      assert.throws(
        () => mod.createAdapter({ systemId: "wrong-system" }),
        /Unsupported.*systemId/i,
        `${sys.systemId} createAdapter must reject mismatched systemId`,
      );
      assert.throws(
        () => mod.createAdapter({ systemId: Object.create(null) }),
        Error,
        `${sys.systemId} createAdapter must safely reject null-proto systemId`,
      );
      assert.throws(
        () => mod.createAdapter({ systemId: Symbol("bad") }),
        Error,
        `${sys.systemId} createAdapter must safely reject Symbol systemId`,
      );
    }
  }
});
