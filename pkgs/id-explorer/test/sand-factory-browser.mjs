// Run with Chromium against the staged Player and the real Sand Factory guest.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const origin = "https://id.test";
const mime = {html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const width of [360,390,1280]) {
    const page=await browser.newPage({viewport:{width,height:800},hasTouch:true,serviceWorkers:"block"});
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
    await page.goto(origin+"/try/player/?app=sand-factory");
    await page.waitForSelector('body[data-state="ready"]');
    const surface=page.locator("#surface");
    const button=name=>surface.getByRole("button",{name,exact:true});
    const state=async()=>JSON.parse(await page.locator("#records").textContent());
    const check=async expected=>page.waitForFunction(expected=>{
      const records=JSON.parse(document.querySelector("#records").textContent);
      return Object.entries(expected).every(([key,value])=>records[key]===value);
    },expected);
    const status=surface.getByRole("status");
    const tip="heat a furnace with lava beside it";
    const paid=button("Hint · 3 budget");
    const repeat=button("Repeat same hint · 3 budget");
    await button("Step 10").tap();
    await check({tick:10,budget_left:60,hints:0});
    assert.ok(!(await surface.innerText()).includes(tip));
    const box=await paid.boundingBox();
    assert.ok(box.x>=0 && box.x+box.width<=width && box.y>=0 && box.y+box.height<=800,JSON.stringify(box));
    await paid.tap();
    await check({tick:10,budget_left:57,hints:1});
    await status.filter({hasText:tip}).waitFor();
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    await check({tick:10,budget_left:57,hints:1});
    await status.filter({hasText:tip}).waitFor();
    await repeat.tap();
    await check({tick:10,budget_left:54,hints:2});
    await status.filter({hasText:tip}).waitFor();
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    if(width===360){
      for(let used=3;used<=20;used++){
        await repeat.tap();
        await check({hints:used,budget_left:60-3*used});
      }
      assert.ok(await button("Hint needs 3 budget").isDisabled());
      await status.filter({hasText:tip}).waitFor();
    }
    await button("Sandbox").tap();
    await check({mode:"sandbox"});
    const {budget_left,hints}=await state();
    await button("Hint · free").tap();
    await status.filter({hasText:"try lava+sand"}).waitFor();
    await check({budget_left,hints});
    await button("Contract").tap();
    await check({mode:"contract"});
    await paid.waitFor();
    console.log("Sand Factory passed",width);
    await page.close();
  }
} finally {await browser.close();}
