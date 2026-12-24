// Host-renderer safety tests for `../web/renderer.mjs` (`screen/1` xterm-256
// palette bounds, `ui/1` URL scheme validation, and ANSI/C1 control-char
// sanitization under `../ABI.md` and `../../roc-world/ABI.md`).
import test from "node:test";
import assert from "node:assert/strict";
import { isSafeUrl, xtermColor, safeString, sanitizeControlChars } from "../web/renderer.mjs";

test("isSafeUrl rejects empty/bare schemes and backslash authority confusions", () => {
  for (const ok of [
    "/docs",
    "./apps/chess-web.wasm",
    "../shared/app.wasm",
    "#anchor",
    "https://example.org/path?q=1",
    "http://localhost:8080/app",
    "id://doc/123",
    "id:doc/123",
  ]) {
    assert.equal(isSafeUrl(ok), true, `expected safe: ${ok}`);
  }

  for (const bad of [
    "https:",
    "http:",
    "https://",
    "http://",
    "https:///",
    "https:/evil.com",
    "https:\\evil.com",
    "https://evil.com\\@good.com/x",
    "id:",
    "id://",
    "id:\\evil",
  ]) {
    assert.equal(isSafeUrl(bad), false, `expected rejected: ${bad}`);
  }
});

test("xtermColor, safeString, and sanitizeControlChars handle boundary and hostile inputs", () => {
  assert.equal(xtermColor(0), null);
  assert.equal(xtermColor(-1), null);
  assert.equal(xtermColor(256), null);
  assert.equal(xtermColor(1.5), null);
  assert.equal(xtermColor(Number.NaN), null);
  assert.match(xtermColor(1), /^#[0-9a-f]{6}$/);
  assert.match(xtermColor(255), /^#[0-9a-f]{6}$/);

  const hostile = Object.create(null);
  assert.equal(safeString(hostile, "fallback"), "fallback");
  assert.equal(safeString(42n), "42");
  assert.equal(sanitizeControlChars("ok\x1b[31m\nline2\x9b0m", true), "ok[31m\nline20m");
  assert.equal(sanitizeControlChars("a\nb\tc", false), "abc");
});
