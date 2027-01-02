// Run with a staged try/ tree including a GET snapshot of store/api.
// No requests leave the disposable browser context.
import assert from "node:assert/strict";
import { join } from "node:path";
import { chromium } from "playwright-core";

const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const width of [1280, 390]) {
    const page = await browser.newPage({
      viewport: { width, height: 820 }, hasTouch: width === 390, serviceWorkers: "block",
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
    await page.goto("https://id.test/try/store/?id=slitherlink");
    const launch = page.getByRole("button", { name: "Play Slitherlink", exact: true });
    await launch.waitFor();
    await dismiss(page);
    await launch.click();
    let clues;
    for (const mode of ["embedded", "standalone", "reload"]) {
      if (mode === "standalone") await page.goto("https://id.test/try/player/?app=slitherlink");
      if (mode === "reload") await page.reload();
      const frame = mode === "embedded" ? page.frameLocator("#session") : page;
      await frame.locator("body[data-state=ready]").waitFor();
      const board = frame.getByRole("img", { name: /Loop board/ });
      await board.waitFor();
      await dismiss(frame);
      const controls = frame.locator(".loop-controls");
      await controls.locator(":scope > summary").press("Enter");
      const current = await controls.getByText(/^Clues, row/).allTextContents();
      assert.match(current[0], /^Clues, row 1: column 1 = /);
      clues ??= current;
      assert.deepEqual(current, clues);
      const n = clues.length;
      assert.equal(await controls.locator("button").count(), 2 * n * (n + 1));
      const edge = (direction, state) => controls.getByRole("button", {
        name: `${direction} edge, row 1, column 1, ${state}`, exact: true,
      });
      for (const direction of ["Horizontal", "Vertical"]) {
        await controls.getByText(`${direction} edges, row 1`, { exact: true }).press("Enter");
        await page.keyboard.press("Tab");
        const initial = mode === "embedded" ? "clear" : direction === "Horizontal" ? "drawn" : "crossed";
        await edge(direction, initial).waitFor();
        if (mode === "reload") continue;
        const cycle = ["clear", "drawn", "crossed"];
        for (let i = 1; i <= 3; i++) {
          await page.keyboard.press(i === 2 ? "Space" : "Enter");
          const next = edge(direction, cycle[(cycle.indexOf(initial) + i) % 3]);
          await next.waitFor();
          assert.ok(await next.evaluate(node => node === document.activeElement));
        }
        if (mode === "embedded" && direction === "Vertical") {
          await page.keyboard.press("Enter");
          await edge(direction, "drawn").press("Space");
          await edge(direction, "crossed").waitFor();
        }
      }
      if (mode === "embedded") {
        const box = await board.boundingBox();
        const unit = box.width / (n + 0.7);
        await board[width === 390 ? "tap" : "click"]({ position: { x: unit * 0.85, y: unit * 0.35 } });
        await edge("Horizontal", "drawn").waitFor();
      }
      await frame.getByText("1 edge drawn", { exact: true }).waitFor();
      console.log(width, mode, n, "passed");
    }
    await page.close();
  }
} finally {
  await browser.close();
}
