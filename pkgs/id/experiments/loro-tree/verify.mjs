import assert from "node:assert/strict";
import { LoroDoc } from "loro-crdt";

const seed = new LoroDoc();
seed.setPeerId("1");
const seedTree = seed.getTree("outline");
const root = seedTree.createNode();
root.data.set("label", "root");
const left = root.createNode();
left.data.set("label", "left");
const right = root.createNode();
right.data.set("label", "right");

const baseline = seed.export({ mode: "snapshot" });
const frontier = seed.version();

function offlineMove(peer, target, parent) {
  const doc = LoroDoc.fromSnapshot(baseline);
  doc.setPeerId(peer);
  doc.getTree("outline").move(target, parent);
  return doc.export({ mode: "update", from: frontier });
}

const first = offlineMove("2", left.id, right.id);
const second = offlineMove("3", right.id, left.id);
assert(first.length > 0 && second.length > 0);

function observe(updates) {
  const doc = LoroDoc.fromSnapshot(baseline);
  for (const update of updates) doc.import(update);
  return doc;
}

function projection(doc) {
  const tree = doc.getTree("outline");
  // In the pinned version toArray() counts top-level roots at this level.
  // Traverse the actual child handles so the complete visible set is checked.
  const pending = [...tree.roots()];
  const ids = new Set();
  while (pending.length) {
    const node = pending.pop();
    assert(!ids.has(node.id), "a visible node cannot recur in the traversal");
    ids.add(node.id);
    pending.push(...(node.children() ?? []));
  }
  assert.deepEqual([...ids].sort(), [root.id, left.id, right.id].sort());
  const [r, a, b] = [root.id, left.id, right.id].map((id) => {
    const node = tree.getNodeByID(id);
    assert(node && !node.isDeleted(), "every original node must survive");
    return { id, parent: node.parent()?.id ?? null, label: node.data.get("label") };
  });
  assert.deepEqual([r.label, a.label, b.label], ["root", "left", "right"]);
  assert.equal(r.parent, null);
  assert(
    (a.parent === b.id && b.parent === r.id) ||
      (b.parent === a.id && a.parent === r.id),
    "both identities must survive in one acyclic rooted chain",
  );
  return [r, a, b];
}

const a = observe([first, second]);
const b = observe([second, first]);
const expected = projection(a);
assert.deepEqual(projection(b), expected);
a.import(first);
a.import(second);
assert.deepEqual(projection(a), expected);
assert.deepEqual(projection(LoroDoc.fromSnapshot(a.export({ mode: "snapshot" }))), expected);
console.log("LORO_TREE_OK", JSON.stringify({
  version: "1.13.3",
  cases: ["concurrent-cycle-attempt", "opposite-delivery-order", "duplicate-delivery", "snapshot-reopen"],
  nodes: expected,
}));
