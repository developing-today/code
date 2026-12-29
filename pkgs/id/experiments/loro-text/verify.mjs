import assert from "node:assert/strict";
import { LoroDoc } from "loro-crdt";

const baseText = "Inbox\n";
const aliceText = "Alpha\n";
const bobText = "Beta\n";
const content = (doc) => doc.getText("note").toString();

const seed = new LoroDoc();
// Fixed unique peers are for this disposable fixture only.
seed.setPeerId("1");
seed.getText("note").insert(0, baseText);
const baseline = seed.export({mode: "snapshot"});
const frontier = seed.version();

function offlineUpdate(peer, text) {
  const replica = LoroDoc.fromSnapshot(baseline);
  replica.setPeerId(peer);
  replica.getText("note").insert(baseText.length, text);
  return replica.export({mode: "update", from: frontier});
}

const alice = offlineUpdate("2", aliceText);
const bob = offlineUpdate("3", bobText);
assert(alice.length > 0 && bob.length > 0);

function observe(updates) {
  const doc = LoroDoc.fromSnapshot(baseline);
  for (const update of updates) doc.import(update);
  return doc;
}

const left = observe([alice, bob]);
const right = observe([bob, alice]);
const merged = content(left);
assert.equal(content(right), merged);
assert(
  merged === baseText + aliceText + bobText || merged === baseText + bobText + aliceText,
  "both offline edits must survive exactly once",
);
left.import(alice);
left.import(bob);
assert.equal(content(left), merged);
const reopened = LoroDoc.fromSnapshot(left.export({mode: "snapshot"}));
assert.equal(content(reopened), merged);
console.log("LORO_TEXT_OK", JSON.stringify({
  version: "1.13.3",
  cases: ["opposite-delivery-order", "duplicate-delivery", "snapshot-reopen"],
  visibleText: merged,
}));
