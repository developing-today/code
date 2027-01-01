#!/usr/bin/env node
// Checkpoint contract for every built world program, `apps/<id>/program/<id>.wasm`.
//
// The world host trims a journal only after it has proved that a snapshot is
// faithful: it restores the snapshot into a fresh probe instance and requires
// the probe to produce byte-identical snapshot text and identical records
// (`Sandbox::snapshot` in crates/id-worlds/src/sandbox.rs). A program that
// fails that probe can never checkpoint, so its journal grows without bound
// and every restart replays it from the start.
//
// This runner loads each program through the plaza ABI (examples/roc-world/ABI.md)
// with no imports, applies a short line-input script from seed 0 and, after
// the opening state and after each input, runs the host's probe. It reports
// the first state the probe would refuse and why.
//
// Usage: node test/world-contract.mjs [--report] [--shard K/N] [app-id ...]
// --report keeps exit 0 so a census can list every failure.

import { existsSync } from "node:fs";
import { readFile, readdir } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { WorldProgram } from "./world-program.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const idRoot = join(here, "..", "..", "..");
const appsDir = join(idRoot, "apps");

const args = process.argv.slice(2);
const report = args.includes("--report");
let shard = null;
const named = [];
for (let i = 0; i < args.length; i++) {
  const arg = args[i];
  if (arg === "--report") continue;
  if (arg === "--shard") {
    const match = /^(\d+)\/(\d+)$/.exec(args[++i] ?? "");
    if (!match || Number(match[1]) >= Number(match[2]))
      throw new Error("--shard expects K/N with K < N");
    shard = { index: Number(match[1]), count: Number(match[2]) };
    continue;
  }
  if (!/^[a-z0-9-]+$/.test(arg)) throw new Error(`Unexpected argument: ${arg}`);
  named.push(arg);
}

// The launcher catalog's example line, where one exists, is a known-good input.
const catalogSource = await readFile(
  join(idRoot, "examples", "roc-web-wasm", "web", "app.mjs"),
  "utf8",
);
const exampleLines = new Map();
for (const match of catalogSource.matchAll(
  /\{ id: "([a-z0-9-]+)", exampleLine: "((?:[^"\\]|\\.)*)"/g,
)) {
  exampleLines.set(match[1], JSON.parse(`"${match[2]}"`));
}

// The host's probe: restore into a fresh instance, then require the same
// snapshot bytes and the same records. Returns null when it would pass.
async function probe(module, live) {
  const saved = live.snapshot();
  const records = live.records();
  const fresh = await WorldProgram.instantiate(module, 0);
  fresh.restore(saved);
  if (fresh.snapshot() !== saved) return "snapshot is not stable under restore";
  const again = fresh.records();
  if (again !== records) {
    return `restored guest publishes different records: ${firstDifference(records, again)}`;
  }
  return null;
}

// Name the first top-level record key that differs, to point at the field.
function firstDifference(left, right) {
  try {
    const a = JSON.parse(left);
    const b = JSON.parse(right);
    if (a && b && typeof a === "object" && typeof b === "object") {
      const keys = [...new Set([...Object.keys(a), ...Object.keys(b)])];
      const key = keys.find(
        (k) => JSON.stringify(a[k]) !== JSON.stringify(b[k]),
      );
      if (key !== undefined) return `key "${key}"`;
    }
  } catch {
    // Fall through to a plain description.
  }
  return "records text differs";
}

async function check(appId) {
  const path = join(appsDir, appId, "program", `${appId}.wasm`);
  if (!existsSync(path)) return { status: "missing" };
  const problems = [];
  const notes = [];
  try {
    const module = await WebAssembly.compile(await readFile(path));
    const live = await WorldProgram.instantiate(module, 0);
    if (live.abiVersion() !== 1)
      problems.push(`plaza_abi_version is ${live.abiVersion()}, not 1`);
    if (live.view() === "") problems.push("view is empty at seed 0");
    if (!live.hasSnapshot()) {
      notes.push("no snapshot pair: the journal is kept whole");
      return { status: "pass", problems, notes };
    }
    const script = [
      exampleLines.get(appId),
      "help",
      "a",
      "1",
      "",
      "zzz",
    ].filter((x) => x !== undefined);
    const steps = [
      "the opening state",
      ...script.map((x) => `after ${JSON.stringify(x)}`),
    ];
    for (let i = 0; i < steps.length; i++) {
      if (i > 0) live.update(1, script[i - 1]);
      const refused = await probe(module, live);
      if (refused) {
        problems.push(`${steps[i]}: ${refused}`);
        break;
      }
    }
  } catch (error) {
    problems.push(
      `guest failed: ${error instanceof Error ? error.message : String(error)}`,
    );
  }
  return { status: problems.length ? "fail" : "pass", problems, notes };
}

let apps = named;
if (apps.length === 0) {
  const entries = await readdir(appsDir, { withFileTypes: true });
  apps = entries
    .filter(
      (e) =>
        e.isDirectory() &&
        existsSync(join(appsDir, e.name, "program", "main.roc")),
    )
    .map((e) => e.name)
    .sort();
}
if (shard) apps = apps.filter((_, i) => i % shard.count === shard.index);

const tally = { pass: 0, fail: 0, missing: 0 };
const whole = [];
for (const appId of apps) {
  const result = await check(appId);
  tally[result.status]++;
  if (result.status === "missing") console.log(`MISSING ${appId}`);
  if (result.status === "fail") {
    console.log(`FAIL ${appId}: ${result.problems.join("; ")}`);
  }
  if (result.notes?.length) whole.push(appId);
}
if (whole.length)
  console.log(`no snapshot pair (journal kept whole): ${whole.join(" ")}`);
console.log(
  `world contract: ${tally.pass} passed, ${tally.fail} failed, ${tally.missing} without a built program`,
);
if (!report && (tally.fail > 0 || tally.missing > 0)) process.exitCode = 1;
