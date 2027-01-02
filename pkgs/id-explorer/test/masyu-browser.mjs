// Run with a staged try/ tree and the real Masyu guest.
// No requests leave the disposable browser context.
import assert from "node:assert/strict";
import { join } from "node:path";
import { chromium } from "playwright-core";

const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const width of [1363, 390]) {
    const page = await browser.newPage({
      viewport: { width, height: 936 }, hasTouch: width === 390, serviceWorkers: "block",
    });
    page.setDefaultTimeout(8000);
    await page.route("**/*", async route => {
      const request = route.request();
      const url = new URL(request.url());
      if (request.method() !== "GET" || url.origin !== "https://id.test") return route.abort();
      const path = join(process.env.STAGE || "built", url.pathname.replace(/\/$/, "/index.html"));
      await route.fulfill({ path }).catch(() => route.abort());
    });
    const dismiss = async frame => {
      const button = frame.getByText("Dismiss", { exact: true }).first();
      if (await button.isVisible()) await button.click();
    };
    await page.goto("https://id.test/try/player/?app=masyu&room=tavi-launchpad-qa");
    const board = page.locator(".masyu");
    const records = async () => JSON.parse(await page.textContent("#records"));
    await page.locator("body[data-state=ready] .masyu").waitFor();
    await dismiss(page);
    const before = await records();
    const right = board.getByRole("button", { name: /^right edge from row 1, column 1/ });
    const down = board.getByRole("button", { name: /^down edge from row 1, column 2/ });
    const pressed = async n => assert.equal(await board.locator('[aria-pressed=true]').count(), n);
    assert.equal(await board.locator("button").count(), 2 * before.rows * (before.cols - 1));
    const bounds = await board.boundingBox();
    assert(bounds.x >= 0 && bounds.x + bounds.width <= width);
    assert(Math.abs(bounds.width - bounds.height) < 1);
    for (const [row, line] of before.pearls.entries()) {
      for (const [col, clue] of [...line].entries()) {
        if (clue === ".") continue;
        const name = `row ${row}, column ${col}, ${clue === "*" ? "black" : "white"} pearl`;
        assert.equal(await board.getByRole("img", { name, exact: true }).count(), 1);
      }
    }
    await pressed(0);
    if (width === 390) await right.tap();
    else await right.click();
    await board.locator(".right.on").waitFor();
    await down.press("Enter");
    await board.locator(".down.on").waitFor();
    assert(await down.evaluate(node => node === document.activeElement));
    await pressed(2);
    const drawn = await records();
    assert.equal(drawn.lines[1].slice(1, 3), "2c");
    assert.equal(drawn.lines[2][2], "1");
    await page.reload();
    await board.locator(".down.on").waitFor();
    await dismiss(page);
    assert.deepEqual((await records()).lines, drawn.lines);
    await pressed(2);
    const undo = page.locator(".touch-screen").getByRole("button", { name: "Undo", exact: true });
    await undo.click();
    await pressed(1);
    await undo.press("Space");
    await pressed(0);
    const restored = await records();
    assert.deepEqual(restored.lines, before.lines);
    assert.equal(restored.strikes, 0);
    assert.equal(restored.hints, 0);
    await page.locator(".tool-form form").getByRole("button", { name: "Link edge" }).click();
    await board.locator(".right.on").waitFor();
    assert.match((await records()).last_msg, /LINK row 1 col 1 right/);
    await undo.click();
    await pressed(0);
    console.log(width, "Masyu passed");
    await page.close();
  }
} finally {
  await browser.close();
}
