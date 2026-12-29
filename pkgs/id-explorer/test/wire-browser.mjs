// Replay a touch visit to the public guest under the candidate player assets.
import { chromium } from "playwright-core";
import assert from "node:assert/strict";
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {

  for(const touch of [true,false]){
    const page=await browser.newPage({viewport:touch?{width:360,height:704}:{width:1152,height:752},hasTouch:touch,serviceWorkers:"block"});
    page.setDefaultTimeout(5500);
    const errors=[];
    page.on("pageerror",e=>errors.push(e.message));
    await page.route("**/*",r=>r.request().method()==="GET"?r.continue():r.abort());
    for(const file of ["player.mjs","player.css","hold.mjs","default-controls.mjs","virtual-stick.mjs","forms.mjs","club/grid-canvas.mjs","club/cli-sprites.mjs","graph-sync.mjs","graph-read.mjs"]){
      await page.route(origin+"/try/player/"+file,r=>r.fulfill({path:"player/"+file,
        contentType:file.endsWith("css")?"text/css":"text/javascript"}));
    }
    await page.goto(origin+"/try/player/?app=awg-wire-drop",{waitUntil:"domcontentloaded"});
    await page.locator('body[data-state="ready"]').waitFor({timeout:30000});
    const form=page.locator(".wire-form"), report=form.locator("output");
    const field=name=>form.locator('[name="'+name+'"]');
    const submit=async()=>touch?form.locator("button").tap():field("current").press("Enter");
    try {
      await form.waitFor();
      assert.equal(await page.locator("#command").isVisible(),false);
      await submit();
      assert.match(await report.innerText(),/1\.563 V/);
      await field("wire").selectOption("2.5 mm²");
      await field("metal").selectOption("aluminium");
      await field("current").fill("16,0");
      await field("volts").fill("230");
      await field("lengthUnit").selectOption("ft");
      await field("run").fill("50");
      await submit();
      assert.match(await report.innerText(),/5\.514 V/);
      assert.equal(await field("lengthUnit").inputValue(),"ft");
      await field("current").fill("201");
      await submit();
      assert.match(await report.innerText(),/200/);
      assert.equal(await field("run").inputValue(),"50");
      assert.equal(await field("current").inputValue(),"201");
      await field("current").fill("16");
      await submit();
      assert.match(await report.innerText(),/5\.514 V/);
      assert.equal(await form.evaluate(f=>f.scrollWidth<=f.clientWidth+1),true);
      assert.deepEqual(errors,[]);
      console.log("PASS wire calculator",touch?"touch":"keyboard");
    } catch(e) {
      console.log(errors,await page.locator("#surface").innerText(),await page.locator("form.sem-form").count());
      throw e;
    }
    await page.close();
  }
} finally {await browser.close();}
