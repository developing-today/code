// Run with Node after web/build.sh. Brute force over every roll is the oracle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/dice-notation-lab-web.wasm", import.meta.url);
const wasm = await readFile(file);
const app = await WebWasmApp.instantiate(wasm);

function kept(rolled, keep, low) {
  const sorted = [...rolled].sort((a, b) => (low ? a - b : b - a));
  return sorted.slice(0, keep);
}
function brute(count, sides, keep, low) {
  const counts = new Map();
  const rolled = new Array(count).fill(1);
  for (;;) {
    const sum = kept(rolled, keep, low).reduce((a, b) => a + b, 0);
    counts.set(sum, (counts.get(sum) ?? 0) + 1);
    let i = 0;
    while (i < count && rolled[i] === sides) rolled[i++] = 1;
    if (i === count) break;
    rolled[i]++;
  }
  return counts;
}
const units = n => {
  const whole = n / 10000n, f = (n % 10000n).toString().padStart(4, "0").replace(/0+$/, "");
  return f === "" ? `${whole}` : `${whole}.${f}`;
};
function mean(counts, total, modifier) {
  let weighted = 0n;
  for (const [sum, c] of counts) weighted += BigInt(sum) * BigInt(c);
  const t = BigInt(total);
  const u = (weighted / t) * 10000n + ((weighted % t) * 10000n + t / 2n) / t + BigInt(modifier) * 10000n;
  return u < 0n ? "-" + units(-u) : units(u);
}
const percent = (c, total) => {
  const h = Math.floor((c * 10000 + Math.floor(total / 2)) / total);
  return `${Math.floor(h / 100)}.${String(h % 100).padStart(2, "0")}%`;
};

let checked = 0;
for (const count of [1, 2, 3, 4, 5]) {
  for (const sides of [2, 3, 4, 6, 8, 10]) {
    if (sides ** count > 40000) continue;
    for (let keep = 1; keep <= count; keep++) {
      for (const low of [false, true]) {
        for (const modifier of [0, 5, -7]) {
          const select = keep === count ? "" : (low ? "kl" : "kh") + keep;
          const mod = modifier === 0 ? "" : modifier > 0 ? `+${modifier}` : `${modifier}`;
          const notation = `${count}d${sides}${select}${mod}`;
          app.update(1, "dice " + notation);
          const lines = app.records().lines;
          const counts = brute(count, sides, keep, low);
          const total = sides ** count;
          const sums = [...counts.keys()].sort((a, b) => a - b);
          const top = Math.max(...counts.values());
          const modes = sums.filter(s => counts.get(s) === top).map(s => s + modifier);
          assert.equal(lines[0], "Dice: " + notation);
          assert.equal(lines[1], `Range: ${keep + modifier} to ${keep * sides + modifier}`, notation);
          assert.equal(lines[2], "Mean: " + mean(counts, total, modifier), notation);
          assert.equal(lines[3], `Most likely: ${modes.join(", ")} (${top}/${total} each, ${percent(top, total)})`, notation);
          if (sums.length <= 40) {
            assert.deepEqual(lines.slice(4), sums.map(s => `${s + modifier}: ${counts.get(s)}/${total} ${percent(counts.get(s), total)}`), notation);
          } else {
            assert.deepEqual(lines.slice(4), [`Table: ${sums.length} totals, too many to list here.`], notation);
          }
          checked++;
        }
      }
    }
  }
}

// Dropping dice is keeping the rest.
app.update(1, "dice 4d6dl1");
const dropped = app.records().lines.slice(2);
app.update(1, "dice 4d6kh3");
assert.deepEqual(app.records().lines.slice(2), dropped);

// Seeded rolls follow Park-Miller with rejection, starting at seed % 2147483646 + 1.
function* rolls(seed, sides) {
  let rng = (seed % 2147483646) + 1;
  for (;;) {
    rng = (rng * 48271) % 2147483647;
    const raw = rng - 1;
    if (raw >= 2147483646 - (2147483646 % sides)) continue;
    yield (raw % sides) + 1;
  }
}
for (const [seed, count, sides, keep] of [[0, 4, 6, 3], [42, 2, 20, 2], [7, 5, 100, 2], [1234567, 3, 7, 1]]) {
  const dice = `${count}d${sides}kh${keep}`;
  app.update(1, "seed " + seed);
  app.update(1, "dice " + dice);
  const source = rolls(seed, sides);
  for (let k = 1; k <= 25; k++) {
    app.update(1, "roll");
    const rolled = Array.from({ length: count }, () => source.next().value);
    const best = kept(rolled, keep, false);
    const sum = best.reduce((a, b) => a + b, 0);
    assert.equal(app.records().lines[4], `Roll ${k}: ${rolled.join(" ")} | kept ${best.join(" ")} | total ${sum}`, `${seed} ${dice} ${k}`);
  }
  const lines = app.records().lines;
  const snap = app.snapshot();
  app.update(1, "reset");
  app.restore(snap);
  assert.deepEqual(app.records().lines, lines, snap);
}

app.update(1, "dice 4d6kh3");
app.update(1, "dice 4x6");
assert.equal(app.records().lines[0], "Dice: 4d6kh3");
// A fresh guest must reproduce the entire checkpoint, including a refused
// command's status and the next run's RNG after returning from the lab.
for (const prior of [[], ["challenge", "lab"], ["play", "hint", "4d6", "roll", "lab", "seed 7"]]) {
  app.reset(1766560015838);
  for (const command of [...prior, "play", "end", "r", "document", "records", "attrs"]) app.update(1, command);
  const save = app.snapshot();
  assert.ok(save.endsWith("\n#status 0 ERROR: Unknown command 'attrs'. Enter help for the commands. Nothing changed."));
  if (prior.length) assert.match(save, /; lab; .*challenge; check \d+\n#status /);
  const loaded = await WebWasmApp.instantiate(wasm);
  loaded.restore(save);
  assert.equal(loaded.snapshot(), save);
  assert.deepEqual(loaded.records(), app.records());
  assert.equal(loaded.view(), app.view());
  for (const command of ["4d6", "roll"]) {
    app.update(1, command);
    loaded.update(1, command);
    assert.deepEqual(loaded.records(), app.records());
    assert.equal(loaded.snapshot(), app.snapshot());
  }
}
console.log("Verified", checked, "distributions against brute force, seeded rolls and restores");
