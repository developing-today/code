import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { bindSessionFilters, deckBox, deckControl, playControlsHidden } from "../player/default-controls.mjs";

const modes = ["all", "play", "saves", "share"];

function session() {
  const body = { dataset: {}, hasAttribute(name) { return name === "data-focus" && this.focused; } };
  let focused, cancels = 0;
  const buttons = modes.map(sessionTab => ({
    dataset: { sessionTab },
    focus() { focused = this; },
    setAttribute(name, value) { this[name] = value; },
  }));
  bindSessionFilters(body, buttons, () => cancels++);
  return { body, buttons, focused: () => focused, cancels: () => cancels };
}

test("oracle: every session filter has one checked Tab stop and keyboard navigation wraps", () => {
  for (const [i, mode] of modes.entries()) {
    for (const [key, target] of [
      ["ArrowLeft", (i + 3) % 4], ["ArrowUp", (i + 3) % 4],
      ["ArrowRight", (i + 1) % 4], ["ArrowDown", (i + 1) % 4],
      ["Home", 0], ["End", 3],
    ]) {
      const { body, buttons, focused } = session();
      buttons[i].onclick();
      assert.equal(body.dataset.sessionTab ?? "all", mode);
      let prevented = false;
      buttons[i].onkeydown({ key, preventDefault() { prevented = true; } });
      assert.equal(prevented, true);
      assert.equal(body.dataset.sessionTab ?? "all", modes[target]);
      assert.equal(focused(), buttons[target]);
      for (const [j, button] of buttons.entries()) {
        assert.equal(button.tabIndex, j === target ? 0 : -1);
        assert.equal(button["aria-checked"], String(j === target));
      }
    }
  }
});

test("oracle: navigation shortcuts and Tab keep their browser behavior", () => {
  const { buttons, body } = session();
  for (const event of [{ key: "Tab" }, { key: "ArrowLeft", altKey: true }, { key: "Home", isComposing: true }]) {
    buttons[0].onkeydown({ ...event, preventDefault: () => assert.fail("unexpected shortcut interception") });
    assert.equal(body.dataset.sessionTab, undefined);
  }
});

test("oracle: Focus restores play controls without losing the filter and Options always blocks them", () => {
  for (const [i, mode] of modes.entries()) {
    const { body, buttons, cancels } = session();
    const hidesPad = mode === "saves" || mode === "share";
    buttons[i].onclick();
    assert.equal(cancels(), hidesPad ? 1 : 0);
    assert.equal(playControlsHidden(body), hidesPad);
    body.focused = true;
    assert.equal(playControlsHidden(body), false);
    body.focused = false;
    assert.equal(playControlsHidden(body), hidesPad);
    assert.equal(body.dataset.sessionTab ?? "all", mode);
    body.dataset.cabinet = "tools";
    assert.equal(playControlsHidden(body), true);
  }
});

test("oracle: session HTML and CSS agree with the player input state", () => {
  const html = readFileSync(new URL("../player/index.html", import.meta.url), "utf8");
  const css = readFileSync(new URL("../player/player.css", import.meta.url), "utf8");
  const source = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  assert.match(html, /id="session-tabs"[^>]*role="radiogroup"/);
  const filters = [...html.matchAll(/<button[^>]*role="radio"[^>]*data-session-tab="(\w+)"[^>]*>/g)];
  assert.deepEqual(filters.map(m => m[1]), modes);
  for (const [tag, mode] of filters) {
    assert.ok(tag.includes('aria-checked="' + (mode === "all") + '"'));
    assert.equal(tag.includes('tabindex="-1"'), mode !== "all");
  }
  assert.match(css, /\[data-focus\] #session-tabs\s*\{\s*display: none/);
  assert.match(css, /body:not\(\[data-focus\]\):is\(\[data-session-tab="saves"\], \[data-session-tab="share"\]\)\s+#controls\s+>\s+:is\(#keys, #line/);
  // Record every snapshot before suppressing input so a held reset does
  // not fire again when leaving Options.
  const poll = source.slice(source.indexOf("const edges = gamepadEdges("), source.indexOf("gamepadControls = { destroy()"));
  assert.match(poll, /held = edges\.held;[\s\S]*playControlsHidden\(document\.body\)[\s\S]*return;\s*for \(const token of edges\.pressed\) input\(token\)/);
});

test("deck edit mode suppresses play until the editor closes", () => {
  const { body } = session();
  body.dataset.editDeck = "true";
  assert.equal(playControlsHidden(body), true);
  delete body.dataset.editDeck;
  assert.equal(playControlsHidden(body), false);
});

test("floating deck controls remain reachable on rotation and invalid sizes", () => {
  for (const [w, h] of [[320,568], [568,320], [1024,768]]) {
    for (const size of [NaN, -1, 400]) {
      const box = deckBox({size, x: -1, y: 2}, w, h, true);
      assert.ok(box.size >= 76 && box.size <= 192);
      assert.equal(box.left, 8);
      assert.equal(box.top + box.size, h - 64);
    }
  }
});

test("oracle: one layout identity per arcade player, including analog flight controls", () => {
  const stick = (...classes) => deckControl({classList: {contains: name => classes.includes(name)}});
  assert.equal(stick("virtual-stick").key, "stick");
  assert.equal(stick("thumbstick").key, "stick");
  assert.equal(stick("virtual-stick", "arcade-stick").key, "stick");
  const pair = [1, 2].map(n => stick("virtual-stick", "arcade-stick", "arcade-stick-p" + n));
  assert.deepEqual(pair.map(x => x.key), ["stick:p1", "stick:p2"]);
  assert.notEqual(pair[0].label, pair[1].label);
});
