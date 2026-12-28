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

// Source-revision oracle: each linked card keeps exact identity, reference-only exports omit quote plaintext, and retained-copy text is present only under its explicit mode.
const quote = "the orchard ledger records spring grafts";
const relation = (revisionId) => ({
  format: "id.study-source-relation.v1",
  citation_format: "id.atlas-quote.v1",
  source: { source_id: "note-a", revision_id: revisionId },
  provenance_id: `pub-${revisionId}`,
  sha256: "a".repeat(64),
  selector: { type: "TextQuoteSelector", exact_sha256: "b".repeat(64) },
});
const linkedDeck = {
  v: 2,
  cards: [
    { id: "ref", front: "What grew in spring?", answer_mode: "reference-only", source_relation: relation("r1") },
    { id: "copy", front: "What grew in spring?", answer_mode: "retained-copy", back: quote, source_relation: relation("r2") },
  ],
};
const linkedBrowser = await WebWasmApp.instantiate(wasm, 0n);
linkedBrowser.update(1, JSON.stringify({ kind: "submit", action_id: "import_deck", values: { deck: JSON.stringify(linkedDeck) } }));
const browserLinkedDeck = JSON.parse(linkedBrowser.records().deck_export);
check(
  JSON.stringify(browserLinkedDeck) === JSON.stringify(linkedDeck),
  "browser round-trips exact source revisions and both explicit answer modes",
);
check(
  !JSON.stringify(browserLinkedDeck.cards[0]).includes(quote) && !("back" in browserLinkedDeck.cards[0]),
  "reference-only browser export contains no quoted answer plaintext",
);
check(
  browserLinkedDeck.cards[1].answer_mode === "retained-copy" && browserLinkedDeck.cards[1].back === quote,
  "retained-copy browser export contains answer text only in the explicit copy mode",
);
check(
  browserLinkedDeck.cards[0].source_relation.source.revision_id !== browserLinkedDeck.cards[1].source_relation.source.revision_id,
  "identical prompts remain attached to distinct immutable source revisions",
);
check(!("grant" in browserLinkedDeck.cards[0].source_relation), "a source relation contains no permission or authority field");
const defaultReference = await WebWasmApp.instantiate(wasm, 0n);
const defaultReferenceDeck = { v: 2, cards: [{ id: "default", front: "Question", source_relation: relation("r3") }] };
defaultReference.update(1, JSON.stringify({ kind: "submit", action_id: "import_deck", values: { deck: JSON.stringify(defaultReferenceDeck) } }));
check(
  JSON.parse(defaultReference.records().deck_export).cards[0].answer_mode === "reference-only",
  "a linked card without an answer mode defaults to reference-only on export",
);

const linkedTerminal = runTerminal(`import ${JSON.stringify(linkedDeck)}\ndeck\nquit\n`);
const linkedTerminalLine = linkedTerminal.split("\n").find((line) => line.includes("DECK_JSON "));
if (!linkedTerminalLine) fail("terminal host did not expose the linked deck export");
const terminalLinkedDeck = JSON.parse(linkedTerminalLine.slice(linkedTerminalLine.indexOf("DECK_JSON ") + 10));
check(JSON.stringify(terminalLinkedDeck) === JSON.stringify(linkedDeck), "terminal round-trips the same strict source-linked deck fixture");

// Availability oracle: a legacy flag cannot reveal an unloaded answer,
// and failed attempts must preserve an existing grade and the question.
const referenceReview = { card_id: "default", box: 2, due_day: 3, interval: 2 };
const history = { v: 1, day: 3, reviews: [referenceReview] };
defaultReference.update(1, "restore " + JSON.stringify(history));
const referenceBefore = defaultReference.records();
check(referenceBefore.box === 2 && referenceBefore.due_day === 3, "reference fixture has a due grade");
// The snapshot is the JSON state, then a #status line that keeps the message.
const stale = JSON.parse(defaultReference.snapshot().split("\n#status ")[0]);
stale.revealed = true;
const resumed = await WebWasmApp.instantiate(wasm, 0n);
resumed.restore(JSON.stringify(stale));
check(!resumed.records().revealed && resumed.view().includes("Source unavailable"), "restart hides the unavailable source");
for (const action of ["remember", "show", "miss", "reveal", "next"]) {
  resumed.update(1, action);
  const current = resumed.records();
  check(
    current.last_msg === "ERR source_unavailable" && current.revealed === false && current.answer === "" &&
      current.front === "Question" && current.progress_export === referenceBefore.progress_export &&
      current.deck_export === referenceBefore.deck_export,
    "offline reference preserves the deck and private schedule on " + action,
  );
}
const blockedOutput = runTerminal([
  "import " + JSON.stringify(defaultReferenceDeck), "restore " + JSON.stringify(history),
  "show", "remember", "reveal", "miss", "next", "progress", "quit", "",
].join("\n"));
check(
  blockedOutput.includes("Source unavailable") && !blockedOutput.includes("ANSWER_REVEALED") &&
    blockedOutput.includes("ERR source_unavailable") &&
    blockedOutput.includes("PROGRESS_JSON " + referenceBefore.progress_export),
  "terminal refuses empty answer review and preserves the same progress",
);

// Mixed-deck oracle: a blocked prompt cannot starve a due saved copy.
check(linkedBrowser.records().card_id === "ref", "import starts on the first due reference");
linkedBrowser.update(1, JSON.stringify({ action_id: "show" }));
check(linkedBrowser.records().last_msg === "ERR source_unavailable", "semantic reveal also refuses an unloaded reference");
linkedBrowser.update(1, "next");
linkedBrowser.update(1, "show");
check(linkedBrowser.records().card_id === "copy" && linkedBrowser.records().answer === quote, "next finds the saved answer");
linkedBrowser.update(1, "remember");
linkedBrowser.update(1, "next");
const remaining = linkedBrowser.records();
const savedReviews = JSON.parse(remaining.progress_export).reviews;
check(
  remaining.card_id === "ref" && remaining.due_today === 1 && remaining.last_msg === "ERR source_unavailable" &&
    savedReviews.length === 1 && savedReviews[0].card_id === "copy" && savedReviews[0].box === 1,
  "only the saved answer is graded when the reference remains due",
);
const mixedOutput = runTerminal("import " + JSON.stringify(linkedDeck) + "\nnext\nshow\nremember\nnext\nprogress\nquit\n");
check(
  mixedOutput.includes("BACK: " + quote) && mixedOutput.includes("PROGRESS_JSON " + remaining.progress_export),
  "terminal reviews the saved copy with identical mixed-deck progress",
);

// Capacity oracle: skip one blocked card and 98 future reviews to reach
// the final due answer. An extra card cannot partially replace this deck.
const boundary = await WebWasmApp.instantiate(wasm, 0n);
const copies = Array.from({ length: 99 }, (_, i) => ({
  id: "c" + i, front: "Q", back: "A", answer_mode: "retained-copy",
}));
const fullDeck = { v: 2, cards: [...defaultReferenceDeck.cards, ...copies] };
boundary.update(1, "import " + JSON.stringify(fullDeck));
boundary.update(1, "restore " + JSON.stringify({
  v: 1, day: 0, reviews: copies.slice(0, 98).map(({ id }) => ({ card_id: id, box: 1, due_day: 1, interval: 1 })),
}));
boundary.update(1, "next");
const atLimit = boundary.records();
check(atLimit.cards === 100 && atLimit.card_id === "c98" && atLimit.due_today === 2, "next reaches the last slot of a full deck");
fullDeck.cards.push({ ...copies[0], id: "overflow" });
boundary.update(1, "import " + JSON.stringify(fullDeck));
check(
  boundary.records().last_msg === "ERR import_deck_limit" &&
    boundary.records().deck_export === atLimit.deck_export && boundary.records().progress_export === atLimit.progress_export,
  "101 cards are rejected atomically",
);

for (const invalidCard of [
  { ...linkedDeck.cards[0], unexpected: true },
  { ...linkedDeck.cards[0], source_relation: { ...relation("r1"), grant: "not authority" } },
  { ...linkedDeck.cards[0], answer_mode: "reference-only", back: quote },
]) {
  const invalid = { ...linkedDeck, cards: [invalidCard] };
  const rejected = await WebWasmApp.instantiate(wasm, 0n);
  rejected.update(1, JSON.stringify({ kind: "submit", action_id: "import_deck", values: { deck: JSON.stringify(invalid) } }));
  check(JSON.parse(rejected.records().deck_export).cards.length === 0, "strict source-linked schema rejects malformed and extra fields atomically");
}

console.log("study verify: compiled browser and terminal hosts passed deck, source-revision, and progress parity");
