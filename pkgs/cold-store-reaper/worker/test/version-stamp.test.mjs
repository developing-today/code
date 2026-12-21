import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
const cfConfig = readFileSync(join(root, "cloudflare.config.ts"), "utf8");
const deploy = readFileSync(join(root, "deploy.mjs"), "utf8");

// #20534: the cf upload path must stamp the VERSION var the way the
// wrangler flow did for #15793, or versions promoted through
// upload -> private staging -> promote serve GET /version as
// "unknown". The mechanism is the sibling cf workers' pattern
// (pkarr-worker, message-bridge): the config reads GITHUB_SHA at
// build time and deploy.mjs hands it the sha it tags the version
// with.
test("cf deployment config stamps VERSION from GITHUB_SHA", () => {
  assert.match(cfConfig, /VERSION:\s*bindings\.text\(process\.env\.GITHUB_SHA \?\? "unknown"\)/);
});

test("deploy.mjs hands the tagged sha to the cf build before building or uploading", () => {
  const stamp = deploy.indexOf("env.GITHUB_SHA = sha;");
  assert.notEqual(stamp, -1, "deploy.mjs must set env.GITHUB_SHA from the git sha it tags");
  const build = deploy.indexOf('runCf(["build"])');
  assert.notEqual(build, -1);
  assert.ok(stamp < build, "the GITHUB_SHA stamp must precede `cf build`, which reads the config");
  // The sha handed over is the same one the version tag is built from.
  assert.match(deploy, /const tag = `git-\$\{sha\.slice\(0, 12\)\}`;/);
});
