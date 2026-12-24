// From pkgs/id-explorer: node player/trail-smoke.mjs (no arguments).
// MIDWAY_STAGE may identify the existing staging root containing try/player.
// CHROME_BIN selects Chromium. Only fixed public static files may be downloaded.
// The actual player runs at an isolated loopback origin without a live session.
// Oracle: one Step advances Bricks once, timed play advances it repeatedly,
// and reviewing or clearing the trail leaves the live guest unchanged.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import { mkdir, readFile } from "node:fs/promises";
import { resolve, extname } from "node:path";
import { createHash } from "node:crypto";
import { chromium } from "playwright-core";

if(process.argv.length!==2)throw Error("Usage: node player/trail-smoke.mjs");
const stage=resolve(process.env.MIDWAY_STAGE||"built","try");
const output=resolve("../../target/fleet-output");
const published="https://id-launchpad.developing-today.workers.dev/try/";
const assets=new Map(), faults=new Set(), hits=new Set();
const web=new Set(["runtime.mjs","renderer.mjs","styles.css","midway.mjs","live-session.mjs"]);
const downloadable=new Set(["player/catalog.json","player/club/openings.mjs","player/apps/bricks-web.wasm",
  ...Array.from(web,name=>"player/"+name)]);
const types={".html":"text/html",".css":"text/css",".mjs":"text/javascript",".json":"application/json",".wasm":"application/wasm"};
const digest=body=>createHash("sha256").update(body).digest("hex").slice(0,16);
const sentinel="PRIVATE_UNSENT_DRAFT_94816";

async function locate(path) {
  // The candidate host and replay module always come from this checkout.
  // A staged or public copy of either must never mask a missing local change.
  if(path==="player/player.mjs"||path==="player/run-trail.mjs"||path==="player/index.html")
    return readFile(path);
  const local=[path,resolve(stage,path)];
  if(path.startsWith("player/")&&web.has(path.slice(7)))local.push("../id/examples/roc-web-wasm/web/"+path.slice(7));
  if(path==="player/apps/bricks-web.wasm")local.push("../id/examples/roc-web-wasm/web/apps/bricks-web.wasm");
  for(const file of local){
    try{return await readFile(file)}
    catch(error){if(error.code!=="ENOENT")throw error}
  }
  if(!downloadable.has(path))throw Error("Required checkout asset is missing");
  const response=await fetch(published+path,{method:"GET",redirect:"error",credentials:"omit",
    referrerPolicy:"no-referrer",signal:AbortSignal.timeout(30000)});
  if(!response.ok)throw Error("Static asset unavailable, HTTP "+response.status);
  const bytes=Buffer.from(await response.arrayBuffer());
  console.log("Anonymous static GET",path,bytes.length,"bytes",digest(bytes));
  return bytes;
}
async function asset(path){
  if(!assets.has(path))assets.set(path,locate(path));
  return assets.get(path);
}
function allowed(path){
  return downloadable.has(path)||/^player\/(?:club\/)?[a-z0-9-]+\.(?:css|mjs)$/.test(path)||
    path==="player/index.html"||/^community\/(?:portraits|target|audio)\.mjs$/.test(path);
}
let origin;
const server=createServer(async(req,res)=>{
  const url=new URL(req.url,"http://localhost");
  const path=url.pathname==="/try/player/"?"player/index.html":url.pathname.slice(5);
  if(url.pathname==="/favicon.ico"){res.writeHead(204);res.end();return}
  if(req.method!=="GET"||!url.pathname.startsWith("/try/")||!allowed(path)||
    (url.search&&!((url.pathname==="/try/player/"&&url.search==="?app=bricks")||
      (url.pathname==="/try/player/club/peers.mjs"&&url.search==="?v=public1")))){
    faults.add("Unexpected request "+(/^[a-z0-9/.:-]+$/i.test(path)?path:"unlisted"));
    res.writeHead(403);res.end();return;
  }
  try{
    const bytes=await asset(path);
    hits.add(path);
    res.writeHead(200,{"content-type":types[extname(path)],"cache-control":"no-store",
      "content-security-policy":"default-src 'self'; connect-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; frame-src 'none'; form-action 'none'; base-uri 'none'"});
    res.end(bytes);
  }catch{
    faults.add("Missing "+path);
    res.writeHead(404);res.end();
  }
});

let browser,page,phase="static dependencies";
try{
  const [player,recorder,wasm,catalog]=await Promise.all(["player/player.mjs","player/run-trail.mjs",
    "player/apps/bricks-web.wasm","player/catalog.json"].map(asset));
  assert.ok(player.includes("./run-trail.mjs")&&player.includes("mountTrail("));
  assert.ok(JSON.parse(catalog).some(v=>v.id==="bricks"));
  assert.ok(wasm.length>8&&wasm.readUInt32BE(0)===0x0061736d);
  console.log("Checkout host",digest(player),"recorder",digest(recorder),"Bricks WASM",digest(wasm));
  await mkdir(output,{recursive:true});
  server.listen(0,"127.0.0.1");
  await once(server,"listening");
  origin="http://127.0.0.1:"+server.address().port;
  phase="browser";
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN||"/usr/bin/google-chrome",headless:true});
  page=await browser.newPage({viewport:{width:1024,height:768},serviceWorkers:"block"});
  page.setDefaultTimeout(12000);
  page.on("pageerror",()=>faults.add("Unhandled page exception"));
  page.on("websocket",()=>faults.add("Unexpected socket"));
  await page.route("**/*",route=>{
    const r=route.request();
    if(new URL(r.url()).origin!==origin||r.method()!=="GET"||r.url().includes(sentinel)){
      faults.add("Unexpected browser request");
      return route.abort();
    }
    return route.continue();
  });
  await page.routeWebSocket("**/*",ws=>{faults.add("Unexpected socket");return ws.close()});
  const trail=page.locator("#game-trail");
  const viewer=trail.getByRole("dialog");
  const open=()=>trail.locator("summary").click();
  const button=(root,name)=>root.getByRole("button",{name,exact:true});
  const press=name=>button(trail,name).click();
  const tick=()=>page.locator("#surface").evaluate(el=>Number(el.textContent.match(/T=(\d+)/)?.[1]));
  const progressed=since=>page.waitForFunction(n=>Number(document.querySelector("#surface").textContent.match(/T=(\d+)/)?.[1])>n,since);
  const screenshot=name=>page.screenshot({path:resolve(output,"player-replay-"+name+".png")});
  const ready=()=>page.locator('body[data-state="ready"][data-midway="bricks"]').waitFor({state:"attached"});
  phase="real guest boot";
  await page.goto(origin+"/try/player/?app=bricks",{timeout:50000});
  await ready();
  for(const name of ["player/player.mjs","player/run-trail.mjs","player/apps/bricks-web.wasm",
    "player/live-session.mjs","player/club/peers.mjs"])assert.ok(hits.has(name),name);
  assert.equal(await page.locator("#pause").textContent(),"Start");
  phase="off by default";
  await open();
  await page.locator("#step").click();
  assert.ok(await button(trail,"Review").isDisabled());
  await press("Record");
  const before=await tick();
  assert.ok(Number.isFinite(before));
  await page.locator("#step").click();
  assert.equal(await tick(),before+1);
  phase="timed play and controls";
  await page.locator("#pause").click();
  await progressed(before+2);
  await page.locator("#surface").focus();
  await page.keyboard.press("d");
  await page.locator("#pause").click();
  assert.equal(await page.locator("#pause").textContent(),"Resume");
  const paused=await tick();
  await page.locator("#pause").click();
  await progressed(paused);
  await page.locator("#pause").click();
  const finalTick=await tick();
  // Leave a marker in an unrelated unsent draft. It may never be copied to
  // the viewer, a handoff, a URL, or any network request.
  await page.locator("#command").evaluate((el,value)=>{el.value=value},sentinel);
  await press("Stop");
  await press("Review");
  const range=viewer.getByRole("slider",{name:"Game event"});
  await range.waitFor();
  phase="review navigation";
  const rows=await range.evaluate(el=>{
    const result=[];
    for(let i=0;i<=Number(el.max);i++){
      el.value=String(i);el.dispatchEvent(new Event("input"));
      result.push(el.closest("dialog").querySelector("p").textContent);
    }
    return result;
  });
  for(const marker of ["Manual step"," · start · "," · tick · "," · pause · "," · resume · "," · input · "," · stop · "])
    assert.ok(rows.some(s=>s.includes(marker)),"Missing event "+marker);
  assert.ok(!rows.join("").includes(sentinel));
  assert.ok(await viewer.locator("canvas.atlas-art").evaluate(c=>{
    const pixels=new Uint32Array(c.getContext("2d").getImageData(0,0,c.width,c.height).data.buffer);
    return new Set(pixels).size>12;
  }));
  await press("Previous");
  assert.equal(+await range.inputValue(),rows.length-2);
  await press("Next event");
  assert.equal(+await range.inputValue(),rows.length-1);
  await screenshot("bricks");
  await press("Play");
  await page.waitForFunction(()=>Number(document.querySelector('#game-trail input[type="range"]').value)>0);
  await press("Close");
  await viewer.waitFor({state:"hidden"});
  assert.equal(await tick(),finalTick);
  phase="one-time restart handoff";
  await press("Replace clip");
  await page.locator("#step").click();
  page.once("dialog",d=>d.accept());
  await Promise.all([page.waitForEvent("domcontentloaded"),page.locator("#restart").click()]);
  await ready();
  await open();
  assert.match(await trail.locator("small").textContent(),/Previous run/);
  await press("Review");
  await range.waitFor();
  await press("Next event");
  assert.match(await viewer.locator("p").innerText(),/Manual step/);
  await press("Next event");
  assert.match(await viewer.locator("p").innerText(),/restart/);
  assert.ok(!(await viewer.innerText()).includes(sentinel));
  await press("Close");
  await press("Clear clip");
  assert.ok(await button(trail,"Review").isDisabled());
  assert.ok(await page.evaluate(()=>Object.keys(sessionStorage).every(k=>!k.startsWith("id-game-restart/"))));
  // Keep the real player anonymous. Mount a separate timeline with a fake
  // account provider on this isolated origin to exercise browser IndexedDB.
  phase="explicit device save";
  const shelf=page.locator("#device-fixture");
  const control=name=>button(shelf,name);
  const status=text=>shelf.getByRole("status").filter({hasText:text}).waitFor();
  async function mount(account){
    await page.evaluate(async account=>{
      const {mountTrail}=await import("./run-trail.mjs");
      const after=document.createElement("span");
      document.body.append(after);
      const app={};
      mountTrail({id:"chess",after,scope:account,suspend:()=>{},
        source:()=>({app,seat:1,paused:false,available:true}),
        device:{account,version:"test",bytes:new Uint8Array([1,2,3]),verify:async()=>account}});
      after.nextElementSibling.id="device-fixture";
      after.nextElementSibling.open=true;
    },account);
  }
  const owner="u-"+"a".repeat(64);
  await mount(owner);
  assert.ok(await control("Save to device").isDisabled());
  await control("Record").click();
  assert.ok(await control("Watch saved").isDisabled());
  await control("Stop").click();
  await control("Save to device").click();
  await status("Saved on this device");
  await control("Clear clip").click();
  assert.ok(await control("Review").isDisabled());
  phase="account isolation";
  await page.reload();await ready();
  await mount("u-"+"b".repeat(64));
  await control("Watch saved").click();
  await status("No replay saved");
  phase="reopen and delete";
  await page.reload();await ready();
  await mount(owner);
  await control("Watch saved").click();
  await shelf.getByRole("heading",{name:"Saved replay"}).waitFor();
  assert.match(await shelf.locator("dialog p").innerText(),/1\/2/);
  await control("Close").click();
  assert.ok(await control("Review").isDisabled());
  page.once("dialog",dialog=>dialog.accept());
  await control("Delete saved").click();
  await status("Saved replay deleted");
  await control("Watch saved").click();
  await status("No replay saved");
  assert.deepEqual([...faults],[]);
  console.log("PASS • real Bricks guest with opt-in, manual and timed steps, local replay, restart and clear");
}catch(error){
  const code=error?.name==="TimeoutError"?"timeout":error?.code==="ERR_ASSERTION"?"oracle failure":"asset or runtime failure";
  const line=error?.stack?.split("\n").find(v=>v.includes("trail-smoke.mjs:"))?.match(/trail-smoke.mjs:\d+/)?.[0];
  const state=await page?.evaluate(()=>({state:document.body.dataset.state,app:document.body.dataset.midway})).catch(()=>null);
  console.error("FAIL",phase,code,line,state,[...faults].join(", "));
  if(page)await page.screenshot({path:resolve(output,"super-bricks-failure.png")}).catch(()=>{});
  process.exitCode=1;
}finally{
  await browser?.close().catch(()=>{});
  if(server.listening)server.close();
}
