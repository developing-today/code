import test from "node:test";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { buildChip8Descriptor, CHIP8_SYSTEM_DESCRIPTOR } from "../adapters/chip8.mjs";

import {
  ALLOWED_COMPATIBILITY_TIERS,
  ALLOWED_RUNTIME_KINDS,
  BUILTIN_SYSTEMS,
  RUNTIME_CLASSIFICATION_SCHEMA,
  checkSpdxPolicy,
  createSystemRegistry,
  defaultRegistry,
  validateSystemDescriptor,
} from "../system-registry.mjs";

// Match shared fields only. Guest RAM banks and native pixel encodings
// are distinct from the host memory ceiling and the presenter format.
function checkDeclaredLimits(system, decl) {
  const { systemId, limits, capabilities } = system;
  const { display, cartridge, program, memory, input, vm, cpu, timers } = decl.components;
  const match = (key, expected) => assert.equal(limits[key], expected, systemId + "." + key);
  assert.equal(capabilities.display, display.kind, systemId);
  const extended = systemId === "superchip" || systemId === "xochip";
  if (!extended) {
    match("width", display.width ?? display.preview_width);
    match("height", display.height ?? display.preview_height);
  }
  if (display.kind !== "text-stream") match("targetHz", display.frame_rate_hz);
  if (decl.performance.class === "ecs-frame-locked") match("targetHz", decl.performance.frame_rate_hz);
  if (systemId === "nes") assert.equal(display.format, "rgba8888");
  if (display.format !== undefined) assert.equal(capabilities.displayFormat, display.format, systemId);
  if (program?.kind === "bytecode-rom") {
    assert.equal(program.load_address, memory.rom_base, systemId);
    match("targetHz", timers.rate_hz);
    match("maxRomBytes", limits.maxMemoryBytes - program.load_address);
    if (systemId !== "xochip") match("maxMemoryBytes", memory.bytes);
    assert.equal(input.keys, 16);
    assert.deepEqual(capabilities.input, ["hex-keypad"]);
  } else {
    match("maxRomBytes", cartridge.max_bytes);
    if (memory) match("maxMemoryBytes", memory.bytes ?? memory.max_linear_memory_bytes);
    if (systemId === "uxn") match("maxMemoryBytes", cpu.ram_bytes);
    if (systemId === "glulx") match("maxMemoryBytes", cpu.max_memory_bytes);
    if (input.kind.startsWith("gamepad")) {
      // The older fantasy-console descriptors name pads by player count.
      // The hardware adapters and MicroW8 name them by buttons per pad.
      const byButtons = ["microw8", "nes", "gb", "gbc"].includes(systemId);
      const size = input.buttons ?? (byButtons ? input.buttons_per_pad : input.players);
      assert.ok(capabilities.input.includes("gamepad-" + size), systemId);
      assert.equal(input.button_names.length, input.buttons ?? input.buttons_per_pad, systemId);
    } else {
      assert.ok(capabilities.input.includes(input.kind), systemId);
    }
  }
  const extensions = (cartridge ?? program).extensions;
  if (["chip8", "nes", "snes", "zmachine", "glulx"].includes(systemId)) {
    assert.ok(Array.isArray(extensions), systemId + " must declare extensions");
  }
  if (extensions !== undefined && !extended) {
    assert.deepEqual(system.extensions, extensions.map(ext => ext.startsWith(".") ? ext : "." + ext), systemId);
  }
  if (["uxn", "vircon32", "gba", "dos", "snes", "genesis", "psx", "n64"].includes(systemId)) {
    assert.equal(cpu.instruction_step, true, systemId);
  }
  if (["zzt", "makecode-arcade"].includes(systemId)) assert.equal(vm.instruction_step, false, systemId);
  if (["gb", "gbc", "vircon32"].includes(systemId)) match("maxFuelPerFrame", cpu.max_fuel_per_frame);
  if (systemId === "nes") match("maxFuelPerFrame", decl.performance.max_fuel_per_frame);
  if (systemId === "zzt") match("maxFuelPerFrame", vm.max_fuel_per_turn);
  if (systemId === "makecode-arcade") match("maxFuelPerFrame", vm.max_fuel_per_frame);
  for (const section of [decl.performance, cpu, vm]) {
    if (!section) continue;
    if ("instruction_step" in section) {
      assert.equal(capabilities.stepMode === "instruction", section.instruction_step, systemId);
    }
    for (const key of ["max_fuel_per_frame", "max_fuel_per_turn"]) {
      if (key in section) match("maxFuelPerFrame", section[key]);
    }
  }
}

test("CHIP-8 accepts .c8 without changing .ch8 defaults or the other profiles", () => {
  assert.deepEqual(defaultRegistry.findByExtension(".C8").map(s => s.systemId), ["chip8"]);
  assert.deepEqual(CHIP8_SYSTEM_DESCRIPTOR.extensions, [".ch8", ".c8"]);
  for (const id of ["chip8", "superchip", "xochip"]) {
    const registered = defaultRegistry.get(id);
    const adapter = buildChip8Descriptor(id);
    assert.deepEqual(registered.extensions, id === "chip8" ? [".ch8", ".c8"] : [".ch8"]);
    assert.deepEqual(adapter.extensions, registered.extensions);
    assert.deepEqual(adapter.compatibility, registered.compatibility);
    assert.deepEqual(adapter.limits, registered.limits);
    assert.deepEqual(adapter.capabilities, registered.capabilities);
  }
});

test("registry matches every cartridge declaration and its audio capability (#32083)", () => {
  // Parse TOML with the same Python stdlib parser as check_declarations.py.
  const declarations = JSON.parse(
    execFileSync(
      "python3",
      [
        "-I",
        "-c",
        `import json, pathlib, tomllib
root = pathlib.Path("pkgs/id/platforms/fantasy-console")
print(json.dumps({str(path): tomllib.loads(path.read_text(encoding="utf-8"))
                  for path in root.glob("*.toml") if path.name != "minimal-profile.toml"}))`,
      ],
      { cwd: new URL("../../../../", import.meta.url), encoding: "utf8" }
    )
  );
  assert.equal(Object.keys(declarations).length, 23);
  const represented = new Set();
  for (const system of BUILTIN_SYSTEMS) {
    const { declarationPath, systemId } = system;
    const decl = declarations[declarationPath];
    assert.ok(decl, systemId);
    checkDeclaredLimits(system, decl);
    assert.equal(decl.kind, system.runtimeKind, systemId);
    assert.equal(decl.roc_app_platform, system.rocAppPlatform, systemId);
    assert.equal(decl.compatibility.tier, system.compatibility.tier, systemId);
    if (systemId === "superchip" || systemId === "xochip") {
      assert.equal(decl.name, "chip-8");
      assert.ok(decl.compatibility.scope.includes(system.displayName));
      continue;
    }
    represented.add(declarationPath);
    const legacyNames = { chip8: "chip-8", wasm4: "wasm-4", tic80: "tic-80", pico8: "pico-8" };
    assert.equal(decl.name, legacyNames[systemId] ?? systemId);
    assert.equal(decl.display_name, system.displayName);
    assert.equal(decl.compatibility.upstream_name, system.compatibility.upstreamName);
    const audio = decl.components.audio?.kind ?? "none";
    assert.equal(audio === "beeper" ? "beep" : audio, system.capabilities.audio, systemId);
    if (audio === "pcm") assert.ok(decl.capabilities.optional.includes("audio.pcm"), systemId);
    assert.equal(decl.compatibility.guest_format, system.compatibility.guestFormat, systemId);
    // The shared CHIP-8 scope additionally describes both extended profiles.
    if (systemId !== "chip8") {
      assert.equal(decl.compatibility.scope, system.compatibility.scope, systemId);
    }
  }
  assert.deepEqual(represented, new Set(Object.keys(declarations)));
});

function sampleDescriptor(overrides = {}) {
  return {
    ...BUILTIN_SYSTEMS[0],
    compatibility: { ...BUILTIN_SYSTEMS[0].compatibility },
    limits: { ...BUILTIN_SYSTEMS[0].limits },
    capabilities: { ...BUILTIN_SYSTEMS[0].capabilities },
    license: { ...BUILTIN_SYSTEMS[0].license },
    extensions: [...BUILTIN_SYSTEMS[0].extensions],
    ...overrides,
  };
}

function sampleConformance(overrides = {}) {
  return {
    gate: "id-platform-conformance",
    issue: 21467,
    catalog: "pkgs/id/apps",
    eligibleCount: 100,
    runnableCount: 51,
    exclusions: [
      { reason: "requires unsupported audio stream", count: 30 },
      { reason: "requires terminal tty", count: 19 },
    ],
    evidenceRef: "issue #21467 platform_conformance_kit report digest sha256:abc",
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
  assert.equal(reg.list().length, 25);
  assert.equal(BUILTIN_SYSTEMS[0].systemId, "wasm4");
  assert.equal(reg.listByStatus("active").length, 10);
  assert.equal(reg.listByStatus("experimental").length, 15);
  assert.equal(reg.listByStatus("blocked-license").length, 0);
  assert.equal(reg.findByExtension(".WASM").length, 2);
  assert.equal(reg.findByExtension(".gb").length, 2);
});

test("defaultRegistry registers all 25 systems with deep parity against adapter descriptors (oracle: Contract #1 25-system parity)", async () => {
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
    "dos",
    "snes",
    "genesis",
    "psx",
    "n64",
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
    ["dos", "../adapters/dos.mjs", "DOS_SYSTEM_DESCRIPTOR"],
    ["snes", "../adapters/snes.mjs", "SNES_SYSTEM_DESCRIPTOR"],
    ["genesis", "../adapters/genesis.mjs", "GENESIS_SYSTEM_DESCRIPTOR"],
    ["psx", "../adapters/psx.mjs", "PSX_SYSTEM_DESCRIPTOR"],
    ["n64", "../adapters/n64.mjs", "N64_SYSTEM_DESCRIPTOR"],
  ];

  for (const [systemId, modPath, exportName] of adapterChecks) {
    const mod = await import(modPath);
    assert.deepEqual(
      defaultRegistry.get(systemId),
      mod[exportName],
      `registry descriptor mismatch for ${systemId}`
    );
  }

  const wasm4Mod = await import("../adapters/wasm4.mjs");
  assert.deepEqual(
    defaultRegistry.get("wasm4"),
    wasm4Mod.createAdapter().describe(),
    "registry descriptor mismatch for wasm4"
  );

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

test("all 25 descriptors match their distributed notice and upstream pin", async () => {
  const { readFile } = await import("node:fs/promises");
  const root = new URL("../../../../", import.meta.url);
  const shared = { superchip: "chip8", xochip: "chip8", gbc: "gb" };
  for (const { systemId, license } of BUILTIN_SYSTEMS) {
    const notice = JSON.parse(await readFile(new URL(license.noticesPath, root), "utf8"));
    assert.equal(notice.schema, "id.license-notice/v1", systemId);
    assert.equal(notice.systemId, shared[systemId] ?? systemId, systemId);
    for (const field of ["spdx", "upstreamUrl", "revision", "vendorUrl", "licenseUrl"]) {
      assert.ok(license[field], `${systemId} missing ${field}`);
      assert.equal(license[field], notice[field], `${systemId} notice ${field}`);
    }
    assert.equal(notice.vendorRevision, license.revision, systemId);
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

test("all 25 registered systems enforce Contract #3 createAdapter parity, single-read TOCTOU, systemId/foreign-descriptor rejection, and revoked-Proxy fail-fast (oracle: Contract #3 R3 factory parity)", async () => {
  const { assertAdapterContract } = await import("../adapter-contract.mjs");
  const { createWasm4Adapter } = await import("../adapters/wasm4.mjs");
  const { createGbaAdapter } = await import("../adapters/gba.mjs");
  const { createTic80Adapter } = await import("../adapters/tic80.mjs");
  const { createUxnAdapter } = await import("../adapters/uxn.mjs");
  const { createZmachineAdapter } = await import("../adapters/zmachine.mjs");
  const { createGlulxAdapter } = await import("../adapters/glulx.mjs");
  const { createPico8Adapter } = await import("../adapters/pico8.mjs");
  const { createMicrow8Adapter } = await import("../adapters/microw8.mjs");
  const { createVircon32Adapter } = await import("../adapters/vircon32.mjs");
  const { createZztAdapter } = await import("../adapters/zzt.mjs");
  const { createMakeCodeArcadeAdapter } = await import("../adapters/makecode-arcade.mjs");
  const { createChip8Adapter } = await import("../adapters/chip8.mjs");

  const nesDesc = defaultRegistry.get("nes");
  const wasm4Desc = defaultRegistry.get("wasm4");

  // Direct createXxxAdapter factories must validate custom descriptors and reject foreign systemIds.
  assert.throws(() => createWasm4Adapter({ systemId: "wasm4" }), /Invalid WASM-4 system descriptor/);
  assert.throws(
    () => createWasm4Adapter(defaultRegistry.get("tic80")),
    /Unsupported systemId 'tic80' for WASM-4 adapter/,
  );
  for (const [label, fn, foreign] of [
    ["tic80", createTic80Adapter, nesDesc],
    ["uxn", createUxnAdapter, nesDesc],
    ["zmachine", createZmachineAdapter, nesDesc],
    ["glulx", createGlulxAdapter, nesDesc],
    ["pico8", createPico8Adapter, nesDesc],
    ["microw8", createMicrow8Adapter, nesDesc],
    ["vircon32", createVircon32Adapter, nesDesc],
    ["zzt", createZztAdapter, nesDesc],
    ["makecode-arcade", createMakeCodeArcadeAdapter, nesDesc],
    ["gba", createGbaAdapter, nesDesc],
    ["chip8", (d) => createChip8Adapter({ descriptor: d }), nesDesc],
  ]) {
    assert.throws(
      () => fn(foreign),
      /Unsupported.*systemId/i,
      `${label} direct factory must reject foreign descriptor`,
    );
  }
  assert.throws(() => createGbaAdapter({ systemDescriptor: nesDesc }), /Unsupported.*systemId/i);

  const allSystems = defaultRegistry.list();
  assert.equal(allSystems.length, 25);

  for (const sys of allSystems) {
    const relMod = sys.adapterModule.replace(/^pkgs\/id-explorer\/platforms\//, "../");
    const mod = await import(relMod);
    assert.equal(typeof mod.createAdapter, "function", `${sys.systemId} must export createAdapter`);

    const foreignSys = sys.systemId === "nes" ? wasm4Desc : nesDesc;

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

    // 1. Mismatched / hostile systemId rejected on ALL 25/25 systems.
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

    // 2. Foreign descriptor rejected (direct, descriptor:, systemDescriptor:) and conflicting { descriptor, systemId } rejected.
    assert.throws(
      () => mod.createAdapter(foreignSys),
      /Unsupported.*systemId/i,
      `${sys.systemId} createAdapter(foreignDesc) must throw`,
    );
    assert.throws(
      () => mod.createAdapter({ descriptor: foreignSys }),
      /Unsupported.*systemId/i,
      `${sys.systemId} createAdapter({ descriptor: foreignDesc }) must throw`,
    );
    assert.throws(
      () => mod.createAdapter({ systemDescriptor: foreignSys }),
      /Unsupported.*systemId/i,
      `${sys.systemId} createAdapter({ systemDescriptor: foreignDesc }) must throw`,
    );
    assert.throws(
      () => mod.createAdapter({ descriptor: sys, systemId: "wrong-system" }),
      /Unsupported.*systemId/i,
      `${sys.systemId} createAdapter({ descriptor, systemId: "wrong-system" }) must throw`,
    );

    // 3. Single-read TOCTOU immunity on options.systemId and options.descriptor.
    let sysIdReads = 0;
    assert.throws(
      () =>
        mod.createAdapter({
          get systemId() {
            sysIdReads += 1;
            return sysIdReads === 1 ? "wrong-system" : sys.systemId;
          },
        }),
      /Unsupported.*systemId/i,
      `${sys.systemId} flipping systemId getter must throw on read #1`,
    );
    assert.equal(sysIdReads, 1, `${sys.systemId} must read options.systemId strictly once`);

    let descReads = 0;
    const descAdapter = mod.createAdapter({
      get descriptor() {
        descReads += 1;
        return descReads === 1 ? sys : foreignSys;
      },
    });
    assert.equal(descReads, 1, `${sys.systemId} must read options.descriptor strictly once`);
    assertAdapterContract(descAdapter);

    // 4. Revoked Proxy throws eagerly at construction time.
    const { proxy: revokedOpts, revoke } = Proxy.revocable({}, {});
    revoke();
    assert.throws(
      () => mod.createAdapter(revokedOpts),
      TypeError,
      `${sys.systemId} createAdapter(revokedProxy) must fail fast`,
    );
  }
});

test("all 25 BUILTIN_SYSTEMS classify honestly as cartridge-machine with rocAppPlatform=false and valid compatibility metadata (oracle: #32083 taxonomy)", () => {
  assert.equal(RUNTIME_CLASSIFICATION_SCHEMA, "id.runtime-classification/v1");
  assert.deepEqual(ALLOWED_RUNTIME_KINDS, [
    "cartridge-machine",
    "fixture-subset",
    "id-roc-platform",
  ]);
  assert.deepEqual(ALLOWED_COMPATIBILITY_TIERS, [
    "cartridge-runtime",
    "clean-room-subset",
    "homebrew-subset",
    "fixture-preview",
    "id-roc-catalog",
  ]);

  const all = defaultRegistry.list();
  assert.equal(all.length, 25);
  assert.equal(defaultRegistry.listByRuntimeKind("cartridge-machine").length, 25);
  assert.equal(defaultRegistry.listByRuntimeKind("id-roc-platform").length, 0);

  for (const sys of all) {
    assert.equal(sys.runtimeKind, "cartridge-machine", sys.systemId);
    assert.equal(sys.rocAppPlatform, false, sys.systemId);
    assert.equal(sys.rocPlatformConformance, undefined, sys.systemId);
    assert.ok(sys.compatibility && typeof sys.compatibility === "object", sys.systemId);
    assert.equal(Object.isFrozen(sys.compatibility), true, sys.systemId);
    assert.ok(sys.compatibility.upstreamName.length > 0, sys.systemId);
    assert.ok(ALLOWED_COMPATIBILITY_TIERS.includes(sys.compatibility.tier), sys.systemId);
    assert.ok(sys.compatibility.guestFormat.length > 0, sys.systemId);
    assert.ok(sys.compatibility.scope.length > 0, sys.systemId);
  }
});

test("validateSystemDescriptor backward-defaults legacy descriptors and enforces #21467 promotion gate invariants (oracle: #32083 + #21467 promotion gate)", () => {
  // 1. Legacy descriptor without runtimeKind / rocAppPlatform safely defaults to cartridge-machine.
  const legacy = sampleDescriptor();
  delete legacy.runtimeKind;
  delete legacy.rocAppPlatform;
  const legacyRes = validateSystemDescriptor(legacy);
  assert.equal(legacyRes.ok, true);
  assert.equal(legacyRes.value.runtimeKind, "cartridge-machine");
  assert.equal(legacyRes.value.rocAppPlatform, false);

  // 2. Contradictions fail closed.
  assert.equal(
    validateSystemDescriptor(
      sampleDescriptor({ runtimeKind: "cartridge-machine", rocAppPlatform: true })
    ).ok,
    false
  );
  assert.equal(
    validateSystemDescriptor(
      sampleDescriptor({
        runtimeKind: "id-roc-platform",
        rocAppPlatform: false,
        rocPlatformConformance: sampleConformance(),
      })
    ).ok,
    false
  );
  assert.equal(
    validateSystemDescriptor(
      sampleDescriptor({
        runtimeKind: "cartridge-machine",
        rocAppPlatform: false,
        rocPlatformConformance: sampleConformance(),
      })
    ).ok,
    false
  );

  const catalogCompat = { ...BUILTIN_SYSTEMS[0].compatibility, tier: "id-roc-catalog" };

  // 3. Valid id-roc-platform with #21467 strict majority and id-roc-catalog tier passes.
  const promoted = validateSystemDescriptor(
    sampleDescriptor({
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: catalogCompat,
      rocPlatformConformance: sampleConformance(),
    })
  );
  assert.equal(promoted.ok, true, JSON.stringify(promoted));
  assert.equal(Object.isFrozen(promoted.value.rocPlatformConformance), true);

  // 4. Property sweep over (eligibleCount, runnableCount): passes iff strict majority and exact exclusion sum.
  for (let eligible = 1; eligible <= 12; eligible += 1) {
    for (let runnable = 0; runnable <= eligible; runnable += 1) {
      const remaining = eligible - runnable;
      const exclusions = remaining > 0 ? [{ reason: "missing host cap", count: remaining }] : [];
      const res = validateSystemDescriptor(
        sampleDescriptor({
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: catalogCompat,
          rocPlatformConformance: sampleConformance({
            eligibleCount: eligible,
            runnableCount: runnable,
            exclusions,
          }),
        })
      );
      assert.equal(
        res.ok,
        runnable * 2 > eligible,
        `expected ok=${runnable * 2 > eligible} for ${runnable}/${eligible}`
      );
    }
  }

  // 5. Missing/mismatched conformance fields and placeholder/non-#21467 evidenceRef fail closed.
  for (const badConf of [
    undefined,
    sampleConformance({ gate: "other-gate" }),
    sampleConformance({ issue: 99999 }),
    sampleConformance({ catalog: "" }),
    sampleConformance({ exclusions: [{ reason: "shortfall", count: 10 }] }),
    sampleConformance({ exclusions: [{ reason: "", count: 49 }] }),
    sampleConformance({ exclusions: [{ reason: "zero", count: 0 }] }),
    sampleConformance({ evidenceRef: "" }),
    sampleConformance({ evidenceRef: "none" }),
    sampleConformance({ evidenceRef: "TODO" }),
    sampleConformance({ evidenceRef: "TBD" }),
    sampleConformance({ evidenceRef: "N/A" }),
    sampleConformance({ evidenceRef: "pending" }),
    sampleConformance({ evidenceRef: "unknown" }),
    sampleConformance({ evidenceRef: "placeholder" }),
    sampleConformance({ evidenceRef: "TODO #21467" }),
    sampleConformance({ evidenceRef: "none #21467" }),
    sampleConformance({ evidenceRef: "TBD #21467" }),
    sampleConformance({ evidenceRef: "N/A #21467" }),
    sampleConformance({ evidenceRef: "pending #21467" }),
    sampleConformance({ evidenceRef: "unknown #21467" }),
    sampleConformance({ evidenceRef: "placeholder #21467" }),
    sampleConformance({ evidenceRef: "TODO: id-platform-conformance" }),
    sampleConformance({ evidenceRef: "none (platform_conformance_kit.rs)" }),
    sampleConformance({ evidenceRef: "#21467 TODO" }),
    sampleConformance({ evidenceRef: "#21467 placeholder" }),
    sampleConformance({ evidenceRef: "#21467 (pending)" }),
    sampleConformance({ evidenceRef: "TBD - run #21467 later" }),
    sampleConformance({ evidenceRef: "trust me bro" }),
    sampleConformance({ evidenceRef: "x" }),
    sampleConformance({ evidenceRef: "214670" }),
  ]) {
    const res = validateSystemDescriptor(
      sampleDescriptor({
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: catalogCompat,
        rocPlatformConformance: badConf,
      })
    );
    assert.equal(res.ok, false, `expected reject for conformance=${JSON.stringify(badConf)}`);
  }

  for (const goodRef of [
    "#21467",
    "id-platform-conformance",
    "platform_conformance_kit.rs",
    "issue #21467 platform_conformance_kit report digest sha256:abc",
  ]) {
    const res = validateSystemDescriptor(
      sampleDescriptor({
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: catalogCompat,
        rocPlatformConformance: sampleConformance({ evidenceRef: goodRef }),
      })
    );
    assert.equal(res.ok, true, `expected pass for evidenceRef=${JSON.stringify(goodRef)}: ${JSON.stringify(res)}`);
  }

  // 6. Invalid compatibility fields and bidirectional id-roc-catalog tier contradictions fail closed.
  for (const badCompat of [
    null,
    [],
    { ...BUILTIN_SYSTEMS[0].compatibility, upstreamName: "" },
    { ...BUILTIN_SYSTEMS[0].compatibility, tier: "unknown-tier" },
    { ...BUILTIN_SYSTEMS[0].compatibility, tier: "id-roc-catalog" },
    { ...BUILTIN_SYSTEMS[0].compatibility, guestFormat: "" },
    { ...BUILTIN_SYSTEMS[0].compatibility, scope: "x".repeat(513) },
  ]) {
    const res = validateSystemDescriptor(sampleDescriptor({ compatibility: badCompat }));
    assert.equal(res.ok, false, `expected reject for compatibility=${JSON.stringify(badCompat)}`);
  }

  // fixture-subset claiming id-roc-catalog must also fail closed.
  assert.equal(
    validateSystemDescriptor(
      sampleDescriptor({
        runtimeKind: "fixture-subset",
        rocAppPlatform: false,
        compatibility: catalogCompat,
      })
    ).ok,
    false
  );

  // id-roc-platform claiming non-catalog tier must fail closed.
  for (const nonCatalogTier of ["cartridge-runtime", "clean-room-subset", "fixture-preview"]) {
    const res = validateSystemDescriptor(
      sampleDescriptor({
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: { ...BUILTIN_SYSTEMS[0].compatibility, tier: nonCatalogTier },
        rocPlatformConformance: sampleConformance(),
      })
    );
    assert.equal(res.ok, false, `expected reject for id-roc-platform with tier=${nonCatalogTier}`);
  }
});

test("built-in cartridge machine adapters reject forged id-roc-platform promotion overrides across all 25 systems (oracle: #32083 R2 anti-spoofing)", async () => {
  for (const sys of defaultRegistry.list()) {
    const relMod = sys.adapterModule.replace(/^pkgs\/id-explorer\/platforms\//, "../");
    const mod = await import(relMod);
    const forged = {
      ...sys,
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { ...sys.compatibility, tier: "id-roc-catalog" },
      rocPlatformConformance: sampleConformance(),
    };
    assert.equal(validateSystemDescriptor(forged).ok, true, `sanity: descriptor valid for ${sys.systemId}`);
    assert.throws(
      () => mod.createAdapter(forged),
      /cannot be promoted to id-roc-platform/i,
      `${sys.systemId} createAdapter(forged) must reject id-roc-platform promotion`,
    );
    assert.throws(
      () => mod.createAdapter({ descriptor: forged }),
      /cannot be promoted to id-roc-platform/i,
      `${sys.systemId} createAdapter({ descriptor: forged }) must reject id-roc-platform promotion`,
    );
  }
});

test("validateSystemDescriptor rejects id-roc-platform omitting compatibility while keeping legacy cartridge-machine backward compatibility (oracle: #32083 BUG-4 parity)", () => {
  const promotedNoCompat = sampleDescriptor({
    runtimeKind: "id-roc-platform",
    rocAppPlatform: true,
    rocPlatformConformance: sampleConformance(),
  });
  delete promotedNoCompat.compatibility;
  const res = validateSystemDescriptor(promotedNoCompat);
  assert.equal(res.ok, false, "id-roc-platform without compatibility must fail closed");
  assert.ok(res.errors.some((e) => e.includes("compatibility") && e.includes("id-roc-catalog")));

  // Legacy descriptor omitting runtimeKind, rocAppPlatform, and compatibility remains backward-compatible.
  const legacyNoCompat = sampleDescriptor();
  delete legacyNoCompat.runtimeKind;
  delete legacyNoCompat.rocAppPlatform;
  delete legacyNoCompat.compatibility;
  const legacyRes = validateSystemDescriptor(legacyNoCompat);
  assert.equal(legacyRes.ok, true, JSON.stringify(legacyRes));
  assert.equal(legacyRes.value.runtimeKind, "cartridge-machine");
  assert.equal(legacyRes.value.rocAppPlatform, false);
});

test("validateDiagnostics and assertAdapterContract fail closed on revoked Proxy, throwing getters, prototype spoofing, non-plain objects, and null required fields (oracle: Contract #3 BUG-3 diagnostics hardening)", async () => {
  const { validateDiagnostics, assertAdapterContract } = await import("../adapter-contract.mjs");
  const { createAdapter } = await import("../adapters/wasm4.mjs");
  const validDiag = createAdapter().getDiagnostics();
  assert.equal(validateDiagnostics(validDiag).ok, true);

  // 1. Revoked Proxy returns { ok: false } without throwing.
  const { proxy: revokedDiag, revoke } = Proxy.revocable(validDiag, {});
  revoke();
  const revokedRes = validateDiagnostics(revokedDiag);
  assert.equal(revokedRes.ok, false);
  assert.ok(revokedRes.errors.length >= 1);

  // 2. Throwing getter returns { ok: false } without throwing.
  const throwingDiag = {
    ...validDiag,
    get frameCount() {
      throw new Error("diag getter bomb");
    },
  };
  assert.equal(validateDiagnostics(throwingDiag).ok, false);

  // 3. Prototype-inherited required fields must be rejected (Object.hasOwn check).
  const protoDiag = Object.create(validDiag);
  assert.equal(validateDiagnostics(protoDiag).ok, false);

  // 4. Null / undefined required fields must be rejected.
  for (const reqKey of ["systemId", "profileId", "executionTier", "frameCount", "paused", "loaded", "stepMode"]) {
    assert.equal(
      validateDiagnostics({ ...validDiag, [reqKey]: null }).ok,
      false,
      `required key '${reqKey}: null' must fail`,
    );
    assert.equal(
      validateDiagnostics({ ...validDiag, [reqKey]: undefined }).ok,
      false,
      `required key '${reqKey}: undefined' must fail`,
    );
  }

  // 5. Non-plain objects and own Symbol / dangerous keys must fail closed.
  assert.equal(validateDiagnostics(new Date()).ok, false);
  assert.equal(validateDiagnostics(new Uint8Array(4)).ok, false);
  assert.equal(validateDiagnostics({ ...validDiag, [Symbol("s")]: 1 }).ok, false);
  const polluted = JSON.parse(JSON.stringify(validDiag).replace("{", '{"__proto__":{"x":1},'));
  assert.equal(validateDiagnostics(polluted).ok, false);

  // 6. assertAdapterContract snapshots diagnostics strictly once (TOCTOU immunity).
  const baseAdapter = createAdapter();
  let stepReads = 0;
  const toctouAdapter = {
    ...baseAdapter,
    getDiagnostics() {
      return {
        ...validDiag,
        get instructionStep() {
          stepReads += 1;
          return stepReads === 1 ? false : true;
        },
      };
    },
  };
  assertAdapterContract(toctouAdapter);
  assert.equal(stepReads, 1, "assertAdapterContract must read diagnostic properties strictly once");

  // 7. CH-4(a): non-enumerable unexpected/secret diagnostic keys must be rejected.
  for (const secretKey of ["romBytes", "password", "secret"]) {
    const hiddenSecret = { ...validDiag };
    Object.defineProperty(hiddenSecret, secretKey, {
      value: "top-secret",
      enumerable: false,
      configurable: true,
    });
    const secretRes = validateDiagnostics(hiddenSecret);
    assert.equal(secretRes.ok, false, `non-enumerable '${secretKey}' must be rejected`);
    assert.ok(secretRes.errors.some((e) => e.includes(`unexpected diagnostic key: ${secretKey}`)));
  }

  // 8. CH-4(b): >256 diagnostic keys fail closed immediately with bounded error array.
  const hugeDiag = { ...validDiag };
  for (let i = 0; i < 300; i += 1) {
    hugeDiag[`k${i}`] = i;
  }
  const hugeRes = validateDiagnostics(hugeDiag);
  assert.equal(hugeRes.ok, false);
  assert.deepEqual(hugeRes.errors, ["too many diagnostic keys (max 256)"]);

  // 9. CH-4(c): assertAdapterContract captures required methods once (no method-lookup TOCTOU).
  let descMethodReads = 0;
  let diagMethodReads = 0;
  const methodToctouAdapter = { ...baseAdapter };
  Object.defineProperty(methodToctouAdapter, "describe", {
    enumerable: true,
    get() {
      descMethodReads += 1;
      return descMethodReads === 1 ? () => baseAdapter.describe() : () => ({ bogus: true });
    },
  });
  Object.defineProperty(methodToctouAdapter, "getDiagnostics", {
    enumerable: true,
    get() {
      diagMethodReads += 1;
      return diagMethodReads === 1 ? () => validDiag : () => ({ romBytes: "leaked" });
    },
  });
  assertAdapterContract(methodToctouAdapter);
  assert.equal(descMethodReads, 1, "assertAdapterContract must read adapter.describe strictly once");
  assert.equal(diagMethodReads, 1, "assertAdapterContract must read adapter.getDiagnostics strictly once");
});

test("validateSystemDescriptor, createSystemRegistry, and all 25 adapters handle pure-JSON non-primitive runtimeKind and F3 evidenceRef attacks cleanly (oracle: #32083 CH-2 & F3)", async () => {
  const base = BUILTIN_SYSTEMS[0];
  const badRuntimeKind = JSON.parse('{"toString":null,"valueOf":null}');
  const withConf = sampleDescriptor({
    runtimeKind: badRuntimeKind,
    rocAppPlatform: false,
    rocPlatformConformance: {},
  });
  const withCatalogTier = sampleDescriptor({
    runtimeKind: badRuntimeKind,
    rocAppPlatform: false,
    compatibility: { ...base.compatibility, tier: "id-roc-catalog" },
  });

  // CH-2: validateSystemDescriptor returns { ok: false } cleanly without throwing TypeError.
  for (const payload of [withConf, withCatalogTier]) {
    const res = validateSystemDescriptor(payload);
    assert.equal(res.ok, false);
    assert.ok(res.errors.length >= 2);

    let regErr = null;
    try {
      createSystemRegistry([payload]);
    } catch (e) {
      regErr = e;
    }
    assert.ok(regErr instanceof Error);
    assert.notEqual(regErr.name, "TypeError", `createSystemRegistry leaked TypeError: ${regErr.message}`);
    assert.match(regErr.message, /Invalid system descriptor/);
  }

  // CH-2: all 25 built-in adapters throw domain Error (not raw TypeError) on bad runtimeKind.
  for (const sys of defaultRegistry.list()) {
    const relMod = sys.adapterModule.replace(/^pkgs\/id-explorer\/platforms\//, "../");
    const mod = await import(relMod);
    const hostile = {
      ...sys,
      runtimeKind: badRuntimeKind,
      rocAppPlatform: false,
      rocPlatformConformance: {},
    };
    let err = null;
    try {
      mod.createAdapter(hostile);
    } catch (e) {
      err = e;
    }
    assert.ok(err instanceof Error, `${sys.systemId} must reject hostile runtimeKind`);
    assert.notEqual(err.name, "TypeError", `${sys.systemId} leaked raw TypeError: ${err.message}`);
  }

  // F3: digit-adjacent placeholders, control chars, and zero-width split tokens fail closed while normal words pass.
  const catalogCompat = { ...base.compatibility, tier: "id-roc-catalog" };
  for (const badRef of [
    "#21467todo",
    "todo21467",
    "#21467pending",
    "none21467",
    "placeholder21467",
    "tbd21467",
    "unknown21467",
    "n/a21467",
    "#21467\u0000",
    "#21467\nTODO",
    "#21467\r\nok",
    "#21467 pe\u200bnding",
    "#21467\u200b",
    "#21467\ufeff",
    "#21467 UN\u212aNOWN",
    "#21467 un\u212anown",
  ]) {
    const res = validateSystemDescriptor(
      sampleDescriptor({
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: catalogCompat,
        rocPlatformConformance: sampleConformance({ evidenceRef: badRef }),
      }),
    );
    assert.equal(res.ok, false, `F3 evidenceRef ${JSON.stringify(badRef)} must fail closed`);
  }

  for (const goodRef of [
    "milestone #21467 report",
    "spending #21467 conformance",
    "conformance #21467 ok",
    "   #21467   ",
  ]) {
    const res = validateSystemDescriptor(
      sampleDescriptor({
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: catalogCompat,
        rocPlatformConformance: sampleConformance({ evidenceRef: goodRef }),
      }),
    );
    assert.equal(res.ok, true, `valid evidenceRef ${JSON.stringify(goodRef)} must pass: ${JSON.stringify(res)}`);
  }
});

test("createSystemRegistry fails closed on hostile Proxy descriptors with invalid lengths, revoked Proxies, and throwing index getters (oracle: #32083 R3 Proxy hardening)", () => {
  for (const badLen of [Number.NaN, -1, Number.POSITIVE_INFINITY, 2 ** 53, 1.5, "1", null, undefined, Symbol("len")]) {
    const proxy = new Proxy([], {
      get(target, prop, receiver) {
        if (prop === "length") return badLen;
        return Reflect.get(target, prop, receiver);
      },
    });
    assert.throws(
      () => createSystemRegistry(proxy),
      (err) => err instanceof TypeError && err.message === "createSystemRegistry expects an array of descriptors",
      `expected TypeError for Proxy length=${String(badLen)}`,
    );
  }

  const throwingLenProxy = new Proxy([], {
    get(target, prop, receiver) {
      if (prop === "length") throw new Error("length bomb");
      return Reflect.get(target, prop, receiver);
    },
  });
  assert.throws(
    () => createSystemRegistry(throwingLenProxy),
    (err) => err instanceof TypeError && err.message === "createSystemRegistry expects an array of descriptors",
  );

  const { proxy: revoked, revoke } = Proxy.revocable([], {});
  revoke();
  assert.throws(() => createSystemRegistry(revoked), TypeError);

  const throwingIndexProxy = new Proxy([BUILTIN_SYSTEMS[0]], {
    get(target, prop, receiver) {
      if (prop === "0") throw new Error("index bomb");
      return Reflect.get(target, prop, receiver);
    },
  });
  assert.throws(
    () => createSystemRegistry(throwingIndexProxy),
    (err) => err instanceof Error && err.name !== "TypeError" && /failed reading descriptor entry at index 0/.test(err.message),
  );
});

test("all 25 BUILTIN_SYSTEMS carry 40-char commit-pinned upstreamUrl, vendorUrl, licenseUrl, revision and validateSystemDescriptor rejects unpinned URLs (oracle: Finding #12)", () => {
  const sha40Re = /^[0-9a-f]{40}$/;
  const upstreamPinnedRe = /^https:\/\/github\.com\/[^/]+\/[^/]+\/(?:tree|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
  const vendorPinnedRe = /^https:\/\/github\.com\/developing-today-vendored\/[^/]+\/(?:tree|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
  const licensePinnedRe = /^https:\/\/github\.com\/[^/]+\/[^/]+\/blob\/([0-9a-f]{40})\/.+$/;

  const systems = defaultRegistry.list();
  assert.equal(systems.length, 25);

  for (const sys of systems) {
    const { upstreamUrl, revision, vendorUrl, licenseUrl } = sys.license;
    assert.match(revision, sha40Re, `${sys.systemId} revision must be 40-char hex SHA`);
    const upMatch = upstreamPinnedRe.exec(upstreamUrl);
    assert.ok(upMatch, `${sys.systemId} upstreamUrl must be commit-pinned: ${upstreamUrl}`);
    assert.equal(upMatch[1], revision, `${sys.systemId} upstreamUrl SHA must match revision`);

    const venMatch = vendorPinnedRe.exec(vendorUrl);
    assert.ok(venMatch, `${sys.systemId} vendorUrl must be commit-pinned developing-today-vendored URL: ${vendorUrl}`);
    assert.equal(venMatch[1], revision, `${sys.systemId} vendorUrl SHA must match revision`);

    const licMatch = licensePinnedRe.exec(licenseUrl);
    assert.ok(licMatch, `${sys.systemId} licenseUrl must be commit-pinned blob URL: ${licenseUrl}`);
    assert.equal(licMatch[1], revision, `${sys.systemId} licenseUrl SHA must match revision`);
  }

  // DOS descriptor supports .com and .exe up to 512 KiB
  const dos = defaultRegistry.get("dos");
  assert.deepEqual(dos.extensions, [".com", ".exe"]);
  assert.equal(dos.limits.maxRomBytes, 524288);
  assert.match(dos.displayName, /\.COM\/\.EXE/);
  assert.match(dos.compatibility.scope, /\.COM & MZ \.EXE/);

  // Finding #19A: all 9 event-audio VMs (including uxn) report capabilities.audio === "tone" with accurate prose
  for (const id of ["tic80", "pico8", "liko12", "pyxel", "lowres-nx", "vircon32", "zzt", "makecode-arcade", "uxn"]) {
    assert.equal(defaultRegistry.get(id).capabilities.audio, "tone", `${id} audio must be "tone"`);
    assert.doesNotMatch(defaultRegistry.get(id).compatibility.scope, /muted-metadata|muted SPU|muted Audio/i);
  }

  // validateSystemDescriptor must reject unpinned URLs, branch refs, mismatched SHAs,
  // raw/encoded path traversals, percent-encoded CRLF/control chars, insecure http://,
  // query/fragment injection, and missing fields (oracle: Finding #12 + M3 Challenger 1 Defects 1-4)
  const validSha = BUILTIN_SYSTEMS[0].license.revision;
  const otherSha = "1".repeat(40);
  const badLicenses = [
    { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: "https://github.com/aduros/wasm4" },
    { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: "https://github.com/aduros/wasm4/tree/main" },
    { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: `https://github.com/aduros/wasm4/tree/${otherSha}` },
    { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: "https://wasm4.org/docs/" },
    { ...BUILTIN_SYSTEMS[0].license, revision: "clean-room-spec-v1" },
    { ...BUILTIN_SYSTEMS[0].license, vendorUrl: "https://github.com/developing-today-vendored/wasm4" },
    { ...BUILTIN_SYSTEMS[0].license, vendorUrl: `https://github.com/not-vendored/wasm4/tree/${validSha}` },
    { ...BUILTIN_SYSTEMS[0].license, vendorUrl: "" },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: "https://github.com/aduros/wasm4/blob/main/LICENSE.txt" },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${otherSha}/LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: "" },
    // Defect 1: mismatched vendorUrl SHA vs revision
    { ...BUILTIN_SYSTEMS[0].license, vendorUrl: `https://github.com/developing-today-vendored/wasm4/tree/${otherSha}` },
    // Defect 2: raw dot/dot-dot path traversal collapsed by new URL()
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/sub/../LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/./LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: `https://github.com/aduros/wasm4/tree/${validSha}/a/../b` },
    { ...BUILTIN_SYSTEMS[0].license, vendorUrl: `https://github.com/developing-today-vendored/wasm4/tree/${validSha}/a/../b` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}//LICENSE.txt` },
    // Defect 3: percent-encoded CRLF / control chars and double/triple-encoded path traversal
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LICENSE%0d%0aX-Hdr:1` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LICENSE%00.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/%252e%252e/LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/%25252e%25252e/LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/sub/%2e%2e/LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/a%252fb/LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/a%255cb/LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LICENSE%250d%250a` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LICENSE?foo=%0d%0a` },
    { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: `https://github.com/aduros/wasm4/tree/${validSha}?ref=main` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LICENSE.txt#L1` },
    // Defect 4: insecure http:// scheme on commit-pinned GitHub URLs
    { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: `http://github.com/aduros/wasm4/tree/${validSha}` },
    { ...BUILTIN_SYSTEMS[0].license, vendorUrl: `http://github.com/developing-today-vendored/wasm4/tree/${validSha}` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `http://github.com/aduros/wasm4/blob/${validSha}/LICENSE.txt` },
    // Challenger 1 v2 Defect 1: explicit :443, custom :8443, and empty trailing ':' ports
    { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: `https://github.com:443/aduros/wasm4/tree/${validSha}` },
    { ...BUILTIN_SYSTEMS[0].license, vendorUrl: `https://github.com:443/developing-today-vendored/wasm4/tree/${validSha}` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com:443/aduros/wasm4/blob/${validSha}/LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://www.github.com:443/aduros/wasm4/blob/${validSha}/LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com:8443/aduros/wasm4/blob/${validSha}/LICENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com:/aduros/wasm4/blob/${validSha}/LICENSE.txt` },
    // Challenger 1 v2 Defect 2: interior ASCII/Unicode whitespace and HTML/quote delimiters
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/<script>` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LI CENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LI\u00a0CENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LI\u3000CENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LIC"ENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LIC'ENSE.txt` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/%3cscript%3e` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LICENSE%25ZZ` },
    // M3 polish: double/triple-encoded invalid UTF-8 must fail closed (no Latin-1 fallback on round >= 1)
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LICENSE%25ff` },
    { ...BUILTIN_SYSTEMS[0].license, licenseUrl: `https://github.com/aduros/wasm4/blob/${validSha}/LICENSE%2525ff` },
    { ...BUILTIN_SYSTEMS[0].license, upstreamUrl: `https://github.com/aduros/wasm4/tree/${validSha}/dir%25fe` },
  ];
  for (const badLic of badLicenses) {
    const res = validateSystemDescriptor(sampleDescriptor({ license: badLic }));
    assert.equal(res.ok, false, `expected reject for unpinned/invalid license ${JSON.stringify(badLic)}`);
    const strictRes = validateSystemDescriptor(sampleDescriptor({ license: badLic }), {
      requireCommitPinnedLicense: true,
    });
    assert.equal(strictRes.ok, false, `expected strict reject for ${JSON.stringify(badLic)}`);
  }

  // All descriptors (including legacy ones omitting vendorUrl/licenseUrl or using branch/tag refs)
  // MUST fail closed now that all 25/25 adapters carry commit-pinned license blocks.
  const legacyUnpinned = sampleDescriptor({
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/aduros/wasm4",
      revision: "clean-room-spec-v1",
      noticesPath: "pkgs/id-explorer/platforms/notices/wasm4.json",
    },
  });
  assert.equal(
    validateSystemDescriptor(legacyUnpinned, { requireCommitPinnedLicense: true }).ok,
    false,
    "requireCommitPinnedLicense: true must reject unpinned legacy descriptor"
  );
  assert.equal(
    validateSystemDescriptor(legacyUnpinned).ok,
    false,
    "unpinned legacy descriptor must be rejected fail-closed by default"
  );
  for (const badBranchUrl of [
    "https://github.com/aduros/wasm4/tree/main",
    "https://github.com/aduros/wasm4/tree/master",
    "https://github.com/aduros/wasm4/blob/main/LICENSE.txt",
    "https://github.com/aduros/wasm4/refs/heads/main",
    "https://github.com/aduros/wasm4/refs/tags/v2.6.0",
    "https://github.com/aduros/wasm4/releases/tag/v2.6.0",
  ]) {
    const branchDesc = sampleDescriptor({
      license: {
        spdx: "MIT",
        upstreamUrl: badBranchUrl,
        revision: "clean-room-spec-v1",
        noticesPath: "pkgs/id-explorer/platforms/notices/wasm4.json",
      },
    });
    assert.equal(
      validateSystemDescriptor(branchDesc).ok,
      false,
      `branch/tag URL must always be rejected: ${badBranchUrl}`
    );
  }
});
