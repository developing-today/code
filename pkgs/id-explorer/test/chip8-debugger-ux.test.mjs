// Oracle (#31013): CHIP-8 debugger splits toolbar controls from the strict
// 4x4 COSMAC hex keypad, keeps >=44px touch targets with visible focus styles,
// exposes an accessible VM state summary, and validates ROM hex input
// non-destructively before dispatching `load <hex>` to the guest VM.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  CHIP8_MAX_ROM_BYTES,
  commandPad,
  commands,
  formatChip8StateSummary,
  validateChip8RomHex,
} from "../player/commands.mjs";

const css = readFileSync(new URL("../player/player.css", import.meta.url), "utf8");
const playerSrc = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");

test("oracle: commandPad('chip8') keeps legacy keys and defines separate toolbar + 4x4 hex keypad", () => {
  const pad = commandPad("chip8");
  assert.equal(pad.layout, "chip8-debugger");
  assert.deepEqual(pad.toolbarKeys, [
    ["step", "Step"],
    ["frame", "Run 4"],
    ["sample", "Load example"],
  ]);
  assert.deepEqual(pad.keypadRows, [
    [["1", "1"], ["2", "2"], ["3", "3"], ["c", "C"]],
    [["4", "4"], ["5", "5"], ["6", "6"], ["d", "D"]],
    [["7", "7"], ["8", "8"], ["9", "9"], ["e", "E"]],
    [["a", "A"], ["0", "0"], ["b", "B"], ["f", "F"]],
  ]);
  // Backwards compatibility: flat keys list still contains toolbar + 16 hex keys in order.
  assert.deepEqual(pad.keys, [...pad.toolbarKeys, ...pad.keypadRows.flat()]);
  for (const [key] of pad.keys) {
    assert.ok(commands("chip8", key, {}).length > 0, `token ${key} must emit command(s)`);
  }
});

test("oracle: validateChip8RomHex accepts valid hex and rejects invalid input non-destructively", () => {
  const sample = "00E06004610EA212D014";
  const ok = validateChip8RomHex("  00e0 6004\t610e\nA212 D014 ");
  assert.deepEqual(ok, {
    ok: true,
    hex: sample,
    bytes: 10,
    command: `load ${sample}`,
  });
  assert.deepEqual(commands("chip8", ok.command), [`load ${sample.toLowerCase()}`]);

  // Exact maximum base CHIP-8 ROM size (3,584 bytes = 0x200..0xFFF).
  const maxHex = "00".repeat(CHIP8_MAX_ROM_BYTES);
  const atLimit = validateChip8RomHex(maxHex);
  assert.equal(atLimit.ok, true);
  assert.equal(atLimit.bytes, CHIP8_MAX_ROM_BYTES);

  // One byte over the limit must be rejected.
  const overLimit = validateChip8RomHex("00".repeat(CHIP8_MAX_ROM_BYTES + 1));
  assert.equal(overLimit.ok, false);
  assert.match(overLimit.error, /3584/);

  for (const bad of ["", "   \n\t ", "6", "00E", "00GG", "0x00E0", "00-E0", null, undefined, 42]) {
    const res = validateChip8RomHex(bad);
    assert.equal(res.ok, false, `expected rejection for ${String(bad)}`);
    assert.ok(res.error && res.error.length > 10);
  }
});

test("oracle: property — any valid random hex byte string round-trips and any injected non-hex char fails", () => {
  // Deterministic LCG so CI runs are reproducible without external deps.
  let seed = 0x31013;
  const nextByte = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return (seed >>> 24) & 0xff;
  };
  for (let trial = 0; trial < 64; trial++) {
    const len = 1 + (nextByte() % 48);
    const bytes = Array.from({ length: len }, () => nextByte());
    const hex = bytes.map((b) => b.toString(16).padStart(2, "0")).join("");
    const parsed = validateChip8RomHex(hex);
    assert.equal(parsed.ok, true);
    assert.equal(parsed.bytes, len);
    assert.equal(parsed.hex, hex.toUpperCase());
    assert.equal(parsed.command, `load ${hex.toUpperCase()}`);

    // Corrupting one character with a non-hex symbol must fail.
    const pos = trial % hex.length;
    const corrupted = `${hex.slice(0, pos)}Z${hex.slice(pos + 1)}`;
    assert.equal(validateChip8RomHex(corrupted).ok, false);
  }
});

test("oracle: formatChip8StateSummary surfaces pc, cycles, dt, st, sp, halted, and error", () => {
  assert.equal(
    formatChip8StateSummary({ pc: 0x20a, cycles: 5, dt: 3, st: 1, sp: 2, halted: false, error: "" }),
    "PC 0x020A · Cycles 5 · DT 3 · ST 1 · SP 2 · Running",
  );
  assert.equal(
    formatChip8StateSummary({ pc: 0x210, cycles: 9, dt: 0, st: 0, sp: 0, halted: true, error: "invalid_opcode" }),
    "PC 0x0210 · Cycles 9 · DT 0 · ST 0 · SP 0 · Halted (invalid_opcode)",
  );
  assert.equal(
    formatChip8StateSummary({ pc: 0x200, cycles: 0, dt: 0, st: 0, sp: 0, halted: false, error: "invalid_rom_hex" }),
    "PC 0x0200 · Cycles 0 · DT 0 · ST 0 · SP 0 · Error: invalid_rom_hex",
  );
  assert.equal(
    formatChip8StateSummary({}),
    "PC ? · Cycles ? · DT ? · ST ? · SP ? · Running",
  );
});

test("oracle: player.mjs wires separate ARIA toolbar, 4x4 hex keypad, non-destructive ROM form, and live state summary", () => {
  assert.match(playerSrc, /setAttribute\("role",\s*"toolbar"\)/);
  assert.match(playerSrc, /setAttribute\("aria-label",\s*"CHIP-8 debugger controls"\)/);
  assert.match(playerSrc, /setAttribute\("role",\s*"group"\)/);
  assert.match(playerSrc, /setAttribute\("aria-label",\s*"CHIP-8 hex keypad"\)/);
  assert.match(playerSrc, /aria-label",\s*isHex \? `Hex key \$\{label\}` : label/);
  assert.match(playerSrc, /id = "chip8-rom-hex"/);
  assert.match(playerSrc, /setAttribute\("aria-label",\s*"CHIP-8 ROM hex bytes"\)/);
  assert.match(playerSrc, /romSubmit\.textContent = "Load ROM"/);
  assert.match(playerSrc, /romForm\.setAttribute\("novalidate",\s*""\)/);
  assert.match(playerSrc, /romError\.setAttribute\("role",\s*"alert"\)/);
  assert.match(playerSrc, /stateSummary\.setAttribute\("role",\s*"status"\)/);
  // Validation failure must return before calling input(check.command).
  const submitBlock = playerSrc.slice(
    playerSrc.indexOf("romForm.onsubmit"),
    playerSrc.indexOf("romForm.replaceChildren"),
  );
  assert.ok(submitBlock.indexOf("if (!check.ok)") < submitBlock.indexOf("return;"));
  assert.ok(submitBlock.indexOf("return;") < submitBlock.indexOf("input(check.command)"));
});

test("oracle: player.css enforces strict 4-column hex keypad grid, >=44px targets, and focus-visible styling", () => {
  assert.match(css, /\.chip8-hex-keypad\s*\{[^}]*display:\s*grid;[^}]*grid-template-columns:\s*repeat\(4,\s*minmax\(44px,\s*1fr\)\);/);
  assert.match(css, /\.chip8-hex-keypad button\s*\{[^}]*min-width:\s*44px;[^}]*min-height:\s*44px;/);
  assert.match(css, /\.chip8-toolbar button\s*\{[^}]*min-width:\s*44px;[^}]*min-height:\s*44px;/);
  assert.match(css, /\.chip8-rom-load\s*\{[^}]*min-width:\s*44px;[^}]*min-height:\s*44px;/);
  assert.match(css, /\.chip8-rom-form input\s*\{[^}]*min-height:\s*44px;[^}]*font-size:\s*16px;/);
  assert.match(css, /#keys\.keypad\.chip8-debugger :is\(button, input\):focus-visible\s*\{/);
});
