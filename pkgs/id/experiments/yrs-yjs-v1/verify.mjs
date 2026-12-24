import assert from "node:assert/strict";
import * as Yjs from "yjs";
import * as Yrs from "ywasm";

const key = "note";
const prefix = "Inbox\n";
const jsInsert = "From JS\n";
const rsInsert = "From Rust\n";

const js = new Yjs.Doc();
const rs = new Yrs.YDoc();
js.getText(key).insert(0, prefix);
Yrs.applyUpdate(rs, Yjs.encodeStateAsUpdate(js));
assert.equal(rs.getText(key).toString(), prefix);

const jsBefore = Yjs.encodeStateVector(js);
const rsBefore = Yrs.encodeStateVector(rs);
js.getText(key).insert(prefix.length, jsInsert);
rs.getText(key).insert(prefix.length, rsInsert);

const fromJs = Yjs.encodeStateAsUpdate(js, rsBefore);
const fromRs = Yrs.encodeStateAsUpdate(rs, jsBefore);
Yrs.applyUpdate(rs, fromJs);
Yjs.applyUpdate(js, fromRs);
const merged = js.getText(key).toString();
assert.equal(rs.getText(key).toString(), merged);
assert(merged === prefix + jsInsert + rsInsert || merged === prefix + rsInsert + jsInsert);

Yjs.applyUpdate(js, fromRs);
Yrs.applyUpdate(rs, fromJs);
assert.equal(js.getText(key).toString(), merged);
assert.equal(rs.getText(key).toString(), merged);

const jsReopened = new Yjs.Doc();
const rsReopened = new Yrs.YDoc();
const emptyYrsVector = Yrs.encodeStateVector(rsReopened);
Yjs.applyUpdate(jsReopened, Yrs.encodeStateAsUpdate(rs, emptyYrsVector));
Yrs.applyUpdate(rsReopened, Yjs.encodeStateAsUpdate(js));
assert.equal(jsReopened.getText(key).toString(), merged);
assert.equal(rsReopened.getText(key).toString(), merged);
console.log("YRS_YJS_V1_OK", JSON.stringify({
  yjs: "13.6.27",
  ywasm: "0.28.2",
  cases: ["independent-edits", "two-way-delta", "duplicate-delivery", "cross-engine-reopen"],
  text: merged,
}));
