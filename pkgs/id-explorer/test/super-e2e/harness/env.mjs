import { execFileSync } from "node:child_process";
import { accessSync, constants, existsSync, readdirSync, statSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
export const SUPER_E2E_ROOT = resolve(HERE, "..");
export const ID_EXPLORER_ROOT = resolve(SUPER_E2E_ROOT, "../..");
export const REPO_ROOT = resolve(ID_EXPLORER_ROOT, "../..");

export const VALID_MILESTONES = Object.freeze(["m1", "m2", "m3", "m4", "m5"]);
export const VALID_TIERS = Object.freeze([1, 2, 3, 4, "live-smoke"]);
export const VALID_TARGETS = Object.freeze(["local", "miniflare", "live"]);
export const VALID_BROWSERS = Object.freeze(["chromium", "firefox", "webkit"]);

export const DEFAULT_LIVE_URL = "https://id-launchpad.developing-today.workers.dev";
export const DEFAULT_EXPLORER_URL = "https://id-explorer.developing-today.workers.dev";
export const DEFAULT_SEED = 20261218;
export const PYTHON_PLAYWRIGHT_DRIVER =
  "/opt/pyenv/versions/3.12.16/lib/python3.12/site-packages/playwright/driver/package/index.mjs";

function makeMissingArtifactError(message, cause) {
  const err = new Error(message, cause ? { cause } : undefined);
  err.name = "MissingArtifactError";
  return err;
}

export function normalizeMilestones(raw) {
  if (raw === undefined || raw === null || raw === "") {
    return [...VALID_MILESTONES];
  }
  const str = String(raw);
  if (str.trim() === "") {
    throw new Error("Invalid milestone: value cannot be whitespace-only");
  }
  const items = str.split(",").map((s) => s.trim().toLowerCase());
  let hasAll = false;
  const out = [];
  for (const item of items) {
    if (item === "") {
      throw new Error(`Invalid empty milestone entry in '${raw}'`);
    }
    if (item === "all") {
      hasAll = true;
      continue;
    }
    if (!VALID_MILESTONES.includes(item)) {
      throw new Error(`Invalid milestone '${item}': expected one of ${VALID_MILESTONES.join(",")} or all`);
    }
    if (!out.includes(item)) out.push(item);
  }
  return hasAll ? [...VALID_MILESTONES] : out;
}

export function normalizeTiers(raw) {
  if (raw === undefined || raw === null || raw === "") {
    return [...VALID_TIERS];
  }
  const str = String(raw);
  if (str.trim() === "") {
    throw new Error("Invalid tier: value cannot be whitespace-only");
  }
  const items = str.split(",").map((s) => s.trim().toLowerCase());
  let hasAll = false;
  const out = [];
  for (const item of items) {
    if (item === "") {
      throw new Error(`Invalid empty tier entry in '${raw}'`);
    }
    if (item === "all") {
      hasAll = true;
      continue;
    }
    if (!/^(?:[1-4]|live-smoke|all)$/.test(item)) {
      throw new Error(`Invalid tier '${item}': expected 1,2,3,4,live-smoke or all`);
    }
    const parsed = item === "live-smoke" ? "live-smoke" : Number(item);
    if (!out.includes(parsed)) out.push(parsed);
  }
  return hasAll ? [...VALID_TIERS] : out;
}

export function normalizeBrowsers(raw) {
  if (raw === undefined || raw === null || raw === "") return ["chromium"];
  const str = String(raw);
  if (str.trim() === "") {
    throw new Error("Invalid browser: value cannot be whitespace-only");
  }
  const items = str.split(",").map((s) => s.trim().toLowerCase());
  for (const b of items) {
    if (!b || !VALID_BROWSERS.includes(b)) {
      throw new Error(`Invalid browser '${b}': expected ${VALID_BROWSERS.join(",")}`);
    }
  }
  return [...new Set(items)];
}

export function validateHttpUrl(raw, label) {
  const text = String(raw).trim();
  if (!text) {
    throw new Error(`Invalid ${label} '${raw}': URL cannot be empty`);
  }
  let parsed;
  try {
    parsed = new URL(text);
  } catch {
    throw new Error(`Invalid ${label} '${raw}': expected absolute http(s):// URL`);
  }
  if ((parsed.protocol !== "http:" && parsed.protocol !== "https:") || !parsed.hostname) {
    throw new Error(`Invalid ${label} '${raw}': only http:// and https:// URLs are allowed`);
  }
  return text.replace(/\/+$/, "");
}

export function parseSeed(raw) {
  if (raw === undefined || raw === null || raw === "") return DEFAULT_SEED;
  if (typeof raw === "string" && raw.trim() === "") {
    throw new Error(`Invalid SUPER_E2E_SEED '${raw}': cannot be whitespace-only`);
  }
  const text = String(raw).trim();
  if (!/^-?\d+$/.test(text)) {
    throw new Error(`Invalid SUPER_E2E_SEED '${raw}': expected integer`);
  }
  const n = Number.parseInt(text, 10);
  if (!Number.isSafeInteger(n) || Object.is(n, -0) || text === "-0") {
    throw new Error(`Out-of-range or invalid SUPER_E2E_SEED '${raw}'`);
  }
  return n;
}

export function resolveConfig(overrides = {}) {
  const env = overrides.env ?? process.env;
  const bootRaw = overrides.boot ?? env.SUPER_E2E_BOOT;
  const hasExplicitBoot = bootRaw !== undefined && bootRaw !== null && bootRaw !== "";
  let bootNorm = "0";
  if (hasExplicitBoot) {
    if (typeof bootRaw === "string" && bootRaw.trim() === "") {
      throw new Error(`Invalid SUPER_E2E_BOOT '${bootRaw}': cannot be whitespace-only`);
    }
    bootNorm = String(bootRaw).trim().toLowerCase();
    if (!["0", "1", "false", "true", "miniflare"].includes(bootNorm)) {
      throw new Error(`Invalid SUPER_E2E_BOOT '${bootRaw}': expected miniflare or 0`);
    }
  }
  const bootMiniflare = bootNorm === "miniflare" || bootNorm === "1" || bootNorm === "true";

  const baseUrlRaw = overrides.baseUrl ?? env.SUPER_E2E_BASE_URL;
  const baseUrl =
    baseUrlRaw !== undefined && baseUrlRaw !== "" ? validateHttpUrl(baseUrlRaw, "SUPER_E2E_BASE_URL") : "";

  let target = overrides.target ?? env.SUPER_E2E_TARGET ?? "";
  if (target) {
    target = String(target).trim().toLowerCase();
    if (!VALID_TARGETS.includes(target)) {
      throw new Error(`Invalid SUPER_E2E_TARGET '${target}': expected ${VALID_TARGETS.join("|")}`);
    }
  } else if (bootMiniflare) {
    target = "miniflare";
  } else if (baseUrl) {
    target = "local";
  } else {
    target = undefined;
  }

  if (target === "miniflare" && hasExplicitBoot && !bootMiniflare) {
    throw new Error(
      `Conflicting config: SUPER_E2E_TARGET=miniflare conflicts with SUPER_E2E_BOOT='${bootRaw}'`,
    );
  }
  if (target === "live" && baseUrl) {
    throw new Error(
      `Conflicting config: SUPER_E2E_TARGET=live conflicts with SUPER_E2E_BASE_URL='${baseUrl}' (use SUPER_E2E_LIVE_URL for live targets)`,
    );
  }
  if (target === "live" && bootMiniflare) {
    throw new Error(
      `Conflicting config: SUPER_E2E_TARGET=live conflicts with SUPER_E2E_BOOT='${bootRaw}'`,
    );
  }
  if (target === "local" && bootMiniflare) {
    throw new Error(
      `Conflicting config: SUPER_E2E_TARGET=local conflicts with SUPER_E2E_BOOT='${bootRaw}'`,
    );
  }

  const liveUrlRaw = overrides.liveUrl ?? env.SUPER_E2E_LIVE_URL ?? DEFAULT_LIVE_URL;
  const liveUrl = validateHttpUrl(liveUrlRaw, "SUPER_E2E_LIVE_URL");
  const explorerUrlRaw = overrides.explorerUrl ?? env.SUPER_E2E_EXPLORER_URL ?? DEFAULT_EXPLORER_URL;
  const explorerUrl = validateHttpUrl(explorerUrlRaw, "SUPER_E2E_EXPLORER_URL");

  const milestones = normalizeMilestones(overrides.milestone ?? env.SUPER_E2E_MILESTONE ?? "all");
  const tiers = normalizeTiers(overrides.tier ?? env.SUPER_E2E_TIER ?? "all");
  const filterRaw = overrides.filter ?? env.SUPER_E2E_FILTER;
  if (typeof filterRaw === "string" && filterRaw.length > 0 && filterRaw.trim() === "") {
    throw new Error("Invalid SUPER_E2E_FILTER: cannot be whitespace-only");
  }
  const filter = filterRaw !== undefined && filterRaw !== null ? String(filterRaw).trim() : "";
  const seed = parseSeed(overrides.seed ?? env.SUPER_E2E_SEED);
  const browsers = normalizeBrowsers(overrides.browsers ?? env.SUPER_E2E_BROWSERS);

  return {
    target,
    bootMiniflare: bootMiniflare || target === "miniflare",
    baseUrl: baseUrl || undefined,
    liveUrl,
    explorerUrl,
    milestones,
    tiers,
    filter,
    seed,
    browsers,
    idBinEnv: overrides.idBin ?? env.ID_BIN ?? env.CARGO_BIN_EXE_id ?? env.ID_BINARY ?? undefined,
    playwrightCore: overrides.playwrightCore ?? env.PLAYWRIGHT_CORE ?? undefined,
    repoRoot: overrides.repoRoot ?? REPO_ROOT,
    packageRoot: overrides.packageRoot ?? ID_EXPLORER_ROOT,
  };
}

function normalizePlaywrightExport(mod) {
  const candidate = mod?.default ?? mod;
  if (candidate && (candidate.chromium || candidate.firefox || candidate.webkit)) {
    return candidate;
  }
  if (mod && (mod.chromium || mod.firefox || mod.webkit)) {
    return mod;
  }
  return null;
}

async function importFromPath(rawPath) {
  const spec = rawPath.startsWith("file://") ? rawPath : pathToFileURL(resolve(rawPath)).href;
  const mod = await import(spec);
  const normalized = normalizePlaywrightExport(mod);
  if (!normalized) {
    throw new Error(`Loaded module from '${rawPath}' does not expose chromium/firefox/webkit`);
  }
  return { pw: normalized, source: rawPath };
}

export async function loadPlaywright(explicitPath = process.env.PLAYWRIGHT_CORE) {
  const attempted = [];

  // Tier 1: Explicit PLAYWRIGHT_CORE — fail closed instead of silently falling back.
  if (explicitPath !== undefined && explicitPath !== "") {
    if (!String(explicitPath).trim()) {
      throw makeMissingArtifactError("Explicit PLAYWRIGHT_CORE path cannot be whitespace-only");
    }
    let resolvedExplicit;
    if (String(explicitPath).startsWith("file://")) {
      try {
        resolvedExplicit = fileURLToPath(String(explicitPath));
      } catch (err) {
        throw makeMissingArtifactError(
          `Invalid explicit PLAYWRIGHT_CORE file URL '${explicitPath}': ${err.message}`,
          err,
        );
      }
    } else {
      resolvedExplicit = resolve(explicitPath);
    }
    if (!existsSync(resolvedExplicit)) {
      throw makeMissingArtifactError(`Explicit PLAYWRIGHT_CORE path does not exist: ${resolvedExplicit}`);
    }
    try {
      const { pw } = await importFromPath(resolvedExplicit);
      return { ...pw, __source: `env:${resolvedExplicit}` };
    } catch (err) {
      throw makeMissingArtifactError(
        `Failed to load explicit PLAYWRIGHT_CORE '${resolvedExplicit}': ${err.message}`,
        err,
      );
    }
  }

  // Tier 2: npm playwright-core
  attempted.push("import('playwright-core')");
  try {
    const mod = await import("playwright-core");
    const pw = normalizePlaywrightExport(mod);
    if (pw) return { ...pw, __source: "npm:playwright-core" };
  } catch {
    // try next tier
  }

  // Tier 3: npm playwright
  attempted.push("import('playwright')");
  try {
    const mod = await import("playwright");
    const pw = normalizePlaywrightExport(mod);
    if (pw) return { ...pw, __source: "npm:playwright" };
  } catch {
    // try next tier
  }

  // Tier 4: Sandbox Python Playwright driver fallback (dynamic python3 query + hardcoded path)
  const candidates = [];
  try {
    const detected = execFileSync(
      "python3",
      ["-c", "import playwright, pathlib; print(pathlib.Path(playwright.__file__).parent / 'driver/package/index.mjs')"],
      { encoding: "utf8", timeout: 5000, stdio: ["ignore", "pipe", "ignore"] },
    ).trim();
    if (detected) candidates.push(detected);
  } catch {
    // python3 or python playwright missing
  }
  if (!candidates.includes(PYTHON_PLAYWRIGHT_DRIVER)) {
    candidates.push(PYTHON_PLAYWRIGHT_DRIVER);
  }

  for (const candidate of candidates) {
    attempted.push(candidate);
    if (!existsSync(candidate)) continue;
    try {
      const { pw } = await importFromPath(candidate);
      return { ...pw, __source: `python-driver:${candidate}` };
    } catch {
      // try remaining
    }
  }

  throw makeMissingArtifactError(
    `Unable to load Playwright across all 4 tiers (${attempted.join(" -> ")}). ` +
      `Set PLAYWRIGHT_CORE=/path/to/index.mjs or install playwright-core.`,
  );
}

function findPlaywrightCachedExecutable(prefix, relParts) {
  const roots = [process.env.PLAYWRIGHT_BROWSERS_PATH, "/opt/ms-playwright"].filter(Boolean);
  for (const root of roots) {
    if (!existsSync(root)) continue;
    let entries = [];
    try {
      entries = readdirSync(root).filter((name) => name.startsWith(prefix)).sort().reverse();
    } catch {
      continue;
    }
    for (const dir of entries) {
      for (const rel of relParts) {
        const candidate = join(root, dir, ...rel);
        if (existsSync(candidate)) return candidate;
      }
    }
  }
  return undefined;
}

export function resolveBrowserExecutable(browserName = "chromium") {
  const name = String(browserName).toLowerCase();
  if (name === "chromium") {
    for (const envVar of ["PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH", "CHROME_BIN"]) {
      const val = process.env[envVar];
      if (val && existsSync(val)) return val;
    }
    const cached = findPlaywrightCachedExecutable("chromium-", [
      ["chrome-linux64", "chrome"],
      ["chrome-linux", "chrome"],
    ]);
    if (cached) return cached;
    if (existsSync("/usr/bin/google-chrome")) return "/usr/bin/google-chrome";
    if (existsSync("/usr/bin/chromium")) return "/usr/bin/chromium";
    return undefined;
  }
  if (name === "firefox") {
    const val = process.env.PLAYWRIGHT_FIREFOX_EXECUTABLE_PATH;
    if (val && existsSync(val)) return val;
    return findPlaywrightCachedExecutable("firefox-", [["firefox", "firefox"]]);
  }
  if (name === "webkit") {
    const val = process.env.PLAYWRIGHT_WEBKIT_EXECUTABLE_PATH;
    if (val && existsSync(val)) return val;
    return undefined;
  }
  throw new Error(`Unsupported browser '${browserName}': expected chromium|firefox|webkit`);
}

function isExecutableFile(p) {
  try {
    if (!statSync(p).isFile()) return false;
    accessSync(p, constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

export function resolveIdBinary(repoRoot = REPO_ROOT, env = process.env) {
  for (const key of ["ID_BIN", "CARGO_BIN_EXE_id", "ID_BINARY"]) {
    if (Object.hasOwn(env, key) && env[key] !== undefined) {
      const raw = String(env[key]);
      if (!raw.trim()) {
        throw makeMissingArtifactError(`Explicit ${key} is empty or whitespace-only`);
      }
      const resolved = resolve(raw);
      if (!isExecutableFile(resolved)) {
        throw makeMissingArtifactError(
          `Explicit ${key}='${raw}' does not exist, is not a regular file, or is not executable`,
        );
      }
      return resolved;
    }
  }

  const candidates = [
    resolve(repoRoot, "pkgs/id/target/debug/id"),
    resolve(repoRoot, "pkgs/id/target/release/id"),
  ];
  for (const candidate of candidates) {
    if (isExecutableFile(candidate)) {
      return candidate;
    }
  }
  throw makeMissingArtifactError(
    `Compiled 'id' binary not found or not executable. Checked: ${candidates.join(", ")}. ` +
      `Build with: cargo build --manifest-path pkgs/id/Cargo.toml --bin id --all-features`,
  );
}

export function createSeededRng(seed = DEFAULT_SEED) {
  let state = (Number(seed) >>> 0) || 1;
  return function nextFloat() {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function resolveWranglerPackage(packageName) {
  const req = createRequire(import.meta.url);
  try {
    return req(packageName);
  } catch (err) {
    if (err.code !== "MODULE_NOT_FOUND") throw err;
    try {
      return createRequire(req.resolve("wrangler"))(packageName);
    } catch (inner) {
      throw makeMissingArtifactError(
        `Missing '${packageName}' / 'wrangler' in ${ID_EXPLORER_ROOT}/node_modules. ` +
          `Run 'npm install --no-audit --no-fund' inside pkgs/id-explorer.`,
        inner,
      );
    }
  }
}
