// Run with Chromium against the staged Player and the real Sundial Sprint guest.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const origin = "https://id.test";
const mime = {html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const width of [1280,360,390]) {
    const page=await browser.newPage({viewport:{width,height:800},hasTouch:width !== 1280,serviceWorkers:"block"});
    page.setDefaultTimeout(11000);
    await page.route("**/*",async route=>{
      const req=route.request(),u=new URL(req.url());
      if(req.method()!=="GET"||u.origin!==origin||!u.pathname.startsWith("/try/"))return route.abort();
      const file="built"+u.pathname+(u.pathname.endsWith("/")?"index.html":"");
      const type=mime[file.split(".").at(-1)];
      if(!type)return route.abort();
      try{await route.fulfill({body:await readFile(file),contentType:type});}
      catch(error){if(error.code!=="ENOENT")throw error;await route.abort();}
    });
    await page.goto(origin+"/try/player/?app=sundial-sprint");
    await page.waitForSelector('body[data-state="ready"]');
    const surface=page.locator("#surface");
    const button=name=>surface.getByRole("button",{name,exact:true});
    const state=async()=>JSON.parse(await page.locator("#records").textContent());
    const see = text => page.waitForFunction(text => document.querySelector("#surface").textContent.includes(text), text);
    const activate = name => width === 1280 ? button(name).click() : button(name).tap();
    const fresh = async () => {
      await see("Queued: -");
      const r = await state();
      assert.deepEqual([r.ticks, r.score, r.heat], [0, 0, 0]);
      assert.equal(await button("Next").count(), 0);
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    };
    await fresh();
    assert.equal(await surface.getByRole("img").isVisible(), true);
    await activate("Help");
    await see("hold shade");
    for (const [name, key] of [["CW","d"], ["CCW","a"], ["Hold","s"], ["Dash","x"]]) {
      for (const keyboard of [false,true]) {

        if (keyboard) await surface.press(key);
        else await activate(name);
        await see("Queued: " + name);
        await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent).ticks > 0);
        assert.doesNotMatch(await surface.innerText(), /Unknown command/);
        await see(name === "Dash" ? "Dashed in shade!" : "Vel " + name.toUpperCase());
        await activate("Reset");
        await fresh();
      }
    }
    await activate("Hold");
    await button("Next").waitFor();
    assert.equal(await button("Dash").count(), 0);
    await activate("Next");
    await fresh();
    console.log("SUNDIAL_CONTROLS_OK",width);
    await page.close();
  }
} finally { await browser.close(); }
