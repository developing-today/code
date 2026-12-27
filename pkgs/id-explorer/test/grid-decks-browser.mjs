// Browser oracle for the real hosted guests and local cabinet controls.
import {chromium} from "playwright-core";
import assert from "node:assert/strict";
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for(const id of ["river-crossing","tunnel-digger","chomper-maze"]){
    const page=await browser.newPage({viewport:{width:360,height:680},hasTouch:true,serviceWorkers:"block"});
    page.on("pageerror",err=>console.error(id,err.message));
    await page.route(origin+"/try/super/",route=>route.fulfill({contentType:"text/html",
      body:'<body style="margin:0"><iframe style="width:100%;height:100%;border:0" src="/try/player/?app='+id+'&cabinet=1"></iframe>'}));
    for(const path of ["player.mjs","player.css","hold.mjs","default-controls.mjs","virtual-stick.mjs","club/grid-canvas.mjs","club/cli-sprites.mjs","commands.mjs","graph-sync.mjs","graph-read.mjs"]){
      await page.route(origin+"/try/player/"+path,route=>route.fulfill({
        path:"player/"+path,contentType:path.endsWith(".css")?"text/css":"text/javascript"}));
    }
    await page.goto(origin+"/try/super/",{waitUntil:"domcontentloaded"});
    const frame=page.frameLocator("iframe"),key=k=>frame.locator('#keys [data-key="'+k+'"]');
    const board=frame.locator('body[data-state="ready"] #surface canvas.grid-canvas-art');
    await board.waitFor({timeout:20000});
    assert.equal(await frame.locator("#command").isVisible(),false);
    const state=()=>frame.locator("#records").textContent();
    const initial=await state();
    if(id==="river-crossing") await key("v").tap();
    else if(id==="chomper-maze")await key("wait").tap();
    else await key("pump").tap();
    assert.notEqual(await state(),initial,id+" action");
    await key("d").tap();
    await page.keyboard.press("ArrowLeft");
    await board.click();
    assert.ok(await board.isVisible());
    console.log(id+" passed portrait touch, keyboard and canvas interaction");
    await page.close();
  }
} finally { await browser.close(); }
