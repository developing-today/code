// Usage: node pkgs/id/apps/cryptogram/test-web.mjs after building the web target.
// Oracle: an independently typed quote table. Every seeded deal must encipher
// its quote letter for letter with a derangement, keep the quote and author out
// of the public records until the game is won, reject illegal commands without
// changing state, and survive a snapshot round trip after every accepted move.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");

const QUOTES = [
  ["KNOWLEDGE IS POWER.", "Francis Bacon"],
  ["WELL BEGUN IS HALF DONE.", "Aristotle"],
  ["BREVITY IS THE SOUL OF WIT.", "William Shakespeare"],
  ["ALL THAT GLITTERS IS NOT GOLD.", "William Shakespeare"],
  ["THE PEN IS MIGHTIER THAN THE SWORD.", "Edward Bulwer-Lytton"],
  ["FORTUNE FAVORS THE BOLD.", "Latin proverb"],
  ["A JOURNEY OF A THOUSAND MILES BEGINS WITH A SINGLE STEP.", "Laozi"],
  ["WHERE THERE IS A WILL, THERE IS A WAY.", "English proverb"],
  ["HOPE IS THE THING WITH FEATHERS.", "Emily Dickinson"],
  ["NO MAN EVER STEPS IN THE SAME RIVER TWICE.", "Heraclitus"],
  ["THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG.", "Typing pangram"],
  ["I THINK, THEREFORE I AM.", "Rene Descartes"],
];
const isLetter = ch => ch >= "A" && ch <= "Z";
const bytes = await readFile(new URL("./web/cryptogram-web.wasm", import.meta.url));

async function checkRoundTrip(game) {
  const saved = game.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 0n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved);
  assert.deepEqual(resumed.records(), game.records());
  assert.deepEqual(resumed.view(), game.view());
}

function assertHidden(game, text, author) {
  const raw = game.recordsRaw();
  assert.ok(!raw.includes(text), "records must not carry the quote");
  assert.ok(!raw.includes(author), "records must not carry the author");
  assert.ok(!JSON.stringify(game.view()).includes(author), "view must not show the author");
}

const ciphertexts = new Set();
let moves = 0;
for (let seed = 0n; seed < 24n; seed++) {
  const [text, author] = QUOTES[Number(seed % BigInt(QUOTES.length))];
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const start = game.records();
  assert.deepEqual(start, twin.records(), "same seed must deal the same puzzle");
  assert.equal(start.app_id, "cryptogram");
  assert.equal(start.won, false);
  assert.equal(start.author, "");
  assert.equal(start.ciphertext.length, text.length);
  ciphertexts.add(start.ciphertext);
  assertHidden(game, text, author);

  // The cipher is a consistent derangement of the quote's letters.
  const toPlain = new Map();
  const toCipher = new Map();
  for (let i = 0; i < text.length; i++) {
    const plain = text[i];
    const cipher = start.ciphertext[i];
    if (!isLetter(plain)) {
      assert.equal(cipher, plain, "punctuation and spaces stay in place");
      continue;
    }
    assert.ok(isLetter(cipher) && cipher !== plain, `${cipher} must stand for another letter`);
    assert.equal(toPlain.get(cipher) ?? plain, plain);
    assert.equal(toCipher.get(plain) ?? cipher, cipher);
    toPlain.set(cipher, plain);
    toCipher.set(plain, cipher);
  }
  assert.equal(start.total_letters, toPlain.size);
  assert.deepEqual(new Set(start.mapping.map(entry => entry.cipher)), new Set(toPlain.keys()));
  const counts = start.mapping.map(entry => entry.count);
  assert.deepEqual(counts, [...counts].sort((a, b) => b - a), "frequency hints are most frequent first");

  const letters = [...toPlain.keys()];
  const unused = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"].find(ch => !toPlain.has(ch));
  for (const bad of ["nonsense", "", `${letters[0]}=${letters[0]}`, `clear ${letters[0]}`,
    `${letters[0]}=7`, `map ${letters[0]}`, unused ? `${unused}=E` : "hint please"]) {
    const before = game.snapshot();
    game.update(1, bad);
    assert.equal(game.snapshot(), before, `illegal command changed state: ${bad}`);
  }

  // Two cipher letters read as one plain letter are flagged, then cleared.
  const wrong = [..."ZYXWV"].find(ch => ch !== letters[0] && ch !== letters[1] &&
    ch !== toPlain.get(letters[0]) && ch !== toPlain.get(letters[1]));
  game.update(1, `${letters[0]}=${wrong}`);
  game.update(1, `map ${letters[1].toLowerCase()} ${wrong.toLowerCase()}`);
  assert.deepEqual(game.records().conflicts, [wrong]);
  await checkRoundTrip(game);
  game.update(1, `${letters[1]}=.`);
  game.update(1, `clear ${letters[0]}`);
  assert.deepEqual(game.records().conflicts, []);
  assert.equal(game.records().mapped_letters, 0);
  moves += 4;

  // Every seed is solved by reading letters (hints are capped at 3 and
  // costed, so they can no longer solve a quote alone).
  for (const cipher of letters) {
    game.update(1, `${cipher}=${toPlain.get(cipher)}`);
    moves += 1;
    const now = game.records();
    if (!now.won) assertHidden(game, text, author);
    await checkRoundTrip(game);
  }
  const done = game.records();
  assert.equal(done.won, true, `seed ${seed} should be solved`);
  assert.equal(done.decoded, text);
  assert.equal(done.author, author);
  assert.equal(done.hints, 0);
  assert.equal(done.app_result.outcome, "won");
  const frozen = game.snapshot();
  game.update(1, "hint");
  game.update(1, `clear ${letters[0]}`);
  assert.equal(game.snapshot(), frozen, "a solved puzzle is final");

  game.update(1, "reset");
  assert.deepEqual(game.records(), start, "reset deals the same puzzle again");

  // Hint cap/debt survive reset; give up loses; next escalates the level.
  for (let i = 0; i < 5; i++) game.update(1, "hint");
  assert.equal(game.records().hints, 3, "hints are capped at 3");
  assert.equal(game.records().score, -225, "hint debt is shown mid-round");
  game.update(1, "reset junk");
  assert.equal(game.records().hints, 3, "reset junk must not reset");
  game.update(1, "reset");
  assert.equal(game.records().hints, 3, "reset does not refund hints");
  assert.equal(game.records().mapped_letters, 0);
  game.update(1, "give up");
  assert.equal(game.records().lost, true);
  assert.equal(game.records().app_result.outcome, "lost");
  assert.equal(game.records().grade, "F");
  game.update(1, "next");
  assert.equal(game.records().level, 2, "next escalates");
  assert.equal(game.records().hints, 0, "next starts a fresh hint allowance");
}
assert.ok(ciphertexts.size >= 20, "different seeds should encipher differently");
console.log(`Cryptogram web WASM verified 24 seeded deals, ${moves} moves and their snapshot round trips`);
