// Run against built/try on an isolated public Worker with real D1, sessions and graph.
import assert from "node:assert/strict";
import {chromium} from "playwright-core";
import {mf} from "./save-browser-worker.mjs";

let browser;
try {
  const {port}=await mf.ready;
  browser=await chromium.launch({args:["--no-proxy-server","--ignore-certificate-errors",
    "--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"]});
  const page=await browser.newPage({ignoreHTTPSErrors:true,hasTouch:true,viewport:{width:342,height:690},
    userAgent:"Mozilla/5.0 (Linux; Android 16) IDLaunchpadAndroid/1.0 IDGoogle/1"});
  const errors=[];
  page.setDefaultTimeout(12000);
  page.on("pageerror",e=>{errors.push(e.message);console.log("page error",e.message)});
  page.on("response",r=>{if(r.status()>=400)console.log("response",r.status(),new URL(r.url()).pathname)});
  page.on("console",m=>{if(m.type()==="error")console.log(m.text().slice(0,160))});
  const home="https://id.test/try/store/";
  const fit=()=>page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1);
  await page.goto(home);
  await page.locator("#store-menu").waitFor();
  for(const path of ["store/store.mjs","community/panel.css","player/player.mjs","store/account.mjs"]){
    const response=await page.evaluate(async name=>{const r=await fetch("/try/"+name);return [r.status,r.headers.get("cache-control")]},path);
    assert.equal(response[0],200,path);
    assert.equal(response[1],"no-cache",path);
  }
  assert.ok(await page.locator("#manage-ids").isVisible());
  for (const width of [320,342,390,1280]){
    await page.setViewportSize({width,height:690});
    assert.ok(await fit(),"home at "+width);
    assert.ok((await page.locator(".quick-links").boundingBox()).y<100);
  }
  await page.setViewportSize({width:342,height:690});
  await page.locator("#store-menu").tap();
  await page.locator(".store-sheet #active-profile").waitFor();
  await page.getByRole("button",{name:"Done",exact:true}).tap();
  await page.locator("#manage-ids").tap();
  await page.locator("#other-signin").waitFor();
  assert.equal(await page.locator("#android-google").count(),0);
  await page.locator("#close").tap();
  console.log("PASS: compact home, verified ID, settings and unavailable Android provider");
  // Chess has its own mobile browser tests. Exercise the real race page through the Worker.
  await page.route("**/try/player/?app=chess*",route=>route.fulfill({contentType:"text/html",body:"<main>Chess</main>"}));
  const races=page.locator("#racing-shelf");
  await races.locator('[data-pick="windward"]').waitFor();
  assert.deepEqual((await races.locator("[data-pick]").evaluateAll(nodes=>nodes.map(n=>n.dataset.pick))).slice(0,4),
    ["summit-circuit","windward","powder-gates","skyline-roll"]);
  await races.locator('[data-pick="windward"]').tap();
  await page.locator("#player.immersive[open] #session").waitFor();
  assert.match(await page.getAttribute("#session","src"),/races\/\?game=windward/);
  const race=page.frameLocator("#session");
  await race.getByRole("heading",{name:"Windward",exact:true}).waitFor();
  await race.getByRole("button",{name:"Start",exact:true}).tap();
  await race.getByRole("button",{name:"Pause",exact:true}).tap();
  await race.getByRole("heading",{name:"Paused",exact:true}).waitFor();
  await page.locator("#stop").tap();
  await page.waitForFunction(()=>!document.fullscreenElement && !document.querySelector("#player").open);
  await page.goto(home+"?apps=1&category=touch-games");
  await page.locator('#directory-list button[data-id="chess"]').waitFor();
  assert.equal(await page.locator("#directory-category").inputValue(),"Touch games");
  for (const id of ["sudoku","asteroids","windward","eight-queens","pacifism"])
    assert.equal(await page.locator('#directory-list button[data-id="'+id+'"]').count(),1,id);
  for (const id of ["wire-gauge-calculator","wire-gauge","brass-lantern-if","phpbb","irc"])
    assert.equal(await page.locator('#directory-list button[data-id="'+id+'"]').count(),0,id);
  console.log("PASS: touch game discovery, sailing, and one-tap race launch");
  await page.locator("#directory-close").tap();
  await page.locator("#games").tap();
  await page.locator('#directory-list button[data-id="chess"]').tap();
  const session=page.locator("#player.immersive[open] #session");
  await session.waitFor();
  await page.waitForFunction(()=>!document.fullscreenEnabled || document.fullscreenElement===document.documentElement);
  for (const [width,height] of [[342,690],[730,350]]) {
    await page.setViewportSize({width,height});
    await page.waitForFunction(()=>{
      const rect=document.querySelector("#session").getBoundingClientRect();
      return rect.x===0 && rect.y===0 && rect.width===innerWidth && rect.height===innerHeight;
    });
  }
  await page.locator("#stop").tap();
  await session.waitFor({state:"hidden"});
  await page.waitForFunction(()=>!document.fullscreenElement);
  await page.setViewportSize({width:342,height:690});
  await page.goto(home);
  console.log("PASS: browser fullscreen, edge-to-edge game and exit in both orientations");
  await page.locator(".quick-links a",{hasText:"Forums"}).tap();
  const reader=page.locator("[data-public-room][data-primary]");
  await reader.locator(".forum-index a").first().waitFor();
  assert.ok(await fit());
  const games=reader.locator('.forum-index a[href*="section=games"]');
  await games.tap();
  await reader.locator(".current-section").waitFor();
  await reader.locator(".write-topic").tap();
  await reader.getByLabel("Topic title").fill("Mountain rivals");
  await reader.locator("textarea").first().fill("What is your best time?");
  await reader.locator(".public-composer button[type=submit]").tap();
  const topic=reader.getByRole("button",{name:"Mountain rivals"});
  await topic.waitFor();
  await reader.locator(".current-section a").tap();
  await topic.tap();
  await reader.getByText("What is your best time?").waitFor();
  assert.ok(new URL(page.url()).searchParams.get("thread"));
  console.log("PASS: section posting, category index, topic and thread");
  await reader.locator(".room-tabs a",{hasText:"Chat"}).tap();
  await reader.locator(".chat-window").waitFor();
  await reader.getByRole("button",{name:"Change room"}).tap();
  await reader.locator(".switch-room .discussion-directory a").first().waitFor();
  await reader.getByRole("button",{name:"Cancel",exact:true}).tap();
  await reader.locator(".public-composer textarea").fill("Race tonight?");
  await reader.locator(".public-composer button[type=submit]").tap();
  await reader.locator(".chat-window").getByText("Race tonight?").waitFor();
  assert.ok(await fit());
  await page.goto(home);
  await page.locator("#search").fill("phpbb");
  await page.locator('#cards button[data-id="phpbb"]').tap();
  await reader.locator(".forum-index").waitFor();
  assert.deepEqual(errors,[]);
  console.log("PASS: room browser, live message, direct search result and no page errors");
} finally {await browser?.close();await mf.dispose()}
