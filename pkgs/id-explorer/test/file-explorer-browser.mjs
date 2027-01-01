// Oracle: the actual player must restore the selected fixture without exposing
// excluded content or launching a viewer. Serve only local player assets.
import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";
import { createHash } from "node:crypto";
import { chromium } from "playwright-core";

const asset = path => new URL(path, import.meta.url);
const guest = asset("../../id/apps/file-explorer/web/file-explorer-web.wasm");
const entry = JSON.parse(readFileSync(asset("../src/packaged.json"))).find(row => row.id === "file-explorer");
entry.wasmSha256 = createHash("sha256").update(readFileSync(guest)).digest("hex");
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  const page = await browser.newPage({ viewport: { width: 360, height: 780 }, hasTouch: true, serviceWorkers: "block" });
  page.on("pageerror", console.error);
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== "http://localhost" || !url.pathname.startsWith("/try/") || route.request().method() !== "GET") return route.abort();
    const name = url.pathname.slice(5);
    if (name === "player/catalog.json") return route.fulfill({ json: [entry] });
    if (name === "player/apps/file-explorer-web.wasm") return route.fulfill({ body: readFileSync(guest), contentType: "application/wasm" });
    const file = asset("../" + (name === "player/" ? "player/index.html" : name));
    const fallback = asset("../../id/examples/roc-web-wasm/web/" + name.slice(7));
    const path = existsSync(file) || !name.startsWith("player/") ? file : fallback;
    if (!existsSync(path) || !/\.(css|mjs|html|json)$/.test(path.pathname)) {
      return route.fulfill({ status: 404 });
    }
    return route.fulfill({ body: readFileSync(path), contentType: path.pathname.endsWith(".mjs") ? "text/javascript" : path.pathname.endsWith(".css") ? "text/css" : path.pathname.endsWith(".json") ? "application/json" : "text/html" });
  });
  await page.goto("http://localhost/try/player/?app=file-explorer");
  page.setDefaultTimeout(5000);
  const button = name => page.getByRole("button", { name, exact: true });
  const notebook = button("Preview analysis.ipynb");
  await notebook.focus();
  await page.keyboard.press("Enter");
  await button("Selected analysis.ipynb").waitFor();
  assert.match(await page.innerText("body"), /Fixture preview only. Suggested viewer: notebook/);
  assert.equal(await page.locator("input[value='readme.md']").count(), 0);
  await page.getByLabel("Tag", { exact: true }).fill("docs");
  await button("Filter by tag").tap();
  const excluded = page.getByText(/Selection outside this filter/);
  await excluded.waitFor();
  await page.reload();
  await excluded.waitFor();
  assert.equal(await notebook.count(), 0);
  assert.doesNotMatch(await page.innerText("body"), /nbformat/);
  await button("Show all files").tap();
  await button("Selected analysis.ipynb").waitFor();
  await button("Preview report.html").tap();
  await button("Selected report.html").waitFor();
  assert.equal(await page.locator("h1").filter({ hasText: "Quarterly Report" }).count(), 0);
  assert.match(await page.innerText("body"), /<h1>Quarterly Report<\/h1>/);
  assert.equal(page.url(), "http://localhost/try/player/?app=file-explorer");
} finally {
  await browser.close();
}
