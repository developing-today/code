// Exercise the public first-party guest with only the candidate command pad.
// The disposable contexts block service workers and every HTTP write.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";

const origin = "https://id-launchpad.developing-today.workers.dev";
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const touch of [false, true]) {
    const context = await browser.newContext({
      hasTouch: touch,
      viewport: touch ? { width: 360, height: 720 } : { width: 1160, height: 780 },
      serviceWorkers: "block",
    });
    try {
      await context.route("**/*", route => route.request().method() === "GET" ? route.continue() : route.abort());
      await context.route(origin + "/try/player/commands.mjs", route => route.fulfill({
        contentType: "text/javascript", path: "player/commands.mjs",
      }));
      await context.addInitScript(() => {
        const buttons = Array.from({ length: 17 }, () => ({ pressed: false, touched: false, value: 0 }));
        Object.defineProperty(navigator, "getGamepads", {
          configurable: true,
          value: () => [{ connected: true, mapping: "standard", buttons, axes: [0, 0] }],
        });
        window.setBubbleTestButton = (index, pressed) => {
          buttons[index] = { pressed, touched: pressed, value: Number(pressed) };
        };
      });
      const page = await context.newPage();
      const errors = [];
      page.on("pageerror", error => errors.push(error.message));
      await page.goto(origin + "/try/player/?app=bubble-keep", { waitUntil: "domcontentloaded" });
      await page.locator('body[data-state="ready"]').waitFor({ timeout: 30000 });
      const jump = page.getByRole("button", { name: "Jump", exact: true });
      const bubble = page.getByRole("button", { name: "Bubble", exact: true });
      const guestPause = page.getByRole("button", { name: "Pause / resume", exact: true });
      const press = button => touch ? button.tap() : button.click();
      const records = async () => JSON.parse(await page.locator("#records").textContent());
      const until = condition => page.waitForFunction(condition, undefined, { timeout: 5000 });
      if ((await page.locator("#pause").textContent()).trim() === "Pause") await page.locator("#pause").click();
      await press(page.locator('#keys [data-key="reset"]'));
      if ((await page.locator("#pause").textContent()).trim() === "Pause") await page.locator("#pause").click();
      assert.equal((await records()).scene.bubbles.length, 0);
      for (const key of [jump, bubble]) {
        const box = await key.boundingBox();
        assert.ok(box && box.width >= 24 && box.height >= 24, "each control has its own visible hit area");
      }
      await press(jump);
      assert.equal((await records()).scene.bubbles.length, 0, "Jump must not blow a bubble");
      await press(guestPause);
      assert.equal((await records()).paused, true);
      await press(bubble);
      assert.equal((await records()).scene.bubbles.length, 0, "the paused guest must ignore Bubble");
      await press(guestPause);
      assert.equal((await records()).paused, false);
      await press(bubble);
      await until(() => JSON.parse(document.querySelector("#records").textContent).scene.bubbles.length === 1);
      if (!touch) {
        await press(page.locator('#keys [data-key="reset"]'));
        if ((await page.locator("#pause").textContent()).trim() === "Pause") await page.locator("#pause").click();
        await page.bringToFront();
        await page.locator("#surface").focus();
        await page.evaluate(() => window.setBubbleTestButton(1, true));
        await until(() => JSON.parse(document.querySelector("#records").textContent).scene.bubbles.length === 1);
        await page.evaluate(() => window.setBubbleTestButton(1, false));
      }
      assert.deepEqual(errors, []);
    } finally {
      await context.close();
    }
  }
  console.log("BUBBLE_KEEP_BROWSER_DESKTOP_TOUCH_PAD_OK");
} finally {
  await browser.close();
}
