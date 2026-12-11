// agy-lane-launch.mjs — launches ONE fleet lane directly against
// Antigravity over native ACP (`agy acp` on stdio). FALLBACK mechanism
// for the scheduled lanes: Drew's first choice is Antigravity's own
// scheduled tasks (see agy-lane-automations.mjs); this launcher is the
// mechanism if the scheduled-tasks API cannot carry the lanes, and the
// process agy-lane-keeper.mjs (systemd timer) tops up with.
//
// The launch path is exactly: this process -> `agy acp` -> the lane.
// No OpenCode server, no OpenChamber, no OpenAI bridge. The ACP
// handling mirrors bin/agy-acp-bridge.mjs (same initialize /
// session/new / set_mode / set_model / prompt flow, same
// permission auto-allow), minus the HTTP layer.
//
// One lane = one ACP session in the lane's own worktree. The first
// prompt is the lane brief; if it resolves without the LANE COMPLETE
// marker and budget remains, a continuation prompt is sent (an ACP
// turn can end before the 3-PR bar is met). Lane state is written to
// ~/.local/state/fleet/agy-lanes/<key>.json (the keeper reads these)
// and the transcript accumulates in <key>.log beside it.
//
// Credits circuit breaker: if a prompt comes back with the
// AI-credits-exhausted error ("Your AI credits balance is too low to
// continue"), the lane ends immediately with the distinct end-reason
// `credits-exhausted` (state status `credits-exhausted`, not a generic
// completion) and arms the shared hold file
// ~/.local/state/fleet/agy-lanes/credits-hold.json. While the hold is
// active the keeper launches nothing except one probe lane per
// cooldown (see agy-lane-keeper.mjs). A probe lane (keeper-launched
// with --probe) that gets a real answer clears the hold. Deleting the
// hold file by hand also clears the breaker.
//
// Usage:
//   node agy-lane-launch.mjs --slot <n> --letter <L> --key <HHMM-L>
//        --effort <medium|low> [--worktree <path>] [--failure-lane]
//        [--probe] [--dry-run]. Parse strictly before side effects (#3352).
// Runs on the laptop. Zero dependencies. Node >= 18.
import { spawn, execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, existsSync, mkdirSync, unlinkSync } from "node:fs";
import { homedir } from "node:os";
import { join, dirname } from "node:path";

const HOME = homedir();
const HERE = dirname(new URL(import.meta.url).pathname);
const AGY = process.env.AGY_BIN || "/etc/profiles/per-user/user/bin/agy";
const STATE_DIR = join(HOME, ".local/state/fleet/agy-lanes");
const TEMPLATE = join(HERE, "lane-brief-template.txt");
const MAX_PROMPTS = Number(process.env.AGY_LANE_MAX_PROMPTS || 12);
const PROMPT_CAP_MS = Number(process.env.AGY_LANE_PROMPT_CAP_MS || 2 * 3600 * 1000);
const TOTAL_CAP_MS = 12 * 3600 * 1000;
const HOLD_FILE = join(STATE_DIR, "credits-hold.json");
const CREDITS_RE = /AI credits balance is too low/i;

const USAGE = "Usage: node agy-lane-launch.mjs --slot <n> --letter <A..Z> --key <id> --effort <medium|low> [--worktree <path>] [--failure-lane] [--probe] [--dry-run]";
const VALUE_OPTIONS = new Set(["--slot", "--letter", "--key", "--effort", "--worktree"]);
const BOOLEAN_OPTIONS = new Set(["--failure-lane", "--probe", "--dry-run"]);

function parseArgs(argv) {
  const values = {};
  const seen = new Set();
  for (let i = 0; i < argv.length; i++) {
    const token = argv[i];
    if (!token.startsWith("--")) throw new Error(`unexpected argument: ${token}`);
    const equals = token.indexOf("=");
    const name = equals < 0 ? token : token.slice(0, equals);
    const inline = equals < 0 ? null : token.slice(equals + 1);
    if (seen.has(name)) throw new Error(`${name} was given more than once`);
    if (BOOLEAN_OPTIONS.has(name)) {
      if (inline !== null) throw new Error(`${name} does not take a value`);
      seen.add(name);
      values[name] = true;
      continue;
    }
    if (!VALUE_OPTIONS.has(name)) throw new Error(`unrecognised argument: ${token}`);
    const value = inline === null ? argv[++i] : inline;
    if (value === undefined || value === "" || value.startsWith("--")) {
      throw new Error(`${name} needs a value`);
    }
    seen.add(name);
    values[name] = value;
  }

  for (const required of ["--slot", "--letter", "--key", "--effort"]) {
    if (!seen.has(required)) throw new Error(`${required} is required`);
  }
  if (!/^\d+$/.test(values["--slot"]) || !Number.isSafeInteger(Number(values["--slot"]))) {
    throw new Error("--slot must be a non-negative integer");
  }
  if (!/^[A-Z]$/.test(values["--letter"])) throw new Error("--letter must be one uppercase letter A-Z");
  if (!values["--key"].trim()) throw new Error("--key must not be empty");
  if (!["medium", "low"].includes(values["--effort"])) throw new Error("--effort must be medium or low");

  return {
    slot: Number(values["--slot"]),
    letter: values["--letter"],
    key: values["--key"],
    effort: values["--effort"],
    worktree: values["--worktree"] || join(HOME, "git", `wt-agy-lane-${values["--letter"].toLowerCase()}`),
    failureLane: Boolean(values["--failure-lane"]),
    probe: Boolean(values["--probe"]),
    dryRun: Boolean(values["--dry-run"]),
  };
}

let OPTIONS;
try {
  OPTIONS = parseArgs(process.argv.slice(2));
} catch (error) {
  console.error(`[agy-lane-launch] usage error: ${error.message}\n${USAGE}`);
  process.exit(2);
}

const { slot: SLOT, letter: LETTER, key: KEY, effort: EFFORT, worktree: WORKTREE } = OPTIONS;
const FAILURE_LANE = OPTIONS.failureLane;
const PROBE = OPTIONS.probe;
const DRY = OPTIONS.dryRun;
const STATE_FILE = join(STATE_DIR, `${KEY}.json`);
const LOG_FILE = join(STATE_DIR, `${KEY}.log`);

function log(...a) {
  const line = new Date().toISOString() + ` [agy-lane-launch ${KEY}] ` + a.join(" ");
  console.log(line);
  try {
    mkdirSync(STATE_DIR, { recursive: true });
    writeFileSync(LOG_FILE, line + "\n", { flag: "a" });
  } catch {}
}
function writeState(patch) {
  let s = {};
  try { s = JSON.parse(readFileSync(STATE_FILE, "utf8")); } catch {}
  Object.assign(s, patch);
  mkdirSync(STATE_DIR, { recursive: true });
  writeFileSync(STATE_FILE, JSON.stringify(s, null, 2));
}

// ---------- credits circuit breaker (shared with the keeper) ----------
function creditsSnippet(text) {
  const m = String(text).match(/[^\n]*AI credits balance is too low[^\n]*/i);
  return (m ? m[0] : String(text)).trim().slice(0, 200);
}
function armCreditsHold(snippet) {
  let prev = {};
  try { prev = JSON.parse(readFileSync(HOLD_FILE, "utf8")); } catch {}
  const hold = {
    since: new Date().toISOString(),
    error: snippet,
    armedBy: KEY,
    lastProbeAt: null,
  };
  // Preserve the keeper's notify throttle across re-arms.
  if (prev.lastNotifiedAt) hold.lastNotifiedAt = prev.lastNotifiedAt;
  if (prev.lastNotifyAttemptAt) hold.lastNotifyAttemptAt = prev.lastNotifyAttemptAt;
  try {
    mkdirSync(STATE_DIR, { recursive: true });
    writeFileSync(HOLD_FILE, JSON.stringify(hold, null, 2));
  } catch {}
}
function clearCreditsHold() {
  try {
    if (existsSync(HOLD_FILE)) { unlinkSync(HOLD_FILE); return true; }
  } catch {}
  return false;
}
function creditsExit(lane, snippet) {
  armCreditsHold(snippet);
  writeState({
    status: "credits-exhausted", endReason: "credits-exhausted",
    endedAt: new Date().toISOString(), error: snippet,
  });
  log("CREDITS EXHAUSTED — lane ended, credits hold armed:", snippet);
  lane.close();
}

function buildBrief() {
  const role = FAILURE_LANE
    ? "ROLE: you are this pool's FAILURE LANE. Before drawing fresh items, re-verify stalled work: open PRs in the four fleet repos with no activity in 48+ hours and issues whose last agent note reports a blocker — re-check each blocker against live state, merge what now verifies, and post a dated re-check note on each item you touch. Then draw fresh work as normal to reach the bar.\n"
    : "";
  return readFileSync(TEMPLATE, "utf8")
    .replaceAll("{{KEY}}", KEY)
    .replaceAll("{{LETTER}}", LETTER)
    .replaceAll("{{SLOT}}", String(SLOT))
    .replaceAll("{{WORKTREE}}", WORKTREE)
    .replaceAll("{{EFFORT}}", EFFORT)
    .replaceAll("{{ROLE_SECTION}}", role)
    .replaceAll("{{RELEASE_SECTION}}", "");
}

// ---------- ACP client over stdio (mirrors agy-acp-bridge.mjs) ----------
class AcpLane {
  constructor() {
    this.buf = "";
    this.nextId = 1;
    this.pending = new Map();
    this.sessionId = null;
    this.chunkHandler = null;
    this.dead = false;
  }
  async start() {
    const agyBin = existsSync(AGY) ? AGY : "agy";
    this.proc = spawn(agyBin, ["acp"], { cwd: WORKTREE, stdio: ["pipe", "pipe", "pipe"] });
    this.proc.stdout.on("data", (d) => this.onData(d));
    this.proc.stderr.on("data", (d) => process.stderr.write(`[agy ${KEY}] ${d}`));
    this.proc.on("exit", (code) => {
      this.dead = true;
      for (const { reject } of this.pending.values())
        reject(new Error(`agy exited (${code})`));
      this.pending.clear();
    });
    const init = await this.request("initialize", {
      protocolVersion: 1,
      clientCapabilities: { fs: { readTextFile: false, writeTextFile: false }, terminal: false },
      clientInfo: { name: "agy-lane-launch", version: "1.0" },
    });
    if (!init || init.error) throw new Error("ACP initialize failed");
    const created = await this.request("session/new", {
      cwd: WORKTREE, mcpServers: [],
    });
    if (!created || created.error || !created.sessionId)
      throw new Error("ACP session/new failed: " + JSON.stringify(created).slice(0, 300));
    this.sessionId = created.sessionId;
    await this.request("session/set_mode", {
      sessionId: this.sessionId, modeId: "auto",
    }).catch(() => {});
    await this.request("session/set_model", {
      sessionId: this.sessionId, modelId: `gemini-4-hydrogen-${EFFORT}`,
    });
    log("session started", this.sessionId, `gemini-4-hydrogen-${EFFORT}`);
  }
  onData(d) {
    this.buf += d.toString("utf8");
    let idx;
    while ((idx = this.buf.indexOf("\n")) >= 0) {
      const line = this.buf.slice(0, idx).trim();
      this.buf = this.buf.slice(idx + 1);
      if (!line) continue;
      let msg;
      try { msg = JSON.parse(line); } catch { continue; }
      this.onMessage(msg);
    }
  }
  onMessage(msg) {
    if (msg.id !== undefined && (msg.result !== undefined || msg.error)) {
      const p = this.pending.get(msg.id);
      if (p) {
        this.pending.delete(msg.id);
        if (msg.error) p.reject(new Error(JSON.stringify(msg.error).slice(0, 300)));
        else p.resolve(msg.result);
      }
      return;
    }
    if (msg.method && msg.id !== undefined) {
      if (msg.method === "session/request_permission") {
        const opts = (msg.params && msg.params.options) || [];
        const pick =
          opts.find((o) => o.kind === "allow_always") ||
          opts.find((o) => o.kind === "allow_once") ||
          opts[0];
        this.send({
          jsonrpc: "2.0", id: msg.id,
          result: { outcome: { outcome: "selected", optionId: pick ? pick.optionId : "allow" } },
        });
      } else {
        this.send({
          jsonrpc: "2.0", id: msg.id,
          error: { code: -32601, message: "not supported by lane launcher" },
        });
      }
      return;
    }
    if (msg.method === "session/update" && this.chunkHandler) {
      const u = (msg.params && msg.params.update) || {};
      if (u.sessionUpdate === "agent_message_chunk" && u.content && u.content.type === "text") {
        this.chunkHandler(u.content.text);
      }
    }
  }
  send(obj) { this.proc.stdin.write(JSON.stringify(obj) + "\n"); }
  request(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.send({ jsonrpc: "2.0", id, method, params });
    });
  }
  prompt(text) {
    return new Promise((resolve, reject) => {
      let full = "";
      this.chunkHandler = (t) => {
        full += t;
        try { writeFileSync(LOG_FILE, t, { flag: "a" }); } catch {}
      };
      const cap = setTimeout(() => {
        this.chunkHandler = null;
        reject(new Error(`prompt exceeded ${PROMPT_CAP_MS}ms cap`));
      }, PROMPT_CAP_MS);
      this.request("session/prompt", {
        sessionId: this.sessionId,
        prompt: [{ type: "text", text }],
      }).then((res) => {
        clearTimeout(cap);
        this.chunkHandler = null;
        resolve({ res: res || {}, text: full });
      }).catch((e) => {
        clearTimeout(cap);
        this.chunkHandler = null;
        reject(e);
      });
    });
  }
  close() { try { this.proc.kill(); } catch {} }
}

async function main() {
  // A dry run may read the brief template, but it must not create a
  // worktree or state/log files, even when the worktree is absent.
  if (DRY) {
    const brief = buildBrief();
    console.log(`[agy-lane-launch ${KEY}] dry-run: brief built ${brief.length} chars; not launching or writing state`);
    return;
  }
  if (!existsSync(WORKTREE)) {
    execFileSync("git", ["-C", join(HOME, "git/code"), "worktree", "add", WORKTREE, "origin/main"], { stdio: "pipe" });
    log("created worktree", WORKTREE);
  }
  const brief = buildBrief();
  writeState({
    key: KEY, slot: SLOT, letter: LETTER, effort: EFFORT,
    failureLane: FAILURE_LANE, probe: PROBE, mechanism: "acp-direct",
    worktree: WORKTREE, pid: process.pid,
    startedAt: new Date().toISOString(), status: "running", prompts: 0,
  });

  const lane = new AcpLane();
  const started = Date.now();
  let allText = "";
  try {
    await lane.start();
    writeState({ sessionId: lane.sessionId });
    let text = brief;
    let probeCleared = false;
    for (let n = 1; n <= MAX_PROMPTS; n++) {
      log(`prompt ${n} (${text.length} chars)`);
      let out;
      try {
        ({ text: out } = await lane.prompt(text));
      } catch (e) {
        if (CREDITS_RE.test(String((e && e.message) || e))) {
          creditsExit(lane, creditsSnippet((e && e.message) || e));
          return;
        }
        throw e;
      }
      allText += out + "\n";
      writeState({ prompts: n, lastPromptAt: new Date().toISOString() });
      if (CREDITS_RE.test(out)) {
        creditsExit(lane, creditsSnippet(out));
        return;
      }
      if (PROBE && !probeCleared) {
        // A probe that gets a real answer has proven credits work
        // again: clear the hold so the keeper resumes normal top-up.
        probeCleared = true;
        if (clearCreditsHold()) log("probe answered cleanly — credits hold cleared");
      }
      if (allText.includes("LANE COMPLETE")) {
        writeState({ status: "complete", endedAt: new Date().toISOString() });
        log("LANE COMPLETE after", n, "prompt(s)");
        lane.close();
        return;
      }
      if (Date.now() - started > TOTAL_CAP_MS) { log("total cap reached"); break; }
      text =
        "Continue the lane procedure from the original brief: keep drawing work " +
        "(queue, then shortlist, then scan the next 200 issues) until you have " +
        "completed at least 3 real work PRs, then give your final summary ending " +
        "with the line LANE COMPLETE. Do not stop early because one surface is empty.";
    }
    writeState({ status: "ended", endedAt: new Date().toISOString() });
    log("lane ended without LANE COMPLETE (budget exhausted)");
  } catch (e) {
    if (CREDITS_RE.test(String((e && e.message) || e))) {
      creditsExit(lane, creditsSnippet((e && e.message) || e));
      return;
    }
    writeState({ status: "failed", endedAt: new Date().toISOString(), error: String(e.message || e) });
    log("ERROR", e.message);
    process.exitCode = 1;
  } finally {
    lane.close();
  }
}

main().catch((e) => { log("ERROR", e.message); process.exit(1); });
