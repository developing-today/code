import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const app = "wireguard-planner";
const origin = "http://localhost";
const explorer = new URL("../", import.meta.url);
const web = new URL("../../id/examples/roc-web-wasm/web/", import.meta.url);
const wasm = await readFile(new URL("../../id/apps/wireguard-planner/web/wireguard-planner-web.wasm", import.meta.url));
const packaged = JSON.parse(await readFile(new URL("src/packaged.json", explorer), "utf8"));
const entry = packaged.find(item => item.id === app && !item.service);
assert.ok(entry, "WireGuard planner is missing from the real bundled catalog");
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
      if (path === "player/apps/wireguard-planner-web.wasm") return route.fulfill({ body: wasm, contentType: "application/wasm" });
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
      await page.goto(origin + "/try/player/?app=" + app);
      const form = page.locator('.tool-form[data-tool-id="wireguard-planner"]');
      const network = form.getByLabel("Tunnel network", {exact:true});
      const surface = page.locator('body[data-state="ready"] #surface');
      const subnet = "10.77.0.0/24";
      const checkPlan = async () => {
        await surface.getByText("this interface is 10.77.0.1, 1 of 253").first().waitFor();
        await surface.getByText("tavi-qa 10.77.0.2: AllowedIPs 10.77.0.2/32").first().waitFor();
        await surface.getByText("No AllowedIPs overlap.").first().waitFor();
      };
      await network.fill(subnet);
      await network.press("Enter");
      await surface.getByText("this interface is 10.77.0.1").first().waitFor();
      await form.getByText("Add a device", {exact:true}).first().click();
      const name = form.getByLabel("Name", {exact:true});
      await name.fill("tavi-qa");
      await name.press("Enter");
      await checkPlan();
      await name.fill("unsent");
      const saved = await page.evaluate(id => localStorage.getItem("id-activity/v1/" + id), app);
      assert.match(saved, /tavi-qa/);
      assert.doesNotMatch(saved, /toolCommand|unsent/);
      await page.reload();
      await checkPlan();
      assert.equal(await network.inputValue(), subnet);
      await network.fill("10.77.0.5/24");
      await network.press("Enter");
      await surface.getByText(/host bits set/).first().waitFor();
      await page.reload();
      await checkPlan();
      assert.equal(await network.inputValue(), subnet);
      page.once("dialog", dialog => dialog.accept());
      await Promise.all([page.waitForEvent("load"), page.locator("#restart").click()]);
      assert.equal(await network.inputValue(), "10.6.0.0/24");
      assert.doesNotMatch(await surface.innerText(), /tavi-qa|10\.77\./);
      assert.deepEqual(errors, []);
      console.log("WIREGUARD_BROWSER_OK");
    } catch (error) {
      console.error(errors, (await page.locator("body").innerText()).slice(0,900));
      throw error;
    } finally { await page.close(); }
  }
} finally { await browser.close(); }
