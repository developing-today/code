import assert from "node:assert/strict";
import test from "node:test";
import { routes } from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";
import { parseWitnessArgs, runWitness, advanceGuest } from "./public-guest-witness.mjs";

const sha = "a".repeat(40);
test("exact release and reviewed unique game IDs required before IO", async () => {
  assert.deepEqual(parseWitnessArgs(["--expected-sha", sha, "--app", "pairs-parlor"]), { expectedSha: sha, apps: ["pairs-parlor"] });
  assert.deepEqual(parseWitnessArgs(["--expected-sha", sha, "--app", "orchard-eights", "--app", "crest-tricks", "--app", "shutter-nine"]).apps, ["orchard-eights", "crest-tricks", "shutter-nine"]);
  const puzzles = ["binairo", "tents-and-trees", "shikaku", "mirror-market", "window-tax", "lantern-logic"];
  assert.deepEqual(parseWitnessArgs(["--expected-sha", sha, ...puzzles.flatMap(id => ["--app", id])]).apps, puzzles);
  for (const args of [[], ["--expected-sha", "a"], ["--expected-sha", sha],
    ["--expected-sha", sha, "--app", "unknown"], ["--expected-sha", sha, "--app", "pairs-parlor", "--app", "pairs-parlor"],
    ["--expected-sha", sha, "--app=pairs-parlor"]]) assert.throws(() => parseWitnessArgs(args));
  let called = false;
  await assert.rejects(runWitness({ expectedSha: sha, apps: ["unknown"] }, async () => { called = true; }));
  assert.equal(called, false);
});
test("wrong revision or catalog/asset digest never proceeds to guest execution", async () => {
  const opts = { expectedSha: sha, apps: ["pairs-parlor"] };
  let requests = 0;
  await assert.rejects(runWitness(opts, async (_url, init) => {
    requests++;
    assert.equal(init.method, "GET");
    assert.equal(init.credentials, "omit");
    return Response.json({ version: "b".repeat(40) });
  }), /revision changed/);
  assert.equal(requests, 1);
  const entry = { id: "pairs-parlor", sourceCommit: sha, wasmSha256: "0".repeat(64) };
  await assert.rejects(runWitness(opts, async url => url.endsWith("/version") ? Response.json({ version: sha })
    : url.endsWith("catalog.json") ? Response.json([entry]) : new Response("wrong bytes")), /guest digest/);
  await assert.rejects(runWitness(opts, async url => url.endsWith("/version") ? Response.json({ version: sha })
    : Response.json([entry, entry])), /appear exactly once/);
});

// A fake guest records inputs only; actual clock games are checked on the
// published module by the remote integration oracle.
test("explicit player ticks do not invent a host clock", () => {
  const calls = [];
  const guest = { update: (...args) => calls.push(args), wants: () => ({}) };
  assert.equal(advanceGuest(guest, "~", 0), 0);
  assert.deepEqual(calls, [[1, "tick"]]);
  assert.throws(() => advanceGuest(guest, ".", 0), /active clock/);
});

test("all-reviewed is explicit and cannot mix with selected IDs", () => {
  const all = parseWitnessArgs(["--all-reviewed", "--expected-sha", sha]);
  assert.equal(all.apps.length, 95);
  assert.deepEqual([...all.apps].sort(), routes.map(route => route[0]).sort(), "reviewed coverage matches the existing static route table");
  assert.equal(new Set(all.apps).size, all.apps.length);
  for (const args of [
    ["--expected-sha", sha, "--all-reviewed", "--all-reviewed"],
    ["--expected-sha", sha, "--all-reviewed", "--app", "pairs-parlor"],
    ["--expected-sha", sha, "--app", "pairs-parlor", "--all-reviewed"],
    ["--all-reviewed"],
  ]) assert.throws(() => parseWitnessArgs(args));
});
