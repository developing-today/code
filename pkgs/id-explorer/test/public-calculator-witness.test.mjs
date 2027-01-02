import assert from "node:assert/strict";
import test from "node:test";
import { calculatorWitness, calculatorIds } from "./public-calculator-witness.mjs";
test("exact read-only calculator cohort and revision gate", async () => {
  assert.equal(new Set(calculatorIds).size,5);
  let calls=0;
  await assert.rejects(calculatorWitness("a".repeat(40),async (_url,init)=>{
    calls++; assert.equal(init.method,"GET"); assert.equal(init.credentials,"omit");
    return Response.json({version:"b".repeat(40)});
  }),/revision changed/);
  assert.equal(calls,1);
});
