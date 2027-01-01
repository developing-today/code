// Shared opaque-box E2E test harness helpers (Epic #31813).
//
// Provides repo-root redirection (E2E_REPO_ROOT), safe subprocess CLI invocation,
// deterministic Mulberry32 PRNG for PBT, named oracle registry (testing doctrine),
// headless Chromium Playwright loader (Node -> Python driver fallback), and an
// ephemeral 127.0.0.1:0 static HTTP server for /try/* browser tests.

import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, realpathSync, statSync } from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DEFAULT_REPO_ROOT = path.resolve(HERE, "../../../../..");
const DEFAULT_PYTHON_PLAYWRIGHT_DRIVER =
  "/opt/pyenv/versions/3.12.16/lib/python3.12/site-packages/playwright/driver/package/index.mjs";

/**
 * Resolve target repository root (honors E2E_REPO_ROOT for isolated --repo-root runs).
 */
export function getRepoRoot() {
  if (process.env.E2E_REPO_ROOT && process.env.E2E_REPO_ROOT.trim().length > 0) {
    return path.resolve(process.env.E2E_REPO_ROOT);
  }
  return DEFAULT_REPO_ROOT;
}

/**
 * Join path segments relative to the active target repo root.
 */
export function repoPath(...segments) {
  return path.join(getRepoRoot(), ...segments);
}

/**
 * Dynamically import an ESM module from the active target repo root.
 * Ensures --repo-root genuinely redirects module imports to the target repository.
 */
export async function importRepoModule(relPath) {
  const fullPath = repoPath(relPath);
  if (!existsSync(fullPath)) {
    throw new Error(`Repo module not found: ${relPath} (resolved: ${fullPath})`);
  }
  return await import(pathToFileURL(fullPath).href);
}

/**
 * Compute lowercase 64-hex SHA-256 digest of a Uint8Array / Buffer / string.
 */
export function sha256HexBytes(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

/**
 * Run a CLI subprocess without shell interpolation.
 */
export function runCli(
  cmd,
  args = [],
  { cwd = getRepoRoot(), env = process.env, timeoutMs = 30000, input = undefined } = {},
) {
  const effectiveEnv = { PYTHONDONTWRITEBYTECODE: "1", ...env };
  const res = spawnSync(cmd, args, {
    cwd,
    env: effectiveEnv,
    timeout: timeoutMs,
    encoding: "utf8",
    input,
    maxBuffer: 16 * 1024 * 1024,
  });
  return {
    status: res.status,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
    signal: res.signal ?? null,
    error: res.error ?? null,
  };
}

/**
 * Run python3 in isolated, bytecode-free mode (`-I -B` + `PYTHONDONTWRITEBYTECODE=1`).
 */
export function runPythonIsolated(args = [], opts = {}) {
  const extraEnv = opts?.env ?? process.env;
  return runCli("python3", ["-I", "-B", ...args], {
    ...opts,
    env: { ...extraEnv, PYTHONDONTWRITEBYTECODE: "1" },
  });
}

/**
 * Deterministic Mulberry32 PRNG for reproducible property-based tests (PBT).
 */
export function createSeededRng(seed = 0x31813) {
  let state = seed >>> 0;
  function next() {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }
  next.int = (min, max) => {
    const lo = Math.ceil(min);
    const hi = Math.floor(max);
    return lo + Math.floor(next() * (hi - lo + 1));
  };
  next.pick = (items) => items[Math.floor(next() * items.length)];
  next.hex = (len) => {
    const chars = "0123456789abcdef";
    let out = "";
    for (let i = 0; i < len; i += 1) {
      out += chars[Math.floor(next() * 16)];
    }
    return out;
  };
  next.bytes = (len) => {
    const out = new Uint8Array(len);
    for (let i = 0; i < len; i += 1) {
      out[i] = Math.floor(next() * 256);
    }
    return out;
  };
  return next;
}

/**
 * Frozen registry of named oracles (doc/agents/testing-doctrine.md).
 * Every automated E2E test MUST reference a registered oracle via oracleName().
 */
export const ORACLE_REGISTRY = Object.freeze({
  "ORA-CLI-3352":
    "Operator script argument contract (#3352): strict CLI parsing, exit 2 before side effects",
  "ORA-CLI-ANTISKIP":
    "Fail-closed E2E runner contract: exit 0 iff total>0 and failed==skipped==todo==0; structured JSON report",
  "ORA-REG-CONTRACT1":
    "Contract #1 Shared System Registry (PROJECT.md): immutable validated descriptors across all 25 Epic #31813 systems",
  "ORA-REG-CAPS":
    "Capability catalogue consistency: fantasy-console/*.toml capabilities registered in id-caps catalog.rs with DefaultCeiling::Excluded",
  "ORA-MAN-CONTRACT2":
    "Contract #2 Cartridge Manifest (id.cartridge-manifest/v1): schema, calendar dates, deepLink prefix match, prototype safety",
  "ORA-SAV-CONTRACT4":
    "Contract #4 Save Envelope (id.vm-save/v1): key isolation, non-destructive refusal, pure step migration",
  "ORA-SWI-ATOMIC":
    "Console Switcher atomic transition & route sanitization contract: validate+load next before saving/ejecting active",
  "ORA-LIC-POLICY":
    "Authoritative commercial-safe license policy (#31678 C3 & #31691 C2): zero NC, zero GPL/LGPL/AGPL, MPL-2.0 source offer, unified THIRD_PARTY_NOTICES.md",
  "ORA-DEC-PLATFORMS":
    "Cartridge-machine TOML declarations gate: check_declarations.py, #23132 tic80/pyxel honesty, all 25 systems, minimal-profile, Game.roc purity",
  "ORA-CONF-21467":
    "Platform conformance & registry parity gates: #21467 shortfall, sync_cabinet_registry.py, app_roster.py, check_capability_catalogue.py",
  "ORA-PERF-31724":
    "Contract #5 Performance & Regression Gate (#31724): deterministic digests, vm-result-v1 schema, 60Hz/30Hz/turn budgets, >10% p95 gate, 3 physicalPending",
  "ORA-DIAG-PRIVACY":
    "Privacy-safe low-cardinality observability (#31724): 20 forbidden keys, literal 'unknown' remote phases, wallEqualsCpuClaimed=false, XSS escape, prod-lines cap",
  "ORA-CHIP8-31013":
    "CHIP-8 debugger UX (#31013): 4x4 COSMAC hex keypad, toolbar, validateChip8RomHex, formatChip8StateSummary",
  "ORA-CHIP8-31678":
    "CHIP-8 archive curation (#31678): 104-entry inventory (40/17/19/12/0/16), 76 CC0 ROMs, import_chip8_archive.py --verify",
  "ORA-CHIP8-31684":
    "CHIP-8 cartridge console (#31684): catalog browse/search/deep-link, profile selection, save isolation",
  "ORA-CHIP8-31680":
    "CHIP-8 multi-profile pure Roc VM (#31680): immutable chip8/superchip/xochip descriptors, 3 smoke fixtures, fail-closed host",
  "ORA-ADAPT-CONTRACT3":
    "Contract #3 Adapter Runtime contract: 18 required methods, standard createAdapter parity, compact typed getFrame(), bounded fuel, fail-closed validation",
  "ORA-ADAPT-FANTASY":
    "Fantasy Consoles & Interpreters (#31691, #31695-#31700, #31703, #31705-#31708): genuine execution, original fixtures, sandbox/fuel/license boundaries",
  "ORA-RETRO-HOMEBREW":
    "Retro Hardware Homebrew (#31719 NES, #31717 GB/GBC, #31718 GBA): Contract #3 cartridge-machine runtimes, original homebrew fixtures, firmware-free GBA + MPL-2.0 source offer",
  "ORA-CAB-SHELL":
    "Cabinet Shell & Registry integration (#31691, M7): frozen append-only cabinet-registry.mjs, chip8 @ index 51, cabinetURL, /try/system/ & diagnostics/credits UI",
  "ORA-UI-BROWSER":
    "Playwright headless Chromium UI oracle: desktop & mobile viewports, >=44px targets, zero overflow, zero page errors, ARIA landmarks",
  "ORA-E2E-PIPELINE":
    "Cross-feature pairwise & end-to-end user scenario oracle (Tiers 3 & 4)",
  "ORA-TAX-32083":
    "Machine vs ID/Roc app platform taxonomy (#32083): cartridge-machine / id-roc-platform / fixture-subset separation, #21467 conformance promotion gate, honest catalog/UI/doc labels, and preserved routes/IDs/saves",
});

/**
 * Format a test name with a verified oracle ID from ORACLE_REGISTRY.
 */
export function oracleName(id, description) {
  if (!Object.prototype.hasOwnProperty.call(ORACLE_REGISTRY, id)) {
    throw new Error(`Unknown oracle ID '${id}' (not registered in ORACLE_REGISTRY)`);
  }
  if (typeof description !== "string" || description.trim().length === 0) {
    throw new Error(`Oracle test description for '${id}' must be non-empty`);
  }
  return `[${id}] ${description}`;
}

/**
 * Load Playwright from Node without requiring npm install:
 * 1. PLAYWRIGHT_CORE env -> 2. playwright-core -> 3. playwright ->
 * 4. dynamic python3 Playwright driver -> 5. known pyenv driver path.
 */
export async function loadPlaywright() {
  const candidates = [];
  if (process.env.PLAYWRIGHT_CORE && process.env.PLAYWRIGHT_CORE.trim()) {
    const raw = process.env.PLAYWRIGHT_CORE.trim();
    candidates.push(existsSync(raw) ? pathToFileURL(path.resolve(raw)).href : raw);
  }
  candidates.push("playwright-core", "playwright");

  for (const spec of candidates) {
    try {
      const mod = await import(spec);
      if (mod?.chromium || mod?.default?.chromium) {
        return mod.chromium ? mod : mod.default;
      }
    } catch {
      // Try next candidate.
    }
  }

  let driverPath = DEFAULT_PYTHON_PLAYWRIGHT_DRIVER;
  try {
    const detected = execFileSync(
      "python3",
      [
        "-I",
        "-B",
        "-c",
        "import playwright, pathlib; print(pathlib.Path(playwright.__file__).parent / 'driver/package/index.mjs')",
      ],
      {
        encoding: "utf8",
        timeout: 5000,
        stdio: ["ignore", "pipe", "ignore"],
        env: { ...process.env, PYTHONDONTWRITEBYTECODE: "1" },
      },
    ).trim();
    if (detected && existsSync(detected)) {
      driverPath = detected;
    }
  } catch {
    // Fall through to default pyenv path.
  }

  if (!existsSync(driverPath)) {
    throw new Error(
      `Unable to locate Playwright (checked PLAYWRIGHT_CORE, playwright-core, playwright, python3 driver, and ${DEFAULT_PYTHON_PLAYWRIGHT_DRIVER})`,
    );
  }
  const mod = await import(pathToFileURL(driverPath).href);
  return mod.chromium ? mod : mod.default;
}

/**
 * Launch headless Chromium/Chrome cleanly with deterministic container-safe flags.
 */
export async function launchHeadlessChrome(launchOptions = {}) {
  const pw = await loadPlaywright();
  const chromeBin =
    process.env.CHROME_BIN ||
    (existsSync("/usr/bin/google-chrome") ? "/usr/bin/google-chrome" : undefined);
  const browser = await pw.chromium.launch({
    headless: true,
    ...(chromeBin ? { executablePath: chromeBin } : {}),
    args: ["--no-sandbox", "--disable-dev-shm-usage"],
    ...launchOptions,
  });
  return { pw, browser };
}

const MIME_TYPES = Object.freeze({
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

function isLexicallyWithin(baseDir, candidate) {
  const resolvedBase = path.resolve(baseDir);
  const resolvedCand = path.resolve(candidate);
  return resolvedCand === resolvedBase || resolvedCand.startsWith(resolvedBase + path.sep);
}

function isWithin(baseDir, candidate, fallbackAllowedRoot = null) {
  if (!isLexicallyWithin(baseDir, candidate)) return false;
  if (!existsSync(candidate)) return true;
  try {
    const realCand = realpathSync(candidate);
    const realBase = realpathSync(baseDir);
    if (isLexicallyWithin(realBase, realCand)) return true;
    // Allow isolated /tmp E2E repo overlays whose symlinks target files strictly within the
    // matching allowed subtree of the harness's own worktree (NEVER the entire repo root!).
    if (fallbackAllowedRoot && existsSync(fallbackAllowedRoot)) {
      const realFallback = realpathSync(fallbackAllowedRoot);
      if (isLexicallyWithin(realFallback, realCand)) return true;
    }
    return false;
  } catch {
    return false;
  }
}

function isRegularFile(filePath) {
  try {
    return statSync(filePath).isFile();
  } catch {
    return false;
  }
}

// build-starter.sh copies exactly these two files into the public src directory.
// Apply the same exact rule to the requested and resolved paths.
export function isPrivateExplorerSource(normalized) {
  return (
    normalized.toLowerCase().startsWith("src/") &&
    normalized !== "src/board-specs.mjs" &&
    normalized !== "src/vendored-cartridges.json"
  );
}

function isBlockedExplorerRelFile(relFile) {
  const normalized = path.posix.normalize(String(relFile || "").replace(/\/+/g, "/")).replace(/^\/+/, "");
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

function isBlockedExplorerRealPath(baseDir, candidate, fallbackAllowedRoot = null) {
  if (!existsSync(candidate)) return false;
  try {
    const realCand = realpathSync(candidate);
    const realBases = [realpathSync(baseDir)];
    if (fallbackAllowedRoot && existsSync(fallbackAllowedRoot)) {
      realBases.push(realpathSync(fallbackAllowedRoot));
    }
    const defaultExplorer = path.join(DEFAULT_REPO_ROOT, "pkgs", "id-explorer");
    if (existsSync(defaultExplorer)) {
      realBases.push(realpathSync(defaultExplorer));
    }
    for (const realBase of realBases) {
      if (isLexicallyWithin(realBase, realCand)) {
        const realRel = path.relative(realBase, realCand).split(path.sep).join("/");
        if (isBlockedExplorerRelFile(realRel)) return true;
      }
    }
    return false;
  } catch {
    return true;
  }
}

/**
 * Start a collision-free ephemeral 127.0.0.1:0 static HTTP server serving /try/*
 * from pkgs/id-explorer/ with virtualized roc-web-wasm runtime assets matching
 * pkgs/id-explorer/test/super-e2e/harness/clients.mjs.
 */
export async function startStaticExplorerServer(repoRoot = getRepoRoot()) {
  const root = path.resolve(repoRoot);
  const explorerRoot = path.join(root, "pkgs/id-explorer");
  const webRuntimeRoot = path.join(root, "pkgs/id/examples/roc-web-wasm/web");
  const builtTryRoot = path.join(explorerRoot, "built/try");

  const fallbackExplorerRoot = path.join(DEFAULT_REPO_ROOT, "pkgs", "id-explorer");
  const fallbackBuiltTryRoot = path.join(DEFAULT_REPO_ROOT, "pkgs", "id-explorer", "built", "try");
  const fallbackWebRuntimeRoot = path.join(
    DEFAULT_REPO_ROOT,
    "pkgs",
    "id",
    "examples",
    "roc-web-wasm",
    "web",
  );

  function resolveAsset(pathname) {
    if (!pathname.startsWith("/try/")) return null;
    const rawRel = pathname.slice("/try/".length);
    if (rawRel.includes("\0") || rawRel.includes("\\") || /(?:^|\/)\.\.(?:\/|$)/.test(rawRel)) {
      return { forbidden: true };
    }
    // Collapse repeated slashes and normalize before denylist enforcement so /try/super//world.mjs
    // and /try/super/./world.mjs cannot bypass blocked server-only file checks.
    const collapsedRel = rawRel.replace(/\/+/g, "/").replace(/^\/+/, "");
    const relWithIndex =
      collapsedRel === ""
        ? "index.html"
        : collapsedRel.endsWith("/")
          ? `${collapsedRel}index.html`
          : collapsedRel;
    const relFile = path.posix.normalize(relWithIndex).replace(/^\/+/, "");
    if (relFile === ".." || relFile.startsWith("../") || relFile.includes("/../")) {
      return { forbidden: true };
    }
    if (isBlockedExplorerRelFile(relFile)) {
      return null;
    }

    // 1. Prefer real built/try assets if staged.
    if (existsSync(builtTryRoot)) {
      const builtPath = path.resolve(builtTryRoot, relFile);
      if (
        isWithin(builtTryRoot, builtPath, fallbackBuiltTryRoot) &&
        !isBlockedExplorerRealPath(builtTryRoot, builtPath, fallbackBuiltTryRoot) &&
        isRegularFile(builtPath)
      ) {
        return { body: readFileSync(builtPath), ext: path.extname(builtPath) };
      }
    }

    // 2. Virtualized roc-web-wasm web assets when built/ is absent in source worktree.
    if (relFile === "runtime.mjs" || relFile === "store/runtime.mjs" || relFile === "player/runtime.mjs") {
      const p = path.join(webRuntimeRoot, "runtime.mjs");
      if (isWithin(webRuntimeRoot, p, fallbackWebRuntimeRoot) && isRegularFile(p)) {
        return { body: readFileSync(p), ext: ".mjs" };
      }
    }
    if (
      relFile === "player/renderer.mjs" ||
      relFile === "player/midway.mjs" ||
      relFile === "player/live-session.mjs" ||
      relFile === "player/run-replay.mjs" ||
      relFile === "player/styles.css"
    ) {
      const p = path.join(webRuntimeRoot, relFile.slice("player/".length));
      if (isWithin(webRuntimeRoot, p, fallbackWebRuntimeRoot) && isRegularFile(p)) {
        return { body: readFileSync(p), ext: path.extname(p) };
      }
    }
    if (relFile === "live/run-replay.mjs") {
      const p = path.join(webRuntimeRoot, "run-replay.mjs");
      if (isWithin(webRuntimeRoot, p, fallbackWebRuntimeRoot) && isRegularFile(p)) {
        return { body: readFileSync(p), ext: ".mjs" };
      }
    }
    if (relFile === "player/catalog.json") {
      const packagedPath = path.join(explorerRoot, "src/packaged.json");
      if (isWithin(explorerRoot, packagedPath, fallbackExplorerRoot) && isRegularFile(packagedPath)) {
        const raw = JSON.parse(readFileSync(packagedPath, "utf8"));
        return {
          body: Buffer.from(JSON.stringify(raw.filter((x) => !x.service))),
          ext: ".json",
        };
      }
    }

    // 3. Direct static file under pkgs/id-explorer/.
    const directPath = path.resolve(explorerRoot, relFile);
    if (
      isWithin(explorerRoot, directPath, fallbackExplorerRoot) &&
      !isBlockedExplorerRealPath(explorerRoot, directPath, fallbackExplorerRoot) &&
      isRegularFile(directPath)
    ) {
      return { body: readFileSync(directPath), ext: path.extname(directPath) };
    }

    // 4. Shared /try/system/index.html SPA fallback for /try/system/<id>/[cart/<slug>/]
    // ONLY when that shared shell exists on disk (preserves honest 404 until M7 creates it).
    const collapsedPathname = pathname.replace(/\/+/g, "/");
    if (/^\/try\/system\/[a-z0-9-]+(?:\/cart\/[a-z0-9-]+)?\/$/.test(collapsedPathname)) {
      if (existsSync(builtTryRoot)) {
        const builtSpa = path.resolve(builtTryRoot, "system/index.html");
        if (
          isWithin(builtTryRoot, builtSpa, fallbackBuiltTryRoot) &&
          !isBlockedExplorerRealPath(builtTryRoot, builtSpa, fallbackBuiltTryRoot) &&
          isRegularFile(builtSpa)
        ) {
          return { body: readFileSync(builtSpa), ext: ".html" };
        }
      }
      const directSpa = path.resolve(explorerRoot, "system/index.html");
      if (
        isWithin(explorerRoot, directSpa, fallbackExplorerRoot) &&
        !isBlockedExplorerRealPath(explorerRoot, directSpa, fallbackExplorerRoot) &&
        isRegularFile(directSpa)
      ) {
        return { body: readFileSync(directSpa), ext: ".html" };
      }
    }
    return null;
  }

  const server = http.createServer((req, res) => {
    try {
      const rawUrl = req.url || "/";
      if (/%2e|%2f|%5c|%00|\0|\\/i.test(rawUrl)) {
        res.writeHead(400, { "Content-Type": "text/plain; charset=utf-8" });
        res.end("Bad Request");
        return;
      }
      let parsed;
      let pathname;
      try {
        parsed = new URL(rawUrl, "http://127.0.0.1");
        pathname = decodeURIComponent(parsed.pathname);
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
        res.writeHead(308, { Location: `${pathname}/${parsed.search}` });
        res.end();
        return;
      }

      const asset = resolveAsset(pathname);
      if (asset?.forbidden) {
        res.writeHead(403, { "Content-Type": "text/plain; charset=utf-8" });
        res.end("Forbidden");
        return;
      }
      if (!asset) {
        res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
        res.end(`Not Found: ${pathname}`);
        return;
      }

      const contentType = MIME_TYPES[asset.ext.toLowerCase()] || "application/octet-stream";
      res.writeHead(200, {
        "Content-Type": contentType,
        "Cache-Control": "no-store",
      });
      res.end(asset.body);
    } catch (err) {
      res.writeHead(500, { "Content-Type": "text/plain; charset=utf-8" });
      res.end(err instanceof Error ? err.message : "Internal Server Error");
    }
  });

  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const addr = server.address();
  const port = typeof addr === "object" && addr ? addr.port : 0;
  const origin = `http://127.0.0.1:${port}`;

  return {
    server,
    port,
    origin,
    async close() {
      server.closeAllConnections?.();
      await new Promise((resolve) => server.close(() => resolve()));
    },
  };
}
