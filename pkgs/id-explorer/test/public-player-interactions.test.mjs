import assert from "node:assert/strict";
import test from "node:test";
import { allowed, parseArgs } from "./public-player-interactions.mjs";
test("requires full version and only permits same-origin GET", () => {
  const sha = "a".repeat(40);
  assert.equal(parseArgs(["--expected-sha", sha]), sha);
  assert.throws(() => parseArgs(["--expected-sha", "a"]));
  assert.throws(() => parseArgs(["--expected-sha", sha, "extra"]));
  assert.equal(allowed("GET", "https://id-launchpad.developing-today.workers.dev/version"), true);
  assert.equal(allowed("POST", "https://id-launchpad.developing-today.workers.dev/version"), false);
  assert.equal(allowed("GET", "https://example.com/"), false);
});
