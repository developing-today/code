// Run with node --experimental-transform-types test/private-saves-browser.mjs
// Oracle: two clean profiles, an isolated real Worker and the unmodified staged UI.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { origin,signIn } from "./launchpad-fixture.mjs";
import { mf } from "./save-browser-worker.mjs";

if (process.argv.length!==2) throw Error("usage: node test/private-saves-browser.mjs");
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
let browser;
const errors=[],clients=[];
const path=leaf=>origin+"/try/"+leaf;
const studio=path("sprites/"),home=path("store/"),game=path("player/?app=pacifism");
const synced=tab=>tab.locator('#id-save-status[data-state="ok"]').waitFor({state:"attached"});
const newClient=async()=>{
  const ctx=await browser.newContext({ignoreHTTPSErrors:true,viewport:{width:360,height:800},isMobile:true,hasTouch:true});
  const tab=await ctx.newPage();
  clients.push(tab);
  tab.setDefaultTimeout(18000);
  tab.on("pageerror",e=>errors.push(e.message));
  tab.on("response",r=>{
    if (r.status()>=400 && r.url().includes("/try/store/save")) console.log("Save HTTP",r.status(),new URL(r.url()).pathname);
  });
  return tab;
};
const save=async(tab,name)=>{
  tab.once("dialog",d=>d.accept(name));
  await tab.locator("#save").tap();
  await tab.locator("#status").filter({hasText:"Saved "+name}).waitFor();
};
const proof=tab=>tab.evaluate(async()=>"u-"+await (await import("/try/store/device-id.mjs")).deviceID());
const current=tab=>tab.evaluate(async()=>(await (await fetch("/try/store/api")).json()).actor);
const restore=async(tab,name)=>{
  await tab.goto(game); await synced(tab);
  await tab.locator("#mySprites:enabled").tap();
  await tab.locator('.skin-card[title="'+name+'"]').waitFor();
};
const present=async(tab,name)=>tab.evaluate(async name=>{
  const db=await new Promise((yes,no)=>{
    const req=indexedDB.open("id.sprite-studio"+globalThis.idSaveSuffix);
    req.onsuccess=()=>yes(req.result); req.onerror=no;
  });
  try {
    return await new Promise((yes,no)=>{
      const req=db.transaction("drawings").objectStore("drawings").get(name);
      req.onsuccess=()=>yes(!!req.result); req.onerror=no;
    });
  } finally { db.close(); }
},name);
try {
  const {port}=await mf.ready;
  browser=await chromium.launch({executablePath:process.env.CHROME_BIN,
    args:["--no-proxy-server","--ignore-certificate-errors","--host-resolver-rules=MAP id.test 127.0.0.1:"+port+", MAP * ~NOTFOUND"]});
  const first=await newClient(),second=await newClient();
  const name="user/heliotrope",offline="user/daybreak";
  await first.goto(studio);await synced(first);
  const device=await proof(first);
  assert.match(device,/^u-[a-f0-9]{64}$/);
  assert.ok((await current(first)).guest);
  await save(first,name); await synced(first);
  assert.ok(await present(first,name));
  await first.context().setOffline(true);
  await save(first,offline);
  assert.ok(await present(first,offline));
  await first.context().setOffline(false);
  await first.evaluate(()=>window.dispatchEvent(new Event("online")));
  await synced(first);
  console.log("Verified private Studio edits, offline commit and online replay before sign-in");
  // A fresh browser has a different key. A new session for the original
  // identity can recover artwork from the server without copying its disk.
  await second.goto(studio); await synced(second);
  assert.notEqual(await proof(second),device);
  assert.equal(await present(second,name),false);
  // A user may close a disconnected game. Launchpad must send its
  // last committed checkpoint without requiring another visit to it.
  const checklist=path("player/?app=checklist");
  await first.goto(checklist);
  await first.waitForSelector('body[data-state="ready"]');
  await first.click("#autosave summary");
  await first.locator("#auto-note").filter({hasText:"Private backup on"}).waitFor();
  await first.context().setOffline(true);
  await first.fill("#command","add one Lantern walk");
  await first.press("#command","Enter");
  await first.locator("#auto-resume:enabled").waitFor();
  await first.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).items===1);
  await first.goto("about:blank");
  await first.context().setOffline(false);
  const replay=first.waitForResponse(res=>res.url()===path("player/progress") &&
    res.request().postDataJSON().op==="write");
  await first.goto(home);
  assert.equal((await replay).status(),200);
  await synced(first);
  await first.goto(home+"?account=1");
  await first.locator("#device-id:enabled").tap();
  await first.locator("#account").filter({hasText:"Sign out"}).waitFor();
  assert.equal((await current(first)).id,device);
  const session=(await first.context().cookies(origin)).filter(c=>c.name==="__Host-launchpad");
  assert.equal(session.length,1);
  await second.context().addCookies(session);
  await restore(second,name);
  assert.ok(await present(second,offline));
  assert.equal(await second.evaluate(()=>globalThis.idSaveSuffix),"/"+device);
  await second.goto(checklist);
  await second.waitForSelector('body[data-state="ready"]');
  await second.click("#autosave summary");
  second.once("dialog",async d=>{
    assert.equal(d.type(),"confirm");
    assert.match(d.message(),/Open this version/);
    await d.accept();
  });
  await second.locator("#auto-resume:enabled").filter({hasText:"Open latest backup"}).click();
  await second.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).items===1);
  console.log("Verified a closed offline app is backed up on reopening Launchpad");
  console.log("Verified a clean device recovers both drawings and sees its pilot in Pacifism");
  await first.goto(path("flight/"));await synced(first);
  await first.locator("#quickSave:enabled").tap();
  await first.fill("#saveName","Alder");
  await first.locator("#saveNow").tap();
  await first.locator("#fileStatus").filter({hasText:"Alder"}).waitFor();
  await synced(first);
  await second.goto(path("flight/"));await synced(second);
  await second.locator("#files").tap();
  await second.locator('#saved option[value="Alder"]').waitFor({state:"attached"});
  await second.selectOption("#saved","Alder"); await second.locator("#load").tap();
  await second.locator("#library").waitFor({state:"hidden"});
  console.log("Verified named flight recovery in an independent IndexedDB");
  const different=await signIn(mf);
  await first.context().addCookies([{...session[0],value:different.cookie.split("=")[1]}]);
  await first.goto(studio);await synced(first);
  assert.equal(await present(first,name),false);
  assert.equal(await proof(first),device);
  await first.goto(home); await first.locator("#account").filter({hasText:"Sign out"}).tap();
  await first.locator("#account").filter({hasText:"Sign in"}).waitFor();
  await restore(first,name);
  assert.equal(await proof(first),device);
  console.log("Verified other-account isolation and device ID survival after logout");
  await first.goto(studio+"?private=1");
  assert.equal(await first.locator("[data-private-saves]").count(),0);
  assert.deepEqual(errors,[]);
} catch (error) {
  for (const tab of clients) if (!tab.isClosed())
    console.log(new URL(tab.url()).pathname,await tab.locator("#id-save-status,#status,#fileStatus").allTextContents());
  console.error(errors);
  throw error;
} finally {await browser?.close();await mf.dispose();}
