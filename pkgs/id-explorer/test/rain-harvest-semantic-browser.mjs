// Isolate the real calculator guest, its actual input form and its real
// semantic renderer. No hosted endpoints, worker or account state.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const origin = "http://localhost";
const runtime = "../../id/examples/roc-web-wasm/web/";
const files = new Map([
  ...["runtime.mjs", "renderer.mjs", "styles.css"].map(file => ["/" + file, [runtime + file, file.endsWith(".css") ? "text/css" : "application/javascript"]]),
  ...["tool-form.mjs", "semantic-fallback.mjs", "tools.mjs"].map(file => ["/" + file, ["../player/touch/" + file, "application/javascript"]]),
  ["/app.wasm", ["../../id/apps/rain-harvest-calc/web/rain-harvest-calc-web.wasm", "application/wasm"]],
]);

const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const width of [1363, 390]) {
    const page = await browser.newPage({ viewport: { width, height: 800 }, hasTouch: width === 390, serviceWorkers: "block" });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin || route.request().method() !== "GET") return route.abort();
      if (url.pathname === "/") return route.fulfill({
        contentType: "text/html",
        body: '<!doctype html><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="stylesheet" href="/styles.css"><div id="form"></div><div id="surface"></div>',
      });
      const file = files.get(url.pathname);
      if (!file) return route.fulfill({ status: 404 });
      return route.fulfill({ path: fileURLToPath(new URL(file[0], import.meta.url)), contentType: file[1] });
    });
    try {
      await page.goto(origin);
      await page.evaluate(async () => {
        const { WebWasmApp } = await import("/runtime.mjs");
        const { renderSurface } = await import("/renderer.mjs");
        const { createToolForm } = await import("/tool-form.mjs");
        const app = await WebWasmApp.load("/app.wasm", 0n);
        const out = document.querySelector("#surface");
        const render = () => {
          out.dataset.kind = renderSurface(out, app.layout(80, 24), { onAction: input => send([input]) });
        };
        const send = commands => {
          for (const command of commands) app.update(1, command);
          render();
        };
        document.querySelector("#form").append(createToolForm("rain-harvest-calc", send));
        render();
      });
      const surface = page.locator('#surface[data-kind="semantic"]');
      const form = page.locator("#form form");
      const action = name => surface.getByRole("button", { name, exact: true });
      await action("challenge").waitFor();
      await form.getByLabel("Roof, m²").fill("100");
      await form.getByLabel("Rain, mm").fill("25");
      await form.getByLabel("Caught, %").fill("85");
      await form.getByRole("button", { name: "Yield", exact: true }).click();
      await surface.getByText("Catchment yield: 2125.0 litres", { exact: true }).waitFor();
      await page.getByRole("group", { name: "Actions", exact: true }).getByRole("button", { name: "Tank size" }).click();
      await form.getByRole("button", { name: "Tank size", exact: true }).click();
      await surface.getByText("Storage needed: 3150 litres", { exact: true }).waitFor();
      await action("challenge").click();
      assert.equal(await action("example").count(), 0);
      await action("hint").click();
      await surface.getByText(/Hints: 1\/3/).waitFor();
      await action("quit").click();
      await surface.getByText(/Left the challenge/).waitFor();
      assert.equal(await surface.locator('button[data-action="challenge"]').count(), 1);
      assert.equal(await surface.locator('button[data-action="hint"]').count(), 0);
      assert.deepEqual(errors, []);
      console.log("RAIN_HARVEST_SEMANTIC_BROWSER_OK", width);
    } finally {
      await page.close();
    }
  }
} finally {
  await browser.close();
}
