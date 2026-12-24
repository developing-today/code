// Oracle: the exact reviewed JSON is the only run sent. A valid signed
// result reappears with its original replay link. Run with Playwright.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { id, recorded, signer, viewer } from "./score-fixture.mjs";

const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({hasTouch:true,viewport:{width:360,height:756},userAgent:"Android IDLaunchpadAndroid/1.0 IDBuild/15"});
  page.setDefaultTimeout(7000);
  const {keys,sign}=await signer(), errors=[], posts=[];
  let receipt, proof, observation, token;
  let live=false, liveBatches=0, previous=0, started=0;
  page.on("pageerror",error=>errors.push(error.message));
  await page.route("**/*",async route=>{
    const req=route.request(), {pathname:path}=new URL(req.url());
    const reply=json=>route.fulfill({json});
    if (path==="/") return route.fulfill({contentType:"text/html",body:
      '<meta name="viewport" content="width=device-width,initial-scale=1">'+
      '<link rel="stylesheet" href="/player/player.css"><div id="status"></div><details id="scorebook"></details>'});
    if (path==="/.well-known/id-run-keys.json") return route.fulfill({status:403});
    if (path==="/try/player/run-keys.json") return reply(keys);
    if (path==="/try/league/api") return reply({format:"id.leaderboard/v1",scope:id,viewer,
      totalPlayers:receipt?1:0,offset:0,hasMore:false,
      viewerRank:receipt?{rank:1,totalPlayers:1,score:5,trust:receipt.mode==="live"?"audited":"verified"}:null,
      rows:receipt?[{receipt,trust:receipt.mode==="live"?"audited":"verified",playerId:viewer,score:5,runId:receipt.runId,displayName:"Pilot"}]:[]});
    if (req.method()==="POST") {
      posts.push(path);
      const data=req.postDataJSON();
      if (path.endsWith("/start")) {
        live=data.liveWitness===true;
        proof={header:live?data.header:data,frames:[]};
        if (live) {
          previous=started=Date.now();
          token=crypto.randomUUID();
          return reply({witnessToken:token});
        }
      }
      if (path.endsWith("/frames")) {
        proof.frames.push(...data.frames);
        if (live) {
          const now=Date.now();
          live=typeof token==="string" && token===data.witnessToken && now>previous && now-previous<=2000 &&
            data.frames.every(f=>!f.offline && Math.abs(f.nowMs-proof.header.startedAt-(now-started))<=1500);
          previous=now;
          if (live) {
            liveBatches++;
            token=crypto.randomUUID();
            if (proof.frames.at(-1).kind!=="end") return reply({witnessToken:token});
            if (liveBatches>=3 && now-started>=2000)
              observation={from:started,to:now,batches:liveBatches};
          }
        }
      }
      if (path.endsWith("/verify")) receipt=await sign(proof,observation);
      return reply({receipt});
    }
    if (path.endsWith(".mjs") || path.endsWith(".css")) {
      const file=["/live-session.mjs","/run-replay.mjs"].includes(path)?"../id/examples/roc-web-wasm/web"+path:"."+path;
      return route.fulfill({body:await readFile(file),contentType:path.endsWith(".css")?"text/css":"text/javascript"});
    }
    return route.abort();
  });
  await page.goto("https://id.test/");
  await page.evaluate(async bundle=>{
    const {mountScorebook}=await import("/player/club/scores.mjs");
    const {createAppServices}=await import("/player/club/app-services.mjs");
    const {canonicalRunJson,RunSession}=await import("/live-session.mjs");
    const id=bundle.header.appId;
    const services=createAppServices({id,hosted:true,canonicalRunJson,request:fetch.bind(window)});
    window.scoreServices=services;
    mountScorebook({id,game:{name:"Trio Drop"},host:document.querySelector("#scorebook"),redraw(){},
      services,
      exportRun:()=>bundle,listStoredRuns:async()=>[bundle],
      restartForWitness:async()=>{
        let score=0;
        const guest={snapshot:()=>JSON.stringify({score}),update:()=>{ score+=5; }};
        const session=new RunSession({appId:id,appVersion:1,buildSha256:bundle.header.buildSha256,guest,
          settings:{appVersion:1},participants:bundle.header.participants});
        session.start();
        window.playSession=session;
        return session;
      }});
    const reviewed=await services.review(bundle,bundle.header.participants[0].playerId,false);
    window.reviewedPreview=JSON.parse(reviewed.json);
    await reviewed.publish();
  },recorded());
  const preview=await page.evaluate(()=>window.reviewedPreview);
  assert.equal(preview.header.consent.replicate,undefined);
  assert.deepEqual(proof,preview);
  const prefix="/try/runs/"+preview.header.runId;
  assert.deepEqual(posts,["/try/runs/start",prefix+"/frames",prefix+"/verify"]);
  const tap=name=>page.getByRole("button",{name,exact:true}).tap();
  await page.locator("#scorebook > summary").tap();
  const initialStandings=page.waitForRequest(req=>req.url().includes("trust=all") && req.url().includes("aroundViewer=1"));
  await tap("Public standings");
  await initialStandings;
  await page.getByText("Pilot",{exact:true}).waitFor();
  const result=page.locator(".verified-scores li");
  assert.equal(await result.getByRole("link",{name:"Watch replay"}).getAttribute("href"),prefix+"?format=html");
  assert.match(await result.innerText(),/Replay checked/);
  await result.locator("summary").tap();
  assert.match(await result.innerText(),/Issued by https:/);
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
  assert.equal(await page.getByRole("link",{name:"Public replay library"}).getAttribute("href"),"/try/player/replays/");
  await page.evaluate(async ({viewer})=>{
    const {RunSession}=await import("/live-session.mjs");
    const bundle=window.reviewedPreview;
    let score=0;
    const guest={snapshot:()=>JSON.stringify({score}),update:()=>{ score+=5; }};
    const session=new RunSession({appId:bundle.header.appId,appVersion:1,buildSha256:bundle.header.buildSha256,guest,
      settings:{appVersion:1},participants:bundle.header.participants});
    session.start();
    const done=new Promise(resolve=>{
      window.scoreServices.witness(session,viewer,(text,r,finished)=>{ if (finished) resolve({text,r}); });
    });
    session.input("x");
    for (let i=0;i<11;i++) {
      // This is real-time observation, not playback.
      await new Promise(resolve=>setTimeout(resolve,210));
      session.tick({interval:210});
    }
    session.end();
    window.liveOutcome=await done;
  },{viewer});
  assert.match(await page.evaluate(()=>window.liveOutcome.text),/Live witnessed/);
  assert.equal(receipt.mode,"live");
  assert.ok(liveBatches>=3);
  await tap("Refresh");
  await page.locator(".verified-scores li").getByText(/Live witnessed/).waitFor();
  assert.equal(await page.locator(".verified-scores li a").getAttribute("href"),"/try/runs/"+receipt.runId+"?format=html");
  await page.getByText(/Filter by release or date/).tap();
  await page.getByLabel("Build SHA-256").fill("d".repeat(64));
  await page.getByLabel("Source revision").fill("f".repeat(40));
  await page.getByLabel("Received from (UTC)").fill("2023-11-14");
  await page.getByLabel("Through (UTC)").fill("2023-11-14");
  await page.getByLabel("Validation mode").selectOption("audited");
  const filtered=page.waitForRequest(req=>req.url().includes("trust=audited"));
  await tap("Apply filters");
  const query=new URL((await filtered).url()).searchParams;
  assert.equal(query.get("since"),String(Date.UTC(2023,10,14)));
  assert.equal(query.get("until"),String(Date.UTC(2023,10,15)-1));
  assert.equal(query.get("build"),"d".repeat(64));
  await page.locator(".verified-scores li").getByText(/Live witnessed/).waitFor();
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
  assert.deepEqual(errors,[]);
  console.log("Checked signed live result with",liveBatches,"challenge batches over",previous-started,"ms");
  console.log("360px scorebook checked upload, standings, live witness, filters and signed replay link");
} finally { await browser.close(); }
