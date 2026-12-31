// Oracle: the real Sudoku guest's cells and notes agree with the accessible
// controls before and after recovery. Run from id-explorer after building Sudoku.
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {readFileSync} from "node:fs";
import {chromium} from "playwright-core";

const wasm=readFileSync("../id/apps/sudoku/web/sudoku-web.wasm");
const entry=JSON.parse(readFileSync("src/packaged.json","utf8")).find(x=>x.id==="sudoku");
entry.wasmSha256=createHash("sha256").update(wasm).digest("hex");
const origin="https://id-launchpad.developing-today.workers.dev/try/player/";
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for(const width of [360,390,1280]){
    const page=await browser.newPage({viewport:{width,height:800},hasTouch:true,serviceWorkers:"block"});
    const errors=[];
    page.on("pageerror",e=>errors.push(e.message));
    await page.route("**/*",route=>{
      if(route.request().method()!=="GET")return route.abort();
      const url=route.request().url();
      if(url===origin+"catalog.json")return route.fulfill({json:[entry]});
      if(url===origin+"apps/sudoku-web.wasm")return route.fulfill({body:wasm,contentType:"application/wasm"});
      if(url===origin+"club/grid-canvas.mjs")return route.fulfill({path:"player/club/grid-canvas.mjs",contentType:"text/javascript"});
      return route.continue();
    });
    await page.clock.setFixedTime(new Date(1797646291436));
    await page.goto(origin+"?app=sudoku",{waitUntil:"domcontentloaded"});
    const cells=page.locator(".puzzle-cell");
    const action=name=>page.locator(".puzzle-actions").getByRole("button",{name,exact:true});
    const notes=action("Notes");
    const record=async()=>JSON.parse(await page.locator("#records").textContent());
    await notes.waitFor();
    const r=await record();
    assert.equal(r.level,"hard");
    const i=r.cells.join("").indexOf(".");
    const cell=cells.nth(i);
    const label=async expected=>assert.equal(await cell.getAttribute("aria-label"),
      "Row "+(Math.floor(i/9)+1)+", column "+(i%9+1)+" · "+expected);
    await label("Empty");
    await cell.press("Enter");
    await notes.tap();
    await action("3").tap();
    await label("Empty; notes 3");
    await page.reload({waitUntil:"domcontentloaded"});
    await notes.waitFor();
    assert.equal(await notes.getAttribute("aria-pressed"),"true");
    assert.equal(await cell.getAttribute("aria-pressed"),"true");
    await cell.press("4");
    await label("Empty; notes 3, 4");
    assert.equal((await record()).notes[i],"34");
    assert.equal((await record()).cells.join("")[i],".");
    await action("3").tap();
    await label("Empty; notes 4");
    await notes.tap();
    assert.equal(await notes.getAttribute("aria-pressed"),"false");
    await action("4").tap();
    await label("Placed 4");
    assert.equal((await record()).notes[i],"");
    await action("Erase").tap();
    await label("Empty");
    assert.deepEqual(errors,[]);
    await page.close();
    console.log("PASS Sudoku notes",width);
  }
}finally{await browser.close()}
