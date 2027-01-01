// Usage: node test-apk-cabinets.mjs (no arguments). CABINET_ROOT is the
// extracted release APK directory. Oracle: its bundled registry, first-party
// fixtures, visible notices and the console's actual save/restore controls.
// Runs in Chromium. Device WebView rendering is a separate measurement.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

if (process.argv.length !== 2) throw Error("usage: node test-apk-cabinets.mjs");
const root = resolve(process.env.CABINET_ROOT);
const require = createRequire(join(root, "package.json"));
const { chromium } = require("playwright-core");
const files = join(root, "assets", "try");
const index = new Set((await readFile("cartridge-assets.txt", "utf8")).trim().split("\n"));
const { BUILTIN_SYSTEMS } = await import(pathToFileURL(join(files, "platforms/system-registry.mjs")));
assert.equal(new Set(BUILTIN_SYSTEMS.map(s => s.systemId)).size, 25);
const origin = "https://cartridges.invalid";
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
const failed = [];
try {
  console.log("Chromium", browser.version());
  for (const { systemId } of BUILTIN_SYSTEMS) {
    const page = await browser.newPage({ hasTouch: true, serviceWorkers: "block" });
    const errors = [];
    page.on("pageerror", err => errors.push(err.message));
    await page.route("**/*", async route => {
      const req = route.request();
      const u = new URL(req.url());
      const pagePath = "/try/system/" + systemId + "/";
      const path = u.pathname === pagePath ? "system/index.html" : u.pathname.slice(5);
      if (u.origin !== origin || !u.pathname.startsWith("/try/") || u.search ||
          req.method() !== "GET" || !index.has(path)) {
        return route.fulfill({ status: 404, body: "" });
      }
      const type = { mjs: "text/javascript", html: "text/html", css: "text/css", json: "application/json",
        wasm: "application/wasm", svg: "image/svg+xml" }[path.split(".").at(-1)] || "application/octet-stream";
      return route.fulfill({ path: join(files, path), contentType: type });
    });
    try {
      await page.goto(origin + "/try/system/" + systemId + "/");
      await page.waitForSelector('body[data-state="ready"]', { timeout: 15000 });
      const status = page.locator("#console-status");
      assert.equal(await status.getAttribute("data-mode"), "supported", await status.innerText());
      await page.waitForSelector("[data-first-load-notice]", { state: "attached", timeout: 3000 });
      assert.ok(await page.locator("#notices-mount .notice-license-text").count() > 0);
      assert.equal(await page.locator("#system-select").inputValue(), systemId);
      const result = await page.evaluate(() => {
        const click = name => {
          document.getElementById("btn-" + name).click();
          return document.getElementById("console-status").textContent;
        };
        click("pause");
        const canvas = document.getElementById("vm-screen");
        const ctx = canvas.getContext("2d");
        const pixels = canvas.toDataURL();
        const saved = click("save");
        // A saved-status string alone also passes if the step button is disconnected.
        // Observe the actual redraw, including turn-based guests waiting for input.
        const paint = ctx.putImageData;
        let draws = 0;
        ctx.putImageData = function (...args) {
          draws++;
          return paint.apply(this, args);
        };
        try {
          click("step");
        } finally {
          ctx.putImageData = paint;
        }
        const mode = document.getElementById("console-status").dataset.mode;
        const restored = click("restore");
        return { saved, mode, restored, draws, identical: pixels === canvas.toDataURL() };
      });
      assert.match(result.saved, /^Saved state /);
      assert.equal(result.mode, "supported");
      assert.equal(result.draws, 1, "step must paint the current guest frame");
      assert.equal(result.identical, true, "restore must reproduce the saved pixels");
      assert.equal(result.restored, "Restored saved state.");
      assert.deepEqual(errors, []);
      console.log(systemId, "loaded, attributed, saved, stepped and restored");
    } catch (error) {
      console.error(systemId, error.message, errors);
      failed.push(systemId);
    } finally {
      await page.close();
    }
  }
} finally {
  await browser.close();
}
assert.deepEqual(failed, [], "APK cabinet playback failures: " + failed.join(", "));
