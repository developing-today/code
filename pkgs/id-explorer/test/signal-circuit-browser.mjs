import assert from "node:assert/strict";
import { chromium } from "playwright-core";

const origin = "https://id-launchpad.developing-today.workers.dev";
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN, proxy:process.env.HTTPS_PROXY ? {server:process.env.HTTPS_PROXY} : undefined });
try {
  for (const touch of [false,true]) {
    const context = await browser.newContext({
      hasTouch:touch, serviceWorkers:"block",
      viewport: touch ? {width:360,height:720} : {width:1160,height:780},
    });
    await context.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin || route.request().method() !== "GET") return route.abort();
      if (url.pathname === "/try/player/player.css") return route.fulfill({path:"player/player.css",contentType:"text/css"});
      if (url.pathname === "/try/player/commands.mjs") return route.fulfill({path:"player/commands.mjs",contentType:"text/javascript"});
      if (process.env.SIGNAL_CIRCUIT_WASM && url.pathname === "/try/player/apps/signal-circuit-web.wasm") return route.fulfill({path:process.env.SIGNAL_CIRCUIT_WASM,contentType:"application/wasm"});
      return route.continue();
    });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror",e=>errors.push(e.message));
    await page.goto(origin+"/try/player/?app=signal-circuit",{waitUntil:"domcontentloaded"});
    const ready = () => page.locator('body[data-state="ready"]').waitFor({timeout:20000});
    await ready();
    const board = page.locator("#surface");
    const press = async key => {
      const button = page.locator('#keys button[data-key="'+key+'"]');
      if (touch) await button.tap();
      else await button.click();
    };
    const expectBoard = async text => {
      await page.waitForFunction(t => document.querySelector("#surface").textContent.includes(t), text, {timeout:3000})
        .catch(async error => assert.fail(error.message+"\n"+await board.textContent()));
    };
    const rects = await page.locator("#keys button").evaluateAll(bs => bs.map(b => b.getBoundingClientRect().toJSON()));
    assert.equal(rects.length,12);
    for (const r of rects) assert.ok(r.width >= 44 && r.height >= 44 && r.left >= 0 && r.right <= page.viewportSize().width);
    await page.fill("#command","not");
    await page.press("#command","Enter");
    await expectBoard("Gates 1/1");
    await press("up");
    await expectBoard("Cursor at (1,1)");
    await press("down");
    await expectBoard("Cursor at (1,2)");
    await press("right");
    await expectBoard("Cursor at (2,2)");
    await board.focus();
    await page.keyboard.press("ArrowRight");
    await expectBoard("Cursor at (3,2)");
    await page.waitForTimeout(600);
    await page.reload({waitUntil:"domcontentloaded"});
    await ready();
    await expectBoard("Gates 1/1");
    await press("left");
    await expectBoard("Cursor at (2,2)");
    for (let x=2; x<=8; x++) {
      if (x>2) await press("right");
      await press("wire");
      await expectBoard("Parts "+x);
    }
    await press("run");
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent).rows_passed === 2,null,{timeout:3000});
    assert.deepEqual(errors, []);
    console.log("Signal Circuit passed", page.viewportSize());
    await context.close();
  }
} finally {
  await browser.close();
}
