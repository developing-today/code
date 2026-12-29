// Real browser proof for the compiled page consumer, hosted on an
// intercepted origin. An offline second run cannot contact a graph.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const module = await readFile(process.env.ID_GRAPH_PAGES_WEB);
const harness = (await build({ format: "esm", bundle: true, platform: "browser", write: false, stdin: {
  resolveDir: process.cwd(), contents: [
    'export { exercisePages } from "./test/page-app-probe.mjs";',
    'export { digest } from "./graph/pack.mjs";',
  ].join("\n"),
} })).outputFiles[0].contents;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 390, height: 840 } });
  let attempts = 0;
  const errors = [];
  page.on("pageerror", err => errors.push(String(err)));
  await page.route("**/*", async route => {
    attempts++;
    const url = new URL(route.request().url());
    if (url.origin !== "https://host.test") return route.abort();
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html", body: "<!doctype html>",
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'" } });
    if (url.pathname === "/reader.wasm") return route.fulfill({ contentType: "application/wasm", body: module });
    if (url.pathname === "/host.mjs")
      return route.fulfill({ contentType: "text/javascript", body: Buffer.from(harness) });
    return route.abort();
  });
  await page.goto("https://host.test/");
  const live = await page.evaluate(async () => {
    const { exercisePages, digest } = await import("./host.mjs");
    const wasm = new Uint8Array(await (await fetch("./reader.wasm")).arrayBuffer());
    const buildSha256 = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", wasm)),
      b => b.toString(16).padStart(2, "0")).join("");
    const ids = Array.from({ length: 5 }, (_, n) => digest(Uint8Array.of(n)));
    const execute = (query, replay) => exercisePages({ wasm, ids, query, buildSha256, replay });
    const queries = ["links:" + ids[0], "names:owner/", "search:café"];
    const receipts = [];
    for (const query of queries) receipts.push(await execute(query));
    window.playOffline = async () => {
      const out = [];
      for (const [i, query] of queries.entries())
        out.push((await execute(query, receipts[i])).journalRef);
      return out;
    };
    return receipts.map(receipt => receipt.journalRef);
  });
  const before = attempts;
  await page.context().setOffline(true);
  assert.deepEqual(await page.evaluate(() => window.playOffline()), live);
  assert.equal(attempts, before);
  assert.deepEqual(errors, []);
  console.log("PASS 3 queries × 3 pages in Chromium, mid-cursor restore, transcript and offline replay");
} finally { await browser.close(); }
