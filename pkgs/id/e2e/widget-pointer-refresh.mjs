// Run with the ID e2e workspace's Playwright Chromium: node widget-pointer-refresh.mjs
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "@playwright/test";

const files = new Map(await Promise.all(["renderer.mjs", "runtime.mjs"].map(async (name) => [
  "/" + name,
  await readFile(new URL("../examples/roc-web-wasm/web/" + name, import.meta.url), "utf8"),
])));
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
async function widgetPage(options) {
  const page = await browser.newPage(options);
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
      render(label, action, duplicate = false) {
        const controls = [{ kind: "button", id: "current-action", label, action }];
        if (duplicate) controls.push({ kind: "button", id: "current-action", label: "Other button", action });
        renderWidget(root, { controls }, {
          onAction: (value) => window.fixture.actions.push(value),
        });
      },
    };
    window.fixture.render("Keep draft", "keep");
  });

  return page;
}
try {
  const page = await widgetPage();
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

  await page.evaluate(() => window.fixture.render("Open current draft", "open"));
  const retained = page.getByRole("button", { name: "Open current draft" });
  assert(await retained.evaluate(el => el === document.activeElement), "stable widget should retain focus");
  await page.keyboard.press("Enter");
  assert.deepEqual(await page.evaluate(() => window.fixture.actions), ["keep", "open", "open"]);

  await page.evaluate(() => window.fixture.render("Review draft", "review"));
  const changed = page.getByRole("button", { name: "Review draft" });
  assert(!(await changed.evaluate(el => el === document.activeElement)), "changed action must not inherit focus");
  await page.keyboard.press("Enter");
  assert.deepEqual(await page.evaluate(() => window.fixture.actions), ["keep", "open", "open"]);

  await changed.focus();
  await page.evaluate(() => window.fixture.render("Review current draft", "review", true));
  assert(!(await page.locator("#widget").evaluate(el => el.contains(document.activeElement))),
    "ambiguous ID must not restore focus");
  console.log("WIDGET_KEYBOARD_REFRESH_OK: retained stable action, dropped changed and ambiguous actions");

  const touch = await widgetPage({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 780 } });
  const target = touch.getByRole("button", { name: "Keep draft" });
  await target.tap();
  assert.deepEqual(await touch.evaluate(() => window.fixture.actions), ["keep"]);
  const box = await target.boundingBox();
  assert(box, "the touch target must be visible");
  const point = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  // Use the real browser touch pipeline; event constructors are untrusted
  // and would not witness a late trusted click after view replacement.
  const cdp = await touch.context().newCDPSession(touch);
  await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [point] });
  await touch.evaluate(() => window.fixture.render("Open draft", "open"));
  const after = touch.getByRole("button", { name: "Open draft" });
  assert.deepEqual(await after.boundingBox(), box, "replacement must remain under the finger");
  await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await touch.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.deepEqual(await touch.evaluate(() => window.fixture.actions), ["keep"],
    "the interrupted gesture must not activate the replacement");
  await after.tap();
  assert.deepEqual(await touch.evaluate(() => window.fixture.actions), ["keep", "open"]);
  console.log("WIDGET_TOUCH_REFRESH_OK: original 1, interrupted 0, replacement 1");
} finally {
  await browser.close();
}
