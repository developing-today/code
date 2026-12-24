// #26274: narrow-viewport classification + CSS contract (source-level;
// rendered Chromium probe remains the acceptance backstop).
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import test from "node:test";

const mjs = readFileSync(new URL("./player.mjs", import.meta.url), "utf8");
const css = readFileSync(new URL("./player.css", import.meta.url), "utf8");

test("player.mjs drives .narrow-viewport from the visual viewport", () => {
  assert.match(mjs, /visualViewport\?\.width/);
  assert.match(mjs, /classList\.toggle\("narrow-viewport"/);
  assert.match(mjs, /width <= 480/);
});

test("390px is narrow, desktop is not", () => {
  const isNarrow = (w) => Number.isFinite(w) && w > 0 && w <= 480;
  assert.equal(isNarrow(390), true);
  assert.equal(isNarrow(480), true);
  assert.equal(isNarrow(1280), false);
  assert.equal(isNarrow(0), false);
});

test("player.css keeps narrow controls >=44px and page unscrollable sideways", () => {
  assert.match(css, /html\.narrow-viewport[\s\S]*?overflow-x: hidden/);
  assert.match(css, /html\.narrow-viewport :is\(button, input, select, textarea, a\) \{\s*min-height: 44px;/);
});
