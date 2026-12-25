import assert from "node:assert/strict";
import { test } from "node:test";
import { clampTerminalPosition, declaredActions, deckPosition, defaultDeck, parseTerminalPosition, textBoxWanted } from "../player/default-controls.mjs";

test("an unadapted keyboard game gets nav, confirm, action and back buttons", () => {
  const deck = defaultDeck({ kind: "text", text: "A dark cave." });
  const keys = deck.keys.map(({ key }) => key);
  assert.deepEqual(keys.slice(0, 7), ["ArrowUp", "ArrowLeft", "ArrowDown", "ArrowRight", "Enter", " ", "Escape"]);
  assert.ok(deck.keys.every(({ label, name }) => label && name));
  assert.equal(deck.textBox, true);
  assert.equal(deck.terminal, true);
});

test("adapted, semantic and utility apps keep their own controls", () => {
  assert.equal(defaultDeck({ adapted: true }), null);
  assert.equal(defaultDeck({ kind: "semantic" }), null);
  assert.equal(defaultDeck({ utility: true }), null);
});

test("actions the game declares in its own text become buttons", () => {
  const text = "Type 'inv' to close. [R]etry the jump. Press F to fire. Enter \"roll\" to roll.";
  assert.deepEqual(declaredActions(text), [["inv", "inv"], ["roll", "roll"], ["r", "Retry"], ["f", "Fire"]]);
  const deck = defaultDeck({ text });
  assert.deepEqual(deck.declared, ["inv", "roll", "r", "f"]);
});

test("declared actions never duplicate the deck or run away", () => {
  const text = "Press Enter to confirm. Type 'enter' now. " + Array.from({ length: 20 }, (_, i) => `Type 'cmd${i}'`).join(" ");
  const actions = declaredActions(text);
  assert.ok(actions.length <= 8);
  assert.ok(!actions.some(([key]) => key.toLowerCase() === "enter"));
});

test("text-centric games auto-provide the text box beside the buttons", () => {
  const deck = defaultDeck({ kind: "text" });
  assert.equal(textBoxWanted({ kind: "text", deck }), true);
  assert.equal(textBoxWanted({ kind: "screen", text: "Type a command", deck }), true);
  assert.equal(textBoxWanted({ kind: "screen", text: "Score 10", deck }), false);
  assert.equal(textBoxWanted({ kind: "text", deck: null }), false);
});

test("deck position defaults to bottom and only top opts out", () => {
  assert.equal(deckPosition(null), "bottom");
  assert.equal(deckPosition("bottom"), "bottom");
  assert.equal(deckPosition("top"), "top");
  assert.equal(deckPosition("sideways"), "bottom");
});

test("terminal position is remembered and clamped on screen", () => {
  assert.deepEqual(parseTerminalPosition('{"x":40,"y":24}'), { x: 40, y: 24 });
  assert.equal(parseTerminalPosition("junk"), null);
  assert.equal(parseTerminalPosition('{"x":"left"}'), null);
  assert.deepEqual(clampTerminalPosition({ x: -50, y: 99999 }, { width: 800, height: 600 }), { x: 0, y: 552 });
  const home = clampTerminalPosition(null, { width: 800, height: 600 });
  assert.ok(home.x > 0 && home.y >= 0);
});
