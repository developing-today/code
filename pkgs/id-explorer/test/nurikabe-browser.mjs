// Serve a staged /try/player/ with the real Nurikabe guest and catalog.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";

const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const touch of [false, true]) {
    const width = touch ? 360 : 1280;
    const page = await browser.newPage({ viewport: { width, height: 800 }, hasTouch: touch, serviceWorkers: "block" });
    await page.route("**/*", route => route.request().method() === "GET" ? route.continue() : route.abort());
    await page.clock.setFixedTime(new Date(1797646291436));
    await page.goto(new URL("/try/player/?app=nurikabe", process.argv[2]).href);
    const cells = page.locator(".touch-cell");
    const a2 = cells.nth(1);
    const undo = page.getByRole("button", { name: "Undo", exact: true });
    const activate = target => touch ? target.tap() : target.press("Enter");
    async function check(mark, name, glyph) {
      await page.waitForFunction(expected => {
        const records = document.querySelector("#records")?.textContent;
        return records && JSON.parse(records).cells?.[1] === expected;
      }, mark, { timeout: 5000 });
      assert.equal(await a2.innerText(), glyph);
      assert.ok(await a2.isVisible());
      assert.ok((await a2.ariaSnapshot()).includes("A2: " + name));
      if (glyph) {
        const painted = await a2.screenshot();
        const hidden = await a2.screenshot({ style: ".touch-label { visibility: hidden !important }" });
        assert.notDeepEqual(painted, hidden, "The mark must change rendered pixels");
      }
      assert.equal(await a2.getAttribute("aria-label"), "A2: " + name);
      assert.equal(await a2.evaluate(el => el.classList.contains("shade")), mark === "#");
      console.log(width, name);
    }
    await check(".", "blank", "");
    const { cells: board } = JSON.parse(await page.locator("#records").textContent());
    const i = board.search(/[1-9]/);
    const spot = "ABCDEFG"[Math.floor(i / 7)] + (i % 7 + 1);
    assert.equal(await cells.nth(i).innerText(), board[i]);
    assert.equal(await cells.nth(i).getAttribute("aria-label"), spot + ": clue " + board[i]);
    await activate(a2);
    await check("#", "sea", "≈");
    await activate(a2);
    await check("*", "island", "●");
    await page.reload();
    await check("*", "island", "●");
    await activate(a2);
    await check(".", "blank", "");
    await activate(undo);
    await check("*", "island", "●");
    await activate(undo);
    await check("#", "sea", "≈");
    await activate(undo);
    await check(".", "blank", "");
    await page.close();
  }
} finally {
  await browser.close();
}
