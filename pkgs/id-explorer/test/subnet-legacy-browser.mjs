// Isolated upgrade at the actual Player and device save boundary.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

const app = "subnet-cidr";
const origin = "http://localhost";
const explorer = new URL("../", import.meta.url);
const web = new URL("../../id/examples/roc-web-wasm/web/", import.meta.url);
const wasm = await readFile(new URL("../../id/apps/subnet-cidr/web/subnet-cidr-web.wasm", import.meta.url));
const packaged = JSON.parse(await readFile(new URL("src/packaged.json", explorer), "utf8"));
const entry = packaged.find(item => item.id === app && !item.service);
assert.ok(entry, "Subnet Calculator is missing from the real bundled catalog");
const catalog = [{ ...entry, wasmSha256: createHash("sha256").update(wasm).digest("hex") }];
const shared = new Set(["renderer.mjs", "runtime.mjs", "live-session.mjs", "run-replay.mjs", "midway.mjs", "styles.css"]);
const mime = { html: "text/html", mjs: "application/javascript", css: "text/css", json: "application/json", svg: "image/svg+xml" };
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const mobile of [true]) {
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
      if (url.pathname === "/fixture") return route.fulfill({ body: "<!doctype html><title>Fixture</title>", contentType: "text/html" });
      if (!url.pathname.startsWith("/try/")) return route.fulfill({ status: 404 });
      if (path === "player/catalog.json") return route.fulfill({ json: catalog });
      if (path === "player/apps/subnet-cidr-web.wasm") return route.fulfill({ body: wasm, contentType: "application/wasm" });
      if (path === "player/") path = "player/index.html";
      const contentType = mime[path.split(".").at(-1)];
      if (!contentType || !/^(player|community|platforms|store)\/[a-zA-Z0-9_./-]+$/.test(path)
          || path.split("/").includes("..")) return route.fulfill({ status: 404 });
      const playerLeaf = path.startsWith("player/") && path.slice("player/".length);
      if (path === "player/replay-library.mjs") path = "src/replay-library.mjs";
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
      const old = await WebWasmApp.instantiate(await readFile(process.argv[2]), 0n);
      old.update(1, "192.0.2.129/26");
      const raw = old.snapshot();
      const key = "id-activity/v1/subnet-cidr";
      const envelope = JSON.stringify({ format:"id.activity/v1", id:app, version:entry.version,
        state:raw, player:1, seats:[], alarms:[], seed:null });
      await page.goto(origin + "/fixture");
      await page.evaluate(([k,value]) => localStorage.setItem(k,value), [key,envelope]);
      const url = origin + "/try/player/?app=" + app;
      await page.goto(url);
      const surface = page.locator('body[data-state="ready"] #surface');
      await surface.getByText(/192\.0\.2\.128/).first().waitFor();
      await surface.getByText(/192\.0\.2\.191/).first().waitFor();
      assert.equal(await page.evaluate(k => localStorage.getItem(k),key), envelope, "initial read leaves original bytes unchanged");
      await page.locator("#activity-original").waitFor({ state:"hidden" });
      const form=page.locator('.tool-form[data-tool-id="subnet-cidr"] form');
      const input=form.getByLabel("Address and prefix", {exact:true});
      assert.equal(await input.inputValue(),"192.0.2.129/26");
      await input.fill("198.51.100.129/26");
      await input.press("Enter");
      await surface.getByText(/198\.51\.100\.128/).first().waitFor();
      await page.waitForFunction(k => localStorage.getItem(k)?.includes("198.51.100.129/26"),key);
      await page.reload();
      await surface.getByText(/198\.51\.100\.128/).first().waitFor();
      assert.equal(await input.inputValue(),"198.51.100.129/26");
      const broken=JSON.stringify({...JSON.parse(envelope),state:JSON.stringify({...JSON.parse(raw),unknown:1})});
      await page.evaluate(([k,value]) => localStorage.setItem(k,value), [key,broken]);
      await page.reload();
      const recovery = page.locator("#recovery");
      await recovery.waitFor({ state:"visible" });
      if (!await recovery.evaluate(el => el.open)) await recovery.locator(":scope > summary").click();
      const original = page.getByRole("button", { name:"Download original save", exact:true });
      await original.waitFor({ state:"visible" });
      assert.equal(await page.evaluate(k => localStorage.getItem(k),key),broken,"an incompatible original is protected");
      const pending = page.waitForEvent("download");
      await original.click();
      const download = await pending;
      assert.equal(download.suggestedFilename(),"subnet-cidr.activity.json");
      assert.equal(await readFile(await download.path(),"utf8"),broken,"download preserves the exact original");
      assert.deepEqual(errors,[]);
      console.log("SUBNET_LEGACY_BROWSER_OK");
    } finally { await page.close(); }
  }
} finally { await browser.close(); }
