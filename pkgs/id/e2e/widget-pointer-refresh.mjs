// Run with the ID e2e workspace's Playwright Chromium: node widget-pointer-refresh.mjs
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "@playwright/test";

const files = new Map(await Promise.all(["renderer.mjs", "runtime.mjs"].map(async (name) => [
  "/" + name,
  await readFile(new URL("../examples/roc-web-wasm/web/" + name, import.meta.url), "utf8"),
])));
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  await page.route("**/*", async (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://widget-fixture.invalid") return route.abort();
    if (url.pathname === "/") {
      return route.fulfill({
        contentType: "text/html; charset=utf-8",
        body: '<!doctype html><style>button { width: 180px; height: 36px }</style><main id="widget"></main>',
      });
    }
    const body = files.get(url.pathname);
    return body === undefined ? route.abort() : route.fulfill({ contentType: "text/javascript", body });
  });
  await page.goto("https://widget-fixture.invalid/");
  await page.evaluate(async () => {
    const { renderWidget } = await import("/renderer.mjs");
    const root = document.querySelector("#widget");
    window.fixture = {
      actions: [],
      render(label, action) {
        renderWidget(root, { controls: [{ kind: "button", id: "current-action", label, action }] }, {
          onAction: (value) => window.fixture.actions.push(value),
        });
      },
    };
    window.fixture.render("Keep draft", "keep");
  });

  const original = page.getByRole("button", { name: "Keep draft" });
  await original.click();
  assert.deepEqual(await page.evaluate(() => window.fixture.actions), ["keep"]);

  const before = await original.boundingBox();
  assert(before, "original control must be visible");
  await page.mouse.move(before.x + before.width / 2, before.y + before.height / 2);
  await page.mouse.down();
  await page.evaluate(() => window.fixture.render("Open draft", "open"));
  const replacement = page.getByRole("button", { name: "Open draft" });
  assert.deepEqual(await replacement.boundingBox(), before, "the replacement must occupy the same hit target");
  await page.mouse.up();
  assert.deepEqual(await page.evaluate(() => window.fixture.actions), ["keep"], "a replaced target must not receive the old click");

  await replacement.click();
  assert.deepEqual(await page.evaluate(() => window.fixture.actions), ["keep", "open"]);
  console.log("WIDGET_POINTER_REFRESH_OK: original 1, interrupted 0, replacement 1");
} finally {
  await browser.close();
}
