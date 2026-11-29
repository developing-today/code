// agy-lane-fire.mjs — one tick of one Antigravity scheduled lane slot.
//
// Invoked by Antigravity's `schedule` builtin (see the sidecar.json that
// agy-lane-automations.mjs writes next to this file): at each cron tick
// the schedule builtin runs this script with the sidecar directory as
// the working directory. The script enforces slot discipline (one live
// lane per slot, 12h claim expiry — the same rule the ACP keeper uses)
// and then starts the lane as a NEW Antigravity conversation via
// `agentapi new-conversation`, Antigravity's own programmatic surface.
// No OpenCode, no OpenChamber, no ACP, no bridge.
//
// Modes:
//   node agy-lane-fire.mjs --slot <n> [--prompt-file prompt.txt]
//       Claim the slot if free and launch the lane conversation.
//   node agy-lane-fire.mjs --release <slot>
//       Called by the lane itself as its final step: marks the slot's
//       claim complete so the next tick can launch a fresh lane.
//   node agy-lane-fire.mjs --status
//       Print all slot claims.
//
// Slot state: ~/.local/state/fleet/agy-lanes/slot-<n>.json
// Fire log:   ~/.local/state/fleet/agy-lane-fire.log
import { spawn } from "node:child_process";
import {
  readFileSync, writeFileSync, existsSync, mkdirSync, readdirSync,
} from "node:fs";
import { homedir } from "node:os";
import { join, dirname } from "node:path";

const HOME = homedir();
const STATE_DIR = join(HOME, ".local/state/fleet/agy-lanes");
const LOG_FILE = join(HOME, ".local/state/fleet/agy-lane-fire.log");
const SLOT_MAX_AGE_MS = 12 * 3600 * 1000;

// Lane model pinning, matching the direct-ACP lane configuration:
// slots 0-4 run the medium tier, slots 5-7 the low tier. `agentapi
// new-conversation` accepts a named model id via --model=<model_id>;
// without it the conversation falls back to the default tier.
const modelForSlot = (slot) =>
  slot <= 4 ? "gemini-4-hydrogen-medium" : "gemini-4-hydrogen-low";

function log(...a) {
  const line = new Date().toISOString() + " [agy-lane-fire] " + a.join(" ");
  console.log(line);
  try {
    mkdirSync(dirname(LOG_FILE), { recursive: true });
    writeFileSync(LOG_FILE, line + "\n", { flag: "a" });
  } catch {}
}

function arg(name, def) {
  const i = process.argv.indexOf(name);
  return i >= 0 && process.argv[i + 1] ? process.argv[i + 1] : def;
}
function cstHHMM() {
  const fmt = new Intl.DateTimeFormat("en-US", {
    timeZone: "America/Chicago", hour: "2-digit", minute: "2-digit", hour12: false,
  });
  const parts = fmt.formatToParts(new Date());
  const h = parts.find((p) => p.type === "hour").value.padStart(2, "0");
  const m = parts.find((p) => p.type === "minute").value.padStart(2, "0");
  return (h === "24" ? "00" : h) + m;
}

const slotFile = (slot) => join(STATE_DIR, `slot-${slot}.json`);
function readClaim(slot) {
  try { return JSON.parse(readFileSync(slotFile(slot), "utf8")); }
  catch { return null; }
}
function writeClaim(slot, obj) {
  mkdirSync(STATE_DIR, { recursive: true });
  writeFileSync(slotFile(slot), JSON.stringify(obj, null, 2));
}

// A slot is busy when its own claim is live, or when a direct-ACP lane
// (agy-lane-launch.mjs) currently holds the slot — the two mechanisms
// must never double-launch the same slot during the transition.
function slotBusy(slot) {
  const now = Date.now();
  const claim = readClaim(slot);
  if (claim && !claim.endedAt) {
    if (now - Date.parse(claim.claimedAt) < SLOT_MAX_AGE_MS) {
      return `automation claim ${claim.key} since ${claim.claimedAt}`;
    }
  }
  try {
    for (const f of readdirSync(STATE_DIR)) {
      if (!f.endsWith(".json") || f.startsWith("slot-")) continue;
      let s;
      try { s = JSON.parse(readFileSync(join(STATE_DIR, f), "utf8")); } catch { continue; }
      if (s.slot === slot && s.status === "running" &&
          now - Date.parse(s.startedAt) < SLOT_MAX_AGE_MS) {
        return `acp lane ${s.key} since ${s.startedAt}`;
      }
    }
  } catch {}
  return null;
}

async function main() {
  if (process.argv.includes("--status")) {
    let printed = false;
    for (let n = 0; n < 64; n++) {
      const c = readClaim(n);
      if (c) { console.log(`slot ${n}:`, JSON.stringify(c)); printed = true; }
    }
    if (!printed) console.log("no slot claims");
    return;
  }

  const releaseSlot = arg("--release", null);
  if (releaseSlot !== null) {
    const slot = parseInt(releaseSlot, 10);
    const claim = readClaim(slot) || { slot, claimedAt: new Date().toISOString() };
    claim.endedAt = new Date().toISOString();
    claim.releasedByLane = true;
    writeClaim(slot, claim);
    log(`slot ${slot} released by lane`, claim.key || "");
    return;
  }

  const slot = parseInt(arg("--slot", process.env.AGY_LANE_SLOT || ""), 10);
  if (!Number.isFinite(slot)) { log("ERROR no --slot given"); process.exit(2); }
  const promptFile = arg("--prompt-file", join(process.cwd(), "prompt.txt"));

  const busy = slotBusy(slot);
  if (busy) { log(`slot ${slot} busy (${busy}); no launch`); return; }

  let prompt;
  try { prompt = readFileSync(promptFile, "utf8"); }
  catch (e) { log(`ERROR cannot read prompt file ${promptFile}: ${e.message}`); process.exit(1); }

  const letter = String.fromCharCode(65 + (slot % 26));
  const key = `${cstHHMM()}-${letter}`;
  prompt = prompt.replaceAll("{{KEY}}", key);
  const claim = {
    slot, key, mechanism: "antigravity-automation",
    claimedAt: new Date().toISOString(), endedAt: null,
  };
  writeClaim(slot, claim);
  log(`slot ${slot} claimed by ${key}; launching conversation`);

  const child = spawn("agentapi", ["new-conversation", `--model=${modelForSlot(slot)}`, "--", prompt], {
    stdio: ["ignore", "pipe", "pipe"],
  });
  let out = "";
  child.stdout.on("data", (d) => { out += d; process.stdout.write(d); });
  child.stderr.on("data", (d) => process.stderr.write(d));
  const code = await new Promise((resolve) => {
    child.on("error", (e) => { log("agentapi spawn error", e.message); resolve(-1); });
    child.on("exit", (c) => resolve(c));
  });

  const done = readClaim(slot) || claim;
  if (!done.endedAt) {
    done.endedAt = new Date().toISOString();
    done.agentapiExit = code;
    const m = out.match(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i);
    if (m) done.conversationId = m[0];
    writeClaim(slot, done);
  }
  log(`slot ${slot} lane ${key} ended (agentapi exit ${code})`);
}

main().catch((e) => { log("ERROR", e.message); process.exit(1); });
