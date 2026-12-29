// Run with Chromium against the staged Player and the real Canopy Courier guest.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const origin = "https://id.test";
const mime = {html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const width of [360,390]) {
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
    await page.goto(origin+"/try/player/?app=canopy-courier");
    await page.waitForSelector('body[data-state="ready"]');
    const surface=page.locator("#surface");
    const button=name=>surface.getByRole("button",{name,exact:true});
    const state=async()=>JSON.parse(await page.locator("#records").textContent());
    const playing=()=>page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).ticks===0);
    assert.equal(await button("Next").count(),0);
    for(const name of ["Pump","Brake","Left","Right","Release","Help","Reset"])assert.equal(await button(name).isVisible(),true);
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    async function recognition(action,notice){
      await action();
      await page.waitForFunction(notice=>document.querySelector("#surface").textContent.includes(notice),notice);
      assert.ok((await state()).ticks>0);
      await button("Reset").tap();
      await playing();
    }
    await recognition(()=>button("Pump").tap(),"Pumped vine!");
    await recognition(()=>surface.press("w"),"Pumped vine!");
    await recognition(()=>button("Brake").tap(),"Braked vine!");
    await recognition(()=>surface.press("s"),"Braked vine!");
    await button("Release").tap();
    await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).app_result.outcome==="fell");
    assert.equal(await button("Pump").count(),0);
    await button("Next").tap();
    await playing();
    assert.equal(await button("Release").isVisible(),true);
    console.log("CANOPY_COURIER_NAMED_CONTROLS_OK",width);
    await page.close();
  }
} finally { await browser.close(); }
