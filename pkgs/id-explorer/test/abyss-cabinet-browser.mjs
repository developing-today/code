// Replay a touch visit to the public guest under the candidate player assets.
import { chromium } from "playwright-core";
import assert from "node:assert/strict";
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({viewport:{width:360,height:680},hasTouch:true,serviceWorkers:"block"});
  page.on("pageerror",err=>console.error(err.message));
  await page.route(origin+"/try/super/",route=>route.fulfill({contentType:"text/html",
    body:'<body style="margin:0"><iframe style="width:100%;height:100%;border:0" src="/try/player/?app=abyss-ledger&cabinet=1"></iframe>'}));
  for(const path of ["player.mjs","player.css","club/grid-canvas.mjs","graph-sync.mjs"]){
    await page.route(origin+"/try/player/"+path,route=>route.fulfill({
      path:"player/"+path,contentType:path.endsWith(".css")?"text/css":"text/javascript"}));
  }
  await page.goto(origin+"/try/super/",{waitUntil:"domcontentloaded"});
  const frame=page.frameLocator("iframe");
  const key=name=>frame.locator('#keys [data-key="'+name+'"]');
  await frame.locator('body[data-state="ready"] .abyss-surface canvas').waitFor({timeout:30000});
  assert.equal(await frame.locator("#command").isVisible(),false);
  const rows=frame.locator(".midway-source");
  const before=await rows.textContent();
  await key("stairs").tap();
  assert.notEqual(await rows.textContent(),before);
  await key("talk").tap();
  await frame.locator("#surface button").first().waitFor({timeout:5000});
  assert.match(await frame.locator("#surface").innerText(),/Vespera/i);
  await key("ledger").tap();
  assert.match(await frame.locator("#surface").innerText(),/SHARDS/);
  await key("commands").tap();
  assert.equal(await frame.locator("#command").isVisible(),true);
  console.log("Abyss touch oracle passed: illustrated map, stairs step, trade, history and optional command input");
} finally { await browser.close(); }
