#!/usr/bin/env node
/**
 * Live-Deployment Headless Chromium E2E Suite (Epic #31813 / Issue #32083).
 *
 * Verifies the live deployed Cloudflare Worker (default:
 * https://id-launchpad.developing-today.workers.dev) in real headless Chromium
 * with zero mocked network responses and zero skipped checks.
 *
 * Operator Script Argument Contract (#3352):
 *   Every CLI argument is declared below and validated strictly BEFORE any
 *   network request, browser launch, or filesystem write.
 *
 * Usage:
 *   node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs [--base-url <url>] [--expected-sha <sha>] [--timeout-ms <ms>] [--json <path>]
 *   node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs --help
 *
 * Environment:
 *   LIVE_BASE_URL   Optional default base URL when --base-url is omitted.
 *                   Defaults to https://id-launchpad.developing-today.workers.dev
 *   CHROME_BIN      Optional explicit path to Chromium/Chrome binary.
 *   PLAYWRIGHT_CORE Optional explicit path or module specifier for Playwright.
 *
 * Options:
 *   --base-url <url>    Optional. Target http(s) origin (overrides LIVE_BASE_URL).
 *   --expected-sha <sha>  Optional. Require the full 40-character deployment commit SHA.
 *   --timeout-ms <ms>   Optional. Per-navigation/wait timeout in ms (integer >= 1000, default 20000).
 *   --json <path>       Optional. Writes structured id.vm-live-e2e-report/v1 JSON summary.
 *   --help              Standalone boolean flag. Prints usage to stdout and exits 0.
 *
 * Strict #3352 Refusals (exit code 2 before any side effects):
 *   - Any unknown or abbreviated flag (e.g. --bogus, -u, -h)
 *   - Any --opt=value syntax (must pass separate value token: --opt value)
 *   - Any duplicate flag or option
 *   - Any stray positional argument
 *   - Any missing, empty, whitespace-only, or '-'-prefixed option value
 *   - Combining --help with any other flag or option
 *   - Invalid --base-url (or LIVE_BASE_URL) not using http: or https:
 *   - Invalid --timeout-ms (not a base-10 integer >= 1000)
 *   - --json pointing to an existing directory or through a non-directory parent path
 *
 * Exit Codes:
 *   0  100% pass: total === 32 && failed === 0 && skipped === 0
 *   1  Any live E2E check failure or runtime error
 *   2  CLI usage error (#3352)
 */

import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { launchHeadlessChrome } from "../helpers/env.mjs";

const SELF_PATH = fileURLToPath(import.meta.url);
export const DEFAULT_LIVE_BASE_URL = "https://id-launchpad.developing-today.workers.dev";
export const STALE_VERSION_PREFIX = "7d4ac7130";
const DEFAULT_TIMEOUT_MS = 20000;
const VALUE_OPTIONS = new Set(["--base-url", "--expected-sha", "--timeout-ms", "--json"]);

const FORBIDDEN_GENERIC_BADGE_RE = /\b(?:browser platform|platform previews?)\b/i;

const FORBIDDEN_PRIVACY_MARKERS = Object.freeze([
  "romBytes",
  "romContents",
  "inputTranscript",
  "savePayload",
  "privateSave",
  "apiKey",
  "accessToken",
  "privateKey",
  "sessionToken",
  "authHeader",
]);

// Reviewed reference inventory, independent of the Worker and staged registry.
export const LIVE_CABINET_TARGETS = Object.freeze([
  { systemId: "wasm4", profileId: "wasm4-v1", heading: "WASM-4" },
  { systemId: "chip8", profileId: "chip8", heading: "CHIP-8" },
  { systemId: "superchip", profileId: "superchip", heading: "Super-CHIP" },
  { systemId: "xochip", profileId: "xochip", heading: "XO-CHIP" },
  { systemId: "tic80", profileId: "tic80-v1", heading: "TIC-80" },
  { systemId: "uxn", profileId: "uxn-varvara-v1", heading: "Uxn / Varvara" },
  { systemId: "zmachine", profileId: "zmachine-v3-v5-v8", heading: "Z-machine (v3/v5/v8)" },
  { systemId: "glulx", profileId: "glulx-v3", heading: "Glulx 32-bit VM" },
  { systemId: "pico8", profileId: "pico8-v1", heading: "PICO-8-compatible" },
  { systemId: "microw8", profileId: "microw8-v1", heading: "MicroW8" },
  { systemId: "pyxel", profileId: "pyxel-subset-v1", heading: "Pyxel (Subset)" },
  { systemId: "vircon32", profileId: "vircon32-v1", heading: "Vircon32 virtual console (clean-room subset)" },
  { systemId: "liko12", profileId: "liko12-diskos-v1", heading: "LIKO-12 (DiskOS Subset)" },
  { systemId: "zzt", profileId: "zzt-classic-v1", heading: "ZZT-OOP world engine (clean-room classic)" },
  { systemId: "makecode-arcade", profileId: "pxt-arcade-subset-v1", heading: "Arcade Block Simulator (compatible subset)" },
  { systemId: "lowres-nx", profileId: "lowres-nx-basic-v1", heading: "LowRes NX (BASIC Subset)" },
  { systemId: "nes", profileId: "ntsc-nrom-homebrew", heading: "NES (Homebrew)" },
  { systemId: "gb", profileId: "dmg-homebrew", heading: "Game Boy (DMG) Homebrew" },
  { systemId: "gbc", profileId: "cgb-homebrew", heading: "Game Boy Color (CGB) Homebrew" },
  { systemId: "gba", profileId: "gba-hle-homebrew", heading: "Game Boy Advance (Homebrew)" },
  { systemId: "dos", profileId: "dos-homebrew", heading: "DOS 8086 (Homebrew .COM/.EXE)" },
  { systemId: "snes", profileId: "snes-homebrew", heading: "Super Nintendo / SNES (Homebrew)" },
  { systemId: "genesis", profileId: "genesis-homebrew", heading: "Sega Genesis / Mega Drive (Homebrew)" },
  { systemId: "psx", profileId: "psx-homebrew", heading: "PlayStation (PS-X EXE Homebrew)" },
  { systemId: "n64", profileId: "n64-homebrew", heading: "Nintendo 64 (Homebrew)" },
]);
const GOLDEN_SYSTEM_IDS = LIVE_CABINET_TARGETS.map(target => target.systemId);

export class UsageError extends Error {
  constructor(message) {
    super(message);
    this.name = "UsageError";
  }
}

export function formatUsage() {
  return [
    "Usage:",
    "  node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs [--base-url <url>] [--expected-sha <sha>] [--timeout-ms <ms>] [--json <path>]",
    "  node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs --help",
    "",
    "Options:",
    `  --base-url <url>    Target http(s) origin (default: LIVE_BASE_URL or ${DEFAULT_LIVE_BASE_URL}).`,
    `  --timeout-ms <ms>   Per-navigation/wait timeout in ms (integer >= 1000, default: ${DEFAULT_TIMEOUT_MS}).`,
    "  --expected-sha <sha> Require this exact deployed 40-hex commit before and after the checks.",
    "  --json <path>       Write structured id.vm-live-e2e-report/v1 JSON report.",
    "  --help              Show this usage message and exit 0.",
    "",
    "Exit codes:",
    "  0  All live checks passed (total === 32, failed == 0, skipped == 0)",
    "  1  Any live E2E check failure or runtime error",
    "  2  CLI usage error (#3352)",
    "",
  ].join("\n");
}

function normalizeBaseUrl(raw, sourceLabel) {
  let parsed;
  try {
    parsed = new URL(raw);
  } catch {
    throw new UsageError(`invalid URL for ${sourceLabel}: '${raw}'`);
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new UsageError(
      `unsupported protocol '${parsed.protocol}' for ${sourceLabel}: must be http: or https:`,
    );
  }
  if (parsed.search || parsed.hash) {
    throw new UsageError(`${sourceLabel} must not contain query or hash fragments: '${raw}'`);
  }
  const cleanPath = parsed.pathname.replace(/\/+$/, "");
  return `${parsed.origin}${cleanPath}`;
}

function validateJsonOutputPath(rawPath) {
  const resolved = path.resolve(rawPath);
  if (existsSync(resolved)) {
    if (statSync(resolved).isDirectory()) {
      throw new UsageError(`--json path is an existing directory: '${rawPath}'`);
    }
    return resolved;
  }
  let cursor = path.dirname(resolved);
  while (cursor && cursor !== path.dirname(cursor)) {
    if (existsSync(cursor)) {
      if (!statSync(cursor).isDirectory()) {
        throw new UsageError(`--json parent path is not a directory: '${cursor}'`);
      }
      break;
    }
    cursor = path.dirname(cursor);
  }
  return resolved;
}

/**
 * Strictly parse CLI arguments per #3352 before any side effects.
 */
export function parseCliArgs(argv, env = process.env) {
  if (!Array.isArray(argv)) {
    throw new UsageError("argv must be an array of strings");
  }
  const seen = new Set();
  const opts = {
    help: false,
    baseUrl: null,
    timeoutMs: DEFAULT_TIMEOUT_MS,
    jsonPath: null,
    expectedSha: null,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (typeof token !== "string" || token.length === 0) {
      throw new UsageError(`empty argument at position ${i + 1}`);
    }
    if (token.startsWith("--") && token.includes("=")) {
      throw new UsageError(
        `unsupported '--opt=value' syntax for '${token}'; pass option and value as separate tokens`,
      );
    }
    if (!token.startsWith("-")) {
      throw new UsageError(`unexpected positional argument: '${token}'`);
    }
    if (token === "--help") {
      if (seen.has("--help")) {
        throw new UsageError("duplicate flag: '--help'");
      }
      seen.add("--help");
      opts.help = true;
      continue;
    }
    if (!VALUE_OPTIONS.has(token)) {
      throw new UsageError(`unknown flag: '${token}'`);
    }
    if (seen.has(token)) {
      throw new UsageError(`duplicate option: '${token}'`);
    }
    seen.add(token);

    if (i + 1 >= argv.length) {
      throw new UsageError(`missing value for option '${token}'`);
    }
    const val = argv[i + 1];
    i += 1;
    if (typeof val !== "string" || val.trim().length === 0 || val.startsWith("-")) {
      throw new UsageError(`invalid or missing value '${String(val)}' for option '${token}'`);
    }

    if (token === "--base-url") {
      opts.baseUrl = normalizeBaseUrl(val.trim(), "--base-url");
    } else if (token === "--expected-sha") {
      if (!/^[a-f0-9]{40}$/.test(val)) {
        throw new UsageError("invalid --expected-sha: expected a full lowercase 40-hex commit SHA");
      }
      opts.expectedSha = val;
    } else if (token === "--timeout-ms") {
      if (!/^\d+$/.test(val.trim())) {
        throw new UsageError(`invalid --timeout-ms value '${val}': must be a positive integer`);
      }
      const parsedMs = Number(val.trim());
      if (!Number.isSafeInteger(parsedMs) || parsedMs < 1000) {
        throw new UsageError(`invalid --timeout-ms value '${val}': must be an integer >= 1000`);
      }
      opts.timeoutMs = parsedMs;
    } else if (token === "--json") {
      opts.jsonPath = validateJsonOutputPath(val);
    }
  }

  if (opts.help) {
    if (seen.size > 1) {
      throw new UsageError("'--help' cannot be combined with other flags or options");
    }
    return opts;
  }

  if (!opts.baseUrl) {
    const envBase = typeof env?.LIVE_BASE_URL === "string" ? env.LIVE_BASE_URL.trim() : "";
    opts.baseUrl = normalizeBaseUrl(
      envBase.length > 0 ? envBase : DEFAULT_LIVE_BASE_URL,
      envBase.length > 0 ? "LIVE_BASE_URL" : "default base URL",
    );
  }

  return opts;
}

function assertCondition(cond, message) {
  if (!cond) {
    throw new Error(message);
  }
}

function attachPageMonitors(page) {
  const pageErrors = [];
  const consoleErrors = [];
  const httpErrors = [];
  const requestFailures = [];

  page.on("pageerror", (err) => {
    pageErrors.push(err instanceof Error ? err.message : String(err));
  });
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      consoleErrors.push(msg.text());
    }
  });
  page.on("response", (resp) => {
    const status = resp.status();
    if (status >= 400) {
      httpErrors.push(`${status} ${resp.url()}`);
    }
  });
  page.on("requestfailed", (req) => {
    const errText = req.failure()?.errorText || "unknown";
    requestFailures.push(`${req.url()} (${errText})`);
  });

  return {
    assertClean(label) {
      assertCondition(
        pageErrors.length === 0,
        `${label}: uncaught pageerror(s): ${pageErrors.join("; ")}`,
      );
      assertCondition(
        consoleErrors.length === 0,
        `${label}: console.error(s): ${consoleErrors.join("; ")}`,
      );
      assertCondition(
        httpErrors.length === 0,
        `${label}: HTTP >= 400 response(s): ${httpErrors.join("; ")}`,
      );
      assertCondition(
        requestFailures.length === 0,
        `${label}: failed network request(s): ${requestFailures.join("; ")}`,
      );
    },
    summary() {
      return {
        pageErrors: pageErrors.length,
        consoleErrors: consoleErrors.length,
        httpErrors: httpErrors.length,
        requestFailures: requestFailures.length,
      };
    },
  };
}

async function runCheck(results, oracle, name, fn) {
  const t0 = Date.now();
  try {
    const detail = await fn();
    const durationMs = Date.now() - t0;
    results.push({
      oracle,
      name,
      status: "pass",
      durationMs,
      detail: detail ?? null,
    });
    console.log(`PASS [${oracle}] ${name} (${durationMs}ms)`);
  } catch (err) {
    const durationMs = Date.now() - t0;
    const message = err instanceof Error ? err.message : String(err);
    results.push({
      oracle,
      name,
      status: "fail",
      durationMs,
      error: message,
    });
    console.error(`FAIL [${oracle}] ${name} (${durationMs}ms): ${message}`);
  }
}

export function verifyVersion(sha, expectedSha) {
  assertCondition(typeof sha === "string" && /^[a-f0-9]{40}$/.test(sha),
    "GET /version must return the complete lowercase commit SHA");
  assertCondition(!sha.startsWith(STALE_VERSION_PREFIX), "stale pre-deploy revision " + sha);
  assertCondition(expectedSha == null || sha === expectedSha,
    "deployment mismatch: expected " + expectedSha + ", got " + sha);
  return sha;
}

async function inspectVersion(baseUrl, timeoutMs, expectedSha) {
  const url = baseUrl + "/version";
  const resp = await fetch(url, {
    headers: { accept: "application/json" }, redirect: "error", cache: "no-store",
    signal: AbortSignal.timeout(timeoutMs),
  });
  assertCondition(resp.status === 200, "GET /version returned HTTP " + resp.status);
  const { version } = await resp.json();
  return { url, status: resp.status, version: verifyVersion(version, expectedSha) };
}

// Preview readiness is the rendered guidance or matching guest marker,
// independent of unrelated requests that may still be in flight.
async function navigatePreview(page, url, timeoutMs) {
  const response = await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
  assertCondition(response && response.status() === 200, `${url}: HTTP ${response?.status()}`);
  return response;
}

// Preview readiness/source pin does not imply that asynchronously imported
// community modules have finished. Drain only script requests before the
// next navigation: background fetches can legitimately stay open. Keep the
// existing page/HTTP/requestfailure monitors strict, including active
// aborted scripts; a hung import fails rather than turning into a pass.
export function trackPreviewScripts(page) {
  const pending = new Set();
  const failures = [];
  let changed = Date.now();
  const relevant = request => request.resourceType() === "script" ||
    /\.mjs(?:[?#]|$)/.test(request.url());
  page.on("request", request => {
    if (relevant(request)) { pending.add(request); changed = Date.now(); }
  });
  page.on("response", response => {
    if (relevant(response.request()) && response.status() >= 400) {
      failures.push(`HTTP ${response.status()} ${response.url()}`);
    }
  });
  const settled = request => {
    if (pending.delete(request)) changed = Date.now();
  };
  page.on("requestfinished", settled);
  page.on("requestfailed", request => {
    if (relevant(request)) failures.push(`${request.url()} (${request.failure()?.errorText || "unknown"})`);
    settled(request);
  });
  return async function drain(timeoutMs, quietMs = 200) {
    const deadline = Date.now() + timeoutMs;
    changed = Math.max(changed, Date.now());
    while (true) {
      assertCondition(failures.length === 0, "Preview script request failed: " + failures.join("; "));
      const now = Date.now();
      if (pending.size === 0 && now - changed >= quietMs) return;
      assertCondition(now < deadline, "Preview script settlement timed out: " +
        [...pending].map(request => request.url()).join("; "));
      await new Promise(resolve => setTimeout(resolve, Math.min(50, deadline - now)));
    }
  };
}

// A runtime preview pins its source link with an asynchronous /version
// fetch. Browser networkidle and the guest ready marker are not a barrier
// for that request: a later navigation can abort it. Observe the exact GET
// before navigating, consume the full body, and validate the revision.
// Keep requestfailed/HTTP/page/console monitoring strict.
export async function openRuntimePreview(page, url, baseUrl, timeoutMs, expectedSha) {
  const versionUrl = baseUrl + "/version";
  const revision = page.waitForRequest(
    request => request.url() === versionUrl && request.method() === "GET",
    { timeout: timeoutMs },
  ).then(async request => {
    const response = await request.response();
    assertCondition(response, `${url}: GET /version failed: ${request.failure()?.errorText || "no response"}`);
    assertCondition(response.status() === 200,
      "Preview GET /version returned HTTP " + response.status());
    const { version } = await response.json();
    verifyVersion(version, expectedSha);
  });
  // Request.response() and body reads have no timeout of their own.
  let timer;
  const deadline = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(`${url}: GET /version timed out`)), timeoutMs);
  });
  try {
    const [, navigation] = await Promise.all([
      Promise.race([revision, deadline]),
      navigatePreview(page, url, timeoutMs),
    ]);
    return navigation;
  } finally {
    clearTimeout(timer);
  }
}

class TimingRevisionMismatch extends Error {}

function checkTimingRevision(observed, expected, phase) {
  verifyVersion(observed, null);
  if (observed !== expected) {
    throw new TimingRevisionMismatch(phase + ": wrong release; expected " + expected + ", got " + observed);
  }
}

// A new deployment can reach separate edge requests at different times.
// Retry only a well-formed differing revision. Every eventual success
// must be a complete fresh cohort for the exact expected revision.
export async function retryTimingCohort(probe, wait = ms => new Promise(resolve => setTimeout(resolve, ms))) {
  const mismatches = [];
  for (const delay of [0, 2000, 5000, 10000]) {
    if (delay) await wait(delay);
    try {
      return { probes: await probe(), revisionRetries: mismatches };
    } catch (error) {
      if (!(error instanceof TimingRevisionMismatch) || delay === 10000) throw error;
      mismatches.push(error.message);
    }
  }
  throw Error("timing cohort exhausted");
}

// A genuine, uncached public request. Do not retain any catalog, personal
// records, response bodies, cookies or opaque infrastructure timing fields.
export function checkPhaseProbe({ phase, status, header, transferSize, workerStart, toFirstByteMs }, sha) {
  assertCondition(["catalog", "runs"].includes(phase), "unknown probe");
  assertCondition(status === 200 && transferSize > 0 && workerStart === 0,
    phase + ": expected fresh 200 response outside service-worker cache");
  const fields = (header || "").split(",").map(x => x.trim());
  const unique = name => {
    const found = fields.filter(item => item.split(";")[0].trim() === name);
    assertCondition(found.length === 1, phase + ": expected one " + name);
    return found[0];
  };
  const attribution = /^id-release;desc="([a-f0-9]{40})"$/.exec(unique("id-release"));
  assertCondition(attribution, phase + ": invalid release attribution");
  const duration = name => {
    const value = unique(name).split(";dur=");
    assertCondition(value.length === 2 && /^\d+(?:\.\d+)?$/.test(value[1]) &&
      Number.isFinite(Number(value[1])), phase + ": invalid duration for " + name);
    return Number(value[1]);
  };
  const workerMs = duration("compute");
  assertCondition(Number.isFinite(toFirstByteMs) && toFirstByteMs >= 0, phase + ": missing resource timing");
  const result = {
    phase, workerMs,
    catalogRoundTripMs: phase === "catalog" ? duration("catalog") : null,
    doMs: phase === "catalog" ? duration("id-do") : null,
    d1Ms: phase === "runs" ? duration("id-d1") : null,
    // This residual includes transport and intermediary overhead. Phase
    // durations overlap. They cannot be summed or interpreted as CPU time.
    networkEstimateMs: toFirstByteMs >= workerMs ? toFirstByteMs - workerMs : null,
  };
  checkTimingRevision(attribution[1], sha, phase);
  return result;
}

export async function inspectPhases(browser, baseUrl, timeoutMs, sha, wait) {
  return retryTimingCohort(() => inspectTimingCohort(browser, baseUrl, timeoutMs, sha), wait);
}

async function inspectTimingCohort(browser, baseUrl, timeoutMs, sha) {
  const context = await browser.newContext({ serviceWorkers: "block" });
  try {
    const page = await context.newPage();
    const response = await page.goto(baseUrl + "/version", { waitUntil: "load", timeout: timeoutMs });
    assertCondition(response?.status() === 200, "timing version: expected HTTP 200");
    checkTimingRevision((await response.json()).version, sha, "timing version before");
    const probes = [];
    for (const [phase, path] of [["catalog", "/try/store/api"], ["runs", "/try/runs?limit=1"]]) {
      const sample = await page.evaluate(async ({ url, timeoutMs }) => {
        performance.clearResourceTimings();
        const response = await fetch(url, {
          method: "GET", cache: "no-store", credentials: "omit", redirect: "error",
          signal: AbortSignal.timeout(timeoutMs),
        });
        await response.arrayBuffer();
        const entry = performance.getEntriesByName(url, "resource").at(-1);
        if (!entry || !entry.requestStart || entry.responseStart < entry.requestStart) {
          throw new Error("browser did not expose the resource timing");
        }
        return {
          header: response.headers.get("server-timing"), status: response.status,
          transferSize: entry.transferSize, workerStart: entry.workerStart,
          toFirstByteMs: entry.responseStart - entry.requestStart,
        };
      }, { url: baseUrl + path, timeoutMs });
      probes.push(checkPhaseProbe({ ...sample, phase }, sha));
    }
    assertCondition(probes.some(p => p.networkEstimateMs !== null), "no observable network residual");
    const after = await page.evaluate(async ({ url, timeoutMs }) => {
      const reply = await fetch(url, { cache: "no-store", credentials: "omit", redirect: "error", signal: AbortSignal.timeout(timeoutMs) });
      if (reply.status !== 200) throw new Error("timing version: expected HTTP 200");
      return (await reply.json()).version;
    }, { url: baseUrl + "/version", timeoutMs });
    checkTimingRevision(after, sha, "timing version after");
    return probes;
  } finally {
    await context.close();
  }
}

// The shared runtime notices cover 25 profiles with 22 independently
// attributed families. Compare against checked-in source, not another
// response from the same server or just the first (CHIP-8) license.
export function checkCabinetEvidence(systemId, sample) {
  assertCondition(GOLDEN_SYSTEM_IDS.includes(systemId), "unreviewed cabinet");
  const family = ({ superchip: "chip8", xochip: "chip8", gbc: "gb" })[systemId] || systemId;
  const file = family === "chip8" ? "chip8-archive" : family;
  const expected = JSON.parse(readFileSync(new URL("../../notices/" + file + ".json", import.meta.url), "utf8"));
  assertCondition(sample.firstTitle?.trim() && /License: \S.+ · Author: \S/.test(sample.firstMeta || ""),
    systemId + ": empty first-use attribution");
  const rows = sample.notices.filter(row => row.title === family + " — " + expected.component);
  assertCondition(sample.notices.length === 22 && rows.length === 1, systemId + ": missing or duplicate runtime attribution");
  const notice = rows[0];
  assertCondition(notice.spdx === "(" + expected.spdx + ")" && expected.attribution?.trim() &&
    notice.credit.startsWith(expected.attribution.trim()), systemId + ": runtime license or credit mismatch");
  const cc0 = JSON.parse(readFileSync(new URL("../../notices/chip8-archive.json", import.meta.url), "utf8"));
  assertCondition(cc0.licenseText?.trim() && sample.licenseText === cc0.licenseText.trim(),
    systemId + ": incomplete license text");
  assertCondition(sample.saved && sample.stepDraws === 1 && sample.restoreDraws === 1 &&
    sample.sameFrame && sample.restored, systemId + ": save, step or frame restoration failed");
  return { family, spdx: expected.spdx, stepDraws: sample.stepDraws, restored: sample.restored };
}

async function inspectNotices(baseUrl, timeoutMs) {
  const url = baseUrl + "/try/platforms/notices/THIRD_PARTY_NOTICES.md";
  const expected = readFileSync(new URL("../../notices/THIRD_PARTY_NOTICES.md", import.meta.url));
  const response = await fetch(url, { redirect: "error", cache: "no-store", signal: AbortSignal.timeout(timeoutMs) });
  assertCondition(response.status === 200 && expected.length > 0 && expected.equals(Buffer.from(await response.arrayBuffer())),
    "missing or incomplete full third-party notices");
  return { url, bytes: expected.length };
}

async function inspectControls(page, systemId, timeout) {
  await page.waitForSelector("[data-first-load-notice]", { state: "visible", timeout });
  const evidence = await page.evaluate(() => {
    const read = (node, selector) => node.querySelector(selector)?.textContent?.trim() || "";
    return {
      firstTitle: read(document, "[data-first-load-notice] .id-first-load-title"),
      firstMeta: read(document, "[data-first-load-notice] .id-first-load-meta"),
      notices: [...document.querySelectorAll("#notices-mount .notice-item")].map(row => ({
        title: read(row, ".notice-header strong"), spdx: read(row, ".notice-spdx"),
        credit: read(row, ".notice-meta"),
      })),
      licenseText: read(document, "#notices-mount .notice-license-text"),
    };
  });
  await page.waitForLoadState("networkidle", { timeout });
  await page.click("#btn-pause", { timeout });
  await page.click("#btn-save", { timeout });
  // Keep the pixels, save key and guest data in the disposable browser.
  // Count actual paint operations, including for guests waiting on input.
  const probe = await page.evaluateHandle(() => {
    const canvas = document.querySelector("#vm-screen");
    const ctx = canvas.getContext("2d");
    const paint = ctx.putImageData;
    const status = () => document.querySelector("#console-status").textContent;
    const saved = /^Saved state /.test(status());
    const before = canvas.toDataURL();
    let draws = 0;
    ctx.putImageData = function (...args) {
      draws++;
      return paint.apply(this, args);
    };
    return {
      count() { return draws; },
      close() {
        ctx.putImageData = paint;
        return { saved, restored: status() === "Restored saved state.", sameFrame: before === canvas.toDataURL(), draws };
      },
    };
  });
  try {
    await page.click("#btn-step", { timeout });
    const stepDraws = await probe.evaluate(p => p.count());
    await page.click("#btn-restore", { timeout });
    const result = await probe.evaluate(p => p.close());
    return checkCabinetEvidence(systemId, { ...evidence, ...result, stepDraws, restoreDraws: result.draws - stepDraws });
  } finally {
    await probe.dispose();
  }
}

export async function runLiveE2E({ baseUrl, timeoutMs = DEFAULT_TIMEOUT_MS, expectedSha = null }) {
  const startedAt = new Date().toISOString();
  const results = [];
  let liveVersion = null;
  await runCheck(results, "ORA-LIVE-VERSION", "GET /version before browser checks", async () => {
    const receipt = await inspectVersion(baseUrl, timeoutMs, expectedSha);
    liveVersion = receipt.version;
    return receipt;
  });

  await runCheck(results, "ORA-LIVE-NOTICES", "GET complete licenses for every family", () =>
    inspectNotices(baseUrl, timeoutMs));
  const { browser } = await launchHeadlessChrome();
  try {
    await runCheck(results, "ORA-LIVE-TIMING", "GET public actor and run-list timings", () =>
      inspectPhases(browser, baseUrl, timeoutMs, expectedSha || liveVersion));
    // 1. /try/store/
    await runCheck(
      results,
      "ORA-TAX-32083",
      "GET /try/store/ renders cleanly with separate Platforms vs Cartridge machines tabs and zero errors",
      async () => {
        const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
        const page = await context.newPage();
        const mon = attachPageMonitors(page);
        try {
          const url = `${baseUrl}/try/store/`;
          const resp = await page.goto(url, { waitUntil: "networkidle", timeout: timeoutMs });
          assertCondition(resp && resp.status() === 200, `${url}: HTTP ${resp?.status()}`);
          await page.waitForSelector('button[data-tab="platform"]', { timeout: timeoutMs });
          await page.waitForSelector('button[data-tab="machine"]', { timeout: timeoutMs });

          const tabs = await page.$$eval("button[data-tab]", (els) =>
            els.map((e) => ({ tab: e.dataset.tab, label: e.textContent.trim() })),
          );
          assertCondition(
            tabs.find((t) => t.tab === "platform")?.label === "Platforms",
            `expected data-tab="platform" label "Platforms", got ${JSON.stringify(tabs)}`,
          );
          assertCondition(
            tabs.find((t) => t.tab === "machine")?.label === "Cartridge machines",
            `expected data-tab="machine" label "Cartridge machines", got ${JSON.stringify(tabs)}`,
          );

          await page.click('button[data-tab="machine"]');
          await page.waitForTimeout(300);
          const bodyText = await page.innerText("body");
          assertCondition(
            !FORBIDDEN_GENERIC_BADGE_RE.test(bodyText),
            `/try/store/ rendered forbidden generic platform wording`,
          );
          mon.assertClean("/try/store/");
          return { url, tabs, monitors: mon.summary() };
        } finally {
          await context.close();
        }
      },
    );

    // 2. /try/super/
    await runCheck(
      results,
      "ORA-UI-BROWSER",
      "GET /try/super/ renders cabinet shell, exposes console/store menu links, preserves #32083 honesty, zero errors",
      async () => {
        const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
        const page = await context.newPage();
        const mon = attachPageMonitors(page);
        try {
          const url = `${baseUrl}/try/super/`;
          const resp = await page.goto(url, { waitUntil: "networkidle", timeout: timeoutMs });
          assertCondition(resp && resp.status() === 200, `${url}: HTTP ${resp?.status()}`);
          await page.waitForSelector("canvas#world", { timeout: timeoutMs });
          await page.waitForSelector("header#hud", { timeout: timeoutMs });

          await page.click("button#menu");
          await page.waitForSelector("dialog#panel[open]", { timeout: timeoutMs });
          await page.waitForSelector('dialog#panel a[href="/try/system/wasm4/"]', {
            timeout: timeoutMs,
          });
          await page.waitForSelector('dialog#panel a[href="/try/store/"]', { timeout: timeoutMs });

          const bodyText = await page.innerText("body");
          assertCondition(
            !FORBIDDEN_GENERIC_BADGE_RE.test(bodyText),
            `/try/super/ rendered forbidden generic platform wording`,
          );
          mon.assertClean("/try/super/");
          return { url, monitors: mon.summary() };
        } finally {
          await context.close();
        }
      },
    );

    // 3. /try/platforms/ (bare + chip-8 + wasm-4 + roc-world negative control)
    await runCheck(
      results,
      "ORA-TAX-32083",
      "GET both versioned and legacy previews (bare, chip-8, wasm-4, roc-world) enforces #32083 machine-vs-platform distinction with zero errors",
      async () => {
        const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
        const page = await context.newPage();
        const mon = attachPageMonitors(page);
        const drainScripts = trackPreviewScripts(page);
        try {
          const routes = ["/try/runtimes/v1/", "/try/platforms/"];
          for (const route of routes) {
            // 3a. Bare preview
            const bareUrl = `${baseUrl}${route}`;
            await navigatePreview(page, bareUrl, timeoutMs);
            await page.locator("#error").filter({
              hasText: /Choose a runtime preview in Launchpad/,
            }).waitFor({ state: "visible", timeout: timeoutMs });
            assertCondition(
              !FORBIDDEN_GENERIC_BADGE_RE.test(await page.innerText("body")),
              `${bareUrl}: forbidden generic platform wording`,
            );
            await drainScripts(timeoutMs);
            mon.assertClean(bareUrl);

            // 3b. Cartridge machine previews: chip-8 & wasm-4
            for (const machineId of ["chip-8", "wasm-4"]) {
              const url = `${baseUrl}${route}?id=${machineId}`;
              await openRuntimePreview(page, url, baseUrl, timeoutMs, expectedSha || liveVersion);
              await page.waitForSelector(`body[data-ready="${machineId}"]`, { timeout: timeoutMs });
              const cls = await page.$eval("#classification", (el) => ({
                kind: el.dataset.runtimeKind ?? null,
                roc: el.dataset.rocAppPlatform ?? null,
                text: el.innerText.trim(),
              }));
              assertCondition(
                cls.kind === "cartridge-machine",
                `${url}: expected runtimeKind='cartridge-machine', got '${cls.kind}'`,
              );
              assertCondition(
                cls.roc === "false",
                `${url}: expected rocAppPlatform='false', got '${cls.roc}'`,
              );
              assertCondition(
                /Not an ID(?:\/Roc)? app platform/i.test(cls.text),
                `${url}: missing 'Not an ID app platform' disclosure in '${cls.text}'`,
              );
              assertCondition(
                !FORBIDDEN_GENERIC_BADGE_RE.test(await page.innerText("body")),
                `${url}: forbidden generic platform wording`,
              );
              await drainScripts(timeoutMs);
              mon.assertClean(url);
            }

            // 3c. Genuine ID/Roc app platform negative control: roc-world
            const rocUrl = `${baseUrl}${route}?id=roc-world`;
            await openRuntimePreview(page, rocUrl, baseUrl, timeoutMs, expectedSha || liveVersion);
            await page.waitForSelector('body[data-ready="roc-world"]', { timeout: timeoutMs });
            const rocCls = await page.$eval("#classification", (el) => ({
              kind: el.dataset.runtimeKind ?? null,
              roc: el.dataset.rocAppPlatform ?? null,
              text: el.innerText.trim(),
            }));
            assertCondition(
              rocCls.kind === "id-roc-platform",
              `${rocUrl}: expected runtimeKind='id-roc-platform', got '${rocCls.kind}'`,
            );
            assertCondition(
              rocCls.roc === "true",
              `${rocUrl}: expected rocAppPlatform='true', got '${rocCls.roc}'`,
            );

            await drainScripts(timeoutMs);
            mon.assertClean(rocUrl);
          }
          return {
            routes,
            checked: ["bare", "chip-8", "wasm-4", "roc-world"],
            monitors: mon.summary(),
          };
        } finally {
          await context.close();
        }
      },
    );

    // 4. Each cabinet starts in a new browser context.
    for (const target of LIVE_CABINET_TARGETS) {
      await runCheck(
        results,
        "ORA-LIVE-CABINET",
        `GET /try/system/${target.systemId}/ boots cabinet shell, honest #32083 classification, controls, and privacy-safe diagnostics with zero errors`,
        async () => {
          const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
          const page = await context.newPage();
          const mon = attachPageMonitors(page);
          try {
            const url = `${baseUrl}/try/system/${target.systemId}/`;
            const resp = await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
            assertCondition(resp && resp.status() === 200, `${url}: HTTP ${resp?.status()}`);
            await page.waitForSelector('body[data-state="ready"]', { timeout: timeoutMs });

            const controls = await inspectControls(page, target.systemId, timeoutMs);

            const dom = await page.evaluate(() => {
              const cls = document.querySelector("#runtime-classification");
              const diag = document.querySelector(
                '#diagnostics-mount section[role="region"][aria-label="VM Performance Diagnostics"]',
              );
              const controlIds = [
                "#btn-run",
                "#btn-pause",
                "#btn-step",
                "#btn-reset",
                "#btn-save",
                "#btn-restore",
                "#btn-eject",
              ];
              return {
                selectedId: document.querySelector("#system-select")?.value,
                currentId: document.querySelector("[data-system-switcher] [aria-current=page]")?.dataset.systemId,
                subtitle: document.querySelector("#system-subtitle")?.textContent || "",
                supported: document.querySelector("#console-status")?.dataset.mode === "supported",
                heading: document.querySelector("#system-heading")?.textContent?.trim() || "",
                statusText: document.querySelector("#console-status")?.textContent?.trim() || "",
                runtimeKind: cls?.dataset.runtimeKind ?? null,
                rocAppPlatform: cls?.dataset.rocAppPlatform ?? null,
                compatibilityTier: cls?.dataset.compatibilityTier ?? null,
                badge: document.querySelector("#classification-badge")?.textContent?.trim() || "",
                clsText: cls?.innerText || "",
                bodyText: document.body.innerText || "",
                switcherIds: [
                  ...document.querySelectorAll("nav[data-system-switcher] a[data-system-id]"),
                ].map((a) => a.dataset.systemId),
                hasCanvas: Boolean(document.querySelector("#vm-screen")),
                cartridgeCount: document.querySelectorAll("#cartridge-list li .cart-badge[data-kind]").length,
                missingControls: controlIds.filter((sel) => !document.querySelector(sel)),
                diagPresent: Boolean(diag),
                diagText: diag?.textContent || "",
                phases: Object.fromEntries(
                  [...(diag?.querySelectorAll("dt") ?? [])]
                    .filter((dt) => dt.textContent.startsWith("Remote "))
                    .map((dt) => [dt.textContent, dt.nextElementSibling?.textContent]),
                ),
              };
            });

            assertCondition(
              dom.heading === target.heading && dom.selectedId === target.systemId &&
                dom.currentId === target.systemId && dom.subtitle.includes("profile " + target.profileId + " ·"),
              url + ": heading, selector or profile mismatch (" + dom.heading + ", " + dom.subtitle + ")",
            );
            assertCondition(
              dom.runtimeKind === "cartridge-machine",
              `${url}: expected runtimeKind='cartridge-machine', got '${dom.runtimeKind}'`,
            );
            assertCondition(
              dom.rocAppPlatform === "false",
              `${url}: expected rocAppPlatform='false', got '${dom.rocAppPlatform}'`,
            );
            assertCondition(
              /^Cartridge Machine/.test(dom.badge),
              `${url}: unexpected classification badge '${dom.badge}'`,
            );
            assertCondition(
              !FORBIDDEN_GENERIC_BADGE_RE.test(dom.clsText) &&
                !FORBIDDEN_GENERIC_BADGE_RE.test(dom.bodyText),
              `${url}: rendered forbidden generic platform wording`,
            );
            const missingSystems = GOLDEN_SYSTEM_IDS.filter((id) => !dom.switcherIds.includes(id));
            assertCondition(
              missingSystems.length === 0 && dom.switcherIds.length === GOLDEN_SYSTEM_IDS.length,
              `${url}: system switcher missing IDs: ${missingSystems.join(", ")}`,
            );
            assertCondition(dom.hasCanvas, `${url}: missing #vm-screen canvas`);
            assertCondition(
              dom.missingControls.length === 0,
              `${url}: missing control buttons: ${dom.missingControls.join(", ")}`,
            );
            assertCondition(
              dom.cartridgeCount >= 1,
              `${url}: expected >= 1 verified cartridge in #cartridge-list, got ${dom.cartridgeCount}`,
            );
            assertCondition(
              dom.supported && dom.statusText.length > 0 && !/invalid console route|failed to load/i.test(dom.statusText),
              `${url}: unexpected console status '${dom.statusText}'`,
            );
            assertCondition(
              dom.diagPresent,
              `${url}: diagnostics panel section[role="region"][aria-label="VM Performance Diagnostics"] missing`,
            );
            assertCondition(
              /VM Performance Diagnostics/.test(dom.diagText) &&
                ["measured", "unknown"].includes(dom.phases["Remote State"]),
              `${url}: diagnostics panel missing an explicit remote state`,
            );
            const measured = dom.phases["Remote State"] === "measured";
            const release = dom.phases["Remote Release"];
            assertCondition(
              measured && release === (expectedSha || liveVersion),
              `${url}: missing or inconsistent remote release`,
            );
            for (const label of ["Remote Worker", "Remote DO", "Remote D1", "Remote Queue", "Remote Network (estimated)"]) {
              const value = dom.phases[label];
              const valid = measured && /^\d+(?:\.\d+)? ms$/.test(value);
              const unavailable = value === "unknown" && (!measured || label !== "Remote Worker");
              assertCondition(valid || unavailable, `${url}: missing or inconsistent ${label}: ${value}`);
            }
            for (const marker of FORBIDDEN_PRIVACY_MARKERS) {
              assertCondition(
                !dom.diagText.includes(marker),
                `${url}: forbidden privacy marker '${marker}' leaked in diagnostics DOM`,
              );
            }

            mon.assertClean(`/try/system/${target.systemId}/`);
            return {
              url,
              controls,
              heading: dom.heading,
              badge: dom.badge,
              compatibilityTier: dom.compatibilityTier,
              statusText: dom.statusText,
              cartridgeCount: dom.cartridgeCount,
              monitors: mon.summary(),
            };
          } finally {
            await context.close();
          }
        },
      );
    }
  } finally {
    await browser.close();
  }

  await runCheck(results, "ORA-LIVE-VERSION", "GET /version after the last cabinet", () =>
    inspectVersion(baseUrl, timeoutMs, expectedSha || liveVersion));
  const passed = results.filter((r) => r.status === "pass").length;
  const failed = results.filter((r) => r.status === "fail").length;
  const skipped = 0;
  const total = results.length;

  return {
    schema: "id.vm-live-e2e-report/v1",
    startedAt,
    completedAt: new Date().toISOString(),
    baseUrl,
    liveVersion,
    expectedSha,
    summary: {
      total,
      passed,
      failed,
      skipped,
      ok: total === 32 && passed === total && failed === 0 && skipped === 0,
    },
    checks: results,
  };
}

async function main() {
  let opts;
  try {
    opts = parseCliArgs(process.argv.slice(2), process.env);
  } catch (err) {
    if (err instanceof UsageError) {
      console.error(`Usage error: ${err.message}\n`);
      console.error(formatUsage());
      process.exit(2);
    }
    throw err;
  }

  if (opts.help) {
    process.stdout.write(formatUsage());
    process.exit(0);
  }

  console.log(`Live Browser E2E target: ${opts.baseUrl} (timeout=${opts.timeoutMs}ms)`);
  const report = await runLiveE2E({
    baseUrl: opts.baseUrl,
    timeoutMs: opts.timeoutMs,
    expectedSha: opts.expectedSha,
  });

  if (opts.jsonPath) {
    mkdirSync(path.dirname(opts.jsonPath), { recursive: true });
    writeFileSync(opts.jsonPath, `${JSON.stringify(report, null, 2)}\n`, "utf8");
  }

  console.log(
    `\nSummary: ${report.summary.passed}/${report.summary.total} passed, ${report.summary.failed} failed, ${report.summary.skipped} skipped (version=${report.liveVersion ?? "unknown"})`,
  );
  process.exit(report.summary.ok ? 0 : 1);
}

if (process.argv[1] && path.resolve(process.argv[1]) === path.resolve(SELF_PATH)) {
  main().catch((err) => {
    console.error(err instanceof Error ? err.stack || err.message : String(err));
    process.exit(1);
  });
}
