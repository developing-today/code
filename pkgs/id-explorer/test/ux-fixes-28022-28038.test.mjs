import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { boroughPad, boroughTools } from "../player/borough.mjs";

const read = rel => readFileSync(new URL("../" + rel, import.meta.url), "utf8");

test("#28022: Basalt Borough collapses duplicate .district in Art mode, has Undo, and avoids blocking confirm()", () => {
  const player = read("player/player.mjs");
  const css = read("player/player.css");

  assert.equal(
    /confirm\(\s*"Start this district over/.test(player),
    false,
    "blocking window.confirm() must be removed for Basalt Borough retry"
  );
  assert.match(player, /boroughRetryArmed/);
  assert.match(player, /boroughUndo\.pop\(\)/);
  assert.match(
    css,
    /\[data-midway="basalt-borough"\] #surface:has\(\.atlas-art\) \.district:not\(:focus-within\)/
  );
  assert.ok(
    boroughPad.keys.some(([key, label]) => key === "undo" && label === "Undo"),
    "boroughPad must expose an Undo button"
  );

  // Oracle: boroughTools toggles disabled state of Undo based on canUndo.
  const undoBtn = { dataset: { key: "undo" }, hidden: false, disabled: false, classList: { toggle() {} } };
  const fakeKeys = { querySelectorAll: () => [undoBtn] };
  const state = { worker: { depth: 0, slot: 0 }, stage: 2, stair_01: "closed", stair_12: "closed", mines: [0, 0, 0], targets: [1, 1, 1], basalt_available: 0, clear: false };
  boroughTools(fakeKeys, state, false);
  assert.equal(undoBtn.disabled, true);
  boroughTools(fakeKeys, state, true);
  assert.equal(undoBtn.disabled, false);
});

test("#28023: Pacifism disables Pause/Step after game over and adds space in Text HUD title", () => {
  const player = read("player/player.mjs");
  const pacifismRoc = readFileSync(
    new URL("../../id/apps/pacifism/game/Game.roc", import.meta.url),
    "utf8"
  );

  assert.match(player, /const gameOver = \(id === "pacifism" \|\| id === "asteroids"\) && document\.body\.hasAttribute\("data-flight-over"\);/);
  assert.match(player, /\$\("pause"\)\.disabled = gameOver;/);
  assert.match(player, /\$\("pause"\)\.textContent = gameOver \? "Game over"/);
  // Both Endless (W…) and Quarter (Q…) HUDs keep a space between the title and score.
  assert.match(pacifismRoc, /hud = if model\.format == "endless" \{[\s\S]*?"W\$\{[^"]*\} \$\{title\} \$\{model\.score\.to_str\(\)\}/);
  assert.match(pacifismRoc, /"Q\$\{[^"]*\} \$\{title\} \$\{model\.score\.to_str\(\)\}/);
});

test("#28027: Connect Four uses 1-7 single-row labels, browser playhouse hint drops terminal B auto, and Chess clarifies 2P toggle", () => {
  const player = read("player/player.mjs");
  const css = read("player/player.css");
  const boards = read("player/boards.mjs");

  assert.match(player, /"connect-four":\[\.\.\."0123456"\]/);
  assert.match(player, /"connect-four":\[\.\.\."1234567"\]/);
  assert.match(player, /"Column " \+ \(Number\(key\) \+ 1\)/);
  assert.match(css, /\[data-midway="connect-four"\] #keys[\s\S]{0,80}repeat\(7,\s*minmax\(0,\s*1fr\)\)/);
  assert.equal(
    player.includes("B auto is for practice in the terminal."),
    false,
    "browser playhouse hint must not leak terminal-only B auto copy"
  );
  assert.match(boards, /Play both sides \(2P\)/);
  assert.match(boards, /"Open"/);
});

test("#28038: Pages Public empty state, Garden Bee trails spacing, Haven CLS guard, and Crew Calls grid balance", () => {
  const pages = read("pages/app.mjs");
  const garden = read("player/club/garden.mjs");
  const havenCss = read("haven/style.css");
  const crewHtml = read("crew/index.html");

  assert.match(pages, /filter === "public" \? "No public pages yet\."/);
  assert.match(garden, /caption\.append\(heading," ",fraction,hint\);/);
  assert.match(havenCss, /#dock #community\s*\{[\s\S]{0,60}min-height:/);

  const rightStack = crewHtml.slice(crewHtml.indexOf('<form class="card" id="respond"'));
  assert.match(rightStack, /id="results"/);
  assert.match(rightStack, /id="count"/);
});
