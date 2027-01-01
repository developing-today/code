// Usage: node pkgs/id-explorer/platforms/scripts/roc-catalog-preflight.mjs --shard K/N OUTPUT
//        node pkgs/id-explorer/platforms/scripts/roc-catalog-preflight.mjs --combine INPUT-DIR OUTPUT
// #21467 capability shortfall matrix. Run after web-contract.mjs on the
// same checked-out catalog. Only a reference host runs the normal guest.
// Byte acceptance by a console parser does not imply Roc ABI conformance.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { readdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { assertAdapterContract } from "../adapter-contract.mjs";
import { BUILTIN_SYSTEMS } from "../system-registry.mjs";
import { WebWasmApp } from "../../../id/examples/roc-web-wasm/web/runtime.mjs";

// #3352: parse the complete invocation before reading the catalog or writing reports.
const args = process.argv.slice(2);
const [mode, source, output] = args;
const validPath = (value) => Boolean(value?.trim()) && !value.startsWith("-");
const shard = mode === "--shard" && /^(0|[1-9]\d*)\/([1-9]\d*)$/.exec(source);
const validShard = shard && Number.isSafeInteger(Number(shard[1]))
  && Number.isSafeInteger(Number(shard[2])) && Number(shard[1]) < Number(shard[2]);
if (args.length !== 3 || !validPath(output) ||
    !(validShard || (mode === "--combine" && validPath(source)))) {
  console.error("Usage: --shard K/N OUTPUT or --combine INPUT-DIR OUTPUT. Received " + JSON.stringify(args));
  process.exit(2);
}

const root = fileURLToPath(new URL("../../../id/apps/", import.meta.url));
const sha256 = bytes => createHash("sha256").update(bytes).digest("hex");
const revision = process.env.GITHUB_SHA || null;
const catalog = (await readdir(root, { withFileTypes: true }))
  .filter(entry => entry.isDirectory()).map(entry => entry.name).sort();
const eligible = catalog.filter(id => existsSync(join(root, id, "web", "main.roc")));
const excluded = catalog.filter(id => !eligible.includes(id));
const systems = BUILTIN_SYSTEMS.map(d => d.systemId).sort();
assert.ok(eligible.length > 0);
assert.equal(new Set(systems).size, systems.length);
assert.ok(systems.length >= 25);
const schema = "id-platform-conformance/21467/roc-web-preflight-v1";
const catalogHash = sha256(JSON.stringify(eligible));

async function loadMachines() {
  const machines = new Map();
  for (const system of BUILTIN_SYSTEMS) {
    assert.match(system.adapterModule, /^pkgs\/id-explorer\/platforms\/adapters\/[a-z0-9-]+\.mjs$/);
    const mod = await import("../adapters/" + system.adapterModule.split("/").at(-1));
    const adapter = mod.createAdapter({ descriptor: system });
    const actual = assertAdapterContract(adapter);
    // These cabinets select distinct profiles on the same CHIP-8 machine.
    // Keep the registry key and require the selected profile independently.
    const canonical = ["superchip", "xochip"].includes(system.systemId) ? "chip8" : system.systemId;
    assert.equal(actual.systemId, canonical);
    assert.equal(actual.profileId, system.profileId);
    assert.equal(actual.rocAppPlatform, false, "review a promoted host with the full conformance kit");
    // If a machine grows a host entry point, require its lifecycle runner
    // here instead of silently reporting the old shortfall.
    const missing = ["update", "view", "records", "wants", "layout", "snapshot", "restore"]
      .filter(name => typeof adapter[name] !== "function");
    assert.ok(missing.length, system.systemId + " requires guest execution checks");
    machines.set(system.systemId, { adapter, missing });
  }
  return machines;
}

function totals(rows) {
  return systems.map(systemId => {
    const counts = new Map();
    for (const row of rows) {
      const result = row.outcomes[systemId];
      assert.ok(typeof result === "string" && /^(rejected:[a-zA-Z0-9_.-]+|missing-roc-abi)$/.test(result));
      counts.set(result, (counts.get(result) ?? 0) + 1);
    }
    const exclusions = Array.from(counts, ([reason, count]) => ({ reason, count }));
    const runnable_count = rows.length - exclusions.reduce((n, item) => n + item.count, 0);
    return { systemId, gate: "id-platform-conformance", issue: 21467,
      catalog: "roc-web-wasm", eligible_count: rows.length, runnable_count, exclusions };
  });
}

async function measure(index, count) {
  const machines = await loadMachines();
  const rows = [];
  for (const [i, app] of eligible.entries()) {
    if (i % count !== index) continue;
    const bytes = await readFile(join(root, app, "web", app + "-web.wasm"));
    const hash = sha256(bytes);
    // Positive control, in addition to the deterministic sibling contract.
    const host = await WebWasmApp.instantiate(bytes, 0n);
    assert.equal(host.abiVersion(), 1);
    assert.ok(host.view().length > 0);
    const outcomes = {};
    for (const [id, { adapter }] of machines) {
      const verdict = await adapter.validate(bytes);
      assert.equal(typeof verdict?.ok, "boolean", app + "/" + id);
      const reason = typeof verdict.code === "string" && /^[a-zA-Z0-9_.-]{1,72}$/.test(verdict.code)
        ? verdict.code : "format";
      outcomes[id] = verdict.ok ? "missing-roc-abi" : "rejected:" + reason;
    }
    assert.equal(sha256(bytes), hash, "a validator modified its input");
    rows.push({ app, sha256: hash, outcomes });
  }
  assert.ok(rows.length > 0);
  return { index, count, rows, missingMethods: Object.fromEntries(
    [...machines].map(([id, {missing}]) => [id, missing])) };
}

async function combine(dir) {
  const entries = (await readdir(dir)).filter(f => /^matrix-\d+\.json$/.test(f)).sort();
  assert.deepEqual(entries, ["matrix-0.json", "matrix-1.json", "matrix-2.json", "matrix-3.json"],
    "all four original web-contract shards are required");
  const rows = [];
  const indices = new Set();
  // Reports can agree with one another while all omitting the same ABI gaps.
  const missingMethods = Object.fromEntries(
    [...await loadMachines()].map(([id, {missing}]) => [id, missing]));
  for (const file of entries) {
    const part = JSON.parse(await readFile(join(dir, file), "utf8"));
    assert.equal(part.schema, schema);
    assert.equal(part.revision, revision);
    assert.equal(part.catalogHash, catalogHash);
    assert.equal(part.count, entries.length);
    assert.equal(file, "matrix-" + part.index + ".json");
    assert.ok(Number.isInteger(part.index) && part.index >= 0 && part.index < part.count);
    assert.ok(!indices.has(part.index));
    indices.add(part.index);
    assert.deepEqual(part.missingMethods, missingMethods, "capability gaps must match the checked-out adapters");
    assert.deepEqual(part.rows.map(row => row.app), eligible.filter((_, i) => i % part.count === part.index));
    for (const row of part.rows) {
      assert.match(row.sha256, /^[a-f0-9]{64}$/);
      assert.deepEqual(Object.keys(row.outcomes).sort(), systems);
      rows.push(row);
    }
  }
  rows.sort((a, b) => a.app < b.app ? -1 : a.app > b.app ? 1 : 0);
  assert.deepEqual(rows.map(row => row.app), eligible);
  return { rows, missingMethods, excluded, excludedReason: "no web/main.roc entry point" };
}

const result = mode === "--shard"
  ? await measure(Number(shard[1]), Number(shard[2]))
  : await combine(source);
const summary = totals(result.rows);
await writeFile(output, JSON.stringify({schema, revision, catalogHash, summary, ...result}) + "\n");
console.log("Positive controls:", result.rows.length, "machine profiles:", systems.length);
for (const row of summary) console.log(row.systemId, row.runnable_count + "/" + row.eligible_count,
  JSON.stringify(row.exclusions));
