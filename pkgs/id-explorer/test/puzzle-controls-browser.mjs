// Browser oracle: a tap changes the real guest records, keyboard and touch
// target the same squares. Public guest files only, no network writes.
import {chromium} from "playwright-core";
import assert from "node:assert/strict";
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({viewport:{width:360,height:720},hasTouch:true,serviceWorkers:"block"});
  const errors=[];
  page.on("pageerror",e=>errors.push(e.message));
  await page.route("**/*",route=>route.request().method()==="GET" ? route.continue() : route.abort());
  for(const path of ["player.mjs","player.css","boards.css","hold.mjs","default-controls.mjs","virtual-stick.mjs","club/grid-canvas.mjs","club/cli-sprites.mjs","graph-sync.mjs","graph-read.mjs","club/flight.mjs","commands.mjs"]){
    await page.route(origin+"/try/player/"+path,route=>route.fulfill({
      path:"player/"+path,contentType:path.endsWith(".css")?"text/css":"text/javascript"}));
  }
  const ids=["lights-out","eight-queens","knight-tour","fifteen-puzzle","nonogram-picross","sudoku","akari-lightup","hitori"];
  const failures=[];
  for(const id of ids){
    try {
      await page.goto(origin+"/try/player/?app="+id,{waitUntil:"domcontentloaded"});
      await page.locator(".touch-puzzle").waitFor({timeout:12000});
      const grid=await page.locator(".puzzle-grid").boundingBox();
      assert.ok(grid.width>=290 && grid.width<=361,JSON.stringify(grid));
      const record=()=>page.locator("#records").textContent();
      const initial=await record();
      await page.locator('.puzzle-cell:not([aria-disabled="true"])').first().tap();
      assert.notEqual(await record(),initial,id+" tap must reach the guest");
      if(id==="sudoku"){
        const before=await record();
        await page.keyboard.press("3");
        assert.notEqual(await record(),before,"keyboard digit changes selected square");
      }
      assert.deepEqual(errors,[]);
      console.log("PASS",id);
    }catch(e){
      console.error("Failed",id,e.message,errors.splice(0),await page.locator("#status").textContent(),(await page.locator("#records").textContent()).slice(0,150));
      failures.push(id);
    }
  }
  assert.deepEqual(failures,[]);
}finally{await browser.close()}
