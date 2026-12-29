import {chromium} from "playwright-core";
import assert from "node:assert/strict";

// Use public guest binaries in an isolated browser. Stage this checkout's
// renderer and input adapters. No accounts or live score submissions.
const origin="https://id-launchpad.developing-today.workers.dev";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const id of ["asteroids","pacifism"]) {
    const page=await browser.newPage({viewport:{width:360,height:680},hasTouch:true,serviceWorkers:"block"});
    const errors=[];
    page.on("pageerror",e=>errors.push(e.message));
    await page.route("**/*",r=>r.request().method()==="GET" ? r.continue() : r.abort());
    await page.route(origin+"/try/super/",r=>r.fulfill({contentType:"text/html",
      body:'<body style="margin:0"><iframe style="width:100%;height:100%;border:0" src="/try/player/?app='+id+'&cabinet=1"></iframe>'}));
    for(const path of ["player.mjs","player.css","progress.mjs","boards.mjs","hold.mjs","default-controls.mjs","virtual-stick.mjs","club/atlas.mjs","club/retro.mjs","club/flight.mjs","club/grid-canvas.mjs","club/cli-sprites.mjs","graph-sync.mjs","graph-read.mjs","commands.mjs","replay-viewer.mjs"]){
      await page.route(origin+"/try/player/"+path,r=>r.fulfill({
        path:"player/"+path,contentType:path.endsWith(".css")?"text/css":"text/javascript"}));
    }
    const frame=page.frameLocator("iframe");
    const stick=frame.locator(".thumbstick");
    const records=async()=>JSON.parse(await frame.locator("#records").textContent());
    try {
      await page.goto(origin+"/try/super/",{waitUntil:"domcontentloaded"});
      await frame.locator('body[data-state="ready"] .thumbstick').waitFor({timeout:15000});
      const cdp=await page.context().newCDPSession(page);
      const touch=(type,...touchPoints)=>cdp.send("Input.dispatchTouchEvent",{type,touchPoints});
      const point=async(locator,id,dx=.5,dy=.5)=>{
        const b=await locator.boundingBox();
        assert.ok(b && b.y>=0 && b.y+b.height<=680 && b.x>=0 && b.x+b.width<=360,JSON.stringify(b));
        return {x:b.x+b.width*dx,y:b.y+b.height*dy,id};
      };
      const canvas=frame.locator("#surface canvas");
      const layout=async()=>canvas.evaluate(c=>{
        const {width,height}=c.getBoundingClientRect();
        const k=Math.min(width/c.width,height/c.height);
        return [c.width*k,c.height*k,document.querySelector("#controls").scrollHeight-document.querySelector("#controls").clientHeight];
      });
      const portrait=await layout();
      console.log(id,"portrait",portrait);
      assert.ok(portrait[1]>370 && portrait[0]>208 && portrait[2]<3);
      const state=await records();
      const aim=await point(stick,1,.5,.05);
      await touch("touchStart",aim);
      if(id==="asteroids"){
        const fire=frame.getByRole("button",{name:"Fire",exact:true});
        await touch("touchStart",aim,await point(fire,2));
        await frame.locator('[data-key=" "][data-held]').waitFor({timeout:2000});
        await frame.locator(".flight-meter").filter({hasText:/Heading 0°.*Speed [1-9]/}).waitFor({timeout:2000});
        const active=await records();
        assert.ok(active.ship_vx>0 && active.shots.length>0);
        await touch("touchMove",await point(stick,1,.95),await point(fire,2));
        await frame.locator(".flight-meter").filter({hasText:/Heading 90°/}).waitFor({timeout:2000});
      } else {
        await page.waitForTimeout(80);
        const active=await records();
        assert.ok(active.px>state.px && active.py===state.py,"up on portrait screen");
      }
      await touch("touchEnd");
      assert.equal(await frame.locator("#keys [data-held]").count(),0);
      if(id==="pacifism"){
        const before=await records();
        await page.keyboard.down("ArrowRight");
        await page.waitForTimeout(80);
        await page.keyboard.up("ArrowRight");
        assert.ok((await records()).py>before.py,"right on portrait screen");
      }
      await frame.locator("#pause").click();
      await stick.tap();
      assert.equal(await frame.locator("#pause").innerText(),"Resume");
      const paused=await records();
      await page.setViewportSize({width:730,height:350});
      await frame.locator("#surface canvas").evaluate(c=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      const landscape=await layout();
      console.log(id,"landscape",landscape);
      assert.ok(landscape[0]>340 && landscape[1]>195 && landscape[2]<3);
      assert.deepEqual(await records(),paused,"rotating a paused game preserves the run");
      // Use a real network transition mid-run. The same keyboard direction
      // follows the screen for Pacifism, but turns the ship for Asteroids.
      await page.context().setOffline(true);
      await frame.locator("#pause").click();
      await page.keyboard.press("ArrowRight");
      const right=await records();
      if(id==="pacifism") {
        assert.ok(right.px>paused.px && right.py===paused.py,"landscape right");
      } else {
        assert.equal(right.angle,(paused.angle+1)%16,"clockwise in landscape");
      }
      await page.setViewportSize({width:360,height:680});
      await page.context().setOffline(false);
      await frame.locator("#surface canvas").evaluate(c=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      const restored=await layout();
      assert.ok(restored[1]>370 && restored[0]>208);
      const before=await records();
      await page.keyboard.press("ArrowLeft");
      const left=await records();
      if(id==="pacifism") {
        assert.ok(left.py<before.py && left.px===before.px,"portrait left after reconnect");
      } else {
        assert.equal(left.angle,(before.angle+15)%16,"counterclockwise after reconnect");
      }
      assert.deepEqual(errors,[]);
      console.log("PASS",id);
    } catch (e) {
      console.error(id, errors,e.message,await frame.locator("#status").textContent(),(await frame.locator("#records").textContent()).slice(0,450));
      console.error(e);
      process.exitCode=1;
    }
    await page.close();
  }
} finally { await browser.close(); }
