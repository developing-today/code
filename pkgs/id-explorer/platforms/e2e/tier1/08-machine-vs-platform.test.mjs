// Tier 1 — Area 8: Machine vs ID/Roc App Platform Taxonomy (Issue #32083).
// Covers Row #28 (all 5 Issue #32083 acceptance criteria) via opaque-box Node ESM
// checks and live headless Chromium execution of /try/store/ and /try/platforms/:
//   AC1: Distinct 3-category taxonomy (id-roc-platform / cartridge-machine / fixture-subset)
//        and #21467 conformance promotion gate; preserved layout, IDs, routes, and saves.
//   AC2: 23 fantasy-console/*.toml declarations + check_declarations.py positive/negative gate.
//   AC3: SystemRegistry, all 25 adapters anti-spoofing, Contract #2 cartridge-manifest,
//        Explorer profiles/listings/src/store, live Chromium store/store.mjs & platform.mjs UI,
//        system.mjs badges, and super/cabinet.mjs helpers.
//   AC4: Architecture, book, and SDK docs + existing #21467 conformance kit artifacts.
//   AC5: Preserved id.vm-save/v1 keys, /try/system/<id>/ routes, directory layout, and HTML landmarks.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import {
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  getRepoRoot,
  importRepoModule,
  launchHeadlessChrome,
  oracleName,
  repoPath,
  isPrivateExplorerSource,
} from "../helpers/env.mjs";
import { ALL_SYSTEM_IDS } from "../helpers/systems.mjs";

const HARNESS_REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../../../..");

const EXPECTED_23_TOML_STEMS = Object.freeze([
  "chip8",
  "dos",
  "gb",
  "gba",
  "gbc",
  "genesis",
  "glulx",
  "liko12",
  "lowres-nx",
  "makecode-arcade",
  "microw8",
  "n64",
  "nes",
  "pico8",
  "psx",
  "pyxel",
  "snes",
  "tic80",
  "uxn",
  "vircon32",
  "wasm4",
  "zmachine",
  "zzt",
]);

const EXPECTED_8_PROFILE_PLATFORMS = Object.freeze([
  "roc-gemini",
  "roc-gopher",
  "roc-html",
  "roc-ssh",
  "roc-stdio",
  "roc-telnet",
  "roc-world",
  "roc-world-pure",
]);

const EXPECTED_9_STORE_PLATFORMS = Object.freeze([
  ...EXPECTED_8_PROFILE_PLATFORMS,
  "web-wasm",
].sort());

const EXPECTED_2_CARTRIDGE_PREVIEWS = Object.freeze(["chip-8", "wasm-4"]);

const EXPECTED_5_FIXTURE_SUBSETS = Object.freeze([
  "flock-roc",
  "roc-egui",
  "roc-iced",
  "rust-world",
  "zig-sdk",
]);

const VALID_CONFORMANCE_21467 = Object.freeze({
  gate: "id-platform-conformance",
  issue: 21467,
  catalog: "id-core-v1",
  eligibleCount: 100,
  runnableCount: 51,
  exclusions: Object.freeze([{ reason: "desktop-native-only", count: 49 }]),
  evidenceRef: "issue #21467 platform_conformance_kit report",
});

/**
 * Execute python3 with strict isolation (-I) and bytecode suppression (-B + env)
 * so Tier 1 runs never write __pycache__/*.pyc into the repository/worktree.
 */
function runPythonIsolated(args, opts = {}) {
  return execFileAsync("python3", ["-I", "-B", ...args], {
    cwd: getRepoRoot(),
    timeout: 30000,
    ...opts,
    env: { ...process.env, ...(opts.env || {}), PYTHONDONTWRITEBYTECODE: "1" },
  });
}

async function parseFantasyConsoleTomls() {
  const script = [
    "import json, pathlib, sys, tomllib",
    "d = pathlib.Path(sys.argv[1])",
    "out = {}",
    "for p in sorted(d.glob('*.toml')):",
    "    out[p.stem] = tomllib.loads(p.read_text('utf-8'))",
    "print(json.dumps(out))",
  ].join("\n");
  const res = await runPythonIsolated(["-c", script, repoPath("pkgs/id/platforms/fantasy-console")]);
  assert.equal(res.status, 0, `Failed parsing fantasy-console/*.toml: ${res.stderr}`);
  return JSON.parse(res.stdout);
}

const BROWSER_MIME_TYPES = Object.freeze({
  ".html": "text/html; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".txt": "text/plain; charset=utf-8",
  ".webmanifest": "application/manifest+json; charset=utf-8",
});

// Minimal valid 66-byte W3C WASM-4 cartridge binary (imports env.memory 1..1 page and exports
// start() & update()) served for /try/platforms/trail.wasm only when built/try/platforms/trail.wasm
// has not been pre-staged. Loaded natively by Chromium WebAssembly.instantiate (zero JS shims).
const MINIMAL_WASM4_TRAIL_CARTRIDGE = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x02, 0x10, 0x01, 0x03, 0x65, 0x6e, 0x76, 0x06, 0x6d, 0x65, 0x6d, 0x6f, 0x72, 0x79, 0x02, 0x01, 0x01, 0x01,
  0x03, 0x03, 0x02, 0x00, 0x00,
  0x07, 0x12, 0x02,
  0x05, 0x73, 0x74, 0x61, 0x72, 0x74, 0x00, 0x00,
  0x06, 0x75, 0x70, 0x64, 0x61, 0x74, 0x65, 0x00, 0x01,
  0x0a, 0x07, 0x02, 0x02, 0x00, 0x0b, 0x02, 0x00, 0x0b,
]);

const ACTIVE_TMP_DIRS = new Set();
const ACTIVE_ASYNC_CLEANUPS = new Set();
const ACTIVE_ABORT_CONTROLLERS = new Set();
const ACTIVE_CHILD_PROCS = new Set();
let terminationObserved = false;
let signalShutdownInFlight = false;

function removeTrackedTmpDir(dirPath) {
  if (!dirPath) return;
  try {
    rmSync(dirPath, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  } catch {
    // Best-effort cleanup during teardown; keep tracked for exit retry if still present.
  }
  if (!existsSync(dirPath)) {
    ACTIVE_TMP_DIRS.delete(dirPath);
  }
}

function removeAllTrackedTmpDirs() {
  for (const dirPath of [...ACTIVE_TMP_DIRS]) {
    removeTrackedTmpDir(dirPath);
  }
}

function isChildPgrpAlive(pid) {
  if (typeof pid !== "number" || pid <= 0) return false;
  try {
    process.kill(process.platform !== "win32" ? -pid : pid, 0);
    return true;
  } catch (err) {
    return err?.code === "EPERM";
  }
}

function killChildPgrp(pid, sig) {
  if (typeof pid !== "number" || pid <= 0) return;
  if (process.platform !== "win32") {
    try {
      process.kill(-pid, sig);
      return;
    } catch (err) {
      if (err?.code === "ESRCH") return;
    }
  }
  try {
    process.kill(pid, sig);
  } catch {
    // Already exited.
  }
}

async function terminateChildPgrp(pid, graceMs = 350) {
  if (typeof pid !== "number" || pid <= 0) return;
  killChildPgrp(pid, "SIGTERM");
  const deadline = Date.now() + graceMs;
  while (Date.now() < deadline && isChildPgrpAlive(pid)) {
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  if (isChildPgrpAlive(pid)) {
    killChildPgrp(pid, "SIGKILL");
    const killDeadline = Date.now() + 250;
    while (Date.now() < killDeadline && isChildPgrpAlive(pid)) {
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
  }
}

async function terminateActiveChildProcs() {
  const procs = [...ACTIVE_CHILD_PROCS];
  if (procs.length === 0) return;
  const waits = procs.map(async (proc) => {
    const pid = proc.pid;
    await terminateChildPgrp(pid, 350);
    ACTIVE_CHILD_PROCS.delete(proc);
  });
  await Promise.race([
    Promise.allSettled(waits),
    new Promise((resolve) => setTimeout(resolve, 1200)),
  ]);
}

process.on("exit", () => {
  for (const proc of [...ACTIVE_CHILD_PROCS]) {
    killChildPgrp(proc.pid, "SIGKILL");
  }
  removeAllTrackedTmpDirs();
});

for (const sig of ["SIGTERM", "SIGINT"]) {
  process.on(sig, () => {
    terminationObserved = true;
    if (signalShutdownInFlight) return;
    signalShutdownInFlight = true;
    const exitCode = sig === "SIGINT" ? 130 : 143;
    const watchdog = setTimeout(() => {
      for (const proc of [...ACTIVE_CHILD_PROCS]) {
        killChildPgrp(proc.pid, "SIGKILL");
      }
      removeAllTrackedTmpDirs();
      process.exit(exitCode);
    }, 2800);
    watchdog.unref();
    for (const ac of [...ACTIVE_ABORT_CONTROLLERS]) {
      try {
        ac.abort(new Error(`Terminated by ${sig}`));
      } catch {
        // Ignore abort errors during shutdown.
      }
    }
    const cleanups = [...ACTIVE_ASYNC_CLEANUPS].map((fn) =>
      Promise.resolve()
        .then(() => fn())
        .catch(() => {}),
    );
    Promise.allSettled([terminateActiveChildProcs(), ...cleanups]).finally(() => {
      clearTimeout(watchdog);
      removeAllTrackedTmpDirs();
      process.exit(exitCode);
    });
  });
}

function execFileAsync(cmd, args, opts = {}) {
  const { cwd, env, timeout = 60000, signal = null } = opts;
  if (terminationObserved || signal?.aborted) {
    return Promise.resolve({ status: 1, stdout: "", stderr: "aborted", error: new Error("aborted") });
  }
  return new Promise((resolve) => {
    const proc = spawn(cmd, args, {
      cwd,
      env,
      stdio: ["ignore", "pipe", "pipe"],
      detached: process.platform !== "win32",
    });
    const procPid = proc.pid;
    ACTIVE_CHILD_PROCS.add(proc);

    const stdoutChunks = [];
    const stderrChunks = [];
    let settled = false;
    let killPromise = null;

    proc.stdout?.on("data", (chunk) => stdoutChunks.push(chunk));
    proc.stderr?.on("data", (chunk) => stderrChunks.push(chunk));

    const triggerStop = () => {
      if (!killPromise && typeof procPid === "number" && procPid > 0) {
        killPromise = terminateChildPgrp(procPid, 350);
      }
    };

    const timeoutTimer =
      timeout > 0
        ? setTimeout(() => {
            triggerStop();
          }, timeout)
        : null;
    timeoutTimer?.unref();

    const onAbort = () => {
      triggerStop();
    };
    if (signal) {
      if (signal.aborted) {
        onAbort();
      } else {
        signal.addEventListener("abort", onAbort, { once: true });
      }
    }

    const finish = async (code, sig, err = null) => {
      if (settled) return;
      settled = true;
      if (timeoutTimer) clearTimeout(timeoutTimer);
      if (signal) signal.removeEventListener("abort", onAbort);
      if (killPromise) {
        await killPromise;
      } else if (typeof procPid === "number" && procPid > 0 && isChildPgrpAlive(procPid)) {
        await terminateChildPgrp(procPid, 200);
      }
      ACTIVE_CHILD_PROCS.delete(proc);
      const status = typeof code === "number" ? code : 1;
      resolve({
        status,
        stdout: Buffer.concat(stdoutChunks).toString("utf8"),
        stderr: Buffer.concat(stderrChunks).toString("utf8"),
        error: err ?? (sig ? new Error(`Terminated by ${sig}`) : null),
      });
    };

    proc.once("error", (err) => {
      void finish(1, null, err);
    });
    proc.once("close", (code, sig) => {
      void finish(code, sig, null);
    });
  });
}

function isLexicallyWithin(baseDir, candidate) {
  const resolvedBase = path.resolve(baseDir);
  const resolvedCand = path.resolve(candidate);
  return resolvedCand === resolvedBase || resolvedCand.startsWith(resolvedBase + path.sep);
}

function isContainedRegularFile(baseDir, candidate, fallbackAllowedRoot = null, allowedRepoRoot = null) {
  const resolvedBase = path.resolve(baseDir);
  const resolvedCand = path.resolve(candidate);
  if (!isLexicallyWithin(resolvedBase, resolvedCand)) {
    return false;
  }
  try {
    if (!statSync(resolvedCand).isFile()) return false;
    const realBase = realpathSync(resolvedBase);
    const realCand = realpathSync(resolvedCand);
    const realFallback =
      fallbackAllowedRoot && existsSync(fallbackAllowedRoot)
        ? realpathSync(fallbackAllowedRoot)
        : null;
    const realRepoRoot =
      allowedRepoRoot && existsSync(allowedRepoRoot)
        ? realpathSync(allowedRepoRoot)
        : null;

    let baseContained = true;
    if (allowedRepoRoot !== null) {
      if (!realRepoRoot) {
        baseContained = false;
      } else {
        const relFromRepo = path.relative(path.resolve(allowedRepoRoot), resolvedBase);
        if (relFromRepo.startsWith("..") || path.isAbsolute(relFromRepo)) {
          baseContained = false;
        } else {
          const expectedRealBase = path.resolve(realRepoRoot, relFromRepo);
          baseContained =
            isLexicallyWithin(expectedRealBase, realBase) ||
            (realFallback !== null && isLexicallyWithin(realFallback, realBase));
        }
      }
    }

    if (baseContained && isLexicallyWithin(realBase, realCand)) {
      return true;
    }
    if (realFallback !== null && isLexicallyWithin(realFallback, realCand)) {
      return true;
    }
    return false;
  } catch {
    return false;
  }
}

function isBlockedExplorerRelFile(relFile) {
  const normalized = path.posix
    .normalize(String(relFile || "").replace(/\/+/g, "/"))
    .replace(/^\/+/, "");
  const lower = normalized.toLowerCase();
  return (
    isPrivateExplorerSource(normalized) ||
    lower.startsWith("test/") ||
    lower === ".git" ||
    lower.startsWith(".git/") ||
    lower.includes("/.git/") ||
    lower === "package.json" ||
    lower === "wrangler.toml" ||
    lower === "super/shop-server.mjs" ||
    lower === "super/places-server.mjs" ||
    lower === "super/world.mjs"
  );
}

/**
 * Resolve staged roc-web-wasm `launchpad.wasm` under `root`, or compile it genuinely
 * from `root/pkgs/id/apps/launchpad/web/main.roc` + `host/src/host.zig` in an isolated
 * ephemeral `/tmp` build directory (always deleted in `finally`, zero worktree mutations,
 * zero JS shims).
 */
async function resolveOrBuildLaunchpadWasm(root, signal = null) {
  const stagedCandidates = [
    {
      baseRel: "pkgs/id-explorer/built/try/store",
      fileRel: "pkgs/id-explorer/built/try/store/launchpad.wasm",
    },
    {
      baseRel: "pkgs/id-explorer/built/try/player/apps",
      fileRel: "pkgs/id-explorer/built/try/player/apps/launchpad-web.wasm",
    },
    {
      baseRel: "pkgs/id/apps/launchpad/web",
      fileRel: "pkgs/id/apps/launchpad/web/launchpad-web.wasm",
    },
  ];
  for (const { baseRel, fileRel } of stagedCandidates) {
    const baseDir = path.resolve(root, baseRel);
    const candidate = path.resolve(root, fileRel);
    const fallbackDir = path.resolve(HARNESS_REPO_ROOT, baseRel);
    if (isContainedRegularFile(baseDir, candidate, fallbackDir, root)) {
      return readFileSync(candidate);
    }
  }

  if (terminationObserved || signal?.aborted) {
    throw new Error("launchpad.wasm build aborted before start");
  }

  const idRoot = path.join(root, "pkgs/id");
  const tmpBuildDir = mkdtempSync(path.join(os.tmpdir(), "e2e-32083-wasm-"));
  ACTIVE_TMP_DIRS.add(tmpBuildDir);
  try {
    mkdirSync(path.join(tmpBuildDir, "examples/roc-web-wasm/targets/wasm32"), { recursive: true });
    mkdirSync(path.join(tmpBuildDir, "apps/launchpad/web"), { recursive: true });
    cpSync(
      path.join(idRoot, "examples/roc-web-wasm/platform.roc"),
      path.join(tmpBuildDir, "examples/roc-web-wasm/platform.roc"),
      { dereference: true },
    );
    symlinkSync(path.join(idRoot, "examples/roc-world"), path.join(tmpBuildDir, "examples/roc-world"));
    symlinkSync(path.join(idRoot, "packages"), path.join(tmpBuildDir, "packages"));
    symlinkSync(
      path.join(idRoot, "apps/launchpad/core"),
      path.join(tmpBuildDir, "apps/launchpad/core"),
    );
    const mainRoc = path.join(tmpBuildDir, "apps/launchpad/web/main.roc");
    cpSync(path.join(idRoot, "apps/launchpad/web/main.roc"), mainRoc, { dereference: true });

    const hostObj = path.join(tmpBuildDir, "examples/roc-web-wasm/targets/wasm32/host.wasm");
    const zigRes = await execFileAsync(
      "zig",
      [
        "build-obj",
        path.join(idRoot, "examples/roc-web-wasm/host/src/host.zig"),
        "-target",
        "wasm32-freestanding",
        "-OReleaseSmall",
        "-fPIC",
        "-fcompiler-rt",
        "-ffunction-sections",
        "-fdata-sections",
        "--cache-dir",
        path.join(tmpBuildDir, "zig-cache"),
        `-femit-bin=${hostObj}`,
      ],
      { cwd: tmpBuildDir, timeout: 60000, ...(signal ? { signal } : {}) },
    );
    assert.equal(
      zigRes.status,
      0,
      `zig build-obj of roc-web-wasm host.wasm failed (exit ${zigRes.status}): ${zigRes.stderr}`,
    );

    if (signal?.aborted) {
      throw new Error("launchpad.wasm build aborted after zig build-obj");
    }

    const outWasm = path.join(tmpBuildDir, "launchpad.wasm");
    const rocRes = await execFileAsync(
      "roc",
      [
        "build",
        mainRoc,
        "--target=wasm32",
        "--opt=dev",
        "--jobs=2",
        // Match apps/chip8/web/build.sh. Reserve two of 129 pages for static data.
        "--wasm-memory=8454144",
        "--wasm-stack-size=8323072",
        `--output=${outWasm}`,
      ],
      { cwd: tmpBuildDir, timeout: 60000, ...(signal ? { signal } : {}) },
    );
    assert.equal(
      rocRes.status,
      0,
      `roc build of launchpad.wasm failed (exit ${rocRes.status}):\nstdout: ${rocRes.stdout}\nstderr: ${rocRes.stderr}`,
    );
    assert.equal(existsSync(outWasm), true, "roc build did not emit launchpad.wasm");
    return readFileSync(outWasm);
  } finally {
    removeTrackedTmpDir(tmpBuildDir);
  }
}

/**
 * Start an ephemeral 127.0.0.1:0 HTTP server strictly rooted in `getRepoRoot()` serving:
 *   - Live /try/store/api via repo src/store.mjs + :memory: SQLite catalogDb()
 *   - Real roc-web-wasm web runtime assets (zero JS shims) + real launchpad.wasm
 *   - Real static assets under pkgs/id-explorer/ and pkgs/id/examples/
 */
async function startIssue32083ExplorerServer(root, launchpadWasmBytes) {
  const explorerRoot = path.resolve(root, "pkgs/id-explorer");
  const webRuntimeRoot = path.resolve(root, "pkgs/id/examples/roc-web-wasm/web");
  const flockViewRoot = path.resolve(root, "pkgs/id/examples/flock-view");
  const studyExamplesRoot = path.resolve(root, "pkgs/id/apps/study/examples");
  const idExamplesRoot = path.resolve(root, "pkgs/id/examples");
  const builtPlatformsRoot = path.resolve(explorerRoot, "built/try/platforms");

  const harnessExplorerRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id-explorer");
  const harnessWebRuntimeRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web");
  const harnessFlockViewRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id/examples/flock-view");
  const harnessStudyExamplesRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id/apps/study/examples");
  const harnessIdExamplesRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id/examples");
  const harnessBuiltPlatformsRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id-explorer/built/try/platforms");

  const { leagueResponse } = await importRepoModule("pkgs/id-explorer/src/league.mjs");
  const { storeActor, storeResponse } = await importRepoModule("pkgs/id-explorer/src/store.mjs");
  const { catalogDb } = await importRepoModule("pkgs/id-explorer/test/catalog-db.mjs");

  const db = catalogDb();
  let server = null;
  try {
    const actor = await storeActor(
      "issuer/subject",
      "owner@example.org",
      "owner@example.org",
      "owner@example.org",
    );

    const serveFile = (res, filePath, overrideContentType = null) => {
      const ext = path.extname(filePath).toLowerCase();
      const contentType = overrideContentType || BROWSER_MIME_TYPES[ext] || "application/octet-stream";
      res.writeHead(200, { "Content-Type": contentType, "Cache-Control": "no-store" });
      res.end(readFileSync(filePath));
    };

    const virtualRuntimeFiles = new Map([
      ["/try/runtime.mjs", "runtime.mjs"],
      ["/try/store/runtime.mjs", "runtime.mjs"],
      ["/try/player/runtime.mjs", "runtime.mjs"],
      ["/try/player/renderer.mjs", "renderer.mjs"],
      ["/try/player/midway.mjs", "midway.mjs"],
      ["/try/player/live-session.mjs", "live-session.mjs"],
      ["/try/player/run-replay.mjs", "run-replay.mjs"],
      ["/try/platforms/flight/roc-web-wasm/web/runtime.mjs", "runtime.mjs"],
    ]);

    const counterWasms = new Map([
      ["/try/platforms/roc-counter.wasm", "pkgs/id/examples/roc-counter/counter.wasm"],
      ["/try/platforms/rust-counter.wasm", "pkgs/id/examples/rust-counter/counter.wasm"],
      ["/try/platforms/zig-counter.wasm", "pkgs/id/examples/zig-counter/counter.wasm"],
    ]);

    const stagedGuestWasms = new Map([
      [
        "/try/player/apps/chip8-web.wasm",
        [
          "pkgs/id-explorer/built/try/player/apps/chip8-web.wasm",
          "pkgs/id/examples/roc-web-wasm/web/apps/chip8-web.wasm",
          "pkgs/id/apps/chip8/web/chip8-web.wasm",
        ],
      ],
      [
        "/try/player/apps/study-web.wasm",
        [
          "pkgs/id-explorer/built/try/player/apps/study-web.wasm",
          "pkgs/id/examples/roc-web-wasm/web/apps/study-web.wasm",
          "pkgs/id/apps/study/web/study-web.wasm",
        ],
      ],
    ]);

    server = http.createServer(async (req, res) => {
      try {
        const rawUrl = req.url || "/";
        if (/%2e|%2f|%5c|%00|\0/i.test(rawUrl)) {
          res.writeHead(400, { "Content-Type": "text/plain; charset=utf-8" });
          res.end("Bad Request");
          return;
        }
        const url = new URL(rawUrl, "http://127.0.0.1");
        const pathname = decodeURIComponent(url.pathname);

        // Both Store and cabinet pages request standings on initial display.
        // Exercise the real handlers on the same isolated SQLite catalog.
        if (pathname === "/try/store/api" || pathname === "/try/league/api") {
          const chunks = [];
          for await (const chunk of req) chunks.push(chunk);
          const body = chunks.length ? Buffer.concat(chunks) : undefined;
          const headers = new Headers();
          for (const [k, v] of Object.entries(req.headers)) {
            if (typeof v === "string") headers.set(k, v);
          }
          const webReq = new Request(url.href, {
            method: req.method,
            headers,
            body: req.method === "GET" || req.method === "HEAD" ? undefined : body,
          });
          const apiRes = pathname === "/try/league/api"
            ? await leagueResponse(webReq, db, actor, () => true)
            : await storeResponse(webReq, db, actor);
          const resHeaders = { "Cache-Control": "no-store" };
          for (const [k, v] of apiRes.headers.entries()) resHeaders[k] = v;
          res.writeHead(apiRes.status, resHeaders);
          res.end(Buffer.from(await apiRes.arrayBuffer()));
          return;
        }

        // Real roc-web-wasm runtime JS assets served verbatim from pkgs/id/examples/roc-web-wasm/web/.
        if (virtualRuntimeFiles.has(pathname)) {
          const target = path.join(webRuntimeRoot, virtualRuntimeFiles.get(pathname));
          if (isContainedRegularFile(webRuntimeRoot, target, harnessWebRuntimeRoot, root)) {
            serveFile(res, target, "text/javascript; charset=utf-8");
            return;
          }
        }

        // Real compiled Roc WASM binary for Launchpad Store.
        if (pathname === "/try/store/launchpad.wasm") {
          res.writeHead(200, { "Content-Type": "application/wasm", "Cache-Control": "no-store" });
          res.end(launchpadWasmBytes);
          return;
        }

        // Real staged guest WASM binaries when prebuilt on disk.
        if (stagedGuestWasms.has(pathname)) {
          for (const rel of stagedGuestWasms.get(pathname)) {
            const relDir = path.dirname(rel);
            const baseDir = path.resolve(root, relDir);
            const candidate = path.resolve(root, rel);
            const fallbackDir = path.resolve(HARNESS_REPO_ROOT, relDir);
            if (isContainedRegularFile(baseDir, candidate, fallbackDir, root)) {
              serveFile(res, candidate, "application/wasm");
              return;
            }
          }
        }

        // Real Study deck JSON and real counter WASM modules from pkgs/id/.
        if (pathname === "/try/platforms/si-prefixes.json") {
          const deckPath = path.resolve(studyExamplesRoot, "si-prefixes.json");
          if (isContainedRegularFile(studyExamplesRoot, deckPath, harnessStudyExamplesRoot, root)) {
            serveFile(res, deckPath, "application/json; charset=utf-8");
            return;
          }
        }
        if (counterWasms.has(pathname)) {
          const wasmPath = path.resolve(root, counterWasms.get(pathname));
          if (isContainedRegularFile(idExamplesRoot, wasmPath, harnessIdExamplesRoot, root)) {
            serveFile(res, wasmPath, "application/wasm");
            return;
          }
        }

        // Real staged WASM-4 trail.wasm if present, else minimal valid W3C WASM-4 fixture module.
        if (pathname === "/try/platforms/trail.wasm") {
          const stagedTrail = path.resolve(builtPlatformsRoot, "trail.wasm");
          if (isContainedRegularFile(builtPlatformsRoot, stagedTrail, harnessBuiltPlatformsRoot, root)) {
            serveFile(res, stagedTrail, "application/wasm");
          } else {
            res.writeHead(200, { "Content-Type": "application/wasm", "Cache-Control": "no-store" });
            res.end(MINIMAL_WASM4_TRAIL_CARTRIDGE);
          }
          return;
        }

        // Real Flock Observatory preview assets when /try/platforms/?id=flock-roc redirects.
        if (pathname.startsWith("/try/platforms/flight/flock-view/")) {
          const rel = pathname.slice("/try/platforms/flight/flock-view/".length);
          if (!rel.includes("\0") && !rel.includes("\\") && !/(?:^|\/)\.\.(?:\/|$)/.test(rel)) {
            const target = path.resolve(flockViewRoot, rel || "live.html");
            if (isContainedRegularFile(flockViewRoot, target, harnessFlockViewRoot, root)) {
              serveFile(res, target);
              return;
            }
          }
        }

        // Real static files under pkgs/id-explorer/ for /try/* with strict path containment.
        if (!pathname.startsWith("/try/")) {
          res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
          res.end("Not found");
          return;
        }
        const rawRel = pathname.slice("/try/".length);
        if (rawRel.includes("\0") || rawRel.includes("\\") || /(?:^|\/)\.\.(?:\/|$)/.test(rawRel)) {
          res.writeHead(403, { "Content-Type": "text/plain; charset=utf-8" });
          res.end("Forbidden");
          return;
        }
        const collapsedRel = rawRel.replace(/\/+/g, "/").replace(/^\/+/, "");
        const relWithIndex =
          collapsedRel === ""
            ? "index.html"
            : collapsedRel.endsWith("/")
              ? `${collapsedRel}index.html`
              : collapsedRel;
        const relFile = path.posix.normalize(relWithIndex).replace(/^\/+/, "");
        if (relFile === ".." || relFile.startsWith("../") || relFile.includes("/../")) {
          res.writeHead(403, { "Content-Type": "text/plain; charset=utf-8" });
          res.end("Forbidden");
          return;
        }
        if (isBlockedExplorerRelFile(relFile)) {
          res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
          res.end(`Not found: ${pathname}`);
          return;
        }

        const direct = path.resolve(explorerRoot, relFile);
        if (isContainedRegularFile(explorerRoot, direct, harnessExplorerRoot, root)) {
          let blockedReal = false;
          try {
            const realDirect = realpathSync(direct);
            const realExplorerRoot = existsSync(explorerRoot) ? realpathSync(explorerRoot) : null;
            const realHarnessExplorerRoot = existsSync(harnessExplorerRoot)
              ? realpathSync(harnessExplorerRoot)
              : null;
            const isRealPathBlocked = (rootDir) => {
              if (!rootDir || !isLexicallyWithin(rootDir, realDirect)) return false;
              const realRel = path.relative(rootDir, realDirect).split(path.sep).join("/");
              return isBlockedExplorerRelFile(realRel);
            };
            blockedReal =
              isRealPathBlocked(realExplorerRoot) || isRealPathBlocked(realHarnessExplorerRoot);
          } catch {
            blockedReal = true;
          }
          if (blockedReal) {
            res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
            res.end(`Not found: ${pathname}`);
            return;
          }
          serveFile(res, direct);
          return;
        }

        res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
        res.end(`Not found: ${pathname}`);
      } catch (err) {
        res.writeHead(500, { "Content-Type": "text/plain; charset=utf-8" });
        res.end(err instanceof Error ? err.message : String(err));
      }
    });

    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, "127.0.0.1", resolve);
    });
    const addr = server.address();
    const origin = `http://127.0.0.1:${addr.port}`;
    return {
      origin,
      async close() {
        server.closeAllConnections?.();
        await new Promise((resolve) => server.close(() => resolve()));
        db.close();
      },
    };
  } catch (err) {
    if (server) {
      server.closeAllConnections?.();
      await new Promise((resolve) => server.close(() => resolve())).catch(() => {});
    }
    db.close();
    throw err;
  }
}

// ============================================================================
// Test 1: 23 TOML Declarations + check_declarations.py + Negative #21467 Gate
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "23 fantasy-console TOML declarations pass check_declarations.py as cartridge-machine and enforce strict #21467 promotion gate",
  ),
  async () => {
    const checkerPath = repoPath("pkgs/id/platforms/fantasy-console/check_declarations.py");

    // 1. Authoritative CLI execution.
    const cli = await runPythonIsolated([checkerPath]);
    assert.equal(
      cli.status,
      0,
      `check_declarations.py failed (exit ${cli.status}):\nstdout: ${cli.stdout}\nstderr: ${cli.stderr}`,
    );
    assert.match(cli.stdout, /^CHECK_OK\b/);
    assert.ok(
      cli.stdout.includes("23 cartridge machine declarations"),
      `Expected '23 cartridge machine declarations' in stdout, got: ${cli.stdout}`,
    );
    for (const stem of EXPECTED_23_TOML_STEMS) {
      assert.ok(
        cli.stdout.includes(stem),
        `check_declarations.py stdout missing declaration stem '${stem}': ${cli.stdout}`,
      );
    }

    // 2. #3352 strict CLI argument contract refusal.
    const stray = await runPythonIsolated([checkerPath, "--unexpected"]);
    assert.equal(stray.status, 2, `Expected exit 2 on stray arg, got ${stray.status}`);
    assert.match(stray.stderr, /usage:/i);

    // 3. Parse all 24 *.toml files = minimal-profile.toml + exact 23 cartridge-machine TOMLs.
    const parsed = await parseFantasyConsoleTomls();
    const stems = Object.keys(parsed).sort();
    assert.equal(stems.length, 24, `Expected 24 *.toml files, found ${stems.length}: ${stems.join(", ")}`);
    assert.ok(Object.hasOwn(parsed, "minimal-profile"), "Missing minimal-profile.toml");
    assert.equal(parsed["minimal-profile"].format_version, 1);
    assert.equal(parsed["minimal-profile"].kind, "profile");

    const machineStems = stems.filter((s) => s !== "minimal-profile");
    assert.deepEqual(machineStems, [...EXPECTED_23_TOML_STEMS]);

    const allowedMachineTiers = new Set([
      "cartridge-runtime",
      "clean-room-subset",
      "homebrew-subset",
    ]);

    for (const stem of machineStems) {
      const decl = parsed[stem];
      assert.equal(decl.format_version, 1, `${stem}.toml: format_version must be 1`);
      assert.equal(decl.kind, "cartridge-machine", `${stem}.toml: kind must be 'cartridge-machine'`);
      assert.equal(decl.roc_app_platform, false, `${stem}.toml: roc_app_platform must be false`);
      assert.equal(
        decl.provenance,
        "host-attested-catalogue",
        `${stem}.toml: provenance must be 'host-attested-catalogue'`,
      );
      assert.equal(
        Object.hasOwn(decl, "conformance"),
        false,
        `${stem}.toml: cartridge-machine must not carry [conformance]`,
      );
      const compat = decl.compatibility;
      assert.ok(compat && typeof compat === "object", `${stem}.toml: missing [compatibility]`);
      assert.ok(
        typeof compat.upstream_name === "string" && compat.upstream_name.trim().length > 0,
        `${stem}.toml: compatibility.upstream_name must be non-empty`,
      );
      assert.ok(
        allowedMachineTiers.has(compat.tier),
        `${stem}.toml: unexpected compatibility.tier '${compat.tier}'`,
      );
      assert.ok(
        typeof compat.guest_format === "string" && compat.guest_format.trim().length > 0,
        `${stem}.toml: compatibility.guest_format must be non-empty`,
      );
      assert.ok(
        typeof compat.scope === "string" && compat.scope.trim().length > 0,
        `${stem}.toml: compatibility.scope must be non-empty`,
      );
    }

    for (const nonFixed of ["pyxel", "liko12", "lowres-nx"]) {
      assert.equal(
        parsed[nonFixed]?.components?.cartridge?.fixed_bytecode_vm,
        false,
        `${nonFixed}.toml must honestly declare components.cartridge.fixed_bytecode_vm = false`,
      );
    }

    // 4. Negative & positive #21467 promotion gate checks via ephemeral mkdtempSync copy.
    const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-32083-decls-"));
    ACTIVE_TMP_DIRS.add(tmpDir);
    try {
      const declRoot = repoPath("pkgs/id/platforms/fantasy-console");
      for (const file of ["wasm4.toml", "chip8.toml", "minimal-profile.toml"]) {
        copyFileSync(path.join(declRoot, file), path.join(tmpDir, file));
      }
      const baseWasm4 = readFileSync(path.join(declRoot, "wasm4.toml"), "utf8");
      const candidatePath = path.join(tmpDir, "candidate.toml");
      const baseCandidate = baseWasm4.replace('name = "wasm-4"', 'name = "promoted-candidate"');

      const invokeRunChecks = async () => {
        const py = [
          "import importlib.util, json, pathlib, sys",
          "sys.dont_write_bytecode = True",
          "spec = importlib.util.spec_from_file_location('check_declarations', sys.argv[1])",
          "mod = importlib.util.module_from_spec(spec)",
          "spec.loader.exec_module(mod)",
          "names, errs = mod.run_checks(declarations_dir=pathlib.Path(sys.argv[2]), id_root=pathlib.Path(sys.argv[3]))",
          "print(json.dumps({'names': names, 'errs': errs}))",
        ].join("\n");
        const res = await runPythonIsolated(["-c", py, checkerPath, tmpDir, repoPath("pkgs/id")]);
        assert.equal(res.status, 0, `run_checks harness failed: ${res.stderr}`);
        return JSON.parse(res.stdout);
      };

      // Case A: Legacy kind = "platform" rejected.
      writeFileSync(
        candidatePath,
        baseCandidate.replace(/^kind = "cartridge-machine"$/m, 'kind = "platform"'),
        "utf8",
      );
      const legacyRes = await invokeRunChecks();
      assert.ok(
        legacyRes.errs.some((e) => /legacy kind 'platform' is rejected/i.test(e)),
        `Expected legacy kind='platform' rejection, got: ${JSON.stringify(legacyRes.errs)}`,
      );

      // Case B: roc-app-platform missing [conformance] rejected.
      const promotedHeader = baseCandidate
        .replace(/^kind = "cartridge-machine"$/m, 'kind = "roc-app-platform"')
        .replace(/^roc_app_platform = false$/m, "roc_app_platform = true")
        .replace(/^tier = "cartridge-runtime"$/m, 'tier = "id-roc-catalog"');
      writeFileSync(candidatePath, promotedHeader, "utf8");
      const missingConfRes = await invokeRunChecks();
      assert.ok(
        missingConfRes.errs.some((e) => /requires a \[conformance\] table/i.test(e)),
        `Expected missing [conformance] rejection, got: ${JSON.stringify(missingConfRes.errs)}`,
      );

      // Case C: 50/100 tie (not strict majority) rejected.
      const tieConformance = [
        "",
        "[conformance]",
        'gate = "id-platform-conformance"',
        "issue = 21467",
        'catalog = "id-core-v1"',
        "eligible_count = 100",
        "runnable_count = 50",
        'evidence_ref = "issue #21467 platform_conformance_kit"',
        "",
        "[[conformance.exclusions]]",
        'reason = "desktop-native-only"',
        "count = 50",
        "",
      ].join("\n");
      writeFileSync(candidatePath, promotedHeader + tieConformance, "utf8");
      const tieRes = await invokeRunChecks();
      assert.ok(
        tieRes.errs.some((e) => /strict catalog majority/i.test(e)),
        `Expected 50/100 tie rejection, got: ${JSON.stringify(tieRes.errs)}`,
      );

      // Case D: Placeholder evidence_ref ("TODO #21467") rejected.
      const placeholderConformance = [
        "",
        "[conformance]",
        'gate = "id-platform-conformance"',
        "issue = 21467",
        'catalog = "id-core-v1"',
        "eligible_count = 100",
        "runnable_count = 51",
        'evidence_ref = "TODO #21467"',
        "",
        "[[conformance.exclusions]]",
        'reason = "desktop-native-only"',
        "count = 49",
        "",
      ].join("\n");
      writeFileSync(candidatePath, promotedHeader + placeholderConformance, "utf8");
      const placeholderRes = await invokeRunChecks();
      assert.ok(
        placeholderRes.errs.some((e) => /evidence_ref/i.test(e)),
        `Expected placeholder evidence_ref rejection, got: ${JSON.stringify(placeholderRes.errs)}`,
      );

      // Case E: Valid #21467 promotion (51/100, exclusions=49, tier=id-roc-catalog) accepted.
      const validConformance = placeholderConformance.replace(
        'evidence_ref = "TODO #21467"',
        'evidence_ref = "issue #21467 platform_conformance_kit"',
      );
      writeFileSync(candidatePath, promotedHeader + validConformance, "utf8");
      const validRes = await invokeRunChecks();
      assert.deepEqual(
        validRes.errs,
        [],
        `Expected valid #21467 promotion to pass, got errors: ${JSON.stringify(validRes.errs)}`,
      );
    } finally {
      removeTrackedTmpDir(tmpDir);
    }
  },
);

// ============================================================================
// Test 2: All 25 defaultRegistry Systems + TOML Parity + Legacy Defaults
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "defaultRegistry classifies all 25 Epic #31813 systems as cartridge-machine aligned with TOMLs and preserves legacy defaults",
  ),
  async () => {
    const {
      ALLOWED_COMPATIBILITY_TIERS,
      ALLOWED_RUNTIME_KINDS,
      BUILTIN_SYSTEMS,
      RUNTIME_CLASSIFICATION_SCHEMA,
      defaultRegistry,
      validateSystemDescriptor,
    } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");

    assert.equal(RUNTIME_CLASSIFICATION_SCHEMA, "id.runtime-classification/v1");
    assert.deepEqual([...ALLOWED_RUNTIME_KINDS], [
      "cartridge-machine",
      "fixture-subset",
      "id-roc-platform",
    ]);
    assert.deepEqual([...ALLOWED_COMPATIBILITY_TIERS], [
      "cartridge-runtime",
      "clean-room-subset",
      "homebrew-subset",
      "fixture-preview",
      "id-roc-catalog",
    ]);

    const systems = defaultRegistry.list();
    assert.deepEqual(
      systems.map((s) => s.systemId),
      [...ALL_SYSTEM_IDS],
    );
    assert.equal(defaultRegistry.listByRuntimeKind("cartridge-machine").length, 25);
    assert.equal(defaultRegistry.listByRuntimeKind("id-roc-platform").length, 0);
    assert.equal(defaultRegistry.listByRuntimeKind("fixture-subset").length, 0);

    const parsedTomls = await parseFantasyConsoleTomls();

    for (const sys of systems) {
      assert.equal(sys.runtimeKind, "cartridge-machine", `${sys.systemId}: runtimeKind`);
      assert.equal(sys.rocAppPlatform, false, `${sys.systemId}: rocAppPlatform`);
      assert.equal(
        sys.rocPlatformConformance,
        undefined,
        `${sys.systemId}: cartridge-machine must not carry rocPlatformConformance`,
      );
      assert.ok(sys.compatibility && typeof sys.compatibility === "object", `${sys.systemId}: compatibility`);
      assert.equal(Object.isFrozen(sys.compatibility), true, `${sys.systemId}: compatibility must be frozen`);
      assert.notEqual(
        sys.compatibility.tier,
        "id-roc-catalog",
        `${sys.systemId}: cartridge-machine must not use id-roc-catalog tier`,
      );
      assert.ok(
        ALLOWED_COMPATIBILITY_TIERS.includes(sys.compatibility.tier),
        `${sys.systemId}: invalid compatibility.tier '${sys.compatibility.tier}'`,
      );
      assert.ok(sys.compatibility.upstreamName.trim().length > 0);
      assert.ok(sys.compatibility.guestFormat.trim().length > 0);
      assert.ok(sys.compatibility.scope.trim().length > 0);
      assert.equal(sys.cabinetRoute, `/try/system/${sys.systemId}/`);
      assert.equal(existsSync(repoPath(sys.declarationPath)), true, `Missing ${sys.declarationPath}`);
      assert.equal(existsSync(repoPath(sys.adapterModule)), true, `Missing ${sys.adapterModule}`);

      // Cross-check exact TOML parity (superchip/xochip share chip8.toml).
      const tomlStem = path.basename(sys.declarationPath, ".toml");
      const toml = parsedTomls[tomlStem];
      assert.ok(toml, `${sys.systemId}: missing parsed TOML '${tomlStem}'`);
      assert.equal(
        toml.compatibility.tier,
        sys.compatibility.tier,
        `${sys.systemId}: registry compatibility.tier must match ${tomlStem}.toml`,
      );
      if (sys.systemId !== "superchip" && sys.systemId !== "xochip") {
        assert.equal(
          toml.compatibility.upstream_name,
          sys.compatibility.upstreamName,
          `${sys.systemId}: registry upstreamName must match ${tomlStem}.toml`,
        );
      }
    }

    // Backward-compatible legacy default: omitting runtimeKind and rocAppPlatform defaults safely.
    const legacyClone = structuredClone(BUILTIN_SYSTEMS[0]);
    delete legacyClone.runtimeKind;
    delete legacyClone.rocAppPlatform;
    const legacyRes = validateSystemDescriptor(legacyClone);
    assert.equal(legacyRes.ok, true, `Legacy descriptor without classification failed: ${legacyRes.reason}`);
    assert.equal(legacyRes.value.runtimeKind, "cartridge-machine");
    assert.equal(legacyRes.value.rocAppPlatform, false);
  },
);

// ============================================================================
// Test 3: #21467 Promotion Gate + All 25 Built-In Adapters Anti-Spoofing
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "SystemRegistry and all 25 built-in adapters enforce #21467 promotion gate and block forged id-roc-platform overrides",
  ),
  async () => {
    const {
      BUILTIN_SYSTEMS,
      createSystemRegistry,
      defaultRegistry,
      validateSystemDescriptor,
    } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");
    const { assertAdapterContract } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapter-contract.mjs",
    );

    const syntheticBase = {
      ...structuredClone(BUILTIN_SYSTEMS[0]),
      systemId: "roc-synthetic",
      profileId: "roc-synthetic-v1",
      runtimeId: "roc-synthetic",
      cabinetRoute: "/try/system/roc-synthetic/",
    };

    const invalidCases = [
      {
        label: "contradictory cartridge-machine + rocAppPlatform:true",
        desc: { ...structuredClone(syntheticBase), runtimeKind: "cartridge-machine", rocAppPlatform: true },
      },
      {
        label: "contradictory id-roc-platform + rocAppPlatform:false",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: false,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
        },
      },
      {
        label: "non-platform carrying rocPlatformConformance",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "cartridge-machine",
          rocAppPlatform: false,
          rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
        },
      },
      {
        label: "id-roc-platform missing rocPlatformConformance",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
        },
      },
      {
        label: "50/100 tie (not strict majority)",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            runnableCount: 50,
            exclusions: [{ reason: "desktop-native-only", count: 50 }],
          },
        },
      },
      {
        label: "wrong conformance gate name",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            gate: "custom-gate",
          },
        },
      },
      {
        label: "wrong conformance issue number",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            issue: 32083,
          },
        },
      },
      {
        label: "mismatched exclusion count sum",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            exclusions: [{ reason: "desktop-native-only", count: 48 }],
          },
        },
      },
      {
        label: "placeholder evidenceRef 'TODO #21467'",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            evidenceRef: "TODO #21467",
          },
        },
      },
      {
        label: "placeholder evidenceRef 'none'",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            evidenceRef: "none",
          },
        },
      },
      {
        label: "id-roc-platform with non-catalog tier",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "cartridge-runtime" },
          rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
        },
      },
      {
        label: "cartridge-machine claiming id-roc-catalog tier",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "cartridge-machine",
          rocAppPlatform: false,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
        },
      },
      {
        label: "fixture-subset claiming id-roc-catalog tier",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "fixture-subset",
          rocAppPlatform: false,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
        },
      },
    ];

    for (const tc of invalidCases) {
      const res = validateSystemDescriptor(tc.desc);
      assert.equal(res.ok, false, `Expected rejection for ${tc.label}`);
    }

    // createSystemRegistry throws on forged descriptor without conformance.
    const forgedNoConf = {
      ...structuredClone(syntheticBase),
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
    };
    assert.throws(() => createSystemRegistry([forgedNoConf]), /Invalid system descriptor/i);

    // Valid synthetic id-roc-platform with #21467 conformance succeeds.
    const validSyntheticPlatform = {
      ...structuredClone(syntheticBase),
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
      rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
    };
    const validReg = createSystemRegistry([validSyntheticPlatform]);
    assert.equal(validReg.listByRuntimeKind("id-roc-platform").length, 1);
    assert.equal(validReg.get("roc-synthetic").rocAppPlatform, true);

    // All 25 built-in adapters pass Contract #3 as cartridge-machine and refuse promotion overrides.
    for (const sys of defaultRegistry.list()) {
      const mod = await importRepoModule(sys.adapterModule);
      assert.equal(typeof mod.createAdapter, "function", `${sys.systemId}: missing createAdapter`);

      const adapter = mod.createAdapter(sys);
      const desc = assertAdapterContract(adapter);
      assert.equal(desc.runtimeKind, "cartridge-machine", `${sys.systemId}: adapter runtimeKind`);
      assert.equal(desc.rocAppPlatform, false, `${sys.systemId}: adapter rocAppPlatform`);
      assert.equal(desc.profileId, sys.profileId, `${sys.systemId}: adapter profileId`);
      assert.ok(desc.compatibility, `${sys.systemId}: adapter compatibility`);

      // Even WITH valid #21467 conformance metadata, built-in cartridge machines refuse promotion.
      const forged = {
        ...structuredClone(sys),
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: { ...sys.compatibility, tier: "id-roc-catalog" },
        rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
      };
      assert.throws(
        () => mod.createAdapter(forged),
        /cannot be promoted to id-roc-platform/i,
        `${sys.systemId}: createAdapter(forged) must reject promotion`,
      );
      assert.throws(
        () => mod.createAdapter({ descriptor: forged }),
        /cannot be promoted to id-roc-platform/i,
        `${sys.systemId}: createAdapter({ descriptor: forged }) must reject promotion`,
      );
    }
  },
);

// ============================================================================
// Test 4: Contract #2 cartridge-manifest Backward Compatibility & #32083 Fields
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "cartridge-manifest Contract #2 preserves 17 legacy required keys, validates optional #32083 fields, and rejects id-roc-platform claims",
  ),
  async () => {
    const {
      CARTRIDGE_MANIFEST_SCHEMA,
      OPTIONAL_KEYS,
      validateCartridgeManifest,
    } = await importRepoModule("pkgs/id-explorer/platforms/cartridge-manifest.mjs");
    const { BUILTIN_SYSTEMS, defaultRegistry, validateSystemDescriptor } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );

    const schema = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/cartridge-manifest.schema.json"), "utf8"),
    );
    assert.equal(CARTRIDGE_MANIFEST_SCHEMA, "id.cartridge-manifest/v1");
    assert.equal(schema.additionalProperties, false);
    assert.equal(schema.required.length, 17);
    assert.deepEqual([...OPTIONAL_KEYS], [
      "runtimeKind",
      "rocAppPlatform",
      "compatibilityScope",
      "vendorUrl",
      "vendorRevision",
      "licenseState",
    ]);
    assert.deepEqual(schema.properties.runtimeKind.enum, ["cartridge-machine", "fixture-subset"]);
    assert.equal(schema.properties.rocAppPlatform.const, false);
    assert.equal(schema.properties.compatibilityScope.pattern, "\\S");

    const wasm4Sys = defaultRegistry.get("wasm4");
    const fixtures = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/wasm4/manifest.json"), "utf8"),
    );
    assert.ok(Array.isArray(fixtures) && fixtures.length >= 1);
    const legacyEntry = structuredClone(fixtures[0]);
    assert.equal(Object.keys(legacyEntry).length, 17);

    // 1. Existing 17-key manifest validates cleanly without optional keys.
    const legacyRes = validateCartridgeManifest(legacyEntry, wasm4Sys);
    assert.equal(legacyRes.ok, true, `Legacy 17-key manifest failed: ${legacyRes.reason}`);
    assert.equal(Object.hasOwn(legacyRes.value, "runtimeKind"), false);

    // 2. Entry with valid optional #32083 fields validates cleanly.
    const annotatedEntry = {
      ...legacyEntry,
      runtimeKind: "cartridge-machine",
      rocAppPlatform: false,
      compatibilityScope: "WASM-4 cart ABI only; not an ID/Roc app platform.",
    };
    const annotatedRes = validateCartridgeManifest(annotatedEntry, wasm4Sys);
    assert.equal(annotatedRes.ok, true, `Annotated manifest failed: ${annotatedRes.reason}`);
    assert.equal(annotatedRes.value.runtimeKind, "cartridge-machine");
    assert.equal(annotatedRes.value.rocAppPlatform, false);

    // 3. Rejects invalid optional classification fields.
    assert.equal(
      validateCartridgeManifest({ ...legacyEntry, runtimeKind: "id-roc-platform" }, wasm4Sys).ok,
      false,
      "Manifest must reject runtimeKind='id-roc-platform'",
    );
    assert.equal(
      validateCartridgeManifest({ ...legacyEntry, rocAppPlatform: true }, wasm4Sys).ok,
      false,
      "Manifest must reject rocAppPlatform=true",
    );
    assert.equal(
      validateCartridgeManifest({ ...legacyEntry, runtimeKind: "fixture-subset" }, wasm4Sys).ok,
      false,
      "Manifest must reject mismatched runtimeKind='fixture-subset' against cartridge-machine wasm4",
    );
    assert.equal(
      validateCartridgeManifest({ ...legacyEntry, compatibilityScope: "   \t\n " }, wasm4Sys).ok,
      false,
      "Manifest must reject whitespace-only compatibilityScope",
    );

    // 4. Rejects targeting a synthetic id-roc-platform descriptor even with a legacy 17-key manifest.
    const syntheticPlatformRes = validateSystemDescriptor({
      ...structuredClone(BUILTIN_SYSTEMS[0]),
      systemId: "wasm4",
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { ...BUILTIN_SYSTEMS[0].compatibility, tier: "id-roc-catalog" },
      rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
    });
    assert.equal(syntheticPlatformRes.ok, true);
    assert.equal(
      validateCartridgeManifest(legacyEntry, syntheticPlatformRes.value).ok,
      false,
      "Cartridge manifest must refuse targeting an id-roc-platform descriptor",
    );
  },
);

// ============================================================================
// Test 5: Explorer profiles.mjs & listings.mjs Clean 3-Way Partition
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "Explorer profiles.mjs and listings.mjs cleanly partition 8 ID/Roc platforms, 2 cartridge machines, and 5 fixture subsets",
  ),
  async () => {
    const { profiles } = await importRepoModule("pkgs/id-explorer/platforms/profiles.mjs");
    const { platforms: listings } = await importRepoModule("pkgs/id-explorer/platforms/listings.mjs");

    assert.equal(profiles.length, 15, `Expected 15 profiles, got ${profiles.length}`);
    assert.equal(listings.length, 15, `Expected 15 listings, got ${listings.length}`);
    assert.deepEqual(
      profiles.map((p) => p.id).sort(),
      listings.map((l) => l.id).sort(),
      "profiles.mjs and listings.mjs must have 1:1 ID parity",
    );

    const listingById = new Map(listings.map((l) => [l.id, l]));

    const genuinePlatforms = profiles.filter((p) => p.kind === "platform");
    const cartridgeMachines = profiles.filter((p) => p.kind === "cartridge-machine");
    const fixtureSubsets = profiles.filter((p) => p.kind === "fixture-subset");

    assert.equal(
      genuinePlatforms.length + cartridgeMachines.length + fixtureSubsets.length,
      15,
      "Every profile entry must fall into one of the 3 taxonomy buckets",
    );
    assert.deepEqual(
      genuinePlatforms.map((p) => p.id).sort(),
      [...EXPECTED_8_PROFILE_PLATFORMS],
    );
    assert.deepEqual(
      cartridgeMachines.map((p) => p.id).sort(),
      [...EXPECTED_2_CARTRIDGE_PREVIEWS],
    );
    assert.deepEqual(
      fixtureSubsets.map((p) => p.id).sort(),
      [...EXPECTED_5_FIXTURE_SUBSETS],
    );

    for (const p of genuinePlatforms) {
      const l = listingById.get(p.id);
      assert.equal(p.runtimeKind, "id-roc-platform");
      assert.equal(p.rocAppPlatform, true);
      assert.equal(p.compatibilityTier, "id-roc-catalog");
      assert.equal(l.kind, "platform");
      assert.equal(l.runtimeKind, "id-roc-platform");
      assert.equal(l.rocAppPlatform, true);
      assert.equal(l.compatibilityTier, "id-roc-catalog");
      assert.equal(l.primaryGenre, "platform");
      assert.equal(l.genres.includes("platform"), true);
      assert.equal(l.machineTarget, undefined);
    }

    const expectedRoutes = { "chip-8": "/try/system/chip8/", "wasm-4": "/try/system/wasm4/" };
    const expectedTargets = { "chip-8": "CHIP-8", "wasm-4": "WASM-4" };
    for (const p of cartridgeMachines) {
      const l = listingById.get(p.id);
      assert.equal(p.runtimeKind, "cartridge-machine");
      assert.equal(p.rocAppPlatform, false);
      assert.equal(p.consoleRoute, expectedRoutes[p.id]);
      assert.equal(l.kind, "cartridge-machine");
      assert.equal(l.runtimeKind, "cartridge-machine");
      assert.equal(l.rocAppPlatform, false);
      assert.equal(l.consoleRoute, expectedRoutes[p.id]);
      assert.notEqual(l.primaryGenre, "platform");
      assert.equal(l.genres.includes("platform"), false);
      assert.deepEqual(l.platforms, ["Web"]);
      assert.equal(l.machineTarget, expectedTargets[p.id]);

      // Zero generic "Browser platform" or "Platform preview(s)" wording on cartridge machine entries.
      const serialized = JSON.stringify({ profile: p, listing: l });
      assert.equal(/Browser platform/i.test(serialized), false, `${p.id} must not claim 'Browser platform'`);
      assert.equal(/Platform previews?\b/i.test(serialized), false, `${p.id} must not claim 'Platform preview(s)'`);
    }

    const expectedPreviewRoles = {
      "rust-world": "guest-sdk",
      "zig-sdk": "guest-sdk",
      "roc-egui": "desktop-preview",
      "roc-iced": "desktop-preview",
      "flock-roc": undefined,
    };
    for (const p of fixtureSubsets) {
      const l = listingById.get(p.id);
      assert.equal(p.runtimeKind, "fixture-subset");
      assert.equal(p.rocAppPlatform, false);
      assert.equal(p.compatibilityTier, "fixture-preview");
      assert.equal(p.previewRole, expectedPreviewRoles[p.id]);
      assert.equal(l.kind, "fixture-subset");
      assert.equal(l.runtimeKind, "fixture-subset");
      assert.equal(l.rocAppPlatform, false);
      assert.equal(l.compatibilityTier, "fixture-preview");
      assert.equal(l.previewRole, expectedPreviewRoles[p.id]);
      assert.notEqual(l.primaryGenre, "platform");
      assert.equal(l.genres.includes("platform"), false);
      assert.deepEqual(l.platforms, ["Web"]);
      assert.ok(typeof l.machineTarget === "string" && l.machineTarget.length > 0);

      // Zero generic "Browser platform" or "Platform preview(s)" wording on fixture-subset entries.
      const serialized = JSON.stringify({ profile: p, listing: l });
      assert.equal(/Browser platform/i.test(serialized), false, `${p.id} must not claim 'Browser platform'`);
      assert.equal(/Platform previews?\b/i.test(serialized), false, `${p.id} must not claim 'Platform preview(s)'`);
    }
  },
);

// ============================================================================
// Test 6: Launchpad src/store.mjs, store/store.mjs & platform.mjs Labels,
//         system/system.mjs Badges & super/cabinet.mjs Helpers
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "Launchpad discoverCatalog, live Chromium Store/Platform UI labels, system.mjs badges, and super/cabinet.mjs enforce #32083 honesty",
  ),
  { timeout: 90000 },
  async (t) => {
    const { discoverCatalog } = await importRepoModule("pkgs/id-explorer/src/store.mjs");
    const { formatRuntimeClassification } = await importRepoModule("pkgs/id-explorer/system/system.mjs");
    const { cabinetURL, genreScreenMotif, resolvePrimaryGenre } = await importRepoModule(
      "pkgs/id-explorer/super/cabinet.mjs",
    );
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );

    // 1. Canonical catalog discovery (src/store.mjs).
    const catalog = discoverCatalog({ includeFixtures: false });
    assert.ok(Array.isArray(catalog.apps) && catalog.apps.length > 0);

    const storePlatforms = catalog.apps.filter(
      (a) => a.kind === "platform" || a.rocAppPlatform === true,
    );
    const storeMachines = catalog.apps.filter((a) => a.kind === "cartridge-machine");
    const storeFixtures = catalog.apps.filter((a) => a.kind === "fixture-subset");

    assert.deepEqual(
      storePlatforms.map((a) => a.id).sort(),
      [...EXPECTED_9_STORE_PLATFORMS],
    );
    for (const p of storePlatforms) {
      assert.equal(p.kind, "platform");
      assert.equal(p.runtimeKind, "id-roc-platform");
      assert.equal(p.rocAppPlatform, true);
      assert.equal(p.primaryGenre, "platform");
    }

    assert.deepEqual(
      storeMachines.map((a) => a.id).sort(),
      [...EXPECTED_2_CARTRIDGE_PREVIEWS],
    );
    for (const m of storeMachines) {
      assert.equal(m.runtimeKind, "cartridge-machine");
      assert.equal(m.rocAppPlatform, false);
      assert.equal(m.leaderboardSupport?.eligible, false);
      assert.equal(m.leaderboardSupport?.reason, "cartridge_machine");
      assert.equal(m.hosts?.world?.status, "unsupported");
      assert.notEqual(m.primaryGenre, "platform");
    }

    assert.deepEqual(
      storeFixtures.map((a) => a.id).sort(),
      [...EXPECTED_5_FIXTURE_SUBSETS],
    );
    for (const f of storeFixtures) {
      assert.equal(f.runtimeKind, "fixture-subset");
      assert.equal(f.rocAppPlatform, false);
      assert.equal(f.leaderboardSupport?.eligible, false);
      assert.equal(f.leaderboardSupport?.reason, "fixture_subset");
      assert.notEqual(f.primaryGenre, "platform");
    }

    // 2. Live opaque-box headless Chromium verification of /try/store/ (store/store.mjs)
    //    and /try/platforms/?id=... (platforms/platform.mjs) served strictly from getRepoRoot()
    //    with real roc-web-wasm runtime assets and genuine compiled launchpad.wasm.
    const root = getRepoRoot();
    let server = null;
    let browser = null;
    let context = null;
    let page = null;
    let chromePromise = null;
    let browserClosePromise = null;
    const testAbort = new AbortController();
    ACTIVE_ABORT_CONTROLLERS.add(testAbort);

    const closeBrowserOnce = async () => {
      const b = browser;
      browser = null;
      if (b) {
        const p = b.close().catch(() => {});
        browserClosePromise = browserClosePromise
          ? Promise.allSettled([browserClosePromise, p])
          : p;
      }
      if (browserClosePromise) {
        await browserClosePromise;
      }
    };

    const cleanupResources = async () => {
      if (chromePromise && !browser && !browserClosePromise) {
        await Promise.race([
          chromePromise.catch(() => null),
          new Promise((resolve) => setTimeout(resolve, 1500)),
        ]);
      }
      const p = page;
      page = null;
      if (p) await p.close().catch(() => {});
      const c = context;
      context = null;
      if (c) await c.close().catch(() => {});
      await closeBrowserOnce();
      const s = server;
      server = null;
      if (s) await s.close().catch(() => {});
    };

    ACTIVE_ASYNC_CLEANUPS.add(cleanupResources);
    const onTestAbort = () => {
      testAbort.abort(t.signal.reason || new Error("Test 6 timed out"));
      void cleanupResources();
    };
    if (t.signal.aborted) {
      onTestAbort();
    } else {
      t.signal.addEventListener("abort", onTestAbort, { once: true });
    }

    try {
      if (terminationObserved || testAbort.signal.aborted) {
        throw testAbort.signal.reason || new Error("Test 6 aborted before launch");
      }
      chromePromise = launchHeadlessChrome({
        handleSIGTERM: false,
        handleSIGINT: false,
        handleSIGHUP: false,
      }).then(async (res) => {
        browser = res.browser;
        if (terminationObserved || testAbort.signal.aborted) {
          await closeBrowserOnce();
        }
        return res;
      });
      const [wasmSettled, chromeSettled] = await Promise.allSettled([
        resolveOrBuildLaunchpadWasm(root, testAbort.signal),
        chromePromise,
      ]);
      if (wasmSettled.status === "rejected") {
        throw wasmSettled.reason;
      }
      if (chromeSettled.status === "rejected") {
        throw chromeSettled.reason;
      }
      if (testAbort.signal.aborted) {
        throw testAbort.signal.reason || new Error("Test 6 aborted");
      }

      server = await startIssue32083ExplorerServer(root, wasmSettled.value);
      context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
      page = await context.newPage();

      const pageErrors = [];
      page.on("pageerror", (err) => {
        pageErrors.push(err instanceof Error ? err.message : String(err));
      });

      const readCardIds = () =>
        page
          .locator("#cards button[data-id]")
          .evaluateAll((nodes) => nodes.map((n) => n.dataset.id).sort());

      const readCompatFacts = async () => {
        const specs = page.locator("#detail details.specs");
        const isOpen = await specs.evaluate((el) => el.open);
        if (!isOpen) {
          await page.locator("#detail details.specs > summary").click();
          await page.waitForFunction(
            () => document.querySelector("#detail details.specs")?.open === true,
            null,
            { timeout: 5000 },
          );
        }
        const specsText = await specs.innerText();
        const facts = await page.locator("#detail details.specs dl.facts").first().evaluate((dl) => {
          const rows = {};
          for (const div of dl.querySelectorAll(":scope > div")) {
            const dt = div.querySelector("dt")?.textContent?.trim();
            const dd = div.querySelector("dd")?.textContent?.trim() ?? "";
            if (dt) rows[dt] = dd;
          }
          return rows;
        });
        return { facts, specsText };
      };

      const selectCardAndWait = async (id) => {
        const btn = page.locator(`#cards button[data-id="${id}"]`);
        await btn.waitFor({ state: "visible", timeout: 10000 });
        await btn.click();
        await page.waitForSelector(`#cards button[data-id="${id}"][aria-current="true"]`, {
          timeout: 5000,
        });
      };

      const disclosureSentence =
        "Not an ID/Roc app platform (promotion requires #21467 conformance).";
      const allNonAppIds = [
        ...EXPECTED_2_CARTRIDGE_PREVIEWS,
        ...EXPECTED_5_FIXTURE_SUBSETS,
      ];

      // 2a. Live /try/store/ behavioral assertions.
      const storeResp = await page.goto(`${server.origin}/try/store/`, {
        waitUntil: "domcontentloaded",
        timeout: 20000,
      });
      assert.equal(storeResp.status(), 200, "GET /try/store/ must return HTTP 200");
      await page.locator("#cards button[data-id]").first().waitFor({
        state: "visible",
        timeout: 15000,
      });

      const platformTab = page.locator('[data-tab="platform"]');
      const machineTab = page.locator('[data-tab="machine"]');

      // Start on default All tab: verify all 5 fixture-subset card captions AND #detail drawers
      // (flock-roc, roc-egui, roc-iced, rust-world, zig-sdk) including opened details.specs.
      for (const fixId of EXPECTED_5_FIXTURE_SUBSETS) {
        const cardText = await page.locator(`#cards button[data-id="${fixId}"]`).innerText();
        assert.match(cardText, /Fixture preview/i, `${fixId} card must say Fixture preview`);
        assert.doesNotMatch(
          cardText,
          /Browser platform/i,
          `${fixId} card must not say Browser platform`,
        );
        assert.doesNotMatch(
          cardText,
          /Platform previews?\b/i,
          `${fixId} card must not say Platform preview(s)`,
        );
      }

      for (const fixId of EXPECTED_5_FIXTURE_SUBSETS) {
        await selectCardAndWait(fixId);
        const detailText = await page.locator("#detail").innerText();
        const detailTags = (await page.locator("#detail .tags").first().innerText()).trim();
        assert.match(
          detailTags,
          /Examples & Fixtures/i,
          `${fixId} #detail .tags must show Examples & Fixtures, got: ${detailTags}`,
        );
        assert.doesNotMatch(
          detailTags,
          /ID\/Roc app platform|Browser platform|Platform previews?\b/i,
          `${fixId} #detail .tags must not claim ID/Roc app platform, Browser platform, or Platform preview(s): ${detailTags}`,
        );
        assert.match(detailText, /Fixture preview/i, `${fixId} #detail must show Fixture preview`);
        assert.doesNotMatch(
          detailText,
          /Browser platform/i,
          `${fixId} #detail must not claim Browser platform`,
        );
        assert.doesNotMatch(
          detailText,
          /Platform previews?\b/i,
          `${fixId} #detail must not claim Platform preview(s)`,
        );
        assert.doesNotMatch(
          detailText,
          /(?<!not an )id\/roc app platform/i,
          `${fixId} #detail must not contain unnegated 'ID/Roc app platform' claim`,
        );
        assert.ok(
          detailText.includes(disclosureSentence),
          `${fixId} #detail missing #21467 non-platform disclosure`,
        );
        assert.equal(
          (detailText.match(/not an id\/roc app/gi) || []).length,
          1,
          `${fixId} #detail must state non-platform disclosure strictly once`,
        );
        assert.equal(
          (await page.locator("#detail .launch-guide .edition").innerText()).trim(),
          "Fixture preview",
          `${fixId} launchGuide edition must be Fixture preview`,
        );
        assert.equal(
          await page.locator("#detail #visit-super").count(),
          0,
          `${fixId} #detail must not render broken #visit-super link`,
        );

        const { facts: compat, specsText } = await readCompatFacts();
        assert.match(
          specsText,
          /Fixture preview target/i,
          `${fixId} details.specs must label Fixture preview target`,
        );
        assert.doesNotMatch(
          specsText,
          /Browser platform/i,
          `${fixId} details.specs must not claim Browser platform`,
        );
        assert.doesNotMatch(
          specsText,
          /Platform previews?\b/i,
          `${fixId} details.specs must not claim Platform preview(s)`,
        );
        assert.equal(
          compat["Classification"],
          "Fixture / SDK preview",
          `${fixId} Compatibility table Classification must be Fixture / SDK preview`,
        );
        assert.equal(
          compat["ID/Roc app platform"],
          "No (requires #21467 conformance)",
          `${fixId} Compatibility table ID/Roc app platform must be No (requires #21467 conformance)`,
        );
        assert.ok(
          typeof compat["Compatibility scope"] === "string" &&
            compat["Compatibility scope"].trim().length >= 10,
          `${fixId} Compatibility table must include non-empty Compatibility scope`,
        );
      }

      // Exercise Store #search input on the All tab (verifies runtimeKind search UX in matches()).
      const allCardIdsBeforeSearch = await readCardIds();
      const searchInput = page.locator("#search");
      await searchInput.fill("cartridge-machine");
      await page.waitForFunction(
        (prevCount) => document.querySelectorAll("#cards button[data-id]").length !== prevCount,
        allCardIdsBeforeSearch.length,
        { timeout: 5000 },
      );
      assert.deepEqual(
        await readCardIds(),
        [...EXPECTED_2_CARTRIDGE_PREVIEWS],
        "Store #search 'cartridge-machine' must list strictly chip-8 and wasm-4",
      );

      await searchInput.fill("fixture-subset");
      await page.waitForFunction(
        (prevIds) => {
          const cur = [...document.querySelectorAll("#cards button[data-id]")]
            .map((n) => n.dataset.id)
            .sort()
            .join(",");
          return cur !== prevIds;
        },
        EXPECTED_2_CARTRIDGE_PREVIEWS.join(","),
        { timeout: 5000 },
      );
      assert.deepEqual(
        await readCardIds(),
        [...EXPECTED_5_FIXTURE_SUBSETS],
        "Store #search 'fixture-subset' must list strictly the 5 fixture-subset listings",
      );

      await searchInput.fill("");
      await page.waitForFunction(
        (expectedCount) => document.querySelectorAll("#cards button[data-id]").length === expectedCount,
        allCardIdsBeforeSearch.length,
        { timeout: 5000 },
      );
      assert.deepEqual(
        await readCardIds(),
        allCardIdsBeforeSearch,
        "Clearing Store #search must restore all listings on the All tab",
      );

      // Category grouping via All apps directory (#directory-category & #directory-list).
      await page.locator("#all-apps").click();
      await page.locator("dialog#directory[open]").waitFor({ state: "visible", timeout: 5000 });
      const categoryOptionValues = await page
        .locator("#directory-category option")
        .evaluateAll((opts) => opts.map((o) => o.value));
      assert.ok(
        categoryOptionValues.includes("Cartridge machines"),
        `Directory categories missing 'Cartridge machines': ${JSON.stringify(categoryOptionValues)}`,
      );
      assert.ok(
        categoryOptionValues.includes("Platforms"),
        `Directory categories missing 'Platforms': ${JSON.stringify(categoryOptionValues)}`,
      );
      assert.ok(
        categoryOptionValues.includes("Examples & Fixtures"),
        `Directory categories missing 'Examples & Fixtures': ${JSON.stringify(categoryOptionValues)}`,
      );
      assert.equal(
        categoryOptionValues.some((v) => /Browser platform/i.test(v)),
        false,
        `Directory categories must never include 'Browser platform': ${JSON.stringify(categoryOptionValues)}`,
      );

      const readDirectoryIds = () =>
        page
          .locator("#directory-list button[data-id]")
          .evaluateAll((nodes) => nodes.map((n) => n.dataset.id).sort());

      await page.selectOption("#directory-category", "Cartridge machines");
      assert.deepEqual(
        await readDirectoryIds(),
        [...EXPECTED_2_CARTRIDGE_PREVIEWS],
        "Directory 'Cartridge machines' category must contain strictly chip-8 and wasm-4",
      );

      await page.selectOption("#directory-category", "Platforms");
      assert.deepEqual(
        await readDirectoryIds(),
        [...EXPECTED_9_STORE_PLATFORMS],
        "Directory 'Platforms' category must contain strictly the 9 genuine ID/Roc platforms",
      );

      await page.selectOption("#directory-category", "Examples & Fixtures");
      const exampleFixtureIds = await readDirectoryIds();
      for (const fixId of EXPECTED_5_FIXTURE_SUBSETS) {
        assert.ok(
          exampleFixtureIds.includes(fixId),
          `Directory 'Examples & Fixtures' category missing fixture subset '${fixId}'`,
        );
      }
      for (const nonFixtureId of [...EXPECTED_2_CARTRIDGE_PREVIEWS, ...EXPECTED_9_STORE_PLATFORMS]) {
        assert.equal(
          exampleFixtureIds.includes(nonFixtureId),
          false,
          `Directory 'Examples & Fixtures' category must not include '${nonFixtureId}'`,
        );
      }

      await page.locator("#directory-close").click();
      await page.locator("dialog#directory[open]").waitFor({ state: "hidden", timeout: 5000 });

      // All tab + #platform filters (@browser, @example, @machine).
      await page.selectOption("#platform", "@browser");
      const browserAppIds = await readCardIds();
      assert.ok(browserAppIds.length > 0, "Store @browser filter must return browser apps");
      for (const excludedId of [...allNonAppIds, ...EXPECTED_9_STORE_PLATFORMS]) {
        assert.equal(
          browserAppIds.includes(excludedId),
          false,
          `Store @browser ('Browser apps') filter must exclude non-app entry '${excludedId}'`,
        );
      }

      await page.selectOption("#platform", "@example");
      assert.deepEqual(
        await readCardIds(),
        [...EXPECTED_9_STORE_PLATFORMS],
        "Store @example filter must list strictly the 9 genuine ID/Roc platforms",
      );

      const machineOptionLabel = await page
        .locator('#platform option[value="@machine"]')
        .evaluate((el) => (el.label || el.textContent || "").trim());
      assert.match(
        machineOptionLabel,
        /Cartridge machines/i,
        `Store #platform option[value="@machine"] label must say Cartridge machines, got: ${machineOptionLabel}`,
      );
      assert.doesNotMatch(
        machineOptionLabel,
        /Browser platform|Platform previews?\b/i,
        `Store #platform option[value="@machine"] label must not claim Browser platform or Platform preview(s): ${machineOptionLabel}`,
      );

      await page.selectOption("#platform", "@machine");
      assert.deepEqual(
        await readCardIds(),
        [...EXPECTED_2_CARTRIDGE_PREVIEWS],
        "Store @machine filter must list strictly chip-8 and wasm-4",
      );

      // Switch to Platforms tab and clear #platform filter -> lists ONLY the exact 9 genuine ID/Roc platforms.
      await platformTab.click();
      await page.selectOption("#platform", "");
      assert.deepEqual(
        await readCardIds(),
        [...EXPECTED_9_STORE_PLATFORMS],
        "Store Platforms tab must list strictly the 9 genuine ID/Roc platforms",
      );

      for (const platId of EXPECTED_9_STORE_PLATFORMS) {
        const cardText = await page.locator(`#cards button[data-id="${platId}"]`).innerText();
        assert.match(
          cardText,
          /Browser platform/i,
          `${platId} card on Platforms tab must say Browser platform`,
        );
        assert.doesNotMatch(
          cardText,
          /Cartridge machine|Fixture preview/i,
          `${platId} card on Platforms tab must not say Cartridge machine or Fixture preview`,
        );
      }

      // Genuine ID/Roc platform #detail checks across representative platforms (roc-world, roc-html, roc-stdio).
      for (const platId of ["roc-world", "roc-html", "roc-stdio"]) {
        await selectCardAndWait(platId);
        const platDetail = await page.locator("#detail").innerText();
        assert.doesNotMatch(
          platDetail,
          /Not an ID\/Roc app platform/i,
          `${platId} #detail must not claim 'Not an ID/Roc app platform'`,
        );
        assert.doesNotMatch(
          platDetail,
          /Cartridge machine|Fixture preview/i,
          `${platId} #detail must not claim Cartridge machine or Fixture preview`,
        );
        const platDetailTags = (await page.locator("#detail .tags").first().innerText()).trim();
        assert.match(
          platDetailTags,
          /Platforms/i,
          `${platId} #detail .tags must show Platforms, got: ${platDetailTags}`,
        );
        assert.equal(
          (await page.locator("#detail .launch-guide .edition").innerText()).trim(),
          "Browser platform",
          `${platId} launchGuide edition must be Browser platform`,
        );
        const { facts: platCompat } = await readCompatFacts();
        assert.equal(
          platCompat["ID/Roc app platform"],
          undefined,
          `${platId} Compatibility table must not mark it as non-platform`,
        );
      }

      // Cartridge machines tab lists ONLY chip-8 and wasm-4 with honest cards & #detail drawers.
      await machineTab.click();
      assert.deepEqual(
        await readCardIds(),
        [...EXPECTED_2_CARTRIDGE_PREVIEWS],
        "Store Cartridge machines tab must list strictly chip-8 and wasm-4",
      );

      const expectedStoreConsoleHrefs = {
        "chip-8": "/try/system/chip8/",
        "wasm-4": "/try/system/wasm4/",
      };

      for (const machineId of EXPECTED_2_CARTRIDGE_PREVIEWS) {
        const cardText = await page.locator(`#cards button[data-id="${machineId}"]`).innerText();
        assert.match(cardText, /Cartridge machine/i, `${machineId} card must say Cartridge machine`);
        assert.doesNotMatch(
          cardText,
          /Browser platform/i,
          `${machineId} card must not say Browser platform`,
        );
        assert.doesNotMatch(
          cardText,
          /Platform previews?\b/i,
          `${machineId} card must not say Platform preview(s)`,
        );

        await selectCardAndWait(machineId);
        const detailText = await page.locator("#detail").innerText();
        const detailTags = (await page.locator("#detail .tags").first().innerText()).trim();
        assert.match(
          detailTags,
          /Cartridge machines/i,
          `${machineId} #detail .tags must show Cartridge machines, got: ${detailTags}`,
        );
        assert.doesNotMatch(
          detailTags,
          /ID\/Roc app platform|Browser platform|Platform previews?\b/i,
          `${machineId} #detail .tags must not claim ID/Roc app platform, Browser platform, or Platform preview(s): ${detailTags}`,
        );
        assert.match(
          detailText,
          /Cartridge machine runtime/i,
          `${machineId} #detail must label Cartridge machine runtime`,
        );
        assert.doesNotMatch(
          detailText,
          /Browser platform/i,
          `${machineId} #detail must not claim Browser platform`,
        );
        assert.doesNotMatch(
          detailText,
          /Platform previews?\b/i,
          `${machineId} #detail must not claim Platform preview(s)`,
        );
        assert.doesNotMatch(
          detailText,
          /(?<!not an )id\/roc app platform/i,
          `${machineId} #detail must not contain unnegated 'ID/Roc app platform' claim`,
        );
        assert.ok(
          detailText.includes(disclosureSentence),
          `${machineId} #detail missing #21467 non-platform disclosure`,
        );
        assert.equal(
          (detailText.match(/not an id\/roc app/gi) || []).length,
          1,
          `${machineId} #detail must state non-platform disclosure strictly once`,
        );
        assert.equal(
          (await page.locator("#detail .launch-guide .edition").innerText()).trim(),
          "Cartridge machine runtime",
          `${machineId} launchGuide edition must be Cartridge machine runtime`,
        );

        const consoleHref = expectedStoreConsoleHrefs[machineId];
        const consoleLink = page.locator(`#detail .launch-guide a[href="${consoleHref}"]`);
        assert.equal(
          await consoleLink.count(),
          1,
          `${machineId} #detail .launch-guide missing console link ${consoleHref}`,
        );
        assert.equal(
          await consoleLink.isVisible(),
          true,
          `${machineId} #detail .launch-guide console link ${consoleHref} must be visible`,
        );
        assert.equal(
          await page.locator("#detail #visit-super").count(),
          0,
          `${machineId} #detail must not render broken #visit-super link`,
        );

        const { facts: compat, specsText } = await readCompatFacts();
        assert.match(
          specsText,
          /Cartridge machine target/i,
          `${machineId} details.specs must label Cartridge machine target`,
        );
        assert.doesNotMatch(
          specsText,
          /Browser platform/i,
          `${machineId} details.specs must not claim Browser platform`,
        );
        assert.doesNotMatch(
          specsText,
          /Platform previews?\b/i,
          `${machineId} details.specs must not claim Platform preview(s)`,
        );
        assert.equal(
          compat["Classification"],
          "Cartridge machine runtime",
          `${machineId} Compatibility table Classification must be Cartridge machine runtime`,
        );
        assert.equal(
          compat["ID/Roc app platform"],
          "No (requires #21467 conformance)",
          `${machineId} Compatibility table ID/Roc app platform must be No (requires #21467 conformance)`,
        );
        assert.ok(
          typeof compat["Compatibility scope"] === "string" &&
            compat["Compatibility scope"].trim().length >= 10,
          `${machineId} Compatibility table must include non-empty Compatibility scope`,
        );
      }

      // 2b. Live /try/platforms/?id=... behavioral assertions across representative IDs
      //     (cartridge machines, guest SDKs, desktop previews, genuine ID/Roc platforms, and flock-roc).
      const previewExpectations = [
        {
          id: "chip-8",
          targetRe: /Cartridge machine preview/i,
          runtimeKind: "cartridge-machine",
          rocAppPlatform: "false",
          clsMatchRe: /^Cartridge machine\b/i,
          expectReady: false,
        },
        {
          id: "wasm-4",
          targetRe: /Cartridge machine preview/i,
          runtimeKind: "cartridge-machine",
          rocAppPlatform: "false",
          clsMatchRe: /^Cartridge machine\b/i,
          expectReady: true,
          consoleHref: "/try/system/wasm4/",
        },
        {
          id: "rust-world",
          targetRe: /Guest SDK preview/i,
          runtimeKind: "fixture-subset",
          rocAppPlatform: "false",
          clsMatchRe: /^Plaza ABI v1 guest SDK\b/i,
          expectReady: true,
        },
        {
          id: "zig-sdk",
          targetRe: /Guest SDK preview/i,
          runtimeKind: "fixture-subset",
          rocAppPlatform: "false",
          clsMatchRe: /^Plaza ABI v1 guest SDK\b/i,
          expectReady: true,
        },
        {
          id: "roc-egui",
          targetRe: /Desktop preview/i,
          runtimeKind: "fixture-subset",
          rocAppPlatform: "false",
          clsMatchRe: /^Single-app desktop preview\b/i,
          expectReady: false,
        },
        {
          id: "roc-iced",
          targetRe: /Desktop preview/i,
          runtimeKind: "fixture-subset",
          rocAppPlatform: "false",
          clsMatchRe: /^Single-app desktop preview\b/i,
          expectReady: false,
        },
        {
          id: "roc-world",
          targetRe: /Local session/i,
          runtimeKind: "id-roc-platform",
          rocAppPlatform: "true",
          clsMatchRe: /^ID\/Roc app platform\b/,
          expectReady: true,
        },
        {
          id: "roc-html",
          targetRe: /Semantic HTML\s*·\s*Local session/i,
          runtimeKind: "id-roc-platform",
          rocAppPlatform: "true",
          clsMatchRe: /^ID\/Roc app platform\b/,
          expectReady: false,
        },
        {
          id: "roc-stdio",
          targetRe: /Linux x86-64\s*·\s*Local session/i,
          runtimeKind: "id-roc-platform",
          rocAppPlatform: "true",
          clsMatchRe: /^ID\/Roc app platform\b/,
          expectReady: false,
        },
        {
          id: "roc-world-pure",
          targetRe: /Plaza ABI v1\s*·\s*Local session/i,
          runtimeKind: "id-roc-platform",
          rocAppPlatform: "true",
          clsMatchRe: /^ID\/Roc app platform\b/,
          expectReady: false,
        },
        {
          id: "roc-gopher",
          targetRe: /Gopher\s*·\s*Local session/i,
          runtimeKind: "id-roc-platform",
          rocAppPlatform: "true",
          clsMatchRe: /^ID\/Roc app platform\b/,
          expectReady: false,
        },
        {
          id: "roc-gemini",
          targetRe: /Gemini\s*·\s*Local session/i,
          runtimeKind: "id-roc-platform",
          rocAppPlatform: "true",
          clsMatchRe: /^ID\/Roc app platform\b/,
          expectReady: false,
        },
        {
          id: "roc-telnet",
          targetRe: /Telnet\s*·\s*Local session/i,
          runtimeKind: "id-roc-platform",
          rocAppPlatform: "true",
          clsMatchRe: /^ID\/Roc app platform\b/,
          expectReady: false,
        },
        {
          id: "roc-ssh",
          targetRe: /SSH\s*·\s*Local session/i,
          runtimeKind: "id-roc-platform",
          rocAppPlatform: "true",
          clsMatchRe: /^ID\/Roc app platform\b/,
          expectReady: false,
        },
      ];

      for (const spec of previewExpectations) {
        const resp = await page.goto(`${server.origin}/try/platforms/?id=${spec.id}`, {
          waitUntil: "domcontentloaded",
          timeout: 20000,
        });
        assert.equal(resp.status(), 200, `GET /try/platforms/?id=${spec.id} must return HTTP 200`);
        if (spec.expectReady) {
          await page.waitForFunction(
            (expectedId) => document.body.dataset.ready === expectedId,
            spec.id,
            { timeout: 15000 },
          );
          const errText = (await page.locator("#error").innerText()).trim();
          assert.equal(errText, "", `${spec.id} preview rendered unexpected #error: ${errText}`);
        } else {
          await page.waitForFunction(
            (expectedId) => {
              const clsEl = document.querySelector("#classification");
              const errEl = document.querySelector("#error");
              const clsReady = Boolean(clsEl && !clsEl.hidden && clsEl.textContent?.trim());
              const settled =
                document.body.dataset.ready === expectedId ||
                Boolean(errEl && errEl.textContent?.trim());
              return clsReady && settled;
            },
            spec.id,
            { timeout: 15000 },
          );
        }

        const targetText = (await page.locator("#target").innerText()).trim();
        assert.match(targetText, spec.targetRe, `${spec.id} #target mismatch: ${targetText}`);
        assert.doesNotMatch(
          targetText,
          /Browser platform/i,
          `${spec.id} #target must not claim Browser platform`,
        );
        assert.doesNotMatch(
          targetText,
          /Platform previews?\b/i,
          `${spec.id} #target must not claim Platform preview(s)`,
        );

        const cls = page.locator("#classification");
        assert.equal(await cls.isVisible(), true, `${spec.id} #classification must be visible`);
        assert.equal(
          await cls.getAttribute("data-runtime-kind"),
          spec.runtimeKind,
          `${spec.id} data-runtime-kind mismatch`,
        );
        assert.equal(
          await cls.getAttribute("data-roc-app-platform"),
          spec.rocAppPlatform,
          `${spec.id} data-roc-app-platform mismatch`,
        );

        const clsText = (await cls.innerText()).trim();
        assert.match(clsText, spec.clsMatchRe, `${spec.id} #classification mismatch: ${clsText}`);
        assert.doesNotMatch(
          clsText,
          /Browser platform/i,
          `${spec.id} #classification must not claim Browser platform`,
        );
        assert.doesNotMatch(
          clsText,
          /Platform previews?\b/i,
          `${spec.id} #classification must not claim Platform preview(s)`,
        );

        if (spec.rocAppPlatform === "false") {
          assert.doesNotMatch(
            clsText,
            /^ID\/Roc app platform/i,
            `${spec.id} #classification must not start with 'ID/Roc app platform'`,
          );
          assert.ok(
            clsText.includes(disclosureSentence),
            `${spec.id} #classification missing #21467 disclosure: ${clsText}`,
          );
          assert.equal(
            (clsText.match(/not an id\/roc app/gi) || []).length,
            1,
            `${spec.id} #classification must state non-platform disclosure strictly once: ${clsText}`,
          );
        } else {
          assert.doesNotMatch(
            clsText,
            /Not an ID\/Roc app platform/i,
            `${spec.id} #classification must not claim 'Not an ID/Roc app platform'`,
          );
        }

        if (spec.consoleHref) {
          const consoleLink = page.locator(`#actions a[href="${spec.consoleHref}"]`);
          assert.equal(
            await consoleLink.count(),
            1,
            `${spec.id} preview missing console link ${spec.consoleHref}`,
          );
          assert.equal(
            await consoleLink.isVisible(),
            true,
            `${spec.id} preview console link ${spec.consoleHref} must be visible`,
          );
        }
      }

      // Final representative ID: flock-roc launches dedicated flight/flock-view/live.html redirect.
      await page.goto(`${server.origin}/try/platforms/?id=flock-roc`, {
        waitUntil: "domcontentloaded",
        timeout: 20000,
      });
      await page.waitForURL("**/try/platforms/flight/flock-view/live.html", { timeout: 10000 });
      await page.waitForSelector("#status", { timeout: 10000 });
      const flockBodyText = await page.locator("body").innerText();
      assert.doesNotMatch(
        flockBodyText,
        /Browser platform|ID\/Roc app platform/i,
        "flock-roc live preview must not claim Browser platform or ID/Roc app platform",
      );

      assert.deepEqual(
        pageErrors,
        [],
        `Unexpected browser pageerror(s) during Store/Platforms verification: ${pageErrors.join("; ")}`,
      );
    } finally {
      t.signal.removeEventListener("abort", onTestAbort);
      ACTIVE_ABORT_CONTROLLERS.delete(testAbort);
      ACTIVE_ASYNC_CLEANUPS.delete(cleanupResources);
      await cleanupResources();
    }

    // 3. system/system.mjs formatRuntimeClassification across all 25 systems.
    for (const sys of defaultRegistry.list()) {
      const info = formatRuntimeClassification(sys);
      assert.equal(info.runtimeKind, "cartridge-machine");
      assert.equal(info.rocAppPlatform, false);
      assert.equal(info.tier, sys.compatibility.tier);
      assert.match(info.badge, /^Cartridge Machine/);
      assert.equal(/ID\/Roc App Platform/i.test(info.badge), false);
      assert.ok(info.meta.includes(sys.compatibility.upstreamName));
      assert.ok(info.meta.includes(sys.compatibility.tier));
      assert.ok(info.meta.includes(sys.compatibility.guestFormat));
      assert.ok(
        info.scope.includes("Not an ID/Roc app platform (promotion requires #21467 conformance)."),
        `${sys.systemId}: classification scope missing #21467 non-platform disclosure`,
      );
      assert.equal(
        (info.scope.match(/not an id\/roc app/gi) || []).length,
        1,
        `${sys.systemId}: non-platform disclosure must appear strictly once (no duplication)`,
      );
    }

    // 4. super/cabinet.mjs genre mapping and /try/system/<id>/ cabinet framing.
    assert.equal(
      resolvePrimaryGenre({ kind: "cartridge-machine", category: "cartridge-machine" }),
      "programming",
    );
    assert.equal(genreScreenMotif("cartridge-machine"), "programming");
    assert.equal(
      resolvePrimaryGenre({ kind: "fixture-subset", category: "fixture-subset" }),
      "simulation",
    );
    assert.equal(genreScreenMotif("fixture-subset"), "simulation");

    for (const sys of defaultRegistry.list()) {
      const framed = cabinetURL(
        { id: sys.systemId, launch: sys.cabinetRoute },
        "https://developing.today",
      );
      assert.equal(
        framed.href,
        `https://developing.today/try/system/${sys.systemId}/?return=super&cabinet=1`,
      );
    }
  },
);

// ============================================================================
// Test 7: Preserved id.vm-save/v1 Keys, Directory Layout & HTML Landmarks
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "id.vm-save/v1 save keys, directory layout, /try/system/<id>/ routes, and Explorer HTML classification landmarks remain preserved",
  ),
  async () => {
    const {
      SAVE_SCHEMA,
      buildSaveKey,
      createMemorySaveStore,
      createSaveEnvelope,
      validateSaveEnvelope,
    } = await importRepoModule("pkgs/id-explorer/platforms/save-envelope.mjs");
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );

    assert.equal(SAVE_SCHEMA, "id.vm-save/v1");

    const sha = "a".repeat(64);
    const store = createMemorySaveStore({ maxEntries: 32 });
    const seenKeys = new Set();

    for (const sys of defaultRegistry.list()) {
      const key = buildSaveKey(sys.systemId, sys.profileId, sha);
      assert.equal(key, `id:vm:v1:${sys.systemId}:${sys.profileId}:${sha}`);
      assert.equal(seenKeys.has(key), false, `Duplicate save key detected: ${key}`);
      seenKeys.add(key);

      const env = createSaveEnvelope({
        systemId: sys.systemId,
        profileId: sys.profileId,
        cartId: `${sys.systemId}/smoke`,
        sha256: sha,
        stateVersion: 1,
        payload: { marker: sys.systemId },
      });
      const valid = validateSaveEnvelope(env, {
        systemId: sys.systemId,
        profileId: sys.profileId,
        sha256: sha,
      });
      assert.equal(valid.ok, true, `${sys.systemId}: save envelope validation failed: ${valid.reason}`);
      const putRes = store.put(env);
      assert.equal(putRes.ok, true, `${sys.systemId}: save store put failed`);
      assert.equal(putRes.key, key);
    }
    assert.equal(store.size(), 25, "All 25 systems must persist under 25 isolated id:vm:v1 keys");

    // Preserved directory layout (no breaking renames).
    for (const dirRel of [
      "pkgs/id/platforms/fantasy-console",
      "pkgs/id-explorer/platforms",
      "pkgs/id-explorer/platforms/adapters",
    ]) {
      assert.equal(existsSync(repoPath(dirRel)), true, `Preserved directory missing: ${dirRel}`);
    }

    // Preserved Explorer HTML classification landmarks.
    const storeHtml = readFileSync(repoPath("pkgs/id-explorer/store/index.html"), "utf8");
    assert.ok(storeHtml.includes('data-tab="platform"'), "store/index.html missing data-tab='platform'");
    assert.ok(storeHtml.includes('data-tab="machine"'), "store/index.html missing data-tab='machine'");
    assert.ok(storeHtml.includes("Cartridge machines"), "store/index.html missing 'Cartridge machines' tab label");

    const systemHtml = readFileSync(repoPath("pkgs/id-explorer/system/index.html"), "utf8");
    for (const idAttr of [
      'id="runtime-classification"',
      'id="classification-badge"',
      'id="compatibility-meta"',
      'id="compatibility-scope"',
    ]) {
      assert.ok(systemHtml.includes(idAttr), `system/index.html missing ${idAttr}`);
    }

    const platformsHtml = readFileSync(repoPath("pkgs/id-explorer/platforms/index.html"), "utf8");
    assert.ok(platformsHtml.includes('id="classification"'), "platforms/index.html missing id='classification'");
  },
);

// ============================================================================
// Test 8: Architecture, Book & SDK Docs + #21467 Conformance Gate Artifacts
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "Architecture, book, and SDK docs distinguish cartridge machines from ID/Roc platforms and cite existing #21467 conformance kit artifacts",
  ),
  () => {
    const vmAbi = readFileSync(repoPath("pkgs/id-explorer/platforms/vm-abi-v1.md"), "utf8");
    for (const token of [
      "Runtime Taxonomy: Cartridge Machines vs ID/Roc App Platforms (#32083)",
      "id.runtime-classification/v1",
      "id-roc-platform",
      "cartridge-machine",
      "fixture-subset",
      "#21467",
      "id-platform-conformance",
      "platform_conformance_kit.rs",
    ]) {
      assert.ok(vmAbi.includes(token), `vm-abi-v1.md missing required #32083 token: ${token}`);
    }
    assert.match(
      vmAbi,
      /beside\*{0,2}\s+Plaza\s+ABI\s+v1/i,
      "vm-abi-v1.md must place Contract #3 adapters beside Plaza ABI v1",
    );

    const fcReadme = readFileSync(repoPath("pkgs/id/platforms/fantasy-console/README.md"), "utf8");
    for (const token of [
      "Three-category taxonomy (#32083)",
      "roc-app-platform",
      "cartridge-machine",
      "fixture-subset",
      "23 declarations covering all 25 registered cartridge systems",
      "#21467",
      "id-platform-conformance",
      "platform_conformance_kit.rs",
      "platform_conformance_shortfall.py",
    ]) {
      assert.ok(fcReadme.includes(token), `fantasy-console/README.md missing token: ${token}`);
    }

    for (const docRel of [
      "pkgs/id/book/development/platform-development.md",
      "pkgs/id/book/research/research-platforms.md",
      "pkgs/id/book/research/research-apps.md",
      "pkgs/id/book/plans/launchpad-platform.md",
      "pkgs/id/examples/roc-world/ABI.md",
    ]) {
      const content = readFileSync(repoPath(docRel), "utf8");
      for (const token of ["#32083", "cartridge-machine", "#21467", "id-platform-conformance"]) {
        assert.ok(content.includes(token), `${docRel} missing required #32083/#21467 token: ${token}`);
      }
    }

    // Existing #21467 conformance kit artifacts (reused, not duplicated).
    for (const kitFile of [
      "pkgs/id/crates/id-caps/src/conformance_kit.rs",
      "pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs",
      "scripts/platform_conformance_shortfall.py",
    ]) {
      assert.equal(
        existsSync(repoPath(kitFile)),
        true,
        `Existing #21467 conformance gate artifact missing: ${kitFile}`,
      );
    }
  },
);
