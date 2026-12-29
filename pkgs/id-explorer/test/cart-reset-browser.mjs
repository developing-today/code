// The shipped Player and real Cart Runner Wasm, with a synthetic lost run.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

const origin="https://id.test", saveKey="id-activity/v1/cart-runner";
const mime={html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const bytes=await readFile("built/try/player/apps/cart-runner-web.wasm");
const guest=await WebWasmApp.instantiate(bytes,42n);
for(let i=0;i<80 && guest.records().phase!=="lost";i++)guest.update(1,"tick");
const lost=guest.records();
assert.equal(lost.phase,"lost");
assert.ok(lost.ticks>0);
const initial=guest.snapshot();
const envelope=JSON.stringify({format:"id.activity/v1",id:"cart-runner",version:"0.1.0",state:initial,player:1,seats:[1],alarms:[]});
guest.update(1,"reset");
const reset=guest.records();
assert.equal(reset.phase,"playing");
for(const [alias,canonical] of [["[JUMP]","jump"],["[SLIDE]","slide"]]){
  const snapshot=guest.snapshot();
  guest.update(1,canonical);
  const expected=guest.snapshot();
  guest.restore(snapshot);
  guest.update(1,alias);
  assert.equal(guest.snapshot(),expected);
  guest.restore(snapshot);
}
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try{
  for(const [width,action] of [[1200,"[RESET]"],[390,"Reset"],[390,"button"]]){
    const page=await browser.newPage({viewport:{width,height:800},hasTouch:width<500,serviceWorkers:"block"});
    page.setDefaultTimeout(11000);
    await page.addInitScript(({saveKey,envelope})=>{localStorage.setItem(saveKey,envelope);},{saveKey,envelope});
    await page.route("**/*",async route=>{
      const req=route.request(),u=new URL(req.url());
      if(req.method()!=="GET"||u.origin!==origin||!u.pathname.startsWith("/try/"))return route.abort();
      const file="built"+u.pathname+(u.pathname.endsWith("/")?"index.html":"");
      const type=mime[file.split(".").at(-1)];
      if(!type)return route.abort();
      try{await route.fulfill({body:await readFile(file),contentType:type});}
      catch(error){if(error.code!=="ENOENT")throw error;await route.abort();}
    });
    await page.goto(origin+"/try/player/?app=cart-runner");
    await page.waitForSelector('body[data-state="ready"]');
    const state=async()=>JSON.parse(await page.locator("#records").textContent());
    assert.equal((await state()).phase,"lost");
    assert.equal((await state()).replay_hash,lost.replay_hash);
    if(action==="button"){
      await page.locator('#keys [data-key="reset"]').tap();
    }else{
      const command=page.locator("#command");
      if(!await command.isVisible()&&await page.locator("#cabinet-tools").isVisible())await page.locator("#cabinet-tools").click();
      await command.fill(action);
      if(width<500)await page.locator("#line").getByRole("button",{name:"Send",exact:true}).tap();
      else await command.press("Enter");
    }
    await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).phase==="playing");
    const restarted=await state();
    assert.equal(restarted.best_score,reset.best_score);
    assert.ok(restarted.ticks<lost.ticks);
    console.log("CART_RUNNER_REAL_RECOVERY_OK",width,action);
    await page.close();
  }
}finally{await browser.close();}
