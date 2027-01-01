import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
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

test("combine refuses a replacement shard and unanimously missing capability evidence", t => {
  const dir = mkdtempSync(join(tmpdir(), "roc-preflight-test-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const output = join(dir, "out.json");
  function reject(message) {
    const result = spawnSync(process.execPath, [script, "--combine", dir, output], {
      encoding: "utf8", timeout: 15000,
    });
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, message);
    assert.equal(existsSync(output), false);
  }
  const root = fileURLToPath(new URL("../../../id/apps/", import.meta.url));
  const apps = readdirSync(root).filter(id => existsSync(join(root, id, "web", "main.roc"))).sort();
  const base = {
    schema: "id-platform-conformance/21467/roc-web-preflight-v1",
    revision: process.env.GITHUB_SHA || null,
    catalogHash: createHash("sha256").update(JSON.stringify(apps)).digest("hex"),
    missingMethods: {}, rows: [],
  };
  const part = (index, count) => writeFileSync(join(dir, "matrix-" + index + ".json"),
    JSON.stringify({ ...base, index, count }));
  part(0, 1);
  reject(/all four original web-contract shards are required/);
  for (let index = 0; index < 4; index++) part(index, 4);
  reject(/capability gaps must match the checked-out adapters/);
});
