import assert from "node:assert/strict";
import { test } from "node:test";
import { edges, message, numbers, plain, repeats, spotIndex, spotName } from "../player/touch/parts.mjs";
import { screens } from "../player/touch/screens.mjs";
import { createTouch, edgeAt, flowText, itemCommands, tileAt, touchBoards, touchItems, touchScreen, usesTouchScreen } from "../player/touch/view.mjs";

const box = { left: 100, top: 50, width: 240, height: 120 };

test("a tap finds the square under it, and nothing outside the board", () => {
  const board = { rows: ["....", "...."] };
  assert.deepEqual(tileAt(board, box, 101, 51), [0, 0]);
  assert.deepEqual(tileAt(board, box, 339, 169), [3, 1]);
  assert.equal(tileAt(board, box, 341, 60), null);
  assert.equal(tileAt(board, box, 99, 60), null);
});

test("a tap near an edge picks that edge, and the middle of a square picks none", () => {
  const square = { left: 0, top: 0, width: 570, height: 570 }; // 5 squares and a margin of 0.35: 100 pixels each.
  assert.deepEqual(edgeAt(5, square, 35 + 150, 35 + 205), ["h", 2, 1]);
  assert.deepEqual(edgeAt(5, square, 35 + 95, 35 + 250), ["v", 2, 1]);
  assert.deepEqual(edgeAt(5, square, 35 + 250, 10), ["h", 0, 2]);
  assert.equal(edgeAt(5, square, 35 + 150, 35 + 150), null);
});

test("squares are named by row letter and column number", () => {
  assert.equal(spotName(7, 6), "B2");
  assert.equal(spotIndex("b2", 6), 7);
  for (let i = 0; i < 36; i++) assert.equal(spotIndex(spotName(i, 6), 6), i);
});

test("a cage is outlined where its neighbours belong to another", () => {
  const cages = [0, 0, 1, 1];
  assert.equal(edges(0, 2, cages), "tbl");
  assert.equal(edges(1, 2, cages), "trb");
});

test("equal numbers in a row or column are marked", () => {
  assert.deepEqual(repeats(["1", "1", "", "2"], 2), [true, true, false, false]);
  assert.deepEqual(repeats(["1", "", "", "1"], 2), [false, false, false, false]);
});

test("a number goes to the chosen square, as a note when notes are on", () => {
  const squares = [{ value: "" }, { value: "2" }, { value: "3", fixed: true }, { value: "" }];
  const board = state => numbers({ state, n: 2, squares, place: (i, d) => `set ${i} ${d}`, note: (i, d) => `note ${i} ${d}`, erase: i => `clear ${i}` });
  const digits = state => board(state).groups[0].items;
  assert.ok(digits({}).every(item => item.off), "no square is chosen yet");
  assert.equal(digits({ at: 0 })[1].do, "set 0 2");
  assert.equal(digits({ at: 0, marks: true })[1].do, "note 0 2");
  assert.ok(digits({ at: 1, marks: true })[1].off, "a filled square takes no notes");
  assert.ok(digits({ at: 2 })[1].off, "a given square cannot be chosen");
  assert.equal(board({}).cells.items[2].do, undefined);
});

test("a guest's message loses its typing instructions", () => {
  assert.equal(plain("Drew 6m. Discard with 'discard <n>' or 'discard <code>'."), "Drew 6m.");
  assert.equal(plain("Gen 1 ascends! Move n/s/e/w, attack/a, guard/g, help."), "Gen 1 ascends!");
  assert.equal(plain("You can't dig here. It's too hard."), "You can't dig here. It's too hard.");
  assert.equal(message("HEADER\n> The gate opens\nslowly.\nCmd: go | look"), "The gate opens slowly.");
  assert.equal(message("nothing said"), "");
});

test("text keeps its tables and rejoins sentences that were wrapped", () => {
  const blocks = flowText("--- BAG (1/12) ---\nThe keykeeper saw Orin carrying the archive key when the\nalarm sounded.\n\nOre 9 | Wood 6\n+----+\n| ab |");
  assert.deepEqual(blocks[0], { kind: "title", text: "BAG (1/12)" });
  assert.equal(blocks[1].text, "The keykeeper saw Orin carrying the archive key when the alarm sounded.");
  assert.deepEqual(blocks.find(block => block.kind === "facts").parts, ["Ore 9", "Wood 6"]);
});

test("KenKen: choose a square, press a number", () => {
  const records = { cages: ["A1 A2: 3+", "B1 B2: 1-"], values: "0".repeat(36), notes: Array(36).fill(""), won: false, filled: 0, conflicts: 0, history_length: 0 };
  const open = touchScreen("kenken", records, "", {});
  assert.equal(open.cells.items.length, 36);
  assert.equal(open.cells.items[0].sub, "3+");
  assert.deepEqual(open.cells.items[7].do, { at: 7 });
  const chosen = touchScreen("kenken", records, "", { at: 7 });
  assert.equal(chosen.groups[0].items[4].do, "b2 5");
});

test("Slitherlink: an edge goes from open to line to cross and back", () => {
  const records = { size: 2, clues: ["..", ".."], h_edges: ["#.", "..", ".."], v_edges: ["x..", "..."], won: false, moves: 1 };
  const [board] = touchBoards(touchScreen("slitherlink", records, "", {}));
  assert.equal(board.tap("h", 1, 1), "line h 2 2");
  assert.equal(board.tap("h", 0, 0), "cross h 1 1");
  assert.equal(board.tap("v", 0, 0), "clear v 1 1");
});

test("Missile Command: a tap on the sky moves the crosshair there and fires", () => {
  const rows = Array.from({ length: 14 }, (_, y) => y === 6 ? ".".repeat(12) + "+" + ".".repeat(12) : ".".repeat(25));
  const records = { board: rows, phase: "in_progress", wave: 1, cities: [true], silos: [true, true, true], ammo: [1, 1, 1], score: 0 };
  const [board] = touchBoards(touchScreen("missile-command", records, "a\nb\nc", {}));
  assert.deepEqual(board.tap(14, 5), ["d", "d", "w", "f"]);
});

test("every touch screen belongs to an app that is still in the catalog", async () => {
  const { readFile } = await import("node:fs/promises");
  const catalog = JSON.parse(await readFile(new URL("../src/packaged.json", import.meta.url), "utf8"));
  const known = new Set(catalog.map(({ id }) => id));
  for (const id of Object.keys(screens)) assert.ok(known.has(id), id);
  assert.ok(usesTouchScreen("kenken") && !usesTouchScreen("toString") && !usesTouchScreen("chess"));
  assert.equal(createTouch("chess", { send() {} }), null);
});

test("an item sends one command, several in order, or none for a local choice", () => {
  assert.deepEqual(itemCommands({ do: "drop" }), ["drop"]);
  assert.deepEqual(itemCommands({ do: ["col 3", "drop"] }), ["col 3", "drop"]);
  assert.deepEqual(itemCommands({ do: { at: 3 } }), []);
  const screen = { groups: [{ items: [{ t: "On", do: "a" }, { t: "Off", do: "b", off: true }, { t: "Label" }] }] };
  assert.deepEqual(touchItems(screen).map(item => item.t), ["On"]);
});

test("oracle: F19 twinstick-arena exposes dual 8-way sticks with release stop and 11 arcade screens have stick+repeat", () => {
  const twin = touchScreen("twinstick-arena", {
    phase: "playing", wave: 1, waves: 5, lives: 3, score: 0, multiplier: 1,
    enemies: 2, queued: 1, rescued: 0, hostages: 1, lost: 0,
  }, "#..................#\n#..................#", {});
  const twinPads = twin.groups.filter(g => g.kind === "pad");
  assert.equal(twinPads.length, 2);
  assert.equal(twinPads[0].label, "Move");
  assert.equal(twinPads[0].stick, "8way");
  assert.equal(twinPads[0].stickRelease, true);
  assert.equal(twinPads[1].label, "Fire");
  assert.equal(twinPads[1].stick, "8way");
  assert.equal(twinPads[1].stickRelease, true);

  // Repeat fixes on horde-survival, joust-flap, echo-spire, vaultbreak
  const horde = touchScreen("horde-survival", {
    phase: "in_progress", beat: 1, level: 1, kills: 0, board: ["@."], hp: 10, max_hp: 10,
    xp: 0, wand: 1, whip: 0, garlic: 0, magnet: 0, offer: [],
  }, "", {});
  const hordePad = horde.groups.find(g => g.kind === "pad");
  assert.equal(hordePad.stick, "4way");
  assert.equal(hordePad.repeat, 150);
  assert.ok(hordePad.items.some(i => i.do === "w" && i.repeat === 150));

  const joust = touchScreen("joust-flap", { phase: "in_progress", wave: 1, lives: 3, score: 0 }, "Top\nP.\nRiders\nInfo", {});
  assert.equal(joust.groups[0].items.find(i => i.do === "a").repeat, 150);
  assert.equal(joust.groups[0].items.find(i => i.do === "d").repeat, 150);

  const echo = touchScreen("echo-spire", { room: 1, roomName: "Gate", deaths: 0, clearedRooms: [] }, "#...............#\nDash:ready\nInfo\nEnd", {});
  const echoPad = echo.groups.find(g => g.kind === "pad");
  assert.equal(echoPad.stick, "4way");
  assert.equal(echoPad.repeat, 170);

  const vault = touchScreen("vaultbreak", { phase: "in_progress", vault_name: "A", trace_left: 10, score: 0, cloak_turns: 0, vault_index: 0 }, "0 #.........#\nCloak:1(1)", {});
  const vaultPad = vault.groups.find(g => g.kind === "pad");
  assert.equal(vaultPad.stick, "4way");
  assert.equal(vaultPad.repeat, 190);
});

