// Run after build-starter.sh in starter-tools.nix with browser=true.
// Oracle: the packaged stable id opens the Unit Price guest at a phone-width
// viewport; comparing the README's packages shows the lower per-unit price.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { execFileSync } from "node:child_process";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

if (process.argv.length !== 2) throw new Error("usage: node test/unit-price-browser.mjs");
// Resolve the target checkout, never the hosting Fleet workflow's GITHUB_SHA.
const candidateSha = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
assert.match(candidateSha, /^[0-9a-f]{40}$/, "candidate must be the target checkout SHA");
if (process.env.ID_CANDIDATE_SHA) {
  assert.equal(process.env.ID_CANDIDATE_SHA, candidateSha, "candidate SHA must match the target checkout");
}
const appId = "unit-price";
const base = "https://id.test/try/player/";
// The packaged player statically imports modules outside /try/player/
// (player.mjs imports ../community/target.mjs, copied by build-starter.sh
// under built/try/community/), so the mock asset binding must model the
// whole same-origin /try/ tree, as test/browser.mjs does — asserting the
// /try/player/ prefix rejects that import and the player never readies.
const assetRoot = "https://id.test/try/";
const catalog = JSON.parse(await readFile("built/try/player/catalog.json", "utf8"));
assert.ok(catalog.some(app => app.id === appId && app.title === "Unit Price"), "stable packaged app id: " + appId);
const assets = {
  async fetch(req) {
    assert.ok(req.url.startsWith(assetRoot), req.url);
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
  await page.goto(base + "?app=" + encodeURIComponent(appId));
  try {
    await page.waitForSelector('body[data-state="ready"]');
  } catch (error) {
    // Surface the collected asset/page errors: a bare timeout here hid the
    // cause of both merge-run failures this test gate reported (#25831).
    throw new Error("packaged player never reached ready: " + error.message +
      (errors.length ? " · errors: " + errors.join(" · ") : " · no page errors collected"), { cause: error });
  }
  assert.equal(await page.textContent("#title"), "Unit Price");
  assert.deepEqual(wasm, [base + "apps/" + appId + "-web.wasm"]);
  await page.fill("#command", "compare 3.75 12 6.50 24");
  await page.press("#command", "Enter");
  const surface = page.locator("#surface");
  await surface.getByText("B costs less per unit", { exact: true }).waitFor();
  const visible = await surface.innerText();
  assert.ok(visible.includes("B costs less per unit"), visible);
  assert.ok(visible.includes("A costs $0.3125 per unit"), visible);
  assert.ok(visible.includes("B costs $0.2708 per unit"), visible);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "narrow viewport overflow");
  assert.deepEqual(errors, []);
  console.log("Verified packaged Unit Price comparison at 360px", JSON.stringify({ candidateSha, appId }));
  await page.close();
} finally {
  await browser.close();
}
