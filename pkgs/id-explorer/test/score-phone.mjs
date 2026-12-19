// Oracle: the exact reviewed JSON is the only run sent. A valid signed
// result reappears with its original replay link. Run with Playwright.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { id, recorded, signer, viewer } from "./score-fixture.mjs";

const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({hasTouch:true,viewport:{width:360,height:756}});
  page.setDefaultTimeout(7000);
  const {keys,sign}=await signer(), errors=[], posts=[];
  let receipt, proof;
  page.on("pageerror",error=>errors.push(error.message));
  await page.route("**/*",async route=>{
    const req=route.request(), {pathname:path}=new URL(req.url());
    const reply=json=>route.fulfill({json});
    if (path==="/") return route.fulfill({contentType:"text/html",body:
      '<meta name="viewport" content="width=device-width,initial-scale=1">'+
      '<link rel="stylesheet" href="/player/player.css"><div id="status"></div><details id="scorebook"></details>'});
    if (path==="/.well-known/id-run-keys.json") return reply(keys);
    if (path==="/try/league/api") return reply({format:"id.leaderboard/v1",scope:id,viewer,
      rows:receipt?[{receipt,trust:"verified",playerId:viewer,score:5,runId:receipt.runId,displayName:"Pilot"}]:[]});
    if (req.method()==="POST") {
      posts.push(path);
      const data=req.postDataJSON();
      if (path.endsWith("/start")) proof={header:data,frames:[]};
      if (path.endsWith("/frames")) proof.frames.push(...data.frames);
      if (path.endsWith("/verify")) receipt=await sign(proof);
      return reply({receipt});
    }
    if (path.endsWith(".mjs") || path.endsWith(".css")) {
      const file=path==="/live-session.mjs"?"../id/examples/roc-web-wasm/web/live-session.mjs":"."+path;
      return route.fulfill({body:await readFile(file),contentType:path.endsWith(".css")?"text/css":"text/javascript"});
    }
    return route.abort();
  });
  await page.goto("https://id.test/");
  await page.evaluate(async bundle=>{
    const {mountScorebook}=await import("/player/club/scores.mjs");
    const {createAppServices}=await import("/player/club/app-services.mjs");
    const {canonicalRunJson}=await import("/live-session.mjs");
    const id=bundle.header.appId;
    mountScorebook({id,game:{name:"Trio Drop"},host:document.querySelector("#scorebook"),redraw(){},
      services:createAppServices({id,hosted:true,canonicalRunJson,request:fetch.bind(window)}),
      exportRun:()=>bundle,listStoredRuns:async()=>[bundle]});
  },recorded());
  const tap=name=>page.getByRole("button",{name,exact:true}).tap();
  await page.locator("#scorebook > summary").tap();
  await tap("Public standings");
  await tap("Review current run");
  await tap("Cancel");
  await tap("Saved runs");
  await tap("Review saved run");
  const preview=JSON.parse(await page.locator("pre").textContent());
  assert.equal(posts.length,0);
  assert.equal(preview.header.consent.replicate,undefined);
  await tap("Publish replay & check score");
  await page.getByText("Pilot",{exact:true}).waitFor();
  assert.deepEqual(proof,preview);
  const prefix="/try/runs/"+preview.header.runId;
  assert.deepEqual(posts,["/try/runs/start",prefix+"/frames",prefix+"/verify"]);
  const result=page.locator(".verified-scores li");
  assert.equal(await result.getByRole("link",{name:"Watch replay"}).getAttribute("href"),prefix+"?format=html");
  assert.match(await result.innerText(),/Replay checked/);
  await result.locator("summary").tap();
  assert.match(await result.innerText(),/Issued by https:/);
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
  assert.deepEqual(errors,[]);
  console.log("360px scorebook checked preview, cancellation, saved offline run, upload and signed replay link");
} finally { await browser.close(); }
