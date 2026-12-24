// Replay a touch visit to the public guest under the candidate player assets.
import { chromium } from "playwright-core";
import assert from "node:assert/strict";
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({viewport:{width:360,height:680},hasTouch:true,serviceWorkers:"block"});
  const errors=[];
  page.setDefaultTimeout(5000);
  page.on("pageerror",err=>errors.push(err.message));
  await page.route("**/*",route=>route.request().method()==="GET"?route.continue():route.abort());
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
  const read=async()=>JSON.parse(await frame.locator("#records").textContent());
  const choose=frame.getByLabel("Choose class");
  await choose.selectOption("arcanist",{timeout:3500});
  assert.equal((await read()).class.toLowerCase(),"arcanist");
  await key("inv").tap();
  const panel=frame.locator("#surface .abyss-panel");
  const act=name=>panel.locator('[data-action="'+name+'"]');
  await act("unequip weapon").tap({timeout:3500});
  assert.match(await panel.innerText(),/Runed Staff/);
  await panel.locator('button[data-action^="equip "]').first().tap();
  assert.equal(await act("unequip weapon").count(),1);
  assert.equal(await act("use tonic").count(),1);
  await act("map").tap();
  await choose.selectOption("scout");
  const map=frame.locator(".abyss-surface canvas");
  const box=await map.boundingBox();
  assert.ok(box.width>=275,JSON.stringify(box));
  const touch=await page.context().newCDPSession(page);
  const point={x:box.x+box.width*0.42,y:box.y+box.height/2};
  await touch.send("Input.dispatchTouchEvent",{type:"touchStart",touchPoints:[point]});
  await touch.send("Input.dispatchTouchEvent",{type:"touchMove",touchPoints:[{...point,x:point.x+60}]});
  await touch.send("Input.dispatchTouchEvent",{type:"touchEnd",touchPoints:[]});
  await page.waitForTimeout(220);
  assert.equal((await read()).turns,1,"swipe exactly one turn");
  assert.equal(await choose.count(),0);
  assert.equal(await key("f").innerText(),"Shadow Step");
  await key("quests").tap();
  const quests=await frame.locator("#surface").innerText();
  console.log("Quest panel",quests.slice(0,340));
  assert.match(quests,/Quests/);
  assert.ok(await panel.locator(".abyss-entry").count()>0,quests);
  await act("map").tap();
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
  await key("commands").tap();
  await page.setViewportSize({width:1176,height:766});
  await key("map").click();
  await frame.locator("#surface").focus();
  const turns=(await read()).turns;
  await page.keyboard.press("ArrowDown");
  assert.equal((await read()).turns,turns+1);
  await key("inv").click();
  await act("use tonic").click();
  assert.equal((await read()).turns,turns+2);
  assert.deepEqual(errors,[]);
  console.log("PASS Abyss classes, bag, swipe, stairs, merchant, quests, run history, keyboard and tonic");
} finally { await browser.close(); }
