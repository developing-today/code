// Real host oracle: drive the standalone terminal executable and the same
// WebAssembly runtime that the browser launcher loads. No simulated scheduler.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { WebWasmApp } from "../../../examples/roc-web-wasm/web/runtime.mjs";

const nativeBinary = fileURLToPath(new URL("../stdio/study-stdio", import.meta.url));
const webBytes = await readFile(new URL("../web/study-web.wasm", import.meta.url));
function terminal(commands) {
  const result = spawnSync(nativeBinary, [], { input: commands.join("\n") + "\n", encoding: "utf8" });
  if (result.error) throw result.error;
  assert.equal(result.status, 0, result.stderr);
  return result.stdout;
}
async function web(commands) {
  const app = await WebWasmApp.instantiate(webBytes, 0n);
  for (const command of commands) app.update(1, command);
  return app;
}

// NIST's SI-prefix definitions supply a useful two-card deck: milli = 10^-3,
// micro = 10^-6. The distinct literal answers also detect an early reveal.
const create = [
  "add Prefix for 10^-3? | milli · 0.001",
  "add Convert 3 µm to metres | 0.000003 m",
];
function jsonValues(s) {
  const result = [];
  for (const line of s.split(/\r?\n/)) {
    const first = line.indexOf("{");
    if (first < 0) continue;
    try { result.push(JSON.parse(line.slice(first))); } catch { /* other host text */ }
  }
  return result;
}
function documentFrom(text, key) {
  const decoded = jsonValues(text);
  function collect(value) {
    if (typeof value === "string") return jsonValues(value).flatMap(collect);
    if (!value || typeof value !== "object") return [];
    if (Array.isArray(value[key])) return [value];
    return Object.values(value).flatMap(collect);
  }
  const found = decoded.flatMap(collect).at(-1);
  assert.ok(found, `No copyable ${key} document in host output: ${text.slice(-500)}`);
  return found;
}
const publicDoc = (text) => documentFrom(text, "cards");
const privateDoc = (text) => documentFrom(text, "reviews");

const deck = publicDoc(terminal([...create, "deck"]));
const deckLine = JSON.stringify(deck);
assert.equal(deck.cards.length, 2);
assert.equal(deck.cards[1].back, "0.000003 m");
assert.deepEqual(Object.keys(deck.cards[0]).sort(), ["back", "front", "id"]);
const converter = fileURLToPath(new URL("../tools/anki_text.py", import.meta.url));
const anki = spawnSync("python3", [converter], { input: deckLine, encoding: "utf8" });
assert.equal(anki.status, 0, anki.stderr);
assert.ok(anki.stdout.includes('"Convert 3 µm to metres"\t"0.000003 m"'), "Anki export lost Unicode text");
const reader = await web(["import " + deckLine, "next"]);
const promptView = reader.view();
assert.ok(promptView.includes("Prefix for 10^-3?"));
assert.ok(!promptView.includes("milli · 0.001"), "revealed the answer before the learner asked");
reader.update(1, "show");
assert.ok(reader.view().includes("milli · 0.001"));
reader.update(1, "remember");
reader.update(1, "next");
reader.update(1, "show");
reader.update(1, "miss");
reader.update(1, "progress");
const progress = privateDoc(reader.view());
const progressLine = JSON.stringify(progress);
const byCard = new Map(progress.reviews.map((r) => [r.card_id, r]));
assert.equal(byCard.get(deck.cards[0].id).box, 1);
assert.equal(byCard.get(deck.cards[0].id).due_day, 1);
assert.equal(byCard.get(deck.cards[1].id).box, 0);
assert.equal(byCard.get(deck.cards[1].id).due_day, 1);
assert.equal(progress.reviews.length, 2);
assert.ok(!progressLine.includes("milli") && !progressLine.includes("0.000003"), "personal snapshot copied deck content");
reader.update(1, "deck");
assert.deepEqual(publicDoc(reader.view()), deck, "review history altered the exported deck");

const fresh = privateDoc(terminal(["import " + deckLine, "progress"]));
assert.notDeepEqual(fresh, progress, "deck import transferred a learner's history");
const resume = ["import " + deckLine, "restore " + progressLine];
assert.deepEqual(privateDoc(terminal([...resume, "progress"])), progress, "personal progress did not transfer back to terminal");
const restored = await web(resume);
const nativeState = restored.snapshot();
const reopened = await web([]);
reopened.restore(nativeState);
reopened.update(1, "deck");
assert.deepEqual(publicDoc(reopened.view()), deck, "runtime restore silently dropped the deck");
reopened.update(1, "progress");
assert.deepEqual(privateDoc(reopened.view()), progress, "wasm runtime snapshot did not resume the same session");

for (const cmd of ["day 1", "next", "show", "remember", "day 0", "progress"]) reopened.update(1, cmd);
const later = privateDoc(reopened.view());
assert.equal(later.day, 1, "study day moved backward");
const again = later.reviews.find((r) => r.card_id === deck.cards[0].id);
assert.equal(again.box, 2);
assert.equal(again.due_day, 3, "second successful recall should be due two days later");

// Corrupt only the final element so a partially applied replacement is observable.
const bad = structuredClone(deck);
bad.cards.at(-1).back = null;
reader.update(1, "import " + JSON.stringify(bad));
reader.update(1, "deck");
assert.deepEqual(publicDoc(reader.view()), deck, "malformed final card destroyed or partially replaced the deck");
reader.update(1, "progress");
assert.deepEqual(privateDoc(reader.view()), progress, "failed deck import reset review progress");
console.log("Study Cards: native deck → web review → private progress → native resume; malformed import leaves deck and history intact.");

// A future card cannot be graded early through the terminal command surface.
const early = privateDoc(terminal([...resume, "show", "remember", "progress"]));
assert.deepEqual(early, progress);
const unknown = structuredClone(progress);
unknown.reviews[0].card_id = "absent-card";
assert.deepEqual(privateDoc(terminal([...resume, "restore " + JSON.stringify(unknown), "progress"])), progress);

// Refuse a well-formed deck that cannot fit the shared JSON transport before
// replacing an existing, exportable deck.
const oversized = { v: 1, cards: Array.from({ length: 17 }, (_, i) => ({
  id: "size-" + i, front: "p".repeat(1500), back: "a".repeat(1500),
})) };
const large = await web(["import " + deckLine, "import " + JSON.stringify(oversized), "deck"]);
assert.deepEqual(publicDoc(large.view()), deck);
