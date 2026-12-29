// Run after building both web bundles (`../ABI.md` `web_*` ABI v1: `web_init`,
// `web_update`, `web_view`, `web_records`, `web_snapshot`, `web_restore`,
// aligned with `../../roc-world/ABI.md`). No network or live account required.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../web/runtime.mjs";

async function open(id) {
  const url = new URL(`../../../apps/${id}/web/${id}-web.wasm`, import.meta.url);
  const app = await WebWasmApp.instantiate(await readFile(url));
  assert.equal(app.records().app_id, id);
  assert.doesNotThrow(() => JSON.parse(app.view()));
  return app;
}

// Oracle: parsing the human-facing shares must recover both the party
// size and the independently rounded total, with at most one cent spread.
const bill = await open("bill-split");
function billValues(lines) {
  const [goal, score, grade, danger, ...values] = lines;
  assert.match(goal, /^GOAL:/);
  assert.match(score, /^SCORE:/);
  assert.match(grade, /^GRADE:/);
  assert.match(danger, /^DANGER:/);
  return values;
}
assert.deepEqual(billValues(bill.records().lines), []);
const money = cents => "$" + (cents / 100).toFixed(2);
for (const cents of [0, 1, 5, 99, 4250, 99999999]) {
  for (const count of [1, 2, 3, 19, 100]) {
    for (const tip of [0, 10, 18, 100]) {
      const amount = (cents / 100).toFixed(2);
      bill.update(1, ["split", amount, count, tip].join(" "));
      const { ok, lines } = bill.records();
      assert.equal(ok, true);
      const roundedTip = Math.round(cents * tip / 100);
      const [total, billTip, ...payLines] = billValues(lines);
      assert.equal(total, "Total: " + money(cents + roundedTip));
      assert.equal(billTip, "Tip: " + money(roundedTip));
      assert.ok(payLines.length > 0);
      const shares = payLines.flatMap((line) => {
        const [, n, dollars, coins] = /^(\d+) (?:person pays|people pay) \$(\d+)\.(\d{2})$/.exec(line);
        return Array(Number(n)).fill(Number(dollars) * 100 + Number(coins));
      });
      assert.equal(shares.length, count);
      assert.equal(shares.reduce((a, b) => a + b), cents + roundedTip);
      assert.ok(Math.max(...shares) - Math.min(...shares) <= 1);
    }
  }
}
const snapshot = bill.snapshot();
bill.update(1, "split 12.00 0 0");
assert.equal(bill.records().ok, false);
// Panel.keep_status preserves the rejection without changing the saved split.
const rejected = bill.snapshot();
assert.match(snapshot, /\n#status 1 [^\n]*$/);
assert.match(rejected, /\n#status 0 [^\n]*$/);
const body = text => text.slice(0, text.lastIndexOf("\n#status "));
assert.equal(body(rejected), body(snapshot));
bill.restore(rejected);
assert.equal(bill.records().ok, false);
assert.equal(bill.snapshot(), rejected);
bill.restore(snapshot);
assert.equal(bill.records().ok, true);
assert.equal(bill.snapshot(), snapshot);

// Oracle: scaling back must recover the original quantities after
// rounding, a duplicate label replaces its amount, and restore is stable.
const recipe = await open("recipe-scaler");
assert.deepEqual(recipe.records().lines, []);
recipe.update(1, "scale 3 1 1 cup milk");
recipe.update(1, "scale 3 1 2 eggs");
recipe.update(1, "scale 3 1 6 eggs");
assert.deepEqual(recipe.records().lines, ["For 1 serving", "about 0.333 cup milk", "2 eggs"]);
const saved = recipe.snapshot();
recipe.update(1, "reset");
assert.deepEqual(recipe.records().lines, []);
recipe.restore(saved);
assert.equal(recipe.snapshot(), saved);
recipe.update(1, "servings 3 3");
assert.deepEqual(recipe.records().lines, ["For 3 servings", "1 cup milk", "6 eggs"]);
recipe.update(1, "remove cup milk");
assert.deepEqual(recipe.records().lines, ["For 3 servings", "6 eggs"]);
console.log("Verified Bill Split and Recipe Scaler in WebAssembly");
