// Fleet after installing Playwright. Only a routed fake origin is used.
// Oracle: exact request trace, consent state and trust separation. The
// signature and archived worker have their own integration checks.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {chromium} from "playwright-core";
if(process.argv.length!==2)throw Error("Usage: node test/wake-sharing-browser.mjs");
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({viewport:{width:360,height:800}});
  page.setDefaultTimeout(7000);
  const calls=[],errors=[];
  const id="a".repeat(64);
  const file={rules:"wake-rush/60hz-wr1/v1",seed:0,level:1,bays:[{controls:"5㌀",next:null}],
    build:"b".repeat(64),end:"WR1"};
  const row={id:"pilot",name:"Captain",score:500,frames:5,posted:123456789,control:"touch"};
  const proof={resultId:id,playerId:row.id};
  let downgrade=false, rejectReplay=false, badgeName="Captain", missingProfile=false, forceResult422=false, forceResult409Once=false, globalRankUrl="";
  let replay409Error="", replay409AfterRecovery=false, profile409=false, forceResult409All=false;
  const script=await readFile(new URL("../reach/surf-records.mjs",import.meta.url),"utf8");
  const style=await readFile(new URL("../reach/reach.css",import.meta.url),"utf8");
  page.on("pageerror",e=>errors.push(e.message));
  await page.route("**/*",route=>{
    const req=route.request(),url=new URL(req.url());
    assert.equal(url.origin,"https://wake.test");
    if(url.pathname==="/")return route.fulfill({contentType:"text/html",
      body:'<style>'+style+'</style><body data-league="1"><script type="module" src="/surf-records.mjs"></script>'});
    if(url.pathname==="/surf-records.mjs")return route.fulfill({contentType:"text/javascript",body:script});
    if(url.pathname==="/wake-proof.mjs")return route.fulfill({contentType:"text/javascript",body:
      'export async function fetchWakeProof(row,{signal,board}){'+
      'if(signal.aborted || board.level!==1 || board.stage!==1 || row.id!=="pilot" || window.rejectProof)throw Error("Bad proof");'+
      'return {file:window.file,receipt:row.receipt};}'});
    if(url.pathname==="/try/player/profile")return route.fulfill({json:{id:"pilot",name:badgeName}});
    if(url.pathname!=="/try/league/api")return route.abort();
    if(url.searchParams.get("scope")==="wake-rush") {
      globalRankUrl=url.search;
      return route.fulfill({json:{format:"id.leaderboard/v1",scope:"wake-rush",totalPlayers:9420,
        viewerRank:{rank:9420,totalPlayers:9420,score:500,trust:"verified"},rows:[]}});
    }
    const checked=url.searchParams.get("trust")==="verified";
    const message=req.postDataJSON();
    calls.push({checked,message});
    if(message?.action==="profile" && profile409) {
      return route.fulfill({status:409,json:{error:"Profile update conflict."}});
    }
    if(message?.action==="profile" && message.name?.includes("\u200b")) {
      return route.fulfill({status:400,json:{error:"Use a display name of 1–24 characters."}});
    }
    if(message?.action==="profile") {
      missingProfile=false;
      if(replay409AfterRecovery) { replay409Error="Wake Rush replay storage limit reached."; }
      return route.fulfill({json:{viewer:"pilot",profile:{id:"pilot",name:message.name||"Pilot"},selfReported:true,rows:[]}});
    }
    if(message?.action==="replay" && replay409Error) {
      return route.fulfill({status:409,json:{error:replay409Error}});
    }
    if(message?.action==="replay" && rejectReplay) {
      return route.fulfill({status:503,json:{error:"Wake Rush verification unavailable."}});
    }
    if(message?.action==="result" && (forceResult409All || forceResult409Once)) {
      if(!forceResult409All) forceResult409Once=false;
      return route.fulfill({status:409,json:{error:"Publish a League name before posting a result."}});
    }
    if(message?.action==="result" && forceResult422) {
      return route.fulfill({status:422,json:{error:"Wake Rush board limit reached for this profile."}});
    }
    const signed=checked && !downgrade;
    return route.fulfill({json:{viewer:"pilot",profile:missingProfile?null:{id:"pilot",name:"Captain"},selfReported:!signed,
      rows:[signed?{...row,artifactId:id,trust:"verified",receipt:proof}:row]}});
  });
  await page.goto("https://wake.test/");
  await page.evaluate(file=>{
    window.file=file;
    window.watches=0;
    window.syncEvents=[];
    window.addEventListener("id-sync-state",e=>window.syncEvents.push(e.detail));
    window.dispatchEvent(new CustomEvent("wake-result",{detail:{level:1,stage:1,lap:0,status:"upgrade",
      runId:"private",attempt:1,stageScore:500,stageFrames:5,control:"touch",practice:false,replay:file}}));
  },file);
  await page.waitForFunction(()=>window.syncEvents.some(e=>e.state==="synced"));
  const posts=()=>calls.filter(c=>c.message);
  assert.deepEqual(posts(),[{checked:true,message:{action:"replay",file,control:"touch",consent:true}}]);
  assert.deepEqual(await page.evaluate(()=>window.syncEvents.map(e=>e.state)),["uploading","synced"]);
  await page.evaluate(file=>{
    window.dispatchEvent(new CustomEvent("wake-records",{detail:{level:1,stage:1,lap:0,
      replayFor:()=>({watch:()=>window.watches++}),
      watchChecked:(value,row,receipt)=>{window.checked={value,row,receipt};}}}));
  },file);
  const button=name=>page.getByRole("button",{name,exact:true});
  const source=page.getByLabel("Leaderboard");
  assert.equal(await source.inputValue(),"verified");
  await page.getByText("Global rank #9,420 of 9,420").waitFor();
  assert.match(globalRankUrl,/scope=wake-rush/);
  assert.match(globalRankUrl,/cohort=all/);
  assert.match(globalRankUrl,/trust=all/);
  assert.equal(await button("Review & share replay").count(),0);
  assert.equal(await button("Share score only").count(),0);
  const watch=button("Verify & replay");
  await watch.waitFor();
  await page.evaluate(()=>{window.rejectProof=true;});
  await watch.click();
  await page.getByText(/Replay unavailable/).waitFor();
  assert.equal(await page.evaluate(()=>window.checked),undefined);
  await page.evaluate(()=>{window.rejectProof=false;});
  await watch.click();
  assert.deepEqual(await page.evaluate(()=>window.checked.value),file);
  assert.deepEqual(await page.evaluate(()=>window.checked.receipt),proof);
  // Replay verification outage automatically falls back to self-reported score upload.
  rejectReplay=true;
  await page.evaluate(file=>{
    window.syncEvents=[];
    window.dispatchEvent(new CustomEvent("wake-result",{detail:{level:1,stage:1,lap:0,status:"upgrade",
      runId:"fallback",attempt:1,stageScore:500,stageFrames:5,control:"touch",practice:false,replay:file}}));
  },file);
  await page.waitForFunction(()=>window.syncEvents.some(e=>e.state==="synced"));
  assert.deepEqual(posts().at(-1),{checked:false,message:{action:"result",score:500,frames:5,control:"touch"}});
  // Switching to Cached runs clears stale Global rank banner.
  await source.selectOption("local");
  assert.equal(await page.locator("#wakeScores .rank-summary").isVisible(),false);
  // Invalid badgeName causing 400 on profile retries once with { action: "profile" }.
  badgeName="Bad\u200bName";
  missingProfile=true;
  const beforeProfileRetry=posts().length;
  await page.evaluate(()=>{
    window.syncEvents=[];
    window.dispatchEvent(new CustomEvent("wake-result",{detail:{level:1,stage:1,lap:0,status:"upgrade",
      runId:"badname",attempt:1,stageScore:510,stageFrames:5,control:"touch",practice:false}}));
  });
  await page.waitForFunction(()=>window.syncEvents.some(e=>e.state==="synced"));
  assert.deepEqual(posts().slice(beforeProfileRetry),[
    {checked:false,message:{action:"profile",name:"Bad\u200bName"}},
    {checked:false,message:{action:"profile"}},
    {checked:false,message:{action:"result",score:510,frames:5,control:"touch"}},
  ]);
  // 409 on result (withdrawn in another tab) recreates profile once WITHOUT name override and retries upload.
  badgeName="Captain";
  forceResult409Once=true;
  const before409=posts().length;
  await page.evaluate(()=>{
    window.syncEvents=[];
    window.dispatchEvent(new CustomEvent("wake-result",{detail:{level:1,stage:1,lap:0,status:"upgrade",
      runId:"rejoin409",attempt:1,stageScore:520,stageFrames:5,control:"touch",practice:false}}));
  });
  await page.waitForFunction(()=>window.syncEvents.some(e=>e.state==="synced"));
  assert.deepEqual(posts().slice(before409),[
    {checked:false,message:{action:"result",score:520,frames:5,control:"touch"}},
    {checked:false,message:{action:"profile"}},
    {checked:false,message:{action:"result",score:520,frames:5,control:"touch"}},
  ]);
  // Replay storage-limit 409 skips profile POST and falls straight through to result upload.
  rejectReplay=false;
  replay409Error="Wake Rush replay storage limit reached.";
  const beforeStorage409=posts().length;
  await page.evaluate(file=>{
    window.syncEvents=[];
    window.dispatchEvent(new CustomEvent("wake-result",{detail:{level:1,stage:1,lap:0,status:"upgrade",
      runId:"limit409",attempt:1,stageScore:525,stageFrames:5,control:"touch",practice:false,replay:file}}));
  },file);
  await page.waitForFunction(()=>window.syncEvents.some(e=>e.state==="synced"));
  assert.deepEqual(posts().slice(beforeStorage409).map(c=>c.message.action),["replay","result"]);
  replay409Error="";
  // Non-storage replay 409 recovers profile (without name), then post-recovery storage-limit 409 still falls through to result.
  replay409Error="Publish a League name before posting a replay.";
  replay409AfterRecovery=true;
  const beforePostRec409=posts().length;
  await page.evaluate(file=>{
    window.syncEvents=[];
    window.dispatchEvent(new CustomEvent("wake-result",{detail:{level:1,stage:1,lap:0,status:"upgrade",
      runId:"postrec409",attempt:1,stageScore:526,stageFrames:5,control:"touch",practice:false,replay:file}}));
  },file);
  await page.waitForFunction(()=>window.syncEvents.some(e=>e.state==="synced"));
  assert.deepEqual(posts().slice(beforePostRec409).map(c=>c.message.action),["replay","profile","replay","result"]);
  assert.deepEqual(posts().slice(beforePostRec409)[1],{checked:false,message:{action:"profile"}});
  replay409Error="";
  replay409AfterRecovery=false;
  // Permanent 422 on publicResult drops run from retry queue instead of looping as Queued.
  forceResult422=true;
  await page.evaluate(()=>{
    window.syncEvents=[];
    window.dispatchEvent(new CustomEvent("wake-result",{detail:{level:1,stage:1,lap:0,status:"upgrade",
      runId:"reject422",attempt:1,stageScore:530,stageFrames:5,control:"touch",practice:false}}));
  });
  await page.waitForFunction(()=>window.syncEvents.some(e=>e.label?.includes("couldn't be ranked")));
  assert.equal(await page.evaluate(()=>localStorage.getItem("aurora.wake.queue.v1")),null);
  forceResult422=false;
  // Transient 409 on recoverProfile() with 2 queued items keeps BOTH items queued (neither dropped).
  profile409=true;
  forceResult409All=true;
  await page.evaluate(()=>{
    localStorage.setItem("aurora.wake.queue.v1",JSON.stringify([
      {row:{level:1,stage:1,lap:0,score:601,frames:10,id:"runA/1/0/1",posted:1001,control:"touch",practice:false,finished:true},replay:null},
      {row:{level:1,stage:1,lap:0,score:602,frames:10,id:"runB/1/0/1",posted:1002,control:"touch",practice:false,finished:true},replay:null},
    ]));
    window.syncEvents=[];
    window.dispatchEvent(new Event("online"));
  });
  await page.waitForFunction(()=>window.syncEvents.some(e=>e.state==="queued"));
  const keptIds=await page.evaluate(()=>JSON.parse(localStorage.getItem("aurora.wake.queue.v1")||"[]").map(x=>x.row.id));
  assert.deepEqual(keptIds,["runA/1/0/1","runB/1/0/1"]);
  profile409=false;
  forceResult409All=false;
  await page.evaluate(()=>{localStorage.removeItem("aurora.wake.queue.v1");});
  await source.selectOption("global");
  await page.getByText(/Cloudflare self-reported standings/).waitFor();
  assert.equal(await watch.count(),0);
  downgrade=true;
  await source.selectOption("verified");
  await page.getByText(/Cloudflare checked standings unavailable/).waitFor();
  assert.equal(await page.locator("#wakeScores article").count(),0);
  assert.deepEqual(errors,[]);
  console.log("Wake sharing passed auto-upload, sync state, global rank cohort=all, checked replay, invalid proof, fallback, bad badgeName retry, 409 recovery, storage-limit 409 fallback, post-recovery 409 fallback, transient recoverProfile batch retention, 422 dequeue, local banner clear and legacy isolation");
} finally { await browser.close(); }
