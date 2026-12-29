// Serve the build-starter.sh output with python3 -m http.server 4173 --directory built
// and run CHROME_BIN=$(command -v chromium) node test/sprite-game.mjs.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const origin = "http://127.0.0.1:4173";
  const page = await browser.newPage({ serviceWorkers: "block" });
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.route("**/*", async route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    if (url.pathname === "/try/graph/api")
      return route.fulfill({ status: 503, json: { error: "Offline" } });
    if (!["/try/player/", "/try/player/player.mjs"].includes(url.pathname)) return route.continue();
    const response = await route.fetch();
    const source = await response.text();
    // Reproduce Launchpad's HTML flag and observe the real Roc snapshot after each change.
    const body = url.pathname.endsWith("/") ? source.replace(/<body\b/i, "<body data-launchpad") :
      source + "\nglobalThis.readPilot = () => JSON.parse(app.snapshot()).skin_patch;\n";
    return route.fulfill({ response, body });
  });

  const saved = () => page.evaluate(() => localStorage.getItem("id.skins.v1.pacifism/pilot"));
  const pilot = () => page.evaluate(() => window.readPilot());
  const choose = async () => {
    await page.getByRole("button", { name: "Customize pilot", exact: true }).click();
    const modal = page.locator("dialog.id-skins");
    await modal.locator('.skin-card[title="hero/ranger"]').click();
    await modal.locator(".skin-use").click();
    await modal.waitFor({ state: "hidden" });
  };
  await page.goto(origin + "/try/player/?app=pacifism");
  await page.locator('body[data-state="ready"]').waitFor();
  await page.evaluate(() => history.replaceState(null, "", "?app=pacifism&sprite=stale"));
  await choose();
  assert.ok(!new URL(page.url()).searchParams.has("sprite"));
  const patch = await pilot(), preference = await saved();
  assert.equal(JSON.parse(patch).base, "hero/ranger");
  assert.equal(JSON.parse(preference).name, "hero/ranger");

  await page.reload();
  await page.locator('body[data-state="ready"]').waitFor();
  await page.waitForFunction(expected => window.readPilot() === expected, patch);
  await page.locator('#keys input[type="file"]').setInputFiles({
    name: "invalid.json", mimeType: "application/json", buffer: Buffer.from('{"v":"IDSP1"}'),
  });
  await page.locator("#hint").filter({ hasText: /hero diff/i }).waitFor({ state: "attached" });
  assert.equal(await saved(), preference);
  assert.equal(await pilot(), patch);
  await page.getByRole("button", { name: "Pilot", exact: true }).click();
  assert.equal(await saved(), null);
  assert.equal(await pilot(), "");
  await choose();
  await page.locator("#surface").press("c");
  assert.equal(await saved(), null);
  assert.equal(await pilot(), "");
  assert.deepEqual(errors, []);
  console.log("Pacifism Wasm pilot selection, reload, invalid diff and both cycle controls passed");
} finally {
  await browser.close();
}
