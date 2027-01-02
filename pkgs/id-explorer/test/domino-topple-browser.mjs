// Run with Chromium against the staged Player and the real Domino Topple guest.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const origin = "https://id.test";
const mime = {html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const width of [1200,390]) {
    const page = await browser.newPage({viewport:{width,height:800},hasTouch:width<500,serviceWorkers:"block"});
    page.setDefaultTimeout(11000);
    await page.route("**/*",async route => {
      const req = route.request(), u = new URL(req.url());
      if (req.method()!=="GET" || u.origin!==origin || !u.pathname.startsWith("/try/")) return route.abort();
      const file = "built"+u.pathname+(u.pathname.endsWith("/")?"index.html":"");
      const type = mime[file.split(".").at(-1)];
      if (!type) return route.abort();
      try { await route.fulfill({body:await readFile(file),contentType:type}); }
      catch (error) { if (error.code!=="ENOENT") throw error; await route.abort(); }
    });
    await page.goto(origin+"/try/player/?app=domino-topple&seed=11");
    async function ready() {
      await page.waitForSelector('body[data-state="ready"]');
      const dismiss = page.getByText("Dismiss",{exact:true}).first();
      if (await dismiss.isVisible()) await dismiss.click();
    }
    await ready();
    const view = () => page.locator("#surface pre").first().textContent();
    const button = name => page.locator("#keys").getByText(name,{exact:true});
    const press = async key => {
      await page.focus("#surface");
      await page.keyboard.press(key);
    };
    const tap = name => width < 500 ? button(name).tap() : button(name).click();
    // Oracle: course 12 starts at (13,6), two cells west of the edge rock.
    async function cursor(x,y) {
      const text = await view();
      assert.match(text,/course 12\/90  tick 0/);
      const rows = text.split("\n").filter(line => line.endsWith("|"));
      assert.equal(rows[y].indexOf(">"),2*x,text);
    }
    await cursor(13,6);
    await press("ArrowRight");
    await press("ArrowRight");
    await cursor(15,6);
    await press("ArrowLeft");
    await cursor(14,6);
    await tap("Left");
    await cursor(13,6);
    await tap("Right");
    await cursor(14,6);
    await tap("Up");
    await cursor(14,5);
    await tap("Down");
    await cursor(14,6);
    for (const [key,x,y] of [["a",13,6],["w",13,5],["s",13,6],["d",14,6],
      ["ArrowUp",14,5],["ArrowDown",14,6]]) {
      await press(key);
      await cursor(x,y);
    }
    await tap("Right");
    await tap("Right");
    await cursor(15,6);
    await tap("Left");
    await tap("Piece");
    assert.match(await view(),/S>D #/);
    await tap("Clear");
    assert.match(await view(),/S>\. #/);
    await tap("Piece");
    await page.reload();
    await ready();
    await cursor(14,6);
    assert.match(await view(),/S>D #/);
    await tap("Tip");
    await page.click("#pause");
    const paused = await view();
    await page.reload();
    await ready();
    assert.equal(await page.textContent("#pause"),"Resume");
    assert.equal(await view(),paused);
    console.log("Domino Topple passed",width);
    await page.close();
  }
} finally { await browser.close(); }
