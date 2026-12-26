import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createZztAdapter,
  parseZztWorld,
  ZZT_WIDTH,
  ZZT_HEIGHT,
  ZZT_SCREEN_COLS,
  ZZT_SCREEN_ROWS,
  ZZT_MAX_ROM_BYTES,
  ZZT_SYSTEM_DESCRIPTOR,
} from "../adapters/zzt.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const adapterPath = path.resolve(here, "../adapters/zzt.mjs");
const fixturesDir = path.resolve(here, "../fixtures/zzt");
const readFx = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));

const beaconHall = readFx("beacon_hall.zzt");
const badMagic = readFx("bad-magic.zzt");
const rleBomb = readFx("rle-bomb.zzt");
const badStatCount = readFx("bad-stat-count.zzt");
const oopLoop = readFx("oop-loop.zzt");
const truncated = readFx("truncated.zzt");
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

test("ZZT adapter satisfies Contract #3 with honest turn stepMode (oracle: adapter-contract.mjs)", () => {
  const adapter = createZztAdapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "zzt");
  assert.equal(desc.profileId, "zzt-classic-v1");
  assert.equal(desc.runtimeId, "zzt-oop-cleanroom");
  assert.equal(desc.capabilities.stepMode, "turn");
  assert.equal(desc.capabilities.display, "tile-text");
  assert.equal(desc.cabinetRoute, "/try/system/zzt/");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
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

test("ZZT beacon_hall.zzt runs OOP @Guide, dual renders 640x400 RGBA + 80x25 text, collects items, unlocks door, and snapshots cleanly (oracle: build_fixtures.mjs)", () => {
  const adapter = createZztAdapter();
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

test("ZZT halts cleanly on infinite #send OOP loop (oracle: oop_loop_limit guard)", () => {
  const adapter = createZztAdapter();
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

  // RLE encode tiles (each tile emitted as run of 1 for simplicity — wait, max 1500*3 = 4500 bytes).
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
  const a1 = createZztAdapter();
  assert.equal(a1.load(w1).ok, true);
  const r1 = a1.runFrame();
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "oop_loop_limit");

  const chainedTry = "@TryLoop\n:self\n#try n self\n";
  // Place solid border wall above object at y=1 so `try n` always fails and recurses.
  const w2 = buildSyntheticZzt({ objects: [{ x: 12, y: 1, cycle: 1, code: chainedTry }] });
  const a2 = createZztAdapter();
  assert.equal(a2.load(w2).ok, true);
  const r2 = a2.runFrame();
  assert.equal(r2.ok, false);
  assert.equal(r2.code, "oop_loop_limit");

  const chainedTake = "@TakeLoop\n:self\n#take gems 999 self\n";
  const w3 = buildSyntheticZzt({ objects: [{ x: 12, y: 10, cycle: 1, code: chainedTake }] });
  const a3 = createZztAdapter();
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
  const adapter = createZztAdapter();
  assert.equal(adapter.load(w).ok, true);
  adapter.keyDown("ArrowRight");
  const r1 = adapter.runFrame();
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "oop_loop_limit");
  assert.equal(adapter.getDiagnostics().halted, true);
  assert.equal(adapter.runFrame().ok, false);
});

test("ZZT renders lowercase HUD glyphs visibly and clamps #give/#take numeric stats (oracle: FONT_5X7 & stat bounds)", () => {
  const adapter = createZztAdapter();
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
  const a2 = createZztAdapter();
  assert.equal(a2.load(w).ok, true);
  assert.equal(a2.runFrame().ok, true);
  assert.equal(a2.getWorldState().health, 32767);
  assert.equal(a2.getWorldState().score, 32767);
});

test("ZZT restore validates inner boardsJson, b64 length, errorCode, dialog control chars, and isolates getFrame().rgba and halted/paused (oracle: security hardening)", () => {
  const adapter = createZztAdapter();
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

  // Oversized boardsJson rejected.
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.boardsJson = "x".repeat(2_000_001); })).ok, false);
  // Oversized errorCode / non-string errorCode rejected.
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.errorCode = "e".repeat(65); })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.errorCode = 123; })).ok, false);
  // __proto__ inside boardsJson rejected.
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.boardsJson = e.payload.boardsJson.replace('"name":', '"__proto__":{},"name":'); })).ok, false);
  // Non-string stat.code rejected.
  assert.equal(adapter.restore(cloneEnv((e) => {
    const b = JSON.parse(e.payload.boardsJson);
    b[0].stats[0].code = 42;
    e.payload.boardsJson = JSON.stringify(b);
  })).ok, false);
  // Out-of-bounds stat x rejected.
  assert.equal(adapter.restore(cloneEnv((e) => {
    const b = JSON.parse(e.payload.boardsJson);
    b[0].stats[0].x = 99;
    e.payload.boardsJson = JSON.stringify(b);
  })).ok, false);
  // Bad exits length rejected.
  assert.equal(adapter.restore(cloneEnv((e) => {
    const b = JSON.parse(e.payload.boardsJson);
    b[0].exits = [0, 0];
    e.payload.boardsJson = JSON.stringify(b);
  })).ok, false);
  // Oversized elemsB64 rejected before atob().
  assert.equal(adapter.restore(cloneEnv((e) => {
    const b = JSON.parse(e.payload.boardsJson);
    b[0].elemsB64 = "A".repeat(5000);
    e.payload.boardsJson = JSON.stringify(b);
  })).ok, false);
  // Control/ANSI (including C1 8-bit CSI \x9b) chars in restored dialog are sanitized.
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.dialog = ["\x1b[31mHello\x00\nWorld", "\x9b31mAlert\x7f\x9f!"];
  })).ok, true);
  const d0 = adapter.getTextScreen().dialog[0];
  const d1 = adapter.getTextScreen().dialog[1];
  assert.equal(/[\x00-\x1f\x7f-\x9f]/.test(d0), false);
  assert.equal(d0, "[31mHelloWorld");
  assert.equal(/[\x00-\x1f\x7f-\x9f]/.test(d1), false);
  assert.equal(d1, "31mAlert!");

  // Non-string entries and sparse array holes in restored dialog are rejected rather than coerced.
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.dialog = ["ok", 42];
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.dialog = [null];
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    const sparse = ["ok"];
    sparse[2] = "after-hole";
    e.payload.dialog = sparse;
  })).ok, false);

  // TOCTOU getter on envelope.payload is read strictly once (single-read snapshot)
  // so post-read mutations are never observed and cannot poison restored state.
  let reads = 0;
  const toctouEnv = {
    ...snap.envelope,
    get payload() {
      reads += 1;
      if (reads > 1) return { ...snap.envelope.payload, errorCode: "x".repeat(99) };
      return snap.envelope.payload;
    },
  };
  assert.equal(adapter.restore(toctouEnv).ok, true);
  assert.equal(reads, 1, "envelope.payload getter must be read exactly once");
  assert.equal(adapter.getDiagnostics().lastErrorCode, snap.envelope.payload.errorCode ?? null);
});
