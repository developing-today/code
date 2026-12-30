// Oracle: the home preset groups regions by simulated size independently of host width.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const origin = "http://localhost";
const runtime = "../../id/examples/roc-web-wasm/web/";
const files = new Map([
  ...["runtime.mjs", "renderer.mjs", "styles.css"].map(file => ["/" + file, [runtime + file, file.endsWith(".css") ? "text/css" : "application/javascript"]]),
  ...["tool-form.mjs", "semantic-fallback.mjs", "tools.mjs"].map(file => ["/" + file, ["../player/touch/" + file, "application/javascript"]]),
  ["/app.wasm", ["../../id/apps/default-view/web/default-view-web.wasm", "application/wasm"]],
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
      const mount = () => page.evaluate(async () => {
        const { WebWasmApp } = await import("/runtime.mjs");
        const { renderSurface } = await import("/renderer.mjs");
        const { createToolForm } = await import("/tool-form.mjs");
        const app = await WebWasmApp.load("/app.wasm", 0n);
        if (sessionStorage.saved) app.restore(sessionStorage.saved);
        const out = document.querySelector("#surface");
        const render = () => renderSurface(out, app.layout(innerWidth, innerHeight), {
          onAction: input => send([input]),
        });
        const send = commands => {
          for (const command of commands) app.update(1, command);
          sessionStorage.saved = app.snapshot();
          render();
        };
        document.querySelector("#form").append(createToolForm("default-view", send));
        render();
      });
      await mount();
      const quick = name => page.getByRole("group", { name: "Quick actions" })
        .getByRole("button", { name, exact: true }).click({ timeout: 3000 });
      const check = async (region, bp, slots, drawer = "closed") => {
        const text = await page.locator("#surface").innerText();
        assert.ok(text.includes(`PAGE: ${region} simulated bp=${bp} slots=${slots} (`), text);
        assert.ok(text.includes(`drawer=${drawer} host bp=${width === 390 ? "sm" : "xl"}`), text);
      };
      await quick("Sm");
      await check("explore_graph", "sm", 1);
      await page.getByRole("tab", { name: /Stream/ }).click({ timeout: 3000 });
      await quick("Sm");
      await check("stream", "sm", 1);
      await quick("Drawer");
      await page.reload();
      await mount();
      await check("stream", "sm", 1, "open");
      for (const [name, slots] of [["Md", 1], ["Lg", 4], ["Xl", 5]]) {
        await quick(name);
        await check("stream", name.toLowerCase(), slots, "open");
      }
      assert.deepEqual(errors, []);
    } finally {
      await page.close();
    }
  }
} finally {
  await browser.close();
}
