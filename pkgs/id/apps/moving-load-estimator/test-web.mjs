// Run with Node after web/build.sh. BigInt arithmetic is an independent
// oracle: volumes, conversions, the van class and the checklist are
// recomputed here from the commands sent, not read back from the app.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const file = new URL("./web/moving-load-estimator-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));

const boxes = { small: [40, 30, 30], medium: [50, 40, 40], large: [60, 45, 45], "wardrobe-box": [50, 50, 100] };
const furniture = {
  sofa: [200, 90, 85], loveseat: [150, 90, 85], armchair: [90, 90, 90], "coffee-table": [110, 60, 45],
  "tv-stand": [150, 40, 50], tv: [120, 15, 75], bookcase: [80, 30, 180], "double-bed": [140, 200, 50],
  "single-bed": [90, 200, 50], mattress: [140, 200, 25], wardrobe: [100, 60, 200], dresser: [120, 50, 80],
  bedside: [45, 40, 55], "dining-table": [160, 90, 75], chair: [45, 50, 90], desk: [120, 60, 75],
  fridge: [60, 65, 180], washer: [60, 60, 85], bike: [180, 60, 100],
};
const vans = [["small van", 4n], ["medium van", 7n], ["large van", 12n], ["luton van", 20n], ["7.5-tonne truck", 35n]];
const round = (a, b) => (a + b / 2n) / b;
const cm3 = (name) => {
  const dims = boxes[name] ?? furniture[name] ?? name.split("x").map(Number);
  return dims.reduce((a, b) => a * BigInt(b), 1n);
};
// A cubic foot is 28316.846592 cm³ exactly.
const vol = (units, c) => {
  if (units === "ft") {
    const t = round(c * 10000000n, 28316846592n);
    return `${t / 10n}.${t % 10n} ft³`;
  }
  const h = round(c, 10000n);
  return `${h / 100n}.${String(h % 100n).padStart(2, "0")} m³`;
};
const plural = (n, one, many) => (n === 1n ? `1 ${one}` : `${n} ${many}`);

function expected(entries, units) {
  const rooms = [...new Set(entries.map((e) => e.room))];
  const tally = (list) => {
    let c = 0n, b = 0n, p = 0n;
    for (const e of list) {
      c += cm3(e.item) * e.count;
      if (e.item in boxes) b += e.count; else p += e.count;
    }
    return { c, b, p };
  };
  const what = (t) => `${plural(t.b, "box", "boxes")} and ${plural(t.p, "piece", "pieces")}`;
  const other = units === "ft" ? "m" : "ft";
  const out = rooms.map((r) => {
    const t = tally(entries.filter((e) => e.room === r));
    return `${r}: ${what(t)}, ${vol(units, t.c)}`;
  });
  const all = tally(entries);
  // Fill at most four fifths of the load space.
  const fit = vans.find(([, m]) => all.c * 5n <= m * 1000000n * 4n);
  const [name, m] = fit ?? vans[vans.length - 1];
  const trips = fit ? 1n : (all.c * 5n + m * 4000000n - 1n) / (m * 4000000n);
  const short = fit ? `a ${name}` : `${trips} loads of a ${name}`;
  const cap = units === "ft" ? vol("ft", m * 1000000n) : `${m} m³`;
  out.push(`Total ${vol(units, all.c)} (${vol(other, all.c)}): ${what(all)} in ${plural(BigInt(rooms.length), "room", "rooms")}`);
  out.push(`Recommended: ${short} (${cap}), for ${vol(units, round(all.c * 5n, 4n))} with 25% headroom`);
  if (all.b > 0n) {
    const parts = Object.keys(boxes)
      .map((k) => [k, entries.filter((e) => e.item === k).reduce((a, e) => a + e.count, 0n)])
      .filter(([, n]) => n > 0n)
      .map(([k, n]) => `${n} ${k}`);
    out.push(`Get ${plural(all.b, "box", "boxes")}: ${parts.join(", ")}`);
    out.push(`Get ${plural((all.b + 7n) / 8n, "roll", "rolls")} of tape, one per 8 boxes`);
  }
  if (all.p > 0n) out.push(`Wrap ${plural(all.p, "piece", "pieces")} of furniture before loading`);
  out.push(`Label every box with its room: ${rooms.join(", ")}`);
  return { lines: out, short };
}

app.update(1, "example");
assert.deepEqual(app.records().lines.slice(0, 4), [
  "bedroom: 10 boxes and 3 pieces, 3.70 m³",
  "kitchen: 14 boxes and 7 pieces, 3.75 m³",
  "Total 7.46 m³ (263.4 ft³): 24 boxes and 10 pieces in 2 rooms",
  "Recommended: a large van (12 m³), for 9.32 m³ with 25% headroom",
]);

// A small seeded generator, so every run checks the same inventories.
let seed = 20261217;
const next = (n) => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed % n;
};
const names = [...Object.keys(boxes), ...Object.keys(furniture)];
const roomNames = ["hall", "bedroom", "kitchen", "study", "garage", "loft", "den", "kids-room"];
let tested = 0;
for (let round_ = 0; round_ < 40; round_++) {
  app.update(1, "reset");
  const units = next(2) === 0 ? "m" : "ft";
  app.update(1, `units ${units}`);
  const entries = [];
  const steps = 1 + next(14);
  for (let s = 0; s < steps; s++) {
    const room = roomNames[next(roomNames.length)];
    const item = next(5) === 0 ? `${1 + next(300)}x${1 + next(300)}x${1 + next(300)}` : names[next(names.length)];
    const count = BigInt(1 + next(round_ < 30 ? 12 : 400));
    const found = entries.find((e) => e.room === room && e.item === item);
    if (found && found.count + count > 999n) continue;
    app.update(1, `add ${room} ${item} ${count}`);
    if (found) found.count += count; else entries.push({ room, item, count });
  }
  const want = expected(entries, units);
  const label = `round ${round_}`;
  assert.deepEqual(app.records().lines, want.lines, label);
  const saved = app.snapshot();
  app.update(1, "reset");
  app.restore(saved);
  assert.deepEqual(app.records().lines, want.lines, label + " restored");
  tested++;
}
console.log("Verified", tested, "inventories and restores");
