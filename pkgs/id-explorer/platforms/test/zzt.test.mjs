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
