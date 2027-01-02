// Tier 3 — Cross-Feature Pairwise Interactions: Machine vs ID/Roc App Platform (#32083)
// + Epic #31813 Full Cross-Surface Contracts & Interactive Search/Filter UX.
//
// Covers the 5 required cross-feature pairwise interactions:
//   1. Store Search + Filter + Taxonomy UX Pairwise (src/store.mjs + catalogDb + store/search.mjs
//      + store/store.mjs pure helpers + platforms/{listings,profiles}.mjs + defaultRegistry + super/curation)
//   2. Console Switcher + Save Isolation + #32083 Runtime Classification + Legacy v1 Compat Pairwise
//      (real compiled Game.roc WASM CHIP-8/Super-CHIP/XO-CHIP + WASM-4/TIC-80/NES/GB/GBC/GBA)
//   3. Declarations (23 TOMLs) + id-caps catalog.rs + Registry (25 systems) + listings/profiles +
//      Licenses (notices + THIRD_PARTY_NOTICES.md) + Cabinets + #21467 Conformance Cross-Contract Pairwise
//   4. Benchmarks (run_vm_bench.mjs) + Diagnostics (diagnostics-panel.mjs) + Adapters + Taxonomy Pairwise
//   5. Browser Search/Filter UX + Cross-Surface Navigation Pairwise (Headless Chromium Playwright
//      serving /try/store/, /try/platforms/, /try/system/<id>/[cart/<slug>/], and /try/super/)

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import {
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
import net from "node:net";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { createRealChip8WasmHost, resolveOrBuildChip8WebWasm } from "../helpers/chip8-host.mjs";
import {
  getRepoRoot,
  importRepoModule,
  launchHeadlessChrome,
  oracleName,
  repoPath,
  runCli,
  runPythonIsolated,
  sha256HexBytes,
  startStaticExplorerServer,
  isPrivateExplorerSource,
} from "../helpers/env.mjs";
import {
  ALL_SYSTEM_IDS,
  CHIP8_FAMILY_SYSTEMS,
  assertCompactTypedFrame,
  createSwitcherAdapterFactory,
  loadAndCheckSystemNotice,
  loadSystemAdapter,
  loadSystemFixtures,
} from "../helpers/systems.mjs";

const HARNESS_REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../../../..");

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

const FORBIDDEN_LIC_RE = /(?:^|[-_.+\s(])(?:nc|(?:a|l)?gpl|sspl|busl)(?:$|[-_.+\s)0-9])/i;
const FORBIDDEN_PLATFORM_LABEL_RE = /\b(?:browser platform|platform previews?|id\/roc app platform)\b/i;

const BROWSER_MIME_TYPES = Object.freeze({
  ".html": "text/html; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json; charset=utf-8",
  ".webmanifest": "application/manifest+json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".txt": "text/plain; charset=utf-8",
  ".md": "text/markdown; charset=utf-8",
  ".ch8": "application/octet-stream",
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

// ============================================================================
// Resource, Process & Temp-Dir Teardown Guards (Zero /tmp or Process Leaks)
// ============================================================================

const ACTIVE_TMP_DIRS = new Set();
const ACTIVE_ASYNC_CLEANUPS = new Set();
const ACTIVE_ABORT_CONTROLLERS = new Set();
const ACTIVE_CHILD_PROCS = new Set();
let terminationObserved = false;
let signalShutdownInFlight = false;

let cachedChip8Wasm = null;
let cachedChip8WasmRoot = null;

function getSharedChip8WebWasm(root) {
  const resolved = path.resolve(root);
  if (cachedChip8Wasm && cachedChip8WasmRoot === resolved) {
    return cachedChip8Wasm;
  }
  cachedChip8Wasm = resolveOrBuildChip8WebWasm(resolved);
  cachedChip8WasmRoot = resolved;
  return cachedChip8Wasm;
}

function makeTrackedTmpDir(prefix) {
  const dir = mkdtempSync(path.join(os.tmpdir(), prefix));
  ACTIVE_TMP_DIRS.add(dir);
  return dir;
}

function removeTrackedTmpDir(dirPath) {
  if (!dirPath) return;
  try {
    rmSync(dirPath, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  } catch {
    // Best-effort cleanup; keep tracked for exit retry if still present.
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
    await terminateChildPgrp(proc.pid, 350);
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
      env: { PYTHONDONTWRITEBYTECODE: "1", ...(env || process.env) },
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

    const timeoutTimer = timeout > 0 ? setTimeout(triggerStop, timeout) : null;
    timeoutTimer?.unref();

    const onAbort = () => triggerStop();
    if (signal) {
      if (signal.aborted) onAbort();
      else signal.addEventListener("abort", onAbort, { once: true });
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
      resolve({
        status: typeof code === "number" ? code : 1,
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

// ============================================================================
// Containment, Pure Helper Extraction & Unified 4-Surface Explorer Server
// ============================================================================

function isLexicallyWithin(baseDir, candidate) {
  const resolvedBase = path.resolve(baseDir);
  const resolvedCand = path.resolve(candidate);
  return resolvedCand === resolvedBase || resolvedCand.startsWith(resolvedBase + path.sep);
}

function isContainedRegularFile(baseDir, candidate, fallbackAllowedRoot = null, allowedRepoRoot = null) {
  const resolvedBase = path.resolve(baseDir);
  const resolvedCand = path.resolve(candidate);
  if (!isLexicallyWithin(resolvedBase, resolvedCand)) return false;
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

    if (baseContained && isLexicallyWithin(realBase, realCand)) return true;
    if (realFallback !== null && isLexicallyWithin(realFallback, realCand)) return true;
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
  const segments = lower.split("/").filter(Boolean);
  const base = segments.length > 0 ? segments[segments.length - 1] : "";
  return (
    isPrivateExplorerSource(normalized) ||
    lower.startsWith("test/") ||
    segments.includes(".git") ||
    segments.includes("node_modules") ||
    base === "package.json" ||
    base === "package-lock.json" ||
    base === "pnpm-lock.yaml" ||
    /^wrangler[^/]*\.(?:toml|jsonc|json)$/.test(base) ||
    base.startsWith("deploy.") ||
    base.startsWith("dockerfile") ||
    base === ".env" ||
    base.startsWith(".env.") ||
    base === ".dev.vars" ||
    base.startsWith(".dev.vars.") ||
    lower === "super/shop-server.mjs" ||
    lower === "super/places-server.mjs" ||
    lower === "super/world.mjs"
  );
}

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
  const tmpBuildDir = makeTrackedTmpDir("e2e-t3-launchpad-wasm-");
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

async function extractStorePureHelpers(storeUiSource) {
  const sliceBlock = (beginMarker, endMarker, exportsList) => {
    const start = storeUiSource.indexOf(beginMarker);
    const end = storeUiSource.indexOf(endMarker, start);
    assert.ok(start >= 0 && end > start, `missing ${beginMarker}..${endMarker} in store/store.mjs`);
    return (
      storeUiSource.slice(start, end) +
      `\nexport { ${exportsList.join(", ")} };`
    );
  };

  const categoryCode = sliceBlock("// BEGIN_CATEGORY_TREE_HELPERS", "// END_CATEGORY_TREE_HELPERS", [
    "CATEGORY_TREE",
    "categoryNode",
    "isPlatformCategoryListing",
    "isCartridgeMachineCategoryListing",
    "isFixtureCategoryListing",
    "isOfficialPlatformListing",
    "isOfficialCartridgeMachineListing",
    "isOfficialFixtureSubsetListing",
    "matchesBrowseTab",
    "isNonAppListing",
    "isRawGameListing",
    "resolveDirectoryCategorySlug",
  ]);
  const discoveryCode = sliceBlock("// BEGIN_DISCOVERY_HELPERS", "// END_DISCOVERY_HELPERS", [
    "NON_APP_KINDS",
    "isNonAppItem",
    "isSuperHosted",
    "isReplayCapable",
    "dailyFeaturedChallenge",
    "becauseYouPlayed",
    "matchesMood",
    "recommendable",
    "racing",
    "featuredListing",
    "recommendations",
    "listingOrder",
  ]);
  const genreCode = sliceBlock("// BEGIN_GENRE_FILTER_HELPERS", "// END_GENRE_FILTER_HELPERS", [
    "matchesGenreFilter",
  ]);
  const taxonomyCode = sliceBlock("// BEGIN_TAXONOMY_FILTER_HELPERS", "// END_TAXONOMY_FILTER_HELPERS", [
    "matchesTopicFilter",
    "matchesTagFilter",
  ]);

  const [categories, discovery, genre, taxonomy] = await Promise.all([
    import("data:text/javascript;base64," + Buffer.from(categoryCode).toString("base64")),
    import("data:text/javascript;base64," + Buffer.from(discoveryCode).toString("base64")),
    import("data:text/javascript;base64," + Buffer.from(genreCode).toString("base64")),
    import("data:text/javascript;base64," + Buffer.from(taxonomyCode).toString("base64")),
  ]);
  return { categories, discovery, genre, taxonomy };
}

function createMinimalComboboxDom() {
  const makeNode = (tag, doc) => {
    const attrs = new Map();
    const listeners = new Map();
    const node = {
      tagName: tag.toUpperCase(),
      ownerDocument: doc,
      id: "",
      value: "",
      hidden: false,
      textContent: "",
      className: "",
      dataset: {},
      children: [],
      parentNode: null,
      setAttribute(k, v) {
        attrs.set(k, String(v));
        if (k === "id") node.id = String(v);
      },
      getAttribute(k) {
        return attrs.has(k) ? attrs.get(k) : null;
      },
      append(...kids) {
        for (const k of kids) {
          if (!k) continue;
          k.parentNode = node;
          node.children.push(k);
        }
      },
      replaceChildren(...kids) {
        node.children = [];
        node.append(...kids);
      },
      contains(target) {
        return target === node || node.children.some((c) => c.contains?.(target));
      },
      closest() {
        return null;
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, []);
        listeners.get(type).push(fn);
      },
      removeEventListener() {},
      dispatch(type) {
        for (const fn of listeners.get(type) ?? []) {
          fn({ type, target: node, isComposing: false, preventDefault() {}, stopPropagation() {} });
        }
      },
    };
    return node;
  };
  const doc = {
    activeElement: null,
    createElement(tag) {
      return makeNode(tag, doc);
    },
    addEventListener() {},
    removeEventListener() {},
  };
  const findAllByClass = (root, cls, out = []) => {
    if (String(root.className || "").split(/\s+/).includes(cls)) out.push(root);
    for (const child of root.children ?? []) findAllByClass(child, cls, out);
    return out;
  };
  return { doc, makeNode, findAllByClass };
}

function frameDigest(frame) {
  const view = frame?.rgba ?? frame?.pixels ?? frame?.buffer ?? frame?.data ?? frame?.cells;
  assert.ok(ArrayBuffer.isView(view), "expected typed array view on frame");
  return sha256HexBytes(new Uint8Array(view.buffer, view.byteOffset, view.byteLength));
}

/**
 * Unified 4-surface ephemeral 127.0.0.1:0 HTTP server strictly rooted in `root`:
 *   - /try/store/ + live /try/store/api (src/store.mjs + :memory: catalogDb)
 *     + /try/store/api/semantic (200 {"results":[]}) + real compiled /try/store/launchpad.wasm
 *   - /try/platforms/ + real counter WASMs, si-prefixes.json, trail.wasm, flock-view/
 *   - /try/system/<id>/[cart/<slug>/] SPA fallback + real compiled /try/player/apps/chip8-web.wasm
 *   - /try/super/ + live /try/store/api preload + /try/platforms/notices/*.json
 * Enforces realpath containment AND realpath denylist checks so symlinked --repo-root works cleanly.
 */
async function startUnifiedExplorerServer(root, launchpadWasmBytes, chip8WasmBytes) {
  const explorerRoot = path.resolve(root, "pkgs/id-explorer");
  const webRuntimeRoot = path.resolve(root, "pkgs/id/examples/roc-web-wasm/web");
  const liveWebRoot = path.resolve(root, "pkgs/id/examples/roc-kit-live/web");
  const flockViewRoot = path.resolve(root, "pkgs/id/examples/flock-view");
  const studyExamplesRoot = path.resolve(root, "pkgs/id/apps/study/examples");
  const idExamplesRoot = path.resolve(root, "pkgs/id/examples");
  const builtPlatformsRoot = path.resolve(explorerRoot, "built/try/platforms");
  const builtClubRoot = path.resolve(explorerRoot, "built/try/player/club");

  const harnessExplorerRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id-explorer");
  const harnessWebRuntimeRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web");
  const harnessLiveWebRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id/examples/roc-kit-live/web");
  const harnessFlockViewRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id/examples/flock-view");
  const harnessStudyExamplesRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id/apps/study/examples");
  const harnessIdExamplesRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id/examples");
  const harnessBuiltPlatformsRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id-explorer/built/try/platforms");
  const harnessBuiltClubRoot = path.resolve(HARNESS_REPO_ROOT, "pkgs/id-explorer/built/try/player/club");

  const { mailPanelScript } = await importRepoModule("pkgs/id-explorer/src/mail/panel.mjs");
  const { leagueResponse } = await importRepoModule("pkgs/id-explorer/src/league.mjs");
  const { storeActor, storeResponse } = await importRepoModule("pkgs/id-explorer/src/store.mjs");
  const { catalogDb } = await importRepoModule("pkgs/id-explorer/test/catalog-db.mjs");
  const { sceneSvg } = await importRepoModule("pkgs/id-explorer/haven/scene.mjs");

  const db = catalogDb();
  let server = null;
  const openUpgradeSockets = new Set();
  try {
    const actor = await storeActor(
      "issuer/subject",
      "owner@example.org",
      "owner@example.org",
      "owner@example.org",
    );

    const serveFile = (res, filePath, overrideContentType = null, extraHeaders = null) => {
      const ext = path.extname(filePath).toLowerCase();
      const contentType = overrideContentType || BROWSER_MIME_TYPES[ext] || "application/octet-stream";
      res.writeHead(200, {
        "Content-Type": contentType,
        "Cache-Control": "no-store",
        ...(extraHeaders || {}),
      });
      res.end(readFileSync(filePath));
    };

    const notFoundPaths = [];
    const send404 = (res, pathname) => {
      notFoundPaths.push(pathname);
      res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
      res.end(`Not found: ${pathname}`);
    };

    const virtualRuntimeFiles = new Map([
      ["/try/runtime.mjs", "runtime.mjs"],
      ["/try/store/runtime.mjs", "runtime.mjs"],
      ["/try/player/runtime.mjs", "runtime.mjs"],
      ["/try/player/renderer.mjs", "renderer.mjs"],
      ["/try/player/midway.mjs", "midway.mjs"],
      ["/try/player/live-session.mjs", "live-session.mjs"],
      ["/try/player/run-replay.mjs", "run-replay.mjs"],
      ["/try/player/styles.css", "styles.css"],
      ["/try/live/run-replay.mjs", "run-replay.mjs"],
      ["/try/platforms/flight/roc-web-wasm/web/runtime.mjs", "runtime.mjs"],
    ]);

    const counterWasms = new Map([
      ["/try/platforms/roc-counter.wasm", "pkgs/id/examples/roc-counter/counter.wasm"],
      ["/try/platforms/rust-counter.wasm", "pkgs/id/examples/rust-counter/counter.wasm"],
      ["/try/platforms/zig-counter.wasm", "pkgs/id/examples/zig-counter/counter.wasm"],
    ]);

    server = http.createServer(async (req, res) => {
      try {
        const rawUrl = req.url || "/";
        if (/%2e|%2f|%5c|%00|\0|\\/i.test(rawUrl)) {
          res.writeHead(400, { "Content-Type": "text/plain; charset=utf-8" });
          res.end("Bad Request");
          return;
        }
        let url;
        let pathname;
        try {
          url = new URL(rawUrl, "http://127.0.0.1");
          pathname = decodeURIComponent(url.pathname);
        } catch {
          res.writeHead(400, { "Content-Type": "text/plain; charset=utf-8" });
          res.end("Bad Request");
          return;
        }

        if (
          pathname === "/try/player" ||
          pathname === "/try/super" ||
          pathname === "/try/platforms" ||
          pathname === "/try/store"
        ) {
          res.writeHead(308, { Location: `${pathname}/${url.search}` });
          res.end();
          return;
        }

        // Match the local public Worker without any configured mail readers.
        if (pathname === "/private/mail-panel.js" && req.method === "GET") {
          const panel = mailPanelScript(false);
          res.writeHead(panel.status, Object.fromEntries(panel.headers));
          res.end(await panel.text());
          return;
        }
        if (pathname === "/version" && req.method === "GET") {
          res.writeHead(200, { "Content-Type": "application/json", "Cache-Control": "no-store" });
          res.end(JSON.stringify({ version: "local" }));
          return;
        }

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

        // Offline E2E semantic search endpoint: restricts to GET/HEAD matching src/store.mjs
        // and intentionally serves 200 {"results":[]} (0 injected semantic hits) rather than
        // production Workers AI 503 so headless Chromium's strict zero-console-error gate does
        // not trip on an unavailable remote AI binding during offline local E2E runs.
        if (pathname === "/try/store/api/semantic") {
          if (req.method !== "GET" && req.method !== "HEAD") {
            res.writeHead(405, {
              Allow: "GET, HEAD",
              "Content-Type": "text/plain; charset=utf-8",
              "Cache-Control": "no-store",
            });
            res.end("Method Not Allowed");
            return;
          }
          res.writeHead(200, {
            "Content-Type": "application/json; charset=utf-8",
            "Cache-Control": "no-store",
          });
          res.end(req.method === "HEAD" ? undefined : JSON.stringify({ results: [] }));
          return;
        }

        // Guest profile & save-session endpoints matching src/public.ts and src/save-session.mjs.
        if (pathname === "/try/player/profile") {
          res.writeHead(200, {
            "Content-Type": "application/json; charset=utf-8",
            "Cache-Control": "no-store",
          });
          res.end(JSON.stringify({ id: null }));
          return;
        }
        if (pathname === "/try/store/save-session") {
          res.writeHead(200, {
            "Content-Type": "application/json; charset=utf-8",
            "Cache-Control": "private, no-store",
          });
          res.end(JSON.stringify({ account: null, device: null }));
          return;
        }

        // Starter root /try/ maps to pkgs/id-explorer/starter/index.html per build-starter.sh.
        if (pathname === "/try/") {
          const starterIndex = path.resolve(explorerRoot, "starter/index.html");
          if (isContainedRegularFile(explorerRoot, starterIndex, harnessExplorerRoot, root)) {
            serveFile(res, starterIndex, "text/html; charset=utf-8");
            return;
          }
        }

        // Real roc-kit-live river.mjs asset per build-starter.sh.
        if (pathname === "/try/live/river.mjs") {
          const riverPath = path.resolve(liveWebRoot, "river.mjs");
          if (isContainedRegularFile(liveWebRoot, riverPath, harnessLiveWebRoot, root)) {
            serveFile(res, riverPath, "text/javascript; charset=utf-8");
            return;
          }
        }

        // Real Haven port SVGs generated via haven/scene.mjs matching haven/stage.sh.
        const havenPortMatch = /^\/try\/haven\/port-([012])\.svg$/.exec(pathname);
        if (havenPortMatch) {
          const portNum = Number(havenPortMatch[1]);
          const svg = sceneSvg({
            port: portNum,
            pet: portNum,
            tier: portNum + 1,
            decor: portNum + 1,
            visitors: 4,
            travel: portNum === 1,
          }).replace('width="100%"', 'width="1000" height="480"');
          res.writeHead(200, { "Content-Type": "image/svg+xml", "Cache-Control": "no-store" });
          res.end(svg);
          return;
        }

        // Staged player/club/openings.mjs if present, else empty export contract matching portable.mjs.
        if (pathname === "/try/player/club/openings.mjs") {
          const stagedOpenings = path.resolve(builtClubRoot, "openings.mjs");
          if (isContainedRegularFile(builtClubRoot, stagedOpenings, harnessBuiltClubRoot, root)) {
            serveFile(res, stagedOpenings, "text/javascript; charset=utf-8");
          } else {
            res.writeHead(200, {
              "Content-Type": "text/javascript; charset=utf-8",
              "Cache-Control": "no-store",
            });
            res.end("export const scenes = {}; export default {};\n");
          }
          return;
        }

        // Real compiled Roc WASM binaries for Launchpad Store and CHIP-8 console.
        if (pathname === "/try/store/launchpad.wasm") {
          res.writeHead(200, { "Content-Type": "application/wasm", "Cache-Control": "no-store" });
          res.end(launchpadWasmBytes);
          return;
        }
        if (pathname === "/try/player/apps/chip8-web.wasm") {
          res.writeHead(200, { "Content-Type": "application/wasm", "Cache-Control": "no-store" });
          res.end(chip8WasmBytes);
          return;
        }

        // Virtualized roc-web-wasm runtime JS/CSS files.
        if (virtualRuntimeFiles.has(pathname)) {
          const target = path.join(webRuntimeRoot, virtualRuntimeFiles.get(pathname));
          if (isContainedRegularFile(webRuntimeRoot, target, harnessWebRuntimeRoot, root)) {
            const overrideMime = target.endsWith(".css")
              ? "text/css; charset=utf-8"
              : "text/javascript; charset=utf-8";
            serveFile(res, target, overrideMime);
            return;
          }
        }

        if (pathname === "/try/player/catalog.json") {
          const packagedPath = path.resolve(explorerRoot, "src/packaged.json");
          if (isContainedRegularFile(explorerRoot, packagedPath, harnessExplorerRoot, root)) {
            const raw = JSON.parse(readFileSync(packagedPath, "utf8"));
            res.writeHead(200, {
              "Content-Type": "application/json; charset=utf-8",
              "Cache-Control": "no-store",
            });
            res.end(JSON.stringify(raw.filter((x) => !x.service)));
            return;
          }
        }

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
          const extraHeaders =
            pathname === "/try/store/sw.js" ? { "Service-Worker-Allowed": "/try/" } : null;
          serveFile(res, direct, null, extraHeaders);
          return;
        }

        // SPA fallback for /try/system/<id>/ and /try/system/<id>/cart/<slug>/
        const collapsedPathname = pathname.replace(/\/+/g, "/");
        if (/^\/try\/system\/[a-z0-9-]+(?:\/cart\/[a-z0-9-]+)?\/$/.test(collapsedPathname)) {
          const systemSpa = path.resolve(explorerRoot, "system/index.html");
          if (isContainedRegularFile(explorerRoot, systemSpa, harnessExplorerRoot, root)) {
            serveFile(res, systemSpa, "text/html; charset=utf-8");
            return;
          }
        }

        send404(res, pathname);
      } catch (err) {
        res.writeHead(500, { "Content-Type": "text/plain; charset=utf-8" });
        res.end(err instanceof Error ? err.message : String(err));
      }
    });

    // Accept local /api/super/world WebSocket upgrade cleanly per RFC 6455 (no external network,
    // handles client Close frames cleanly before server.close(), and destroys any remaining sockets on close).
    server.on("upgrade", (req, socket) => {
      try {
        const reqUrl = new URL(req.url || "/", "http://127.0.0.1");
        const wsKey = req.headers["sec-websocket-key"];
        if (reqUrl.pathname !== "/api/super/world" || typeof wsKey !== "string" || !wsKey) {
          socket.write("HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n");
          socket.destroy();
          return;
        }
        const accept = createHash("sha1")
          .update(`${wsKey.trim()}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`)
          .digest("base64");
        openUpgradeSockets.add(socket);
        let closeSent = false;
        const releaseSocket = () => {
          openUpgradeSockets.delete(socket);
        };
        socket.on("close", releaseSocket);
        socket.on("error", releaseSocket);
        socket.on("end", () => {
          releaseSocket();
          if (!socket.writableEnded) socket.end();
        });
        socket.on("data", (buf) => {
          if (!Buffer.isBuffer(buf) || buf.length < 2) return;
          const opcode = buf[0] & 0x0f;
          if (opcode === 0x8) {
            if (!closeSent && !socket.destroyed && !socket.writableEnded) {
              closeSent = true;
              socket.write(Buffer.from([0x88, 0x00]));
            }
            releaseSocket();
            socket.end();
          } else if (opcode === 0x9 && !socket.destroyed && !socket.writableEnded) {
            socket.write(Buffer.from([0x8a, 0x00]));
          }
        });
        socket.write(
          "HTTP/1.1 101 Switching Protocols\r\n" +
            "Upgrade: websocket\r\n" +
            "Connection: Upgrade\r\n" +
            `Sec-WebSocket-Accept: ${accept}\r\n\r\n`,
        );
      } catch {
        socket.destroy();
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
      port: addr.port,
      notFoundPaths,
      getOpenUpgradeSocketCount: () => openUpgradeSockets.size,
      async close() {
        for (const sock of [...openUpgradeSockets]) {
          sock.destroy();
          openUpgradeSockets.delete(sock);
        }
        server.closeAllConnections?.();
        await new Promise((resolve) => server.close(() => resolve()));
        db.close();
      },
    };
  } catch (err) {
    for (const sock of [...openUpgradeSockets]) {
      sock.destroy();
      openUpgradeSockets.delete(sock);
    }
    if (server) {
      server.closeAllConnections?.();
      await new Promise((resolve) => server.close(() => resolve())).catch(() => {});
    }
    db.close();
    throw err;
  }
}

// ============================================================================
// Test 1: Store Search + Filter + Taxonomy UX Pairwise
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "pairwise Store search, filter, combobox meta, taxonomy helpers, and Super curation cleanly separate Roc platforms, 25 cartridge machines, and fixture subsets",
  ),
  async () => {
    const { discoverCatalog, storeActor, storeResponse } = await importRepoModule(
      "pkgs/id-explorer/src/store.mjs",
    );
    const { catalogDb } = await importRepoModule("pkgs/id-explorer/test/catalog-db.mjs");
    const {
      buildHaystack,
      buildIndex,
      createSearchCombobox,
      search,
      suggest,
    } = await importRepoModule("pkgs/id-explorer/store/search.mjs");
    const { platforms: listings } = await importRepoModule("pkgs/id-explorer/platforms/listings.mjs");
    const { profiles } = await importRepoModule("pkgs/id-explorer/platforms/profiles.mjs");
    const { defaultRegistry } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");
    const { selectGames, rankFrontArcade } = await importRepoModule(
      "pkgs/id-explorer/super/curation.mjs",
    );
    const { isReplayCapable: superIsReplayCapable } = await importRepoModule(
      "pkgs/id-explorer/super/cabinet.mjs",
    );

    const storeUiSource = readFileSync(repoPath("pkgs/id-explorer/store/store.mjs"), "utf8");
    const { categories, discovery, genre, taxonomy } = await extractStorePureHelpers(storeUiSource);

    // 1. Live /try/store/api (:memory: catalogDb) <-> discoverCatalog <-> listings.mjs <-> profiles.mjs parity.
    const db = catalogDb();
    let apiListings;
    try {
      const actor = await storeActor(
        "issuer/subject",
        "owner@example.org",
        "owner@example.org",
        "owner@example.org",
      );
      const res = await storeResponse(new Request("http://127.0.0.1/try/store/api"), db, actor);
      assert.equal(res.status, 200);
      const body = await res.json();
      apiListings = body.listings;
      assert.ok(Array.isArray(apiListings) && apiListings.length > 0);
    } finally {
      db.close();
    }

    const discovered = discoverCatalog({ includeFixtures: false });
    const apiById = new Map(apiListings.map((x) => [x.id, x]));
    const discoveredById = new Map(discovered.apps.map((x) => [x.id, x]));

    const apiPlatforms = apiListings.filter((x) => x.kind === "platform").map((x) => x.id).sort();
    const apiMachines = apiListings.filter((x) => x.kind === "cartridge-machine").map((x) => x.id).sort();
    const apiFixtures = apiListings.filter((x) => x.kind === "fixture-subset").map((x) => x.id).sort();

    assert.deepEqual(apiPlatforms, [...EXPECTED_9_STORE_PLATFORMS]);
    assert.deepEqual(apiMachines, [...EXPECTED_2_CARTRIDGE_PREVIEWS]);
    assert.deepEqual(apiFixtures, [...EXPECTED_5_FIXTURE_SUBSETS]);
    assert.equal(listings.length, 15);
    assert.equal(profiles.length, 15);
    const profileById = new Map(profiles.map((p) => [p.id, p]));

    for (const id of [...EXPECTED_9_STORE_PLATFORMS, ...EXPECTED_2_CARTRIDGE_PREVIEWS, ...EXPECTED_5_FIXTURE_SUBSETS]) {
      assert.ok(apiById.has(id), `live /try/store/api missing '${id}'`);
      assert.ok(discoveredById.has(id), `discoverCatalog missing '${id}'`);
    }

    // 2. Build live search index using real store.mjs categoryNode(x, racing(x)).label context.
    const resolveCategoryLabel = (x) => categories.categoryNode(x, discovery.racing(x)).label;
    const index = buildIndex(apiListings, { category: resolveCategoryLabel });

    // Multi-token conjunctive queries & typo tolerance.
    const platformQueries = ["roc platform", "id-roc-platform"];
    for (const q of platformQueries) {
      const hits = search(index, q);
      const hitIds = hits.map((h) => h.id);
      for (const expectedPlat of ["roc-world", "roc-html", "roc-stdio", "web-wasm"]) {
        assert.ok(hitIds.includes(expectedPlat), `query '${q}' missing genuine platform '${expectedPlat}'`);
      }
      for (const machineId of EXPECTED_2_CARTRIDGE_PREVIEWS) {
        assert.equal(hitIds.includes(machineId), false, `query '${q}' leaked cartridge machine '${machineId}'`);
      }
      for (const fixtureId of EXPECTED_5_FIXTURE_SUBSETS) {
        assert.equal(hitIds.includes(fixtureId), false, `query '${q}' leaked fixture subset '${fixtureId}'`);
      }
    }

    for (const q of ["cartridge machine", "cartridge-machine"]) {
      const hitIds = search(index, q).map((h) => h.id).sort();
      assert.deepEqual(hitIds, ["chip-8", "wasm-4"], `query '${q}' must return strictly cartridge machines`);
    }

    assert.deepEqual(
      search(index, "fixture-subset").map((h) => h.id).sort(),
      [...EXPECTED_5_FIXTURE_SUBSETS],
      "query 'fixture-subset' must return strictly the 5 fixture subsets",
    );
    assert.deepEqual(
      search(index, "desktop preview").map((h) => h.id).sort(),
      ["roc-egui", "roc-iced"],
      "query 'desktop preview' must return strictly desktop previews",
    );
    assert.equal(search(index, "roc world")[0]?.id, "roc-world");
    assert.equal(search(index, "roc html")[0]?.id, "roc-html");
    assert.equal(search(index, "roc stdio")[0]?.id, "roc-stdio");

    const typoFixtureIds = search(index, "fixture subste").map((h) => h.id);
    for (const fixtureId of EXPECTED_5_FIXTURE_SUBSETS) {
      assert.ok(typoFixtureIds.includes(fixtureId), `typo query 'fixture subste' missed '${fixtureId}'`);
    }
    for (const platId of EXPECTED_9_STORE_PLATFORMS) {
      assert.equal(typoFixtureIds.includes(platId), false, `typo query 'fixture subste' leaked platform '${platId}'`);
    }

    // 3. UX-T3-1 combobox resolvedCategory meta honesty on live API index.
    const { doc, makeNode, findAllByClass } = createMinimalComboboxDom();
    const input = makeNode("input", doc);
    const listbox = makeNode("div", doc);
    const combo = createSearchCombobox({
      input,
      listbox,
      getSuggestions: (q) => suggest(index, q, { appLimit: 6, filterLimit: 4 }),
      onSelectApp() {},
      onSelectFilter() {},
    });
    try {
      const comboboxExpectations = [
        ["chip-8", "CHIP-8", "Cartridge machines · Programming"],
        ["wasm-4", "WASM-4", "Cartridge machines · Arcade"],
        ["flock-roc", "Flock Observatory", "Examples & Fixtures · Simulation"],
        ["roc-world", "Plaza World", "Platforms"],
      ];
      for (const [q, title, expectedMeta] of comboboxExpectations) {
        input.value = q;
        input.dispatch("input");
        const appOpts = findAllByClass(listbox, "search-option-app");
        const opt = appOpts.find(
          (node) => findAllByClass(node, "search-option-title")[0]?.textContent === title,
        );
        assert.ok(opt, `combobox missing option '${title}' for query '${q}'`);
        const actualMeta = findAllByClass(opt, "search-option-meta")[0]?.textContent;
        assert.equal(actualMeta, expectedMeta, `combobox meta mismatch for '${q}'`);
      }
    } finally {
      combo.destroy();
    }

    // 4. Category & genre facets via suggest() + genre/taxonomy filter helpers.
    const cartSuggest = suggest(index, "cartridge");
    const cartCatFacet = cartSuggest.filters.find(
      (f) => f.kind === "category" && f.value === "Cartridge machines",
    );
    assert.ok(cartCatFacet, "suggest('cartridge') missing 'Cartridge machines' category facet");
    assert.equal(cartCatFacet.count, 2);
    for (const f of cartSuggest.filters) {
      assert.equal(
        FORBIDDEN_PLATFORM_LABEL_RE.test(f.label),
        false,
        `cartridge facet leaked platform label: ${f.label}`,
      );
    }

    const platSuggest = suggest(index, "platform");
    const platCatFacet = platSuggest.filters.find((f) => f.kind === "category" && f.value === "Platforms");
    assert.ok(platCatFacet, "suggest('platform') missing 'Platforms' category facet");
    assert.equal(platCatFacet.count, 9);
    // Genre: Platform legitimately includes arcade platformers alongside platforms,
    // so assert all 9 platforms are matched and ZERO cartridge machines / fixture subsets match.
    const genrePlatformItems = apiListings.filter((x) => genre.matchesGenreFilter(x, "platform"));
    const genrePlatformIds = new Set(genrePlatformItems.map((x) => x.id));
    for (const p of EXPECTED_9_STORE_PLATFORMS) {
      assert.ok(genrePlatformIds.has(p), `Genre 'platform' filter missing genuine platform '${p}'`);
    }
    for (const nonPlat of [...EXPECTED_2_CARTRIDGE_PREVIEWS, ...EXPECTED_5_FIXTURE_SUBSETS]) {
      assert.equal(
        genrePlatformIds.has(nonPlat),
        false,
        `Genre 'platform' filter leaked non-platform '${nonPlat}'`,
      );
    }

    const examplesSuggest = suggest(index, "examples");
    const examplesFacet = examplesSuggest.filters.find(
      (f) => f.kind === "category" && f.value === "Examples & Fixtures",
    );
    assert.ok(examplesFacet && examplesFacet.count >= 5, "suggest('examples') missing Examples & Fixtures facet");

    // Conjunctive search + taxonomy helper filter sanity.
    const filteredPlatforms = search(index, "roc platform", {
      filter: (x) =>
        categories.isPlatformCategoryListing(x) &&
        taxonomy.matchesTopicFilter(x, "") &&
        taxonomy.matchesTagFilter(x, ""),
    });
    assert.deepEqual(
      filteredPlatforms.map((h) => h.id).sort(),
      [...EXPECTED_9_STORE_PLATFORMS],
    );

    // 5. Zero bucket overlap across Platforms / Cartridge machines / Examples & Fixtures / Games
    //    + UX-T3-2 normalized predicate parity on runtimeKind-only synthetic listings.
    const buckets = {
      Platforms: new Set(),
      "Cartridge machines": new Set(),
      "Examples & Fixtures": new Set(),
      Games: new Set(),
    };
    for (const item of apiListings) {
      const node = categories.categoryNode(item, discovery.racing(item));
      if (node.label === "Platforms") {
        buckets.Platforms.add(item.id);
        assert.equal(node.isGameGroup, false);
      } else if (node.label === "Cartridge machines") {
        buckets["Cartridge machines"].add(item.id);
        assert.equal(node.isGameGroup, false);
      } else if (node.label === "Examples & Fixtures") {
        buckets["Examples & Fixtures"].add(item.id);
        assert.equal(node.isGameGroup, false);
      } else if (node.isGameGroup) {
        buckets.Games.add(item.id);
      }
    }
    assert.deepEqual([...buckets.Platforms].sort(), [...EXPECTED_9_STORE_PLATFORMS]);
    assert.deepEqual([...buckets["Cartridge machines"]].sort(), [...EXPECTED_2_CARTRIDGE_PREVIEWS]);
    for (const f of EXPECTED_5_FIXTURE_SUBSETS) {
      assert.ok(buckets["Examples & Fixtures"].has(f), `Examples & Fixtures missing '${f}'`);
    }
    const bucketNames = Object.keys(buckets);
    for (let i = 0; i < bucketNames.length; i += 1) {
      for (let j = i + 1; j < bucketNames.length; j += 1) {
        const overlap = [...buckets[bucketNames[i]]].filter((id) => buckets[bucketNames[j]].has(id));
        assert.deepEqual(
          overlap,
          [],
          `taxonomy bucket overlap between '${bucketNames[i]}' and '${bucketNames[j]}': ${overlap.join(", ")}`,
        );
      }
    }
    const runtimeOnlyMachine = { id: "synth-vm", namespace: "id", runtimeKind: "cartridge-machine" };
    const runtimeOnlyPlatform = { id: "synth-plat", namespace: "id", runtimeKind: "id-roc-platform" };
    const communityPlatform = { id: "comm-plat", namespace: "u-deadbeef", kind: "platform", runtimeKind: "id-roc-platform" };
    const communityMachine = { id: "comm-vm", namespace: "u-deadbeef", kind: "cartridge-machine", runtimeKind: "cartridge-machine" };
    const dualTaggedOfficial = { id: "dual-tag", namespace: "id", kind: "platform", runtimeKind: "cartridge-machine" };

    assert.equal(categories.isCartridgeMachineCategoryListing(runtimeOnlyMachine), true);
    assert.equal(categories.isPlatformCategoryListing(runtimeOnlyPlatform), true);

    // UX-T3-2 / F3-A / F3-B: matchesBrowseTab enforces CATEGORY_TREE precedence, official namespace isolation,
    // runtimeKind-only classification, and zero dual-tag overlap; verify browse() delegates to matchesBrowseTab().
    assert.equal(categories.matchesBrowseTab("machine", runtimeOnlyMachine), true);
    assert.equal(categories.matchesBrowseTab("platform", runtimeOnlyMachine), false);
    assert.equal(categories.matchesBrowseTab("platform", runtimeOnlyPlatform), true);
    assert.equal(categories.matchesBrowseTab("machine", runtimeOnlyPlatform), false);
    assert.equal(categories.matchesBrowseTab("platform", communityPlatform), false);
    assert.equal(categories.matchesBrowseTab("machine", communityPlatform), false);
    assert.equal(categories.matchesBrowseTab("platform", communityMachine), false);
    assert.equal(categories.matchesBrowseTab("machine", communityMachine), false);
    assert.equal(categories.matchesBrowseTab("platform", dualTaggedOfficial), true);
    assert.equal(categories.matchesBrowseTab("machine", dualTaggedOfficial), false);
    assert.equal(categories.categoryNode(dualTaggedOfficial, false).id, "platforms");
    assert.ok(
      storeUiSource.includes("matchesBrowseTab(tab, x, onShelf(x), featuredListing(x))"),
      "store/store.mjs browse() must delegate tab filtering to matchesBrowseTab()",
    );

    // 6. Non-app exclusion across discovery, recommendations, featured, replay, and Super curation shelves
    //    (including synthetic catalog entries for ALL 25 defaultRegistry cartridge machines).
    const registeredMachines = defaultRegistry.list();
    assert.equal(registeredMachines.length, 25);
    const syntheticMachines = registeredMachines.map((sys) => ({
      id: `machine-${sys.systemId}`,
      namespace: "id",
      name: sys.systemId,
      title: sys.displayName,
      description: `${sys.displayName} cartridge machine runtime.`,
      kind: "cartridge-machine",
      runtimeKind: "cartridge-machine",
      rocAppPlatform: false,
      category: "Tool",
      primaryGenre: "arcade",
      genres: ["arcade"],
      launch: sys.cabinetRoute,
      featured: true,
      verified: true,
      hasReplayOverlay: true,
      platforms: ["Web"],
    }));

    const combinedCatalog = [...apiListings, ...syntheticMachines];
    const nonAppIds = new Set([
      ...EXPECTED_9_STORE_PLATFORMS,
      ...EXPECTED_2_CARTRIDGE_PREVIEWS,
      ...EXPECTED_5_FIXTURE_SUBSETS,
      ...syntheticMachines.map((m) => m.id),
    ]);

    for (const item of combinedCatalog) {
      if (!nonAppIds.has(item.id)) continue;
      assert.equal(discovery.featuredListing(item), false, `featuredListing leaked '${item.id}'`);
      assert.equal(discovery.recommendable(item), false, `recommendable leaked '${item.id}'`);
      assert.equal(discovery.isSuperHosted(item), false, `isSuperHosted leaked '${item.id}'`);
      assert.equal(discovery.isReplayCapable(item), false, `store isReplayCapable leaked '${item.id}'`);
      assert.equal(superIsReplayCapable(item), false, `super isReplayCapable leaked '${item.id}'`);
    }

    const daily = discovery.dailyFeaturedChallenge(combinedCatalog, "2026-12-26");
    assert.ok(daily && !nonAppIds.has(daily.id), `dailyFeaturedChallenge leaked non-app '${daily?.id}'`);
    const sampleApp = apiListings.find((x) => !nonAppIds.has(x.id) && x.namespace === "id");
    assert.ok(sampleApp, "expected at least one regular app in catalog");
    const because = discovery.becauseYouPlayed(combinedCatalog, [sampleApp.id], 20);
    assert.equal(because.some((x) => nonAppIds.has(x.id)), false, "becauseYouPlayed leaked a non-app");
    const recs = discovery.recommendations(combinedCatalog, [sampleApp.id], new Map(), 20);
    assert.equal(recs.items.some((x) => nonAppIds.has(x.id)), false, "recommendations leaked a non-app");
    const superGames = selectGames(combinedCatalog);
    assert.equal(superGames.some((x) => nonAppIds.has(x.id)), false, "super selectGames leaked a non-app");
    const rankedArcade = rankFrontArcade(combinedCatalog, [], { limit: 24 });
    assert.equal(rankedArcade.some((x) => nonAppIds.has(x.id)), false, "super rankFrontArcade leaked a non-app");

    // 7. Zero false "Platforms" / "Browser platform" / "Platform preview(s)" labels on any cartridge machine.
    for (const listing of listings.filter((x) => x.kind === "cartridge-machine")) {
      const profile = profileById.get(listing.id);
      assert.ok(profile, `profiles.mjs missing '${listing.id}'`);
      const haystack = buildHaystack(listing, { category: resolveCategoryLabel });
      for (const text of [
        listing.title,
        listing.description,
        listing.degraded,
        listing.category,
        ...(listing.pages || []).map((p) => p?.markdown),
        profile.title,
        profile.description,
        profile.instructions,
        profile.target,
        haystack,
      ]) {
        assert.equal(
          FORBIDDEN_PLATFORM_LABEL_RE.test(String(text || "")),
          false,
          `cartridge machine '${listing.id}' carried forbidden platform label in: ${String(text)}`,
        );
      }
      assert.equal(resolveCategoryLabel(listing), "Cartridge machines");
    }
    for (const sys of registeredMachines) {
      assert.equal(sys.runtimeKind, "cartridge-machine");
      assert.equal(sys.rocAppPlatform, false);
      assert.equal(
        FORBIDDEN_PLATFORM_LABEL_RE.test(sys.displayName),
        false,
        `system '${sys.systemId}' displayName must not claim platform status`,
      );
    }
  },
);

// ============================================================================
// Test 2: Console Switcher + Save Isolation + #32083 Classification + Legacy v1
// ============================================================================

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "pairwise console switcher across 9 cartridge machines (real Game.roc CHIP-8/Super-CHIP/XO-CHIP + WASM-4/TIC-80/NES/GB/GBC/GBA) enforces #32083 classification, save isolation, and legacy v1 compat",
  ),
  async () => {
    const root = getRepoRoot();
    const { defaultRegistry } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");
    const { createCartridgeCatalog, validateCartridgeManifest } = await importRepoModule(
      "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
    );
    const {
      SAVE_SCHEMA,
      buildSaveKey,
      createMemorySaveStore,
      createSaveEnvelope,
      migrateSaveEnvelope,
    } = await importRepoModule("pkgs/id-explorer/platforms/save-envelope.mjs");
    const { createConsoleSwitcher } = await importRepoModule(
      "pkgs/id-explorer/platforms/console-switcher.mjs",
    );
    const { createChip8Adapter } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    );

    // Compile/resolve genuine unmodified Game.roc chip8-web.wasm ONCE (zero JS opcode simulation).
    const chip8WasmBytes = getSharedChip8WebWasm(root);
    const chip8Hosts = new Map();
    for (const sysId of CHIP8_FAMILY_SYSTEMS) {
      chip8Hosts.set(sysId, [
        await createRealChip8WasmHost(chip8WasmBytes, { repoRoot: root, seed: 1n }),
        await createRealChip8WasmHost(chip8WasmBytes, { repoRoot: root, seed: 2n }),
      ]);
    }
    const chip8HostCursor = { chip8: 0, superchip: 0, xochip: 0 };

    const targetSystems = [
      "chip8",
      "superchip",
      "xochip",
      "wasm4",
      "tic80",
      "nes",
      "gb",
      "gbc",
      "gba",
    ];
    const legacyManifestSystems = new Set(["wasm4", "nes", "gb", "gbc", "gba"]);
    const primaries = {};
    const manifestEntries = [];
    const adapterFactories = {};

    const chip8SmokeManifests = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/chip8/manifest.json"), "utf8"),
    );
    const chip8ManifestBySystem = new Map(chip8SmokeManifests.map((m) => [m.systemId, m]));

    for (const sysId of targetSystems) {
      const sysDesc = defaultRegistry.get(sysId);
      assert.ok(sysDesc, `defaultRegistry missing '${sysId}'`);
      assert.equal(sysDesc.runtimeKind, "cartridge-machine");
      assert.equal(sysDesc.rocAppPlatform, false);

      const fixtures = loadSystemFixtures(root, sysId);
      const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array && f.entry);
      assert.ok(primary, `${sysId}: expected a manifest-backed positive fixture`);

      const baseEntry = CHIP8_FAMILY_SYSTEMS.includes(sysId)
        ? chip8ManifestBySystem.get(sysId)
        : primary.entry;
      assert.ok(baseEntry, `${sysId}: expected full 17-key cartridge manifest entry`);
      assert.equal(baseEntry.sha256, primary.sha256, `${sysId}: manifest sha256 mismatch with on-disk bytes`);

      let manifestEntry = { ...baseEntry };
      if (legacyManifestSystems.has(sysId)) {
        // Explicit legacy 17-key v1 manifest (no optional #32083 keys).
        delete manifestEntry.runtimeKind;
        delete manifestEntry.rocAppPlatform;
        delete manifestEntry.compatibilityScope;
        assert.equal(Object.keys(manifestEntry).length, 17, `${sysId}: expected exact 17 legacy keys`);
      } else if (sysId === "tic80") {
        // Explicit #32083-annotated manifest entry.
        manifestEntry = {
          ...manifestEntry,
          runtimeKind: "cartridge-machine",
          rocAppPlatform: false,
          compatibilityScope: sysDesc.compatibility.scope,
        };
      }
      const check = validateCartridgeManifest(manifestEntry, sysDesc);
      assert.equal(check.ok, true, `${sysId} manifest rejected: ${check.errors?.join("; ")}`);
      manifestEntries.push(manifestEntry);

      if (CHIP8_FAMILY_SYSTEMS.includes(sysId)) {
        adapterFactories[sysId] = (sys) => {
          const pool = chip8Hosts.get(sysId);
          const idx = chip8HostCursor[sysId] % pool.length;
          chip8HostCursor[sysId] += 1;
          return createChip8Adapter({ descriptor: sys, profileId: sys.profileId, host: pool[idx] });
        };
      } else {
        adapterFactories[sysId] = await createSwitcherAdapterFactory(root, sysId);
      }

      primaries[sysId] = {
        sysDesc,
        fixture: primary,
        entry: manifestEntry,
        expectedSaveKey: buildSaveKey(
          CHIP8_FAMILY_SYSTEMS.includes(sysId) ? "chip8" : sysDesc.systemId,
          sysDesc.profileId,
          primary.sha256,
        ),
      };
    }

    // Forged #32083 promotion claim inside cartridge manifest MUST fail closed.
    const forgedManifest = {
      ...primaries.wasm4.entry,
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
    };
    assert.equal(
      validateCartridgeManifest(forgedManifest, defaultRegistry.get("wasm4")).ok,
      false,
      "manifest claiming id-roc-platform / rocAppPlatform:true must be rejected",
    );
    assert.throws(
      () => createCartridgeCatalog([...manifestEntries, forgedManifest], defaultRegistry),
      /id-roc-platform|rocAppPlatform|invalid/i,
    );

    const catalog = createCartridgeCatalog(manifestEntries, defaultRegistry);
    const saveStore = createMemorySaveStore();
    const switcher = createConsoleSwitcher({
      registry: defaultRegistry,
      catalog,
      adapterFactories,
      saveStore,
    });

    const chip8StepsByProfile = { chip8: 3, superchip: 5, xochip: 7 };
    const savedStateMarkers = {};

    // 1. Switch across all 9 systems, verifying #32083 runtime classification & bounded execution.
    for (const sysId of targetSystems) {
      const p = primaries[sysId];
      const sw = switcher.switchTo({
        systemId: sysId,
        cartridgeId: p.entry.cartridgeId,
        romBytes: p.fixture.bytes,
      });
      assert.equal(sw.ok, true, `${sysId} switchTo failed: ${sw.code} ${sw.reason}`);
      assert.equal(sw.restored, false);

      const state = switcher.getState();
      const desc = state.adapter.describe();
      assert.equal(state.system.runtimeKind, "cartridge-machine");
      assert.equal(state.system.rocAppPlatform, false);
      assert.equal(state.system.rocPlatformConformance, undefined);
      assert.equal(Object.isFrozen(state.system.compatibility), true);
      assert.notEqual(state.system.compatibility.tier, "id-roc-catalog");

      assert.equal(desc.runtimeKind, "cartridge-machine");
      assert.equal(desc.rocAppPlatform, false);
      assert.equal(desc.profileId, state.system.profileId);
      assert.equal(desc.compatibility.tier, state.system.compatibility.tier);

      if (CHIP8_FAMILY_SYSTEMS.includes(sysId)) {
        const steps = chip8StepsByProfile[sysId];
        for (let i = 0; i < steps; i += 1) {
          const stepRes = state.adapter.step();
          assert.equal(stepRes.ok, true, `${sysId} Game.roc step ${i} failed: ${stepRes.code} ${stepRes.reason}`);
        }
        const cycles = state.adapter.getDiagnostics().cycles;
        assert.ok(cycles >= steps, `${sysId} expected >=${steps} real Game.roc cycles, got ${cycles}`);
        savedStateMarkers[sysId] = { cycles };
      } else {
        assert.equal(state.adapter.runFrame().ok, true);
        assert.equal(state.adapter.runFrame().ok, true);
        const frame = state.adapter.getFrame();
        assertCompactTypedFrame(frame, desc, sysId);
        savedStateMarkers[sysId] = { digest: frameDigest(frame) };
      }
    }

    assert.equal(switcher.saveActive().ok, true);
    assert.equal(saveStore.size(), 9, "all 9 cartridge machines must hold distinct isolated saves");
    const expectedKeys = targetSystems.map((id) => primaries[id].expectedSaveKey).sort();
    assert.deepEqual(saveStore.keys(), expectedKeys);

    // 2. Return to chip8, superchip, xochip (proving BUG-T3-1 fix on real Game.roc WASM), wasm4, gb, gbc.
    for (const sysId of ["chip8", "superchip", "xochip", "wasm4", "gb", "gbc"]) {
      const p = primaries[sysId];
      const ret = switcher.switchTo({
        systemId: sysId,
        cartridgeId: p.entry.cartridgeId,
        romBytes: p.fixture.bytes,
      });
      assert.equal(ret.ok, true, `${sysId} return switch failed: ${ret.code} ${ret.reason}`);
      assert.equal(ret.restored, true, `${sysId} save MUST auto-restore cleanly under defaultRegistry`);

      const adapter = switcher.getState().adapter;
      assert.equal(adapter.describe().runtimeKind, "cartridge-machine");
      assert.equal(adapter.describe().rocAppPlatform, false);
      if (CHIP8_FAMILY_SYSTEMS.includes(sysId)) {
        assert.equal(
          adapter.getDiagnostics().cycles,
          savedStateMarkers[sysId].cycles,
          `${sysId}: restored Game.roc cycle count mismatch`,
        );
      } else {
        assert.equal(
          frameDigest(adapter.getFrame()),
          savedStateMarkers[sysId].digest,
          `${sysId}: restored framebuffer digest mismatch`,
        );
      }
    }

    // 3. Cross-system/profile/digest restore() refusal is non-destructive + bad-ROM atomic rollback.
    const activeGbcAdapter = switcher.getState().adapter;
    const beforeGbcDigest = frameDigest(activeGbcAdapter.getFrame());
    const gbEnvelope = saveStore.get("gb", primaries.gb.sysDesc.profileId, primaries.gb.fixture.sha256);
    assert.ok(gbEnvelope, "expected stored GB save envelope");
    const crossRestore = activeGbcAdapter.restore(gbEnvelope);
    assert.equal(crossRestore.ok, false, "GBC adapter MUST reject GB save envelope");
    assert.equal(frameDigest(activeGbcAdapter.getFrame()), beforeGbcDigest);

    const badSwitch = switcher.switchTo({
      systemId: "wasm4",
      cartridgeId: primaries.wasm4.entry.cartridgeId,
      romBytes: new Uint8Array([0x00, 0x01, 0x02, 0x03]),
    });
    assert.equal(badSwitch.ok, false);
    assert.equal(switcher.getState().system.systemId, "gbc");
    assert.equal(switcher.getState().adapter, activeGbcAdapter);
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), beforeGbcDigest);
    assert.equal(saveStore.size(), 9);

    // 4. Legacy v0 id.vm-save/v1 migration & future stateVersion non-destructive refusal.
    const legacyV0 = createSaveEnvelope({
      systemId: "wasm4",
      profileId: primaries.wasm4.sysDesc.profileId,
      cartId: primaries.wasm4.entry.cartridgeId,
      sha256: primaries.wasm4.fixture.sha256,
      stateVersion: 0,
      payload: { counter: 42 },
    });
    assert.equal(legacyV0.schema, SAVE_SCHEMA);
    const migrated = migrateSaveEnvelope(legacyV0, {
      currentVersion: 1,
      migrations: {
        0: (payload) => ({ ...payload, migratedFromV0: true }),
      },
    });
    assert.equal(migrated.ok, true, `legacy v0 save migration failed: ${migrated.reason}`);
    assert.equal(migrated.value.stateVersion, 1);
    assert.equal(migrated.value.payload.counter, 42);
    assert.equal(migrated.value.payload.migratedFromV0, true);
    assert.equal(legacyV0.stateVersion, 0, "migration must be pure and not mutate input envelope");

    const futureEnv = createSaveEnvelope({
      systemId: "wasm4",
      profileId: primaries.wasm4.sysDesc.profileId,
      cartId: primaries.wasm4.entry.cartridgeId,
      sha256: primaries.wasm4.fixture.sha256,
      stateVersion: 99,
      payload: { counter: 99 },
    });
    const futureRes = migrateSaveEnvelope(futureEnv, { currentVersion: 1, migrations: {} });
    assert.equal(futureRes.ok, false);
    assert.equal(futureRes.code, "future_state_version");

    assert.equal(switcher.ejectActive().ok, true);
  },
);

// ============================================================================
// Test 3: 8-Surface Declarations + id-caps + Registry + Notices + Cabinets + #21467
// ============================================================================

test(
  oracleName(
    "ORA-CONF-21467",
    "8-surface cross-contract join across 23 TOMLs, check_declarations.py, id-caps catalog.rs, 25-system registry, listings/profiles, notices, cabinets, and #21467 conformance",
  ),
  async () => {
    const root = getRepoRoot();
    const {
      assertDescriptorForSystem,
      defaultRegistry,
      validateSystemDescriptor,
    } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");
    const { platforms: listings } = await importRepoModule("pkgs/id-explorer/platforms/listings.mjs");
    const { profiles } = await importRepoModule("pkgs/id-explorer/platforms/profiles.mjs");
    const { CABINET_INDEX, CABINET_REGISTRY } = await importRepoModule(
      "pkgs/id-explorer/super/cabinet-registry.mjs",
    );
    const { cabinetURL, isReplayCapable } = await importRepoModule(
      "pkgs/id-explorer/super/cabinet.mjs",
    );
    const { selectGames } = await importRepoModule("pkgs/id-explorer/super/curation.mjs");

    // 1. Run check_declarations.py (isolated -I -B).
    const declRes = runPythonIsolated([
      repoPath("pkgs/id/platforms/fantasy-console/check_declarations.py"),
    ]);
    assert.equal(
      declRes.status,
      0,
      `check_declarations.py failed (exit ${declRes.status}):\n${declRes.stdout}\n${declRes.stderr}`,
    );
    assert.match(declRes.stdout, /CHECK_OK/);

    // 2. Parse all 23 TOMLs and cross-check every capability against id-caps catalog.rs.
    const parseScript = [
      "import json, pathlib, re, sys, tomllib",
      "root = pathlib.Path(sys.argv[1])",
      "toml_dir = root / 'pkgs/id/platforms/fantasy-console'",
      "cat_text = (root / 'pkgs/id/crates/id-caps/src/world_caps/catalog.rs').read_text('utf-8')",
      "registered = set(re.findall(r'\"([^\"]+)\"\\s*=>\\s*\\{', cat_text))",
      "tomls = {}",
      "missing_caps = {}",
      "for p in sorted(toml_dir.glob('*.toml')):",
      "    if p.name == 'minimal-profile.toml': continue",
      "    data = tomllib.loads(p.read_text('utf-8'))",
      "    tomls[p.stem] = data",
      "    caps = list(data.get('capabilities', {}).get('required', [])) + list(data.get('capabilities', {}).get('optional', []))",
      "    unreg = sorted(set(c for c in caps if c not in registered))",
      "    if unreg: missing_caps[p.stem] = unreg",
      "print(json.dumps({'stems': sorted(tomls.keys()), 'tomls': tomls, 'missing_caps': missing_caps}, sort_keys=True))",
    ].join("\n");
    const parsedRes = runPythonIsolated(["-c", parseScript, root]);
    assert.equal(parsedRes.status, 0, `TOML + catalog.rs parse failed: ${parsedRes.stderr}`);
    const parsed = JSON.parse(parsedRes.stdout);
    assert.deepEqual(parsed.stems, [...EXPECTED_23_TOML_STEMS]);
    assert.deepEqual(parsed.missing_caps, {});

    // 3. Cross-join all 25 defaultRegistry systems <-> 23 TOMLs <-> cabinets <-> notices.
    assert.equal(defaultRegistry.listByRuntimeKind("cartridge-machine").length, 25);
    assert.equal(defaultRegistry.listByRuntimeKind("id-roc-platform").length, 0);
    assert.equal(defaultRegistry.listByRuntimeKind("fixture-subset").length, 0);
    assert.equal(CABINET_REGISTRY[51], "chip8");

    const unifiedNoticesPath = repoPath("pkgs/id-explorer/platforms/notices/THIRD_PARTY_NOTICES.md");
    const licRes = runPythonIsolated([
      repoPath("pkgs/id/scripts/check_licenses.py"),
      "--check",
      "--notices-dir",
      repoPath("pkgs/id-explorer/platforms/notices"),
      "--output",
      unifiedNoticesPath,
    ]);
    assert.equal(licRes.status, 0, `check_licenses.py failed: ${licRes.stderr}`);
    const unifiedMd = readFileSync(unifiedNoticesPath, "utf8");
    const spdxLines = unifiedMd
      .split("\n")
      .filter((line) => /^\s*-\s*\*\*SPDX:\*\*/i.test(line));
    assert.ok(spdxLines.length >= 17, `expected >=17 structured SPDX lines in THIRD_PARTY_NOTICES.md, found ${spdxLines.length}`);
    for (const line of spdxLines) {
      const value = line.replace(/^\s*-\s*\*\*SPDX:\*\*\s*/i, "");
      assert.equal(FORBIDDEN_LIC_RE.test(value), false, `disallowed SPDX in THIRD_PARTY_NOTICES.md: ${line}`);
    }

    const origin = "https://developing.today";
    const syntheticCatalog = [];
    for (const systemId of ALL_SYSTEM_IDS) {
      const desc = defaultRegistry.get(systemId);
      assert.ok(desc, `defaultRegistry missing '${systemId}'`);
      assert.equal(desc.runtimeKind, "cartridge-machine");
      assert.equal(desc.rocAppPlatform, false);
      assert.equal(desc.rocPlatformConformance, undefined);
      assert.notEqual(desc.compatibility.tier, "id-roc-catalog");

      const tomlStem = path.basename(desc.declarationPath, ".toml");
      const toml = parsed.tomls[tomlStem];
      assert.ok(toml, `${systemId}: declarationPath '${desc.declarationPath}' missing from 23 TOMLs`);
      assert.equal(toml.kind, "cartridge-machine", `${tomlStem}.toml kind must be cartridge-machine`);
      assert.equal(toml.roc_app_platform, false, `${tomlStem}.toml roc_app_platform must be false`);
      assert.equal("conformance" in toml, false, `${tomlStem}.toml must not carry [conformance]`);
      assert.equal(toml.compatibility?.tier, desc.compatibility.tier);
      if (CHIP8_FAMILY_SYSTEMS.includes(systemId)) {
        assert.equal(toml.compatibility?.upstream_name, "CHIP-8");
      } else {
        assert.equal(toml.compatibility?.upstream_name, desc.compatibility.upstreamName);
      }
      if (["pyxel", "liko12", "lowres-nx"].includes(tomlStem)) {
        assert.equal(toml.components?.cartridge?.fixed_bytecode_vm, false);
      }

      // Cabinet registry + cabinetURL + replay exclusion.
      assert.ok(systemId in CABINET_INDEX, `CABINET_INDEX missing '${systemId}'`);
      const url = cabinetURL({ id: systemId, launch: desc.cabinetRoute }, origin);
      assert.ok(url instanceof URL);
      assert.equal(url.pathname, `/try/system/${systemId}/`);
      assert.equal(url.searchParams.get("cabinet"), "1");
      assert.equal(url.searchParams.get("return"), "super");
      assert.equal(isReplayCapable({ id: systemId, kind: "cartridge-machine", hasReplayOverlay: true }), false);

      // Notice JSON + unified THIRD_PARTY_NOTICES.md + zero false platform claim.
      const { notice } = loadAndCheckSystemNotice(root, systemId);
      assert.ok(unifiedMd.includes(notice.component), `THIRD_PARTY_NOTICES.md missing '${notice.component}'`);
      assert.notEqual(notice.rocAppPlatform, true, `${systemId} notice must not claim rocAppPlatform:true`);
      assert.notEqual(notice.runtimeKind, "id-roc-platform");

      syntheticCatalog.push({
        id: systemId,
        namespace: "id",
        kind: "cartridge-machine",
        runtimeKind: "cartridge-machine",
        rocAppPlatform: false,
        launch: desc.cabinetRoute,
      });
    }

    // 4. listings.mjs & profiles.mjs cross-join against defaultRegistry & super/curation.mjs.
    const profileById = new Map(profiles.map((p) => [p.id, p]));
    const platformListings = listings.filter((x) => x.kind === "platform");
    const machineListings = listings.filter((x) => x.kind === "cartridge-machine");
    assert.deepEqual(platformListings.map((x) => x.id).sort(), [...EXPECTED_8_PROFILE_PLATFORMS]);
    assert.deepEqual(machineListings.map((x) => x.id).sort(), [...EXPECTED_2_CARTRIDGE_PREVIEWS]);

    const machineRoutes = new Set(ALL_SYSTEM_IDS.map((id) => `/try/system/${id}/`));
    for (const plat of platformListings) {
      assert.equal(ALL_SYSTEM_IDS.includes(plat.id), false);
      assert.equal(machineRoutes.has(plat.consoleRoute), false);
      assert.equal(profileById.get(plat.id)?.rocAppPlatform, true);
    }
    for (const machine of machineListings) {
      const prof = profileById.get(machine.id);
      assert.ok(prof && machineRoutes.has(prof.consoleRoute), `machine '${machine.id}' consoleRoute invalid`);
      const sysId = prof.consoleRoute.replace(/^\/try\/system\/|\/$/g, "");
      const regSys = defaultRegistry.get(sysId);
      assert.ok(regSys, `consoleRoute '${prof.consoleRoute}' does not match defaultRegistry`);
      assert.equal(regSys.rocAppPlatform, false);
      assert.equal(prof.rocAppPlatform, false);
    }
    assert.deepEqual(
      selectGames([...syntheticCatalog, ...listings]),
      [],
      "super/curation.mjs selectGames must exclude all 25 cartridge machines and all listings.mjs non-apps",
    );

    // 5. #21467 conformance kit + platform_conformance_shortfall.py alignment with promotion gate.
    for (const rel of [
      "pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs",
      "pkgs/id/crates/id-caps/src/conformance_kit.rs",
      "scripts/platform_conformance_shortfall.py",
    ]) {
      assert.equal(existsSync(repoPath(rel)), true, `missing #21467 conformance artifact: ${rel}`);
    }

    const shortfallScript = [
      "import json, sys",
      "sys.path.insert(0, sys.argv[1])",
      "import platform_conformance_shortfall as pcs",
      "conformant_suites = {s: {'status': 'pass', 'evidence': 'issue #21467 conformance report'} for s in pcs.SUITES}",
      "conformant_probes = {p: 'refused' for p in pcs.NEGATIVE_PROBES}",
      "machine_app = {'name': 'ordinary-roc-app', 'platform': 'wasm4', 'required': ['display.framebuffer', 'storage.state'], 'available': ['display.framebuffer', 'input.gamepad'], 'suites': {}}",
      "platform_app = {'name': 'ordinary-roc-app', 'platform': 'roc-world', 'required': ['display.framebuffer', 'storage.state'], 'available': ['display.framebuffer', 'storage.state'], 'suites': conformant_suites}",
      "rows = list(pcs.shortfall_rows([machine_app, platform_app]))",
      "print(json.dumps({'rows': rows, 'machine_conforms': pcs.conforms(machine_app['suites']), 'platform_conforms': pcs.conforms(conformant_suites), 'probe_findings_ok': list(pcs.probe_findings(conformant_probes)), 'probe_findings_missing': list(pcs.probe_findings({}))}))",
    ].join("\n");
    const shortfallRes = runPythonIsolated(["-c", shortfallScript, repoPath("scripts")]);
    assert.equal(shortfallRes.status, 0, `platform_conformance_shortfall probe failed: ${shortfallRes.stderr}`);
    const shortfallOut = JSON.parse(shortfallRes.stdout);
    assert.equal(shortfallOut.machine_conforms, false, "cartridge machine without #21467 evidence must NOT conform");
    assert.equal(shortfallOut.platform_conforms, true, "6-suite conformant platform must conform");
    assert.deepEqual(shortfallOut.probe_findings_ok, []);
    assert.equal(shortfallOut.probe_findings_missing.length, 2);

    const wasm4Row = shortfallOut.rows.find((r) => r.platform === "wasm4");
    const rocWorldRow = shortfallOut.rows.find((r) => r.platform === "roc-world");
    assert.ok(wasm4Row && rocWorldRow, "shortfall_rows must include both wasm4 and roc-world rows");
    assert.equal(wasm4Row.conforms, false);
    assert.ok(wasm4Row.missing_capabilities.includes("storage.state"));
    assert.equal(wasm4Row.suite_findings.length, 6);
    assert.equal(rocWorldRow.conforms, true);

    // JS promotion gate aligns: synthetic non-builtin platform passes, forged builtin cartridge machine fails.
    const wasm4 = defaultRegistry.get("wasm4");
    const forgedWasm4 = {
      ...wasm4,
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { ...wasm4.compatibility, tier: "id-roc-catalog" },
      rocPlatformConformance: {
        gate: "id-platform-conformance",
        issue: 21467,
        catalog: "id-core-v1",
        eligibleCount: 100,
        runnableCount: 80,
        exclusions: [{ reason: "desktop-only", count: 20 }],
        evidenceRef: "issue #21467 platform_conformance_kit report",
      },
    };
    assert.equal(validateSystemDescriptor(forgedWasm4).ok, true);
    assert.throws(
      () => assertDescriptorForSystem(forgedWasm4, "wasm4"),
      /cartridge-machine|built-in|promotion|cannot/i,
    );
  },
);

// ============================================================================
// Test 4: Benchmarks + Diagnostics + Adapters + Taxonomy Pairwise
// ============================================================================

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "pairwise adapters across all 3 compatibility tiers + run_vm_bench.mjs --adapter -> diagnostics-panel.mjs + system.mjs preserve identity & honest badges with zero PII/ROM leaks",
  ),
  async () => {
    const root = getRepoRoot();
    const { validateDiagnostics } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapter-contract.mjs",
    );
    const {
      buildDiagnosticSnapshot,
      renderDiagnosticsDom,
      renderDiagnosticsHtml,
      renderDiagnosticsText,
    } = await importRepoModule("pkgs/id-explorer/platforms/diagnostics-panel.mjs");
    const { formatRuntimeClassification } = await importRepoModule(
      "pkgs/id-explorer/system/system.mjs",
    );
    const { createChip8Adapter } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    );
    const { defaultRegistry } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");

    const chip8WasmBytes = getSharedChip8WebWasm(root);

    const tierCoverage = [
      ["chip8", "cartridge-runtime"],
      ["superchip", "cartridge-runtime"],
      ["xochip", "cartridge-runtime"],
      ["wasm4", "cartridge-runtime"],
      ["pyxel", "clean-room-subset"],
      ["liko12", "clean-room-subset"],
      ["lowres-nx", "clean-room-subset"],
      ["zmachine", "clean-room-subset"],
      ["nes", "homebrew-subset"],
      ["gb", "homebrew-subset"],
      ["gbc", "homebrew-subset"],
      ["gba", "homebrew-subset"],
    ];

    const syntheticDoc = {
      createElement(tag) {
        const el = {
          tag,
          attrs: {},
          children: [],
          textContent: "",
          setAttribute(k, v) {
            this.attrs[k] = String(v);
          },
          appendChild(child) {
            this.children.push(child);
            return child;
          },
        };
        Object.defineProperty(el, "innerHTML", {
          get() {
            throw new Error("renderDiagnosticsDom must NEVER read innerHTML");
          },
          set() {
            throw new Error("renderDiagnosticsDom must NEVER write innerHTML");
          },
        });
        return el;
      },
    };
    const collectDomText = (node) =>
      [node.textContent || "", ...(node.children || []).map(collectDomText)].join(" ");

    for (const [systemId, expectedTier] of tierCoverage) {
      let adapter;
      let descriptor;
      if (CHIP8_FAMILY_SYSTEMS.includes(systemId)) {
        const host = await createRealChip8WasmHost(chip8WasmBytes, { repoRoot: root, seed: 7n });
        const sys = defaultRegistry.get(systemId);
        adapter = createChip8Adapter({ descriptor: sys, profileId: sys.profileId, host });
        descriptor = adapter.describe();
      } else {
        const loaded = await loadSystemAdapter(root, systemId);
        adapter = loaded.adapter;
        descriptor = loaded.descriptor;
      }

      assert.equal(descriptor.runtimeKind, "cartridge-machine");
      assert.equal(descriptor.rocAppPlatform, false);
      assert.equal(descriptor.compatibility.tier, expectedTier);

      // Pair with system.mjs classification formatter (honest badge + single #21467 notice).
      const clsInfo = formatRuntimeClassification(descriptor);
      assert.equal(clsInfo.runtimeKind, "cartridge-machine");
      assert.equal(clsInfo.rocAppPlatform, false);
      assert.equal(clsInfo.tier, expectedTier);
      assert.match(clsInfo.badge, /^Cartridge Machine/);
      const noticeMatches = clsInfo.scope.match(/Not an ID\/Roc app platform \(promotion requires #21467 conformance\)\./g);
      assert.equal(noticeMatches?.length, 1, `${systemId}: expected exact single #21467 notice`);

      const fixtures = loadSystemFixtures(root, systemId);
      const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
      assert.ok(primary, `${systemId}: missing positive fixture`);

      assert.equal(
        adapter.load(primary.bytes, {
          cartId: primary.entry?.cartridgeId || `${systemId}/fx`,
          profileId: descriptor.profileId,
        }).ok,
        true,
      );
      if (CHIP8_FAMILY_SYSTEMS.includes(systemId)) {
        assert.equal(adapter.step().ok, true);
      } else {
        assert.equal(adapter.runFrame().ok, true);
      }

      const cleanDiag = adapter.getDiagnostics();
      const diagCheck = validateDiagnostics(cleanDiag);
      assert.equal(diagCheck.ok, true, `${systemId}: validateDiagnostics failed: ${diagCheck.errors?.join("; ")}`);

      const cleanSnap = buildDiagnosticSnapshot({
        ...cleanDiag,
        runtimeId: cleanDiag.runtimeId ?? descriptor.runtimeId,
        remotePhases: { state: "unknown" },
      });
      assert.equal(cleanSnap.systemId, descriptor.systemId);
      assert.equal(cleanSnap.profileId, descriptor.profileId);
      assert.equal(cleanSnap.runtimeId, cleanDiag.runtimeId ?? descriptor.runtimeId);
      assert.equal(cleanSnap.guestHash, cleanDiag.guestHash);
      assert.equal(cleanSnap.privacy.sanitized, true);
      assert.equal(cleanSnap.privacy.strippedCount, 0);
      assert.equal(cleanSnap.remotePhases.state, "unknown");
      assert.equal(cleanSnap.remotePhases.wallEqualsCpuClaimed, false);

      // Poison with PII/ROM/credential fields -> verify stripping while preserving machine identity.
      const secrets = [
        `CANARY_ROM_${systemId}_001`,
        `CANARY_TRANSCRIPT_${systemId}_002`,
        `CANARY_SAVE_${systemId}_003`,
        `CANARY_APIKEY_${systemId}_004`,
        `CANARY_USER_${systemId}_005`,
        `CANARY_EMAIL_${systemId}@invalid.test`,
      ];
      const poisoned = {
        ...cleanDiag,
        runtimeId: cleanDiag.runtimeId ?? descriptor.runtimeId,
        remotePhases: { state: "unknown" },
        romBytes: secrets[0],
        inputTranscript: secrets[1],
        savePayload: secrets[2],
        apiKey: secrets[3],
        username: secrets[4],
        email: secrets[5],
      };
      assert.equal(validateDiagnostics(poisoned).ok, false);
      const sanitizedSnap = buildDiagnosticSnapshot(poisoned);
      assert.equal(sanitizedSnap.privacy.sanitized, true);
      assert.ok(sanitizedSnap.privacy.strippedCount >= 6);
      assert.equal(sanitizedSnap.systemId, descriptor.systemId);
      assert.equal(sanitizedSnap.profileId, descriptor.profileId);
      assert.equal(sanitizedSnap.guestHash, cleanDiag.guestHash);

      const text = renderDiagnosticsText(sanitizedSnap);
      const html = renderDiagnosticsHtml(sanitizedSnap);
      const domText = collectDomText(renderDiagnosticsDom(sanitizedSnap, syntheticDoc));
      assert.match(text, new RegExp(`System / Profile: ${descriptor.systemId} / ${descriptor.profileId}`));
      assert.match(text, /Remote State: unknown/);
      for (const secret of secrets) {
        assert.equal(text.includes(secret), false, `${systemId}: canary leaked in text`);
        assert.equal(html.includes(secret), false, `${systemId}: canary leaked in HTML`);
        assert.equal(domText.includes(secret), false, `${systemId}: canary leaked in DOM`);
      }

      adapter.eject();
    }

    // Exercise run_vm_bench.mjs --adapter on M5-A + M6 adapters and feed results into diagnostics-panel.
    const benchAdapters = [
      "pkgs/id-explorer/platforms/adapters/pyxel.mjs",
      "pkgs/id-explorer/platforms/adapters/liko12.mjs",
      "pkgs/id-explorer/platforms/adapters/lowres-nx.mjs",
      "pkgs/id-explorer/platforms/adapters/nes.mjs",
      "pkgs/id-explorer/platforms/adapters/gb.mjs",
      "pkgs/id-explorer/platforms/adapters/gba.mjs",
    ];
    for (const rel of benchAdapters) {
      const res = runCli(process.execPath, [
        repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs"),
        "--adapter",
        repoPath(rel),
        "--frames",
        "35",
        "--reps",
        "2",
      ]);
      assert.equal(res.status, 0, `run_vm_bench.mjs --adapter ${rel} failed: ${res.stderr}`);
      const suite = JSON.parse(res.stdout);
      const r = suite.results[0];
      assert.equal(r.status, "ok");
      assert.equal(r.workload.ticksSkipped, 0);
      assert.equal(r.remotePhases.state, "unknown");
      assert.equal(r.remotePhases.wallEqualsCpuClaimed, false);

      const benchCanary = `BENCH_SECRET_${r.workload.systemId}_999`;
      const snap = buildDiagnosticSnapshot({
        buildId: r.target.buildId,
        runtimeId: r.target.tier,
        runtimeVersion: r.target.runtimeVersion,
        systemId: r.workload.systemId,
        profileId: r.workload.profileId,
        guestHash: r.target.guestHash,
        budgetClass: r.budget.budgetClass,
        targetFrameMs: r.budget.targetFrameMs,
        frameMs: r.timings.warmFrameP95Ms,
        guestMs: r.timings.guestMs,
        abiMs: r.timings.abiMs,
        renderMs: r.timings.renderMs,
        remotePhases: r.remotePhases,
        romBytes: benchCanary,
        apiKey: benchCanary,
        inputTranscript: benchCanary,
        savePayload: benchCanary,
        username: benchCanary,
      });
      assert.equal(snap.systemId, r.workload.systemId);
      assert.equal(snap.profileId, r.workload.profileId);
      assert.equal(snap.guestHash, r.target.guestHash);
      assert.ok(snap.privacy.strippedCount >= 5);
      assert.equal(renderDiagnosticsText(snap).includes(benchCanary), false);
    }
  },
);

// ============================================================================
// Test 5: Browser Search/Filter UX + Cross-Surface Navigation Pairwise (Chromium)
// ============================================================================

test(
  oracleName(
    "ORA-UI-BROWSER",
    "headless Chromium Playwright verifies interactive /try/store/ search/filter/combobox UX, badge honesty, and cross-surface navigation across /try/store/, /try/platforms/, /try/system/<id>/, and /try/super/",
  ),
  async () => {
    const root = getRepoRoot();
    const ac = new AbortController();
    ACTIVE_ABORT_CONTROLLERS.add(ac);

    let server = null;
    let browser = null;
    let context = null;
    let page = null;

    const cleanup = async () => {
      if (page) {
        const p = page;
        page = null;
        await p.close().catch(() => {});
      }
      if (context) {
        const c = context;
        context = null;
        await c.close().catch(() => {});
      }
      if (browser) {
        const b = browser;
        browser = null;
        await b.close().catch(() => {});
      }
      if (server) {
        const s = server;
        server = null;
        await s.close().catch(() => {});
      }
    };
    ACTIVE_ASYNC_CLEANUPS.add(cleanup);

    try {
      const launchpadWasmBytes = await resolveOrBuildLaunchpadWasm(root, ac.signal);
      const chip8WasmBytes = getSharedChip8WebWasm(root);
      server = await startUnifiedExplorerServer(root, launchpadWasmBytes, chip8WasmBytes);

      const launched = await launchHeadlessChrome({
        handleSIGTERM: false,
        handleSIGINT: false,
        handleSIGHUP: false,
      });
      browser = launched.browser;
      context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
      page = await context.newPage();

      const pageErrors = [];
      const consoleErrors = [];
      page.on("pageerror", (err) => pageErrors.push(err instanceof Error ? err.message : String(err)));
      page.on("console", (msg) => {
        if (msg.type() === "error") consoleErrors.push(`${msg.text()} at ${msg.location().url}`);
      });

      const visibleCardIds = () =>
        page.$$eval("#cards button[data-id]", (els) => els.map((e) => e.dataset.id));
      const readSpacedDomText = (selector) =>
        page.$eval(selector, (el) => {
          const parts = [];
          const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
          let node;
          while ((node = walker.nextNode())) {
            const t = node.nodeValue?.trim();
            if (t) parts.push(t);
          }
          return parts.join(" ");
        });

      // ------------------------------------------------------------------
      // 1. /try/store/ Interactive Search Combobox, Filters & Badge Honesty
      // ------------------------------------------------------------------
      await page.goto(`${server.origin}/try/store/`, { waitUntil: "domcontentloaded", timeout: 30000 });
      await page.waitForSelector("#cards button[data-id]", { timeout: 20000 });

      // Multi-token query "roc platform" in combobox: genuine platforms present, 0 machines / 0 fixtures.
      await page.click("#search");
      await page.fill("#search", "roc platform");
      await page.waitForFunction(
        () => document.querySelector("#search")?.getAttribute("aria-expanded") === "true",
        null,
        { timeout: 10000 },
      );
      await page.waitForSelector('#search-listbox [role="option"]', { timeout: 10000 });

      const rocPlatformCards = await visibleCardIds();
      for (const expectedPlat of ["roc-world", "roc-html", "roc-stdio", "web-wasm"]) {
        assert.ok(
          rocPlatformCards.includes(expectedPlat),
          `/try/store/ 'roc platform' missing genuine platform '${expectedPlat}'`,
        );
      }
      for (const excluded of [...EXPECTED_2_CARTRIDGE_PREVIEWS, ...EXPECTED_5_FIXTURE_SUBSETS]) {
        assert.equal(
          rocPlatformCards.includes(excluded),
          false,
          `/try/store/ 'roc platform' leaked non-platform '${excluded}'`,
        );
      }

      // Verify combobox UX-T3-1 resolvedCategory meta honesty in live Chromium DOM for roc-world.
      await page.fill("#search", "roc world");
      await page.waitForFunction(
        () =>
          [...document.querySelectorAll("#search-listbox .search-option-title")].some(
            (el) => el.textContent?.trim() === "Plaza World",
          ),
        null,
        { timeout: 10000 },
      );
      const rocWorldMeta = await page.evaluate(() => {
        const opts = [...document.querySelectorAll("#search-listbox .search-option-app")];
        const match = opts.find(
          (o) => o.querySelector(".search-option-title")?.textContent?.trim() === "Plaza World",
        );
        return match?.querySelector(".search-option-meta")?.textContent?.trim() ?? null;
      });
      assert.equal(
        rocWorldMeta,
        "Platforms",
        `expected 'Platforms' combobox meta for Plaza World, got '${rocWorldMeta}'`,
      );

      // Escape dismisses combobox listbox cleanly.
      await page.keyboard.press("Escape");
      await page.waitForFunction(
        () =>
          document.querySelector("#search")?.getAttribute("aria-expanded") === "false" &&
          document.querySelector("#search-listbox")?.hidden === true,
        null,
        { timeout: 10000 },
      );

      // Multi-token query "cartridge machine": strictly ["chip-8", "wasm-4"] + honest combobox meta.
      await page.click("#search");
      await page.fill("#search", "cartridge machine");
      await page.waitForFunction(
        () => {
          const ids = [...document.querySelectorAll("#cards button[data-id]")]
            .map((e) => e.dataset.id)
            .sort();
          return ids.length === 2 && ids[0] === "chip-8" && ids[1] === "wasm-4";
        },
        null,
        { timeout: 10000 },
      );

      const machineComboMetas = await page.evaluate(() =>
        [...document.querySelectorAll("#search-listbox .search-option-app")].map((o) => ({
          title: o.querySelector(".search-option-title")?.textContent?.trim() || "",
          meta: o.querySelector(".search-option-meta")?.textContent?.trim() || "",
        })),
      );
      const chip8Meta = machineComboMetas.find((m) => m.title === "CHIP-8");
      const wasm4Meta = machineComboMetas.find((m) => m.title === "WASM-4");
      assert.equal(chip8Meta?.meta, "Cartridge machines · Programming");
      assert.equal(wasm4Meta?.meta, "Cartridge machines · Arcade");

      // Click Category: Cartridge machines filter option -> opens dialog#directory[open] filtered strictly to bucket.
      const catFilterOpt = page.locator("#search-listbox .search-option-filter", {
        hasText: "Category: Cartridge machines",
      });
      await catFilterOpt.waitFor({ state: "visible", timeout: 10000 });
      await catFilterOpt.click();
      await page.waitForSelector("dialog#directory[open]", { timeout: 10000 });
      assert.equal(await page.$eval("#directory-category", (el) => el.value), "Cartridge machines");
      const dirMachineIds = await page.$$eval("#directory-list button[data-id]", (els) =>
        els.map((e) => e.dataset.id).sort(),
      );
      assert.deepEqual(dirMachineIds, ["chip-8", "wasm-4"]);

      // Narrow directory modal via #directory-search ("wasm-4") -> strictly ["wasm-4"], then reset & close.
      await page.fill("#directory-search", "wasm-4");
      await page.waitForFunction(
        () => {
          const ids = [...document.querySelectorAll("#directory-list button[data-id]")].map(
            (e) => e.dataset.id,
          );
          return ids.length === 1 && ids[0] === "wasm-4";
        },
        null,
        { timeout: 10000 },
      );
      await page.click("#directory-reset");
      await page.click("#directory-close");
      await page.waitForFunction(() => !document.querySelector("dialog#directory")?.open, null, {
        timeout: 10000,
      });

      // Empty intersection recovery: #platform=@machine + [data-tab="platform"] -> 0 cards -> Clear filters -> 9 platforms.
      await page.selectOption("#platform", "@machine");
      await page.waitForFunction(
        () => {
          const ids = [...document.querySelectorAll("#cards button[data-id]")]
            .map((e) => e.dataset.id)
            .sort();
          return ids.length === 2 && ids[0] === "chip-8" && ids[1] === "wasm-4";
        },
        null,
        { timeout: 10000 },
      );
      await page.click('button[data-tab="platform"]');
      await page.waitForSelector("#clear-filters", { timeout: 10000 });
      assert.deepEqual(await visibleCardIds(), []);
      await page.click("#clear-filters");
      await page.waitForFunction(
        () => document.querySelectorAll("#cards button[data-id]").length === 9,
        null,
        { timeout: 10000 },
      );
      assert.deepEqual((await visibleCardIds()).sort(), [...EXPECTED_9_STORE_PLATFORMS]);

      // Select #platform=@example on [data-tab="all"] -> strictly 9 platforms; then switch to [data-tab="machine"].
      await page.click('button[data-tab="all"]');
      await page.selectOption("#platform", "@example");
      await page.waitForFunction(
        () => document.querySelectorAll("#cards button[data-id]").length === 9,
        null,
        { timeout: 10000 },
      );
      assert.deepEqual((await visibleCardIds()).sort(), [...EXPECTED_9_STORE_PLATFORMS]);
      await page.selectOption("#platform", "");

      await page.click('button[data-tab="machine"]');
      await page.waitForFunction(
        () => document.querySelectorAll("#cards button[data-id]").length === 2,
        null,
        { timeout: 10000 },
      );
      const machineCardSubtitles = await page.$$eval("#cards button[data-id]", (els) =>
        els.map((e) => ({
          id: e.dataset.id,
          subtitle: e.querySelector(".card-label small")?.textContent?.trim() || "",
        })),
      );
      for (const card of machineCardSubtitles) {
        assert.equal(card.subtitle, "Cartridge machine", `unexpected subtitle on '${card.id}'`);
      }
      const machineCardsText = await readSpacedDomText("#cards");
      assert.doesNotMatch(machineCardsText, /\b(?:browser platform|platform previews?)\b/i);

      // Click wasm-4 card -> verify #detail honest classification + click real link to /try/system/wasm4/.
      await page.click('#cards button[data-id="wasm-4"]');
      await page.waitForSelector('#detail a[href="/try/system/wasm4/"]', { timeout: 10000 });
      const wasm4DetailText = await readSpacedDomText("#detail");
      assert.match(wasm4DetailText, /Cartridge machine runtime/i);
      assert.match(wasm4DetailText, /#21467/);
      assert.doesNotMatch(wasm4DetailText, /\b(?:browser platform|platform previews?)\b/i);

      // ------------------------------------------------------------------
      // 2. Cross-Surface Click Navigation -> /try/system/wasm4/ -> Deep Link -> Switcher -> CHIP-8
      // ------------------------------------------------------------------
      await Promise.all([
        page.waitForURL("**/try/system/wasm4/", { timeout: 20000 }),
        page.click('#detail a[href="/try/system/wasm4/"]'),
      ]);
      await page.waitForSelector('body[data-state="ready"]', { timeout: 20000 });
      assert.match(await page.textContent("#system-heading"), /WASM-4/i);

      const wasm4ClsAttrs = await page.$eval("#runtime-classification", (el) => ({
        runtimeKind: el.dataset.runtimeKind,
        rocAppPlatform: el.dataset.rocAppPlatform,
        tier: el.dataset.compatibilityTier,
        badge: document.querySelector("#classification-badge")?.textContent?.trim() || "",
        scope: document.querySelector("#compatibility-scope")?.textContent?.trim() || "",
      }));
      assert.equal(wasm4ClsAttrs.runtimeKind, "cartridge-machine");
      assert.equal(wasm4ClsAttrs.rocAppPlatform, "false");
      assert.equal(wasm4ClsAttrs.tier, "cartridge-runtime");
      assert.match(wasm4ClsAttrs.badge, /^Cartridge Machine/);
      assert.match(wasm4ClsAttrs.scope, /Not an ID\/Roc app platform \(promotion requires #21467 conformance\)\./);
      const wasm4ClsText = await readSpacedDomText("#runtime-classification");
      assert.doesNotMatch(wasm4ClsText, /\b(?:browser platform|platform previews?)\b/i);

      const wasm4DiagText = await page.textContent(
        '#diagnostics-mount section[role="region"][aria-label="VM Performance Diagnostics"]',
      );
      assert.match(wasm4DiagText || "", /wasm4 \/ wasm4-v1/);
      assert.match(wasm4DiagText || "", /Remote State:\s*unknown|unknown/i);
      const wasm4NoticesText = await readSpacedDomText("#notices-mount section[data-notices-panel]");
      assert.ok(wasm4NoticesText.length > 20, "expected notices panel content on /try/system/wasm4/");
      assert.equal(FORBIDDEN_LIC_RE.test(wasm4NoticesText), false, "notices panel leaked NC/GPL");

      // Click Beacon cartridge deep link inside #cartridge-list -> URL updates cleanly with ?sha256=.
      const beaconLink = page.locator('#cartridge-list a.cart-link[href*="/try/system/wasm4/cart/beacon/"]').first();
      await beaconLink.waitFor({ state: "visible", timeout: 10000 });
      await beaconLink.click();
      await page.waitForFunction(
        () =>
          location.pathname === "/try/system/wasm4/cart/beacon/" &&
          location.search.includes("sha256=f5bfd2be3af8"),
        null,
        { timeout: 10000 },
      );
      assert.equal(await page.getAttribute("#console-status", "data-mode"), "supported");

      // Click console switcher to TIC-80 and NES.
      await page.click('nav[data-system-switcher] a[data-system-id="tic80"]');
      await page.waitForFunction(
        () =>
          location.pathname === "/try/system/tic80/" &&
          document.body.dataset.state === "ready" &&
          /TIC-80/i.test(document.querySelector("#system-heading")?.textContent || ""),
        null,
        { timeout: 15000 },
      );
      assert.equal(
        await page.$eval("#runtime-classification", (el) => el.dataset.compatibilityTier),
        "clean-room-subset",
      );

      await page.click('nav[data-system-switcher] a[data-system-id="nes"]');
      await page.waitForFunction(
        () =>
          location.pathname === "/try/system/nes/" &&
          document.body.dataset.state === "ready" &&
          /NES/i.test(document.querySelector("#system-heading")?.textContent || ""),
        null,
        { timeout: 15000 },
      );
      assert.equal(
        await page.$eval("#runtime-classification", (el) => el.dataset.compatibilityTier),
        "homebrew-subset",
      );

      // Direct deep-link to CHIP-8 base-smoke with real compiled chip8-web.wasm -> supported mode, 0 404s!
      await page.goto(`${server.origin}/try/system/chip8/cart/base-smoke/?sha256=96c546d1ecc5`, {
        waitUntil: "domcontentloaded",
        timeout: 30000,
      });
      await page.waitForSelector('body[data-state="ready"]', { timeout: 20000 });
      assert.equal(await page.getAttribute("#console-status", "data-mode"), "supported");
      assert.equal(
        await page.$eval("#runtime-classification", (el) => el.dataset.runtimeKind),
        "cartridge-machine",
      );
      assert.equal(
        await page.$eval("#runtime-classification", (el) => el.dataset.rocAppPlatform),
        "false",
      );
      await page.waitForSelector('#diagnostics-mount section[role="region"][aria-label="VM Performance Diagnostics"]', {
        timeout: 10000,
      });
      await page.waitForSelector("#notices-mount section[data-notices-panel]", { timeout: 10000 });

      // ------------------------------------------------------------------
      // 3. Cross-Surface /try/platforms/?id=roc-world vs rust-world vs wasm-4 -> click to /try/system/wasm4/
      // ------------------------------------------------------------------
      await page.goto(`${server.origin}/try/platforms/?id=roc-world`, {
        waitUntil: "domcontentloaded",
        timeout: 30000,
      });
      await page.waitForSelector('body[data-ready="roc-world"]', { timeout: 20000 });
      assert.equal(await page.$eval("#classification", (el) => el.dataset.runtimeKind), "id-roc-platform");
      assert.equal(await page.$eval("#classification", (el) => el.dataset.rocAppPlatform), "true");

      await page.goto(`${server.origin}/try/platforms/?id=rust-world`, {
        waitUntil: "domcontentloaded",
        timeout: 30000,
      });
      await page.waitForSelector('body[data-ready="rust-world"]', { timeout: 20000 });
      assert.equal(await page.$eval("#classification", (el) => el.dataset.runtimeKind), "fixture-subset");
      assert.equal(await page.$eval("#classification", (el) => el.dataset.rocAppPlatform), "false");
      assert.match((await page.textContent("#target")) || "", /Guest SDK preview/i);

      await page.goto(`${server.origin}/try/platforms/?id=wasm-4`, {
        waitUntil: "domcontentloaded",
        timeout: 30000,
      });
      await page.waitForSelector('body[data-ready="wasm-4"]', { timeout: 20000 });
      assert.equal(await page.$eval("#classification", (el) => el.dataset.runtimeKind), "cartridge-machine");
      assert.equal(await page.$eval("#classification", (el) => el.dataset.rocAppPlatform), "false");
      const wasm4PlatformClsText = await readSpacedDomText("#classification");
      assert.doesNotMatch(wasm4PlatformClsText, /\b(?:browser platform|platform previews?)\b/i);
      const wasm4PlatformMainText = await readSpacedDomText("#main-content");
      assert.doesNotMatch(wasm4PlatformMainText, /\b(?:browser platform|platform previews?)\b/i);
      await Promise.all([
        page.waitForURL("**/try/system/wasm4/", { timeout: 20000 }),
        page.click('#actions a[href="/try/system/wasm4/"]'),
      ]);
      await page.waitForSelector('body[data-state="ready"]', { timeout: 20000 });

      // ------------------------------------------------------------------
      // 4. Cross-Surface /try/super/ -> #menu -> Credits & Licenses + Zero Overflow
      // ------------------------------------------------------------------
      await page.goto(`${server.origin}/try/super/`, { waitUntil: "domcontentloaded", timeout: 30000 });
      await page.waitForSelector("canvas#world", { timeout: 20000 });
      await page.waitForSelector("header#hud", { timeout: 20000 });
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth > document.documentElement.clientWidth,
      );
      assert.equal(overflow, false, "/try/super/ must have zero horizontal overflow at 1280x800");

      await page.click("button#menu");
      await page.waitForSelector("dialog#panel[open]", { timeout: 10000 });
      await page.waitForSelector('dialog#panel a[href="/try/system/wasm4/"]', { timeout: 10000 });
      await page.waitForSelector('dialog#panel a[href="/try/store/"]', { timeout: 10000 });

      const creditsBtn = page.locator("dialog#panel button", { hasText: "Credits & Licenses" });
      await creditsBtn.waitFor({ state: "visible", timeout: 10000 });
      await creditsBtn.click();
      await page.waitForSelector("dialog#panel section[data-notices-panel]", { timeout: 10000 });
      const superNoticesText = await readSpacedDomText("dialog#panel section[data-notices-panel]");
      assert.match(superNoticesText, /CC0-1\.0|MIT/);
      assert.equal(FORBIDDEN_LIC_RE.test(superNoticesText), false, "/try/super/ credits leaked NC/GPL");

      // ------------------------------------------------------------------
      // 5. Strict Zero-Error Gate across ALL 4 Surfaces
      // ------------------------------------------------------------------
      assert.deepEqual(pageErrors, [], `Uncaught page errors across 4 surfaces:\n${pageErrors.join("\n")}`);
      assert.deepEqual(
        consoleErrors,
        [],
        `Unexpected console.error messages across 4 surfaces:\n${consoleErrors.join("\n")}\n404 paths: ${JSON.stringify(server.notFoundPaths)}`,
      );
    } finally {
      ACTIVE_ABORT_CONTROLLERS.delete(ac);
      ACTIVE_ASYNC_CLEANUPS.delete(cleanup);
      await cleanup();
    }
  },
);

// ============================================================================
// Test 6: Static & Unified Explorer HTTP Server Containment, Denylist & WS Close
// ============================================================================

function sendRawHttpRequest(port, rawRequest) {
  return new Promise((resolve, reject) => {
    const socket = net.createConnection({ host: "127.0.0.1", port });
    const chunks = [];
    const timer = setTimeout(() => {
      socket.destroy();
      reject(new Error(`raw HTTP request timed out after 5000ms: ${rawRequest.split("\r\n")[0]}`));
    }, 5000);
    socket.on("connect", () => {
      socket.write(rawRequest);
    });
    socket.on("data", (chunk) => chunks.push(chunk));
    socket.on("error", (err) => {
      clearTimeout(timer);
      reject(err);
    });
    socket.on("end", () => {
      clearTimeout(timer);
      const raw = Buffer.concat(chunks).toString("utf8");
      const firstLine = raw.split("\r\n")[0] || "";
      const match = /^HTTP\/\d+\.\d+\s+(\d{3})/.exec(firstLine);
      resolve({ status: match ? Number(match[1]) : 0, raw });
    });
  });
}

test(
  oracleName(
    "ORA-E2E-PIPELINE",
    "startStaticExplorerServer and startUnifiedExplorerServer enforce strict symlink containment, server/deploy denylist, malformed/backslash 400s, semantic 405, and RFC 6455 Close teardown",
  ),
  async () => {
    const realRepoRoot = realpathSync(getRepoRoot());
    const overlayRoot = makeTrackedTmpDir("e2e-t3-server-sec-");
    const overlayExplorer = path.join(overlayRoot, "pkgs", "id-explorer");
    const overlayBuiltTry = path.join(overlayExplorer, "built", "try");
    let staticServer = null;
    let unifiedServer = null;
    const cleanup = async () => {
      if (staticServer) {
        const s = staticServer;
        staticServer = null;
        await s.close().catch(() => {});
      }
      if (unifiedServer) {
        const u = unifiedServer;
        unifiedServer = null;
        await u.close().catch(() => {});
      }
      removeTrackedTmpDir(overlayRoot);
    };
    ACTIVE_ASYNC_CLEANUPS.add(cleanup);

    try {
      mkdirSync(overlayBuiltTry, { recursive: true });
      mkdirSync(path.join(overlayExplorer, "src"), { recursive: true });
      const localBlockedSecret = path.join(overlayExplorer, "src", "local-secret.mjs");
      writeFileSync(localBlockedSecret, "export const secret = 'BLOCKED_LOCAL_SRC';\n", "utf8");
      const realSrcStore = path.join(realRepoRoot, "pkgs", "id-explorer", "src", "store.mjs");
      if (existsSync(realSrcStore)) {
        symlinkSync(realSrcStore, path.join(overlayExplorer, "src", "store.mjs"));
      }
      // Symlink legitimate directories needed to verify normal 200/308 serving & realpath denylist.
      for (const entry of [
        "store",
        "super",
        "platforms",
        "system",
        "player",
        "starter",
        "haven",
        "test",
        "package.json",
        "wrangler.jsonc",
        "wrangler.launchpad.jsonc",
        "deploy.mjs",
        "Dockerfile",
      ]) {
        const src = path.join(realRepoRoot, "pkgs", "id-explorer", entry);
        if (existsSync(src)) {
          symlinkSync(src, path.join(overlayExplorer, entry));
        }
      }
      // Symlink pkgs/id for unified server's virtualized runtime / SQLite catalog references.
      symlinkSync(path.join(realRepoRoot, "pkgs", "id"), path.join(overlayRoot, "pkgs", "id"));

      // Plant hostile symlinks inside BOTH overlay pkgs/id-explorer/ and built/try/ pointing
      // outside pkgs/id-explorer/ and into blocked server-only paths (both local-overlay and repo).
      const hostileTargets = [
        ["sym-dotgit.txt", path.join(realRepoRoot, ".git")],
        ["sym-agents.md", path.join(realRepoRoot, "AGENTS.md")],
        ["sym-cargo.toml", path.join(realRepoRoot, "pkgs", "id", "Cargo.toml")],
        ["sym-src-store.mjs", realSrcStore],
        ["sym-local-src.mjs", localBlockedSecret],
        ["sym-super-world.mjs", path.join(realRepoRoot, "pkgs", "id-explorer", "super", "world.mjs")],
        ["sym-etc-passwd.txt", "/etc/passwd"],
      ];
      for (const [name, target] of hostileTargets) {
        if (!existsSync(target)) continue;
        symlinkSync(target, path.join(overlayExplorer, name));
        symlinkSync(target, path.join(overlayBuiltTry, `built-${name}`));
      }

      const minimalWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
      staticServer = await startStaticExplorerServer(overlayRoot);
      unifiedServer = await startUnifiedExplorerServer(overlayRoot, minimalWasm, minimalWasm);

      const servers = [
        ["startStaticExplorerServer", staticServer.port],
        ["startUnifiedExplorerServer", unifiedServer.port],
      ];

      for (const [label, port] of servers) {
        // 1. Legitimate asset & redirect still work cleanly.
        const okAsset = await sendRawHttpRequest(
          port,
          "GET /try/store/search.mjs HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert.equal(okAsset.status, 200, `${label}: legitimate /try/store/search.mjs must return 200`);
        const okRedir = await sendRawHttpRequest(
          port,
          "GET /try/store HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert.equal(okRedir.status, 308, `${label}: /try/store must redirect with 308`);

        // 2. Hostile symlinks in pkgs/id-explorer/ and built/try/ MUST ALL return 403/404 (kills F4-A & M6).
        for (const [name, target] of hostileTargets) {
          if (!existsSync(target)) continue;
          const resDirect = await sendRawHttpRequest(
            port,
            `GET /try/${name} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n`,
          );
          assert.ok(
            resDirect.status === 403 || resDirect.status === 404,
            `${label}: symlink /try/${name} -> ${target} MUST be blocked (got ${resDirect.status})`,
          );

          const builtPaths =
            label === "startStaticExplorerServer"
              ? [`/try/built-${name}`]
              : [`/try/built/try/built-${name}`];
          for (const bp of builtPaths) {
            const resBuilt = await sendRawHttpRequest(
              port,
              `GET ${bp} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n`,
            );
            assert.ok(
              resBuilt.status === 403 || resBuilt.status === 404,
              `${label}: built/try symlink ${bp} -> ${target} MUST be blocked (got ${resBuilt.status})`,
            );
          }
        }

        // 3. Direct requests to server/deploy/config files MUST return 403/404 (kills F4-B).
        for (const blockedPath of [
          "/try/wrangler.jsonc",
          "/try/wrangler.launchpad.jsonc",
          "/try/deploy.mjs",
          "/try/Dockerfile",
          "/try/package.json",
          "/try/src/store.mjs",
          "/try/super/world.mjs",
          "/try/super//world.mjs",
        ]) {
          const res = await sendRawHttpRequest(
            port,
            `GET ${blockedPath} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n`,
          );
          assert.ok(
            res.status === 403 || res.status === 404,
            `${label}: blocked file ${blockedPath} MUST return 403/404 (got ${res.status})`,
          );
        }

        // 4. Literal backslash & malformed URI & encoded traversal MUST return 400 (kills F4-B & F4-C).
        for (const badPath of [
          "/try/store\\index.html",
          "/try/%ZZ",
          "/try/%2e%2e/package.json",
          "/try/store/index.html%00.png",
        ]) {
          const res = await sendRawHttpRequest(
            port,
            `GET ${badPath} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n`,
          );
          assert.equal(
            res.status,
            400,
            `${label}: malformed/backslash URL ${badPath} MUST return 400 (got ${res.status})`,
          );
        }
      }

      // 5. /try/store/api/semantic enforces GET/HEAD (200) and rejects POST (405).
      const semGet = await sendRawHttpRequest(
        unifiedServer.port,
        "GET /try/store/api/semantic?q=roc HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
      );
      assert.equal(semGet.status, 200);
      assert.ok(semGet.raw.includes('{"results":[]}'));

      const semPost = await sendRawHttpRequest(
        unifiedServer.port,
        "POST /try/store/api/semantic HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
      );
      assert.equal(semPost.status, 405, "/try/store/api/semantic must reject POST with 405");

      // 6. RFC 6455 Close frame teardown on /api/super/world cleans up openUpgradeSockets before server.close().
      await new Promise((resolve, reject) => {
        const sock = net.createConnection({ host: "127.0.0.1", port: unifiedServer.port });
        let buf = Buffer.alloc(0);
        let upgraded = false;
        let sawCloseFrame = false;
        const timer = setTimeout(() => {
          sock.destroy();
          reject(new Error("WS close frame probe timed out"));
        }, 5000);

        sock.on("connect", () => {
          sock.write(
            "GET /api/super/world HTTP/1.1\r\n" +
              "Host: 127.0.0.1\r\n" +
              "Upgrade: websocket\r\n" +
              "Connection: Upgrade\r\n" +
              "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n" +
              "Sec-WebSocket-Version: 13\r\n\r\n",
          );
        });
        sock.on("data", (chunk) => {
          buf = Buffer.concat([buf, chunk]);
          if (!upgraded) {
            const sepIdx = buf.indexOf("\r\n\r\n");
            if (sepIdx !== -1) {
              const headerText = buf.subarray(0, sepIdx).toString("utf8");
              assert.match(headerText, /^HTTP\/1\.1 101 Switching Protocols/);
              upgraded = true;
              buf = buf.subarray(sepIdx + 4);
              assert.equal(unifiedServer.getOpenUpgradeSocketCount(), 1);
              // Send RFC 6455 masked empty Close frame (FIN=1, opcode=0x8, MASK=1, len=0, 4-byte mask).
              sock.write(Buffer.from([0x88, 0x80, 0x11, 0x22, 0x33, 0x44]));
            }
          }
          if (upgraded && buf.length >= 2 && buf[0] === 0x88 && buf[1] === 0x00) {
            sawCloseFrame = true;
          }
        });
        sock.on("end", () => {
          clearTimeout(timer);
          try {
            assert.equal(upgraded, true, "expected 101 WebSocket upgrade");
            assert.equal(sawCloseFrame, true, "expected unmasked RFC 6455 Close frame reply [0x88, 0x00]");
            sock.end();
            resolve();
          } catch (err) {
            reject(err);
          }
        });
        sock.on("error", (err) => {
          clearTimeout(timer);
          reject(err);
        });
      });

      // Give close event a tick to settle and confirm zero lingering upgrade sockets BEFORE server.close().
      await new Promise((resolve) => setTimeout(resolve, 25));
      assert.equal(
        unifiedServer.getOpenUpgradeSocketCount(),
        0,
        "RFC 6455 Close frame must remove socket from openUpgradeSockets before server.close()",
      );
    } finally {
      ACTIVE_ASYNC_CLEANUPS.delete(cleanup);
      await cleanup();
    }
  },
);
