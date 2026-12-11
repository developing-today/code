#!/usr/bin/env node
// End-to-end parity verifier for the compiled Study Cards browser and terminal hosts.

if (process.argv.length !== 2) {
  console.error("usage: node verify.test.mjs");
  process.exit(2);
}

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const fail = (message) => {
  console.error(`study verify FAIL: ${message}`);
  process.exit(1);
};
const check = (condition, message) => {
  if (!condition) fail(message);
  console.log(`ok ${message}`);
};
const artifact = (path) => {
  if (!existsSync(path)) fail(`missing compiled artifact ${path}; run bash verify.sh`);
  return path;
};

const { WebWasmApp, parseView } = await import(
  join(here, "..", "..", "examples", "roc-web-wasm", "web", "runtime.mjs")
);
const wasmPath = artifact(join(here, "web", "study-web.wasm"));
const terminalPath = artifact(join(here, "stdio", "study-stdio"));
const wasm = readFileSync(wasmPath);
const browser = await WebWasmApp.instantiate(wasm, 0n);
check(browser.abiVersion() === 1, "compiled browser module reports ABI version 1");
check(parseView(browser.view()).kind === "semantic", "browser host renders Semantic JSON");
check(browser.view().includes("add_card"), "browser view provides the card creation form");
check(browser.view().includes("import_deck"), "browser view provides the deck import form");
check(browser.view().includes("restore_progress"), "browser view provides the private progress restore form");
browser.update(1, JSON.stringify({
  kind: "submit",
  action_id: "add_card",
  values: { front: "こんにちは", back: "hello" },
}));

const studySequence = (app) => {
  app.update(1, "show");
  app.update(1, "miss");
  app.update(1, "day 1");
  app.update(1, "next");
  app.update(1, "show");
  app.update(1, "remember");
};
studySequence(browser);
const browserState = browser.records();
check(
  browserState.day === 1 && browserState.front === "こんにちは" && browserState.box === 1 && browserState.due_day === 2,
  `browser miss/recall flow records the same day and due date: ${JSON.stringify(browserState)}`,
);
const appSnapshot = browser.snapshot();
const restoredApp = await WebWasmApp.instantiate(wasm, 0n);
restoredApp.restore(appSnapshot);
check(
  ["front", "revealed", "box", "day", "due_day", "deck_export", "progress_export"].every(
    (key) => restoredApp.records()[key] === browserState[key],
  ),
  "browser host snapshot restores deck and progress together",
);
const deck = JSON.parse(browserState.deck_export);
const progress = JSON.parse(browserState.progress_export);
check(deck.cards.length === 1 && deck.cards[0].front === "こんにちは" && !("reviews" in deck), "portable deck contains card text without grades or due dates");
check(progress.day === 1 && progress.reviews[0].box === 1 && progress.reviews[0].due_day === 2, "private progress contains the separate schedule state");

const restoredBrowser = await WebWasmApp.instantiate(wasm, 0n);
restoredBrowser.update(1, JSON.stringify({
  kind: "submit",
  action_id: "import_deck",
  values: { deck: JSON.stringify(deck) },
}));
restoredBrowser.update(1, JSON.stringify({
  kind: "submit",
  action_id: "restore_progress",
  values: { progress: JSON.stringify(progress) },
}));
const restoredState = restoredBrowser.records();
check(
  restoredState.front === "こんにちは" && restoredState.day === 1 && restoredState.box === 1 && restoredState.due_day === 2,
  "browser restores portable deck and private progress independently",
);

const runTerminal = (input) => {
  const result = spawnSync(terminalPath, [], { input, encoding: "utf8", timeout: 20000 });
  check(result.status === 0, `compiled terminal host exits 0 (status=${result.status}, stderr=${result.stderr})`);
  check(!result.stdout.includes("\u001b"), "terminal output contains no escape bytes");
  return result.stdout;
};
const terminalOutput = runTerminal("add こんにちは | hello\nshow\nmiss\nday 1\nnext\nshow\nremember\ndeck\nprogress\nquit\n");
check(terminalOutput.includes("FRONT: こんにちは"), "terminal host preserves non-ASCII card text");
check(terminalOutput.includes("BOX: 1 DUE: 2"), "terminal host shows the same box and next review day as browser");
const deckLine = terminalOutput.split("\n").find((line) => line.includes("DECK_JSON "));
const progressLine = terminalOutput.split("\n").find((line) => line.includes("PROGRESS_JSON "));
if (!deckLine || !progressLine) fail("terminal host did not expose both exchange documents");
const terminalDeck = JSON.parse(deckLine.slice(deckLine.indexOf("DECK_JSON ") + 10));
const terminalProgress = JSON.parse(progressLine.slice(progressLine.indexOf("PROGRESS_JSON ") + 14));
check(JSON.stringify(terminalDeck) === JSON.stringify(deck), "terminal deck export matches browser deck export");
check(JSON.stringify(terminalProgress) === JSON.stringify(progress), "terminal progress export matches browser progress export");

const roundTrip = runTerminal(`import ${JSON.stringify(terminalDeck)}\nrestore ${JSON.stringify(terminalProgress)}\nstatus\nquit\n`);
check(roundTrip.includes("FRONT: こんにちは"), "terminal restores the exchanged deck");
check(roundTrip.includes("BOX: 1 DUE: 2"), "terminal restores personal progress without altering the deck");

console.log("study verify: compiled browser and terminal hosts passed deck, miss, recall, and restore parity");
