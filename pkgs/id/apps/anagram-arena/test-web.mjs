// Usage: node pkgs/id/apps/anagram-arena/test-web.mjs after building the web target.
// Oracle: a twin game that gives up at once reveals the rack's word list; the
// test checks that list against the rack independently, then plays the real
// game to a win (even seeds) or a loss (odd seeds). The word list must stay out
// of the public records until the round is over, illegal input must not change
// gameplay state (only the explanatory ERROR:/NOTICE: line), Buttons labels
// are verbatim commands, reset rotates to a fresh rack for +1 debt instead of
// replaying the revealed list, and every accepted move must survive a
// snapshot round trip.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");

const POINTS = { 3: 1, 4: 2, 5: 3, 6: 5, 7: 8 };
const TURNS = 20;
const TARGET = 24;
const bytes = await readFile(new URL("./web/anagram-arena-web.wasm", import.meta.url));

const letterCounts = word => {
  const counts = new Map();
  for (const ch of word) counts.set(ch, (counts.get(ch) ?? 0) + 1);
  return counts;
};
const buildable = (rack, word) => {
  const have = letterCounts(rack);
  return [...letterCounts(word)].every(([ch, n]) => (have.get(ch) ?? 0) >= n);
};

// Gameplay state = snapshot minus the notice line, which rejected inputs
// legitimately rewrite to explain themselves.
const gameplayState = game => {
  const state = JSON.parse(game.snapshot());
  delete state.notice;
  return state;
};

async function checkRoundTrip(game) {
  const saved = game.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 0n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved);
  assert.deepEqual(resumed.records(), game.records());
  assert.deepEqual(resumed.view(), game.view());
}

function assertHidden(record, words) {
  assert.equal(record.best_word, "");
  assert.deepEqual(record.missed_words, []);
  const shown = new Set([...record.found, ...record.misses]);
  for (const word of words) {
    if (!record.found.includes(word)) assert.ok(!shown.has(word), `${word} leaked before the end`);
  }
}

const racks = new Set();
let moves = 0;
for (let seed = 0n; seed < 16n; seed++) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const start = game.records();
  assert.deepEqual(start, twin.records(), "same seed must deal the same rack");
  assert.equal(start.app_id, "anagram-arena");
  assert.equal(start.rack.length, 7);
  assert.equal(start.turns_left, TURNS);
  assert.equal(start.target, TARGET);
  assert.equal(start.level, 1);
  assert.equal(start.debt, 0);
  assert.equal(start.net_score, 0);
  assert.ok(game.view().includes("Buttons: [hint] [shuffle] [giveup] [reset] [help]"));
  assert.ok(!game.view().includes("[next]"), "next is not offered before it unlocks");

  twin.update(1, "giveup");
  const revealed = twin.records();
  const words = revealed.missed_words;
  assert.equal(revealed.over, true);
  assert.equal(revealed.won, false);
  assert.equal(words.length, start.words_total);
  assert.equal(revealed.best_word.length, 7);
  assert.ok(buildable(start.rack, revealed.best_word) && buildable(revealed.best_word, start.rack));
  assert.ok(words.includes(revealed.best_word));
  assert.equal(new Set(words).size, words.length, "the word list has no repeats");
  for (const word of words) {
    assert.match(word, /^[A-Z]{3,7}$/);
    assert.ok(buildable(start.rack, word), `${word} must be built from ${start.rack}`);
  }
  racks.add(revealed.best_word);
  assertHidden(start, words);

  for (const bad of ["", "nonsense", "QQQ", "ab", `${start.rack}${start.rack[0]}`, "guess two words", "giveup now"]) {
    const before = gameplayState(game);
    game.update(1, bad);
    assert.deepEqual(gameplayState(game), before, `illegal command changed gameplay: ${bad}`);
    assert.match(game.view(), /ERROR:/, `illegal command explains itself: ${bad}`);
  }
  game.update(1, "shuffle");
  const shuffled = game.records();
  assert.notEqual(shuffled.rack, start.rack);
  assert.ok(buildable(shuffled.rack, start.rack) && buildable(start.rack, shuffled.rack));
  assert.equal(shuffled.turns_used, 0);
  await checkRoundTrip(game);

  // Non-words: three-letter arrangements of the rack that are not on the list.
  const misses = [];
  for (const a of start.rack) for (const b of start.rack) for (const c of start.rack) {
    const word = a + b + c;
    if (new Set(word).size === 3 && !words.includes(word) && !misses.includes(word)) misses.push(word);
  }
  const longest = [...words].sort((a, b) => b.length - a.length || (a < b ? -1 : 1));
  const plan = seed % 2n === 0n ? longest.slice(0, 6) : misses.slice(0, TURNS);
  let score = 0;
  for (const [index, word] of plan.entries()) {
    game.update(1, index % 2 === 0 ? word.toLowerCase() : `guess ${word}`);
    moves += 1;
    if (words.includes(word)) score += POINTS[word.length];
    const now = game.records();
    assert.equal(now.score, score);
    assert.equal(now.turns_used, index + 1);
    const repeat = gameplayState(game);
    game.update(1, word);
    assert.deepEqual(gameplayState(game), repeat, "a repeated submission is rejected");
    if (!now.over) assertHidden(now, words);
    await checkRoundTrip(game);
  }
  if (seed % 2n === 0n) {
    assert.ok(score >= TARGET, `seed ${seed} plan should reach the target`);
    game.update(1, "giveup");
  }
  const done = game.records();
  assert.equal(done.over, true);
  assert.equal(done.won, seed % 2n === 0n);
  assert.equal(done.app_result.outcome, seed % 2n === 0n ? "won" : "lost");
  assert.equal(done.best_word, revealed.best_word);
  assert.deepEqual(
    [...done.missed_words].sort(),
    words.filter(word => !done.found.includes(word)).sort(),
  );
  const frozen = gameplayState(game);
  game.update(1, longest.at(-1));
  game.update(1, "shuffle");
  assert.deepEqual(gameplayState(game), frozen, "a finished round is final");
  assert.ok(game.view().includes("Buttons: [next] [reset] [help]"));
  await checkRoundTrip(game);

  // Reset after the reveal rotates to a fresh rack (never the revealed list)
  // at the same round/level, for +1 debt.
  game.update(1, "reset");
  const redealt = game.records();
  assert.notEqual(redealt.rack, start.rack, "reset rotates the rack");
  assert.equal(redealt.round, 1);
  assert.equal(redealt.level, 1);
  assert.equal(redealt.debt, 1);
  assert.equal(redealt.score, 0);
  assert.equal(redealt.turns_used, 0);
  assert.equal(redealt.turns_left, TURNS);
  assert.equal(redealt.target, TARGET);
  assert.equal(redealt.over, false);
  assert.equal(redealt.best_word, "");
  await checkRoundTrip(game);
}
assert.equal(racks.size, 8, "sixteen seeds should reach all eight racks");
console.log(`Anagram Arena web WASM verified 16 seeded rounds, ${moves} submissions and their snapshot round trips`);
