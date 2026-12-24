// Unit tests for `../web/runtime.mjs` against `../ABI.md` (`web_*` ABI v1)
// and `../../roc-world/ABI.md` (`Screen` JSON schema and key encoding):
// verifies `encodeKeyEvent`, `parseView`, `web_layout` i64 viewport clamping,
// and `web_error_ptr`/`web_error_len` preservation if `web_free` traps.

import assert from "node:assert/strict";
import test from "node:test";
import { WebWasmApp, encodeKeyEvent, parseView } from "../web/runtime.mjs";

test("encodeKeyEvent handles Ctrl+Alt, Shift+Tab, and modified special keys", () => {
  assert.equal(encodeKeyEvent({ key: "c", ctrlKey: true }), "\x03");
  assert.equal(encodeKeyEvent({ key: "x", altKey: true }), "\x1bx");
  assert.equal(encodeKeyEvent({ key: "c", ctrlKey: true, altKey: true }), null);
  assert.equal(encodeKeyEvent({ key: "Tab" }), "\t");
  assert.equal(encodeKeyEvent({ key: "Tab", shiftKey: true }), "\x1b[Z");
  assert.equal(encodeKeyEvent({ key: "Tab", shiftKey: true, ctrlKey: true }), null);
  assert.equal(encodeKeyEvent({ key: "ArrowUp" }), "\x1b[A");
  assert.equal(encodeKeyEvent({ key: "ArrowUp", ctrlKey: true }), null);
  assert.equal(encodeKeyEvent({ key: "Enter", altKey: true }), null);
});

test("parseView rejects non-integer or negative screen dimensions and normalizes text width", () => {
  const badScreen = parseView(JSON.stringify({ kind: "screen", version: 1, width: -4, height: 24, rows: [] }));
  assert.equal(badScreen.kind, "text");
  assert.equal(badScreen.version, undefined);

  const floatScreen = parseView(JSON.stringify({ kind: "screen", version: 1, width: 80.5, height: 24, rows: [] }));
  assert.equal(floatScreen.kind, "text");
  assert.equal(floatScreen.version, undefined);

  const okScreen = parseView(JSON.stringify({ kind: "screen", version: 1, width: 80, height: 24, rows: [] }));
  assert.equal(okScreen.kind, "screen");
  assert.equal(okScreen.width, 80);

  const badTextWidth = parseView(JSON.stringify({ kind: "text", version: 1, width: -10, lines: ["hi"] }));
  assert.equal(badTextWidth.kind, "text");
  assert.equal(badTextWidth.version, 1);
  assert.equal(badTextWidth.width, 80);
});

test("WebWasmApp.layout clamps fractional, negative, and NaN viewport dimensions", () => {
  const calls = [];
  const mem = new WebAssembly.Memory({ initial: 1 });
  const bytes = new TextEncoder().encode("ok");
  new Uint8Array(mem.buffer, 16, bytes.length).set(bytes);
  const ex = {
    memory: mem,
    web_init: () => 1,
    web_layout: (_model, w, h) => {
      calls.push([w, h]);
      return 16;
    },
    web_out_len: () => bytes.length,
    web_error_ptr: () => 0,
    web_error_len: () => 0,
  };
  const app = new WebWasmApp(ex, 1);
  assert.equal(app.layout(120.9, -15), "ok");
  assert.equal(app.layout(Number.NaN, Number.POSITIVE_INFINITY), "ok");
  assert.deepEqual(calls, [
    [120n, 0n],
    [0n, 0n],
  ]);
});

test("WebWasmApp._withInputBytes preserves guest crash message if web_free also traps", () => {
  const mem = new WebAssembly.Memory({ initial: 1 });
  const errBytes = new TextEncoder().encode("out of bounds");
  new Uint8Array(mem.buffer, 64, errBytes.length).set(errBytes);
  const ex = {
    memory: mem,
    web_init: () => 1,
    web_alloc: () => 128,
    web_free: () => {
      throw new Error("secondary trap during free");
    },
    web_update: () => {
      throw new Error("unreachable");
    },
    web_error_ptr: () => 64,
    web_error_len: () => errBytes.length,
  };
  const app = new WebWasmApp(ex, 1);
  assert.throws(() => app.update(1, "hello"), /roc-web-wasm guest crashed: out of bounds/);
});
