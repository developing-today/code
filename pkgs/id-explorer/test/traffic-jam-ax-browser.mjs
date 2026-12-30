// Render a fixed synthetic guest record with the real presenter. Browser
// requests are fulfilled from this checkout; no production service is contacted.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page = await browser.newPage();
  const origin = "http://traffic-jam.test";
  const modules = new Set(["grid-canvas.mjs","cli-sprites.mjs"]);
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    const file=url.pathname.slice(1);
    if(modules.has(file))return route.fulfill({
      path:fileURLToPath(new URL("../player/club/"+file,import.meta.url)),
      contentType:"application/javascript",
    });
    if(file)return route.abort();
    return route.fulfill({contentType:"text/html",body:'<!doctype html><main id="surface"><pre></pre></main>'});
  });
  await page.goto(origin);
  await page.evaluate(async () => {
    const {createGridCanvas}=await import("/grid-canvas.mjs");
    const base=[".AA.BB","......","XX...C","DDEE.C","FFFGGH",".II..H"];
    const cars=[{id:"X",row:2,col:0,horizontal:true,length:2},{id:"D",row:3,col:0,horizontal:true,length:2}];
    const root=document.querySelector("#surface"), commands=[];
    let moved=false;
    let present;
    const render=()=>{
      const pre=document.createElement("pre");
      root.replaceChildren(pre);
      const rows=base.slice();
      if(moved)rows[2]=".XX..C";
      return present(pre,"",{
        app_id:"traffic-jam",rows,cars:cars.map(c=>({...c,col:c.id==="X"&&moved?1:c.col})),
        moves:Number(moved),name:"Side Street",status:"playing",seed:1,episode:1,episodes:1,par:8,exit_row:2,
      });
    };
    const resetPresenter=()=>{present=createGridCanvas("traffic-jam",cmd=>{
      commands.push(cmd);
      if(cmd==="Xr1")moved=true;
      if(cmd==="undo"||cmd==="restart")moved=false;
      render();
    });return render()};
    window.fixture={commands,resetPresenter};
    if(!resetPresenter())throw Error("presenter refused fixture");
  });
  const byName=name=>page.getByRole("button",{name,exact:true});
  const legal=()=>page.getByRole("button",{name:/move Car .* here/}).count();
  assert.equal(await legal(),0);
  await byName("Row 3, column 1 · Car X").focus();
  await page.keyboard.press("Enter");
  assert.equal(await page.getByRole("button",{name:"Row 3, column 1 · Car X",pressed:true,exact:true}).count(),1);
  assert.equal(await legal(),3);
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  assert.equal(await page.locator(":focus").getAttribute("aria-label"),"Row 3, column 3 · Lane · move Car X here");
  await page.keyboard.press("Enter");
  assert.deepEqual(await page.evaluate(()=>window.fixture.commands),["Xr1"]);
  for(const col of [1,4,5])assert.equal(await byName("Row 3, column "+col+" · Lane · move Car X here").count(),1);
  assert.equal(await byName("Row 2, column 1 · Lane").count(),1);
  const snapshot=await page.locator(".puzzle-deck").ariaSnapshot();
  assert.match(snapshot,/button "Row 3, column 4 · Lane · move Car X here"/);
  assert.match(await page.getByRole("status").textContent(),/Legal destinations: row 3, column 1; row 3, column 4; row 3, column 5/);
  await byName("Row 4, column 1 · Car D").click();
  assert.equal(await legal(),0);
  assert.equal(await page.getByRole("button",{name:"Row 4, column 1 · Car D",pressed:true,exact:true}).count(),1);
  assert.match(await page.getByRole("status").textContent(),/Car D is blocked/);
  await page.evaluate(()=>window.fixture.resetPresenter());
  assert.equal(await legal(),0);
  assert.equal(await page.getByRole("button",{pressed:true}).count(),0);
  await byName("Row 3, column 2 · Car X").click();
  await byName("Undo").click();
  assert.equal(await legal(),0);
  await byName("Row 3, column 1 · Car X").click();
  assert.equal(await legal(),3);
  await byName("Restart").click();
  assert.equal(await legal(),0);
  assert.equal(await page.getByRole("button",{pressed:true}).count(),0);
  console.log("TRAFFIC_JAM_AX_BROWSER_OK");
} finally {
  await browser.close();
}
