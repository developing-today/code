import assert from "node:assert/strict";
import test from "node:test";
import { calendarWitness, parseArgs } from "./public-calendar-witness.mjs";
const sha = "a".repeat(40);
test("requires exact revision and rejects mismatched publication before catalog", async () => {
  assert.equal(parseArgs(["--expected-sha", sha]), sha);
  for (const args of [[], ["--expected-sha", "a"], ["--expected-sha", sha, "extra"]]) assert.throws(() => parseArgs(args));
  let calls = 0;
  await assert.rejects(calendarWitness(sha, async (_url, init) => {
    calls++;
    assert.equal(init.method, "GET"); assert.equal(init.credentials, "omit");
    return Response.json({ version: "b".repeat(40) });
  }), /revision changed/);
  assert.equal(calls, 1);
});
