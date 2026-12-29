// agy-lane-automations.mjs — installs the AGY lanes as Antigravity
// scheduled tasks (Automations), Drew's preferred mechanism
// (2026-11-29: "antigravity scheduled lanes should be launched against
// antigravity directly with nothing opencode openchamber. Ideally as a
// scheduled directly inthe antigrav schedule otherwise systemd timer
// for now"; and "no acp needed at all if you can figure out the
// antigrav scheduled tasks api").
//
// What it writes (all under the laptop user's home):
//   ~/.gemini/config/sidecars/agy-lane-<slot>/
//     sidecar.json   — { builtin: "schedule", args: [cron, "node",
//                      fire.mjs, "--slot", <slot>] } per the documented
//                      sidecar schema (antigravity.google/docs/sidecars)
//     fire.mjs       — copy of bin/agy-lane-fire.mjs (slot discipline +
//                      `agentapi new-conversation` launch)
//     prompt.txt     — this slot's lane brief (lane-brief-template.txt
//                      with slot values substituted)
//   ~/.gemini/config/config.json
//     sidecars."agy-lane-<slot>" = { enabled: true, projectId? }
//     (sidecars are disabled unless enabled here; sidecars that create
//     conversations must have a projectId — taken from --project-id,
//     $AGY_PROJECT_ID, or an existing entry in the same file; if none
//     is known the entry is written WITHOUT projectId and the gap is
//     reported loudly: fill it from the Antigravity app before lanes
//     can start conversations.)
//
// Scheduling shape: each slot fires every 30 minutes, staggered by
// slot (slot n at minutes 3n and 3n+30 past the hour, CRON_TZ pinned
// to America/Chicago). A tick that finds its slot busy (lane running,
// claim < 12h old) is a no-op, so the cron cadence is a top-up loop:
// the pool holds at the target the way the keeper held it, except the
// scheduler is Antigravity itself. A lane's final step releases its
// slot (fire.mjs --release), so a completed lane is replaced at the
// next tick; an abandoned lane frees its slot at the 12h expiry.
//
// MODEL SELECTION — the documented sidecar.json schema has NO model
// field, and the /automation docs describe choosing Flash Lite / Flash
// / Pro in the Automations tab. This installer therefore writes no
// model key (inventing one would be guessing at an undocumented
// surface). Whether the tab's tiers map to this account's Hydrogen
// low/medium, and whether `agentapi new-conversation` accepts a model
// option, are first-live-exercise questions, recorded on code#16612.
//
// Usage:
//   node agy-lane-automations.mjs [--dry-run] [--target N]
//        [--project-id ID] [--uninstall]
// Parse strictly before reading config or changing any sidecar (#3352).
// Runs on the laptop. Zero dependencies. Node >= 18.
import {
  readFileSync, writeFileSync, existsSync, mkdirSync, copyFileSync, rmSync,
} from "node:fs";
import { homedir } from "node:os";
import { join, dirname } from "node:path";

const USAGE = "Usage: node agy-lane-automations.mjs [--dry-run] [--target <0..64>] [--project-id <id>] [--uninstall]";
function parseArgs(argv) {
  const values = {};
  const seen = new Set();
  const valueOptions = new Set(["--target", "--project-id"]);
  const booleanOptions = new Set(["--dry-run", "--uninstall"]);
  for (let i = 0; i < argv.length; i++) {
    const token = argv[i];
    if (!token.startsWith("--")) throw new Error(`unexpected argument: ${token}`);
    const equals = token.indexOf("=");
    const name = equals < 0 ? token : token.slice(0, equals);
    const inline = equals < 0 ? null : token.slice(equals + 1);
    if (seen.has(name)) throw new Error(`${name} was given more than once`);
    if (booleanOptions.has(name)) {
      if (inline !== null) throw new Error(`${name} does not take a value`);
      seen.add(name);
      values[name] = true;
      continue;
    }
    if (!valueOptions.has(name)) throw new Error(`unrecognised argument: ${token}`);
    const value = inline === null ? argv[++i] : inline;
    if (value === undefined || value === "" || value.startsWith("--")) {
      throw new Error(`${name} needs a value`);
    }
    seen.add(name);
    values[name] = value;
  }

  let target = null;
  if (seen.has("--target")) {
    if (!/^(0|[1-9]\d*)$/.test(values["--target"])) throw new Error("--target must be a canonical integer from 0 through 64");
    target = Number(values["--target"]);
    if (!Number.isSafeInteger(target) || target > 64) throw new Error("--target must be an integer from 0 through 64");
  }
  if (seen.has("--project-id") && !values["--project-id"].trim()) {
    throw new Error("--project-id must not be empty");
  }
  if (values["--uninstall"] && (seen.has("--target") || seen.has("--project-id"))) {
    throw new Error("--uninstall cannot be combined with --target or --project-id");
  }
  return {
    dryRun: Boolean(values["--dry-run"]),
    target,
    projectId: values["--project-id"] || null,
    uninstall: Boolean(values["--uninstall"]),
  };
}

let OPTIONS;
try {
  OPTIONS = parseArgs(process.argv.slice(2));
} catch (error) {
  console.error(`[agy-lane-automations] usage error: ${error.message}\n${USAGE}`);
  process.exit(2);
}

const HOME = homedir();
const HERE = dirname(new URL(import.meta.url).pathname);
const SIDECARS_DIR = join(HOME, ".gemini/config/sidecars");
const CONFIG_FILE = join(HOME, ".gemini/config/config.json");
const TARGET_FILE = join(HOME, ".config/fleet/agy-lanes-target");
const TEMPLATE = join(HERE, "lane-brief-template.txt");
const FIRE_SRC = join(HERE, "agy-lane-fire.mjs");
const DRY = OPTIONS.dryRun;
const UNINSTALL = OPTIONS.uninstall;
function log(...a) { console.log(new Date().toISOString(), "[agy-lane-automations]", ...a); }

function readTarget() {
  if (OPTIONS.target !== null) return OPTIONS.target;
  try {
    const raw = readFileSync(TARGET_FILE, "utf8").trim();
    if (/^(0|[1-9]\d*)$/.test(raw)) {
      const n = Number(raw);
      if (Number.isSafeInteger(n) && n <= 64) return n;
    }
  } catch {}
  return 8;
}

function readConfig() {
  try { return JSON.parse(readFileSync(CONFIG_FILE, "utf8")); }
  catch { return {}; }
}

function slotCron(slot) {
  const m = (slot * 3) % 30;
  return `CRON_TZ=America/Chicago ${m},${m + 30} * * * *`;
}

function briefFor(template, { slot, letter, key, worktree, effort, isFailureLane }) {
  const role = isFailureLane
    ? "ROLE: you are this pool's FAILURE LANE. Before drawing fresh items, re-verify stalled work: open PRs in the four fleet repos with no activity in 48+ hours and issues whose last agent note reports a blocker — re-check each blocker against live state, merge what now verifies, and post a dated re-check note on each item you touch. Then draw fresh work as normal to reach the bar.\n"
    : "";
  const release =
    `\n## Slot release (final step, before your summary)\n\n` +
    `You hold scheduled-lane slot ${slot}. As your last action before the final summary, run:\n` +
    "`node ~/tools/agy-acp/agy-lane-fire.mjs --release " + slot + " --claim-id {{CLAIM_ID}}`\n" +
    `The claim id is unique to this run; this only frees the slot if that id still owns the live claim.\n`;
  return template
    .replaceAll("{{KEY}}", key)
    .replaceAll("{{LETTER}}", letter)
    .replaceAll("{{SLOT}}", String(slot))
    .replaceAll("{{WORKTREE}}", worktree)
    .replaceAll("{{EFFORT}}", effort)
    .replaceAll("{{ROLE_SECTION}}", role)
    .replaceAll("{{RELEASE_SECTION}}", release);
}

function main() {
  const target = readTarget();
  const config = readConfig();
  if (!config.sidecars || typeof config.sidecars !== "object") config.sidecars = {};

  if (UNINSTALL) {
    for (let slot = 0; slot < 64; slot++) {
      const dir = join(SIDECARS_DIR, `agy-lane-${slot}`);
      if (existsSync(dir)) {
        if (DRY) log("dry-run would remove", dir);
        else { rmSync(dir, { recursive: true, force: true }); log("removed", dir); }
      }
      if (config.sidecars[`agy-lane-${slot}`]) delete config.sidecars[`agy-lane-${slot}`];
    }
    if (!DRY) { mkdirSync(dirname(CONFIG_FILE), { recursive: true }); writeFileSync(CONFIG_FILE, JSON.stringify(config, null, 2)); }
    log("uninstall complete");
    return;
  }

  const template = readFileSync(TEMPLATE, "utf8");
  let projectId = OPTIONS.projectId || process.env.AGY_PROJECT_ID || null;
  if (!projectId) {
    for (const v of Object.values(config.sidecars)) {
      if (v && typeof v === "object" && v.projectId) { projectId = v.projectId; break; }
    }
  }

  for (let slot = 0; slot < target; slot++) {
    const letter = String.fromCharCode(65 + (slot % 26));
    const id = `agy-lane-${slot}`;
    const dir = join(SIDECARS_DIR, id);
    const worktree = join(HOME, "git", `wt-agy-lane-${letter.toLowerCase()}`);
    const effort = slot < Math.ceil(target * 0.6) ? "medium" : "low";
    const isFailureLane = slot === target - 1;
    const sidecar = {
      display_name: `AGY lane ${slot} (${effort})`,
      description:
        `Fleet work lane slot ${slot}: fires every 30 min; a tick launches a ` +
        `fresh Antigravity lane conversation in ${worktree} when the slot is free.`,
      builtin: "schedule",
      restart_policy: "always",
      args: [
        slotCron(slot),
        "node",
        join(dir, "fire.mjs"),
        "--slot", String(slot),
        "--prompt-file", join(dir, "prompt.txt"),
      ],
    };
    // The real lane key and unique claim id are stamped by fire.mjs at
    // launch time; the prompt keeps their placeholders until then.
    const prompt = briefFor(template, {
      slot, letter, key: "{{KEY}}", worktree, effort, isFailureLane,
    });
    if (DRY) {
      log(`dry-run slot ${slot}: would write ${dir}/sidecar.json prompt.txt fire.mjs`);
      console.log(JSON.stringify(sidecar, null, 2));
    } else {
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, "sidecar.json"), JSON.stringify(sidecar, null, 2));
      writeFileSync(join(dir, "prompt.txt"), prompt);
      copyFileSync(FIRE_SRC, join(dir, "fire.mjs"));
      log(`slot ${slot} installed at ${dir} (cron "${slotCron(slot)}", tier ${effort})`);
    }
    const entry = { enabled: true };
    if (projectId) entry.projectId = projectId;
    config.sidecars[id] = entry;
  }

  if (DRY) {
    log("dry-run: config.json sidecars would become", JSON.stringify(config.sidecars, null, 2));
  } else {
    mkdirSync(dirname(CONFIG_FILE), { recursive: true });
    writeFileSync(CONFIG_FILE, JSON.stringify(config, null, 2));
    log(`config.json updated: ${target} lane sidecars enabled`);
  }
  if (!projectId) {
    log("WARNING: no projectId known — sidecar entries written WITHOUT projectId.");
    log("Antigravity requires a projectId for sidecars that create conversations:");
    log("re-run with --project-id <id> (or set AGY_PROJECT_ID) using the ID from the");
    log("Antigravity app / an existing sidecar entry before expecting lanes to launch.");
  }
  log("NOTE: no model field was written — the documented sidecar schema has none.");
  log("DONE");
}

main();
