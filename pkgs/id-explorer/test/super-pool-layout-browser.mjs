// Use the real Pool controls, dialog HTML and styles with an isolated prop store.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const origin = "https://id.test";
const shell = await readFile("super/index.html","utf8");
const dialog = shell.match(/<dialog id="panel"[\s\S]*?<\/dialog>/)?.[0];
assert.ok(dialog,"use the shipped Super panel");
const html = `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<link rel="stylesheet" href="/hotel.css"><link rel="stylesheet" href="/fixtures.css">${dialog}
<script type="module">
import {backroom} from "/backroom.mjs";
let store;
globalThis.poolWrites=[];
backroom("pool",{panel(title){
  document.querySelector("#title").textContent=title;
  document.querySelector("#panel").showModal();
  return document.querySelector("#content");
},read:(_,fallback)=>store??fallback,watch:()=>{},onClose:()=>{},sound:()=>{},write(key,record){
  store=structuredClone(record);poolWrites.push({key,record:store});return true;
}});
</script>`;
const files = new Map([
  ["/",{body:html,contentType:"text/html"}],
  ["/hotel.css",{body:await readFile("super/hotel.css"),contentType:"text/css"}],
  ["/fixtures.css",{body:await readFile("super/fixtures.css"),contentType:"text/css"}],
  ["/backroom.mjs",{body:await readFile("super/backroom.mjs"),contentType:"text/javascript"}],
]);
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const [width,height] of [[320,640],[390,844],[430,932],[780,390]]) {
    const portrait=height>width;
    const page=await browser.newPage({viewport:{width,height},hasTouch:true,reducedMotion:"reduce"});
    await page.route("**/*",route=>{
      const r=route.request(),u=new URL(r.url());
      const file=r.method()==="GET"&&u.origin===origin&&files.get(u.pathname);
      return file?route.fulfill(file):route.abort();
    });
    await page.goto(origin);
    const panel=page.getByRole("dialog",{name:"Pool"});
    const canvas=panel.locator("canvas");
    await canvas.waitFor({state:"visible"});
    const bounds=await canvas.boundingBox();
    assert.ok(bounds);
    assert.ok(bounds.x>=0&&bounds.x+bounds.width<=width+1);
    const ballPixels=24*bounds.width/(portrait?424:680);
    if(portrait){
      assert.ok(bounds.height>bounds.width);
      assert.ok(ballPixels>12,`cue ball is too small at ${width}px: ${ballPixels}px`);
    }else assert.ok(bounds.width>bounds.height);
    assert.equal(await page.evaluate(()=>poolWrites.length),0);
    const strike=panel.getByRole("button",{name:"Strike",exact:true});
    assert.ok((await strike.boundingBox()).height>=44);
    await panel.getByRole("button",{name:"Edit",exact:true}).tap();
    assert.equal(await strike.isVisible(),false);
    await canvas.scrollIntoViewIfNeeded();
    const box=await canvas.boundingBox();
    const px=portrait?1-126/424:240/680,py=portrait?240/680:126/424;
    await canvas.tap({position:{x:box.width*px,y:box.height*py}});
    const first=await page.evaluate(()=>poolWrites.at(-1));
    assert.equal(first.key,"pool");
    const [x,y]=first.record.balls[0];
    assert.ok(Math.hypot(x-240,y-126)<5);
    await canvas.press(portrait?"ArrowDown":"ArrowRight");
    const second=await page.evaluate(()=>poolWrites.at(-1).record);
    assert.deepEqual(second.balls[0],[x+6,y]);
    assert.equal(Object.hasOwn(second,"shot"),false);
    await page.close();
    console.log("SUPER_POOL_LAYOUT_OK",width,height,ballPixels.toFixed(2));
  }
} finally { await browser.close(); }
