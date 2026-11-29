// agy-lane-keeper.mjs — keeps the Antigravity ACP lane pool at its target.
//
// Target: ~/.config/fleet/agy-lanes-target (one integer; default 8).
// Drew changes it by editing that file (or asking the fleet to). The
// keeper tops the pool up when below target and NEVER kills a lane:
// lowering the target only stops new launches; running lanes finish
// their 3-PR bar. A lane occupies a slot until its final message
// carries the "LANE COMPLETE" marker (or it is 12h old).
//
// Runs on the laptop (systemd user timer, every ~5 min; also runnable
// by hand: `node agy-lane-keeper.mjs [--dry-run]`).
import http from "node:http";
import { readFileSync, writeFileSync, existsSync, mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { join, dirname } from "node:path";
import { execFileSync } from "node:child_process";

const HOME = homedir();
const SERVER = { host: "127.0.0.1", port: 13420 };
const TARGET_FILE = join(HOME, ".config/fleet/agy-lanes-target");
const STATE_FILE = join(HOME, ".local/state/fleet/agy-lane-keeper-state.json");
const LOG_FILE = join(HOME, ".local/state/fleet/agy-lane-keeper.log");
const BRIEF_TEMPLATE = join(dirname(new URL(import.meta.url).pathname), "lane-brief-template.txt");
const DRY = process.argv.includes("--dry-run");

function log(...a) {
  const line = new Date().toISOString() + " [agy-lane-keeper] " + a.join(" ");
  console.log(line);
  try {
    mkdirSync(dirname(LOG_FILE), { recursive: true });
    writeFileSync(LOG_FILE, line + "\n", { flag: "a" });
  } catch {}
}

function serverAuth() {
  const p = join(HOME, ".local/state/opencode/service-prod.json");
  const obj = JSON.parse(readFileSync(p, "utf8"));
  let password = null;
  const walk = (o) => {
    if (!o || typeof o !== "object") return;
    for (const [k, v] of Object.entries(o)) {
      if (typeof v === "string" && /pass/i.test(k) && !password) password = v;
      else walk(v);
    }
  };
  walk(obj);
  if (!password) throw new Error("no password field in service-prod.json");
  return "Basic " + Buffer.from("opencode:" + password).toString("base64");
}

function api(method, path, body, auth, timeoutMs = 30000) {
  return new Promise((resolve, reject) => {
    const req = http.request(
      { host: SERVER.host, port: SERVER.port, path, method,
        headers: { authorization: auth, "content-type": "application/json" },
        timeout: timeoutMs },
      (res) => {
        let data = "";
        res.on("data", (d) => (data += d));
        res.on("end", () => {
          let parsed = null;
          try { parsed = JSON.parse(data); } catch {}
          resolve({ status: res.statusCode, body: parsed, raw: data });
        });
      },
    );
    req.on("timeout", () => { req.destroy(new Error("api timeout")); });
    req.on("error", reject);
    if (body) req.write(JSON.stringify(body));
    req.end();
  });
}

function readTarget() {
  try {
    const n = parseInt(readFileSync(TARGET_FILE, "utf8").trim(), 10);
    if (Number.isFinite(n) && n >= 0 && n <= 64) return n;
  } catch {}
  return 8;
}

function readState() {
  try { return JSON.parse(readFileSync(STATE_FILE, "utf8")); }
  catch { return { date: "", launchedToday: 0 }; }
}
function writeState(s) {
  mkdirSync(dirname(STATE_FILE), { recursive: true });
  writeFileSync(STATE_FILE, JSON.stringify(s, null, 2));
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

async function lastAssistantText(auth, sessionId) {
  const r = await api("GET", `/session/${sessionId}/message`, null, auth);
  if (!Array.isArray(r.body)) return "";
  for (let i = r.body.length - 1; i >= 0; i--) {
    const m = r.body[i];
    if (m.info && m.info.role === "assistant") {
      return (m.parts || []).filter((p) => p.type === "text").map((p) => p.text || "").join("\n");
    }
  }
  return "";
}

async function main() {
  const target = readTarget();
  const auth = serverAuth();
  const sessRes = await api("GET", "/session", null, auth);
  if (!Array.isArray(sessRes.body)) throw new Error("session list failed: " + sessRes.status);
  const lanes = sessRes.body.filter(
    (s) => s.title && s.title.startsWith("AGY-LANE "),
  );
  const now = Date.now();
  let occupying = 0;
  const details = [];
  for (const s of lanes) {
    const created = s.time && s.time.created ? s.time.created : 0;
    if (now - created > 12 * 3600 * 1000) { details.push(`${s.title}: aged-out`); continue; }
    const last = await lastAssistantText(auth, s.id).catch(() => "");
    if (last.includes("LANE COMPLETE")) { details.push(`${s.title}: complete`); continue; }
    occupying++;
    details.push(`${s.title}: occupying`);
  }
  log(`target=${target} lanes=${lanes.length} occupying=${occupying} [${details.join("; ")}]`);
  if (occupying >= target) { log("no top-up needed"); return; }

  const state = readState();
  const today = cstDate();
  if (state.date !== today) { state.date = today; state.launchedToday = 0; }
  const brief = readFileSync(BRIEF_TEMPLATE, "utf8");
  const need = target - occupying;
  for (let i = 0; i < need; i++) {
    const idx = state.launchedToday;
    const letter = String.fromCharCode(65 + (idx % 26));
    const key = `${cstHHMM()}-${letter}`;
    const slot = occupying + i;
    const effort = slot < Math.ceil(target * 0.6) ? "medium" : "low";
    const isFailureLane = slot === target - 1;
    const worktree = join(HOME, "git", `wt-agy-lane-${letter.toLowerCase()}`);
    if (!existsSync(worktree)) {
      execFileSync("git", ["-C", join(HOME, "git/code"), "worktree", "add", worktree, "origin/main"], { stdio: "pipe" });
      log("created worktree", worktree);
    }
    const role = isFailureLane
      ? "\nROLE: you are this run's FAILURE LANE. Before drawing fresh items, re-verify stalled work: open PRs in the four fleet repos with no activity in 48+ hours and issues whose last agent note reports a blocker — re-check each blocker against live state, merge what now verifies, and post a dated re-check note on each item you touch. Then draw fresh work as normal to reach the bar.\n"
      : "";
    const text = brief
      .replaceAll("{{KEY}}", key)
      .replaceAll("{{LETTER}}", letter)
      .replaceAll("{{WORKTREE}}", worktree)
      .replaceAll("{{EFFORT}}", effort)
      .replaceAll("{{ROLE_SECTION}}", role);
    const title = `AGY-LANE ${key} ${effort}`;
    if (DRY) { log("dry-run would launch", title, worktree); state.launchedToday++; continue; }
    const created = await api("POST", `/session?directory=${encodeURIComponent(worktree)}`, { title }, auth);
    const sid = created.body && created.body.id;
    if (!sid) { log("launch FAILED (create)", title, created.status, String(created.raw).slice(0, 200)); continue; }
    // Fire the first prompt without blocking the keeper on the lane's turn.
    api("POST", `/session/${sid}/prompt_async?directory=${encodeURIComponent(worktree)}`,
      { model: { providerID: "antigravity-acp", modelID: `gemini-4-hydrogen-${effort}` },
        parts: [{ type: "text", text }] }, auth, 15000)
      .then((r) => { if (r.status >= 400) log("prompt_async status", sid, r.status); })
      .catch((e) => log("prompt_async error (lane may still start via message)", sid, e.message));
    state.launchedToday++;
    log("launched", title, sid, worktree);
    // Give the server a breath between launches.
    await new Promise((r) => setTimeout(r, 3000));
  }
  writeState(state);
}

main().catch((e) => { log("ERROR", e.message); process.exit(1); });
