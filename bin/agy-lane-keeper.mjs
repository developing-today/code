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
// Credits circuit breaker: when a lane hits the AI-credits-exhausted
// error it arms ~/.local/state/fleet/agy-lanes/credits-hold.json (see
// agy-lane-launch.mjs). While that file exists the keeper launches
// NOTHING except, once the 6h cooldown has elapsed and no probe is in
// flight, exactly ONE probe lane; a probe that answers cleanly clears
// the hold (the launcher deletes the file), a probe that hits the
// credits error again re-arms it with a fresh cooldown. MANUAL CLEAR:
// deleting credits-hold.json is sufficient — the keeper resumes
// normal top-up on its next tick. While held, the keeper posts a
// throttled status comment on developing-today/code#16612 (at most
// once per 6h, tracked as lastNotifiedAt inside the hold file) and a
// one-off recovery comment when the hold clears.
//
// Runs on the laptop (systemd user timer, every ~5 min; also runnable
// by hand: `node agy-lane-keeper.mjs [--dry-run]`). Parse strictly
// before reading state, spawning lanes or writing files (#3352).
import { spawn, execFileSync } from "node:child_process";
import {
  readFileSync, writeFileSync, existsSync, mkdirSync, readdirSync, openSync,
} from "node:fs";
import { homedir } from "node:os";
import { join, dirname } from "node:path";

const USAGE = "Usage: node agy-lane-keeper.mjs [--dry-run]";
function parseArgs(argv) {
  const seen = new Set();
  const options = { dryRun: false };
  for (const token of argv) {
    if (token !== "--dry-run") throw new Error(`unrecognised argument: ${token}`);
    if (seen.has(token)) throw new Error(`${token} was given more than once`);
    seen.add(token);
    options.dryRun = true;
  }
  return options;
}

let OPTIONS;
try {
  OPTIONS = parseArgs(process.argv.slice(2));
} catch (error) {
  console.error(`[agy-lane-keeper] usage error: ${error.message}\n${USAGE}`);
  process.exit(2);
}

const HOME = homedir();
const HERE = dirname(new URL(import.meta.url).pathname);
const TARGET_FILE = join(HOME, ".config/fleet/agy-lanes-target");
const KEEPER_STATE = join(HOME, ".local/state/fleet/agy-lane-keeper-state.json");
const LOG_FILE = join(HOME, ".local/state/fleet/agy-lane-keeper.log");
const LANE_DIR = join(HOME, ".local/state/fleet/agy-lanes");
const LAUNCHER = join(HERE, "agy-lane-launch.mjs");
const SLOT_MAX_AGE_MS = 12 * 3600 * 1000;
const HOLD_FILE = join(LANE_DIR, "credits-hold.json");
const HOLD_COOLDOWN_MS = 6 * 3600 * 1000; // one probe lane per 6h while held
const PROBE_RETRY_MS = 3600 * 1000; // an inconclusive probe retries after 1h
const NOTIFY_INTERVAL_MS = Math.min(HOLD_COOLDOWN_MS, 6 * 3600 * 1000); // hold notice at most every 6h
const NOTIFY_RETRY_MS = 30 * 60 * 1000; // a failed notice retries after 30m
const FLEET_BIN = process.env.FLEET_BIN || join(HOME, ".local/bin/fleet");
const ISSUE_REPO = "developing-today/code";
const ISSUE_NUM = "16612";
const DRY = OPTIONS.dryRun;

function log(...a) {
  const line = new Date().toISOString() + " [agy-lane-keeper] " + a.join(" ");
  console.log(line);
  try {
    if (DRY) return;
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
  if (DRY) return;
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

// ---------- credits circuit breaker ----------
function readHold() {
  try {
    const h = JSON.parse(readFileSync(HOLD_FILE, "utf8"));
    if (h && typeof h === "object" && h.since) return h;
  } catch {}
  return null;
}
function writeHold(h) {
  if (DRY) return;
  mkdirSync(LANE_DIR, { recursive: true });
  writeFileSync(HOLD_FILE, JSON.stringify(h, null, 2));
}
function probeInFlight() {
  let files = [];
  try { files = readdirSync(LANE_DIR); } catch { return false; }
  const now = Date.now();
  for (const f of files) {
    if (!f.endsWith(".json") || f.startsWith("slot-")) continue;
    let s;
    try { s = JSON.parse(readFileSync(join(LANE_DIR, f), "utf8")); } catch { continue; }
    if (s.probe && s.status === "running" && pidAlive(s.pid) &&
        now - Date.parse(s.startedAt) < SLOT_MAX_AGE_MS) return true;
  }
  return false;
}
function postIssueComment(body) {
  try {
    execFileSync(FLEET_BIN, ["gh", "issue", "comment", ISSUE_NUM, "--repo", ISSUE_REPO, "--body", body], {
      timeout: 60000, stdio: "pipe",
    });
    return true;
  } catch (e) {
    log("issue comment failed:", String((e && e.message) || e).slice(0, 200));
    return false;
  }
}
function nextProbeMs(hold, sinceMs) {
  const lastProbeMs = hold.lastProbeAt ? Date.parse(hold.lastProbeAt) : 0;
  if (lastProbeMs && lastProbeMs >= sinceMs) return lastProbeMs + PROBE_RETRY_MS;
  return sinceMs + HOLD_COOLDOWN_MS;
}
function maybeNotifyHold(hold, nextProbe) {
  const now = Date.now();
  const lastOk = hold.lastNotifiedAt ? Date.parse(hold.lastNotifiedAt) : 0;
  if (now - lastOk < NOTIFY_INTERVAL_MS) return;
  const lastTry = hold.lastNotifyAttemptAt ? Date.parse(hold.lastNotifyAttemptAt) : 0;
  if (now - lastTry < NOTIFY_RETRY_MS) return;
  hold.lastNotifyAttemptAt = new Date(now).toISOString();
  writeHold(hold);
  const ok = postIssueComment(
    `AGY lanes held — credits breaker tripped since ${hold.since}, next probe at ${new Date(nextProbe).toISOString()}. ` +
    `The keeper launches nothing while the hold is active (one probe lane per ${HOLD_COOLDOWN_MS / 3600000}h cooldown). ` +
    `To clear by hand: delete ~/.local/state/fleet/agy-lanes/credits-hold.json on the laptop.`
  );
  if (ok) {
    hold.lastNotifiedAt = new Date().toISOString();
    writeHold(hold);
    log("credits hold notice posted to #" + ISSUE_NUM);
  } else {
    log("credits hold notice FAILED to post (retry after backoff)");
  }
}

async function launchSlot(slot, state, target, { probe = false } = {}) {
  const letter = String.fromCharCode(65 + (slot % 26));
  const key = `${cstHHMM()}-${letter}${state.launchedToday > 25 ? "-" + state.launchedToday : ""}`;
  const effort = slot < Math.ceil(target * 0.6) ? "medium" : "low";
  const isFailureLane = !probe && slot === target - 1;
  const args = [
    LAUNCHER,
    "--slot", String(slot),
    "--letter", letter,
    "--key", key,
    "--effort", effort,
  ];
  if (isFailureLane) args.push("--failure-lane");
  if (probe) args.push("--probe");
  if (DRY) {
    log("dry-run would launch", key, `slot ${slot}`, effort,
      probe ? "(credits probe)" : isFailureLane ? "(failure lane)" : "");
    state.launchedToday++;
    return;
  }
  mkdirSync(LANE_DIR, { recursive: true });
  const out = openSync(join(LANE_DIR, `${key}.stdout.log`), "a");
  const child = spawn(process.execPath, args, {
    detached: true, stdio: ["ignore", out, out],
  });
  child.unref();
  state.launchedToday++;
  log("launched", key, `slot ${slot}`, effort, "pid", child.pid,
    probe ? "(credits probe)" : isFailureLane ? "(failure lane)" : "");
  await new Promise((r) => setTimeout(r, 3000));
}

async function handleHold(hold, occ, target, state) {
  const now = Date.now();
  const sinceMs = Date.parse(hold.since) || now;
  if (!DRY) maybeNotifyHold(hold, nextProbeMs(hold, sinceMs));
  if (target <= 0) { log("credits hold active; target is 0 — launching nothing"); return; }
  if (now < sinceMs + HOLD_COOLDOWN_MS) {
    log(`credits hold active since ${hold.since}; next probe at ${new Date(nextProbeMs(hold, sinceMs)).toISOString()}; launching nothing`);
    return;
  }
  if (probeInFlight()) {
    log("credits hold: probe lane still in flight; launching nothing");
    return;
  }
  const lastProbeMs = hold.lastProbeAt ? Date.parse(hold.lastProbeAt) : 0;
  if (lastProbeMs && now < lastProbeMs + PROBE_RETRY_MS) {
    log(`credits hold: last probe at ${hold.lastProbeAt} was inconclusive; next probe at ${new Date(nextProbeMs(hold, sinceMs)).toISOString()}; launching nothing`);
    return;
  }
  let probeSlot = -1;
  for (let slot = 0; slot < target; slot++) {
    if (!occ.has(slot)) { probeSlot = slot; break; }
  }
  if (probeSlot < 0) { log("credits hold: no free slot for a probe; launching nothing"); return; }
  if (!DRY) {
    hold.lastProbeAt = new Date(now).toISOString();
    writeHold(hold);
  }
  log(`credits hold: cooldown elapsed — launching single probe lane on slot ${probeSlot}`);
  await launchSlot(probeSlot, state, target, { probe: true });
}

async function main() {
  const target = readTarget();
  const occ = occupiedSlots();
  const details = [...occ.entries()].map(([s, d]) => `slot ${s}: ${d}`);
  log(`target=${target} occupying=${occ.size} [${details.join("; ") || "none"}]`);

  const state = readState();
  const today = cstDate();
  if (state.date !== today) { state.date = today; state.launchedToday = 0; }

  const hold = readHold();
  if (hold) {
    if (!state.holdActive) { state.holdActive = true; state.holdSince = hold.since || null; }
    await handleHold(hold, occ, target, state);
    writeState(state);
    return;
  }
  if (state.holdActive) {
    // The hold file vanished: a probe proved credits work again, or
    // someone deleted credits-hold.json by hand (the documented
    // manual clear). Either way the breaker is off — say so once on
    // the tracking issue, then resume normal top-up below.
    state.holdActive = false;
    const heldSince = state.holdSince || "unknown";
    state.holdSince = null;
    log("credits hold cleared — resuming normal top-up");
    if (!DRY) {
      postIssueComment(
        `AGY lanes resumed — credits hold cleared (held since ${heldSince}); keeper top-up to target ${target} resumed.`
      );
    }
    writeState(state);
  }

  if (occ.size >= target) { log("no top-up needed"); writeState(state); return; }

  for (let slot = 0; slot < target; slot++) {
    if (occ.has(slot)) continue;
    await launchSlot(slot, state, target);
  }
  writeState(state);
}

main().catch((e) => { log("ERROR", e.message); process.exit(1); });
