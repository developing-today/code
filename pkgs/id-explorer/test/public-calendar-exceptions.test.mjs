import assert from "node:assert/strict";
import test from "node:test";
import { exceptionWitness } from "./public-calendar-exceptions.mjs";
test("reject mixed publication before reading any calculator state",async()=>{
  let count=0;
  await assert.rejects(exceptionWitness("a".repeat(40),async(_url,init)=>{
    count++; assert.equal(init.method,"GET");assert.equal(init.credentials,"omit");
    return Response.json({version:"b".repeat(40)});
  }),/revision changed/);
  assert.equal(count,1);
});
