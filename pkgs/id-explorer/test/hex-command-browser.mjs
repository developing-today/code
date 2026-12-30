// Run with Chromium against the staged Player and the real Hex Tactics guest.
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
    await page.goto(origin+"/try/player/?app=hex-tactics");
    await page.waitForSelector('body[data-state="ready"]');
    const records = async()=>JSON.parse(await page.locator("#records").textContent());
    const command = page.locator("#command");
    if (!await command.isVisible() && await page.locator("#cabinet-tools").isVisible()) await page.locator("#cabinet-tools").click();
    const send = page.locator("#line").getByRole("button",{name:"Send",exact:true});
    assert.equal((await records()).history_length,0);
    await command.fill("move 1,1 0,0");
    if (width<500) await send.tap(); else await command.press("Enter");
    await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).history_length===1);
    await page.getByRole("button",{name:"Ar at 0,0",exact:true}).waitFor({state:"visible"});
    for (let i=0; i<6; i++) {
      await page.locator("#surface").getByRole("button",{name:"End turn",exact:true}).click();
      await page.waitForFunction(i=>{
        const state=JSON.parse(document.querySelector("#records").textContent);
        return i===5 ? state.app_result?.outcome==="A" : state.turn===(i%2===0?"B":"A") && state.round===1+Math.floor((i+1)/2);
      },i);
    }
    assert.equal((await records()).shrine_hold,3);
    assert.equal((await records()).shrine_holder,"A");
    await page.close();
    console.log("HEX_TACTICS_STAGED_COMMAND_AND_BOARD_OK",width);
  }
} finally { await browser.close(); }
