// Usage: node --experimental-transform-types signal/browser.mjs (no arguments).
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";
if (process.argv.length !== 2) throw new Error("Usage: node --experimental-transform-types signal/browser.mjs");
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
const base="https://id.test/try/signal/";
const types=new Map([["","text/html"],["app.mjs","text/javascript"],["model.mjs","text/javascript"],
  ["preview.mjs","text/javascript"],["style.css","text/css"]]);
try {
  for (const width of [320,360,1200]) {
    const page=await browser.newPage({viewport:{width,height:840},hasTouch:true,
      reducedMotion:width===320 ? "reduce":"no-preference"});
    page.setDefaultTimeout(8000);
    const errors=[];
    page.on("pageerror",e=>errors.push(e.message));
    page.on("console",msg=>{ if (msg.type()==="error") errors.push(msg.text()); });
    await page.route("**/*",async route=>{
      const req=route.request();
      const url=new URL(req.url());
    if (req.method()==="GET" && url.href===new URL("../haven/address.mjs",base).href)
      return route.fulfill({contentType:"text/javascript",body:await readFile(new URL("../haven/address.mjs",import.meta.url))});
      const file=url.pathname.slice("/try/signal/".length);
      if (!url.href.startsWith(base) || req.method()!=="GET" || !types.has(file)) {
        errors.push("Unexpected network request");
        return route.abort();
      }
      const res=await starterResponse(new Request(req.url()),{fetch:async()=>{
        const data=await readFile(new URL("./"+(file||"index.html"),import.meta.url));
        return new Response(data,{headers:{"content-type":types.get(file)}});
      }});
      await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
    });
    const fit=async()=>assert.ok(await page.evaluate(()=>
      document.documentElement.scrollWidth<=innerWidth &&
      Array.from(document.querySelectorAll(".tile")).every(cell=>{
        const r=cell.getBoundingClientRect();
        return r.width>=43 && r.height>=43 && Math.abs(r.width-r.height)<2;
      })));
    const grid=page.locator(".tile");
    await page.goto(base+"?dock=9&board=1&extra=discard");
    await grid.first().waitFor();
    await fit();
    assert.equal(await grid.count(),9);
    assert.equal(await page.getAttribute("#home","href"),"/try/haven/?dock=9");
    assert.equal(await page.innerText("#count"),"3/9");
    await page.tap("#hint");
    assert.equal(await page.locator(".mark").count(),1);
    assert.equal(await page.innerText("#turns"),"0");
    await page.locator(".mark").tap();
    await page.tap("#undo");
    assert.equal(await page.innerText("#turns"),"0");
    await grid.nth(3).tap();
    await page.tap("#restart");
    assert.equal(await page.innerText("#turns"),"0");
    // Oracle: the tutorial requires these three distinct quarter turns.
    await grid.nth(4).focus();
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Enter");
    await grid.nth(7).tap();
    await grid.nth(1).tap();
    await page.locator("#next").waitFor();
    assert.equal(await page.innerText("#best"),"3");
    assert.equal(await page.innerText("#count"),"9/9");
    await page.tap("#next");
    assert.equal(await page.innerText("#number"),"2");
    await page.fill("#choose","314");
    await page.tap("#go");
    await fit();
    assert.equal(await grid.count(),36);
    const layout=()=>grid.evaluateAll(nodes=>nodes.map(el=>el.getAttribute("aria-label")));
    const scramble=await layout();
    await grid.first().tap();
    await page.tap("#share");
    const link=await page.inputValue("#link");
    assert.equal(link,base+"?dock=9&board=314");
    await page.goto(link);
    await grid.first().waitFor();
    assert.deepEqual(await layout(),scramble);
    if (process.env.STORE_SCREENSHOTS)
      await page.screenshot({path:process.env.STORE_SCREENSHOTS+"/signal-"+width+".png",fullPage:true});
    await page.tap("#today");
    assert.ok(Number(await page.innerText("#number"))>=22);
    await page.goto(base+"?board=-8&dock=65");
    await grid.first().waitFor();
    assert.equal(await page.innerText("#best"),"3");
    assert.equal(await page.getAttribute("#home","href"),"/try/haven/?dock=1");
    // Oracle: three independent 5:3 frames, with no effects on game state.
    const frames=await page.evaluate(async()=>{
      const {preview}=await import("./preview.mjs");
      return [0,1,2].map(i=>{
        const canvas=preview(i,300);
        return [canvas.width,canvas.height,canvas.toDataURL().slice(-240)];
      });
    });
    assert.deepEqual(frames.map(f=>f.slice(0,2)),[[300,180],[300,180],[300,180]]);
    assert.equal(new Set(frames.map(f=>f[2])).size,3);
    assert.equal(await page.innerText("#turns"),"0");
    assert.deepEqual(errors,[]);
    console.log("Verified Signal Loom at",width,"including challenge, persistence and previews");
    await page.close();
  }
} finally {
  await browser.close();
}
