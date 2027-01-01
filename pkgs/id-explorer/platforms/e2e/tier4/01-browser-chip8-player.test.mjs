// Tier 4 — Real-World End-User Playwright Scenarios S01–S03: CHIP-8 Browser Player (#31013).
// Launches an ephemeral 127.0.0.1:0 static explorer server and real headless Google Chrome
// via Playwright against /try/player/?app=chip8 using the genuine Roc-compiled chip8-web.wasm
// binary (staged in repo if built, or compiled once into an isolated /tmp build dir from the
// target repo's unmodified pkgs/id/apps/chip8/game/Game.roc and cleaned up in after()).

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test, { after, before } from "node:test";
import { resolveOrBuildChip8WebWasm } from "../helpers/chip8-host.mjs";
import {
  getRepoRoot,
  launchHeadlessChrome,
  oracleName,
  startStaticExplorerServer,
} from "../helpers/env.mjs";

const COSMAC_LABELS = ["1", "2", "3", "C", "4", "5", "6", "D", "7", "8", "9", "E", "A", "0", "B", "F"];
const COSMAC_KEYS = ["1", "2", "3", "c", "4", "5", "6", "d", "7", "8", "9", "e", "a", "0", "b", "f"];
const MIN_TOUCH_TARGET_PX = 44;

let chip8WasmBytes = null;
let server = null;
let browser = null;

async function openChip8PlayerPage(viewport) {
  const context = await browser.newContext({ viewport });
  const page = await context.newPage();
  const pageErrors = [];
  page.on("pageerror", (err) => pageErrors.push(err instanceof Error ? err.message : String(err)));

  await page.route("**/try/player/apps/chip8-web.wasm", async (route) => {
    await route.fulfill({
      status: 200,
      contentType: "application/wasm",
      headers: { "Cache-Control": "no-store" },
      body: chip8WasmBytes,
    });
  });

  const resp = await page.goto(`${server.origin}/try/player/?app=chip8`, {
    waitUntil: "domcontentloaded",
    timeout: 15000,
  });
  assert.equal(resp.status(), 200, "GET /try/player/?app=chip8 must return HTTP 200");
  await page.waitForSelector('body[data-state="ready"]', { timeout: 15000 });
  await page.waitForSelector("#keys.chip8-debugger .chip8-hex-keypad button", { timeout: 10000 });
  return { context, page, pageErrors };
}

before(async () => {
  chip8WasmBytes = resolveOrBuildChip8WebWasm(getRepoRoot());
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
    "S01 CHIP-8 player desktop session (1280x800): 4x4 COSMAC keypad, toolbar, live VM state updates, >=44px targets, zero pageerrors",
  ),
  async () => {
    const { context, page, pageErrors } = await openChip8PlayerPage({ width: 1280, height: 800 });
    try {
      assert.equal(await page.title(), "CHIP-8 VM");

      // Verify exact 16 COSMAC hex keypad buttons & data-key order.
      const keypadInfo = await page.locator(".chip8-hex-keypad button").evaluateAll((nodes) =>
        nodes.map((n) => {
          const r = n.getBoundingClientRect();
          return {
            text: n.textContent?.trim(),
            key: n.dataset.key,
            ariaLabel: n.getAttribute("aria-label"),
            width: r.width,
            height: r.height,
          };
        }),
      );
      assert.equal(keypadInfo.length, 16, "expected 16 hex keypad buttons");
      assert.deepEqual(
        keypadInfo.map((b) => b.text),
        COSMAC_LABELS,
        "hex keypad buttons must follow exact COSMAC 4x4 layout order",
      );
      assert.deepEqual(
        keypadInfo.map((b) => b.key),
        COSMAC_KEYS,
      );
      for (const btn of keypadInfo) {
        assert.ok(
          btn.width >= MIN_TOUCH_TARGET_PX && btn.height >= MIN_TOUCH_TARGET_PX,
          `hex button ${btn.text} too small: ${btn.width.toFixed(1)}x${btn.height.toFixed(1)}px`,
        );
      }

      // Verify toolbar buttons: Step, Run 4, Load example.
      const toolbarInfo = await page.locator(".chip8-toolbar button").evaluateAll((nodes) =>
        nodes.map((n) => ({
          key: n.dataset.key,
          text: n.textContent?.trim(),
          width: n.getBoundingClientRect().width,
          height: n.getBoundingClientRect().height,
        })),
      );
      assert.deepEqual(
        toolbarInfo.map((b) => [b.key, b.text]),
        [
          ["step", "Step"],
          ["frame", "Run 4"],
          ["sample", "Load example"],
        ],
      );
      for (const btn of toolbarInfo) {
        assert.ok(
          btn.width >= MIN_TOUCH_TARGET_PX && btn.height >= MIN_TOUCH_TARGET_PX,
          `toolbar button ${btn.text} too small: ${btn.width.toFixed(1)}x${btn.height.toFixed(1)}px`,
        );
      }

      // Verify live #chip8-state-summary updates across Load example, Step, Run 4, and keypad taps.
      const summaryLoc = page.locator('#chip8-state-summary[role="status"]');
      assert.equal(await summaryLoc.isVisible(), true, "#chip8-state-summary must be visible");
      const parseCycles = (txt) => {
        const m = /Cycles\s+(\d+)/.exec(txt);
        assert.ok(m, `expected 'Cycles <n>' in #chip8-state-summary, got: ${JSON.stringify(txt)}`);
        return Number(m[1]);
      };

      const initialSummary = (await summaryLoc.textContent())?.trim() ?? "";
      assert.match(initialSummary, /^PC 0x[0-9A-F]{4} · Cycles \d+ · DT \d+ · ST \d+ · SP \d+ · /);

      await page.locator('.chip8-toolbar button[data-key="sample"]').click();
      const afterSample = (await summaryLoc.textContent())?.trim() ?? "";
      const cSample = parseCycles(afterSample);

      await page.locator('.chip8-toolbar button[data-key="step"]').click();
      const afterStep = (await summaryLoc.textContent())?.trim() ?? "";
      assert.equal(parseCycles(afterStep), cSample + 1, "Step must advance VM by 1 cycle");

      await page.locator('.chip8-toolbar button[data-key="frame"]').click();
      const afterRun4 = (await summaryLoc.textContent())?.trim() ?? "";
      assert.equal(parseCycles(afterRun4), cSample + 5, "Run 4 must advance VM by 4 cycles");

      let expectedCycles = cSample + 5;
      for (const hexKey of ["1", "5", "a", "f"]) {
        await page.locator(`.chip8-hex-keypad button[data-key="${hexKey}"]`).click();
        expectedCycles += 1;
        const nextText = (await summaryLoc.textContent())?.trim() ?? "";
        assert.equal(
          parseCycles(nextText),
          expectedCycles,
          `hex key '${hexKey}' tap must step the live CHIP-8 VM`,
        );
      }

      assert.deepEqual(pageErrors, [], `unexpected pageerrors: ${pageErrors.join("; ")}`);
    } finally {
      await context.close();
    }
  },
);

test(
  oracleName(
    "ORA-UI-BROWSER",
    "S02 CHIP-8 visible ROM input rejects malformed hex non-destructively and loads valid hex ROM cleanly",
  ),
  async () => {
    const { context, page, pageErrors } = await openChip8PlayerPage({ width: 1280, height: 800 });
    try {
      const summaryLoc = page.locator("#chip8-state-summary");
      const romInput = page.locator("#chip8-rom-hex");
      const romSubmit = page.locator(".chip8-rom-load");
      const romError = page.locator('#chip8-rom-error[role="alert"]');

      await page.locator('.chip8-toolbar button[data-key="sample"]').click();
      await page.locator('.chip8-toolbar button[data-key="step"]').click();
      const beforeSummary = (await summaryLoc.textContent())?.trim() ?? "";
      assert.match(beforeSummary, /^PC 0x[0-9A-F]{4} · Cycles \d+/);

      // 1. Non-hex garbage ("ZZZZ") MUST fail closed without mutating VM state.
      await romInput.fill("ZZZZ");
      await romSubmit.click();
      const err1 = (await romError.textContent())?.trim() ?? "";
      assert.ok(err1.length > 0, "malformed 'ZZZZ' must display error in #chip8-rom-error");
      assert.equal(await romInput.getAttribute("aria-invalid"), "true");
      assert.equal(
        (await summaryLoc.textContent())?.trim(),
        beforeSummary,
        "invalid hex 'ZZZZ' must leave live VM state untouched",
      );

      // 2. Odd-length hex ("00E") MUST also fail closed without mutating VM state.
      await romInput.fill("00E");
      await romSubmit.click();
      const err2 = (await romError.textContent())?.trim() ?? "";
      assert.ok(err2.length > 0, "odd-length '00E' must display error in #chip8-rom-error");
      assert.equal(await romInput.getAttribute("aria-invalid"), "true");
      assert.equal(
        (await summaryLoc.textContent())?.trim(),
        beforeSummary,
        "odd-length hex '00E' must leave live VM state untouched",
      );

      // 3. Valid minimal CHIP-8 ROM hex clears error & aria-invalid and executes cleanly.
      await romInput.fill("00E06004610EA212D014");
      await romSubmit.click();
      assert.equal((await romError.textContent())?.trim() ?? "", "", "valid ROM must clear #chip8-rom-error");
      assert.equal(await romInput.getAttribute("aria-invalid"), null, "valid ROM must clear aria-invalid");

      const afterLoad = (await summaryLoc.textContent())?.trim() ?? "";
      assert.match(afterLoad, /^PC 0x0200 · Cycles 0 · /);

      await page.locator('.chip8-toolbar button[data-key="step"]').click();
      const afterStep = (await summaryLoc.textContent())?.trim() ?? "";
      assert.match(afterStep, /^PC 0x0202 · Cycles 1 · /);

      assert.deepEqual(pageErrors, [], `unexpected pageerrors: ${pageErrors.join("; ")}`);
    } finally {
      await context.close();
    }
  },
);

test(
  oracleName(
    "ORA-UI-BROWSER",
    "S03 CHIP-8 player responsive mobile layout audit (360x640 and 390x844): zero horizontal overflow, zero overlaps, >=44px targets",
  ),
  async () => {
    for (const viewport of [
      { width: 360, height: 640 },
      { width: 390, height: 844 },
    ]) {
      const label = `${viewport.width}x${viewport.height}`;
      const { context, page, pageErrors } = await openChip8PlayerPage(viewport);
      try {
        const audit = await page.evaluate(() => {
          const keysEl = document.querySelector("#keys.chip8-debugger");
          const kr = keysEl?.getBoundingClientRect();
          const overflow = {
            scrollWidth: document.documentElement.scrollWidth,
            clientWidth: document.documentElement.clientWidth,
            bodyScrollWidth: document.body?.scrollWidth ?? 0,
            bodyClientWidth: document.body?.clientWidth ?? 0,
          };
          const keysRect = kr
            ? { left: kr.left, right: kr.right, width: kr.width, height: kr.height }
            : null;
          const selectors = [
            ".chip8-toolbar button",
            ".chip8-hex-keypad button",
            ".chip8-rom-form input",
            ".chip8-rom-load",
          ];
          const boxes = [];
          for (const sel of selectors) {
            for (const el of document.querySelectorAll(sel)) {
              const r = el.getBoundingClientRect();
              boxes.push({
                label: el.id || el.dataset?.key || el.textContent?.trim() || el.tagName,
                sel,
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
                width: r.width,
                height: r.height,
              });
            }
          }
          const overlaps = [];
          for (let i = 0; i < boxes.length; i += 1) {
            for (let j = i + 1; j < boxes.length; j += 1) {
              const a = boxes[i];
              const b = boxes[j];
              const xOverlap = a.left < b.right - 0.5 && a.right > b.left + 0.5;
              const yOverlap = a.top < b.bottom - 0.5 && a.bottom > b.top + 0.5;
              if (xOverlap && yOverlap) {
                overlaps.push(`${a.label} (${a.sel}) overlaps ${b.label} (${b.sel})`);
              }
            }
          }
          return { overflow, keysRect, boxes, overlaps };
        });

        assert.ok(
          audit.overflow.scrollWidth <= audit.overflow.clientWidth,
          `${label}: documentElement horizontal overflow detected (scrollWidth=${audit.overflow.scrollWidth} > clientWidth=${audit.overflow.clientWidth})`,
        );
        assert.ok(
          audit.overflow.bodyScrollWidth <= viewport.width,
          `${label}: clipped body horizontal overflow detected (body.scrollWidth=${audit.overflow.bodyScrollWidth} > viewport=${viewport.width})`,
        );
        assert.ok(
          audit.keysRect !== null &&
            audit.keysRect.left >= -0.5 &&
            audit.keysRect.right <= viewport.width + 0.5,
          `${label}: #keys.chip8-debugger escapes viewport horizontally (left=${audit.keysRect?.left?.toFixed(1)}, right=${audit.keysRect?.right?.toFixed(1)}, viewport=${viewport.width})`,
        );
        assert.equal(
          audit.boxes.length,
          21,
          `${label}: expected 21 interactive CHIP-8 debugger controls (3 toolbar + 16 hex + 1 input + 1 load), got ${audit.boxes.length}`,
        );
        assert.deepEqual(
          audit.overlaps,
          [],
          `${label}: overlapping interactive controls:\n${audit.overlaps.join("\n")}`,
        );
        for (const box of audit.boxes) {
          assert.ok(
            box.left >= -0.5 && box.right <= viewport.width + 0.5,
            `${label}: control '${box.label}' (${box.sel}) clipped/overflows viewport horizontally (left=${box.left.toFixed(1)}, right=${box.right.toFixed(1)}, viewport=${viewport.width})`,
          );
          assert.ok(
            box.width >= MIN_TOUCH_TARGET_PX && box.height >= MIN_TOUCH_TARGET_PX,
            `${label}: touch target '${box.label}' (${box.sel}) < 44px (${box.width.toFixed(1)}x${box.height.toFixed(1)}px)`,
          );
        }
        assert.deepEqual(pageErrors, [], `${label}: unexpected pageerrors: ${pageErrors.join("; ")}`);
      } finally {
        await context.close();
      }
    }
  },
);

test(
  oracleName("ORA-UI-BROWSER", "CHIP-8 pinned cabinet, preview, reset and independent timer tick (#31684)"),
  async () => {
    for (const width of [360, 390, 1280]) {
      const context = await browser.newContext({ viewport: { width, height: 800 } });
      try {
        const page = await context.newPage();
        const errors = [];
        page.on("pageerror", (error) => errors.push(error.message));
        await page.route("**/try/player/apps/chip8-web.wasm", (route) =>
          route.fulfill({ status: 200, contentType: "application/wasm", body: chip8WasmBytes }),
        );
        // build-starter.sh ships exactly this public module under /try/src/.
        // Keep the shared static server's blanket denial of source files.
        const boardSpecs = readFileSync(new URL("../../../src/board-specs.mjs", import.meta.url));
        if (process.env.ID_OWNED_PLAYER) {
          assert.deepEqual(
            readFileSync(new URL("../../../built/try/src/board-specs.mjs", import.meta.url)),
            boardSpecs,
            "the staged cabinet must ship the same board definitions",
          );
        }
        await page.route(server.origin + "/try/src/board-specs.mjs", route =>
          route.fulfill({ status: 200, contentType: "text/javascript", body: boardSpecs }),
        );
        const url = `${server.origin}/try/system/chip8/cart/base-smoke/?sha256=96c546d1ecc5`;
        await page.goto(url, { waitUntil: "domcontentloaded" });
        const state = page.locator("#chip8-state");
        await page.waitForFunction(() => document.querySelector("#chip8-state")?.textContent.includes("Cycles "));
        await page.click("#btn-pause");
        const paused = await state.textContent();
        const choice = page.locator("#chip8-choice");
        const first = await choice.inputValue();
        await page.click("#chip8-next");
        assert.notEqual(await choice.inputValue(), first);
        await page.click("#chip8-prev");
        assert.equal(await choice.inputValue(), first);
        assert.equal(await state.textContent(), paused);
        assert.equal(page.url(), url);

        // V0 = 9, DT = V0, ST = V0, jump to self. No third-party ROM data.
        const input = page.locator("#cartridge-file-input");
        const file = (name, bytes) => ({ name, mimeType: "application/octet-stream", buffer: Buffer.from(bytes) });
        await input.setInputFiles(file("timer.ch8", [0x60, 9, 0xf0, 0x15, 0xf0, 0x18, 0x12, 6]));
        await page.waitForFunction(() => document.querySelector("#chip8-state")?.textContent.includes("timer.ch8"));
        await page.click("#btn-reset");
        const reset = await state.textContent();
        assert.match(reset, /timer\.ch8.*chip8.*Paused.*PC 0x0200.*Cycles 0.*Delay 0.*Sound 0/);
        for (let i = 0; i < 3; i++) await page.click("#btn-step-instr");
        assert.match(await state.textContent(), /PC 0x0206.*Cycles 3.*Delay 9.*Sound 9/);
        await page.click("#btn-tick");
        const ticked = await state.textContent();
        assert.match(ticked, /PC 0x0206.*Cycles 3.*Delay 8.*Sound 8/);
        await page.evaluate(() => new Promise((resolve) => setTimeout(resolve, 100)));
        assert.equal(await state.textContent(), ticked, "paused VM must not receive background ticks");
        await input.setInputFiles(file("empty.ch8", []));
        await page.waitForFunction(() => document.querySelector("#console-status")?.textContent.includes("rejected"));
        assert.equal(await state.textContent(), ticked, "empty upload must preserve inserted cartridge");
        await page.click("#btn-reset");
        assert.equal(await state.textContent(), reset);
        await page.click("#btn-eject");
        assert.equal(await state.textContent(), "No cartridge inserted");
        assert.equal(await page.isDisabled("#btn-tick"), true);
        await choice.selectOption("chip8/base-smoke");
        await page.click("#chip8-insert");
        await page.waitForFunction(() => document.querySelector("#chip8-state")?.textContent.includes("Cycles "));
        assert.match(page.url(), /\/chip8\/cart\/base-smoke\/\?sha256=96c546d1ecc5[a-f0-9]{52}$/);
        await page.reload({ waitUntil: "domcontentloaded" });
        await page.waitForFunction(() => document.querySelector("#chip8-state")?.textContent.includes("Cycles "));
        for (const selector of ["#chip8-choice", "#chip8-next", "#chip8-insert", "#btn-tick"]) {
          const box = await page.locator(selector).boundingBox();
          assert.ok(box && box.width >= 44 && box.height >= 44 && box.x >= 0 && box.x + box.width <= width + 0.5,
            `${width}px: ${selector} must be a visible, reachable touch target`);
        }
        assert.deepEqual(errors, []);
      } finally {
        await context.close();
      }
    }
  },
);
