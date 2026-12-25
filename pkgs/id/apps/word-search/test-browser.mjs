// Usage: after building the web target and installing pkgs/id/e2e dependencies,
// node pkgs/id/apps/word-search/test-browser.mjs
// Oracle: a browser loads the compiled Word Search WASM, taps the literal
// seeded fixture paths, renders each found word, reaches WIN, and emits no errors.
import assert from "node:assert/strict";
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const idRoot = resolve(fileURLToPath(new URL("../../", import.meta.url)));
const wasmPath = resolve(idRoot, "apps/word-search/web/word-search-web.wasm");
if (!existsSync(wasmPath)) throw new Error(`Word Search web module is missing: ${wasmPath}`);
const require = createRequire(new URL("../../e2e/package.json", import.meta.url));
const { chromium } = require("playwright");
const server = createServer((request, response) => {
  const url = new URL(request.url ?? "/", "http://127.0.0.1");
  const filePath = resolve(idRoot, `.${decodeURIComponent(url.pathname)}`);
  if (filePath !== idRoot && !filePath.startsWith(`${idRoot}${sep}`)) {
    response.writeHead(400).end("bad path");
    return;
  }
  if (!existsSync(filePath) || !statSync(filePath).isFile()) {
    response.writeHead(404).end("not found");
    return;
  }
  response.setHeader("Content-Type", filePath.endsWith(".wasm") ? "application/wasm" : filePath.endsWith(".mjs") ? "text/javascript" : filePath.endsWith(".html") ? "text/html" : "application/octet-stream");
  createReadStream(filePath).pipe(response);
});
await new Promise((resolveListen, reject) => {
  server.once("error", reject);
  server.listen(0, "127.0.0.1", resolveListen);
});
const address = server.address();
if (!address || typeof address === "string") throw new Error("Word Search test server did not bind TCP");
const baseUrl = `http://127.0.0.1:${address.port}`;
const browser = await chromium.launch({ headless: true });
const errors = [];
try {
  const page = await browser.newPage({ viewport: { width: 800, height: 600 } });
  page.on("console", message => { if (message.type() === "error") errors.push(message.text()); });
  page.on("pageerror", error => errors.push(error.message));
  page.on("requestfailed", request => errors.push(`${request.url()}: ${request.failure()?.errorText}`));
  await page.goto(`${baseUrl}/apps/word-search/test-browser.html`);
  await page.waitForFunction(() => window.wordSearchReady === true);
  const initial = await page.evaluate(() => window.wordSearchRecords());
  assert.equal(initial.seed, 73);
  assert.deepEqual(initial.words, ["ROCKET", "PLANET", "ORBIT", "COMET", "STAR"]);
  assert.equal(initial.board, "TSTARROCKTTPLANETOREITCOMETSTMPLANETTPLONETOOBITCCMETRTARROCKEBPLANETORIIROCKETSTARROCKETPRATSTORBIT");
  assert.equal(initial.won, false);
  assert.match(await page.locator("#surface").innerText(), /WORD SEARCH  seed=73/);
  assert.match(await page.locator("#surface").innerText(), /Found 0\/5/);

  const { cellWidth, lineHeight } = await page.evaluate(() => window.wordSearchCellMetrics());
  // Literal endpoints are the independent fixture oracle for seed 73.
  const paths = [
    ["ROCKET", 73, 78],
    ["PLANET", 30, 35],
    ["ORBIT", 44, 80],
    ["COMET", 49, 9],
    ["STAR", 93, 90],
  ];
  for (const [word, start, end] of paths) {
    await page.locator("#surface").click({ position: { x: (start % 10) * cellWidth + cellWidth / 2, y: (Math.floor(start / 10) + 1.5) * lineHeight } });
    await page.locator("#surface").click({ position: { x: (end % 10) * cellWidth + cellWidth / 2, y: (Math.floor(end / 10) + 1.5) * lineHeight } });
    await page.getByText(new RegExp(`✓ ${word}`)).waitFor();
  }
  // The status line reads "WIN  Score N" since the scoring pass.
  await page.waitForFunction(() => /(^|\n)WIN\b/.test(document.querySelector("#surface").innerText));
  assert.deepEqual(errors, [], "browser console, page, or network errors");
  console.log("Word Search browser record verified the seeded fixture, all target feedback, WIN, and zero browser errors");
} finally {
  await browser.close();
  server.closeAllConnections?.();
  await new Promise((resolveClose, reject) => server.close(error => error ? reject(error) : resolveClose()));
}
