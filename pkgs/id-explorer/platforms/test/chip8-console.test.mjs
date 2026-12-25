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
  CHIP8_MAX_ROM_BYTES,
  CHIP8_SYSTEM_DESCRIPTOR,
  XOCHIP_MAX_ROM_BYTES,
  XOCHIP_MEM_BYTES,
  createChip8Adapter,
} from "../adapters/chip8.mjs";
import {
  CHIP8_PROFILES,
  buildChip8DeepLink,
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

test("oracle (M3-B1 #31684): catalog loads all 40 CC0-1.0 base ROMs matching real SHA-256 and byte sizes", () => {
  const consoleUi = createChip8Console({ manifest, host: createLifecycleHostSpy() });
  const list = consoleUi.catalog.list();
  assert.equal(list.length, 40);
  for (const entry of list) {
    assert.equal(entry.systemId, "chip8");
    assert.equal(entry.profileId, "chip8");
    assert.equal(entry.spdx, "CC0-1.0");
    const bytes = readRom(entry);
    assert.equal(bytes.byteLength, entry.sizeBytes, entry.cartridgeId);
    assert.equal(sha256Hex(bytes), entry.sha256, entry.cartridgeId);
  }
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
  assert.match(proc.stdout, /SMOKE 40\/40 passed.*fixtures 3\/3 passed/);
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

