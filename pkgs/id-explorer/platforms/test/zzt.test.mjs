import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createZztAdapter,
  parseZztWorld,
  validateZztCoreWasm,
  ZZT_WIDTH,
  ZZT_HEIGHT,
  ZZT_SCREEN_COLS,
  ZZT_SCREEN_ROWS,
  ZZT_MAX_ROM_BYTES,
  ZZT_CORE_MAX_MEMORY_BYTES,
  ZZT_SYSTEM_DESCRIPTOR,
} from "../adapters/zzt.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const adapterPath = path.resolve(here, "../adapters/zzt.mjs");
const fixturesDir = path.resolve(here, "../fixtures/zzt");
const readFx = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));

const coreWasmBytes = readFx("core/zzt_core.wasm");
const badImportWasm = readFx("bad-import.wasm");
const oversizedMemWasm = readFx("oversized-mem.wasm");
const startSectionWasm = readFx("start-section.wasm");

const beaconHall = readFx("beacon_hall.zzt");
const badMagic = readFx("bad-magic.zzt");
const rleBomb = readFx("rle-bomb.zzt");
const badStatCount = readFx("bad-stat-count.zzt");
const oopLoop = readFx("oop-loop.zzt");
const truncated = readFx("truncated.zzt");
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

const makeAdapter = () => createZztAdapter({ coreWasmBytes });

test("ZZT core WASM binary passes import-free ABI v1 checks and rejects negative WASM fixtures (oracle: Plaza ABI v1)", () => {
  const valid = validateZztCoreWasm(coreWasmBytes);
  assert.equal(valid.ok, true);
  assert.equal(valid.declaredPages * 65536 <= ZZT_CORE_MAX_MEMORY_BYTES, true);

  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);
  assert.ok(inst.exports.memory instanceof WebAssembly.Memory);
  assert.equal(inst.exports.memory.buffer.byteLength <= ZZT_CORE_MAX_MEMORY_BYTES, true);

  // Negative WASM fixtures must be rejected by both validator and adapter.
  assert.equal(validateZztCoreWasm(badImportWasm).code, "imports_forbidden");
  assert.equal(validateZztCoreWasm(oversizedMemWasm).code, "memory_too_large");
  assert.equal(validateZztCoreWasm(startSectionWasm).code, "start_section_forbidden");

  assert.throws(() => createZztAdapter({ coreWasmBytes: badImportWasm }), /import/i);
  assert.throws(() => createZztAdapter({ coreWasmBytes: oversizedMemWasm }), /memory|pages/i);
  assert.throws(() => createZztAdapter({ coreWasmBytes: startSectionWasm }), /start/i);
  assert.throws(() => createZztAdapter({ bogusOption: true }), /Unknown createZztAdapter option/);

  // Fail closed when coreWasmBytes is omitted.
  const noCore = createZztAdapter();
  const res = noCore.load(beaconHall);
  assert.equal(res.ok, false);
  assert.equal(res.code, "missing_core_wasm");
});

test("ZZT adapter satisfies Contract #3 with browser-wasm-sync executionTier and honest turn stepMode (oracle: adapter-contract.mjs)", () => {
  const adapter = makeAdapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "zzt");
  assert.equal(desc.profileId, "zzt-classic-v1");
  assert.equal(desc.runtimeId, "zzt-oop-cleanroom");
  assert.equal(desc.capabilities.stepMode, "turn");
  assert.equal(desc.capabilities.display, "tile-text");
  assert.equal(desc.cabinetRoute, "/try/system/zzt/");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assert.equal(diag.instructionStep, false);
  assert.equal(Object.isFrozen(ZZT_SYSTEM_DESCRIPTOR), true);
});

test("ZZT adapter contains zero forbidden host/eval/wall-clock APIs (oracle: sandbox policy)", () => {
  const src = fs.readFileSync(adapterPath, "utf8");
  for (const pat of [
    /\bnode:/,
    /\brequire\s*\(/,
    /\bimport\s*\(/,
    /\beval\s*\(/,
    /new\s+Function\b/,
    /\bchild_process\b/,
    /\bfetch\s*\(/,
    /\bXMLHttpRequest\b/,
    /\bWebSocket\b/,
    /\bDate\.now\b/,
    /\bperformance\.now\b/,
  ]) {
    assert.equal(pat.test(src), false, `unexpected forbidden pattern ${pat} in zzt.mjs`);
  }
});

test("ZZT parseZztWorld accepts classic world and rejects bad magic, RLE bomb, stat overflow, truncated, oversized (oracle: ZZT binary format)", () => {
  const ok = parseZztWorld(beaconHall);
  assert.equal(ok.ok, true);
  assert.equal(ok.worldName, "Beacon Hall");
  assert.equal(ok.boards.length, 2);

  assert.equal(parseZztWorld(badMagic).code, "bad_magic");
  assert.equal(parseZztWorld(rleBomb).code, "rle_bomb");
  assert.equal(parseZztWorld(badStatCount).code, "invalid_stat_count");
  assert.equal(parseZztWorld(truncated).code, "truncated_header");
  assert.equal(parseZztWorld(new Uint8Array(ZZT_MAX_ROM_BYTES + 1)).code, "world_too_large");
});

test("ZZT beacon_hall.zzt runs OOP @Guide, dual renders 640x400 RGBA + 80x25 text, collects items, unlocks door, inspects Contract #4 debugger, and snapshots cleanly (oracle: build_fixtures.mjs)", () => {
  const adapter = makeAdapter();
  const mutableCopy = new Uint8Array(beaconHall);
  assert.equal(adapter.load(mutableCopy, { cartId: "zzt/beacon-hall" }).ok, true);
  mutableCopy.fill(0);

  // Failed load must not corrupt currently loaded world.
  assert.equal(adapter.load(rleBomb).ok, false);
  assert.equal(adapter.getDiagnostics().loaded, true);

  // Tick 1 triggers @Guide (#set greeted, #play muted, #put n yellow gem, dialog text).
  const t1 = adapter.runFrame();
  assert.equal(t1.ok, true);
  const ws1 = adapter.getWorldState();
  assert.equal(ws1.flags.includes("greeted"), true);
  assert.equal(ws1.dialog[0], "Welcome to Beacon Hall!");
  assert.equal(adapter.getAudioEvents().length, 1);
  assert.equal(adapter.getAudioEvents()[0].mml, "c4e4g4");

  // Dual rendering 1: 640x400 RGBA framebuffer.
  const frame = adapter.getFrame();
  assert.equal(frame.width, ZZT_WIDTH);
  assert.equal(frame.height, ZZT_HEIGHT);
  assert.equal(frame.rgba.length, ZZT_WIDTH * ZZT_HEIGHT * 4);
  const hasLitPixel = frame.rgba.some((v, idx) => idx % 4 !== 3 && v > 0);
  assert.equal(hasLitPixel, true);

  // Dual rendering 2: 80x25 printable text screen.
  const txt = adapter.getTextScreen();
  assert.equal(txt.width, ZZT_SCREEN_COLS);
  assert.equal(txt.height, ZZT_SCREEN_ROWS);
  assert.equal(txt.lines.length, ZZT_SCREEN_ROWS);
  for (const line of txt.lines) {
    assert.equal(line.length, ZZT_SCREEN_COLS);
  }
  const joined = txt.lines.join("\n");
  assert.match(joined, /ZZT-OOP CLASSIC/);
  assert.match(joined, /Entry Hall/);

  // Contract #4 debugger inspection.
  const dbg = adapter.getDebugState();
  assert.equal(dbg.pc, 0);
  assert.equal(dbg.registers.boardCount, 2);
  assert.equal(dbg.memorySize, 6000);
  assert.equal(dbg.regions.length, 2);
  const memSlice = adapter.readMemory(0, 60);
  assert.equal(memSlice.length, 60);
  assert.equal(memSlice[0], 21); // SOLID border wall
  const vram = adapter.getVramSnapshot();
  assert.equal(vram.width, ZZT_WIDTH);
  assert.equal(vram.height, ZZT_HEIGHT);
  assert.equal(vram.pixels.length, ZZT_WIDTH * ZZT_HEIGHT * 4);

  // Pause guard.
  adapter.pause();
  assert.equal(adapter.runFrame().paused, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  adapter.resume();

  // Save snapshot before collecting items.
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);

  // Move east 4 times: gem (11,12), key (12,12), door (13,12), touch @Guide (14,12).
  for (let i = 0; i < 4; i++) {
    adapter.keyDown("ArrowRight");
    assert.equal(adapter.step().ok, true);
  }
  const ws2 = adapter.getWorldState();
  assert.equal(ws2.gems, 1);
  assert.equal(ws2.score >= 35, true); // +10 gem, +25 touch @Guide

  // Restore snapshot atomically rewinds world state.
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(adapter.getWorldState().gems, 0);
  assert.equal(adapter.getWorldState().score, 0);

  // Reject mismatched envelopes without mutating live state.
  assert.equal(adapter.restore({ ...snap.envelope, systemId: "vircon32" }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, profileId: "other" }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, sha256: "f".repeat(64) }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, stateVersion: 7 }).ok, false);
  assert.equal(adapter.getDiagnostics().frameCount, 1);

  // resetSameRom reloads cleanly.
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.getWorldState().flags.length, 0);
});

test("ZZT frame and VRAM snapshots preserve exact core pixels across movement, restore and eject", () => {
  // Compare against the deployed full-screen renderer, independently of
  // the incremental cell cache and adapter's frame-copy implementation.
  const old = fs.readFileSync(path.resolve(here, "../../src/historical/zzt-5452a1a5.wasm"));
  const raw = new WebAssembly.Instance(new WebAssembly.Module(old), {}).exports;
  new Uint8Array(raw.memory.buffer, raw.zzt_get_rom_ptr(), beaconHall.length).set(beaconHall);
  assert.equal(raw.zzt_load_rom(beaconHall.length), 0);
  const adapter = makeAdapter();
  assert.equal(adapter.load(beaconHall).ok, true);
  const saved = adapter.snapshot();
  assert.equal(saved.ok, true);
  const initial = adapter.getFrame().rgba;
  const original = initial.slice();
  let changed = false;
  for (const [dir, code] of [["right", 4], ["right", 4], ["up", 1], ["left", 3], ["down", 2]]) {
    raw.zzt_set_input(code);
    assert.equal(raw.zzt_run_frame(ZZT_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame), 0);
    raw.zzt_render_fb();
    const expected = new Uint8Array(raw.memory.buffer, raw.zzt_get_fb_ptr(), ZZT_WIDTH * ZZT_HEIGHT * 4);
    adapter.setInput({ dir });
    assert.equal(adapter.runFrame().ok, true);
    adapter.getTextScreen(); // Debugger reads must not consume pending repaint work.
    const { rgba } = adapter.getFrame();
    const { pixels } = adapter.getVramSnapshot();
    assert.equal(rgba.buffer.byteLength, expected.length);
    assert.equal(pixels.buffer.byteLength, expected.length);
    assert.notEqual(rgba.buffer, pixels.buffer);
    assert.deepEqual(rgba, expected);
    assert.deepEqual(pixels, expected);
    changed ||= expected.some((v, i) => v !== original[i]);
    rgba.fill(0);
    assert.deepEqual(pixels, expected);
    pixels.fill(255);
    assert.deepEqual(adapter.getFrame().rgba, expected);
  }
  assert.ok(changed);
  assert.equal(adapter.restore(saved.envelope).ok, true);
  assert.deepEqual(adapter.getVramSnapshot().pixels, original);
  assert.equal(adapter.resetSameRom().ok, true);
  assert.deepEqual(adapter.getFrame().rgba, original);
  adapter.eject();
  assert.equal(adapter.getVramSnapshot().pixels.length, 0);
  assert.deepEqual(adapter.getFrame().rgba, new Uint8Array(ZZT_WIDTH * ZZT_HEIGHT * 4));
  assert.deepEqual(initial, original);
});

test("ZZT halts cleanly on infinite #send OOP loop (oracle: oop_loop_limit guard)", () => {
  const adapter = makeAdapter();
  assert.equal(adapter.load(oopLoop, { cartId: "zzt/oop-loop" }).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, false);
  assert.equal(res.code, "oop_loop_limit");
  assert.equal(adapter.getDiagnostics().halted, true);
});

test("ZZT fixtures manifest matches schema and on-disk SHA-256 digests (oracle: cartridge-manifest.schema.json)", () => {
  const map = {
    "zzt/beacon-hall": beaconHall,
    "zzt/bad-magic": badMagic,
    "zzt/rle-bomb": rleBomb,
    "zzt/bad-stat-count": badStatCount,
    "zzt/oop-loop": oopLoop,
    "zzt/truncated": truncated,
  };
  assert.equal(manifest.length, 6);
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
    const bytes = map[entry.cartridgeId];
    assert.equal(entry.sizeBytes, bytes.length);
    assert.equal(entry.sha256, sha256Hex(bytes));
  }
});

// Helper to synthesize minimal valid classic .ZZT worlds for targeted regression tests.
function buildSyntheticZzt({ worldName = "Test", playerX = 10, playerY = 10, objects = [] } = {}) {
  const header = new Uint8Array(512);
  const dvH = new DataView(header.buffer);
  dvH.setInt16(0, -1, true); // worldType classic
  dvH.setInt16(2, 0, true); // 1 board (numBoards - 1)
  dvH.setInt16(15, 100, true); // health
  header[29] = worldName.length;
  for (let i = 0; i < worldName.length; i++) header[30 + i] = worldName.charCodeAt(i);

  const tiles = new Uint8Array(1500);
  const colors = new Uint8Array(1500);
  const setTile = (x, y, elem, color) => {
    const idx = (y - 1) * 60 + (x - 1);
    tiles[idx] = elem;
    colors[idx] = color;
  };
  setTile(playerX, playerY, 4, 0x1f); // PLAYER
  for (const obj of objects) {
    setTile(obj.x, obj.y, 36, obj.color ?? 0x1e); // OBJECT
  }

  const rle = [];
  let i = 0;
  while (i < 1500) {
    let run = 1;
    while (i + run < 1500 && tiles[i + run] === tiles[i] && colors[i + run] === colors[i] && run < 255) {
      run += 1;
    }
    rle.push(run, tiles[i], colors[i]);
    i += run;
  }

  const parts = [];
  const boardNameBytes = new Uint8Array(51);
  const bName = "Room";
  boardNameBytes[0] = bName.length;
  for (let k = 0; k < bName.length; k++) boardNameBytes[1 + k] = bName.charCodeAt(k);
  parts.push(boardNameBytes, new Uint8Array(rle));

  const props = new Uint8Array(88);
  const dvP = new DataView(props.buffer);
  props[66] = playerX;
  props[67] = playerY;
  dvP.setInt16(86, objects.length, true); // numStats - 1 (player + objects)
  parts.push(props);

  const mkStat = (x, y, cycle, code = "") => {
    const s = new Uint8Array(33 + code.length);
    const dvS = new DataView(s.buffer);
    s[0] = x;
    s[1] = y;
    dvS.setInt16(6, cycle, true);
    dvS.setInt16(23, code.length, true);
    for (let k = 0; k < code.length; k++) s[33 + k] = code.charCodeAt(k);
    return s;
  };
  parts.push(mkStat(playerX, playerY, 1, ""));
  for (const obj of objects) {
    parts.push(mkStat(obj.x, obj.y, obj.cycle ?? 1, obj.code ?? ""));
  }

  const bodyLen = parts.reduce((acc, a) => acc + a.length, 0);
  const out = new Uint8Array(512 + 2 + bodyLen);
  out.set(header, 0);
  new DataView(out.buffer).setUint16(512, bodyLen, true);
  let off = 514;
  for (const p of parts) {
    out.set(p, off);
    off += p.length;
  }
  return out;
}

test("ZZT enforces recursion depth and fuel on chained #if / #try / #take commands (oracle: oop_loop_limit guard)", () => {
  const chainedIf = "@Chain\n" + "#if not nope ".repeat(24) + "#end\n";
  const w1 = buildSyntheticZzt({ objects: [{ x: 12, y: 10, cycle: 1, code: chainedIf }] });
  const a1 = makeAdapter();
  assert.equal(a1.load(w1).ok, true);
  const r1 = a1.runFrame();
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "oop_loop_limit");

  const chainedTry = "@TryLoop\n:self\n#try n self\n";
  const w2 = buildSyntheticZzt({ objects: [{ x: 12, y: 1, cycle: 1, code: chainedTry }] });
  const a2 = makeAdapter();
  assert.equal(a2.load(w2).ok, true);
  const r2 = a2.runFrame();
  assert.equal(r2.ok, false);
  assert.equal(r2.code, "oop_loop_limit");

  const chainedTake = "@TakeLoop\n:self\n#take gems 999 self\n";
  const w3 = buildSyntheticZzt({ objects: [{ x: 12, y: 10, cycle: 1, code: chainedTake }] });
  const a3 = makeAdapter();
  assert.equal(a3.load(w3).ok, true);
  const r3 = a3.runFrame();
  assert.equal(r3.ok, false);
  assert.equal(r3.code, "oop_loop_limit");
});

test("ZZT propagates oop_loop_limit when player touches an object with infinite OOP loop (oracle: movePlayer propagation)", () => {
  const w = buildSyntheticZzt({
    playerX: 10,
    playerY: 10,
    objects: [{ x: 11, y: 10, cycle: 0, code: "@Trap\n:touch\n#send trap:touch\n" }],
  });
  const adapter = makeAdapter();
  assert.equal(adapter.load(w).ok, true);
  adapter.keyDown("ArrowRight");
  const r1 = adapter.runFrame();
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "oop_loop_limit");
  assert.equal(adapter.getDiagnostics().halted, true);
  assert.equal(adapter.runFrame().ok, false);
});

test("ZZT renders lowercase HUD glyphs visibly and clamps #give/#take numeric stats (oracle: FONT_5X7 & stat bounds)", () => {
  const adapter = makeAdapter();
  assert.equal(adapter.load(beaconHall).ok, true);
  const frame = adapter.getFrame();
  // Row 4 HUD starts at col 60: " World: Beacon..." -> col 62 is lowercase 'o' (attr 0x1b: fg light cyan #55ffff, bg blue #0000aa).
  const baseCol = 62;
  const baseRow = 4;
  let foundFg = false;
  for (let py = baseRow * 16; py < (baseRow + 1) * 16; py++) {
    for (let px = baseCol * 8; px < (baseCol + 1) * 8; px++) {
      const i = (py * ZZT_WIDTH + px) * 4;
      if (frame.rgba[i] === 0x55 && frame.rgba[i + 1] === 0xff && frame.rgba[i + 2] === 0xff) {
        foundFg = true;
      }
    }
  }
  assert.equal(foundFg, true, "lowercase 'o' in HUD 'World:' must render visible foreground pixels");

  // #give clamping.
  const w = buildSyntheticZzt({
    objects: [{ x: 12, y: 10, cycle: 1, code: "@Rich\n#give health 9999999999999999999999\n#give score 9999999999999999999999\n#end\n" }],
  });
  const a2 = makeAdapter();
  assert.equal(a2.load(w).ok, true);
  assert.equal(a2.runFrame().ok, true);
  assert.equal(a2.getWorldState().health, 32767);
  assert.equal(a2.getWorldState().score, 32767);
});

test("ZZT restore validates binary stateBase64/stateSha256, rolls back atomically, isolates getFrame().rgba and halted/paused, and enforces single-read TOCTOU guard (oracle: security hardening)", () => {
  const adapter = makeAdapter();
  assert.equal(adapter.getDiagnostics().halted, false);
  assert.equal(adapter.load(beaconHall).ok, true);
  adapter.runFrame();

  // Pause must not conflate with halted.
  adapter.pause();
  assert.equal(adapter.getDiagnostics().paused, true);
  assert.equal(adapter.getDiagnostics().halted, false);
  adapter.resume();

  // getFrame().rgba must return an isolated copy.
  const f1 = adapter.getFrame();
  const savedR = f1.rgba[0];
  f1.rgba[0] = (savedR ^ 0xff) & 0xff;
  const f2 = adapter.getFrame();
  assert.notEqual(f1.rgba, f2.rgba);
  assert.equal(f2.rgba[0], savedR);

  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const cloneEnv = (mut) => {
    const e = structuredClone(snap.envelope);
    mut(e);
    return e;
  };

  // Non-canonical base64 rejected.
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.stateBase64 = "!!!not-base64!!!"; })).ok, false);
  // Checksum mismatch rejected.
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.stateSha256 = "0".repeat(64); })).ok, false);
  // Non-boolean paused rejected.
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.paused = "yes"; })).ok, false);
  // Corrupted magic in binary state rejected (even with recomputed SHA-256) and live state preserved.
  const rawState = new Uint8Array(Buffer.from(snap.envelope.payload.stateBase64, "base64"));
  const badMagicState = new Uint8Array(rawState);
  badMagicState[0] ^= 0xff;
  assert.equal(
    adapter.restore(cloneEnv((e) => {
      e.payload.stateBase64 = Buffer.from(badMagicState).toString("base64");
      e.payload.stateSha256 = sha256Hex(badMagicState);
    })).ok,
    false
  );
  // Truncated binary state rejected.
  const truncState = rawState.slice(0, 32);
  assert.equal(
    adapter.restore(cloneEnv((e) => {
      e.payload.stateBase64 = Buffer.from(truncState).toString("base64");
      e.payload.stateSha256 = sha256Hex(truncState);
    })).ok,
    false
  );
  // Live state still intact after failed restores.
  assert.equal(adapter.getDiagnostics().frameCount, 1);

  // TOCTOU getter on envelope.payload is read strictly once (single-read snapshot)
  // so post-read mutations are never observed and cannot poison restored state.
  let reads = 0;
  const toctouEnv = {
    ...snap.envelope,
    get payload() {
      reads += 1;
      if (reads > 1) return { ...snap.envelope.payload, paused: true };
      return snap.envelope.payload;
    },
  };
  assert.equal(adapter.restore(toctouEnv).ok, true);
  assert.equal(reads, 1, "envelope.payload getter must be read exactly once");
  assert.equal(adapter.getDiagnostics().paused, false);
});

test("ZZT restore() rejects crafted snapshot with u32 wraparound code_off=0xFFFFFFFF, code_len=1 and preserves live state atomically (oracle: bounds safety)", () => {
  const adapter = makeAdapter();
  assert.equal(adapter.load(beaconHall).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);

  const payload = structuredClone(snap.envelope.payload);
  const stateBytes = Buffer.from(payload.stateBase64, "base64");
  let pos = 64 + 7;
  pos += 1 + stateBytes[pos]; // world_name
  pos += 1 + stateBytes[pos]; // status_msg
  const fc = stateBytes[pos++];
  for (let i = 0; i < fc; i++) pos += 1 + stateBytes[pos];
  const dc = stateBytes[pos++];
  for (let i = 0; i < dc; i++) pos += 1 + stateBytes[pos];
  const ac = stateBytes.readUInt16LE(pos);
  pos += 2;
  for (let i = 0; i < ac; i++) {
    pos += 4;
    pos += 1 + stateBytes[pos];
  }
  pos += 1 + stateBytes[pos]; // board name
  pos += 1 + stateBytes[pos]; // board message
  pos += 13 + 3000 + 33; // board meta + tiles + first stat (player) fixed bytes
  pos += 1 + stateBytes[pos]; // first stat name -> start of stat 1
  stateBytes.writeUInt32LE(0xffffffff, pos + 19);
  stateBytes.writeUInt16LE(1, pos + 23);

  payload.stateBase64 = stateBytes.toString("base64");
  payload.stateSha256 = sha256Hex(new Uint8Array(stateBytes));

  const res = adapter.restore({ ...snap.envelope, payload });
  assert.equal(res.ok, false, "crafted u32-wraparound code_off+code_len snapshot must be rejected");
  assert.equal(adapter.getDiagnostics().frameCount, 1, "live state must remain intact after rejected restore");
});

test("ZZT-OOP #send self:<label> resolves to current object's label (oracle: ZZT-OOP self target)", () => {
  const oracleCode = [
    "@Oracle",
    "#end",
    ":touch",
    "#give score 42",
    "#send self:bonus",
    "#end",
    ":bonus",
    "#give score 8",
    "#set oracle_bonus",
    "#end",
  ].join("\r");
  const world = buildSyntheticZzt({
    playerX: 10,
    playerY: 10,
    objects: [{ x: 11, y: 10, cycle: 1, code: oracleCode }],
  });
  const adapter = makeAdapter();
  assert.equal(adapter.load(world).ok, true);
  // Move right to touch @Oracle at (11, 10)
  adapter.keyDown("ArrowRight");
  assert.equal(adapter.runFrame().ok, true);
  adapter.keyUp("ArrowRight");
  assert.equal(adapter.runFrame().ok, true);

  const ws = adapter.getWorldState();
  assert.equal(ws.score, 50, `expected score 50 (42 + 8 from :bonus), got ${ws.score}`);
  assert.equal(ws.flags.includes("oracle_bonus"), true, `expected oracle_bonus flag, got ${JSON.stringify(ws.flags)}`);
});

