import test from "node:test"; import assert from "node:assert";
import {StableStack} from "../web/stable-stack.js";
const batch = (n, order) => (order || Array.from({length: n}, (_, i) => `id${i}`))
  .map((id) => ({id, score: 1.0, provenance: ["atlas"]}));

test("seen frozen, promoted seen duplicated, never reloads", () => {
  const s = new StableStack({promoteGap: 5});
  s.merge(batch(50)); s.markSeen(30, 40);          // scrolled, viewing ~38
  const order = ["id38", ...Array.from({length: 50}, (_, i) => `id${i}`).filter((x) => x !== "id38")];
  const plan = s.merge(batch(50, order));          // Atlas batch promotes 38 -> 1
  assert.equal(plan.reload, false);
  assert.equal(typeof plan.anchor_offset_adjust, "number");
  const ids = plan.items.map((i) => i.id);
  assert.equal(ids[0], "id38");
  assert.equal(ids.filter((x) => x === "id38").length, 2); // duplicate up + frozen original
  assert.equal(plan.items[0].duplicate_of, "id38");
  assert.ok(plan.moves.some((m) => m.kind === "duplicate-promote"));
});

test("unseen animate; seen never vanish; anchor compensated", () => {
  const s = new StableStack();
  s.merge(batch(10)); s.markSeen(0, 3);
  const anchorBefore = s.items.findIndex((i) => i.id === s.anchorId);
  const plan = s.merge(batch(5, ["id9", "id8", "id7", "id6", "id5"]));
  const ids = plan.items.map((i) => i.id);
  assert.equal(ids[0], "id9");
  assert.ok(["id0", "id1", "id2"].every((id) => ids.includes(id))); // seen kept
  assert.ok(plan.moves.some((m) => m.kind === "animate-up"));
  // Anchor's on-screen slot does not move: scroll offset shifts by the plan's delta.
  const anchorAfter = plan.items.findIndex((i) => i.id === plan.anchor_id && !i.duplicate_of);
  assert.equal(anchorAfter, anchorBefore + plan.anchor_offset_adjust);
});

test("provenance kept per item through merges", () => {
  const s = new StableStack();
  s.merge([{id: "a", score: 1, provenance: ["id", "global-usage"]}]);
  const plan = s.merge([{id: "a", score: 1, provenance: ["id", "global-usage", "personal-history"]}]);
  assert.ok(plan.items[0].provenance.includes("personal-history"));
});
