import test from "node:test";
import assert from "node:assert/strict";
import { encodeCalculatorActivity, decodeCalculatorActivity } from "../player/activity.mjs";

test("hybrids keep exact guest snapshots and retain legacy command envelopes", () => {
  for (const id of ["floor-pack","paint-plan","print-fit"]) {
    const snapshot="guest snapshot with seed and state\n#status 1 exact message";
    const encoded=encodeCalculatorActivity(id,"calculate",()=>snapshot);
    assert.deepEqual(decodeCalculatorActivity(id,encoded),{snapshot,command:"calculate"});
    assert.deepEqual(decodeCalculatorActivity(id,'["old command"]'),{command:"old command"});
    for (const invalid of ['{}','{"snapshot":"","command":"x"}','{"snapshot":"x","command":2}','{"snapshot":"x","command":"","extra":1}','["x","y"]']) {
      assert.throws(()=>decodeCalculatorActivity(id,invalid));
    }
  }
});
test("one-shot calculators keep the same wire shape without calling snapshot", () => {
  const encoded=encodeCalculatorActivity("bill-split","bill 12 2",()=>{throw Error("unexpected");});
  assert.equal(encoded,'["bill 12 2"]');
  assert.deepEqual(decodeCalculatorActivity("bill-split",encoded),{command:"bill 12 2"});
  assert.throws(()=>decodeCalculatorActivity("bill-split",'{"snapshot":"x","command":"x"}'));
});
