import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { chromium } from "playwright-core";
import { commandPad } from "../player/commands.mjs";

// Run from pkgs/id-explorer with GUEST_DIR containing catalog.json and the five -web.wasm bundles.
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const touch of [false,true]) {
    const context = await browser.newContext({hasTouch:touch,serviceWorkers:"block",
      viewport:touch ? {width:360,height:720} : {width:1160,height:780}});
    await context.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.origin !== "https://local.test" || route.request().method() !== "GET") return route.abort();
      let path = url.pathname.slice(1).replace(/\/$/,"/index.html")
        .replace(/^player\/(?:apps\/)?(catalog\.json|[a-z-]+-web\.wasm)$/,process.env.GUEST_DIR+"/$1");
      if (!existsSync(path) && path.startsWith("player/")) path = "../id/examples/roc-web-wasm/web/"+path.slice(7);
      if (!existsSync(path)) { return route.abort(); }
      return route.fulfill({path});
    });
    for (const [id,key,first,arrow,second,typed,third,action,last] of [
      ["gravity-flip","right",/Pos: \(3,8\) +Tick: 1/,"ArrowLeft",/Tick: 2/,"wait",/Tick: 3/,"flip",/Gravity: UP/],
      ["mirror-vault","up",/Cursor: \(4,2\)/,"ArrowDown",/Cursor: \(4,3\)/,"/",/Steps: 3/,"test",/Steps: 4/],
      ["hex-pulse","right",/T1 Point \| Score 1[\s\S]*L1 \[@\]/,"ArrowLeft",/T2 /,"hold",/T3 /,"flip",/T4 /],
      ["well-plunge","left",/1\/100m .*Pts 2[\s\S]*001 \|...@/,"ArrowRight",/2\/100m/,"shoot",/Shots: 1/,"shoot",/Shots: 2/],
      ["apex-chrono","gas",/Ticks 1/,"ArrowRight",/Ticks 2/,"drift",/Ticks 3/,"boost",/Ticks 4/],
    ]) {
      const page = await context.newPage();
      await page.clock.setFixedTime(new Date(1700000137184));
      const errors = [];
      page.on("pageerror",e => errors.push(e.message));
      await page.goto("https://local.test/player/?app="+id);
      const ready = () => page.locator('body[data-state="ready"]').waitFor({timeout:4000});
      await ready().catch(async e=>{console.log((await page.innerText("body")).slice(-500));throw e});
      const board = page.locator("#surface");
      const press = async name => {
        const button = page.locator('#keys button[data-key="'+name+'"]');
        if (touch) await button.tap(); else await button.click();
      };
      const check = async pattern => {
        const text = await board.innerText();
        assert.doesNotMatch(text,/unknown command/i);
        assert.match(text,pattern);
      };
      for (const [token,label] of commandPad(id).keys) {
        const button = page.locator('#keys button[data-key="'+token+'"]');
        assert.equal(await button.innerText(),label);
        const box = await button.boundingBox();
        assert.ok(box.width >= 44 && box.height >= 44 && box.x >= 0 &&
          box.x+box.width <= page.viewportSize().width,JSON.stringify({id,label,box}));
      }
      await press(key);
      await check(first);
      await page.reload();
      await ready();
      await check(first);
      await board.press(arrow);
      await check(second);
      await page.fill("#command",typed);
      await page.press("#command","Enter");
      await check(third);
      await press(action);
      await check(last);
      assert.deepEqual(errors,[]);
      console.log(id,touch ? "touch" : "desktop","passed");
      await page.close();
    }
    await context.close();
  }
} finally { await browser.close(); }
