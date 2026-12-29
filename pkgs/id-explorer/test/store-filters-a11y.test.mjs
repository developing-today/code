import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const storeDir = resolve(here, "../store");
const storeSrc = readFileSync(resolve(storeDir, "store.mjs"), "utf8");
const indexHtml = readFileSync(resolve(storeDir, "index.html"), "utf8");
const storeCss = readFileSync(resolve(storeDir, "store.css"), "utf8");

const startMarker = "// BEGIN_FILTER_A11Y_HELPERS";
const endMarker = "// END_FILTER_A11Y_HELPERS";
const start = storeSrc.indexOf(startMarker);
const end = storeSrc.indexOf(endMarker, start);
assert.ok(start >= 0 && end > start, "missing filter a11y helper markers in store/store.mjs");
const helperCode =
  storeSrc.slice(start, end) +
  "\nexport { FILTER_NAV_KEYS, ensureFilterButtonType, installFilterArrowNav, isFilterButtonEnabled, nextFilterIndex, syncPressedStates };";
const a11y = await import("data:text/javascript;base64," + Buffer.from(helperCode).toString("base64"));

function makeButton(id, { disabled = false, hidden = false, attrs = {}, dataset = {}, type = "" } = {}) {
  const attrMap = new Map(Object.entries(attrs));
  let focused = 0;
  return {
    id,
    disabled,
    hidden,
    dataset,
    type,
    get focusCount() { return focused; },
    focus() { focused++; },
    getAttribute(name) { return attrMap.has(name) ? attrMap.get(name) : null; },
    setAttribute(name, value) { attrMap.set(name, String(value)); },
    hasAttribute(name) { return attrMap.has(name); },
    closest(selector) {
      if (selector === "button" || selector.startsWith("button[")) return this;
      return null;
    },
  };
}

function makeContainer(buttons) {
  const listeners = new Map();
  return {
    querySelectorAll() { return buttons; },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      const list = listeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    listenerCount(type) { return listeners.get(type)?.length ?? 0; },
    dispatchKeydown(target, key, flags = {}) {
      let defaultPrevented = false;
      const event = {
        key,
        target,
        isComposing: false,
        altKey: false,
        ctrlKey: false,
        metaKey: false,
        shiftKey: false,
        ...flags,
        preventDefault() { defaultPrevented = true; },
      };
      for (const fn of [...(listeners.get("keydown") ?? [])]) fn(event);
      return defaultPrevented;
    },
  };
}

test("oracle: nextFilterIndex wraps arrows and jumps Home/End while skipping disabled and hidden buttons", () => {
  const buttons = [
    makeButton("a", { hidden: true }),
    makeButton("b"),
    makeButton("c", { disabled: true }),
    makeButton("d", { attrs: { "aria-disabled": "true" } }),
    makeButton("e"),
    makeButton("f", { attrs: { "aria-hidden": "true" } }),
    makeButton("g"),
    makeButton("h", { attrs: { hidden: "" } }),
    makeButton("i", { attrs: { disabled: "" } }),
  ];
  // Enabled indices are [1, 4, 6].
  assert.deepEqual(
    buttons.map(b => a11y.isFilterButtonEnabled(b)),
    [false, true, false, false, true, false, true, false, false],
  );

  // LTR ArrowRight / ArrowDown wrap forward.
  assert.equal(a11y.nextFilterIndex(buttons, 1, "ArrowRight"), 4);
  assert.equal(a11y.nextFilterIndex(buttons, 4, "ArrowRight"), 6);
  assert.equal(a11y.nextFilterIndex(buttons, 6, "ArrowRight"), 1);
  assert.equal(a11y.nextFilterIndex(buttons, 6, "ArrowDown"), 1);

  // LTR ArrowLeft / ArrowUp wrap backward.
  assert.equal(a11y.nextFilterIndex(buttons, 1, "ArrowLeft"), 6);
  assert.equal(a11y.nextFilterIndex(buttons, 6, "ArrowLeft"), 4);
  assert.equal(a11y.nextFilterIndex(buttons, 4, "ArrowUp"), 1);

  // Home / End jump to first and last enabled.
  assert.equal(a11y.nextFilterIndex(buttons, 4, "Home"), 1);
  assert.equal(a11y.nextFilterIndex(buttons, 1, "End"), 6);

  // RTL flips horizontal arrows only.
  assert.equal(a11y.nextFilterIndex(buttons, 1, "ArrowRight", { rtl: true }), 6);
  assert.equal(a11y.nextFilterIndex(buttons, 1, "ArrowLeft", { rtl: true }), 4);
  assert.equal(a11y.nextFilterIndex(buttons, 1, "ArrowDown", { rtl: true }), 4);
  assert.equal(a11y.nextFilterIndex(buttons, 1, "ArrowUp", { rtl: true }), 6);
  assert.equal(a11y.nextFilterIndex(buttons, 4, "Home", { rtl: true }), 1);
  assert.equal(a11y.nextFilterIndex(buttons, 4, "End", { rtl: true }), 6);

  // Starting from a disabled/hidden index recovers cleanly.
  assert.equal(a11y.nextFilterIndex(buttons, 0, "ArrowRight"), 1);
  assert.equal(a11y.nextFilterIndex(buttons, 0, "ArrowLeft"), 6);

  // Non-navigation key, empty list, and all-disabled list return -1.
  assert.equal(a11y.nextFilterIndex(buttons, 1, "Enter"), -1);
  assert.equal(a11y.nextFilterIndex(buttons, 1, "Tab"), -1);
  assert.equal(a11y.nextFilterIndex([], 0, "ArrowRight"), -1);
  assert.equal(a11y.nextFilterIndex([makeButton("x", { disabled: true })], 0, "ArrowRight"), -1);

  // Single enabled button stays put.
  const single = [makeButton("only")];
  for (const key of a11y.FILTER_NAV_KEYS) {
    assert.equal(a11y.nextFilterIndex(single, 0, key), 0, key);
  }
});

test("oracle: installFilterArrowNav handles delegated focus moves, modifiers, non-button targets, and idempotence", () => {
  const b0 = makeButton("quick");
  const b1 = makeButton("puzzle", { disabled: true });
  const b2 = makeButton("arcade");
  const b3 = makeButton("cozy");
  const container = makeContainer([b0, b1, b2, b3]);
  const moves = [];

  const uninstall = a11y.installFilterArrowNav(container, "button[data-mood]", {
    onMove(btn, idx) { moves.push([btn.id, idx]); },
    getDirection: () => "ltr",
  });
  assert.equal(container.listenerCount("keydown"), 1);
  // Idempotent install must not add a second listener.
  assert.equal(a11y.installFilterArrowNav(container, "button[data-mood]"), null);
  assert.equal(container.listenerCount("keydown"), 1);

  // Right from b0 skips disabled b1 -> b2; End -> b3; Home -> b0; Left wraps -> b3.
  assert.equal(container.dispatchKeydown(b0, "ArrowRight"), true);
  assert.equal(b2.focusCount, 1);
  assert.equal(container.dispatchKeydown(b2, "End"), true);
  assert.equal(b3.focusCount, 1);
  assert.equal(container.dispatchKeydown(b3, "Home"), true);
  assert.equal(b0.focusCount, 1);
  assert.equal(container.dispatchKeydown(b0, "ArrowLeft"), true);
  assert.equal(b3.focusCount, 2);
  assert.deepEqual(moves, [["arcade", 2], ["cozy", 3], ["quick", 0], ["cozy", 3]]);

  // Modifier keys and IME composition are ignored.
  for (const flag of [{ altKey: true }, { ctrlKey: true }, { metaKey: true }, { shiftKey: true }, { isComposing: true }]) {
    assert.equal(container.dispatchKeydown(b0, "ArrowRight", flag), false);
  }
  assert.equal(b2.focusCount, 1);

  // Non-button target (e.g. search input) is ignored.
  const input = { closest: () => null };
  assert.equal(container.dispatchKeydown(input, "ArrowRight"), false);

  // Enter / Space are not intercepted so native <button> activation runs.
  assert.equal(container.dispatchKeydown(b0, "Enter"), false);
  assert.equal(container.dispatchKeydown(b0, " "), false);

  // Uninstall removes listener cleanly.
  uninstall();
  assert.equal(container.listenerCount("keydown"), 0);
});

test("oracle: syncPressedStates sets explicit type=button and keeps aria-pressed synced through toggles", () => {
  const chips = [
    makeButton("mood-quick", { dataset: { mood: "quick" } }),
    makeButton("mood-puzzle", { dataset: { mood: "puzzle" } }),
    makeButton("mood-arcade", { dataset: { mood: "arcade" } }),
    makeButton("mood-cozy", { dataset: { mood: "cozy" } }),
  ];

  // Initial render: no active mood.
  a11y.syncPressedStates(chips, () => false);
  for (const chip of chips) {
    assert.equal(chip.type, "button");
    assert.equal(chip.getAttribute("type"), "button");
    assert.equal(chip.getAttribute("aria-pressed"), "false");
  }

  // Toggle "puzzle" on.
  a11y.syncPressedStates(chips, b => b.dataset.mood === "puzzle");
  assert.deepEqual(
    chips.map(c => c.getAttribute("aria-pressed")),
    ["false", "true", "false", "false"],
  );

  // Toggle to "cozy".
  a11y.syncPressedStates(chips, b => b.dataset.mood === "cozy");
  assert.deepEqual(
    chips.map(c => c.getAttribute("aria-pressed")),
    ["false", "false", "false", "true"],
  );

  // Toggle off.
  a11y.syncPressedStates(chips, b => b.dataset.mood === "");
  assert.deepEqual(
    chips.map(c => c.getAttribute("aria-pressed")),
    ["false", "false", "false", "false"],
  );
});

test("oracle: store filters wire keyboard navigation, use real buttons, and contain zero inline <style> tags", () => {
  // Helper wiring checks across all filter strips.
  assert.ok(storeSrc.includes('installFilterArrowNav(strip, "button[data-mood]")'), "mood chips must install arrow nav");
  assert.ok(storeSrc.includes('installFilterArrowNav(shelfEl, "button[data-shelf]")'), "shelf filters must install arrow nav");
  assert.ok(storeSrc.includes('installFilterArrowNav(publisherEl, "button")'), "publisher banner must install arrow nav");
  assert.ok(storeSrc.includes('installFilterArrowNav(browseNav, "button[data-tab]")'), "browse nav must install arrow nav");

  assert.ok(storeSrc.includes("syncPressedStates("), "store must sync aria-pressed via syncPressedStates");
  assert.ok(/function button\([\s\S]*?b\.type = "button";/.test(storeSrc), "button() helper must set b.type = 'button'");

  // Zero inline <style> tags or runtime <style> injection.
  for (const [name, content] of [["store/index.html", indexHtml], ["store/store.mjs", storeSrc]]) {
    assert.equal(/<style[\s>]/i.test(content), false, `inline <style> found in ${name}`);
    assert.equal(/createElement\s*\(\s*['"`]style['"`]\s*\)/i.test(content), false, `runtime <style> injection in ${name}`);
  }

  // Zero non-button clickable filter elements or role="button" shims.
  assert.equal(/\bonclick\s*=/i.test(indexHtml), false, "inline onclick found in store/index.html");
  assert.equal(/role\s*=\s*["']button["']/i.test(indexHtml), false, "role=button found in store/index.html");
  assert.equal(/role["']\s*,\s*["']button["']/i.test(storeSrc), false, "role=button found in store/store.mjs");
  assert.equal(/el\(\s*["'](?:div|span|li|p)["'][\s\S]{0,60}\.onclick/.test(storeSrc), false, "non-button .onclick found in store/store.mjs");

  // High-contrast focus-visible, pressed-state, and forced-colors CSS coverage.
  assert.ok(storeCss.includes(".tools nav button:focus-visible"), "nav focus-visible rule missing");
  assert.ok(storeCss.includes("#shelf button:focus-visible"), "shelf focus-visible rule missing");
  assert.ok(storeCss.includes(".mood-chip:focus-visible"), "mood-chip focus-visible rule missing");
  assert.ok(storeCss.includes('#publisher button:focus-visible'), "publisher focus-visible rule missing");
  assert.ok(storeCss.includes('nav [aria-pressed="true"]'), "nav aria-pressed style missing");
  assert.ok(storeCss.includes('#shelf [aria-pressed="true"]'), "shelf aria-pressed style missing");
  assert.ok(storeCss.includes('.mood-chip[aria-pressed="true"]'), "mood-chip aria-pressed style missing");
  assert.ok(storeCss.includes("@media (forced-colors: active)"), "forced-colors media query missing");
});
