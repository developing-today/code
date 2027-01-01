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
 *   node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs [--base-url <url>] [--timeout-ms <ms>] [--json <path>]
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
 *   0  100% pass: total > 0 && failed === 0 && skipped === 0
 *   1  Any live E2E check failure or runtime error
 *   2  CLI usage error (#3352)
 */

import { existsSync, mkdirSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { launchHeadlessChrome } from "../helpers/env.mjs";

const SELF_PATH = fileURLToPath(import.meta.url);
export const DEFAULT_LIVE_BASE_URL = "https://id-launchpad.developing-today.workers.dev";
export const STALE_VERSION_PREFIX = "7d4ac7130";
const DEFAULT_TIMEOUT_MS = 20000;
const VALUE_OPTIONS = new Set(["--base-url", "--timeout-ms", "--json"]);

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

const GOLDEN_SYSTEM_IDS = Object.freeze([
  "wasm4",
  "chip8",
  "superchip",
  "xochip",
  "tic80",
  "uxn",
  "zmachine",
  "glulx",
  "pico8",
  "microw8",
  "pyxel",
  "vircon32",
  "liko12",
  "zzt",
  "makecode-arcade",
  "lowres-nx",
  "nes",
  "gb",
  "gbc",
  "gba",
]);

const LIVE_CABINET_TARGETS = Object.freeze([
  { systemId: "chip8", headingRe: /CHIP-8/i },
  { systemId: "wasm4", headingRe: /WASM-4/i },
  { systemId: "nes", headingRe: /NES/i },
  { systemId: "gba", headingRe: /GBA|Game Boy Advance/i },
  { systemId: "pico8", headingRe: /PICO-8/i },
]);

export class UsageError extends Error {
  constructor(message) {
    super(message);
    this.name = "UsageError";
  }
}

export function formatUsage() {
  return [
    "Usage:",
    "  node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs [--base-url <url>] [--timeout-ms <ms>] [--json <path>]",
    "  node pkgs/id-explorer/platforms/e2e/live/live_deployment_e2e.mjs --help",
    "",
    "Options:",
    `  --base-url <url>    Target http(s) origin (default: LIVE_BASE_URL or ${DEFAULT_LIVE_BASE_URL}).`,
    `  --timeout-ms <ms>   Per-navigation/wait timeout in ms (integer >= 1000, default: ${DEFAULT_TIMEOUT_MS}).`,
    "  --json <path>       Write structured id.vm-live-e2e-report/v1 JSON report.",
    "  --help              Show this usage message and exit 0.",
    "",
    "Exit codes:",
    "  0  All live checks passed (total > 0, failed == 0, skipped == 0)",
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

export async function runLiveE2E({ baseUrl, timeoutMs = DEFAULT_TIMEOUT_MS }) {
  const startedAt = new Date().toISOString();
  const results = [];
  let liveVersion = null;

  await runCheck(
    results,
    "ORA-LIVE-VERSION",
    "GET /version returns HTTP 200 JSON with fresh deployed version SHA (not stale 7d4ac7130)",
    async () => {
      const url = `${baseUrl}/version`;
      const resp = await fetch(url, {
        headers: { accept: "application/json" },
        signal: AbortSignal.timeout(timeoutMs),
      });
      assertCondition(resp.status === 200, `GET ${url} returned HTTP ${resp.status} (expected 200)`);
      const body = await resp.json();
      assertCondition(
        body && typeof body === "object" && typeof body.version === "string",
        `GET ${url} JSON missing string 'version' field: ${JSON.stringify(body)}`,
      );
      const sha = body.version.trim();
      assertCondition(
        /^[0-9a-f]{7,40}$/i.test(sha),
        `GET ${url} version '${sha}' is not a valid git commit SHA`,
      );
      assertCondition(
        !sha.toLowerCase().startsWith(STALE_VERSION_PREFIX),
        `GET ${url} returned stale pre-deploy version '${sha}' (starts with ${STALE_VERSION_PREFIX})`,
      );
      liveVersion = sha;
      return { url, status: resp.status, version: sha };
    },
  );

  const { browser } = await launchHeadlessChrome();
  try {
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
        try {
          const routes = ["/try/runtimes/v1/", "/try/platforms/"];
          for (const route of routes) {
            // 3a. Bare preview
            const bareUrl = `${baseUrl}${route}`;
            const bareResp = await page.goto(bareUrl, {
              waitUntil: "networkidle",
              timeout: timeoutMs,
            });
            assertCondition(bareResp && bareResp.status() === 200, `${bareUrl}: HTTP ${bareResp?.status()}`);
            const bareErrorText = ((await page.textContent("#error")) || "").trim();
            assertCondition(
              bareErrorText.includes("Choose a runtime preview in Launchpad"),
              `${bareUrl}: expected guidance text in #error, got '${bareErrorText}'`,
            );
            assertCondition(
              !FORBIDDEN_GENERIC_BADGE_RE.test(await page.innerText("body")),
              `${bareUrl}: forbidden generic platform wording`,
            );

            // 3b. Cartridge machine previews: chip-8 & wasm-4
            for (const machineId of ["chip-8", "wasm-4"]) {
              const url = `${baseUrl}${route}?id=${machineId}`;
              const resp = await page.goto(url, { waitUntil: "networkidle", timeout: timeoutMs });
              assertCondition(resp && resp.status() === 200, `${url}: HTTP ${resp?.status()}`);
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
                /Not an ID\/Roc app platform/i.test(cls.text),
                `${url}: missing 'Not an ID/Roc app platform' disclosure in '${cls.text}'`,
              );
              assertCondition(
                !FORBIDDEN_GENERIC_BADGE_RE.test(await page.innerText("body")),
                `${url}: forbidden generic platform wording`,
              );
            }

            // 3c. Genuine ID/Roc app platform negative control: roc-world
            const rocUrl = `${baseUrl}${route}?id=roc-world`;
            const rocResp = await page.goto(rocUrl, { waitUntil: "networkidle", timeout: timeoutMs });
            assertCondition(rocResp && rocResp.status() === 200, `${rocUrl}: HTTP ${rocResp?.status()}`);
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

            mon.assertClean(route);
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

    // 4. System cabinets: chip8, wasm4, nes, gba, pico8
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
            const resp = await page.goto(url, { waitUntil: "networkidle", timeout: timeoutMs });
            assertCondition(resp && resp.status() === 200, `${url}: HTTP ${resp?.status()}`);
            await page.waitForSelector('body[data-state="ready"]', { timeout: timeoutMs });

            // Exercise the Step control to confirm real runtime interaction without JS/WASM/CSP errors.
            await page.waitForSelector("#btn-step", { timeout: timeoutMs });
            await page.click("#btn-step");
            await page.waitForTimeout(150);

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
                cartridgeCount: document.querySelectorAll("#cartridge-list li").length,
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
              target.headingRe.test(dom.heading),
              `${url}: heading '${dom.heading}' did not match ${target.headingRe}`,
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
              missingSystems.length === 0,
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
              dom.statusText.length > 0 && !/invalid console route|failed to load/i.test(dom.statusText),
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
              release === "unknown" || (measured && /^[a-f0-9]{40}$/i.test(release)),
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
    summary: {
      total,
      passed,
      failed,
      skipped,
      ok: total > 0 && failed === 0 && skipped === 0,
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
