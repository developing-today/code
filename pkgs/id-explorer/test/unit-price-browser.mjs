// Run after build-starter.sh in starter-tools.nix with browser=true.
// Oracle: the packaged stable id opens the Unit Price guest at a phone-width
// viewport; comparing the README's packages shows the lower per-unit price.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

if (process.argv.length !== 2) throw new Error("usage: node test/unit-price-browser.mjs");
const base = "https://id.test/try/player/";
const catalog = JSON.parse(await readFile("built/try/player/catalog.json", "utf8"));
assert.ok(catalog.some(app => app.id === "unit-price" && app.title === "Unit Price"), "stable packaged app id");
const assets = {
  async fetch(req) {
    assert.ok(req.url.startsWith(base), req.url);
    const path = new URL(req.url).pathname;
    const file = "built" + (path.endsWith("/") ? path + "index.html" : path);
    const mime = { html: "text/html", mjs: "text/javascript", css: "text/css", wasm: "application/wasm", json: "application/json" };
    return new Response(await readFile(file), { headers: { "content-type": mime[file.split(".").pop()] } });
  },
};
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  const page = await browser.newPage({ hasTouch: true, viewport: { width: 360, height: 820 } });
  page.setDefaultTimeout(8000);
  const errors = [], wasm = [];
  page.on("pageerror", err => errors.push(err.message));
  await page.route("**/*", async route => {
    const url = route.request().url();
    try {
      if (url.endsWith(".wasm")) wasm.push(url);
      const response = await starterResponse(new Request(url), assets);
      await route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers), body: Buffer.from(await response.arrayBuffer()) });
    } catch (error) {
      errors.push(url + " · " + error.message);
      await route.abort();
    }
  });
  await page.goto(base + "?app=unit-price");
  await page.waitForSelector('body[data-state="ready"]');
  assert.equal(await page.textContent("#title"), "Unit Price");
  assert.deepEqual(wasm, [base + "apps/unit-price-web.wasm"]);
  await page.fill("#command", "compare 6 3 8 2");
  await page.press("#command", "Enter");
  const surface = page.locator("#surface");
  await surface.getByText("A costs less per unit", { exact: true }).waitFor();
  assert.match(await surface.innerText(), /A costs \$2\.0000 per unit/);
  assert.match(await surface.innerText(), /B costs \$4\.0000 per unit/);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "narrow viewport overflow");
  assert.deepEqual(errors, []);
  console.log("Verified packaged Unit Price comparison at 360px");
  await page.close();
} finally {
  await browser.close();
}
