// Read-only check on Fleet. Only a catalog and an explicit list of
// modules from the public Launchpad origin are read. Never execute them.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile, realpath } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { defaultBudget } from "../player/isolation/sandbox.mjs";
import { browserSources } from "../scripts/browser-sources.mjs";

const [tree, revision, catalogSha, ...ids] = process.argv.slice(2);
assert.match(revision ?? "", /^[a-f0-9]{40}$/);
assert.match(catalogSha ?? "", /^[a-f0-9]{64}$/);
assert.ok(ids.length && new Set(ids).size === ids.length &&
  ids.every(id => /^[a-z0-9][a-z0-9-]{0,79}$/.test(id)), "specify distinct browser apps");
const root = await realpath(tree);
assert.notEqual(root, await realpath(fileURLToPath(new URL("../../..", import.meta.url))));
const git = (...args) => execFileSync("git", ["-C", root, ...args], { encoding: "utf8" }).trim();
const sha = bytes => createHash("sha256").update(bytes).digest("hex");

async function get(path, max) {
  const response = await fetch("https://id-launchpad.developing-today.workers.dev" + path, {
    credentials: "omit", cache: "no-store", redirect: "error", signal: AbortSignal.timeout(30000),
  });
  assert.equal(response.status, 200, path);
  const parts = [];
  let length = 0;
  for await (const part of response.body) {
    length += part.length;
    assert.ok(length <= max, "oversized response");
    parts.push(part);
  }
  return Buffer.concat(parts);
}

async function stable() {
  assert.equal(git("rev-parse", "HEAD"), revision);
  assert.equal(git("status", "--porcelain", "--untracked-files=no", "--", "pkgs/id"), "");
  const version = JSON.parse(await get("/version", 8192)).version;
  assert.equal(version, revision, "release changed");
  const catalog = await get("/try/player/catalog.json", 16 << 20);
  assert.equal(sha(catalog), catalogSha, "catalog changed");
  return JSON.parse(catalog);
}

const player = await stable();
const rows = JSON.parse(await readFile(join(root, "pkgs/id-explorer/src/packaged.json"), "utf8"))
  .filter(entry => entry.service === false);
assert.equal(rows.length, player.length);
assert.equal(new Set(rows.map(row => row.id)).size, rows.length);
for (const [i, row] of rows.entries()) {
  const { wasmSha256, ...published } = player[i];
  assert.match(wasmSha256, /^[a-f0-9]{64}$/);
  assert.equal(row.sourceCommit, revision, "regenerate the registry at the approved revision");
  assert.deepEqual(published, row, row.id);
}
const inventory = await browserSources(join(root, "pkgs/id"));
const distinct = new Set(), checked = [], failures = [];
for (const id of ids) {
  const entry = player.find(row => row.id === id);
  assert.ok(entry, id);
  let stage = "public bytes";
  try {
    const bytes = await get("/try/player/apps/" + id + "-web.wasm", defaultBudget.moduleBytes);
    assert.equal(sha(bytes), entry.wasmSha256, id);
    stage = "independent build or source inventory";
    const inputs = await inventory(id, undefined, entry.wasmSha256);
    for (const file of inputs.files) distinct.add(file.id);
    checked.push({ id, version: entry.version, bytes: bytes.length,
      sha256: entry.wasmSha256, inputs: inputs.files.length });
  } catch {
    // A bad app must fail the gate without hiding other discrepancies.
    failures.push({ id, stage, expected: entry.wasmSha256 });
  }
}
await stable();
console.log(JSON.stringify({ revision, catalogSha, metadata: rows.length, checked, distinctInputs: distinct.size, failures }));
if (failures.length) process.exitCode = 1;
