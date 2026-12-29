// Isolate the real HTTP reference guest, its actual input form and its real
// semantic renderer. No hosted endpoints, worker or account state.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const origin = "http://localhost";
const runtime = "../../id/examples/roc-web-wasm/web/";
const files = new Map([
  ...["runtime.mjs", "renderer.mjs", "styles.css"].map(file => ["/" + file, [runtime + file, file.endsWith(".css") ? "text/css" : "application/javascript"]]),
  ...["tool-form.mjs", "semantic-fallback.mjs", "tools.mjs"].map(file => ["/" + file, ["../player/touch/" + file, "application/javascript"]]),
  ["/app.wasm", ["../../id/apps/http-status-ref/web/http-status-ref-web.wasm", "application/wasm"]],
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
        document.querySelector("#form").append(createToolForm("http-status-ref", send));
        render();
      });
      const surface = page.locator('#surface[data-kind="semantic"]');
      const form = page.locator("#form form");
      const action = name => surface.getByRole("button", { name, exact: true });
      await action("Play").waitFor();
      await form.getByLabel("Code", { exact: true }).fill("429");
      await form.getByRole("button", { name: "Status", exact: true }).click();
      await surface.getByText(/429 Too Many Requests, client error/).waitFor();
      await page.getByRole("group", { name: "Actions", exact: true }).getByRole("button", { name: "Header" }).click();
      await form.getByLabel("Name", { exact: true }).fill("Cache-Control: max-age=60");
      await form.getByRole("button", { name: "Header", exact: true }).click();
      await surface.getByText(/60-second.*freshness lifetime/).waitFor();
      await action("Play").click();
      assert.equal(await action("Hint").count(), 0);
      await action("3").click();
      await action("Hint").click();
      await surface.getByText(/Hint \(-30\)/).waitFor();
      assert.equal(await action("Hint").count(), 0);
      await action("Quit").click();
      await surface.getByText(/Challenge quit/).waitFor();
      await action("Play").waitFor();
      assert.deepEqual(errors, []);
      console.log("HTTP_STATUS_SEMANTIC_BROWSER_OK", width);
    } finally {
      await page.close();
    }
  }
} finally {
  await browser.close();
}
