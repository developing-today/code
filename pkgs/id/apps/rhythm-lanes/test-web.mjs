// Run with Node after web/build.sh. An independent JavaScript model of the
// same rules (windows, groove, stray cost, win and loss) is the oracle:
// random tap scripts must match on every tick.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/rhythm-lanes-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file), 0n);

const LEAD = 4, BEAT = 8, BEATS = 48, WIN = 3;
function sample(state, range) {
  for (;;) {
    state.rng = (state.rng * 48271) % 2147483647;
    const raw = state.rng - 1;
    if (raw < 2147483646 - (2147483646 % range)) return raw % range;
  }
}
function init(seed) {
  const state = { rng: (seed % 2147483646) + 1 };
  const notes = [];
  for (let b = 0; b < BEATS; b++) {
    const r = sample(state, 6);
    if (r < 4) notes.push([r, (b + LEAD) * BEAT]);
  }
  return { t: 0, notes, marks: notes.map(() => 0), score: 0, combo: 0, best: 0 };
}
// The good window is three ticks, two in the final third; misses drain the
// groove harder as the song escalates.
const section = at => (at < LEAD * BEAT ? 0 : (b => (b >= 32 ? 2 : b >= 16 ? 1 : 0))(Math.floor(at / BEAT) - LEAD));
const windowFor = at => (section(at) >= 2 ? 2 : WIN);
const missPenalty = at => [12, 16, 20][section(at)];
const STRAY = 100;
// Groove (health) is derived from the judgements, note by note.
const groove = m => m.marks.reduce((g, k, i) => (k === 1 ? Math.min(100, g + 4) : k === 2 ? Math.min(100, g + 2) : k === 3 ? Math.max(0, g - missPenalty(m.notes[i][1])) : g), 100);
const allJudged = m => m.marks.every(k => k !== 0);
function accuracy(m) {
  const judged = m.marks.filter(k => k !== 0).length;
  if (judged === 0) return 100;
  const n = k => m.marks.filter(x => x === k).length;
  return Math.floor((n(1) * 300 + n(2) * 100) / (judged * 3));
}
const cleared = m => allJudged(m) && groove(m) > 0 && accuracy(m) >= 50;
const failed = m => groove(m) === 0 || (allJudged(m) && accuracy(m) < 50);
const over = m => cleared(m) || failed(m);
function tick(m) {
  if (over(m)) return;
  m.t++;
  m.notes.forEach(([, at], i) => {
    if (m.marks[i] === 0 && at + windowFor(at) < m.t) { m.marks[i] = 3; m.combo = 0; }
  });
}
function tap(m, lane) {
  if (over(m)) return;
  let best = -1;
  m.notes.forEach(([l, at], i) => {
    if (best < 0 && m.marks[i] === 0 && l === lane && Math.abs(at - m.t) <= windowFor(at)) best = i;
  });
  // A stray tap costs points and the combo, so mashing every lane nets nothing.
  if (best < 0) { m.score = Math.max(0, m.score - STRAY); m.combo = 0; return; }
  const perfect = Math.abs(m.notes[best][1] - m.t) <= 1;
  m.score += Math.floor(((perfect ? 300 : 100) * (10 + Math.min(m.combo, 30))) / 10);
  m.marks[best] = perfect ? 1 : 2;
  m.combo++;
  m.best = Math.max(m.best, m.combo);
}

// A restore keeps the play state, not the last judgement or command outcome.
const settled = (r) => {
  const { last, outcome, ...rest } = r;
  return rest;
};
const keys = ["d", "f", "j", "k"];
let checked = 0;
for (const seed of [0, 1, 42, 9001]) {
  for (const skill of [0, 1, 2]) {
    app.reset(BigInt(seed));
    const m = init(seed);
    let script = seed * 7 + skill + 1;
    const rand = n => { script = (script * 1103515245 + 12345) % 2147483648; return script % n; };
    while (!over(m)) {
      // Skill 0 taps at random; 1 and 2 aim at the notes with jitter.
      for (const [lane, at] of m.notes) {
        if (skill > 0 && at - 4 <= m.t && m.t <= at + 4 && rand(skill === 2 ? 3 : 6) === 0) {
          app.update(1, keys[lane]);
          tap(m, lane);
        }
      }
      if (skill === 0 && rand(4) === 0) {
        const lane = rand(4);
        app.update(1, String(lane + 1));
        tap(m, lane);
      }
      if (m.t % 2 === 0) app.update(0, JSON.stringify({ v: 1, cap: "time.tick" }));
      else app.update(1, "tick");
      tick(m);
      const r = app.records();
      const where = `seed ${seed} skill ${skill} tick ${m.t}`;
      assert.equal(r.tick, m.t, where);
      assert.equal(r.score, m.score, where);
      assert.equal(r.combo, m.combo, where);
      assert.equal(r.best_combo, m.best, where);
      assert.equal(r.groove, groove(m), where);
      assert.deepEqual([r.perfect, r.good, r.miss], [1, 2, 3].map(k => m.marks.filter(x => x === k).length), where);
      if (m.t === 150) {
        const snap = app.snapshot();
        const before = settled(app.records());
        app.reset(5n);
        app.restore(snap);
        assert.deepEqual(settled(app.records()), before, where);
      }
      checked++;
    }
    assert.match(app.view(), /Finished: grade [SABCD], \d+% accuracy/);
    assert.deepEqual(app.wants().subscribe, []);
  }
}
console.log("Verified", checked, "ticks of random tap scripts against the JavaScript model");
