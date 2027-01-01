// Browser oracle: each legal white opening advances exactly two plies,
// using the real chess guest. No production writes or local test accounts.
import {chromium} from "playwright-core";
import assert from "node:assert/strict";
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const app of ["chess","checkers","pacifism","asteroids"]) {
    const page=await browser.newPage({viewport:{width:360,height:680},hasTouch:true,serviceWorkers:"block"});
    const errors=[];
    page.on("pageerror",e=>errors.push(e.message));
    await page.route("**/*",route=>route.request().method()==="GET" ? route.continue() : route.abort());
    // A newly added named export in the player can precede the public
    // rollout. Keep the diagnostics module on the same revision.
    await page.route(origin+"/try/platforms/diagnostics-panel.mjs",route=>route.fulfill({
      path:"platforms/diagnostics-panel.mjs",contentType:"text/javascript"}));
    for(const path of ["player.mjs","player.css","progress.mjs","hold.mjs","default-controls.mjs","virtual-stick.mjs","boards.mjs","board-bot.mjs","club/board-engine.mjs","club/grid-canvas.mjs","club/cli-sprites.mjs","graph-sync.mjs","graph-read.mjs","club/flight.mjs","commands.mjs","replay-viewer.mjs"]){
      await page.route(origin+"/try/player/"+path,route=>route.fulfill({
        path:"player/"+path,contentType:path.endsWith(".css")?"text/css":"text/javascript"}));
    }
    await page.goto(origin+"/try/player/?app="+app,{waitUntil:"domcontentloaded"});
    try {
      await page.locator('body[data-state="ready"][data-cabinet="play"]').waitFor({timeout:20000});
      for (const selector of ["#session-tabs","#step","#line","#seats","#autosave","#player-card"])
        assert.equal(await page.locator(selector).isVisible(),false,app+" hides "+selector);
      assert.ok(await page.locator("#leave-game").isVisible());
      assert.ok(await page.evaluate(()=>Math.abs(document.querySelector("main").getBoundingClientRect().height-innerHeight)<2));
      const discussion=page.locator("[data-public-room]");
      const summary=discussion.locator("summary").filter({hasText:"Public discussion · #"+app});
      await summary.waitFor({state:"attached"});
      assert.equal(await discussion.isVisible(),false,app+" keeps discussion off the playfield");
      await page.locator("#cabinet-tools").tap();
      assert.ok(await page.locator("#restart").isVisible());
      assert.ok(await summary.isVisible(),app+" exposes discussion in standalone Options");
      await summary.tap();
      assert.ok(await summary.evaluate(node=>node.parentElement.open));
      await page.locator("#cabinet-tools").tap();
      await page.locator('body[data-cabinet="play"]').waitFor({timeout:3000});
      assert.equal(await discussion.isVisible(),false,app+" hides discussion on return to play");
      if(app==="chess" || app==="checkers"){
        for(const [width,height] of [[730,350],[360,680]]){
          await page.setViewportSize({width,height});
          await page.locator(".tabletop").waitFor({timeout:3000});
          // Resize replaces the grid. Read both the node and its size in one task.
          const b=await page.evaluate(()=>{
            const el=document.querySelector(".tabletop");
            return {...el.getBoundingClientRect().toJSON(),display:getComputedStyle(el).display};
          });
          console.log(app,width,b);
          assert.ok(b.width>245 && Math.abs(b.width-b.height)<2 && b.y>=0 && b.y+b.height<=height);
          assert.equal(b.display,"grid");
        }
        const tap=async square=>page.locator('[data-square="'+square+'"]').tap();
        await page.selectOption(".board-mode","easy");
        await tap(app==="chess"?52:40);
        await tap(app==="chess"?44:33);
        await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).plies===2,null,{timeout:4000});
        assert.equal(await page.inputValue(".board-mode"),"easy");
        assert.equal(await page.inputValue("#seat"),"1");
        if(app==="chess"){
          await page.selectOption(".board-mode","tactical");
          await tap(51);
          await tap(35);
          await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).plies===4,null,{timeout:4000});
          assert.equal(await page.inputValue(".board-mode"),"tactical");
        }
      } else {
        const deck=await page.locator(app==="pacifism"?".flight-deck":".flight-stick").evaluate(el=>el.getBoundingClientRect().toJSON());
        assert.ok(deck && deck.y>=0 && deck.y+deck.height<=681,app+" controls fit");
      }
      if(app==="chess"){
        await page.route(origin+"/try/store/",r=>r.fulfill({contentType:"text/html",
          body:'<body style="margin:0"><div id="player" class="immersive"><iframe id="session" style="width:100%;height:100%;border:0" src="/try/player/?app=chess"></iframe></div></body>'}));
        await page.goto(origin+"/try/store/",{waitUntil:"domcontentloaded"});
        const frame=page.frameLocator("#session");
        await frame.locator('body[data-direct-game="store"][data-cabinet="play"][data-state="ready"]').waitFor({timeout:20000});
        assert.equal(await frame.locator("#leave-game").count(),0);
        assert.ok((await frame.locator(".tabletop").evaluate(el=>el.getBoundingClientRect().toJSON())).x>=32);
        await frame.locator("#cabinet-tools").tap();
        await frame.locator('body[data-cabinet="tools"]').waitFor();
        assert.equal(await frame.locator("[data-public-room]").isVisible(),false,"Store owns embedded discussion");
      }
      assert.deepEqual(errors,[]);
      console.log("PASS",app);
    }catch(error){
      console.error(app, JSON.stringify(await page.evaluate(()=>[document.body.dataset, ...["main","#surface",".board-session",".tabletop","#cabinet-tools"].map(s=>{
        const el=document.querySelector(s); if (!el) return null;
        return [s,el.getBoundingClientRect(),getComputedStyle(el).display,el.hidden]; })])));
      console.error(app,errors,await page.locator("#status").textContent(),(await page.locator("#records").textContent()).slice(0,450));
      console.error(error);
      process.exitCode=1;
    }
    await page.close();
  }
} finally { await browser.close(); }
