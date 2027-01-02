import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { VENDORED_WATCH_DESCRIPTORS } from "../ram-watch/descriptors-vendored.mjs";
import { BUILTIN_WATCH_PATTERNS } from "../ram-watch/patterns.mjs";
import {
  validateWatchDescriptor,
  resolveWatchDescriptor,
  createWatchEvaluator,
} from "../vm-watch.mjs";
import { createChip8Adapter, buildChip8Descriptor } from "../adapters/chip8.mjs";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, "../../../..");
const CHIP8_MANIFEST_PATH = path.join(REPO_ROOT, "pkgs/id/apps/chip8/cartridges/manifest.json");
const CHIP8_ROMS_DIR = path.join(REPO_ROOT, "pkgs/id/apps/chip8/cartridges/roms");
const CHIP8_WASM_PATH = path.join(REPO_ROOT, "pkgs/id-explorer/platforms/fixtures/chip8/core/chip8_core.wasm");
const VENDORED_JSON_PATH = path.join(REPO_ROOT, "pkgs/id-explorer/src/vendored-cartridges.json");
const TRACER_PATH = path.join(REPO_ROOT, "pkgs/id/scripts/trace_chip8_roms.mjs");

const chip8Manifest = JSON.parse(fs.readFileSync(CHIP8_MANIFEST_PATH, "utf8"));
const vendoredCatalog = JSON.parse(fs.readFileSync(VENDORED_JSON_PATH, "utf8"));

const chip8ById = new Map(chip8Manifest.cartridges.map((c) => [c.cartridgeId, c]));
const vendoredById = new Map(vendoredCatalog.cartridges.map((c) => [c.cartridgeId, c]));
const patternsById = new Map(BUILTIN_WATCH_PATTERNS.map((p) => [p.descriptorId, p]));

const NON_ROM_BASENAMES = new Set(["makefile", "cmakelists.txt", "readme.md", "readme"]);
const NON_ROM_EXTS = new Set([".c", ".md", ".txt", ".sh", ".xml", ".json", ".ts", ".asm", ".inf", ".ni", ".tal", ".wat", ".zig"]);

const PURGED_BOGUS_IDS = [
  "gb/color",
  "gbc/archers-arcade-v3-2",
  "gba/affine-bgs",
  "genesis/01-basic-sprite-main",
  "liko12/ai",
  "lowres-nx/bg-scroll",
  "makecode-arcade/asset-packs",
  "microw8/c-cart",
  "n64/accessory-probe-test",
  "psx/beginner-hello",
  "snes/audio-apu-switch",
  "uxn/animation",
  "vircon32/bad-apple",
];

const PASSIVE_DEMO_IDS = [
  "chip8/1dcell",
  "chip8/octoachip8story",
  "chip8/octojam1title",
  "chip8/octojam2title",
  "chip8/octojam3title",
  "chip8/octojam4title",
  "chip8/octojam5title",
  "chip8/octojam6title",
  "chip8/octojam7title",
  "chip8/octojam8title",
  "chip8/octojam9title",
  "chip8/octojam10title",
  "superchip/mondrian",
];

const PREVIOUSLY_MISCLASSIFIED_KEYPAD_ROMS = [
  "chip8/8ceattourny-d2",
  "chip8/8ceattourny-d3",
  "chip8/chipquarium",
  "chip8/dinorun",
  "chip8/knumberknower",
  "chip8/masquer8",
  "chip8/pumpkindressup",
  "chip8/tick",
  "superchip/applejak",
  "superchip/bulb",
  "superchip/chipcross",
  "superchip/mondrian",
  "superchip/squad",
  "xochip/chickenscratch",
  "xochip/expedition",
  "xochip/garlicscape",
  "xochip/ordinaryidlegarden",
  "xochip/superneatboy",
];

test("Every descriptor ID in descriptors-vendored.mjs matches a real manifest.json or vendored-cartridges.json entry with exact SHA-256 (oracle: zero ID-spelling mismatches)", () => {
  const chip8IdsCovered = new Set();
  for (const desc of VENDORED_WATCH_DESCRIPTORS) {
    assert.equal(validateWatchDescriptor(desc).ok, true, `${desc.descriptorId} failed validation`);
    const resolved = resolveWatchDescriptor(desc);
    assert.ok(resolved.descriptorSha256, `${desc.descriptorId} failed resolution`);

    const isChip8Family =
      desc.systemId === "chip8" || desc.systemId === "superchip" || desc.systemId === "xochip";

    if (isChip8Family) {
      const entry = chip8ById.get(desc.cartridgeId);
      assert.ok(entry, `CHIP-8 descriptor '${desc.descriptorId}' missing from chip8/manifest.json`);
      assert.equal(desc.descriptorId, entry.cartridgeId, `descriptorId mismatch for ${entry.cartridgeId}`);
      assert.equal(desc.cartridgeSha256, entry.sha256, `SHA-256 mismatch for ${entry.cartridgeId}`);
      assert.equal(desc.systemId, entry.profileId, `profileId mismatch for ${entry.cartridgeId}`);
      chip8IdsCovered.add(entry.cartridgeId);
    } else {
      const entry = vendoredById.get(desc.cartridgeId);
      assert.ok(entry, `Non-CHIP-8 descriptor '${desc.descriptorId}' missing from vendored-cartridges.json`);
      assert.equal(desc.cartridgeSha256, entry.sha256, `SHA-256 mismatch for ${entry.cartridgeId}`);
      assert.equal(desc.systemId, entry.systemId, `systemId mismatch for ${entry.cartridgeId}`);
    }
  }

  // All 76 shipped CHIP-8 ROMs must be covered, including the 3 previously misspelled XO-CHIP IDs
  assert.equal(chip8IdsCovered.size, 76, `expected all 76 CHIP-8 ROMs covered, got ${chip8IdsCovered.size}`);
  for (const fixedId of ["xochip/chickenscratch", "xochip/keshawasbiird", "xochip/keshawasniiinja"]) {
    assert.ok(chip8IdsCovered.has(fixedId), `expected fixed ID '${fixedId}' in descriptors-vendored.mjs`);
  }
});

test("Zero descriptors point to non-ROM build/source/doc files and all 13 bogus entries are purged (oracle: vendored-cartridges.json artifactKind)", () => {
  const presentIds = new Set(VENDORED_WATCH_DESCRIPTORS.map((d) => d.descriptorId));
  for (const bogusId of PURGED_BOGUS_IDS) {
    assert.equal(presentIds.has(bogusId), false, `bogus descriptor '${bogusId}' must be purged`);
  }

  for (const desc of VENDORED_WATCH_DESCRIPTORS) {
    const entry = vendoredById.get(desc.cartridgeId);
    if (!entry) continue;
    const base = path.posix.basename(entry.relPath).toLowerCase();
    assert.equal(
      NON_ROM_BASENAMES.has(base),
      false,
      `descriptor '${desc.descriptorId}' must not target build/doc file '${entry.relPath}'`,
    );
    assert.equal(
      NON_ROM_EXTS.has(entry.ext.toLowerCase()),
      false,
      `descriptor '${desc.descriptorId}' must not target non-ROM extension '${entry.ext}' (${entry.relPath})`,
    );
    assert.notEqual(
      entry.artifactKind,
      "non-rom-build-or-doc",
      `descriptor '${desc.descriptorId}' must not point to artifactKind='non-rom-build-or-doc'`,
    );
  }
});

test("Every descriptor's systemId is accepted by its referenced pattern in patterns.mjs (oracle: patterns.mjs systemIds alignment)", () => {
  const persistentSlot = patternsById.get("pattern:persistent-slot-counter");
  assert.ok(persistentSlot, "pattern:persistent-slot-counter must exist");
  for (const sid of ["genesis", "n64", "psx"]) {
    assert.ok(
      persistentSlot.systemIds.includes(sid),
      `pattern:persistent-slot-counter.systemIds must include '${sid}'`,
    );
  }

  for (const desc of VENDORED_WATCH_DESCRIPTORS) {
    if (!desc.extends) continue;
    const pat = patternsById.get(desc.extends);
    assert.ok(pat, `descriptor '${desc.descriptorId}' extends unknown pattern '${desc.extends}'`);
    if (Array.isArray(pat.systemIds)) {
      assert.ok(
        pat.systemIds.includes(desc.systemId),
        `descriptor '${desc.descriptorId}' systemId '${desc.systemId}' not in ${pat.descriptorId}.systemIds`,
      );
    } else if (pat.systemId !== "*") {
      assert.equal(
        pat.systemId,
        desc.systemId,
        `descriptor '${desc.descriptorId}' systemId '${desc.systemId}' != ${pat.descriptorId}.systemId '${pat.systemId}'`,
      );
    }
  }
});

test("Zero playable CHIP-8 games use a bare frameCount-only stub; demos & sandboxes are tagged honestly; applejak FX33 BCD is caught (oracle: chip8_core.wasm trace)", () => {
  const byId = new Map(VENDORED_WATCH_DESCRIPTORS.map((d) => [d.descriptorId, d]));

  for (const demoId of PASSIVE_DEMO_IDS) {
    const desc = byId.get(demoId);
    assert.ok(desc, `missing demo descriptor '${demoId}'`);
    assert.equal(desc.kind, "demo", `passive ROM '${demoId}' must be tagged kind: "demo"`);
    assert.deepEqual(desc.boards, [], `passive demo '${demoId}' must have empty boards []`);
  }

  const applejak = byId.get("superchip/applejak");
  assert.ok(applejak, "missing superchip/applejak descriptor");
  assert.equal(applejak.extends, "pattern:chip8-vreg-or-bcd", "superchip/applejak must use FX33 BCD pattern");
  assert.equal(applejak.params.bcdAddr, 0x0018, "superchip/applejak FX33 BCD target must be 0x0018");

  for (const desc of VENDORED_WATCH_DESCRIPTORS) {
    const isChip8Family =
      desc.systemId === "chip8" || desc.systemId === "superchip" || desc.systemId === "xochip";
    if (!isChip8Family) continue;
    if (desc.kind === "demo" || desc.kind === "sandbox") continue;

    // Must NOT be a bare frameCount-only stub
    const fieldKeys = desc.fields ? Object.keys(desc.fields) : [];
    const isBareFrameCount =
      !desc.extends &&
      fieldKeys.length === 1 &&
      fieldKeys[0] === "frameCount" &&
      desc.fields.frameCount?.domain === "register" &&
      desc.fields.frameCount?.name === "frameCount";
    assert.equal(
      isBareFrameCount,
      false,
      `playable CHIP-8 game '${desc.descriptorId}' must not use a bare frameCount-only stub`,
    );

    const resolved = resolveWatchDescriptor(desc);
    assert.ok(resolved.boards.length >= 1, `playable CHIP-8 game '${desc.descriptorId}' must have >= 1 board`);
    assert.notEqual(
      resolved.boards[0].metric,
      "frames",
      `playable CHIP-8 game '${desc.descriptorId}' must not score by 'frames'`,
    );
  }
});

test("All 18 previously misclassified keypad-reading CHIP-8 ROMs have non-none touchInputMode, populated keyMap, and valid boardId (oracle: manifest.json)", () => {
  const boardIdRe = /^system:(chip8|superchip|xochip):cart:[a-z0-9-]+$/;
  for (const cart of chip8Manifest.cartridges) {
    assert.match(cart.boardId, boardIdRe, `${cart.cartridgeId} has invalid boardId '${cart.boardId}'`);
    assert.ok(cart.keyMap && typeof cart.keyMap === "object", `${cart.cartridgeId} missing keyMap`);
  }

  for (const cid of PREVIOUSLY_MISCLASSIFIED_KEYPAD_ROMS) {
    const cart = chip8ById.get(cid);
    assert.ok(cart, `missing ${cid} in manifest.json`);
    assert.notEqual(
      cart.keyMap.touchInputMode,
      "none",
      `keypad-reading ROM '${cid}' must not have touchInputMode: "none"`,
    );
    const keyEntries = Object.keys(cart.keyMap).filter((k) => k !== "touchInputMode");
    assert.ok(
      keyEntries.length >= 1,
      `keypad-reading ROM '${cid}' must have populated keyMap bindings`,
    );
  }
});

test("All 1,267 non-CHIP-8 entries in vendored-cartridges.json have honest artifactKind classification (oracle: non-ROM files never miscounted as playable)", () => {
  const validKinds = new Set(["playable-binary", "playable-source", "non-rom-build-or-doc"]);
  const chip8Systems = new Set(["chip8", "superchip", "xochip"]);
  const nonChip8Counts = { "playable-binary": 0, "playable-source": 0, "non-rom-build-or-doc": 0 };
  const psxPlayable = [];
  const mkcdPlayable = [];

  for (const entry of vendoredCatalog.cartridges) {
    assert.ok(
      validKinds.has(entry.artifactKind),
      `${entry.cartridgeId} has invalid artifactKind '${entry.artifactKind}'`,
    );
    if (!chip8Systems.has(entry.systemId)) {
      nonChip8Counts[entry.artifactKind] += 1;
    }
    if (entry.systemId === "psx" && entry.artifactKind !== "non-rom-build-or-doc") {
      psxPlayable.push(entry.cartridgeId);
    }
    if (entry.systemId === "makecode-arcade" && entry.artifactKind !== "non-rom-build-or-doc") {
      mkcdPlayable.push(entry.cartridgeId);
    }
  }

  assert.equal(nonChip8Counts["playable-binary"], 768);
  assert.equal(nonChip8Counts["playable-source"], 54);
  assert.equal(nonChip8Counts["non-rom-build-or-doc"], 445);
  assert.equal(
    nonChip8Counts["playable-binary"] + nonChip8Counts["playable-source"] + nonChip8Counts["non-rom-build-or-doc"],
    1267,
  );
  assert.deepEqual(psxPlayable, [], "psx vendored entries are all build files and must be non-rom-build-or-doc");
  assert.deepEqual(mkcdPlayable, [], "makecode-arcade vendored entries are docs/configs and must be non-rom-build-or-doc");
});

test("trace_chip8_roms.mjs enforces strict #3352 CLI contract and traces superchip/applejak live via chip8_core.wasm (oracle: live headless execution)", () => {
  const badRes = spawnSync("node", [TRACER_PATH, "--unknown-flag"], {
    cwd: REPO_ROOT,
    encoding: "utf8",
  });
  assert.equal(badRes.status, 2, `expected exit 2 on unknown flag, got ${badRes.status}`);

  const okRes = spawnSync("node", [TRACER_PATH, "--rom", "superchip/applejak", "--steps", "1000", "--json"], {
    cwd: REPO_ROOT,
    encoding: "utf8",
  });
  assert.equal(okRes.status, 0, `trace_chip8_roms.mjs failed: ${okRes.stderr}`);
  const parsed = JSON.parse(okRes.stdout);
  assert.equal(parsed.count, 1);
  assert.equal(parsed.results[0].cartridgeId, "superchip/applejak");
  assert.equal(parsed.results[0].classification, "bcd-score");
  assert.equal(parsed.results[0].bcdAddr, 0x0018);
  assert.equal(parsed.results[0].hasKeypadInput, true);
});

test("Live createWatchEvaluator(desc, adapter).sample(...) across ALL 76 CHIP-8 ROMs has 0 frame-0 or stepped invalid_bcd_digit / fail-closed failures (oracle: chip8_core.wasm + vm-watch.mjs)", () => {
  const wasmModule = new WebAssembly.Module(fs.readFileSync(CHIP8_WASM_PATH));
  const romsBySha = new Map();
  for (const name of fs.readdirSync(CHIP8_ROMS_DIR).sort()) {
    const full = path.join(CHIP8_ROMS_DIR, name);
    if (!fs.statSync(full).isFile()) continue;
    const data = fs.readFileSync(full);
    const sha = crypto.createHash("sha256").update(data).digest("hex");
    romsBySha.set(sha, data);
  }

  const chip8Descs = VENDORED_WATCH_DESCRIPTORS.filter(
    (d) => d.systemId === "chip8" || d.systemId === "superchip" || d.systemId === "xochip",
  );
  assert.equal(chip8Descs.length, 76, `expected 76 CHIP-8 descriptors, got ${chip8Descs.length}`);

  const failures = [];
  for (const desc of chip8Descs) {
    const cart = chip8ById.get(desc.cartridgeId);
    assert.ok(cart, `missing manifest entry for ${desc.cartridgeId}`);
    const romBytes = romsBySha.get(cart.sha256);
    assert.ok(romBytes, `missing ROM binary on disk for ${desc.cartridgeId}`);

    const profileId = cart.profileId || "chip8";
    const adapter = createChip8Adapter({
      descriptor: buildChip8Descriptor(profileId),
      profileId,
      coreWasmModule: wasmModule,
    });
    const loadRes = adapter.load(romBytes, {
      cartId: cart.cartridgeId,
      quirks: cart.quirks,
      tickrate: cart.tickrate,
    });
    assert.equal(loadRes.ok, true, `adapter.load failed for ${desc.cartridgeId}`);

    const evaluator = createWatchEvaluator(desc, adapter);
    const sample0 = evaluator.sample(0);
    if (!sample0.valid || sample0.violationsCount > 0) {
      failures.push({
        cartridgeId: desc.cartridgeId,
        frame: 0,
        valid: sample0.valid,
        violationsCount: sample0.violationsCount,
        violations: evaluator.finalize().invariantViolations,
      });
      continue;
    }

    adapter.step(10);
    const sample1 = evaluator.sample(1);
    const finalized = evaluator.finalize();
    if (!sample1.valid || sample1.violationsCount > 0 || !finalized.valid || finalized.invariantViolations.length > 0) {
      failures.push({
        cartridgeId: desc.cartridgeId,
        frame: 1,
        valid: sample1.valid,
        violationsCount: sample1.violationsCount,
        violations: finalized.invariantViolations,
      });
    }
  }

  assert.deepEqual(
    failures,
    [],
    `Expected 0 fail-closed/invalid_bcd_digit failures across all 76 CHIP-8 ROMs, got ${failures.length}: ${JSON.stringify(failures)}`,
  );
});

test("Curated touchInputMode values (seg16, swipe, gamepad) are preserved in manifest.json and unverified speculative .z5/Glulx descriptors are absent (oracle: manifest.json + descriptors-vendored.mjs)", () => {
  const expectedCuratedModes = {
    "chip8/mini-lights-out": "seg16",
    "chip8/tombstontipp": "seg16",
    "chip8/snek": "swipe",
    "chip8/wdl": "swipe",
    "superchip/dodge": "swipe",
    "superchip/octogon": "swipe",
    "xochip/octopartymix": "swipe",
    "xochip/businessiscontagious": "gamepad",
  };
  for (const [cid, expectedMode] of Object.entries(expectedCuratedModes)) {
    const cart = chip8ById.get(cid);
    assert.ok(cart, `missing ${cid} in manifest.json`);
    assert.equal(
      cart.keyMap?.touchInputMode,
      expectedMode,
      `${cid} must preserve curated touchInputMode='${expectedMode}', got '${cart.keyMap?.touchInputMode}'`,
    );
    const hexKeys = Object.keys(cart.keyMap || {}).filter((k) => k !== "touchInputMode");
    assert.ok(hexKeys.length >= 1, `${cid} must retain populated hex* bindings alongside curated touchInputMode`);
  }

  const presentIds = new Set(VENDORED_WATCH_DESCRIPTORS.map((d) => d.descriptorId));
  for (const speculativeId of [
    "zmachine/parallax",
    "zmachine/roshambo",
    "zmachine/test-chamber",
    "glulx/advent",
    "glulx/saw-escape-room",
    "glulx/fyre-tester",
  ]) {
    assert.equal(
      presentIds.has(speculativeId),
      false,
      `unverified speculative descriptor '${speculativeId}' must not be present`,
    );
  }
});

test("catalog.py classify_cartridge_artifact_kind does not misclassify genesis Markdown docs as playable-binary ROMs (oracle: catalog.py)", () => {
  const py = `
import sys, json
sys.path.insert(0, "pkgs/id-explorer")
import catalog
cases = [
    ("genesis", "README.md", ".md", "non-rom-build-or-doc"),
    ("genesis", "BUILD.md", ".md", "non-rom-build-or-doc"),
    ("genesis", "NOTES.md", ".md", "non-rom-build-or-doc"),
    ("genesis", "docs/architecture.md", ".md", "non-rom-build-or-doc"),
    ("genesis", "doc/guide.md", ".md", "non-rom-build-or-doc"),
    ("genesis", "changelog.md", ".md", "non-rom-build-or-doc"),
    ("genesis", "out/release/rom.bin", ".bin", "playable-binary"),
    ("genesis", "out/release/game.md", ".md", "playable-binary"),
    ("genesis", "roms/sonic.md", ".md", "playable-binary"),
]
results = [
    {"path": p, "got": catalog.classify_cartridge_artifact_kind(s, p, e), "expected": exp}
    for s, p, e, exp in cases
]
print(json.dumps(results))
`;
  const res = spawnSync("python3", ["-I", "-c", py], { cwd: REPO_ROOT, encoding: "utf8" });
  assert.equal(res.status, 0, `catalog.py check failed: ${res.stderr}`);
  for (const row of JSON.parse(res.stdout)) {
    assert.equal(row.got, row.expected, `genesis classification mismatch for '${row.path}'`);
  }
});
