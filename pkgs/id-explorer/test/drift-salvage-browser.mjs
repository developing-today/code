import assert from "node:assert/strict";
import { chromium } from "playwright-core";

const origin = "https://id-launchpad.developing-today.workers.dev";
const cache = new Map();
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  for (const width of [360,390,1280]) {
    const touch = width < 500;
    const page = await browser.newPage({ viewport:{width,height:800}, hasTouch:touch, serviceWorkers:"block" });
    page.setDefaultTimeout(8000);
    await page.route("**/*", async route => {
      const url = route.request().url();
      if (route.request().method() !== "GET" || new URL(url).origin !== origin) return route.abort();
      if (!cache.has(url)) cache.set(url,fetch(url).then(async response => ({status:response.status, contentType:response.headers.get("content-type"), body:Buffer.from(await response.arrayBuffer())})));
      const response = await cache.get(url);
      if(response.status>=400) console.log(response.status,url);
      return route.fulfill(response);
    });
    for (const [file,path] of [["player.mjs","player/player.mjs"],["midway.mjs","../id/examples/roc-web-wasm/web/midway.mjs"]]) {
      await page.route(url => url.origin === origin && url.pathname === "/try/player/"+file,
        route => route.fulfill({path,contentType:"text/javascript"}));
    }
    page.on("pageerror",console.error);
    await page.goto(origin+"/try/player/?app=drift-salvage",{timeout:90000,waitUntil:"domcontentloaded"});
    const keys = page.locator("#keys");
    const button = name => keys.getByRole("button",{name,exact:true});
    const activate = target => touch ? target.tap() : target.press("Enter");
    const records = async () => JSON.parse(await page.locator("#records").textContent());
    await page.locator('body[data-state="ready"]').waitFor({timeout:30000});
    console.log(width);
    await activate(button("Hint 0/3 used, −25 pts"));
    assert.equal((await records()).hints,1);
    assert.match(await page.locator("#surface").innerText(), /nearest crate/);
    await activate(button("Help"));
    assert.match(await page.locator("#surface").innerText(), /Help: queue one burn/);
    assert.equal((await records()).ticks,0);
    await keys.locator('[data-key="d"]').press("Enter");
    await activate(button("Tick"));
    assert.equal((await records()).fuel,23);
    await activate(button("Coast"));
    await activate(button("Tick"));
    await page.waitForTimeout(700);
    const saved = await records();
    assert.equal(saved.ticks,2);
    assert.equal(saved.fuel,23);
    assert.equal(saved.hints,1);
    await page.reload({timeout:90000,waitUntil:"domcontentloaded"});
    await button("Hint 1/3 used, −25 pts").waitFor({timeout:30000});
    assert.deepEqual(await records(),saved);
    await activate(button("Hint 1/3 used, −25 pts"));
    await activate(button("Hint 2/3 used, −25 pts"));
    assert.ok(await button("Hint 3/3 used, −25 pts").isDisabled());
    assert.equal((await records()).ticks,2);
    const pause = page.locator("#pause");
    await activate(pause);
    assert.ok(await button("Tick").isHidden());
    await activate(pause);
    assert.ok(await button("Tick").isVisible());
    await page.close();
  }
} finally { await browser.close(); }
