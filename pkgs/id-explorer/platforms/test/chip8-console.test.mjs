// Tests for M3-B1 (#31684): CHIP-8 Cartridge Console + Contract #3 Adapter.
// Every test names its oracle and never fabricates CHIP-8 opcode results.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { assertAdapterContract } from "../adapter-contract.mjs";
import {
  CHIP8_CORE_MAX_MEMORY_BYTES,
  CHIP8_MAX_ROM_BYTES,
  CHIP8_SYSTEM_DESCRIPTOR,
  XOCHIP_MAX_ROM_BYTES,
  XOCHIP_MEM_BYTES,
  createAdapter,
  createChip8Adapter,
  validateChip8CoreWasm,
} from "../adapters/chip8.mjs";
import {
  CHIP8_PROFILES,
  buildChip8DeepLink,
  createChip8Catalog,
  createChip8Console,
} from "../chip8-console.mjs";
import { buildSaveKey, createSaveEnvelope } from "../save-envelope.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "../../../..");
const manifestPath = path.join(repoRoot, "pkgs/id/apps/chip8/cartridges/manifest.json");
const romsDir = path.join(repoRoot, "pkgs/id/apps/chip8/cartridges/roms");
const stdioBinary = path.join(repoRoot, "pkgs/id/apps/chip8/stdio/chip8-stdio");

const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
const readRom = (entry) => {
  const filename = entry.upstreamUrl.split("/").pop();
  return new Uint8Array(fs.readFileSync(path.join(romsDir, filename)));
};

const cartA = manifest.cartridges[0]; // chip8/1dcell
const cartB = manifest.cartridges[1]; // chip8/8ceattourny-d1
const romA = readRom(cartA);
const romB = readRom(cartB);

/**
 * Transparent protocol spy matching Game.roc's JSON lifecycle contract.
 * Does NOT emulate CHIP-8 opcodes; only tracks lifecycle counters/state
 * strictly from commands sent by the adapter/console.
 */
function createLifecycleHostSpy() {
  const commands = [];
  const validProfiles = new Set(["chip8", "superchip", "xochip"]);
  const profileMem = (p) => (p === "xochip" ? 65536 : 4096);
  const profileMaxRom = (p) => profileMem(p) - 512;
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

  const toRecords = () => ({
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
    demo: 0,
    demo_name: "none",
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
    mem_size: profileMem(state.cart_profile),
    max_rom_bytes: profileMaxRom(state.cart_profile),
    planes: state.planes,
    pitch: state.pitch,
    audio_pattern: state.audio_pattern,
    rpl: state.rpl,
  });

  return {
    executionTier: "protocol-spy",
    commands,
    dispatch(raw) {
      commands.push(raw);
      let msg;
      try {
        msg = JSON.parse(raw);
      } catch {
        return;
      }
      if (msg.kind === "LoadHex") {
        const resolved = msg.profile ? msg.profile : "chip8";
        if (!validProfiles.has(resolved)) {
          state = { ...state, error: "unsupported_profile" };
          return;
        }
        const byteLen = (msg.hex ?? "").length / 2;
        if (byteLen > profileMaxRom(resolved)) {
          state = { ...state, error: "rom_too_large" };
          return;
        }
        const rawRate = typeof msg.tickrate === "number" ? Math.trunc(msg.tickrate) : 10;
        const tickrate = rawRate <= 0 ? 10 : Math.min(1000, rawRate);
        state = {
          cart_id: msg.id ?? "",
          cart_digest: msg.digest ?? "",
          cart_profile: resolved,
          cart_rom: msg.hex ?? "",
          running: false,
          halted: false,
          error: "",
          pc: 512,
          cycles: 0,
          dt: 5, // deterministic non-zero timer for Tick independence tests
          st: 3,
          sp: 0,
          tickrate,
          hires: false,
          planes: 1,
          pitch: 64,
          audio_pattern: "00".repeat(16),
          rpl: Array(16).fill(0),
          keys: Array(16).fill(0),
        };
      } else if (msg.kind === "Pause") {
        state = { ...state, running: false };
      } else if (msg.kind === "Resume") {
        if (!state.cart_rom) {
          state = { ...state, error: "no_cartridge", running: false };
        } else if (!state.halted) {
          state = { ...state, running: true, error: "" };
        }
      } else if (msg.kind === "Step") {
        const n = Math.max(1, Math.min(10000, msg.count ?? 1));
        state = { ...state, pc: state.pc + 2 * n, cycles: state.cycles + n };
      } else if (msg.kind === "Tick") {
        const n = Math.max(1, Math.min(600, msg.count ?? 1));
        state = {
          ...state,
          dt: Math.max(0, state.dt - n),
          st: Math.max(0, state.st - n),
        };
      } else if (msg.kind === "RunFrame") {
        if (state.cart_rom && !state.halted && (state.running || msg.force)) {
          state = {
            ...state,
            pc: state.pc + 2 * state.tickrate,
            cycles: state.cycles + state.tickrate,
            dt: Math.max(0, state.dt - 1),
            st: Math.max(0, state.st - 1),
          };
        }
      } else if (msg.kind === "KeyDown" && msg.key >= 0 && msg.key < 16) {
        const keys = [...state.keys];
        keys[msg.key] = 1;
        state = { ...state, keys };
      } else if (msg.kind === "KeyUp" && msg.key >= 0 && msg.key < 16) {
        const keys = [...state.keys];
        keys[msg.key] = 0;
        state = { ...state, keys };
      } else if (msg.kind === "Reset") {
        state = {
          ...state,
          running: false,
          halted: false,
          error: "",
          pc: 512,
          cycles: 0,
          dt: 5,
          st: 3,
          sp: 0,
          hires: false,
          planes: 1,
          pitch: 64,
          audio_pattern: "00".repeat(16),
          rpl: Array(16).fill(0),
          keys: Array(16).fill(0),
        };
      } else if (msg.kind === "Eject") {
        state = {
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
      }
    },
    records: () => JSON.stringify(toRecords()),
    snapshot: () =>
      JSON.stringify({
        v_ver: state.cart_profile === "chip8" ? 2 : 3,
        ...state,
        rpl: "00".repeat(16),
      }),
    restore(raw) {
      const doc = JSON.parse(raw);
      if (doc.v_ver !== 1 && doc.v_ver !== 2 && doc.v_ver !== 3) {
        state = { ...state, error: "unsupported_snapshot_version" };
        return;
      }
      const resolved = doc.v_ver >= 2 ? (doc.cart_profile || "chip8") : "chip8";
      if (!validProfiles.has(resolved)) {
        state = { ...state, error: "unsupported_profile" };
        return;
      }
      if (state.cart_rom.length > 0 && resolved !== state.cart_profile) {
        state = { ...state, error: "profile_mismatch" };
        return;
      }
      if (doc.v_ver === 1) {
        state = {
          ...state,
          ...doc,
          cart_id: "",
          cart_digest: "",
          cart_profile: "chip8",
          cart_rom: "",
          running: false,
          tickrate: 10,
          hires: false,
          planes: 1,
          pitch: 64,
        };
        return;
      }
      state = { ...state, ...doc, cart_profile: resolved };
    },
    view: () => JSON.stringify({ kind: "screen", version: 1, width: state.hires ? 128 : 64, height: state.hires ? 64 : 32, rows: [] }),
  };
}

test("oracle (M1 Contract #3): createChip8Adapter satisfies assertAdapterContract and fails closed without host", () => {
  const spy = createLifecycleHostSpy();
  const adapter = createChip8Adapter({ host: spy });
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "chip8");
  assert.equal(desc.profileId, "chip8");
  assert.equal(desc.capabilities.stepMode, "instruction");
  assert.equal(adapter.getDiagnostics().instructionStep, true);
  assert.equal(desc.limits.maxRomBytes, CHIP8_MAX_ROM_BYTES);

  // Without a host bridge, execution must fail closed (never fake opcode results).
  const unattached = createChip8Adapter();
  assertAdapterContract(unattached);
  const res = unattached.load(romA, { cartId: cartA.cartridgeId });
  assert.equal(res.ok, false);
  assert.equal(res.code, "missing_vm_host");
});

test("oracle (M3-B1 #31684): catalog loads all 76 CC0-1.0 CHIP-8/Super-CHIP/XO-CHIP ROMs matching real SHA-256 and byte sizes", () => {
  const consoleUi = createChip8Console({ manifest, host: createLifecycleHostSpy() });
  const list = consoleUi.catalog.list();
  assert.equal(list.length, 76);
  const profileCounts = { chip8: 0, superchip: 0, xochip: 0 };
  for (const entry of list) {
    assert.ok(Object.hasOwn(profileCounts, entry.profileId), `unexpected profileId ${entry.profileId}`);
    assert.equal(entry.systemId, entry.profileId, entry.cartridgeId);
    profileCounts[entry.profileId] += 1;
    assert.equal(entry.spdx, "CC0-1.0");
    const bytes = readRom(entry);
    assert.equal(bytes.byteLength, entry.sizeBytes, entry.cartridgeId);
    assert.equal(sha256Hex(bytes), entry.sha256, entry.cartridgeId);
  }
  assert.deepEqual(profileCounts, { chip8: 40, superchip: 17, xochip: 19 });
});

test("oracle (M3-B1 #31684): browse/search/filter/next/prev never insert, pause, or disturb running cart", () => {
  const host = createLifecycleHostSpy();
  const consoleUi = createChip8Console({ manifest, host });

  const played = consoleUi.playCartridge({ cartridgeId: cartA.cartridgeId, romBytes: romA });
  assert.equal(played.ok, true);
  consoleUi.runFrame();
  const before = consoleUi.getConsoleState();
  assert.equal(before.insertedCart.cartridgeId, cartA.cartridgeId);
  assert.equal(before.running, true);
  const cmdsBefore = host.commands.length;

  // Browsing, searching, filtering, and moving highlight must NOT issue VM commands.
  const searchHits = consoleUi.browse({ query: "attourny" });
  assert.ok(searchHits.length >= 1);
  consoleUi.highlightNext();
  consoleUi.highlightPrevious();
  consoleUi.highlight(cartB.cartridgeId);
  consoleUi.browse({ query: "", creator: "SystemLogoff" });

  const after = consoleUi.getConsoleState();
  assert.equal(after.insertedCart.cartridgeId, cartA.cartridgeId);
  assert.equal(after.running, true);
  assert.equal(after.pc, before.pc);
  assert.equal(after.cycles, before.cycles);
  assert.equal(host.commands.length, cmdsBefore);
});

test("oracle (M3-B1 #31684): insert validates exact SHA-256, size, and profile non-destructively", () => {
  const consoleUi = createChip8Console({ manifest, host: createLifecycleHostSpy() });
  assert.equal(consoleUi.playCartridge({ cartridgeId: cartA.cartridgeId, romBytes: romA }).ok, true);
  consoleUi.step(3);
  const snapBefore = consoleUi.getConsoleState();

  // Corrupted byte (same size, wrong SHA-256).
  const badBytes = new Uint8Array(romA);
  badBytes[0] ^= 0xff;
  const badDigest = consoleUi.insertCartridge({ cartridgeId: cartA.cartridgeId, romBytes: badBytes });
  assert.equal(badDigest.ok, false);
  assert.equal(badDigest.code, "digest_mismatch");

  // Oversized ROM (>3584 bytes).
  const oversized = new Uint8Array(CHIP8_MAX_ROM_BYTES + 1);
  const tooBig = consoleUi.insertCartridge({ cartridgeId: cartA.cartridgeId, romBytes: oversized });
  assert.equal(tooBig.ok, false);
  assert.equal(tooBig.code, "rom_too_large");

  // Wrong size vs manifest.
  const wrongSize = consoleUi.insertCartridge({ cartridgeId: cartB.cartridgeId, romBytes: romA });
  assert.equal(wrongSize.ok, false);
  assert.equal(wrongSize.code, "size_mismatch");

  // Active cartridge must remain completely intact and running.
  const snapAfter = consoleUi.getConsoleState();
  assert.equal(snapAfter.insertedCart.cartridgeId, snapBefore.insertedCart.cartridgeId);
  assert.equal(snapAfter.pc, snapBefore.pc);
  assert.equal(snapAfter.cycles, snapBefore.cycles);
  assert.equal(snapAfter.running, true);
});

test("oracle (M3-B1 #31684): deep links pin slug + sha256 prefix and reject ambiguous, mismatched, or traversal routes", () => {
  const consoleUi = createChip8Console({ manifest, host: createLifecycleHostSpy() });
  const link = buildChip8DeepLink(cartA, 12);
  assert.equal(link, cartA.deepLink);
  const [pathname, search] = link.split("?");
  const resolved = consoleUi.resolveDeepLink(pathname, "?" + search);
  assert.equal(resolved.ok, true);
  assert.equal(resolved.cartridge.cartridgeId, cartA.cartridgeId);

  // Mismatched digest prefix.
  const mismatch = consoleUi.resolveDeepLink(pathname, "?sha256=deadbeefdead");
  assert.equal(mismatch.ok, false);
  assert.equal(mismatch.code, "digest_mismatch");

  // Missing digest prefix.
  const unpinned = consoleUi.resolveDeepLink(pathname, "");
  assert.equal(unpinned.ok, false);
  assert.equal(unpinned.code, "missing_digest_prefix");

  // Path traversal rejected by M1 parseConsoleRoute.
  const traversal = consoleUi.resolveDeepLink("/try/system/chip8/cart/%2e%2e/", "?sha256=b06031615d80");
  assert.equal(traversal.ok, false);
  assert.equal(traversal.code, "invalid_route");

  // Unknown slug.
  const notFound = consoleUi.resolveDeepLink("/try/system/chip8/cart/no-such-rom/", "?sha256=b06031615d80");
  assert.equal(notFound.ok, false);
  assert.equal(notFound.code, "not_found");

  // Short (<8 hex chars) or uppercase digest prefix rejected.
  const shortPrefix = consoleUi.resolveDeepLink(pathname, "?sha256=b060");
  assert.equal(shortPrefix.ok, false);
  assert.equal(shortPrefix.code, "invalid_route");
});

test("oracle (M3-B1 #31684): Run/Pause/Step/Tick/Reset/Eject maintain strict transport independence", () => {
  const consoleUi = createChip8Console({ manifest, host: createLifecycleHostSpy() });

  // Empty console refuses step/resume/reset cleanly.
  assert.equal(consoleUi.resume().code, "no_cartridge");
  assert.equal(consoleUi.step().code, "no_cartridge");
  assert.equal(consoleUi.resetSameRom().code, "no_cartridge");

  // Insert starts paused.
  assert.equal(consoleUi.insertCartridge({ cartridgeId: cartA.cartridgeId, romBytes: romA, tickrate: 6 }).ok, true);
  assert.equal(consoleUi.getConsoleState().paused, true);
  assert.equal(consoleUi.getConsoleState().running, false);

  // Paused runFrame is a strict no-op.
  const p0 = consoleUi.getConsoleState();
  const skip = consoleUi.runFrame();
  assert.equal(skip.ok, true);
  assert.equal(skip.skipped, true);
  assert.equal(consoleUi.getConsoleState().cycles, p0.cycles);

  // Step advances PC/cycles without decrementing timers.
  const dt0 = consoleUi.getConsoleState().dt;
  consoleUi.step(1);
  const afterStep = consoleUi.getConsoleState();
  assert.equal(afterStep.cycles, 1);
  assert.equal(afterStep.pc, 514);
  assert.equal(afterStep.dt, dt0);

  // Tick decrements timers without advancing PC/cycles.
  consoleUi.tickTimer(2);
  const afterTick = consoleUi.getConsoleState();
  assert.equal(afterTick.dt, dt0 - 2);
  assert.equal(afterTick.pc, 514);
  assert.equal(afterTick.cycles, 1);

  // Resume + RunFrame runs bounded tickrate burst; Pause stops immediately.
  consoleUi.resume();
  assert.equal(consoleUi.getConsoleState().running, true);
  consoleUi.runFrame();
  assert.equal(consoleUi.getConsoleState().cycles, 7);
  consoleUi.pause();
  consoleUi.runFrame();
  assert.equal(consoleUi.getConsoleState().cycles, 7);
  assert.equal(consoleUi.getConsoleState().paused, true);

  // Reset reboots the SAME pinned ROM (keeps cart_id & digest, resets PC/cycles).
  const reset = consoleUi.resetSameRom();
  assert.equal(reset.ok, true);
  const afterReset = consoleUi.getConsoleState();
  assert.equal(afterReset.insertedCart.cartridgeId, cartA.cartridgeId);
  assert.equal(afterReset.pc, 512);
  assert.equal(afterReset.cycles, 0);
  assert.equal(afterReset.paused, true);

  // Eject is separate from Reset and clears cart to empty console.
  assert.equal(consoleUi.eject().ok, true);
  const afterEject = consoleUi.getConsoleState();
  assert.equal(afterEject.insertedCart, null);
  assert.equal(afterEject.deepLink, null);
  assert.equal(afterEject.running, false);
});

test("oracle (M3-B1 #31684): per-cart + per-profile save isolation never leaks or clobbers across carts", () => {
  const consoleUi = createChip8Console({ manifest, host: createLifecycleHostSpy() });

  // Load A, advance 5 steps.
  consoleUi.insertCartridge({ cartridgeId: cartA.cartridgeId, romBytes: romA });
  consoleUi.step(5);
  assert.equal(consoleUi.getConsoleState().cycles, 5);

  // Switch to B: checkpoints A under A's isolated key, B starts at cycles=0.
  const swB = consoleUi.insertCartridge({ cartridgeId: cartB.cartridgeId, romBytes: romB });
  assert.equal(swB.ok, true);
  assert.equal(swB.restored, false);
  assert.equal(consoleUi.getConsoleState().cycles, 0);
  const keyA = buildSaveKey("chip8", "chip8", cartA.sha256);
  const keyB = buildSaveKey("chip8", "chip8", cartB.sha256);
  assert.notEqual(keyA, keyB);
  assert.equal(consoleUi.saveStore.has("chip8", "chip8", cartA.sha256), true);

  // Advance B 9 steps, try restoring A's save envelope while B is inserted -> must refuse!
  consoleUi.step(9);
  const envA = consoleUi.saveStore.get("chip8", "chip8", cartA.sha256);
  const crossRestore = consoleUi.restoreSave(envA);
  assert.equal(crossRestore.ok, false);
  assert.equal(crossRestore.code, "digest_mismatch");
  assert.equal(consoleUi.getConsoleState().cycles, 9);

  // Profile mismatch envelope must also refuse without mutating B.
  const wrongProfileEnv = createSaveEnvelope({
    systemId: "chip8",
    profileId: "superchip",
    cartId: cartB.cartridgeId,
    sha256: cartB.sha256,
    stateVersion: 2,
    payload: { vmSnapshot: JSON.stringify({ v_ver: 2, cart_profile: "superchip" }) },
  });
  const profRefused = consoleUi.restoreSave(wrongProfileEnv);
  assert.equal(profRefused.ok, false);
  assert.equal(profRefused.code, "profile_mismatch");
  assert.equal(consoleUi.getConsoleState().cycles, 9);

  // Switch back to A -> restores A's saved cycles=5 automatically!
  const swA = consoleUi.insertCartridge({ cartridgeId: cartA.cartridgeId, romBytes: romA });
  assert.equal(swA.ok, true);
  assert.equal(swA.restored, true);
  assert.equal(consoleUi.getConsoleState().cycles, 5);
});

test("oracle (M3-B2 #31680): profile selector activates superchip/xochip with honest limits and strict profile_mismatch isolation", () => {
  const byId = new Map(CHIP8_PROFILES.map((p) => [p.id, p]));
  assert.equal(byId.get("chip8").supported, true);
  assert.equal(byId.get("superchip").supported, true);
  assert.equal(byId.get("superchip").reason, null);
  assert.equal(byId.get("superchip").maxRomBytes, 3584);
  assert.equal(byId.get("superchip").planes, 1);
  assert.equal(byId.get("xochip").supported, true);
  assert.equal(byId.get("xochip").reason, null);
  assert.equal(byId.get("xochip").maxRomBytes, 65024);
  assert.equal(byId.get("xochip").memoryBytes, 65536);
  assert.equal(byId.get("xochip").planes, 2);
  assert.equal(byId.get("xochip").audioPatternBytes, 16);

  const consoleUi = createChip8Console({ manifest, host: createLifecycleHostSpy() });
  assert.equal(consoleUi.playCartridge({ cartridgeId: cartA.cartridgeId, romBytes: romA }).ok, true);
  consoleUi.step(2);
  const chip8SaveBefore = consoleUi.saveCurrent();
  assert.equal(chip8SaveBefore.ok, true);

  // Selecting superchip saves & pauses cleanly and refuses mismatched chip8 insert/resume/runFrame/restore.
  const sel = consoleUi.selectProfile("superchip");
  assert.equal(sel.ok, true);
  assert.equal(sel.playable, true);
  assert.equal(consoleUi.getConsoleState().paused, true);
  assert.equal(consoleUi.getConsoleState().profileSupported, true);
  assert.equal(consoleUi.resume().code, "profile_mismatch");
  assert.equal(consoleUi.runFrame().code, "profile_mismatch");
  assert.equal(
    consoleUi.insertCartridge({ cartridgeId: cartB.cartridgeId, romBytes: romB }).code,
    "profile_mismatch",
  );
  assert.equal(consoleUi.restoreSave(chip8SaveBefore.envelope).code, "profile_mismatch");
  assert.equal(consoleUi.saveStore.has("chip8", "chip8", cartA.sha256), true);

  // Unknown profile fails non-destructively.
  assert.equal(consoleUi.selectProfile("megachip").code, "unknown_profile");

  // Returning to chip8 re-enables playback cleanly with prior save intact.
  const back = consoleUi.selectProfile("chip8");
  assert.equal(back.ok, true);
  assert.equal(back.playable, true);
  assert.equal(consoleUi.restoreSave(chip8SaveBefore.envelope).ok, true);
  assert.equal(consoleUi.resume().ok, true);
});

test("oracle (PBT, M3-B1 #31684): random sequences of console actions preserve isolation, pause, and reset invariants", () => {
  const carts = [
    { entry: cartA, bytes: romA },
    { entry: cartB, bytes: romB },
    { entry: manifest.cartridges[2], bytes: readRom(manifest.cartridges[2]) },
  ];
  const consoleUi = createChip8Console({ manifest, host: createLifecycleHostSpy() });
  let seed = 0x31684;
  const nextInt = (max) => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed % max;
  };

  for (let i = 0; i < 200; i += 1) {
    const op = nextInt(9);
    const before = consoleUi.getConsoleState();
    if (op === 0) {
      // Browse/next/prev never alter insertedCart or running/pc/cycles.
      consoleUi.highlightNext();
      const after = consoleUi.getConsoleState();
      assert.equal(after.insertedCart?.cartridgeId ?? null, before.insertedCart?.cartridgeId ?? null);
      assert.equal(after.running, before.running);
      assert.equal(after.pc, before.pc);
      assert.equal(after.cycles, before.cycles);
    } else if (op === 1) {
      const pick = carts[nextInt(carts.length)];
      const res = consoleUi.insertCartridge({ cartridgeId: pick.entry.cartridgeId, romBytes: pick.bytes });
      assert.equal(res.ok, true);
      assert.equal(consoleUi.getConsoleState().insertedCart.sha256, pick.entry.sha256);
    } else if (op === 2) {
      consoleUi.resume();
    } else if (op === 3) {
      consoleUi.pause();
      assert.equal(consoleUi.getConsoleState().paused, true);
    } else if (op === 4) {
      const res = consoleUi.runFrame();
      if (before.insertedCart && before.paused) {
        assert.equal(res.skipped, true);
        assert.equal(consoleUi.getConsoleState().cycles, before.cycles);
        assert.equal(consoleUi.getConsoleState().pc, before.pc);
      }
    } else if (op === 5) {
      const res = consoleUi.step(1);
      if (before.insertedCart) {
        assert.equal(res.ok, true);
        assert.equal(consoleUi.getConsoleState().dt, before.dt);
        assert.equal(consoleUi.getConsoleState().st, before.st);
      }
    } else if (op === 6) {
      const res = consoleUi.tickTimer(1);
      if (before.insertedCart) {
        assert.equal(res.ok, true);
        assert.equal(consoleUi.getConsoleState().pc, before.pc);
        assert.equal(consoleUi.getConsoleState().cycles, before.cycles);
      }
    } else if (op === 7) {
      const res = consoleUi.resetSameRom();
      if (before.insertedCart) {
        assert.equal(res.ok, true);
        const after = consoleUi.getConsoleState();
        assert.equal(after.insertedCart.sha256, before.insertedCart.sha256);
        assert.equal(after.pc, 512);
        assert.equal(after.cycles, 0);
        assert.equal(after.paused, true);
      }
    } else {
      consoleUi.eject();
      const after = consoleUi.getConsoleState();
      assert.equal(after.insertedCart, null);
      assert.equal(after.running, false);
    }
    // Save store keys must always be strictly unique per (systemId, profileId, sha256).
    const keys = consoleUi.saveStore.keys();
    assert.equal(new Set(keys).size, keys.length);
  }
});

test("oracle (M3-B1 #31684): real Game.roc chip8-stdio binary smoke (skipped only if binary absent)", (t) => {
  if (!fs.existsSync(stdioBinary)) {
    t.skip("chip8-stdio not built locally");
    return;
  }
  const script = path.join(repoRoot, "pkgs/id/apps/chip8/scripts/smoke_chip8_roms.py");
  const proc = spawnSync("python3", [script, "--binary", stdioBinary, "--steps", "60"], {
    encoding: "utf8",
    timeout: 60000,
  });
  assert.equal(proc.status, 0, proc.stdout + proc.stderr);
  assert.match(proc.stdout, /SMOKE 76\/76 passed.*fixtures 3\/3 passed/);
});

test("oracle (M3-B1 fix-up): adapter restore pre-validates v_ver and cart_rom, syncs pinnedRom, clears on v1, and maps tickrate 0 to 10", () => {
  const spy = createLifecycleHostSpy();
  let restoreCalls = 0;
  const origRestore = spy.restore;
  spy.restore = (raw) => {
    restoreCalls += 1;
    return origRestore(raw);
  };
  const adapter = createChip8Adapter({ host: spy });

  // tickrate: 0 maps to default 10 (consistent with Game.roc).
  const loaded = adapter.load(romA, { cartId: cartA.cartridgeId, tickrate: 0 });
  assert.equal(loaded.ok, true);
  assert.equal(loaded.tickrate, 10);
  assert.equal(loaded.records.tickrate, 10);
  adapter.step(3);
  const validSnap = adapter.snapshot();
  assert.equal(validSnap.ok, true);

  // Unsupported v_ver rejected pre-call without touching host.
  const badVerEnv = createSaveEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: cartA.cartridgeId,
    sha256: cartA.sha256,
    stateVersion: 2,
    payload: { vmSnapshot: JSON.stringify({ v_ver: 99, cart_profile: "chip8" }) },
  });
  const callsBefore = restoreCalls;
  const badVerRes = adapter.restore(badVerEnv);
  assert.equal(badVerRes.ok, false);
  assert.equal(badVerRes.code, "unsupported_snapshot_version");
  assert.equal(restoreCalls, callsBefore);
  assert.equal(adapter.getDiagnostics().loaded, true);

  // Invalid cart_rom hex rejected pre-call without touching host.
  const badHexEnv = createSaveEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: cartA.cartridgeId,
    sha256: cartA.sha256,
    stateVersion: 2,
    payload: { vmSnapshot: JSON.stringify({ v_ver: 2, cart_profile: "chip8", cart_rom: "ZZZZ" }) },
  });
  const badHexRes = adapter.restore(badHexEnv);
  assert.equal(badHexRes.ok, false);
  assert.equal(badHexRes.code, "invalid_rom_hex");
  assert.equal(restoreCalls, callsBefore);

  // Odd-length cart_rom hex rejected pre-call.
  const oddHexEnv = createSaveEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: cartA.cartridgeId,
    sha256: cartA.sha256,
    stateVersion: 2,
    payload: { vmSnapshot: JSON.stringify({ v_ver: 2, cart_profile: "chip8", cart_rom: "600" }) },
  });
  assert.equal(adapter.restore(oddHexEnv).code, "invalid_rom_hex");

  // Oversized cart_rom hex rejected pre-call.
  const bigHexEnv = createSaveEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: cartA.cartridgeId,
    sha256: cartA.sha256,
    stateVersion: 2,
    payload: { vmSnapshot: JSON.stringify({ v_ver: 2, cart_profile: "chip8", cart_rom: "00".repeat(CHIP8_MAX_ROM_BYTES + 1) }) },
  });
  assert.equal(adapter.restore(bigHexEnv).code, "rom_too_large");
  assert.equal(restoreCalls, callsBefore);

  // Post-call refusal error does not overwrite adapter state.
  const refusingSpy = {
    ...spy,
    restore() {},
    records: () => JSON.stringify({
      halted: false,
      error: "invalid_snapshot",
      pc: 512,
      cycles: 0,
      has_cart: false,
      running: false,
    }),
  };
  const refAdapter = createChip8Adapter({ host: refusingSpy });
  const refRes = refAdapter.restore(validSnap.envelope);
  assert.equal(refRes.ok, false);
  assert.equal(refRes.code, "invalid_snapshot");
  assert.equal(refAdapter.getDiagnostics().loaded, false);
  assert.equal(refAdapter.getDiagnostics().guestHash, null);

  // Direct restore() on an empty adapter syncs pinnedRom so resetSameRom() works.
  const freshAdapter = createChip8Adapter({ host: createLifecycleHostSpy() });
  assert.equal(freshAdapter.getDiagnostics().loaded, false);
  const directRes = freshAdapter.restore(validSnap.envelope);
  assert.equal(directRes.ok, true);
  assert.equal(freshAdapter.getDiagnostics().loaded, true);
  assert.equal(freshAdapter.getDiagnostics().cycles, 3);
  const resetRes = freshAdapter.resetSameRom();
  assert.equal(resetRes.ok, true);
  assert.equal(resetRes.cartId, cartA.cartridgeId);
  assert.equal(freshAdapter.getDiagnostics().cycles, 0);

  // Restoring a v_ver: 1 snapshot (empty cart_rom) clears loaded/cartId/cartDigest/pinnedRom.
  const v1Env = createSaveEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: cartA.cartridgeId,
    sha256: cartA.sha256,
    stateVersion: 1,
    payload: {
      vmSnapshot: JSON.stringify({ v_ver: 1, pc: 512, cycles: 7, halted: false, error: "" }),
    },
  });
  const v1Res = freshAdapter.restore(v1Env);
  assert.equal(v1Res.ok, true);
  assert.equal(freshAdapter.getDiagnostics().loaded, false);
  assert.equal(freshAdapter.getDiagnostics().guestHash, null);
  assert.equal(freshAdapter.resetSameRom().code, "no_cartridge");
});

test("oracle (M3-B1 fix-up): switching carts or profiles pauses BEFORE checkpointing so re-insert starts paused", () => {
  const host = createLifecycleHostSpy();
  const consoleUi = createChip8Console({ manifest, host });

  // Play cart A (running=true), then switch to cart B -> A's saved envelope has running=false.
  assert.equal(consoleUi.playCartridge({ cartridgeId: cartA.cartridgeId, romBytes: romA }).ok, true);
  assert.equal(consoleUi.getConsoleState().running, true);
  consoleUi.step(2);
  assert.equal(consoleUi.insertCartridge({ cartridgeId: cartB.cartridgeId, romBytes: romB }).ok, true);
  const savedA = consoleUi.saveStore.get("chip8", "chip8", cartA.sha256);
  assert.equal(JSON.parse(savedA.payload.vmSnapshot).running, false);

  // Re-insert cart A via insertCartridge() -> must restore state AND stay paused until explicit resume/play.
  const reinsertA = consoleUi.insertCartridge({ cartridgeId: cartA.cartridgeId, romBytes: romA });
  assert.equal(reinsertA.ok, true);
  assert.equal(reinsertA.restored, true);
  assert.equal(consoleUi.getConsoleState().cycles, 2);
  assert.equal(consoleUi.getConsoleState().paused, true);
  assert.equal(consoleUi.getConsoleState().running, false);

  // Play A again, switch profile to superchip -> pause occurs before snapshot so saved running=false.
  assert.equal(consoleUi.resume().ok, true);
  assert.equal(consoleUi.getConsoleState().running, true);
  const profRes = consoleUi.selectProfile("superchip");
  assert.equal(profRes.ok, true);
  const savedAAfterProf = consoleUi.saveStore.get("chip8", "chip8", cartA.sha256);
  assert.equal(JSON.parse(savedAAfterProf.payload.vmSnapshot).running, false);
});

test("oracle (M3-B2 #31680): adapter supports superchip/xochip dynamic describe(), v_ver 3 round-trip, and cross-profile refusal", () => {
  // Base, SCHIP, and XO-CHIP all satisfy Contract #3 with accurate limits.
  for (const prof of ["chip8", "superchip", "xochip"]) {
    const a = createChip8Adapter({ host: createLifecycleHostSpy(), profileId: prof });
    const d = assertAdapterContract(a);
    assert.equal(d.profileId, prof);
    if (prof === "xochip") {
      assert.equal(d.limits.maxRomBytes, XOCHIP_MAX_ROM_BYTES);
      assert.equal(d.limits.maxMemoryBytes, XOCHIP_MEM_BYTES);
      assert.equal(d.limits.planes, 2);
      assert.equal(d.limits.audioPatternBytes, 16);
    } else {
      assert.equal(d.limits.maxRomBytes, CHIP8_MAX_ROM_BYTES);
      assert.equal(d.limits.planes, 1);
    }
  }

  // XO-CHIP ROM >3584B (4000B) loads cleanly, snapshots as v_ver 3, and round-trips.
  const xoRom = new Uint8Array(4000);
  xoRom[0] = 0x00;
  xoRom[1] = 0xff;
  const xoAdapter = createChip8Adapter({ host: createLifecycleHostSpy(), profileId: "xochip" });
  const xoLoaded = xoAdapter.load(xoRom, { cartId: "xochip/big", profileId: "xochip" });
  assert.equal(xoLoaded.ok, true);
  assert.equal(xoAdapter.getDiagnostics().memBytes, XOCHIP_MEM_BYTES);
  xoAdapter.step(4);
  const xoSnap = xoAdapter.snapshot();
  assert.equal(xoSnap.ok, true);
  assert.equal(xoSnap.envelope.stateVersion, 3);
  assert.equal(xoSnap.envelope.profileId, "xochip");

  // Cross-profile restore into a locked or loaded base/schip adapter refuses with profile_mismatch.
  const lockedSchip = createChip8Adapter({ host: createLifecycleHostSpy(), profileId: "superchip" });
  assert.equal(lockedSchip.restore(xoSnap.envelope).code, "profile_mismatch");

  const loadedBase = createChip8Adapter({ host: createLifecycleHostSpy() });
  assert.equal(loadedBase.load(romA, { cartId: cartA.cartridgeId }).ok, true);
  loadedBase.step(2);
  assert.equal(loadedBase.restore(xoSnap.envelope).code, "profile_mismatch");
  assert.equal(loadedBase.getDiagnostics().cycles, 2);

  // Restoring into an empty matching xochip adapter succeeds cleanly.
  const freshXo = createChip8Adapter({ host: createLifecycleHostSpy(), profileId: "xochip" });
  assert.equal(freshXo.restore(xoSnap.envelope).ok, true);
  assert.equal(freshXo.getDiagnostics().cycles, 4);
  assert.equal(freshXo.resetSameRom().ok, true);
  assert.equal(freshXo.getDiagnostics().cycles, 0);
});

test("oracle (M3-B2 fix-up): multi-profile catalog, constructor fail-closed, descriptor parity, load check, superchip v3 round-trip, and v3 tamper rejection", () => {
  // Static descriptor matches buildChip8Descriptor('chip8') limits.
  assert.equal(CHIP8_SYSTEM_DESCRIPTOR.limits.planes, 1);
  assert.equal(CHIP8_SYSTEM_DESCRIPTOR.limits.audioPatternBytes, 0);

  // Constructor fails closed on unknown profileId (no silent fallback to chip8).
  assert.throws(
    () => createChip8Adapter({ host: createLifecycleHostSpy(), profileId: "chip16" }),
    RangeError,
  );
  assert.throws(
    () => createChip8Adapter({ host: createLifecycleHostSpy(), profileId: "" }),
    RangeError,
  );

  // Multi-profile catalog accepts chip8, superchip, and 4000B xochip entries.
  const schipRom = new Uint8Array([0x00, 0xff, 0x00, 0xfd]);
  const xoRom = new Uint8Array(4000);
  xoRom[0] = 0x00;
  xoRom[1] = 0xff;
  const makeEntry = (slug, profileId, bytes) => {
    const digest = sha256Hex(bytes);
    return {
      ...cartA,
      cartridgeId: `chip8/${slug}`,
      profileId,
      boardId: `system:${profileId}:cart:${slug}`,
      title: slug,
      sha256: digest,
      sizeBytes: bytes.byteLength,
      deepLink: `/try/system/chip8/cart/${slug}/?sha256=${digest.slice(0, 12)}`,
    };
  };
  const schipEntry = makeEntry("schip-test", "superchip", schipRom);
  const xoEntry = makeEntry("xo-big-test", "xochip", xoRom);
  const mixedCatalog = createChip8Catalog([cartA, schipEntry, xoEntry]);
  assert.equal(mixedCatalog.list().length, 3);
  assert.equal(mixedCatalog.get(schipEntry.cartridgeId).profileId, "superchip");
  assert.equal(mixedCatalog.get(xoEntry.cartridgeId).sizeBytes, 4000);

  // Unknown profileId fails closed.
  assert.throws(
    () => createChip8Catalog([{ ...schipEntry, cartridgeId: "chip8/bad-prof", profileId: "chip16" }]),
    /unsupported CHIP-8 profileId/i,
  );

  // insertCartridge refuses superchip while chip8 profile is active.
  const consoleUi = createChip8Console({
    manifest: [cartA, schipEntry, xoEntry],
    host: createLifecycleHostSpy(),
  });
  assert.equal(
    consoleUi.insertCartridge({ cartridgeId: schipEntry.cartridgeId, romBytes: schipRom }).code,
    "profile_mismatch",
  );
  assert.equal(consoleUi.selectProfile("superchip").ok, true);
  assert.equal(
    consoleUi.insertCartridge({ cartridgeId: schipEntry.cartridgeId, romBytes: schipRom }).ok,
    true,
  );

  // load() fails closed if host silently drops LoadHex.
  const droppingHost = {
    ...createLifecycleHostSpy(),
    dispatch() {},
    records: () => JSON.stringify({ has_cart: false, cart_id: "", cart_profile: "chip8", error: null }),
  };
  const droppingAdapter = createChip8Adapter({ host: droppingHost });
  assert.equal(droppingAdapter.load(romA, { cartId: cartA.cartridgeId }).code, "load_failed");
  assert.equal(droppingAdapter.getDiagnostics().loaded, false);

  // superchip v_ver 3 snapshot round-trip.
  const scSpy = createLifecycleHostSpy();
  const scAdapter = createChip8Adapter({ host: scSpy, profileId: "superchip" });
  assert.equal(scAdapter.load(schipRom, { cartId: schipEntry.cartridgeId, profileId: "superchip" }).ok, true);
  scAdapter.step(2);
  const scSnap = scAdapter.snapshot();
  assert.equal(scSnap.ok, true);
  assert.equal(scSnap.envelope.stateVersion, 3);
  assert.equal(scSnap.envelope.profileId, "superchip");
  const scFresh = createChip8Adapter({ host: createLifecycleHostSpy(), profileId: "superchip" });
  assert.equal(scFresh.restore(scSnap.envelope).ok, true);
  assert.equal(scFresh.getDiagnostics().cycles, 2);

  // Tampered v_ver 3 fields are rejected pre-call with invalid_snapshot without touching host.
  let restoreCalls = 0;
  const xoSpy = createLifecycleHostSpy();
  const origXoRestore = xoSpy.restore;
  xoSpy.restore = (raw) => {
    restoreCalls += 1;
    return origXoRestore(raw);
  };
  const xoAdapter = createChip8Adapter({ host: xoSpy, profileId: "xochip" });
  assert.equal(xoAdapter.load(xoRom, { cartId: xoEntry.cartridgeId, profileId: "xochip" }).ok, true);
  xoAdapter.step(3);
  const baseXoDoc = {
    v_ver: 3,
    cart_profile: "xochip",
    cart_id: xoEntry.cartridgeId,
    cart_digest: xoEntry.sha256,
    cart_rom: "00FF",
    hires: false,
    planes: 1,
    pitch: 64,
    fb2: "00".repeat(256),
    rpl: "00".repeat(16),
    audio_pattern: "00".repeat(16),
  };
  const tamperedCases = [
    { fb2: "ZZZZ".padEnd(512, "0") },
    { fb2: "00".repeat(1024) }, // lores expects 256B
    { hires: true, fb2: "00".repeat(256) }, // hires expects 1024B
    { audio_pattern: "00".repeat(8) },
    { audio_pattern: "GG".repeat(16) },
    { planes: 4 },
    { planes: -1 },
    { planes: 1.5 },
    { rpl: "00" },
    { rpl: "ZZ".repeat(16) },
    { hires: "true" },
    { pitch: 256 },
    { pitch: -1 },
  ];
  for (const patch of tamperedCases) {
    const env = createSaveEnvelope({
      systemId: "chip8",
      profileId: "xochip",
      cartId: xoEntry.cartridgeId,
      sha256: xoEntry.sha256,
      stateVersion: 3,
      payload: { vmSnapshot: JSON.stringify({ ...baseXoDoc, ...patch }) },
    });
    const res = xoAdapter.restore(env);
    assert.equal(res.ok, false, JSON.stringify(patch));
    assert.equal(res.code, "invalid_snapshot", JSON.stringify(patch));
  }
  assert.equal(restoreCalls, 0);
  assert.equal(xoAdapter.getDiagnostics().cycles, 3);
});

test("oracle (M3-B2 fix-up): live chip8-stdio handles 65024B XO-CHIP, rejects 65025B, round-trips 16KB & mem[0xFFFF], bounds F000 PC, and rejects tampered v3 restore", (t) => {
  if (!fs.existsSync(stdioBinary)) {
    t.skip("chip8-stdio not built locally");
    return;
  }
  const runStdio = (lines) => {
    const proc = spawnSync(stdioBinary, [], {
      input: lines.join("\n") + "\nquit\n",
      encoding: "utf8",
      timeout: 30000,
      maxBuffer: 8 * 1024 * 1024,
    });
    assert.equal(proc.status, 0, proc.stderr);
    return proc.stdout.trim().split("\n");
  };

  // 1. 65,024 B valid XO-CHIP accepted; 65,025 B refused with rom_too_large.
  const ok65024 = "00".repeat(65024);
  const bad65025 = "00".repeat(65025);
  const outSize = runStdio([
    JSON.stringify({ kind: "LoadHex", hex: ok65024, id: "xo/max", profile: "xochip" }),
    "records",
    JSON.stringify({ kind: "LoadHex", hex: bad65025, id: "xo/over", profile: "xochip" }),
    "records",
  ]);
  const maxLoadLine = outSize.find((l) => l.startsWith("OK "));
  assert.match(maxLoadLine, /error=none/);
  const recLines = outSize.filter((l) => l.startsWith("{"));
  const maxRec = JSON.parse(recLines[0]);
  assert.equal(maxRec.mem_size, 65536);
  assert.equal(maxRec.max_rom_bytes, 65024);
  assert.equal(maxRec.has_cart, true);
  assert.equal(JSON.parse(recLines[1]).error, "rom_too_large");

  // 2. 16,000 B XO-CHIP ROM snapshot -> Eject -> restore succeeds cleanly.
  const rom16k = "00".repeat(16000);
  const out16kSnap = runStdio([
    JSON.stringify({ kind: "LoadHex", hex: rom16k, id: "xo/16k", profile: "xochip" }),
    "snapshot",
  ]);
  const snap16k = out16kSnap.find((l) => l.startsWith("{"));
  assert.ok(snap16k && snap16k.includes('"v_ver":3'));
  const out16kRestore = runStdio([
    JSON.stringify({ kind: "Eject" }),
    `restore ${snap16k}`,
    "records",
  ]);
  assert.match(out16kRestore.find((l) => l.startsWith("OK pc=")), /error=none/);
  const restored16kRec = JSON.parse(out16kRestore.find((l) => l.startsWith("{")));
  assert.equal(restored16kRec.cart_id, "xo/16k");
  assert.equal(restored16kRec.mem_size, 65536);

  // 3. mem[0xFFFF] write (F000FFFF60AA5002) snapshot -> Eject -> restore succeeds cleanly.
  const outFfff = runStdio([
    JSON.stringify({ kind: "LoadHex", hex: "F000FFFF60AA5002", id: "xo/ffff", profile: "xochip" }),
    JSON.stringify({ kind: "Step", count: 3 }),
    "snapshot",
  ]);
  const snapFfff = outFfff.find((l) => l.startsWith("{"));
  assert.ok(snapFfff);
  const snapFfffDoc = JSON.parse(snapFfff);
  assert.equal(snapFfffDoc.mem.slice(0xffff * 2, 0xffff * 2 + 2).toUpperCase(), "AA");
  const outFfffRestore = runStdio([
    JSON.stringify({ kind: "Eject" }),
    `restore ${snapFfff}`,
    "records",
  ]);
  assert.match(outFfffRestore.find((l) => l.startsWith("OK pc=")), /error=none/);
  assert.equal(JSON.parse(outFfffRestore.find((l) => l.startsWith("{"))).cart_id, "xo/ffff");

  // 4. F000 at pc = 65532, 65533, 65534 halts cleanly with pc_out_of_bounds (no crash).
  for (const [pc, steps] of [[65532, 2], [65533, 1], [65534, 1]]) {
    const mem = new Uint8Array(65536);
    mem[pc] = 0xf0;
    mem[pc + 1] = 0x00;
    const memHex = Array.from(mem, (b) => b.toString(16).padStart(2, "0")).join("").toUpperCase();
    const boundarySnap = JSON.stringify({
      ...snapFfffDoc,
      mem: memHex,
      pc,
      cycles: 0,
      halted: false,
      running: false,
      error: "",
    });
    const out = runStdio([
      `restore ${boundarySnap}`,
      JSON.stringify({ kind: "Step", count: steps }),
      "records",
    ]);
    const rec = JSON.parse(out.find((l) => l.startsWith("{")));
    assert.equal(rec.halted, true, `pc=${pc}`);
    assert.equal(rec.error, "pc_out_of_bounds", `pc=${pc}`);
  }

  // 5. Tampered v_ver 3 restore returns ERR invalid_snapshot non-destructively.
  const tamperedSnap = JSON.stringify({ ...snapFfffDoc, planes: 9 });
  const outTampered = runStdio([
    JSON.stringify({ kind: "LoadHex", hex: "6042", id: "xo/keep", profile: "xochip" }),
    `restore ${tamperedSnap}`,
    "records",
  ]);
  assert.ok(outTampered.includes("ERR invalid_snapshot"));
  assert.equal(JSON.parse(outTampered.find((l) => l.startsWith("{"))).cart_id, "xo/keep");
});

// ---------------- Round 3 M3: Clean-Room Zig -> wasm32-freestanding Core Tests ----------------

const chip8FixturesDir = path.join(repoRoot, "pkgs/id-explorer/platforms/fixtures/chip8");
const chip8CoreWasmPath = path.join(chip8FixturesDir, "core/chip8_core.wasm");
const chip8CoreWasm = new Uint8Array(fs.readFileSync(chip8CoreWasmPath));
const beaconCh8 = new Uint8Array(fs.readFileSync(path.join(chip8FixturesDir, "beacon.ch8")));
const beaconSchip = new Uint8Array(fs.readFileSync(path.join(chip8FixturesDir, "beacon-schip.sc8")));
const beaconXochip = new Uint8Array(fs.readFileSync(path.join(chip8FixturesDir, "beacon-xochip.xo8")));
const baseSmokeCh8 = new Uint8Array(fs.readFileSync(path.join(chip8FixturesDir, "base_smoke.ch8")));
const schipSmokeCh8 = new Uint8Array(fs.readFileSync(path.join(chip8FixturesDir, "schip_hires_smoke.ch8")));
const xochipSmokeCh8 = new Uint8Array(fs.readFileSync(path.join(chip8FixturesDir, "xochip_dualplane_smoke.ch8")));
const badImportWasm = new Uint8Array(fs.readFileSync(path.join(chip8FixturesDir, "bad-import.wasm")));
const oversizedMemWasm = new Uint8Array(fs.readFileSync(path.join(chip8FixturesDir, "oversized-mem.wasm")));
const startSectionWasm = new Uint8Array(fs.readFileSync(path.join(chip8FixturesDir, "start-section.wasm")));

test("oracle (M3 WASM ABI): chip8_core.wasm has zero imports, plaza_abi_version() === 1, and adapters/chip8.mjs has zero ambient node:fs imports", () => {
  const valid = validateChip8CoreWasm(chip8CoreWasm, {
    maxMemoryBytes: CHIP8_CORE_MAX_MEMORY_BYTES,
  });
  assert.equal(valid.ok, true);
  assert.ok(valid.declaredMemoryBytes <= CHIP8_CORE_MAX_MEMORY_BYTES);

  const mod = new WebAssembly.Module(chip8CoreWasm);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  const adapterSrc = fs.readFileSync(
    path.join(repoRoot, "pkgs/id-explorer/platforms/adapters/chip8.mjs"),
    "utf8",
  );
  assert.equal(/\bnode:fs\b|\bnode:child_process\b|\brequire\s*\(/.test(adapterSrc), false);
});

test("oracle (M3 WASM ABI): negative WASM fixtures (bad-import, oversized-mem, start-section) are rejected pre-compile", () => {
  const badImp = validateChip8CoreWasm(badImportWasm);
  assert.equal(badImp.ok, false);
  assert.equal(badImp.code, "imports_forbidden");

  const overMem = validateChip8CoreWasm(oversizedMemWasm);
  assert.equal(overMem.ok, false);
  assert.equal(overMem.code, "memory_too_large");

  const startSec = validateChip8CoreWasm(startSectionWasm);
  assert.equal(startSec.ok, false);
  assert.equal(startSec.code, "start_section_forbidden");

  // Constructor refuses invalid coreWasmBytes fail-closed.
  assert.throws(() => createChip8Adapter({ coreWasmBytes: badImportWasm }), /imports_forbidden/);
  assert.throws(() => createChip8Adapter({ coreWasmBytes: oversizedMemWasm }), /memory_too_large/);
  assert.throws(() => createChip8Adapter({ coreWasmBytes: startSectionWasm }), /start_section_forbidden/);

  // Lazy load() also refuses invalid coreWasmBytes cleanly without throwing.
  const lazy = createChip8Adapter();
  const lazyBad = lazy.load(beaconCh8, { coreWasmBytes: badImportWasm });
  assert.equal(lazyBad.ok, false);
  assert.equal(lazyBad.code, "imports_forbidden");
});

test("oracle (M3 WASM ABI): all 3 profiles satisfy Contract #3 + #4 on chip8_core.wasm with browser-wasm-sync executionTier", () => {
  const cases = [
    { profileId: "chip8", rom: beaconCh8, expectedW: 64, expectedH: 32, expectedMem: 4096 },
    { profileId: "superchip", rom: beaconSchip, expectedW: 128, expectedH: 64, expectedMem: 4096 },
    { profileId: "xochip", rom: beaconXochip, expectedW: 128, expectedH: 64, expectedMem: 65536 },
  ];

  for (const tc of cases) {
    const adapter = createAdapter({ profileId: tc.profileId, coreWasmBytes: chip8CoreWasm });
    const desc = assertAdapterContract(adapter);
    assert.equal(desc.profileId, tc.profileId);
    assert.equal(adapter.getDiagnostics().executionTier, "browser-wasm-sync");

    const loadRes = adapter.load(tc.rom, { cartId: `${tc.profileId}/beacon`, profileId: tc.profileId });
    assert.equal(loadRes.ok, true, tc.profileId);
    assert.equal(adapter.resume().ok, true);
    for (let f = 0; f < 5; f += 1) {
      const rf = adapter.runFrame();
      assert.equal(rf.ok, true);
      assert.equal(rf.skipped, false);
    }

    const frame = adapter.getFrame();
    assert.equal(frame.format, "rgba8888");
    assert.equal(frame.width, tc.expectedW, tc.profileId);
    assert.equal(frame.height, tc.expectedH, tc.profileId);
    assert.equal(frame.rgba.byteLength, tc.expectedW * tc.expectedH * 4);

    // Contract #4: getDebugState, readMemory, getVramSnapshot
    const dbg = adapter.getDebugState();
    assert.equal(dbg.memorySize, tc.expectedMem, tc.profileId);
    assert.equal(dbg.vramSize, tc.expectedW * tc.expectedH);
    assert.equal(dbg.flags.profile, tc.profileId);
    assert.ok(dbg.cycleCount > 0);
    assert.equal(dbg.regions.length, 2);
    assert.equal(dbg.regions[0].name, "font");
    assert.equal(dbg.regions[1].name, "program_ram");

    // Verify font at 0x050 and ROM bytes at 0x200 via readMemory
    const font0 = adapter.readMemory(0x050, 5);
    assert.deepEqual(Array.from(font0), [0xf0, 0x90, 0x90, 0x90, 0xf0]);
    const romHead = adapter.readMemory(0x200, 4);
    assert.deepEqual(Array.from(romHead), Array.from(tc.rom.subarray(0, 4)));

    const vram = adapter.getVramSnapshot();
    assert.equal(vram.width, tc.expectedW);
    assert.equal(vram.height, tc.expectedH);
    assert.equal(vram.pixels.byteLength, tc.expectedW * tc.expectedH);
    assert.ok(vram.pixels.some((p) => p > 0), `${tc.profileId} should have lit pixels`);
  }
});

test("oracle (M3 WASM ABI): CHIP-8 beacon.ch8 deterministic execution, input response, timer independence, and resetSameRom", () => {
  const runTwice = () => {
    const a = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: "chip8" });
    assert.equal(a.load(beaconCh8, { cartId: "chip8/beacon", tickrate: 12 }).ok, true);
    assert.equal(a.resume().ok, true);
    for (let i = 0; i < 4; i += 1) a.runFrame();
    return {
      rgbaHash: sha256Hex(a.getFrame().rgba),
      dbg: a.getDebugState(),
    };
  };
  const r1 = runTwice();
  const r2 = runTwice();
  assert.equal(r1.rgbaHash, r2.rgbaHash);
  assert.deepEqual(r1.dbg, r2.dbg);

  // Live input response & timer independence
  const a = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: "chip8" });
  assert.equal(a.load(beaconCh8, { cartId: "chip8/beacon", tickrate: 10 }).ok, true);

  // Step 10 instructions (past DT=20, ST=10, DRW) without decrementing timers
  a.step(10);
  const afterSetup = a.getDebugState();
  assert.equal(afterSetup.registers.DT, 20);
  assert.equal(afterSetup.registers.ST, 10);
  assert.equal(afterSetup.registers.V5, 0);

  // tickTimer decrements DT/ST without advancing PC/cycles
  const pcBeforeTick = afterSetup.pc;
  const cycBeforeTick = afterSetup.cycleCount;
  a.tickTimer(5);
  const afterTick = a.getDebugState();
  assert.equal(afterTick.registers.DT, 15);
  assert.equal(afterTick.registers.ST, 5);
  assert.equal(afterTick.pc, pcBeforeTick);
  assert.equal(afterTick.cycleCount, cycBeforeTick);

  // Pressing key 5 triggers on_key subroutine, incrementing V5 and redrawing sprite
  const frameBeforeKey = sha256Hex(a.getFrame().rgba);
  assert.equal(a.keyDown(5).ok, true);
  assert.equal(a.resume().ok, true);
  a.runFrame();
  a.runFrame();
  const afterKey = a.getDebugState();
  assert.ok(afterKey.registers.V5 >= 1, "key 5 press should increment V5");
  assert.notEqual(sha256Hex(a.getFrame().rgba), frameBeforeKey);
  assert.equal(a.keyUp(5).ok, true);

  // resetSameRom restores PC=0x200, cycles=0, paused=true
  const reset = a.resetSameRom();
  assert.equal(reset.ok, true);
  assert.equal(a.getDiagnostics().pc, 0x200);
  assert.equal(a.getDiagnostics().cycles, 0);
  assert.equal(a.getDiagnostics().paused, true);
});

test("oracle (M3 WASM ABI): XO-CHIP dual-plane 4-color palette, F000 NNNN 4-byte skip, 5XY2/5XY3, F002 audio, FX3A pitch", () => {
  const a = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: "xochip" });
  assert.equal(a.load(beaconXochip, { cartId: "xochip/beacon", profileId: "xochip", tickrate: 40 }).ok, true);
  assert.equal(a.resume().ok, true);
  a.runFrame();
  a.runFrame();

  const dbg = a.getDebugState();
  // F000 DEAD was skipped by 3000 -> V6 = 0xAA, V7 = 0x80 (and round-tripped via 5XY2/5XY3!)
  assert.equal(dbg.registers.V6, 0xaa);
  assert.equal(dbg.registers.V7, 0x80);
  assert.equal(dbg.registers.pitch, 128);
  assert.equal(dbg.registers.planes, 3);
  assert.equal(dbg.flags.hires, true);

  const rec = a.getRecords();
  assert.equal(rec.audio_pattern, "AA55AA55F00FF00FCC33CC33FF00FF00");

  // All 4 color indices (0=bg, 1=plane1 green, 2=plane2 yellow, 3=both white) must be present
  const vram = a.getVramSnapshot();
  const seenColors = new Set(vram.pixels);
  assert.equal(seenColors.has(0), true);
  assert.equal(seenColors.has(1), true);
  assert.equal(seenColors.has(2), true);
  assert.equal(seenColors.has(3), true);

  // Verify exact RGBA palette mapping from system.mjs:847-868
  const frame = a.getFrame();
  const checkPixelColor = (x, y, expectedRgba) => {
    const off = (y * frame.width + x) * 4;
    assert.deepEqual(
      Array.from(frame.rgba.subarray(off, off + 4)),
      expectedRgba,
      `pixel (${x},${y})`,
    );
  };
  checkPixelColor(0, 0, [11, 17, 24, 255]); // 0: bg
  checkPixelColor(8, 8, [0, 255, 136, 255]); // 1: plane 1 only
  checkPixelColor(16, 8, [255, 226, 56, 255]); // 2: plane 2 only
  checkPixelColor(12, 8, [248, 250, 252, 255]); // 3: both planes overlap
});

test("oracle (M3 WASM ABI): profile quirks (8XY6, BNNN, FX55, 00FD exit) match Game.roc exactly", () => {
  // 8XY6 shift quirk: V0=0x04, V1=0x0A, 8016 -> chip8/schip: V0=0x02 (Vx>>1); xochip: V0=0x05 (Vy>>1)
  const shiftRom = new Uint8Array([0x60, 0x04, 0x61, 0x0a, 0x80, 0x16]);
  for (const [prof, expectedV0] of [["chip8", 0x02], ["superchip", 0x02], ["xochip", 0x05]]) {
    const a = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: prof });
    assert.equal(a.load(shiftRom, { profileId: prof }).ok, true);
    a.step(3);
    assert.equal(a.getDebugState().registers.V0, expectedV0, `8XY6 quirk for ${prof}`);
  }

  // BNNN quirk: V0=0x04, V2=0x08, B200 -> chip8/xochip: PC=0x204; superchip: PC=0x208
  const bnnnRom = new Uint8Array([0x60, 0x04, 0x62, 0x08, 0xb2, 0x00]);
  for (const [prof, expectedPc] of [["chip8", 0x204], ["superchip", 0x208], ["xochip", 0x204]]) {
    const a = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: prof });
    assert.equal(a.load(bnnnRom, { profileId: prof }).ok, true);
    a.step(3);
    assert.equal(a.getDebugState().pc, expectedPc, `BNNN quirk for ${prof}`);
  }

  // FX55 I-increment quirk: A300 60AA F055 -> chip8/schip: I=0x300; xochip: I=0x301
  const fx55Rom = new Uint8Array([0xa3, 0x00, 0x60, 0xaa, 0xf0, 0x55]);
  for (const [prof, expectedI] of [["chip8", 0x300], ["superchip", 0x300], ["xochip", 0x301]]) {
    const a = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: prof });
    assert.equal(a.load(fx55Rom, { profileId: prof }).ok, true);
    a.step(3);
    assert.equal(a.getDebugState().registers.I, expectedI, `FX55 quirk for ${prof}`);
  }

  // 00FD exit halts cleanly on superchip with error 'exit'
  const exitRom = new Uint8Array([0x00, 0xfd]);
  const sc = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: "superchip" });
  assert.equal(sc.load(exitRom, { profileId: "superchip" }).ok, true);
  sc.step(1);
  assert.equal(sc.getDiagnostics().halted, true);
  assert.equal(sc.getDiagnostics().lastErrorCode, "exit");
});

test("oracle (M3 WASM ABI): binary save-state round-trip, atomic corrupt rollback, and cross-profile refusal", () => {
  const a = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: "xochip" });
  assert.equal(a.load(beaconXochip, { cartId: "xochip/beacon", profileId: "xochip", tickrate: 30 }).ok, true);
  assert.equal(a.resume().ok, true);
  a.runFrame();
  a.runFrame();
  const snapRes = a.snapshot();
  assert.equal(snapRes.ok, true);
  assert.equal(snapRes.envelope.stateVersion, 3);
  assert.equal(typeof snapRes.envelope.payload.stateBase64, "string");
  assert.match(snapRes.envelope.payload.stateSha256, /^[0-9a-f]{64}$/);
  const savedDbg = a.getDebugState();
  const savedFrameHash = sha256Hex(a.getFrame().rgba);

  // Advance further, then restore back to exact saved state
  a.runFrame();
  a.runFrame();
  assert.ok(a.getDebugState().cycleCount > savedDbg.cycleCount);
  const restoreRes = a.restore(snapRes.envelope);
  assert.equal(restoreRes.ok, true);
  assert.deepEqual(a.getDebugState(), savedDbg);
  assert.equal(sha256Hex(a.getFrame().rgba), savedFrameHash);

  // Corrupt stateSha256 is refused non-destructively
  const badDigestEnv = {
    ...snapRes.envelope,
    payload: {
      ...snapRes.envelope.payload,
      stateSha256: "0".repeat(64),
    },
  };
  const badDigestRes = a.restore(badDigestEnv);
  assert.equal(badDigestRes.ok, false);
  assert.equal(badDigestRes.code, "state_digest_mismatch");
  assert.deepEqual(a.getDebugState(), savedDbg);

  // Corrupt binary magic (with matching SHA-256) triggers WASM core refusal + atomic rollback
  const rawState = Buffer.from(snapRes.envelope.payload.stateBase64, "base64");
  rawState[0] = 0x58; // 'X' instead of 'C'
  const badMagicB64 = rawState.toString("base64");
  const badMagicEnv = createSaveEnvelope({
    systemId: "chip8",
    profileId: "xochip",
    cartId: "xochip/beacon",
    sha256: sha256Hex(beaconXochip),
    stateVersion: 3,
    payload: {
      stateBase64: badMagicB64,
      stateSha256: sha256Hex(new Uint8Array(rawState)),
      paused: false,
      tickrate: 30,
      profileId: "xochip",
    },
  });
  const badMagicRes = a.restore(badMagicEnv);
  assert.equal(badMagicRes.ok, false);
  assert.equal(badMagicRes.code, "invalid_state");
  assert.deepEqual(a.getDebugState(), savedDbg);

  // Cross-profile restore into a locked superchip adapter refuses with profile_mismatch
  const scAdapter = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: "superchip" });
  assert.equal(scAdapter.restore(snapRes.envelope).code, "profile_mismatch");

  // Restore into a fresh empty xochip adapter succeeds and supports resetSameRom
  const fresh = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: "xochip" });
  assert.equal(fresh.restore(snapRes.envelope).ok, true);
  assert.deepEqual(fresh.getDebugState(), savedDbg);
  assert.equal(fresh.resetSameRom().ok, true);
  assert.equal(fresh.getDiagnostics().cycles, 0);
});

test("oracle (M3 WASM ABI): existing smoke fixtures & CC0-1.0 archive ROMs run cleanly on chip8_core.wasm", () => {
  const smokes = [
    { profileId: "chip8", rom: baseSmokeCh8 },
    { profileId: "superchip", rom: schipSmokeCh8 },
    { profileId: "xochip", rom: xochipSmokeCh8 },
  ];
  for (const s of smokes) {
    const a = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: s.profileId });
    assert.equal(a.load(s.rom, { profileId: s.profileId }).ok, true);
    assert.equal(a.resume().ok, true);
    for (let f = 0; f < 5; f += 1) a.runFrame();
    assert.ok(a.getDiagnostics().cycles > 0);
  }

  // Run sample CC0-1.0 archive ROMs across all 3 profiles
  const sampleProfiles = ["chip8", "superchip", "xochip"];
  for (const prof of sampleProfiles) {
    const entry = manifest.cartridges.find((c) => c.profileId === prof);
    assert.ok(entry, `manifest should include ${prof} ROM`);
    const bytes = readRom(entry);
    const a = createChip8Adapter({ coreWasmBytes: chip8CoreWasm, profileId: prof });
    assert.equal(a.load(bytes, { cartId: entry.cartridgeId, profileId: prof }).ok, true);
    assert.equal(a.resume().ok, true);
    for (let f = 0; f < 10; f += 1) a.runFrame();
    assert.equal(a.getDiagnostics().halted, false, `${entry.cartridgeId} should not halt unexpectedly`);
    assert.ok(a.getDiagnostics().cycles > 0);
  }
});


