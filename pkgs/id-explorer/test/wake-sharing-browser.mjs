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
  let downgrade=false;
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
    if(url.pathname!=="/try/league/api")return route.abort();
    const checked=url.searchParams.get("trust")==="verified";
    const message=req.postDataJSON();
    calls.push({checked,message});
    const signed=checked && !downgrade;
    return route.fulfill({json:{viewer:"pilot",profile:{name:"Captain"},selfReported:!signed,
      rows:[signed?{...row,artifactId:id,trust:"verified",receipt:proof}:row]}});
  });
  await page.goto("https://wake.test/");
  await page.evaluate(file=>{
    window.file=file;
    window.watches=0;
    window.dispatchEvent(new CustomEvent("wake-result",{detail:{level:1,stage:1,lap:0,status:"upgrade",
      runId:"private",attempt:1,stageScore:500,stageFrames:5,control:"touch",practice:false}}));
    window.dispatchEvent(new CustomEvent("wake-records",{detail:{level:1,stage:1,lap:0,
      replayFor:()=>({review:async()=>file,watch:()=>window.watches++}),
      watchChecked:(value,row,receipt)=>{window.checked={value,row,receipt};}}}));
  },file);
  const button=name=>page.getByRole("button",{name,exact:true});
  const source=page.getByLabel("Leaderboard");
  const publish=button("Publish replay");
  const posts=()=>calls.filter(c=>c.message);
  assert.equal(await source.inputValue(),"local");
  assert.equal(calls.length,0);
  await button("Review & share replay").click();
  await publish.waitFor();
  assert.ok(await publish.isDisabled());
  assert.deepEqual(JSON.parse(await page.locator("#wakeScores details code").textContent()),file);
  await button("Watch before sharing").click();
  assert.equal(await page.evaluate(()=>window.watches),1);
  await page.getByRole("checkbox").check();
  await button("Back").click();
  await button("Review & share replay").click();
  await publish.waitFor();
  assert.ok(await publish.isDisabled());
  assert.deepEqual(posts(),[]);
  await page.getByRole("checkbox").check();
  await publish.click();
  const watch=button("Verify & replay");
  await watch.waitFor();
  assert.equal(await source.inputValue(),"verified");
  assert.deepEqual(posts(),[{checked:true,message:{action:"replay",file,control:"touch",consent:true}}]);
  await page.evaluate(()=>{window.rejectProof=true;});
  await watch.click();
  await page.getByText(/Replay unavailable/).waitFor();
  assert.equal(await page.evaluate(()=>window.checked),undefined);
  await page.evaluate(()=>{window.rejectProof=false;});
  await watch.click();
  assert.deepEqual(await page.evaluate(()=>window.checked.value),file);
  assert.deepEqual(await page.evaluate(()=>window.checked.receipt),proof);
  await source.selectOption("local");
  await button("Share score only").click();
  await button("Publish result").click();
  await page.getByText(/Public, self-reported/).waitFor();
  assert.equal(await watch.count(),0);
  assert.deepEqual(posts().at(-1),{checked:false,message:{action:"result",score:500,frames:5,control:"touch"}});
  downgrade=true;
  await source.selectOption("verified");
  await page.getByText(/Checked standings unavailable/).waitFor();
  assert.equal(await page.locator("#wakeScores article").count(),0);
  assert.equal(posts().length,2);
  assert.deepEqual(errors,[]);
  console.log("Wake sharing passed consent, preview, cancellation, checked replay, invalid proof and legacy isolation");
} finally { await browser.close(); }
