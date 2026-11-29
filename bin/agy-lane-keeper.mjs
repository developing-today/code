// agy-lane-keeper.mjs — keeps the direct Antigravity lane pool at its
// target. DIRECT EDITION (2026-11-29 design change): the keeper no
// longer launches or counts OpenCode sessions. It tops up DIRECT agy
// lanes (bin/agy-lane-launch.mjs, native ACP) and reads lane state
// from ~/.local/state/fleet/agy-lanes/. It also treats live
// Antigravity-automation slot claims (agy-lane-fire.mjs) as occupying
// their slots, so the two mechanisms never double-launch a slot while
// both exist.
//
// Drew's first choice for scheduling is Antigravity's own scheduled
// tasks (bin/agy-lane-automations.mjs). This keeper + the systemd
// agy-lane-keeper.timer is the fallback scheduler — "systemd timer for
// now" — and the top-up driver if the scheduled-tasks API cannot
// carry the lanes. If automations are carrying the pool, disable this
// timer; the slot-claim check above keeps a stray run harmless anyway.
//
// Target: ~/.config/fleet/agy-lanes-target (one integer; default 8).
// Drew changes it by editing that file (or asking the fleet to). The
// keeper tops the pool up when below target and NEVER kills a lane:
// lowering the target only stops new launches; running lanes finish
// their 3-PR bar. A lane occupies its slot until its state reads
// complete/ended/failed, its process dies, or it is 12h old.
//
// Runs on the laptop (systemd user timer, every ~5 min; also runnable
// by hand: `node agy-lane-keeper.mjs [--dry-run]`).
import { spawn } from "node:child_process";
import {
  readFileSync, writeFileSync, existsSync, mkdirSync, readdirSync, openSync,
} from "node:fs";
import { homedir } from "node:os";
import { join, dirname } from "node:path";

const HOME = homedir();
const HERE = dirname(new URL(import.meta.url).pathname);
const TARGET_FILE = join(HOME, ".config/fleet/agy-lanes-target");
const KEEPER_STATE = join(HOME, ".local/state/fleet/agy-lane-keeper-state.json");
const LOG_FILE = join(HOME, ".local/state/fleet/agy-lane-keeper.log");
const LANE_DIR = join(HOME, ".local/state/fleet/agy-lanes");
const LAUNCHER = join(HERE, "agy-lane-launch.mjs");
const SLOT_MAX_AGE_MS = 12 * 3600 * 1000;
const DRY = process.argv.includes("--dry-run");

function log(...a) {
  const line = new Date().toISOString() + " [agy-lane-keeper] " + a.join(" ");
  console.log(line);
  try {
    mkdirSync(dirname(LOG_FILE), { recursive: true });
    writeFileSync(LOG_FILE, line + "\n", { flag: "a" });
  } catch {}
}

function readTarget() {
  try {
    const n = parseInt(readFileSync(TARGET_FILE, "utf8").trim(), 10);
    if (Number.isFinite(n) && n >= 0 && n <= 64) return n;
  } catch {}
  return 8;
}
function readState() {
  try { return JSON.parse(readFileSync(KEEPER_STATE, "utf8")); }
  catch { return { date: "", launchedToday: 0 }; }
}
function writeState(s) {
  mkdirSync(dirname(KEEPER_STATE), { recursive: true });
  writeFileSync(KEEPER_STATE, JSON.stringify(s, null, 2));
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
function cstDate() {
  return new Intl.DateTimeFormat("en-CA", { timeZone: "America/Chicago" }).format(new Date());
}
function pidAlive(pid) {
  if (!pid) return false;
  try { process.kill(pid, 0); return true; } catch { return false; }
}

// Occupied slots: from direct-lane state files (status running, pid
// alive, < 12h) and from automation slot claims (not ended, < 12h).
function occupiedSlots() {
  const now = Date.now();
  const occ = new Map(); // slot -> description
  let files = [];
  try { files = readdirSync(LANE_DIR); } catch {}
  for (const f of files) {
    if (!f.endsWith(".json")) continue;
    let s;
    try { s = JSON.parse(readFileSync(join(LANE_DIR, f), "utf8")); } catch { continue; }
    if (f.startsWith("slot-")) {
      if (!s.endedAt && now - Date.parse(s.claimedAt) < SLOT_MAX_AGE_MS) {
        occ.set(s.slot, `automation ${s.key}`);
      }
      continue;
    }
    if (s.status === "running" && now - Date.parse(s.startedAt) < SLOT_MAX_AGE_MS && pidAlive(s.pid)) {
      occ.set(s.slot, `acp lane ${s.key}`);
    }
  }
  return occ;
}

async function main() {
  const target = readTarget();
  const occ = occupiedSlots();
  const details = [...occ.entries()].map(([s, d]) => `slot ${s}: ${d}`);
  log(`target=${target} occupying=${occ.size} [${details.join("; ") || "none"}]`);
  if (occ.size >= target) { log("no top-up needed"); return; }

  const state = readState();
  const today = cstDate();
  if (state.date !== today) { state.date = today; state.launchedToday = 0; }

  for (let slot = 0; slot < target; slot++) {
    if (occ.has(slot)) continue;
    const letter = String.fromCharCode(65 + (slot % 26));
    const key = `${cstHHMM()}-${letter}${state.launchedToday > 25 ? "-" + state.launchedToday : ""}`;
    const effort = slot < Math.ceil(target * 0.6) ? "medium" : "low";
    const isFailureLane = slot === target - 1;
    const args = [
      LAUNCHER,
      "--slot", String(slot),
      "--letter", letter,
      "--key", key,
      "--effort", effort,
    ];
    if (isFailureLane) args.push("--failure-lane");
    if (DRY) {
      log("dry-run would launch", key, `slot ${slot}`, effort, isFailureLane ? "(failure lane)" : "");
      state.launchedToday++;
      continue;
    }
    mkdirSync(LANE_DIR, { recursive: true });
    const out = openSync(join(LANE_DIR, `${key}.stdout.log`), "a");
    const child = spawn(process.execPath, args, {
      detached: true, stdio: ["ignore", out, out],
    });
    child.unref();
    state.launchedToday++;
    log("launched", key, `slot ${slot}`, effort, "pid", child.pid, isFailureLane ? "(failure lane)" : "");
    await new Promise((r) => setTimeout(r, 3000));
  }
  writeState(state);
}

main().catch((e) => { log("ERROR", e.message); process.exit(1); });
