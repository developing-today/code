// Run on a Fleet runner with the ID e2e Playwright version and Chromium.
// Exercise the actual build under the same policy as the static binding.
import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { copyFile, readFile, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { pathToFileURL } from "node:url";
import { starterResponse } from "../src/starter.ts";

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  const dir = await mkdtemp(tmpdir() + "/id-browser-");
  try {
    const page = await browser.newPage();
    const file = dir + "/Everyday.html";
    await copyFile("built/try/everyday.download", file);
    await page.context().setOffline(true);
    await page.goto(pathToFileURL(file).href);
    await page.getByText("Total: $50.15").waitFor({ timeout: 8000 });
    await page.click('a[href="#recipe-scaler"]');
    await page.getByText("2.25 cups flour").waitFor({ timeout: 8000 });
    await page.click('a[href="#unit-price"]');
    await page.getByText("B costs less per unit").waitFor({ timeout: 8000 });
    await page.click('a[href="#savings-goal"]');
    await page.getByText("$46.88 a week for 4 weeks").waitFor({ timeout: 8000 });
    await page.close();
    console.log("Verified all four calculators in a disconnected file");
  } finally {
    await rm(dir, { recursive: true });
  }
  for (const width of [360, 1200]) {
    const page = await browser.newPage({ viewport: { width, height: 860 } });
    page.setDefaultTimeout(8000);
    const errors = [];
    page.on("pageerror", err => errors.push(err.message));
    page.on("console", msg => { if (msg.type() === "error") console.warn(msg.text()); });
    await page.route("**/*", async route => {
      const url = route.request().url();
      if (!url.startsWith("https://id.test/try/")) {
        errors.push(url);
        return route.abort();
      }
      const response = await starterResponse(new Request(url), {
        async fetch(req) {
          let path = new URL(req.url).pathname;
          if (path.endsWith("/")) path += "index.html";
          const type = { html: "text/html", js: "text/javascript", css: "text/css", wasm: "application/wasm" }[path.split(".").pop()];
          return new Response(await readFile("built" + path), { headers: { "content-type": type || "application/octet-stream" } });
        },
      });
      await route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers), body: Buffer.from(await response.arrayBuffer()) });
    });
    // Oracle: independently worked examples. Edited input must invalidate,
    // saving and file transfer must restore the editable originals.
    await page.goto("https://id.test/try/");
    const output = page.locator("#result");
    await output.getByText("2 people pay $16.72").waitFor();
    await page.click("#save");
    await page.fill("[name=bill]", "10");
    assert.ok(await page.isDisabled("#copy"));
    await page.click("#bill-split .primary");
    await output.getByText("Total: $11.80").waitFor();
    await page.click("#load");
    await output.getByText("Total: $50.15").waitFor();
    await page.click('a[href="#recipe-scaler"]');
    await output.getByText("2.25 cups flour").waitFor();
    await page.click("#add");
    const row = page.locator(".row").last();
    await row.locator("input").first().fill("2");
    await row.locator("input").last().fill("tbsp oil");
    await page.click("#recipe-scaler .primary");
    await output.getByText("3 tbsp oil").waitFor();
    const [download] = await Promise.all([page.waitForEvent("download"), page.click("#download")]);
    await row.locator("button").click();
    await page.click("#recipe-scaler .primary");
    await output.getByText("3 eggs").waitFor();
    assert.doesNotMatch(await output.innerText(), /oil/);
    await page.setInputFiles("#file", await download.path());
    await output.getByText("3 tbsp oil").waitFor();
    await page.setInputFiles("#file", { name: "bad.json", mimeType: "application/json", buffer: Buffer.from("{}") });
    // The live region itself holds a text node, not a matching child.
    await page.waitForFunction(() => document.getElementById("notice").textContent.includes("unchanged"));
    const box = await page.locator("#notice").boundingBox();
    assert.ok(box && box.width > 0 && box.height > 0, JSON.stringify(box));
    assert.match(await output.innerText(), /3 tbsp oil/);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await page.click('a[href="#unit-price"]');
    await output.getByText("B costs less per unit").waitFor();
    await page.fill("[name=sizeB]", "12");
    await page.click("#unit-price .primary");
    await output.getByText("A costs less per unit").waitFor();
    await page.click("#save");
    await page.goto("https://id.test/try/#savings-goal");
    await output.getByText("$46.88 a week for 4 weeks").waitFor();
    assert.ok(await page.isDisabled("#load"));
    await page.fill("[name=weeks]", "3");
    await page.click("#savings-goal .primary");
    await output.getByText("$125.00 a week for 3 weeks").waitFor();
    await page.click('a[href="#unit-price"]');
    await page.reload();
    await page.click("#load");
    await output.getByText("A costs less per unit").waitFor();
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await page.click('nav a[href="./peers/"]');
    await page.getByText("4 changes", {exact:true}).waitFor();
    await page.selectOption("#kind", "document.put");
    assert.equal(await page.locator("#results button").count(), 3);
    const [filter] = await Promise.all([page.waitForEvent("download"), page.click("#save-view")]);
    await page.selectOption("#kind", "");
    await page.setInputFiles("#open-view", await filter.path());
    await page.getByText("3 changes", {exact:true}).waitFor();
    await page.click('a[href="/try/"]');
    await page.click('a[href="./flight/"]');
    await page.locator("#sky").waitFor();
    assert.deepEqual(errors, []);
    console.log("Verified browser workflow at width", width);
    await page.close();
  }
} finally {
  await browser.close();
}
