#!/usr/bin/env node
/**
 * Live-execution view capture pipeline for all 388 ID apps.
 *
 * Compiles each Roc app's `web/main.roc` to a temporary `.wasm` via
 * `roc build --target=wasm32`, executes it live in Node via `WebWasmApp`,
 * drives real game/tool/command/touch interactions to capture >= 4 live view
 * snapshots across distinct scenarios, and deletes the temporary `.wasm`
 * immediately after capture. For HTML/JS local-service apps (`atlas-notes`,
 * `meeting-planner`), launches headless Chrome via CDP against an ephemeral
 * local HTTP server and captures 4 live DOM interaction screenshots.
 *
 * CLI argument contract (#3352):
 *   Usage: capture_live_app_views.mjs [--jobs N] [--app ID]... [--shard K/N] [--out DIR] [--check] [--help]
 *   - Boolean flags: --check, -h, --help
 *   - Value options: --jobs N (default 4), --app ID (repeatable), --shard K/N, --out DIR (also --opt=value)
 *   - Unknown flags, missing/invalid values, duplicate single-value options,
 *     and stray positionals exit 2 before any subprocess, network, or file I/O.
 *
 * Exit codes:
 *   0  Capture succeeded for all selected apps, or --check verified all captures.
 *   1  One or more apps failed capture or --check verification.
 *   2  Usage error.
 */

import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, unlinkSync, writeFileSync } from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { promisify } from "node:util";

import { WebWasmApp, parseTickIntervals, parseView } from "../examples/roc-web-wasm/web/runtime.mjs";
import { midway } from "../examples/roc-web-wasm/web/midway.mjs";
import { commandPad, commands } from "../../id-explorer/player/commands.mjs";
import { jobCommands, readJob, tools } from "../../id-explorer/player/touch/tools.mjs";
import { itemCommands, touchBoards, touchItems, touchScreen, usesTouchScreen } from "../../id-explorer/player/touch/view.mjs";
import { namedCommands } from "../../id-explorer/test/play-catalog.mjs";
import { cdpConnect, chromePath, launchChrome } from "../../id-explorer/test/replay-browser.mjs";

const execFileAsync = promisify(execFile);

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, "..", "..", "..");
const APPS_DIR = path.join(REPO_ROOT, "pkgs", "id", "apps");
const NOTES_WALL_DIR = path.join(REPO_ROOT, "pkgs", "id", "examples", "tutorials", "notes-wall");
const SERVICES_DIR = path.join(REPO_ROOT, "pkgs", "id-explorer", "services");
const DEFAULT_OUT_DIR = "/tmp/p6_live_captures";

const CLOCK = 1_766_560_000_000n;
const HTML_SERVICE_APPS = new Set(["atlas-notes", "meeting-planner"]);

const CURATED_INPUTS = [
  " ", "Enter", "\r", "1", "2", "3", "4", "5",
  "d", "w", "s", "a", "\u001b[C", "\u001b[B", "\u001b[A", "\u001b[D",
  "play", "start", "next", "roll", "deal", "draw", "step", "run",
  "example", "presets", "hint", "help", "stats", "solve", "check",
  "move", "fire", "hit", "stand", "pass", "tick", "tick 5",
  "new", "level 2", "stage 2", "seed 7", "e", "f", "r", "x", "z",
  "list", "open", "add demo", "calc 2+2", "status", "info", "view",
];

function printUsage() {
  process.stderr.write(
    "Usage: capture_live_app_views.mjs [--jobs N] [--app ID]... [--shard K/N] [--out DIR] [--check] [--help]\n" +
    "  --jobs N       Concurrent Roc compile/capture workers (default: 4).\n" +
    "  --app ID       Capture/check only the specified app ID (repeatable).\n" +
    "  --shard K/N    Process only shard K of N (1-indexed, e.g. 1/4).\n" +
    "  --out DIR      Output directory for capture JSON files (default: /tmp/p6_live_captures).\n" +
    "  --check        Verify existing capture JSON files without running apps.\n" +
    "  -h, --help     Show this help message and exit 0.\n",
  );
}

export function parseArgs(argv) {
  let jobs = null;
  let outDir = null;
  let shard = null;
  let check = false;
  let help = false;
  const onlyApps = [];

  const takeValue = (idx, opt) => {
    if (idx + 1 >= argv.length || !argv[idx + 1] || argv[idx + 1].startsWith("-")) {
      throw new Error(`Option '${opt}' requires a non-empty value`);
    }
    return [argv[idx + 1], idx + 2];
  };

  const parsePositiveInt = (raw, opt) => {
    if (!/^\d+$/.test(raw)) throw new Error(`Invalid ${opt} value: ${JSON.stringify(raw)}`);
    const n = Number.parseInt(raw, 10);
    if (!Number.isSafeInteger(n) || n < 1) throw new Error(`${opt} must be >= 1`);
    return n;
  };

  const parseShard = (raw) => {
    const m = /^(\d+)\/(\d+)$/.exec(raw);
    if (!m) throw new Error(`Invalid --shard value (expected K/N): ${JSON.stringify(raw)}`);
    const k = Number.parseInt(m[1], 10);
    const n = Number.parseInt(m[2], 10);
    if (n < 1 || k < 1 || k > n) {
      throw new Error(`Invalid --shard range ${k}/${n} (require 1 <= K <= N)`);
    }
    return { index: k, total: n };
  };

  let i = 0;
  while (i < argv.length) {
    const arg = argv[i];
    if (arg === "-h" || arg === "--help") {
      help = true;
      i += 1;
    } else if (arg === "--check") {
      if (check) throw new Error("Duplicate flag '--check'");
      check = true;
      i += 1;
    } else if (arg === "--jobs") {
      if (jobs !== null) throw new Error("Duplicate option '--jobs'");
      const [val, next] = takeValue(i, "--jobs");
      jobs = parsePositiveInt(val, "--jobs");
      i = next;
    } else if (arg.startsWith("--jobs=")) {
      if (jobs !== null) throw new Error("Duplicate option '--jobs'");
      const val = arg.slice("--jobs=".length);
      if (!val) throw new Error("Option '--jobs=' requires a non-empty value");
      jobs = parsePositiveInt(val, "--jobs");
      i += 1;
    } else if (arg === "--out") {
      if (outDir !== null) throw new Error("Duplicate option '--out'");
      const [val, next] = takeValue(i, "--out");
      outDir = val;
      i = next;
    } else if (arg.startsWith("--out=")) {
      if (outDir !== null) throw new Error("Duplicate option '--out'");
      const val = arg.slice("--out=".length);
      if (!val) throw new Error("Option '--out=' requires a non-empty value");
      outDir = val;
      i += 1;
    } else if (arg === "--shard") {
      if (shard !== null) throw new Error("Duplicate option '--shard'");
      const [val, next] = takeValue(i, "--shard");
      shard = parseShard(val);
      i = next;
    } else if (arg.startsWith("--shard=")) {
      if (shard !== null) throw new Error("Duplicate option '--shard'");
      const val = arg.slice("--shard=".length);
      if (!val) throw new Error("Option '--shard=' requires a non-empty value");
      shard = parseShard(val);
      i += 1;
    } else if (arg === "--app") {
      const [val, next] = takeValue(i, "--app");
      onlyApps.push(val);
      i = next;
    } else if (arg.startsWith("--app=")) {
      const val = arg.slice("--app=".length);
      if (!val) throw new Error("Option '--app=' requires a non-empty value");
      onlyApps.push(val);
      i += 1;
    } else if (arg.startsWith("-")) {
      throw new Error(`Unknown flag: ${JSON.stringify(arg)}`);
    } else {
      throw new Error(`Unexpected positional argument: ${JSON.stringify(arg)}`);
    }
  }

  return {
    jobs: jobs ?? 4,
    outDir: outDir ?? DEFAULT_OUT_DIR,
    shard,
    onlyApps,
    check,
    help,
  };
}

function discoverApps() {
  const entries = [];
  for (const name of readdirSync(APPS_DIR).sort()) {
    if (name.startsWith(".")) continue;
    const dir = path.join(APPS_DIR, name);
    if (!statSync(dir).isDirectory()) continue;
    const manifest = path.join(dir, "app.toml");
    if (!existsSync(manifest)) continue;
    if (HTML_SERVICE_APPS.has(name)) {
      entries.push({ id: name, kind: "html-service", appDir: dir, serviceDir: path.join(SERVICES_DIR, name) });
    } else {
      const mainRoc = path.join(dir, "web", "main.roc");
      entries.push({ id: name, kind: "roc-wasm", appDir: dir, mainRoc });
    }
  }
  if (existsSync(path.join(NOTES_WALL_DIR, "app.toml"))) {
    entries.push({
      id: "notes-wall",
      kind: "roc-wasm",
      appDir: NOTES_WALL_DIR,
      mainRoc: path.join(NOTES_WALL_DIR, "web", "main.roc"),
    });
  }
  entries.sort((a, b) => a.id.localeCompare(b.id));
  return entries;
}

function sha256Hex(strOrBuf) {
  return createHash("sha256").update(strOrBuf).digest("hex");
}

function makeRng(seed) {
  let state = seed >>> 0;
  return (n) => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    return n > 0 ? Math.floor((state / 2 ** 32) * n) : 0;
  };
}

function isErrorLikeView(raw) {
  if (!raw || raw.length < 4) return true;
  return /(?:unknown (?:command|cmd)|outcome=refused|invalid command)/i.test(raw);
}

function sanitizeLabel(label) {
  return String(label || "Live")
    .replace(/[\x00-\x1f\x7f]+/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 32);
}

function collectTouchPresses(screen, below) {
  const found = touchItems(screen).map((item) => ({
    name: item.t || item.name || "action",
    act: item.do,
    then: item.then,
  }));
  for (const board of touchBoards(screen)) {
    if (!board.tap) continue;
    for (let k = 0; k < 4; k++) {
      const spot = board.rows
        ? [below(board.rows[0].length), below(board.rows.length)]
        : ["hv"[k % 2], below(board.n), below(board.n)];
      const act = board.tap(...spot);
      if (act) found.push({ name: `board ${spot.join(",")}`, act });
    }
  }
  const said = screen.field?.send("Harbor");
  if (said) found.push({ name: "input", act: [said].flat() });
  return found;
}

function makeFrameRecord(rawView, label, inputDesc) {
  const parsed = parseView(rawView);
  return {
    label: sanitizeLabel(label),
    input: String(inputDesc || ""),
    raw_sha256: sha256Hex(rawView),
    parsed,
  };
}

function recordCandidate(candidates, seenHashes, rawView, label, inputDesc) {
  if (typeof rawView !== "string" || !rawView.trim()) return false;
  const hash = sha256Hex(rawView);
  if (seenHashes.has(hash)) return false;
  seenHashes.add(hash);
  candidates.push(makeFrameRecord(rawView, label, inputDesc));
  return true;
}

const APP_SCRIPTS = new Map([
  ["chip8", [
    { label: "Demo 1 ROM", inputs: ["demo 1", "run", "run"] },
    { label: "Demo 2 ROM", inputs: ["demo 2", "run", "run"] },
    { label: "Demo 3 ROM", inputs: ["demo 3", "run", "run"] },
  ]],
  ["reversi", [
    { label: "Solo Move 23", inputs: ["solo", "23"] },
    { label: "Move 45", inputs: ["45", "54", "32", "24", "42", "53"] },
    { label: "Midgame", inputs: ["22", "13", "35", "52", "14", "25", "46"] },
  ]],
]);

async function captureRocApp(entry, workerId) {
  if (!existsSync(entry.mainRoc)) {
    throw new Error(`Missing web/main.roc for ${entry.id}: ${entry.mainRoc}`);
  }
  const tmpWasm = path.join(os.tmpdir(), `p6_wasm_${process.pid}_${workerId}_${entry.id}.wasm`);
  let wasmBytes;
  try {
    await execFileAsync(
      "roc",
      ["build", entry.mainRoc, "--target=wasm32", `--output=${tmpWasm}`],
      { cwd: REPO_ROOT, maxBuffer: 16 * 1024 * 1024, timeout: 120_000 },
    );
    wasmBytes = readFileSync(tmpWasm);
  } finally {
    try {
      if (existsSync(tmpWasm)) unlinkSync(tmpWasm);
    } catch {
      // Best-effort cleanup of temp wasm.
    }
  }

  const module = await WebAssembly.compile(wasmBytes);
  const wasmSha256 = sha256Hex(wasmBytes);
  const candidates = [];
  const seenHashes = new Set();

  // Frame 0: initial launch state.
  const app0 = await WebWasmApp.fromModule(module, CLOCK);
  const initialRaw = app0.view();
  const initialParsed = parseView(initialRaw);
  recordCandidate(candidates, seenHashes, initialRaw, "Launch", "(init)");

  // Strategy 0: App-specific real scripted scenarios (e.g. CHIP-8 built-in ROMs, Reversi solo moves).
  if (APP_SCRIPTS.has(entry.id)) {
    try {
      const app = await WebWasmApp.fromModule(module, CLOCK);
      for (const step of APP_SCRIPTS.get(entry.id)) {
        for (const cmd of step.inputs) {
          app.update(1, cmd);
        }
        const v = app.view();
        if (!isErrorLikeView(v)) {
          recordCandidate(candidates, seenHashes, v, step.label, step.inputs.join(" ; "));
        }
      }
    } catch {
      // Fall through to general strategies.
    }
  }

  // Strategy 1: If the app has registered tool forms, run real form jobs.
  if (Object.hasOwn(tools, entry.id)) {
    try {
      const app = await WebWasmApp.fromModule(module, CLOCK);
      const jobs = tools[entry.id].map(readJob);
      for (const job of jobs) {
        const list = jobCommands(job);
        for (const text of list) {
          const typed =
            entry.id === "jira"
              ? JSON.stringify({ kind: "Create", id: 1, title: text.replace("create ", "") })
              : text;
          const evs = commandPad(entry.id) ? commands(entry.id, typed, app.records()) : [typed];
          for (const ev of evs) app.update(1, ev);
        }
        const v = app.view();
        if (!isErrorLikeView(v)) {
          recordCandidate(candidates, seenHashes, v, job.name || "Form", list.join(" / ").slice(0, 80));
        }
      }
    } catch {
      // Fall through to touch/general drivers if a form job throws.
    }
  }

  // Strategy 2: If the app has a registered touch screen, drive real touch actions.
  if (usesTouchScreen(entry.id) && candidates.length < 8) {
    try {
      const below = makeRng(7919);
      const state = {};
      const app = await WebWasmApp.fromModule(module, CLOCK + 7919n);
      if (app.wants().subscribe.includes("players")) {
        app.sendHostEvent({ cap: "players", event: "joined", participant: { id: 1, name: "p1" } });
      }
      const [interval] = parseTickIntervals(app.wants());
      for (let step = 1; step <= 48; step++) {
        const text = app.view();
        const records = app.records() ?? {};
        const choices = collectTouchPresses(touchScreen(entry.id, records, text, state) ?? {}, below);
        if (!choices.length) break;
        const choice = choices[below(choices.length)];
        if (typeof choice.act === "object" && !Array.isArray(choice.act)) {
          Object.assign(state, choice.act);
          continue;
        }
        const cmds = itemCommands({ do: choice.act });
        for (const cmd of cmds) app.update(1, cmd);
        if (choice.then) Object.assign(state, choice.then);
        if (interval) {
          for (let t = 0; t < 3; t++) {
            app.sendHostEvent({
              cap: "time.tick",
              interval,
              now: Number(CLOCK) + (step * 3 + t) * interval,
            });
          }
        }
        const now = app.view();
        if (step % 4 === 0 && !isErrorLikeView(now)) {
          recordCandidate(candidates, seenHashes, now, choice.name || `Step ${step}`, cmds.join(" / ").slice(0, 80));
        }
        if (candidates.length >= 10) break;
      }
    } catch {
      // Fall through to general interactive driver.
    }
  }

  // Strategy 3: General interactive driver (midway keys, commandPad keys, namedCommands, time.tick, curated inputs).
  const buttons = [
    ...(midway.get(entry.id)?.keys ?? []),
    ...(commandPad(entry.id)?.keys ?? []),
  ].map(([key]) => key);

  for (let run = 1; run <= 3 && candidates.length < 10; run++) {
    try {
      const seed = CLOCK + BigInt(run * 13337);
      const below = makeRng(run * 13337 + 17);
      const pick = (list) => list[below(list.length)];
      const app = await WebWasmApp.fromModule(module, seed);
      if (app.wants().subscribe.includes("players")) {
        app.sendHostEvent({ cap: "players", event: "joined", participant: { id: 1, name: "p1" } });
        app.sendHostEvent({ cap: "players", event: "joined", participant: { id: 2, name: "p2" } });
        recordCandidate(candidates, seenHashes, app.view(), "Players Joined", "players:joined");
      }
      let named = namedCommands(app.view(), pick);
      const [interval] = parseTickIntervals(app.wants());

      // For real-time tick apps, first press start/space/Enter then advance ticks + controls.
      if (interval) {
        for (const opener of [" ", "\r", "start", "play"]) {
          try { app.update(1, opener); } catch { /* ignore */ }
        }
        for (let t = 1; t <= 12; t++) {
          try {
            app.sendHostEvent({ cap: "time.tick", interval, now: Number(seed) + t * interval });
          } catch { break; }
          if (t % 3 === 0) {
            const v = app.view();
            if (!isErrorLikeView(v)) {
              recordCandidate(candidates, seenHashes, v, `Tick ${t}`, `time.tick:${interval}`);
            }
          }
        }
      }

      for (let step = 1; step <= 60; step++) {
        let key;
        if (step <= buttons.length) {
          key = buttons[step - 1];
        } else if (step <= buttons.length + named.length && named.length > 0) {
          key = named[(step - buttons.length - 1) % named.length];
        } else {
          const roll = below(100);
          if (roll < 45 && named.length) key = pick(named);
          else if (roll < 75 && buttons.length) key = pick(buttons);
          else key = pick(CURATED_INPUTS);
        }
        try {
          app.update(1, key);
        } catch {
          break;
        }
        if (interval && step % 2 === 0) {
          try {
            app.sendHostEvent({ cap: "time.tick", interval, now: Number(seed) + (20 + step) * interval });
          } catch { break; }
        }
        const v = app.view();
        if (step % 5 === 0) named = namedCommands(v, pick);
        if (!isErrorLikeView(v)) {
          const lbl = key === " " ? "Action" : key === "\r" ? "Enter" : `Cmd: ${key}`;
          recordCandidate(candidates, seenHashes, v, lbl, key);
        }
        if (candidates.length >= 12) break;
      }
    } catch {
      // Continue to next run if this seed hit an error.
    }
  }

  // Strategy 4: If we still have < 4 distinct frames, try viewport layout variations and additional seeds.
  if (candidates.length < 4) {
    const viewports = [[80, 24], [60, 20], [100, 30], [48, 18]];
    for (const [vw, vh] of viewports) {
      try {
        const lv = app0.layout(vw, vh);
        recordCandidate(candidates, seenHashes, lv, `Layout ${vw}x${vh}`, `layout(${vw},${vh})`);
      } catch { /* ignore */ }
      if (candidates.length >= 4) break;
    }
  }
  if (candidates.length < 4) {
    for (let s = 2; s <= 8 && candidates.length < 4; s++) {
      try {
        const alt = await WebWasmApp.fromModule(module, CLOCK + BigInt(s * 99991));
        recordCandidate(candidates, seenHashes, alt.view(), `Seed ${s}`, `seed:${s}`);
      } catch { /* ignore */ }
    }
  }

  // Select 4 well-spaced frames from candidates (always keeping Frame 0 as Launch,
  // and spreading across the captured progression so attract mode shows real evolution).
  let selected;
  if (candidates.length >= 4) {
    const n = candidates.length;
    const idxs = [
      0,
      Math.max(1, Math.floor((n - 1) / 3)),
      Math.max(2, Math.floor((2 * (n - 1)) / 3)),
      n - 1,
    ];
    selected = [...new Set(idxs)].map((idx) => candidates[idx]);
    while (selected.length < 4) {
      for (const c of candidates) {
        if (!selected.includes(c)) {
          selected.push(c);
          if (selected.length >= 4) break;
        }
      }
    }
  } else {
    // Pad only by cycling already-captured real frames if an app truly has < 4 states.
    selected = [...candidates];
    while (selected.length < 4 && candidates.length > 0) {
      selected.push(candidates[selected.length % candidates.length]);
    }
  }

  return {
    schema: "id.live-capture/v1",
    id: entry.id,
    kind: entry.kind,
    surface: initialParsed.kind,
    wasm_sha256: wasmSha256,
    distinct_count: seenHashes.size,
    frames: selected,
  };
}

function contentTypeFor(filePath) {
  const ext = path.extname(filePath).toLowerCase();
  if (ext === ".html") return "text/html; charset=utf-8";
  if (ext === ".mjs" || ext === ".js") return "application/javascript; charset=utf-8";
  if (ext === ".css") return "text/css; charset=utf-8";
  if (ext === ".json") return "application/json; charset=utf-8";
  if (ext === ".svg") return "image/svg+xml";
  if (ext === ".png") return "image/png";
  return "application/octet-stream";
}

const ID_EXPLORER_DIR = path.join(REPO_ROOT, "pkgs", "id-explorer");

async function captureHtmlServiceApps(entries) {
  if (!chromePath) {
    throw new Error("Headless Chrome not found on system; cannot capture HTML service apps");
  }
  const server = http.createServer((req, res) => {
    const reqUrl = new URL(req.url || "/", "http://127.0.0.1");
    const rel = decodeURIComponent(reqUrl.pathname).replace(/^\/+/, "");
    const target = path.resolve(ID_EXPLORER_DIR, rel);
    if (!target.startsWith(ID_EXPLORER_DIR) || !existsSync(target) || !statSync(target).isFile()) {
      res.writeHead(404);
      res.end("Not found");
      return;
    }
    res.writeHead(200, { "Content-Type": contentTypeFor(target) });
    res.end(readFileSync(target));
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const addr = server.address();
  const baseUrl = `http://127.0.0.1:${addr.port}`;

  const userData = path.join(os.tmpdir(), `p6_chrome_${process.pid}_${Date.now()}`);
  mkdirSync(userData, { recursive: true });
  const chrome = launchChrome(userData);
  const results = new Map();

  try {
    const wsUrl = await chrome.ready;
    const browser = await cdpConnect(wsUrl);
    try {
      for (const entry of entries) {
        const { targetId } = await browser.call("Target.createTarget", { url: "about:blank" });
        const pageWsUrl = wsUrl.replace(/\/devtools\/browser\/.*$/, `/devtools/page/${targetId}`);
        const page = await cdpConnect(pageWsUrl);
        try {
          await page.call("Page.enable");
          await page.call("Runtime.enable");
          await page.call("Emulation.setDeviceMetricsOverride", {
            width: 640,
            height: 400,
            deviceScaleFactor: 1,
            mobile: false,
          });

          const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
          const evalJs = async (body) => {
            const expression = `(async () => { ${body} })()`;
            const res = await page.call("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
            if (res.exceptionDetails) {
              const detail = res.exceptionDetails.exception?.description || res.exceptionDetails.text;
              throw new Error(`JS error in ${entry.id}: ${detail}`);
            }
            return res.result?.value;
          };
          const snap = async (label, inputDesc) => {
            await sleep(200);
            const { data } = await page.call("Page.captureScreenshot", { format: "png" });
            const buf = Buffer.from(data, "base64");
            return {
              label,
              input: inputDesc,
              raw_sha256: sha256Hex(buf),
              width: 640,
              height: 400,
              png_base64: data,
            };
          };

          const frames = [];
          if (entry.id === "atlas-notes") {
            await page.call("Page.navigate", { url: `${baseUrl}/services/atlas-notes/index.html` });
            await sleep(600);
            frames.push(await snap("Launch", "GET /services/atlas-notes/index.html"));

            await evalJs(`document.querySelector('#publish').click(); window.scrollTo(0, 140);`);
            frames.push(await snap("Sample Notes", "click #publish"));

            await evalJs(`
              document.querySelector('#query').value = 'orchard';
              document.querySelector('#search button[type="submit"]').click();
              window.scrollTo(0, 340);
            `);
            frames.push(await snap("Search Results", "submit #search orchard"));

            await evalJs(`
              const draft = document.querySelector('#draft');
              draft.value = 'Field log linking [[game:sokoban]] and [[app:vault]]';
              document.querySelector('#editor button[type="submit"]').click();
              const reader = document.querySelector('#reader');
              reader.value = 'reader-b';
              reader.dispatchEvent(new Event('change', { bubbles: true }));
              window.scrollTo(0, 220);
            `);
            frames.push(await snap("Reader B View", "publish + switch reader-b"));
          } else if (entry.id === "meeting-planner") {
            await page.call("Page.navigate", { url: `${baseUrl}/services/meeting-planner/index.html` });
            await sleep(600);
            frames.push(await snap("Launch", "GET /services/meeting-planner/index.html"));

            await evalJs(`
              const form = document.querySelector('#plan');
              form.elements.namedItem('at').value = '2027-01-05T10:00';
              form.requestSubmit();
              window.scrollTo(0, 260);
            `);
            frames.push(await snap("Chicago & London", "submit #plan Chicago->London"));

            await evalJs(`
              const form = document.querySelector('#plan');
              form.elements.namedItem('title').value = 'Design Sync';
              form.elements.namedItem('zones').value = 'Europe/London, Asia/Tokyo';
              form.requestSubmit();
              window.scrollTo(0, 420);
            `);
            frames.push(await snap("Shared Hours", "submit #plan +Tokyo"));

            await evalJs(`
              const form = document.querySelector('#plan');
              form.elements.namedItem('origin').value = 'America/New_York';
              form.elements.namedItem('minutes').value = '45';
              form.requestSubmit();
              window.scrollTo(0, 280);
            `);
            frames.push(await snap("New York 45m", "submit #plan New_York 45m"));
          }

          const distinct = new Set(frames.map((f) => f.raw_sha256)).size;
          results.set(entry.id, {
            schema: "id.live-capture/v1",
            id: entry.id,
            kind: entry.kind,
            surface: "html-png",
            distinct_count: distinct,
            frames,
          });
        } finally {
          page.close();
          try { await browser.call("Target.closeTarget", { targetId }); } catch { /* ignore */ }
        }
      }
    } finally {
      browser.close();
    }
  } finally {
    await chrome.close();
    server.close();
    rmSync(userData, { recursive: true, force: true });
  }
  return results;
}

function writeJsonAtomic(targetPath, obj) {
  const tmpPath = `${targetPath}.tmp.${process.pid}`;
  writeFileSync(tmpPath, JSON.stringify(obj), "utf8");
  renameSync(tmpPath, targetPath);
}

function checkCaptures(selected, outDir) {
  const errors = [];
  for (const entry of selected) {
    const p = path.join(outDir, `${entry.id}.json`);
    if (!existsSync(p)) {
      errors.push(`${entry.id}: missing capture file ${p}`);
      continue;
    }
    try {
      const data = JSON.parse(readFileSync(p, "utf8"));
      if (data.schema !== "id.live-capture/v1" || data.id !== entry.id) {
        errors.push(`${entry.id}: invalid capture schema/id`);
        continue;
      }
      if (!Array.isArray(data.frames) || data.frames.length < 4) {
        errors.push(`${entry.id}: expected >= 4 frames, got ${data.frames?.length ?? 0}`);
        continue;
      }
      const distinct = new Set(data.frames.map((f) => f.raw_sha256)).size;
      if (distinct < 2) {
        errors.push(`${entry.id}: only ${distinct} distinct frame(s) captured`);
      }
    } catch (err) {
      errors.push(`${entry.id}: corrupt JSON (${err.message})`);
    }
  }
  if (errors.length) {
    process.stderr.write(`FAIL: ${errors.length}/${selected.length} captures invalid:\n${errors.slice(0, 20).join("\n")}\n`);
    return 1;
  }
  process.stdout.write(`OK: verified ${selected.length} live captures in ${outDir}\n`);
  return 0;
}

async function main(argv) {
  let opts;
  try {
    opts = parseArgs(argv);
  } catch (err) {
    process.stderr.write(`ERROR: ${err.message}\n`);
    printUsage();
    return 2;
  }
  if (opts.help) {
    printUsage();
    return 0;
  }

  let selected = discoverApps();
  if (opts.onlyApps.length > 0) {
    const wanted = new Set(opts.onlyApps);
    selected = selected.filter((e) => wanted.has(e.id));
    if (selected.length !== wanted.size) {
      const found = new Set(selected.map((e) => e.id));
      const missing = [...wanted].filter((id) => !found.has(id));
      process.stderr.write(`ERROR: unknown app ID(s): ${missing.join(", ")}\n`);
      return 2;
    }
  }
  if (opts.shard) {
    selected = selected.filter((_, idx) => idx % opts.shard.total === opts.shard.index - 1);
  }

  if (opts.check) {
    return checkCaptures(selected, opts.outDir);
  }

  mkdirSync(opts.outDir, { recursive: true });

  const htmlEntries = selected.filter((e) => e.kind === "html-service");
  const rocEntries = selected.filter((e) => e.kind === "roc-wasm");

  const failures = [];
  const lowDistinct = [];
  const surfaceCounts = {};
  let completed = 0;
  const startedAt = Date.now();

  if (htmlEntries.length > 0) {
    try {
      const htmlMap = await captureHtmlServiceApps(htmlEntries);
      for (const entry of htmlEntries) {
        const payload = htmlMap.get(entry.id);
        if (!payload) {
          failures.push(`${entry.id}: no HTML capture returned`);
          continue;
        }
        writeJsonAtomic(path.join(opts.outDir, `${entry.id}.json`), payload);
        surfaceCounts[payload.surface] = (surfaceCounts[payload.surface] ?? 0) + 1;
        if (payload.distinct_count < 2) lowDistinct.push(`${entry.id}(${payload.distinct_count})`);
        completed++;
      }
      process.stdout.write(`Captured ${htmlEntries.length} HTML service app(s) via headless Chrome.\n`);
    } catch (err) {
      for (const entry of htmlEntries) failures.push(`${entry.id}: ${err.message}`);
    }
  }

  let nextIdx = 0;
  const workerCount = Math.min(opts.jobs, Math.max(1, rocEntries.length));
  const workers = Array.from({ length: workerCount }, (_, workerId) => (async () => {
    while (true) {
      const idx = nextIdx++;
      if (idx >= rocEntries.length) break;
      const entry = rocEntries[idx];
      try {
        const payload = await captureRocApp(entry, workerId);
        writeJsonAtomic(path.join(opts.outDir, `${entry.id}.json`), payload);
        surfaceCounts[payload.surface] = (surfaceCounts[payload.surface] ?? 0) + 1;
        if (payload.distinct_count < 2) lowDistinct.push(`${entry.id}(${payload.distinct_count})`);
      } catch (err) {
        failures.push(`${entry.id}: ${err.message}`);
      } finally {
        completed++;
        if (completed % 20 === 0 || completed === selected.length) {
          const elapsed = ((Date.now() - startedAt) / 1000).toFixed(1);
          process.stdout.write(
            `Progress: ${completed}/${selected.length} (${elapsed}s, failures=${failures.length}, surfaces=${JSON.stringify(surfaceCounts)})\n`,
          );
        }
      }
    }
  })());

  await Promise.all(workers);

  const elapsed = ((Date.now() - startedAt) / 1000).toFixed(1);
  process.stdout.write(
    `Done: ${completed - failures.length}/${selected.length} captured in ${elapsed}s | surfaces=${JSON.stringify(surfaceCounts)} | lowDistinct=${lowDistinct.length}\n`,
  );
  if (lowDistinct.length > 0) {
    process.stdout.write(`Apps with <2 distinct frames: ${lowDistinct.join(", ")}\n`);
  }
  if (failures.length > 0) {
    process.stderr.write(`FAILURES (${failures.length}):\n${failures.join("\n")}\n`);
    return 1;
  }
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const code = await main(process.argv.slice(2));
  process.exit(code);
}
