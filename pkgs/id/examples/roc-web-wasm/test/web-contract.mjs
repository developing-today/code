#!/usr/bin/env node
// Usage: node test/web-contract.mjs [--report] [--shard K/N] [app-id ...]
//
// Generic contract check for every built `apps/<id>/web/<id>-web.wasm`, so an
// app's browser build cannot silently diverge from its own state model. Most
// apps have no test-web.mjs of their own; this oracle gives each the same
// baseline through web/runtime.mjs, the module the browser launcher uses:
//
// - web_abi_version is 1 and two instances on one seed show the same view;
// - view() is non-empty, and records() and wants() are empty or JSON;
// - the same inputs on two instances keep their snapshots equal;
// - a snapshot restored into a fresh instance gives back the same snapshot
//   and records, from the opening state or after the catalog's example
//   line. Apps whose snapshot is empty, or whose view differs after
//   a restore only in what records() leaves out (a transient status line),
//   are listed, not failed.
//
// A missing bundle fails the contract for each Roc web entry. With --report the
// failures are printed but the exit code stays 0, for a first census.
//
// ABI contract: exercises ../ABI.md (`web_*` v1, `web_abi_version() -> 1`)
// via ../web/runtime.mjs (`WebWasmApp`), distinct from ../../roc-world/ABI.md.
import { existsSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { WebWasmApp } from "../web/runtime.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const appsDir = join(here, "..", "..", "..", "apps");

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
  join(here, "..", "web", "app.mjs"),
  "utf8",
);
const exampleLines = new Map();
for (const match of catalogSource.matchAll(
  /\{ id: "([a-z0-9-]+)", exampleLine: "((?:[^"\\]|\\.)*)"/g,
)) {
  exampleLines.set(match[1], JSON.parse(`"${match[2]}"`));
}

const parsesOrEmpty = (raw) => {
  if (raw === "") return true;
  try {
    JSON.parse(raw);
    return true;
  } catch {
    return false;
  }
};

// Records often carry a top-level status line from the last command
// ("message" in Panel records, "last_msg" or "notice" in others), which a
// snapshot need not keep. Everything else must survive a restore.
const STATUS_KEYS = new Set(["message", "last_msg", "notice"]);
function lasting(raw) {
  try {
    const value = JSON.parse(raw);
    if (value && typeof value === "object" && !Array.isArray(value)) {
      const rest = Object.fromEntries(
        Object.entries(value).filter(([key]) => !STATUS_KEYS.has(key)),
      );
      return JSON.stringify(rest);
    }
  } catch {
    // Not JSON: compare the text as it is.
  }
  return raw;
}

async function check(appId) {
  const wasmPath = join(appsDir, appId, "web", `${appId}-web.wasm`);
  if (!existsSync(wasmPath)) return { status: "missing" };
  const bytes = await readFile(wasmPath);
  const problems = [];
  const notes = [];
  try {
    const left = await WebWasmApp.instantiate(bytes, 0n);
    const right = await WebWasmApp.instantiate(bytes, 0n);
    if (left.abiVersion() !== 1)
      problems.push(`web_abi_version is ${left.abiVersion()}, not 1`);
    const view = left.view();
    if (view === "") problems.push("view() is empty");
    if (view !== right.view())
      problems.push("two instances on seed 0 show different views");
    if (!parsesOrEmpty(left.recordsRaw()))
      problems.push("records() is not JSON");
    if (!parsesOrEmpty(left.wantsRaw())) problems.push("wants() is not JSON");
    const inputs = [
      exampleLines.get(appId),
      "a",
      "1",
      " ",
      "\r",
      "\x1b[A",
    ].filter((x) => x !== undefined);
    for (const input of inputs) {
      left.update(1, input);
      right.update(1, input);
      if (left.snapshot() !== right.snapshot()) {
        problems.push(
          `input ${JSON.stringify(input)} left two instances with different snapshots`,
        );
        break;
      }
    }
    // The round trip starts from a state a player can reach on purpose:
    // the catalog's example line, or the opening state. An invalid last
    // input leaves a transient error message that snapshots need not keep.
    const kept = await WebWasmApp.instantiate(bytes, 0n);
    const example = exampleLines.get(appId);
    if (example !== undefined) kept.update(1, example);
    const saved = kept.snapshot();
    if (saved === "") {
      notes.push("empty snapshot");
    } else {
      const fresh = await WebWasmApp.instantiate(bytes, 0n);
      fresh.restore(saved);
      if (fresh.snapshot() !== saved)
        problems.push(
          "restore(snapshot()) does not give back the same snapshot",
        );
      else if (lasting(fresh.recordsRaw()) !== lasting(kept.recordsRaw()))
        problems.push("restore(snapshot()) gives different records");
      else if (
        fresh.view() !== kept.view() ||
        fresh.recordsRaw() !== kept.recordsRaw()
      )
        notes.push("view differs after restore");
    }
  } catch (error) {
    problems.push(
      `guest crashed: ${error instanceof Error ? error.message : String(error)}`,
    );
  }
  return { status: problems.length ? "fail" : "pass", problems, notes };
}

let apps = named.length
  ? named
  : (await readdir(appsDir, { withFileTypes: true }))
      .filter(
        (entry) =>
          entry.isDirectory() &&
          existsSync(join(appsDir, entry.name, "web", "main.roc")),
      )
      .map((entry) => entry.name)
      .sort();
if (shard) apps = apps.filter((_, i) => i % shard.count === shard.index);

const tally = { pass: 0, fail: 0, missing: 0 };
const empty = [];
const viewOnly = [];
for (const appId of apps) {
  const result = await check(appId);
  tally[result.status]++;
  if (result.status === "missing") console.log(`MISSING ${appId}`);
  if (result.status === "fail")
    console.log(`FAIL ${appId}: ${result.problems.join("; ")}`);
  if (result.notes?.includes("empty snapshot")) empty.push(appId);
  if (result.notes?.includes("view differs after restore"))
    viewOnly.push(appId);
}
if (empty.length)
  console.log(`empty snapshot (not failed): ${empty.join(" ")}`);
if (viewOnly.length)
  console.log(
    `view differs after restore, records equal (not failed): ${viewOnly.join(" ")}`,
  );
console.log(
  `web contract: ${tally.pass} passed, ${tally.fail} failed, ${tally.missing} without a built bundle`,
);
if (!report && (tally.fail || tally.missing || !apps.length)) process.exit(1);
