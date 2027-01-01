#!/usr/bin/env node
// Web/world parity for every app built for both targets.
//
// Most apps build their browser module (apps/<id>/web/<id>-web.wasm) and their
// world program (apps/<id>/program/<id>.wasm) from the same Roc program record
// on two platforms with the same program shape. A person who opens an app in
// the browser and a person in a shared world should then see the same app:
// the same view, layout, records, wants and snapshot after the same inputs.
// This drives both modules from seed 0 with one short script and reports the
// first step and output where they part.
//
// Usage: node test/web-world-parity.mjs [--report] [--list] [--shard K/N] [app-id ...]
// The shard is taken over apps with program/main.roc in C-locale order, the
// same order world-contract.mjs and build-programs.sh use. --list prints the
// shard's app ids, one a line, and exits. --report keeps exit 0 for a census.
// Only paired web/world entry points participate. Both modules are required.

import { existsSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { WebWasmApp } from "../../roc-web-wasm/web/runtime.mjs";
import { WorldProgram } from "./world-program.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const idRoot = join(here, "..", "..", "..");
const appsDir = join(idRoot, "apps");

const args = process.argv.slice(2);
let report = false;
let list = false;
let shard = null;
const named = [];
for (let i = 0; i < args.length; i++) {
  const arg = args[i];
  if (arg === "--report") report = true;
  else if (arg === "--list") list = true;
  else if (arg === "--shard") {
    const match = /^(\d+)\/(\d+)$/.exec(args[++i] ?? "");
    if (!match || Number(match[1]) >= Number(match[2]))
      throw new Error("--shard expects K/N with K < N");
    shard = { index: Number(match[1]), count: Number(match[2]) };
  } else if (/^[a-z0-9-]+$/.test(arg)) named.push(arg);
  else throw new Error(`Unexpected argument: ${arg}`);
}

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

// What each target shows. Layout is compared at a phone-sized and a
// desktop-sized viewport; a world program without plaza_layout falls back to
// its view, as the world host does.
function outputs(target, isWorld) {
  const view = target.view();
  const layout = (w, h) => {
    if (!isWorld) return target.layout(w, h);
    const laid = target.layout(w, h);
    return laid === null ? view : laid;
  };
  return {
    view,
    "layout 40x20": layout(40, 20),
    "layout 120x40": layout(120, 40),
    records: isWorld ? (target.records() ?? "") : target.recordsRaw(),
    wants: wantsMeaning(isWorld ? target.wants() : target.wantsRaw()),
    snapshot: isWorld
      ? target.hasSnapshot()
        ? target.snapshot()
        : ""
      : target.snapshot(),
  };
}

// A world program built on the pure platform exports no plaza_wants, which
// the world host reads as asking for nothing; its browser twin says the same
// with an empty document. Any wants that subscribes to nothing and requests
// nothing counts as no wants.
function wantsMeaning(raw) {
  if (raw === null || raw === "") return "none";
  try {
    const doc = JSON.parse(raw);
    if (doc && typeof doc === "object" && !Array.isArray(doc)) {
      const keys = Object.keys(doc).filter((k) => k !== "v");
      const empty = (k) =>
        doc[k] === undefined || (Array.isArray(doc[k]) && doc[k].length === 0);
      if (
        keys.every((k) => k === "subscribe" || k === "requests") &&
        empty("subscribe") &&
        empty("requests")
      )
        return "none";
    }
  } catch {
    // Not JSON: compare the text as it is.
  }
  return raw;
}

function firstMismatch(web, world) {
  for (const key of Object.keys(web)) {
    if (web[key] !== world[key]) return key;
  }
  return null;
}

async function check(appId) {
  const webPath = join(appsDir, appId, "web", `${appId}-web.wasm`);
  const worldPath = join(appsDir, appId, "program", `${appId}.wasm`);
  if (!existsSync(webPath) || !existsSync(worldPath))
    return { status: "missing" };
  try {
    const web = await WebWasmApp.instantiate(await readFile(webPath), 0n);
    const world = await WorldProgram.instantiate(
      await WebAssembly.compile(await readFile(worldPath)),
      0,
    );
    const script = [
      [1, exampleLines.get(appId)],
      [1, "help"],
      [1, "a"],
      [1, "1"],
      [2, "1"],
      [1, ""],
      [1, "zzz"],
    ].filter(([, line]) => line !== undefined);
    for (let i = 0; i <= script.length; i++) {
      if (i > 0) {
        const [seat, line] = script[i - 1];
        web.update(seat, line);
        world.update(seat, line);
      }
      const key = firstMismatch(outputs(web, false), outputs(world, true));
      if (key) {
        const step =
          i === 0
            ? "the opening state"
            : `after seat ${script[i - 1][0]} sent ${JSON.stringify(script[i - 1][1])}`;
        return { status: "fail", problem: `${step}: ${key} differs` };
      }
    }
  } catch (error) {
    return {
      status: "fail",
      problem: `module failed: ${error instanceof Error ? error.message : String(error)}`,
    };
  }
  return { status: "pass" };
}

const entries = await readdir(appsDir, { withFileTypes: true });
let apps = entries
  .filter(
    (e) =>
      e.isDirectory() &&
      existsSync(join(appsDir, e.name, "program", "main.roc")),
  )
  .map((e) => e.name)
  .sort();
if (shard) apps = apps.filter((_, i) => i % shard.count === shard.index);
// Filter after sharding so the selected world programs stay aligned with
// build-programs.sh. A world-only app is outside the parity contract.
apps = apps.filter((id) => existsSync(join(appsDir, id, "web", "main.roc")));
if (named.length) {
  const unknown = named.filter((n) => !apps.includes(n));
  if (unknown.length)
    throw new Error(`unknown or out-of-shard apps: ${unknown.join(" ")}`);
  apps = apps.filter((a) => named.includes(a));
}
if (list) {
  for (const app of apps) console.log(app);
  process.exit(0);
}

const tally = { pass: 0, fail: 0, missing: 0 };
for (const appId of apps) {
  const result = await check(appId);
  tally[result.status]++;
  if (result.status === "missing") console.log(`MISSING ${appId}`);
  if (result.status === "fail") console.log(`FAIL ${appId}: ${result.problem}`);
}
console.log(
  `web/world parity: ${tally.pass} passed, ${tally.fail} failed, ${tally.missing} without both modules`,
);
if (!report && (tally.fail > 0 || tally.missing > 0)) process.exitCode = 1;
