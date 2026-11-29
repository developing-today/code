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
// Usage:
//   node agy-lane-launch.mjs --slot <n> --letter <L> --key <HHMM-L>
//        --effort <medium|low> [--failure-lane] [--dry-run]
// Runs on the laptop. Zero dependencies. Node >= 18.
import { spawn, execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, existsSync, mkdirSync } from "node:fs";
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
const DRY = process.argv.includes("--dry-run");

function argVal(name, def) {
  const i = process.argv.indexOf(name);
  return i >= 0 && process.argv[i + 1] ? process.argv[i + 1] : def;
}
const SLOT = parseInt(argVal("--slot", "0"), 10);
const LETTER = argVal("--letter", String.fromCharCode(65 + (SLOT % 26)));
const KEY = argVal("--key", `AGY-${LETTER}`);
const EFFORT = argVal("--effort", "medium");
const FAILURE_LANE = process.argv.includes("--failure-lane");
const WORKTREE = argVal("--worktree", join(HOME, "git", `wt-agy-lane-${LETTER.toLowerCase()}`));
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
  if (!existsSync(WORKTREE)) {
    execFileSync("git", ["-C", join(HOME, "git/code"), "worktree", "add", WORKTREE, "origin/main"], { stdio: "pipe" });
    log("created worktree", WORKTREE);
  }
  const brief = buildBrief();
  writeState({
    key: KEY, slot: SLOT, letter: LETTER, effort: EFFORT,
    failureLane: FAILURE_LANE, mechanism: "acp-direct",
    worktree: WORKTREE, pid: process.pid,
    startedAt: new Date().toISOString(), status: "running", prompts: 0,
  });
  if (DRY) { log("dry-run: brief built", brief.length, "chars; not launching"); writeState({ status: "dry-run" }); return; }

  const lane = new AcpLane();
  const started = Date.now();
  let allText = "";
  try {
    await lane.start();
    writeState({ sessionId: lane.sessionId });
    let text = brief;
    for (let n = 1; n <= MAX_PROMPTS; n++) {
      log(`prompt ${n} (${text.length} chars)`);
      const { text: out } = await lane.prompt(text);
      allText += out + "\n";
      writeState({ prompts: n, lastPromptAt: new Date().toISOString() });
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
    writeState({ status: "failed", endedAt: new Date().toISOString(), error: String(e.message || e) });
    log("ERROR", e.message);
    process.exitCode = 1;
  } finally {
    lane.close();
  }
}

main().catch((e) => { log("ERROR", e.message); process.exit(1); });
