import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import test from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./roc-catalog-preflight.mjs", import.meta.url));

test("preflight rejects malformed invocations before reading guests (oracle: #3352 exit 2)", () => {
  for (const args of [
    [], ["--unknown", "in", "out"], ["--shard", "0/4"], ["--shard", "0/4", "--typo"],
    ["--shard", "0/4", ""], ["--shard", "0/0", "out"], ["--shard", "4/4", "out"],
    ["--shard", "0/9007199254740992", "out"], ["--shard", "1/4", "out", "extra"],
    ["--combine", "--shard", "out"], ["--combine", "", "out"], ["--combine", "in", "  "],
    ["--combine", "in", "--out=file"], ["--combine", "in", "out", "extra"],
  ]) {
    const result = spawnSync(process.execPath, [script, ...args], { encoding: "utf8", timeout: 10000 });
    assert.equal(result.status, 2, result.stderr);
    assert.ok(result.stderr.includes(JSON.stringify(args)), result.stderr);
    assert.equal(result.stdout, "");
  }
});
