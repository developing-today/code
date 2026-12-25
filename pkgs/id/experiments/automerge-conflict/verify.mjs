import assert from "node:assert/strict";
import * as Automerge from "@automerge/automerge";

const base = Automerge.from({ priority: 0 }, { actor: "0001" });
const left = Automerge.change(Automerge.clone(base, "0002"), (doc) => {
  doc.priority = 10;
});
const right = Automerge.change(Automerge.clone(base, "0003"), (doc) => {
  doc.priority = 20;
});

const alternatives = (doc) =>
  Object.values(Automerge.getConflicts(doc, "priority") ?? {}).sort((a, b) => a - b);
const a = Automerge.merge(Automerge.clone(left, "0004"), Automerge.clone(right, "0005"));
const b = Automerge.merge(Automerge.clone(right, "0006"), Automerge.clone(left, "0007"));
assert.deepEqual(alternatives(a), [10, 20]);
assert.deepEqual(alternatives(b), [10, 20]);
assert([10, 20].includes(a.priority));
assert.equal(a.priority, b.priority);
assert.deepEqual(Automerge.getHeads(a).sort(), Automerge.getHeads(b).sort());

const persisted = Automerge.load(Automerge.save(a), { actor: "0008" });
assert.deepEqual(alternatives(persisted), [10, 20]);
assert.equal(persisted.priority, a.priority);
const resolved = Automerge.change(persisted, (doc) => {
  doc.priority = 15;
});
assert.equal(resolved.priority, 15);
assert.deepEqual(alternatives(resolved), []);
assert.equal(Automerge.getAllChanges(resolved).length, 4);
const reopened = Automerge.load(Automerge.save(resolved));
assert.equal(reopened.priority, 15);
assert.deepEqual(alternatives(reopened), []);
assert.equal(Automerge.getAllChanges(reopened).length, 4);

console.log("AUTOMERGE_CONFLICT_OK", JSON.stringify({
  version: "3.5.0",
  alternativesBeforeResolution: [10, 20],
  resolvedValue: reopened.priority,
  retainedChanges: Automerge.getAllChanges(reopened).length,
}));
