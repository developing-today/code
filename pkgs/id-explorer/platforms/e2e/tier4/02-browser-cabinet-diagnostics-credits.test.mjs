// Tier 4 — Real-World End-User Playwright Scenarios S04–S07:
// Super Cabinet Shell (/try/super/), System Console Deep Links (/try/system/*),
// Live Mounted Diagnostics Panel (#31724), and Accessible Credits / Third-Party Notices UI.

import assert from "node:assert/strict";
import test, { after, before } from "node:test";
import {
  getRepoRoot,
  launchHeadlessChrome,
  oracleName,
  startStaticExplorerServer,
} from "../helpers/env.mjs";

const FORBIDDEN_PRIVACY_MARKERS = [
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
];

const FORBIDDEN_LICENSE_RE =
  /(?:CC-BY-NC|NC-SA|NC-ND|\b(?:A|L)?GPL(?:-\d|\s|\b)|\bSSPL\b|\bBUSL\b)/i;

let server = null;
let browser = null;

before(async () => {
  server = await startStaticExplorerServer(getRepoRoot());
  ({ browser } = await launchHeadlessChrome());
});

after(async () => {
  if (browser) {
    await browser.close();
    browser = null;
  }
  if (server) {
    await server.close();
    server = null;
  }
});

test(
  oracleName(
    "ORA-UI-BROWSER",
    "S04 /try/super/ cabinet shell renders canvas#world, header#hud, footer#controls with zero pageerrors and zero overflow at 1280x800 and 390x844",
  ),
  async () => {
    for (const viewport of [
      { width: 1280, height: 800, hasTouch: false },
      { width: 390, height: 844, hasTouch: true },
    ]) {
      const label = `${viewport.width}x${viewport.height}`;
      const context = await browser.newContext({
        viewport: { width: viewport.width, height: viewport.height },
        hasTouch: viewport.hasTouch,
      });
      const page = await context.newPage();
      const pageErrors = [];
      page.on("pageerror", (err) => pageErrors.push(err instanceof Error ? err.message : String(err)));

      try {
        const resp = await page.goto(`${server.origin}/try/super/`, {
          waitUntil: "domcontentloaded",
          timeout: 15000,
        });
        assert.equal(resp.status(), 200, `${label}: GET /try/super/ must return HTTP 200`);
        await page.waitForSelector("canvas#world", { timeout: 10000 });
        await page.waitForSelector("header#hud", { timeout: 10000 });
        await page.waitForSelector("footer#controls", { state: "attached", timeout: 10000 });
        // Allow module bootstrap to settle without blocking on absent backend APIs.
        await page.waitForTimeout(400);

        const state = await page.evaluate(() => {
          const isVisible = (el) => {
            if (!el) return false;
            const cs = getComputedStyle(el);
            if (cs.display === "none" || cs.visibility === "hidden" || Number(cs.opacity) === 0) {
              return false;
            }
            const r = el.getBoundingClientRect();
            return r.width > 0 && r.height > 0;
          };
          const rectOf = (el) => {
            if (!el) return null;
            const r = el.getBoundingClientRect();
            return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, width: r.width, height: r.height };
          };
          const canvas = document.querySelector("canvas#world");
          const hud = document.querySelector("header#hud");
          const controls = document.querySelector("footer#controls");
          const cr = rectOf(canvas);
          const hr = rectOf(hud);
          const ctr = isVisible(controls) ? rectOf(controls) : null;

          const visibleHudControls = [];
          for (const container of [hud, controls].filter(Boolean)) {
            for (const el of container.querySelectorAll('button, a, select, input, [role="button"]')) {
              if (!isVisible(el)) continue;
              const r = rectOf(el);
              visibleHudControls.push({
                label: el.id || el.getAttribute("aria-label") || el.textContent?.trim() || el.tagName,
                ...r,
              });
            }
          }

          return {
            title: document.title,
            canvasOk: Boolean(canvas && cr && cr.width > 0 && cr.height > 0),
            hudOk: Boolean(hud && hr && hr.width > 0 && hr.height > 0),
            hudRect: hr,
            controlsPresent: Boolean(controls),
            controlsRect: ctr,
            visibleHudControls,
            scrollWidth: document.documentElement.scrollWidth,
            clientWidth: document.documentElement.clientWidth,
          };
        });

        assert.equal(state.canvasOk, true, `${label}: canvas#world must render with non-zero dimensions`);
        assert.equal(state.hudOk, true, `${label}: header#hud must render visibly`);
        assert.equal(state.controlsPresent, true, `${label}: footer#controls must be present`);
        assert.ok(
          state.scrollWidth <= state.clientWidth,
          `${label}: /try/super/ horizontal overflow (scrollWidth=${state.scrollWidth} > clientWidth=${state.clientWidth})`,
        );
        assert.ok(
          state.hudRect &&
            state.hudRect.left >= -0.5 &&
            state.hudRect.right <= viewport.width + 0.5,
          `${label}: header#hud escapes viewport horizontally (left=${state.hudRect?.left?.toFixed(1)}, right=${state.hudRect?.right?.toFixed(1)}, viewport=${viewport.width})`,
        );
        if (state.controlsRect) {
          assert.ok(
            state.controlsRect.left >= -0.5 && state.controlsRect.right <= viewport.width + 0.5,
            `${label}: footer#controls escapes viewport horizontally (left=${state.controlsRect.left.toFixed(1)}, right=${state.controlsRect.right.toFixed(1)}, viewport=${viewport.width})`,
          );
        }
        for (const ctrl of state.visibleHudControls) {
          assert.ok(
            ctrl.left >= -0.5 && ctrl.right <= viewport.width + 0.5,
            `${label}: HUD control '${ctrl.label}' escapes viewport horizontally (left=${ctrl.left.toFixed(1)}, right=${ctrl.right.toFixed(1)}, viewport=${viewport.width})`,
          );
        }
        assert.deepEqual(pageErrors, [], `${label}: /try/super/ pageerrors: ${pageErrors.join("; ")}`);
      } finally {
        await context.close();
      }
    }
  },
);

test(
  oracleName(
    "ORA-UI-BROWSER",
    "S05 system console deep-link navigation (/try/system/wasm4/, /try/system/chip8/, /try/system/tic80/) renders live console UI and switching controls",
  ),
  async () => {
    const routes = [
      { systemId: "wasm4", url: `${server.origin}/try/system/wasm4/` },
      { systemId: "chip8", url: `${server.origin}/try/system/chip8/` },
      { systemId: "tic80", url: `${server.origin}/try/system/tic80/` },
    ];
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await context.newPage();
    const pageErrors = [];
    page.on("pageerror", (err) => pageErrors.push(err instanceof Error ? err.message : String(err)));

    try {
      const routeFailures = [];
      for (const item of routes) {
        const resp = await page.goto(item.url, { waitUntil: "load", timeout: 15000 });
        if (resp.status() !== 200) {
          routeFailures.push(`${item.url}: HTTP ${resp.status()} (expected 200)`);
          continue;
        }
        try {
          await page.waitForFunction(
            () =>
              (document.body?.innerText || "").trim().length > 0 &&
              Boolean(
                document.querySelector(
                  '[data-system-switcher], select[name="system"], nav[aria-label*="system" i], a[href^="/try/system/"]',
                ),
              ),
            { timeout: 1500 },
          );
        } catch {
          // Bounded wait expired; inspect actual DOM state below to report exact failure cause.
        }
        const dom = await page.evaluate(() => ({
          bodyTextLen: (document.body?.innerText || "").trim().length,
          hasSwitcher: Boolean(
            document.querySelector(
              '[data-system-switcher], select[name="system"], nav[aria-label*="system" i], a[href^="/try/system/"]',
            ),
          ),
        }));
        if (dom.bodyTextLen === 0) {
          routeFailures.push(`${item.url}: rendered empty console body`);
        }
        if (!dom.hasSwitcher) {
          routeFailures.push(`${item.url}: missing system console switcher controls`);
        }
      }

      assert.deepEqual(
        routeFailures,
        [],
        `System console browser routes not yet wired (M7 integration pending):\n${routeFailures.join("\n")}`,
      );
      assert.deepEqual(pageErrors, [], `unexpected pageerrors: ${pageErrors.join("; ")}`);
    } finally {
      await context.close();
    }
  },
);

test(
  oracleName(
    "ORA-DIAG-PRIVACY",
    "S06 live diagnostics panel (section[role='region'][aria-label='VM Performance Diagnostics']) is mounted in browser UI with unknown remote phases and zero privacy leaks",
  ),
  async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await context.newPage();
    try {
      const targets = [
        `${server.origin}/try/player/?app=chip8`,
        `${server.origin}/try/super/`,
        `${server.origin}/try/system/wasm4/`,
      ];
      let mountedText = null;
      const diagnosticsChecked = [];

      for (const url of targets) {
        const resp = await page.goto(url, { waitUntil: "load", timeout: 15000 });
        await page.waitForTimeout(300);
        const panel = page.locator('section[role="region"][aria-label="VM Performance Diagnostics"]');
        let count = await panel.count();
        if (resp.status() === 200 && count === 0) {
          const diagToggle = page.locator(
            'button:has-text("Diagnostics"), summary:has-text("Diagnostics"), [aria-label*="Diagnostics" i]',
          );
          if ((await diagToggle.count()) > 0 && (await diagToggle.first().isVisible())) {
            await diagToggle.first().click();
            await page.waitForTimeout(200);
            count = await panel.count();
          }
        }
        diagnosticsChecked.push(`${url} (HTTP ${resp.status()}, panelCount=${count})`);
        if (resp.status() === 200 && count > 0) {
          mountedText = (await panel.first().textContent()) || "";
          break;
        }
      }

      assert.ok(
        mountedText !== null,
        `Mounted diagnostics panel section[role="region"][aria-label="VM Performance Diagnostics"] not found in browser UI (M7 diagnostics-panel.mjs mount pending); checked: ${diagnosticsChecked.join("; ")}`,
      );
      assert.match(mountedText, /VM Performance Diagnostics/);
      assert.match(mountedText, /Remote State/i);
      assert.match(mountedText, /unknown/i, "unmeasured local remote phases must display literal 'unknown'");
      for (const forbidden of FORBIDDEN_PRIVACY_MARKERS) {
        assert.equal(
          mountedText.includes(forbidden),
          false,
          `forbidden privacy marker '${forbidden}' leaked into diagnostics panel DOM`,
        );
      }
    } finally {
      await context.close();
    }
  },
);

test(
  oracleName(
    "ORA-LIC-POLICY",
    "S07 accessible Third-Party Credits & License Notices UI surfaces verified CC0-1.0/MIT attributions with zero NC/GPL text",
  ),
  async () => {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await context.newPage();
    try {
      const surfaces = [
        `${server.origin}/try/super/`,
        `${server.origin}/try/player/?app=chip8`,
        `${server.origin}/try/system/wasm4/`,
      ];
      let noticesText = null;
      const checked = [];

      for (const url of surfaces) {
        const resp = await page.goto(url, { waitUntil: "load", timeout: 15000 });
        await page.waitForTimeout(300);

        const landmark = page.locator(
          '[aria-label*="Third-Party" i], [aria-label*="License Notice" i], [aria-label*="Credits" i], [data-notices-panel]',
        );
        const trigger = page.locator(
          'button:has-text("Credits"), button:has-text("Licenses"), button:has-text("Third-Party"), a:has-text("Third-Party"), a:has-text("Notices"), summary:has-text("Notices"), summary:has-text("Licenses")',
        );

        const lCount = await landmark.count();
        const tCount = await trigger.count();
        checked.push(`${url} (HTTP ${resp.status()}, landmarks=${lCount}, triggers=${tCount})`);

        if (resp.status() !== 200) continue;

        let existingText = "";
        if (lCount > 0 && (await landmark.first().isVisible())) {
          existingText = ((await landmark.first().textContent()) || "").trim();
        }
        if (existingText.length > 0) {
          noticesText = existingText;
          break;
        }

        if (tCount > 0 && (await trigger.first().isVisible())) {
          await trigger.first().click();
          await page.waitForTimeout(200);
        }
        if ((await landmark.count()) > 0) {
          const textAfter = ((await landmark.first().textContent()) || "").trim();
          if (textAfter.length > 0) {
            noticesText = textAfter;
            break;
          }
        }
      }

      assert.ok(
        noticesText !== null && noticesText.trim().length > 0,
        `Accessible Third-Party Credits / License Notices UI not yet mounted in /try/super/, /try/player/, or /try/system/wasm4/ (M7 UI integration pending); checked: ${checked.join("; ")}`,
      );
      assert.match(noticesText, /CC0-1\.0/, "credits/notices UI must attribute CC0-1.0 CHIP-8 cartridges");
      assert.match(noticesText, /\bMIT\b/, "credits/notices UI must attribute MIT adapters/runtimes");
      assert.equal(
        FORBIDDEN_LICENSE_RE.test(noticesText),
        false,
        "credits/notices UI must not contain NC or GPL-family licenses",
      );
    } finally {
      await context.close();
    }
  },
);
