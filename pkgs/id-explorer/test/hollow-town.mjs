// Usage: node test/hollow-town.mjs after bash ../id/apps/loomdeep/hollow/build.sh
// This uses the same Roc binary and host as the actual Bell Hollow page.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Usage: node test/hollow-town.mjs");
const bytes = readFileSync("../id/apps/loomdeep/hollow/hollow.wasm");
const fresh = () => WebWasmApp.instantiate(bytes, 1);
const buildings = ["store", "garden", "clinic", "smith", "inn", "bell"];
const items = { drill:"drill", boots:"boots", pulse:"pulses", flare:"flares", heal:"tonics" };
const stock = ["stone","copper","cap","crystal","heart","coins"];
const rates = { stone:1, copper:3, cap:3, crystal:7 };
const opening = await fresh();
const blank = opening.snapshot();
const act = (game, order) => {
  game.update(1,order);
  return game.records();
};

// Oracle: the first three tiles buy exactly one store on the selected
// plot, or pay for two residents' requests, but cannot do both.
const seam = "haul 0 3 2 1 0 0 0 0";
const first = act(opening, seam);
assert.deepEqual(first.quests.map(q => q.ready),[true,true,false]);
assert.equal(first.prices.store.ready,true);
assert.deepEqual(first.sell,rates);
const save = opening.snapshot();
// Oracle: swapping the same lots twice is identity, including stock,
// residents and equipment. Occupied destinations never lose a building.
const builder = await fresh();
act(builder, "haul 0 8 4 1 2 0 0 5");
act(builder, "build 1 store");
act(builder, "build 4 garden");
const block = builder.snapshot();
for (let dest=0; dest<6; dest++) {
  const after = act(builder,"move 1 "+dest);
  assert.equal(after.lots[dest],"store");
  if (dest===4) assert.equal(after.lots[1],"garden");
  act(builder,"move "+dest+" 1");
  assert.equal(builder.snapshot(),block);
}
const placed = act(opening, "build 2 store");
assert.deepEqual([placed.store,placed.lots[2],placed.copper,placed.stone],[1,"store",0,0]);
assert.deepEqual(act(opening, "quest 1"), placed);
opening.restore(save);
act(opening, "quest 0");
const paid = act(opening, "quest 1");
assert.deepEqual([paid.questCount,paid.coins,paid.flares,paid.pulses],[2,11,2,2]);
assert.equal(paid.prices.store.ready,false);
assert.deepEqual(act(opening, "build 0 store"), paid);
const zero = act(opening, "use heal");
assert.equal(zero.tonics,0);
assert.deepEqual(act(opening, "use heal"),zero);

// Oracle: parsed orders and saved states must be exact, with only one
// occupied lot per built building and no more spent hearts than runs.
opening.restore(save);
opening.update(2, "build 0 store");
assert.equal(opening.snapshot(), save);
for (const invalid of [
  "build 6 store","build 00 store","build 0 Store","buy store","build 0 pulse",
  "sell heart","sell coins","use boots","quest 03","quest 0 ","haul 0","haul 0 2 12 1 0 0 0 0",
  "haul 0 1 0 0 0 0 2 0","haul 0 -1 0 0 0 0 0 0","haul 3 0 0 0 0 0 0 0",
  "haul 1 0 0 0 0 0 0 100001","haul 1 2 0 0 0 0 0 0 extra","x".repeat(97),
]) {
  opening.update(1, invalid);
  assert.equal(opening.snapshot(), save, invalid);
}
act(opening,"build 2 store");
const town = opening.snapshot();
const corrupt = (index, replacement) => {
  const parts = town.split("|");
  parts[index] = replacement;
  return parts.join("|");
};
for (const raw of [
  town + "|",town.slice(0,-1),corrupt(0,"BH2"),corrupt(5,"2"),corrupt(12,"4"),
  corrupt(12,"0"),corrupt(6,"18446744073709551615"),corrupt(23,"store,,store,,,"),
  corrupt(23,"bad,,store,,,"),corrupt(23,",,,,,"),
]) {
  opening.restore(town);
  assert.equal(opening.snapshot(),town);
  opening.restore(raw);
  assert.equal(opening.snapshot(),blank);
}

// Oracle: preview transactions in a separate ledger. A delivery earns
// passive rewards once for a worthwhile haul. Rush doubles recovered
// coins, not stable income. For any other order either apply its complete
// quote or keep the entire state unchanged, including the save string.
const debit = (t,cost) => stock.forEach(k => { t[k] -= cost[k]; });
const credit = (t,reward) => {
  for (const [k,amount] of Object.entries(reward)) t[k] += amount;
};
function predict(t, order) {
  const next = { ...t, lots:t.lots.slice(), done:t.quests.map(q=>q.done) };
  const [op,a,b,...args] = order.split(" ");
  switch (op) {
    case "haul": {
      const [stone,copper,cap,crystal,heart,coins] = args.map(Number);
      const size = stone + copper + cap + crystal;
      if (size > 12 + 6*t.store) return null;
      credit(next,{stone,copper,cap,crystal,heart,coins:coins*(a==="2"?2:1)});
      if (size >= 3 || heart) {
        next.pulses += t.smith;
        next.coins += Math.min(5,t.bell) + 2*t.inn;
      }
      next.best = Math.max(t.best,Number(b));
      next.layer += heart;
      next.trips++;
      break;
    }
    case "quest": {
      const q = t.quests[a];
      if (!q.ready) return null;
      debit(next,q.cost);
      credit(next,q.reward);
      next.done[a]++;
      next.questCount++;
      break;
    }
    case "build": {
      if (t[b] ? t.lots[a] !== b : t.lots[a] !== "") return null;
      if (!t.prices[b].ready) return null;
      debit(next,t.prices[b].cost);
      next.lots[a] = b;
      next[b]++;
      break;
    }
    case "buy":
      if (!t.prices[a].ready) return null;
      debit(next,t.prices[a].cost);
      next[items[a]]++;
      break;
    case "sell":
      if (!t[a]) return null;
      next[a]--;
      next.coins += rates[a];
      break;
    case "use":
      if (!t[items[a]]) return null;
      next[items[a]]--;
      break;
    default: assert.fail(order);
  }
  return next;
}

const game = await fresh();
let replay = await fresh();
let steps = 0;
const keys = [...stock,...buildings,...Object.values(items),"trips","layer","best","questCount"];
const enough = (t,c) => stock.every(k => Number.isSafeInteger(c[k]) && c[k] >= 0 && c[k] <= t[k]);
function run(order) {
  const before = game.records();
  const checkpoint = game.snapshot();
  const predicted = predict(before,order);
  const t = act(game,order);
  replay.update(1,order);
  assert.equal(replay.snapshot(),game.snapshot(),order);
  if (!predicted) {
    assert.equal(game.snapshot(),checkpoint,order);
    return;
  }
  for (const k of keys) {
    assert.ok(Number.isSafeInteger(t[k]) && t[k] >= 0,k);
    assert.equal(t[k],predicted[k],order+" changes "+k);
  }
  assert.deepEqual(t.lots,predicted.lots);
  assert.deepEqual(t.quests.map(q=>q.done),predicted.done);
  assert.equal(t.layer,1 + t.bell + t.heart);
  for (const q of t.quests) {
    assert.equal(q.phase,q.done % 4);
    assert.equal(q.ready,enough(t,q.cost) && (!q.need || t[q.need]>0));
  }
  for (const [key,p] of Object.entries(t.prices)) {
    const maxed = key !== "bell" && !["pulse","flare","heal"].includes(key) && t[key] >= 3;
    assert.equal(p.max,maxed);
    assert.equal(p.ready,!maxed && enough(t,p.cost));
  }
  steps++;
}

// A prosperous town can unlock all workshops and all dialogue phases.
// A blocked third errand becomes ready only after the required building.
for (let i=0;i<120;i++) run("haul 2 26 3 3 3 3 1 6");
for (let i=0;i<3;i++) {
  run("quest "+i);
  run("quest "+i);
  run("quest "+i);
  assert.equal(game.records().quests[i].done,2);
}
for (const [i,name] of buildings.entries()) {
  for (let j=0;j<4;j++) run("build "+i+" "+name);
  run("build "+((i+1)%6)+" "+name);
}
for (const name of Object.keys(items)) for (let i=0;i<4;i++) run("buy "+name);
for (const name of ["pulse","flare","heal"]) run("use "+name);
for (let i=0;i<12;i++) run("quest "+(i%3));
for (const name of Object.keys(rates)) run("sell "+name);
for (let i=0;i<4;i++) run("build 5 bell");
assert.deepEqual(game.records().quests.map(q=>q.done),[6,6,6]);
assert.equal(game.records().bell,8);
run("haul 1 0 0 0 0 0 0 0");
run("haul 2 9 12 6 6 6 1 3");
run("haul 2 9 12 6 6 7 1 3");

// Deterministic property run with periodic cold resumes.
let seed = 1776;
const random = n => {
  seed = (Math.imul(1664525,seed)+1013904223) >>> 0;
  return (seed >>> 8) % n;
};
const pick = list => list[random(list.length)];
for (let i=0;i<4096;i++) {
  if (i%113===0) {
    replay = await fresh();
    replay.restore(game.snapshot());
    assert.deepEqual(replay.records(),game.records());
  }
  run(pick([
    "haul "+[random(3),random(80),random(9),random(9),random(9),random(9),random(2),random(17)].join(" "),
    "quest "+random(3), "build 5 bell", "use "+pick(["pulse","flare","heal"]),
    "build "+random(6)+" "+pick(buildings), "buy "+pick(Object.keys(items)),
    "sell "+pick(Object.keys(rates)),
  ]));
}
assert.ok(game.snapshot().length <= 1024);
assert.ok(steps>1000);
console.log("BELL HOLLOW town verified", { steps, requests:game.records().questCount,
  layer:game.records().layer, bytes:game.snapshot().length });
