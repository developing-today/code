// An isolated Worker, its local player, and a real guest. No public writes.
import assert from "node:assert/strict";
import {chromium} from "playwright-core";
import {mf} from "./save-browser-worker.mjs";

let browser;
try {
  const {port}=await mf.ready;
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:["--no-proxy-server",
    "--ignore-certificate-errors","--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"]});
  for (const mobile of [true,false]) {
    const page=await browser.newPage({viewport:mobile?{width:360,height:690}:{width:1250,height:780},
      hasTouch:mobile,isMobile:mobile,serviceWorkers:"block",ignoreHTTPSErrors:true});
    const errors=[];
    page.setDefaultTimeout(12000);
    page.on("pageerror",e=>errors.push(e.message));
    page.on("response",r=>{if(r.status()>=400)console.log(r.status(),new URL(r.url()).pathname)});
    try {
      await page.goto("https://id.test/try/player/?app=asteroids",{waitUntil:"domcontentloaded"});
      const canvas=page.locator('body[data-state="ready"] #surface canvas.atlas-art');
      await canvas.waitFor();
      const state=async()=>JSON.parse(await page.locator("#records").textContent());
      const box=await canvas.boundingBox();
      const w=mobile?260:480,h=mobile?500:288,scale=Math.min(box.width/w,box.height/h);
      const point=(x,y)=>[box.x+box.width/2+(x-w/2)*scale,box.y+box.height/2+(y-h/2)*scale];
      const tap=(x,y)=>mobile?page.touchscreen.tap(...point(x,y)):page.mouse.click(...point(x,y));
      const initial=await state();
      console.log("Arena",mobile?"touch":"mouse",box,initial.angle,initial.phase);
      await tap(w/2,12);
      assert.deepEqual(await state(),initial,"score bar should not start flight");
      // South in guest coordinates is screen right when the phone is upright.
      await tap(...(mobile?[218,260]:[240,240]));
      await page.waitForFunction(()=>{
        const s=JSON.parse(document.querySelector("#records").textContent);
        return s.angle===4 && s.shots.some(([, ,vx,vy])=>vx===0 && vy>0);
      },null,{timeout:3000});
      assert.equal((await state()).ship_vy,0);
      assert.equal((await state()).shots.length,1);
      console.log("PASS single shot after turn",mobile);
      const start=mobile?point(218,260):point(240,240);
      const end=mobile?point(130,440):point(70,156);
      const cdp=await page.context().newCDPSession(page);
      const touch=(type,points)=>cdp.send("Input.dispatchTouchEvent",{type,touchPoints:points});
      if (mobile) {
        await touch("touchStart",[{x:start[0],y:start[1],id:1}]);
        await touch("touchMove",[{x:end[0],y:end[1],id:1}]);
      } else {
        await page.mouse.move(...start);
        await page.mouse.down();
        await page.mouse.move(...end);
      }
      await page.waitForFunction(()=>{
        const s=JSON.parse(document.querySelector("#records").textContent);
        return s.angle===8 && s.shots.some(([, ,vx,vy])=>vx<0 && vy===0);
      },null,{timeout:3000});
      if (mobile) await touch("touchEnd",[]);
      else await page.mouse.up();
      assert.equal(await canvas.evaluate(c=>c.rockTarget),undefined);
      await page.keyboard.press("ArrowLeft");
      assert.equal((await state()).angle,7);
      console.log("PASS dragged aim, release and keyboard",mobile);
      // Pixel probes cover the actual ticking guest, including projectiles
      // that leave the saucer before it vanishes.
      for(const bolt of [false,true]){
        await page.waitForFunction(bolt=>{
          const state=JSON.parse(document.querySelector("#records").textContent);
          if (!(bolt?state.ufo_shots_count:state.ufo_active)) return false;
          const c=document.querySelector("#surface canvas.atlas-art");
          const pixels=c.getContext("2d").getImageData(0,0,c.width,c.height).data;
          for(let i=0;i<pixels.length;i+=4) {
            if (pixels[i]===255 && pixels[i+1]===(bolt?50:114) && pixels[i+2]===(bolt?125:182)) return true;
          }
          return false;
        },bolt,{timeout:15000});
      }
      console.log("PASS live saucer and enemy fire",mobile);
      await page.locator("#pause").click();
      const paused=await state();
      await tap(...(mobile?[190,260]:[260,225]));
      assert.deepEqual(await state(),paused,"aim must not resume a manual pause");
      assert.deepEqual(errors,[]);
      console.log("PASS paused",mobile);
    } catch(error) {
      console.error(errors,(await page.locator("#records").textContent({timeout:1000}))?.slice(0,680));
      throw error;
    } finally { await page.close(); }
  }
} finally {
  await browser?.close();
  await mf.dispose();
}
