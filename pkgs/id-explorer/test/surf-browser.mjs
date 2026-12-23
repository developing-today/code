// Usage: node test/surf-browser.mjs after the pilot and portable build.
// One run uses Chromium's actual wall clock and multi-touch API. Another
// drives the same RAF callback with the pilot's exact input durations.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";
import { resolve } from "node:path";
import { chromium } from "playwright-core";
if(process.argv.length!==2)throw new Error("Usage: node test/surf-browser.mjs");
const dir=resolve("../../fleet-output");
const url=pathToFileURL(resolve(dir,"ID-Wake-Rush.html")).href;
if(process.env.ID_BROWSER_FONTS)process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
const errors=[];
let page,phase;
const state=()=>page.locator("#surf").evaluate(n=>({...n.dataset}));
async function shot(name) {
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
  await page.screenshot({path:resolve(dir,"surf-"+name+".png"),fullPage:true});
}
async function open(width,height,manual=false) {
  const context=await browser.newContext({viewport:{width,height},hasTouch:true,offline:true});
  page=await context.newPage();
  page.setDefaultTimeout(11000);
  page.on("pageerror",e=>errors.push(e.message));
  page.on("websocket",()=>errors.push("solo socket"));
  page.on("request",r=>{if(!/^(?:file|data|blob):/.test(r.url()))errors.push("external request");});
  if(manual)await page.addInitScript(()=>{
    let now=100,frames=[];
    window.requestAnimationFrame=callback=>frames.push(callback);
    window.advance=n=>{
      now+=n*1000/60;
      const callbacks=frames;frames=[];
      for(const fn of callbacks)fn(now);
    };
  });
  await page.goto(url);
  await page.waitForSelector('#surf[data-mode="ready"]');
  if(manual)await page.evaluate(()=>window.advance(0));
}
async function phone() {
  phase="real touch launch";
  await open(360,800);
  await shot("phone");
  await page.tap("#surfSound");
  await page.tap("#surfHelp");
  await page.tap("#surfResume");
  await page.tap("#surfRecords");
  await page.tap('[aria-label="Mint"]');
  await page.tap("#surfResume");
  await page.tap('[data-surf-level="2"]');
  assert.equal((await state()).hull,"2");
  await page.tap('[data-surf-level="0"]');
  const cdp=await page.context().newCDPSession(page);
  const touches=(type,...touchPoints)=>cdp.send("Input.dispatchTouchEvent",{type,touchPoints});
  const stick=await page.locator("#stick").boundingBox(),dash=await page.locator("#surfDash").boundingBox();
  const left={id:1,x:stick.x+stick.width*.18,y:stick.y+stick.height/2};
  const boost={id:2,x:dash.x+dash.width/2,y:dash.y+dash.height/2};
  await touches("touchStart",left);
  await touches("touchStart",left,boost);
  await page.waitForSelector("#surfDash.cool");
  await page.waitForSelector('#surf[data-tow="1"]');
  await touches("touchEnd");
  phase="autonomous motion";
  const before=await state();
  assert.ok(+before.x<=320);
  const seconds=Number(await page.innerText("#surfTime"));
  await page.waitForFunction(n=>Number(document.querySelector("#surfTime").textContent)<n-.75,seconds);
  assert.ok(+(await state()).frame>+before.frame+34);
  await shot("tow");
  phase="pause and restore";
  await page.tap("#surfPause");
  const paused=await state();
  await page.waitForTimeout(220);
  assert.deepEqual(await state(),paused);
  await page.reload();
  await page.waitForSelector('#surf[data-mode="paused"]');
  assert.deepEqual(await state(),paused);
  await page.tap("#surfResume");
  const box=await page.locator("#surfBoard").boundingBox();
  await touches("touchStart",{x:box.x+box.width/2,y:box.y+box.height*7.5/9,id:3});
  await page.waitForSelector('#surf[data-safe="1"]');
  await touches("touchEnd");
  assert.ok(+(await state()).score>=100);
  await page.evaluate(()=>window.dispatchEvent(new Event("blur")));
  assert.equal((await state()).mode,"paused");
  await page.tap("#surfNew");
  await page.setViewportSize({width:800,height:390});
  await shot("wide");
  await page.context().close();
  console.log("Surf touch passed simultaneous stick and dash, idle time, blur, reload, direct steering and deposit");
}
async function voyage() {
  phase="desktop launch";
  const run=JSON.parse(await readFile(resolve(dir,"surf-route.json"),"utf8"));
  await open(1280,840,true);
  await shot("desktop");
  const click=selector=>page.evaluate(selector=>document.querySelector(selector).click(),selector);
  phase="gamepad controls";
  const pad=await page.evaluate(()=>{
    const controller={axes:[-1,0],buttons:Array.from({length:16},()=>({pressed:false}))};
    Object.defineProperty(navigator,"getGamepads",{value:()=>[controller],configurable:true});
    controller.buttons[0].pressed=true;
    window.advance(0);
    window.advance(6);
    controller.buttons[0].pressed=false;
    controller.buttons[9].pressed=true;
    window.advance(1);
    const result={...document.getElementById("surf").dataset};
    delete navigator.getGamepads;
    return result;
  });
  assert.equal(pad.mode,"paused");
  assert.ok(+pad.x<500);
  await click("#surfNew");
  console.log("Surf gamepad axes, dash and pause passed with simulated gamepad input");
  await click('[data-surf-level="2"]');
  await click("#surfStart");
  await page.evaluate(()=>{
    window.finishes=[];
    window.addEventListener("wake-result",e=>window.finishes.push(e.detail));
  });
  phase="timeout without input";
  await page.evaluate(()=>{window.advance(0);for(let i=0;i<155;i++)window.advance(10);});
  assert.equal((await state()).mode,"result");
  await click("#surfRetry");
  assert.equal((await state()).frame,"0");
  assert.equal((await state()).practice,"true");
  assert.equal((await state()).score,"0");
  assert.equal(await page.evaluate(()=>window.finishes[0].status),"lost");
  await click("#surfPause");
  await click("#surfNew");
  await click('[data-surf-level="'+run.level+'"]');
  await click("#surfStart");
  let beforeScore=0,played=0;
  for(const [i,commands] of run.stages.entries()) {
    const prior=await state();
    phase="drive bay "+(i+1);
    const drive=async(part,init)=>page.evaluate(([commands,init])=>{
      if(init)window.advance(0);
      for(const [x,y,dash,ticks] of commands) {
        const code=x<0?"KeyA":x>0?"KeyD":y<0?"KeyW":y>0?"KeyS":"";
        if(code)window.dispatchEvent(new KeyboardEvent("keydown",{code}));
        if(dash)window.dispatchEvent(new KeyboardEvent("keydown",{code:"Space"}));
        for(let t=ticks;t>0;t-=6)window.advance(Math.min(t,6));
        if(code)window.dispatchEvent(new KeyboardEvent("keyup",{code}));
      }
    },[part,init]);
    const half=Math.floor(commands.length/2);
    await drive(commands.slice(0,half),true);
    await shot("bay"+(i+1));
    await drive(commands.slice(half),false);
    const end=await state();
    assert.equal(end.mode,"result",JSON.stringify(end));
    assert.equal(+end.total,(i+1)*3);
    await click("#surfInspect");
    assert.equal(await page.locator("#surfDialog").isVisible(),false);
    assert.equal(await page.locator("#surfResults").isVisible(),true);
    await page.evaluate(()=>window.advance(6));
    assert.deepEqual(await state(),end,"inspecting the bay must freeze the simulation");
    await click("#surfResults");
    assert.equal(await page.locator("#surfDialog").isVisible(),true);
    const results=await page.evaluate(()=>window.finishes);
    assert.equal(results.length,i+2,"reopening a result cannot double-count the score");
    const record=results.at(-1);
    played+=Number(end.frame);
    assert.deepEqual([record.stage,record.stageScore,record.runFrames,record.practice,record.control],
      [i+1,+end.score-beforeScore,played,false,"keyboard"]);
    assert.match(await page.innerText("#surfDialog"),/s warning/);
    if(i===2) {
      phase="read-only replay";
      const before=await page.evaluate(()=>[JSON.stringify(localStorage),window.finishes.length]);
      await click("#surfWatch");
      await page.waitForSelector("#surfReplay canvas");
      assert.match(await page.innerText("#surfReplay"),/Locally checked/);
      await page.getByRole("button",{name:"Pause",exact:true}).last().click();
      await page.getByRole("button",{name:"Step",exact:true}).click();
      assert.match(await page.innerText("#surfReplay"),/1 \/ \d+ frames/);
      const download=page.waitForEvent("download");
      await page.getByText("Export JSON",{exact:true}).click();
      const saved=await (await download).path();
      const file=JSON.parse(await readFile(saved,"utf8"));
      assert.equal(file.bays.length,3);
      assert.equal(Object.hasOwn(file,"runId"),false);
      await page.keyboard.press("Escape");
      await click("#surfOpenScores");
      await page.locator("#wakeScores article button").first().click();
      await page.waitForSelector("#surfReplay canvas");
      await page.keyboard.press("Escape");
      await page.keyboard.press("Escape");
      assert.deepEqual(await state(),end);
      assert.deepEqual(await page.evaluate(()=>[JSON.stringify(localStorage),window.finishes.length]),before);
      assert.equal(await page.locator("#surfDialog").isVisible(),true);
      phase="import and verify";
      await click("#surfInspect");
      await click("#surfRecords");
      await page.locator("#surfFile").setInputFiles(saved);
      await page.waitForSelector("#surfReplay canvas");
      assert.match(await page.innerText("#surfReplay"),/Locally checked/);
      await page.keyboard.press("Escape");
      await page.locator("#surfFile").setInputFiles({name:"wrong.json",mimeType:"application/json",
        buffer:Buffer.from(JSON.stringify({...file,end:file.end+"!"}))});
      await page.waitForSelector("#surfReplay");
      await page.locator("#surfReplay").getByText(/Unable to verify/).waitFor();
      assert.equal(await page.locator("#surfReplay canvas").count(),0);
      await page.keyboard.press("Escape");
      await click("#surfResume");
      await click("#surfResults");
      assert.deepEqual(await state(),end);
      assert.deepEqual(await page.evaluate(()=>[JSON.stringify(localStorage),window.finishes.length]),before);
      // The same successful final bay must start from the same checkpoint.
      await click("#surfRetry");
      const retry=await state();
      for(const k of ["stage","lap","seed","gear","score","x","y","hull","frame"])
        assert.equal(retry[k],prior[k],"retry changed "+k);
      assert.equal(retry.practice,"true");
      await click("#surfRecords");
      const paused=await state();
      assert.equal(paused.mode,"paused");
      await page.locator("#surfFile").setInputFiles(saved);
      await page.waitForSelector("#surfReplay canvas");
      await page.evaluate(()=>{
        const controller={axes:[0,0],buttons:Array.from({length:16},(_,i)=>({pressed:i===9}))};
        Object.defineProperty(navigator,"getGamepads",{value:()=>[controller],configurable:true});
        window.advance(1);
        window.advance(6);
        delete navigator.getGamepads;
      });
      assert.deepEqual(await state(),paused,"gamepad Start cannot resume a voyage under a replay");
      await page.keyboard.press("Escape");
      await click("#surfResume");
      await drive(commands,true);
      assert.equal((await state()).score,end.score);
      assert.equal(await page.evaluate(()=>window.finishes.at(-1).practice),true);
      assert.equal(await page.locator("#surfWatch").count(),0);
      assert.equal(await page.evaluate(()=>window.finishes.at(-1).runFrames),played);
    }
    beforeScore=+end.score;
    if(i<2)await click('[data-gear="'+run.upgrades[i]+'"]');
  }
  assert.equal(+(await state()).score,run.score);
  await shot("win");
  await click('[data-gear="again"]');
  const lap=await state();
  assert.equal(lap.practice,"true");
  assert.deepEqual([lap.lap,lap.mode,lap.stage,+lap.score],["1","playing","1",run.score]);
  await page.context().close();
  console.log("Surf desktop passed countdown defeat, retry, all nine rescues, upgrades, score",run.score,"and overtime");
}
try {
  await phone();
  await voyage();
  assert.deepEqual(errors,[]);
} catch(err) {
  console.error("Surf browser failure",phase,errors,await state().catch(()=>null));
  await page?.screenshot({path:resolve(dir,"surf-failure.png"),fullPage:true}).catch(()=>{});
  throw err;
} finally {await browser.close();}
