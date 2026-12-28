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
      let commandModuleLoaded = false;
      let padStylesLoaded = false;
      await context.route(
        url => url.origin === origin && url.pathname === "/try/player/commands.mjs",
        route => {
          commandModuleLoaded = true;
          return route.fulfill({ contentType: "text/javascript", path: "player/commands.mjs" });
        },
      );
      await context.route(
        url => url.origin === origin && url.pathname === "/try/player/player.css",
        route => {
          padStylesLoaded = true;
          return route.fulfill({ contentType: "text/css", path: "player/player.css" });
        },
      );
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
      assert.equal(commandModuleLoaded, true, "candidate command module loaded");
      assert.equal(padStylesLoaded, true, "candidate player styles loaded");
      const control = token => page.locator('#keys button[data-key="' + token + '"]');
      const jump = control("jump");
      const bubble = control("bubble");
      const guestPause = control("p");
      const press = button => touch ? button.tap() : button.click();
      const records = async () => JSON.parse(await page.locator("#records").textContent());
      const until = condition => page.waitForFunction(condition, undefined, { timeout: 5000 });
      // Host pause is only fixture setup. Activate it via its keyboard
      // path so the separately layered site header can't intercept it.
      const pauseHostClock = async () => {
        const pause = page.locator("#pause");
        if ((await pause.textContent()).trim() === "Pause") {
          await pause.focus();
          await pause.press("Enter");
          assert.equal((await pause.textContent()).trim(), "Resume");
        }
      };
      await pauseHostClock();
      assert.equal((await records()).scene.bubbles.length, 0);
      for (const [key, name] of [[jump, "Jump"], [bubble, "Bubble"]]) {
        await key.waitFor({ state: "visible" });
        const details = await key.evaluate(element => {
          const { width, height } = element.getBoundingClientRect();
          const label = element.getAttribute("aria-label");
          const text = element.textContent.trim();
          return { label, text, width, height, minWidth: getComputedStyle(element).minWidth, midway: document.body.dataset.midway, markup: element.outerHTML.slice(0, 240) };
        });
        const evidence = name + " on " + (touch ? "touch" : "desktop") + ": " + JSON.stringify(details);
        assert.equal(details.label || details.text, name, evidence);
        assert.equal(await page.getByRole("button", { name, exact: true }).count(), 1, evidence);
        assert.ok(details.width >= 44 && details.height >= 44, evidence);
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
        await pauseHostClock();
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
