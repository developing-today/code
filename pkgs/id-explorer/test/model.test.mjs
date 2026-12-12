import assert from "node:assert/strict";
import { test } from "node:test";
import { parseFile, validate, calculate } from "../starter/model.mjs";
const bill = { version: 1, app: "bill-split", bill: "42.50", people: "3", tip: "18" };
const recipe = { version: 1, app: "recipe-scaler", base: "4", target: "6", items: [{amount: "1.5", label: "cups flour"}] };

test("portable inputs round-trip, excluding result and command overrides", () => {
  // Oracle: valid inputs are a fixed point of the codec. The canonical
  // shape never contains externally supplied commands or computed outputs.
  for (const app of [bill, recipe]) {
    for (let n = 1; n <= 100; n++) {
      const data = app === bill ? { ...app, people: String(n) } : { ...app, target: String(n) };
      const text = JSON.stringify({ ...data, result: [], commands: ["reset"] });
      assert.deepEqual(parseFile(text), data);
      assert.deepEqual(validate(validate(data)), data);
    }
  }
});

test("reject malformed files before changing the form", () => {
  for (const data of [
    null, [], { ...bill, app: "../anything" }, { ...bill, version: 2 },
    ...["-1", "0.001", "1e6", "1000000", 1, "", "1 2"].map(value => ({ ...bill, bill: value })),
    { ...recipe, items: [] }, { ...recipe, items: [null] },
    { ...recipe, items: [...recipe.items, { label: " cups  flour", amount: "2" }] },
    ...[" ", "line\nreset", "🍐".repeat(16)].map(label => ({ ...recipe, items: [{ label, amount: "1" }] })),
  ]) assert.throws(() => parseFile(JSON.stringify(data)));
  assert.throws(() => parseFile(" ".repeat(17000)));
  assert.throws(() => calculate({ update() { assert.fail(); } }, { ...recipe, base: "0" }), /numbers/);
});
