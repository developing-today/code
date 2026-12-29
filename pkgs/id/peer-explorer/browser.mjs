// Usage: node browser.mjs (no arguments), after installing ID Explorer's
// dependencies and the Playwright version from pkgs/id/e2e on Fleet.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
if (process.argv.length !== 2) throw Error("usage: node browser.mjs");
const require = createRequire(new URL("../../id-explorer/package.json", import.meta.url));
const { build } = require("esbuild");
const { chromium } = require("playwright-core");
const bundle = await build({
  entryPoints: [fileURLToPath(new URL("main.ts", import.meta.url))],
  bundle: true, format: "esm", write: false,
});
const assets = new Map([
  ["/try/peers/", ["text/html", await readFile(new URL("public/index.html", import.meta.url))]],
  ["/try/peers/view.css", ["text/css", await readFile(new URL("public/view.css", import.meta.url))]],
  ["/try/peers/main.js", ["text/javascript", bundle.outputFiles[0].text]],
]);

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const width of [360, 1200]) {
    const page = await browser.newPage({ viewport: { width, height: 800 } });
    const errors = [];
    page.setDefaultTimeout(8000);
    page.on("pageerror", error => errors.push(error.message));
    await page.route("**/*", route => {
      const request = route.request();
      const url = new URL(request.url());
      const entry = assets.get(url.pathname);
      if (request.method() !== "GET" || url.origin !== "https://id.test" || !entry) {
        errors.push(request.url());
        return route.abort();
      }
      return route.fulfill({ contentType: entry[0], body: entry[1] });
    });
    async function save(selector) {
      const [download] = await Promise.all([page.waitForEvent("download"), page.click(selector)]);
      return download.path();
    }
    const summary = text => page.getByText(text, { exact: true }).waitFor();
    await page.goto("https://id.test/try/peers/");
    // Oracle: the sample has three shared changes, plus one missing from A.
    await summary("4 changes");
    await page.selectOption("#location", "B only");
    await summary("1 change");
    const missing = await save("#transfer");
    await page.selectOption("#location", "Both");
    await summary("3 changes");
    const common = await save("#transfer");
    await page.click("#reset");
    await page.setInputFiles("#first", common);
    await summary("3 changes");
    await page.setInputFiles("#second", missing);
    await summary("4 changes");
    const merged = await save("#transfer");
    await page.setInputFiles("#first", merged);
    await page.locator("#location").waitFor({state:"hidden"});
    await page.selectOption("#kind", "document.put");
    await summary("3 changes");
    await page.selectOption("#author", { index: 1 });
    await page.selectOption("#event-id", { index: 1 });
    await summary("1 change");
    const filter = await save("#save-view");
    const selected = await save("#transfer");
    const picked = JSON.parse(await readFile(selected, "utf8"));
    assert.equal(picked.object_count, 1);
    assert.equal(picked.blob_count, 1);
    await page.selectOption("#kind", "");
    await summary("4 changes");
    await page.setInputFiles("#open-view", filter);
    await summary("1 change");
    assert.deepEqual(JSON.parse(await readFile(await save("#transfer"), "utf8")), picked);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.deepEqual(errors, []);
    console.log("Verified offline exchange and exact Willow filter at", width);
    await page.close();
  }
} finally {
  await browser.close();
}
