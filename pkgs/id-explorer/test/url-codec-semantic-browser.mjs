// Staged acceptance for #31973: the checkout's player and real built URL Codec
// guest only. All browser requests stay within this throwaway fixture.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { assertSemanticDocument } from "./semantic-document-contract.mjs";

const app = "url-codec";
const origin = "http://localhost";
const explorer = new URL("../", import.meta.url);
const web = new URL("../../id/examples/roc-web-wasm/web/", import.meta.url);
const wasm = await readFile(new URL("../../id/apps/url-codec/web/url-codec-web.wasm", import.meta.url));
const guest = await WebWasmApp.instantiate(wasm, 0n);
for (const command of [null, "encode Tavi QA & test?", "challenge", "hint", "lab"]) {
  if (command) guest.update(1, command);
  const state = app + " after " + (command ?? "init");
  assertSemanticDocument(guest.view(), state + " view");
  assertSemanticDocument(guest.layout(80, 24), state + " layout");
}
console.log("URL_CODEC_SEMANTIC_DOCUMENTS_OK");
const packaged = JSON.parse(await readFile(new URL("src/packaged.json", explorer), "utf8"));
const entry = packaged.find(item => item.id === app && !item.service);
assert.ok(entry, "URL Codec is missing from the real bundled catalog");
const catalog = [{ ...entry, wasmSha256: createHash("sha256").update(wasm).digest("hex") }];
const shared = new Set(["renderer.mjs", "runtime.mjs", "live-session.mjs", "run-replay.mjs", "midway.mjs", "styles.css"]);
const mime = { html: "text/html", mjs: "application/javascript", css: "text/css", json: "application/json", svg: "image/svg+xml" };
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const mobile of [false, true]) {
    const page = await browser.newPage({
      viewport: mobile ? { width: 390, height: 780 } : { width: 1363, height: 850 },
      hasTouch: mobile,
      isMobile: mobile,
      serviceWorkers: "block",
    });
    page.setDefaultTimeout(12000);
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("**/*", async route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin || route.request().method() !== "GET") return route.abort();
      let path = url.pathname.slice("/try/".length);
      if (!url.pathname.startsWith("/try/")) return route.fulfill({ status: 404 });
      if (path === "player/catalog.json") return route.fulfill({ json: catalog });
      if (path === "player/apps/url-codec-web.wasm") return route.fulfill({ body: wasm, contentType: "application/wasm" });
      if (path === "player/") path = "player/index.html";
      const contentType = mime[path.split(".").at(-1)];
      if (!contentType || !/^(player|community|platforms|store)\/[a-zA-Z0-9_./-]+$/.test(path)
          || path.split("/").includes("..")) return route.fulfill({ status: 404 });
      const playerLeaf = path.startsWith("player/") && path.slice("player/".length);
      const asset = shared.has(playerLeaf) ? new URL(playerLeaf, web) : new URL(path, explorer);
      try {
        const body = await readFile(asset);
        return route.fulfill({ body, contentType });
      } catch (error) {
        if (error.code !== "ENOENT") throw error;
        return route.fulfill({ status: 404 });
      }
    });
    try {
      await page.goto(origin + "/try/player/?app=" + app, { waitUntil: "domcontentloaded" });
      const surface = page.locator('body[data-state="ready"] #surface');
      const action = name => surface.getByRole("button", { name, exact: true });
      await action("Challenge").waitFor();
      const form = page.locator('.tool-form[data-tool-id="url-codec"] form');
      const submit = form.getByRole("button", { name: "Encode or decode", exact: true });
      await form.getByLabel("Text", { exact: true }).fill("Tavi QA & test?");
      await submit.click();
      await surface.getByText(/Tavi%20QA%20%26%20test%3F/).first().waitFor();
      assert.doesNotMatch(await surface.innerText(), /\{\s*"(?:v|title|panels|kind)"\s*:|\[Example\]\s+\[Challenge\]/i);
      await action("Challenge").click();
      await action("Hint").waitFor();
      await action("Hint").click();
      await action("Exit challenge").click();
      await action("Challenge").waitFor();
      assert.deepEqual(errors, []);
      console.log("URL_CODEC_SEMANTIC_BROWSER_OK", mobile ? "390px touch" : "desktop");
    } finally {
      await page.close();
    }
  }
} finally {
  await browser.close();
}
