// Exercise the local flight changes over a public Launchpad cabinet in a
// fresh Chromium profile. No account or private save is required.
import {chromium} from "playwright-core";
import assert from "node:assert/strict";
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({viewport:{width:360,height:680},hasTouch:true,serviceWorkers:"block"});
  page.on("pageerror",err=>console.error(err.message));
  page.on("response",response=>{if(response.status()>=400) console.error(response.status(),response.url().split("?")[0]);});
  await page.route(origin+"/try/super/",route=>route.fulfill({contentType:"text/html",
    body:'<body style="margin:0"><iframe style="width:100%;height:100%;border:0" src="/try/player/?app=asteroids&cabinet=1"></iframe>'}));
  for(const path of ["player.mjs","player.css","hold.mjs","default-controls.mjs","virtual-stick.mjs","club/flight.mjs","club/retro.mjs","club/grid-canvas.mjs","club/cli-sprites.mjs","graph-sync.mjs","graph-read.mjs"]){
    await page.route(origin+"/try/player/"+path,route=>route.fulfill({
      path:"player/"+path,contentType:path.endsWith(".css")?"text/css":"text/javascript"}));
  }
  await page.goto(origin+"/try/super/",{waitUntil:"domcontentloaded"});
  const frame=page.frameLocator("iframe");
  const stick=frame.locator(".flight-stick"), fire=frame.getByRole("button",{name:"Fire",exact:true});
  await frame.locator('body[data-state="ready"] .flight-stick').waitFor({timeout:30000});
  assert.equal(await frame.locator("#step").isVisible(),false);
  assert.equal(await frame.locator("#restart").isVisible(),false);
  const cdp=await page.context().newCDPSession(page);
  const touch=(type,...touchPoints)=>cdp.send("Input.dispatchTouchEvent",{type,touchPoints});
  const point=async(locator,id,dy=.5)=>{
    const b=await locator.boundingBox();
    assert.ok(b && b.y>=0 && b.y+b.height<=680, "control fits in the viewport");
    return {x:b.x+b.width/2,y:b.y+b.height*dy,id};
  };
  const aim=await point(stick,1,.05), trigger=await point(fire,2);
  await touch("touchStart",aim);
  await touch("touchStart",aim,trigger);
  await frame.locator('[data-key=" "][data-held]').waitFor({timeout:3000});
  await frame.locator('.flight-meter').filter({hasText:/Heading 0°.*Speed [1-9]/}).waitFor({timeout:3000});
  assert.equal(await frame.locator("#pause").innerText(),"Pause");
  await touch("touchEnd");
  assert.equal(await frame.locator("#keys [data-held]").count(),0);
  await frame.locator("#pause").click();
  await fire.tap();
  assert.equal(await frame.locator("#pause").innerText(),"Resume");
  await frame.locator("#cabinet-tools").click();
  assert.ok(await frame.locator("#step").isVisible());
  assert.ok(await frame.locator("#restart").isVisible());
  console.log("Cabinet oracle passed: portrait, first movement, concurrent fire, thrust, release, pause, options");
} finally { await browser.close(); }
