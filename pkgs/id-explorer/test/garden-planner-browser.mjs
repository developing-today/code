// node test/garden-planner-browser.mjs from pkgs/id-explorer.
// Only the in-memory plots below can be read or changed by this test.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium, firefox, webkit } from "playwright-core";
import { nectarRun } from "../player/club/garden.mjs";
import { tendPlot } from "../src/garden.mjs";

const origin="http://127.0.0.1:8021", path="/try/player/";
const assets=new Map();
for(const file of ["club/garden.mjs","club/garden.css","player.css","styles.css"]) {
  const source=file==="styles.css"?"../id/examples/roc-web-wasm/web/styles.css":"player/"+file;
  assets.set(path+file,{contentType:file.endsWith(".css")?"text/css":"text/javascript",body:await readFile(source)});
}
assets.set(path,{contentType:"text/html",body:`<!doctype html><meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <link rel="stylesheet" href="./styles.css"><link rel="stylesheet" href="./player.css">
  <link rel="stylesheet" href="./club/garden.css"><main></main>
  <script type="module">
    import { mountGarden } from "./club/garden.mjs";
    Object.defineProperty(navigator,"clipboard",{value:{async writeText(text){window.copied=text}}});
    await mountGarden(document.querySelector("main"));
  </script>`});

async function play(browser) {
  const plot=411, empty="0".repeat(1024);
  let row={day:"2026-12-12",plot,cells:empty,harvested:empty,planted:0,bloomed:0,nectar:0,revision:0};
  const {start,end,cells}=nectarRun(row,"we");
  for(const i of cells) {
    row=tendPlot(row,[[i,1],[i,5]]);
    if(i!==start && i!==end) row=tendPlot(row,[[i,6]]);
  }
  assert.equal(nectarRun(row,"we").moves,2);
  const writes=[], errors=[];
  let release;
  const gate=new Promise(resolve=>{ release=resolve; });
  async function player(name,width) {
    const page=await browser.newPage({viewport:{width,height:810},hasTouch:true,serviceWorkers:"block"});
    page.setDefaultTimeout(10000);
    page.on("pageerror",error=>errors.push(error.message));
    await page.route("**/*",async route=>{
      const req=route.request(), url=new URL(req.url());
      if(url.origin!==origin) return route.abort();
      if(assets.has(url.pathname)) return route.fulfill(assets.get(url.pathname));
      if(url.pathname!=="/try/garden/api") return route.fulfill({status:404});
      if(req.method()==="POST") {
        const data=req.postDataJSON();
        writes.push([name,data]);
        if(writes.length===2) await gate;
        row=tendPlot(row,data.moves);
        return route.fulfill({json:{...row,guest:true}});
      }
      if(url.searchParams.has("plot")) return route.fulfill({json:row});
      const plots=Array(1024).fill([0,0,0]);
      plots[plot]=[row.planted,row.bloomed,row.nectar];
      return route.fulfill({json:{plots,bloomed:row.bloomed,nectar:row.nectar}});
    });
    return page;
  }
  const wait=(page,n)=>page.waitForFunction(n=>document.querySelector("#garden-trail-count")?.textContent
    ===(n===1?"1 move":n+" moves"),n);
  const fits=async page=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  const phone=await player("phone",320), desktop=await player("desktop",1200);
  await phone.goto(origin+path+"?app=garden&plot="+plot);
  await phone.tap("#garden-run");
  await wait(phone,2);
  await fits(phone);
  await phone.tap("#garden-link");
  const link=await phone.evaluate(()=>window.copied);
  assert.deepEqual(Object.fromEntries(new URL(link).searchParams),{app:"garden",plot:String(plot),run:"we"});
  await desktop.goto(link);
  await wait(desktop,2);
  await desktop.press("#garden-board","r");
  await desktop.press("#garden-board","g");
  assert.equal(await desktop.getAttribute("#garden-tool-6","aria-pressed"),"true");
  assert.equal(writes.length,0);
  await desktop.press("#garden-board","Space");
  await wait(desktop,1);
  assert.deepEqual(writes[0],["desktop",{plot,moves:[[end,6]],day:row.day}]);
  await phone.bringToFront();
  await phone.reload();
  await wait(phone,1);
  await phone.tap("#garden-guide");
  const board=phone.locator("#garden-board");
  const width=await board.evaluate(el=>el.getBoundingClientRect().width);
  // The west gate is in column 0. Guide me centres it vertically if possible.
  const y=Math.floor(start/32);
  const top=Math.max(0,Math.min(24,y-4));
  const pending=phone.waitForRequest(req=>req.method()==="POST");
  try {
    await board.tap({position:{x:width/16,y:(y-top+.5)*width/8}});
    await pending;
    assert.equal(await phone.textContent("#garden-trail-count"),"1 move");
    assert.equal(await phone.getAttribute("#garden-trail","data-state"),"active");
    assert.ok(await phone.isDisabled("#garden-swap"));
    assert.ok(await phone.isDisabled("#garden-region"));
    assert.ok(await phone.isDisabled("#garden-travel"));
  } finally { release(); }
  await wait(phone,0);
  assert.deepEqual(writes[1],["phone",{plot,moves:[[start,6]],day:row.day}]);
  assert.equal(await phone.getAttribute("#garden-trail","data-state"),"complete");
  await phone.tap("#garden-swap");
  assert.equal(new URL(phone.url()).searchParams.get("run"),"ns");
  await fits(phone);
  await phone.tap("#garden-free");
  assert.equal(new URL(phone.url()).searchParams.has("run"),false);
  await desktop.bringToFront();
  await desktop.reload();
  await wait(desktop,0);
  row={...row,day:"2026-12-13",harvested:empty};
  await desktop.reload();
  await wait(desktop,nectarRun(row,"we").moves);
  assert.equal(await desktop.getAttribute("#garden-trail","data-state"),"active");
  assert.equal(writes.length,2);
  assert.deepEqual(errors,[]);
  await phone.close();
  await desktop.close();
}

async function travel(browser) {
  const page=await browser.newPage({viewport:{width:320,height:810},hasTouch:true,serviceWorkers:"block"});
  const errors=[], reads=[], writes=[];
  page.setDefaultTimeout(10000);
  page.on("pageerror",error=>errors.push(error.message));
  const empty="0".repeat(1024), plot=711;
  const home={plot,day:"2026-12-12",cells:empty,harvested:empty,revision:0,planted:0,bloomed:0,nectar:0};
  let away=tendPlot(home,[[0,2],[0,5]]);
  await page.route("**/*",async route=>{
    const req=route.request(), url=new URL(req.url());
    if(url.origin!==origin) return route.abort();
    if(assets.has(url.pathname)) return route.fulfill(assets.get(url.pathname));
    if(url.pathname!=="/try/garden/api") return route.fulfill({status:404});
    const zone=url.searchParams.get("zone");
    if(req.method()==="POST") {
      writes.push([url.search,req.postDataJSON()]);
      away=tendPlot(away,req.postDataJSON().moves);
      return route.fulfill({json:{...away,zone:15,guest:true}});
    }
    reads.push(url.search);
    // Simulate an older server returning the home plot to a different region.
    const row=zone==="15"?{...away,zone:15}:home;
    if(url.searchParams.has("plot")) return route.fulfill({json:row});
    const plots=Array(1024).fill([0,0,0]);
    plots[plot]=[row.planted,row.bloomed,row.nectar];
    return route.fulfill({json:{plots,bloomed:row.bloomed,nectar:row.nectar,zone:row.zone}});
  });
  const base=origin+path+"?app=garden&plot="+plot;
  const revision=n=>page.waitForSelector('#garden-board[data-revision="'+n+'"]');
  const visit=async (id,expected)=>{
    await page.selectOption("#garden-region",String(id));
    await Promise.all([page.waitForURL(expected),page.tap("#garden-travel")]);
  };
  await page.goto(base);
  await revision(0);
  assert.equal(await page.locator("#garden-region option").count(),16);
  await page.waitForFunction(()=>document.querySelector(".bc-summary").textContent.includes("0 of"));
  await visit(15,base+"&zone=15");
  await revision(2);
  await page.waitForFunction(()=>document.querySelector(".bc-goal progress").value===1);
  assert.equal(await page.textContent(".bc-travel span"),"2 / 16 visited");
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await page.press("#garden-board","6");
  await page.press("#garden-board","Space");
  await revision(3);
  await page.tap("#garden-run");
  await page.tap("#garden-link");
  const link=await page.evaluate(()=>window.copied);
  assert.equal(link,base+"&zone=15&run=we");
  await visit(0,base+"&run=we");
  await revision(0);
  assert.deepEqual(writes,[["?zone=15",{plot,moves:[[0,6]],day:home.day}]]);
  assert.deepEqual(new Set(reads),new Set(["","?plot=711","?zone=15","?plot=711&zone=15"]));
  await page.goto(link);
  await revision(3);
  assert.equal(await page.inputValue("#garden-region"),"15");
  await page.goto(base+"&zone=7");
  await page.waitForSelector(".bc-warning");
  await page.waitForFunction(()=>document.querySelector(".bc-summary").textContent.includes("unavailable"));
  assert.equal(await page.getAttribute("#garden-board","data-revision"),null);
  const last=reads.length;
  for(const invalid of ["16","01","1&zone=2","4&peer="]) {
    await page.goto(base+"&zone="+invalid);
    await page.waitForSelector('body[data-state="unavailable"]');
  }
  assert.equal(reads.length,last);
  assert.deepEqual(errors,[]);
  await page.close();
}

for(const engine of [chromium,firefox,webkit]) {
  const browser=await engine.launch();
  try {
    await play(browser);
    console.log(engine.name(),"Nectar run shared gates, link, touch, keyboard, pending save and UTC rollover OK");
    await travel(browser);
    console.log(engine.name(),"Garden region travel, isolated map, saving, links and stale responses OK");
  } finally { await browser.close(); }
}
