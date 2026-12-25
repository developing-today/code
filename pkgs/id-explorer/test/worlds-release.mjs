// Usage on a Fleet runner with Playwright browsers installed:
// node test/worlds-release.mjs --public [--relay] [--previews]
// Public data is read-only. The optional relay pairs two fresh browser profiles.
import assert from "node:assert/strict";
import {mkdtemp,writeFile,rm} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import {pathToFileURL} from "node:url";
import {chromium,webkit,firefox} from "playwright-core";

const args=process.argv.slice(2);
if (!args.includes("--public") || args.some(v=>!["--public","--relay","--previews"].includes(v)))
  throw Error("usage: node test/worlds-release.mjs --public [--relay] [--previews]");
const root="https://id-launchpad.developing-today.workers.dev/try/";
const home=root+"player/?app=";
const device={hasTouch:true,viewport:{width:360,height:820}};
const folder=await mkdtemp(join(tmpdir(),"game-shelf-"));
const file=join(folder,"ID-Midway.html");
async function read(url) {
  const response=await fetch(url);
  assert.equal(response.status,200,url);
  return response;
}
const key=(page,k)=>page.tap('#keys [data-key="'+k+'"]');
const records=async p=>JSON.parse(await p.textContent("#records"));
async function relay(browser) {
  const host=await browser.newPage(device);
  const guest=await browser.newPage(device);
  try {
    host.setDefaultTimeout(45000);
    guest.setDefaultTimeout(45000);
    await host.goto(home+"lantern-boxes");
    await host.tap("#pair-box summary");
    await host.tap("#pair-host");
    await host.waitForSelector("#pair-url:visible");
    const invitation=await host.inputValue("#pair-url");
    assert.ok(invitation.startsWith(home+"lantern-boxes#peer=i1."));
    await guest.goto(invitation);
    await guest.tap("#pair-join");
    await guest.waitForSelector("body[data-paired=guest]");
    await host.waitForSelector("body[data-paired=host]");
    const turns=(page,count)=>page.waitForFunction(n=>
      JSON.parse(document.querySelector("#records").textContent).turns===n,count);
    await key(host,"x");
    await turns(guest,1);
    await key(guest,"x");
    await turns(host,2);
    await turns(guest,2);
    assert.deepEqual(await records(host),await records(guest));
    await host.tap("#pair-leave");
    await host.waitForSelector("body:not([data-paired])");
    assert.equal((await records(host)).turns,0);
    console.log("Live Iroh game OK · two independent players, two matching turns, solo restored");
  } catch(e) {
    for(const page of [host,guest])
      console.error("Peer status",await page.locator("#pair-note").allTextContents());
    throw Error(String(e.message).replace(/#peer=\S+/g,"[invite]"));
  } finally {
    await Promise.all([host.close(),guest.close()]);
  }
}
async function hosted(browser,engine) {
  const page=await browser.newPage(device);
  const errors=[];
  const ready="body[data-state=ready]";
  page.setDefaultTimeout(20000);
  page.on("pageerror",err=>errors.push(err.message));
  async function capture(title) {
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),title+" width");
    if (engine===chromium && args.includes("--previews"))
      console.log("preview-"+title,(await page.screenshot({type:"jpeg",quality:60})).toString("base64"));
  }
  await page.goto(home+"midway");
  await page.waitForSelector("body[data-state=library]");
  assert.equal(await page.locator(".shelf-card canvas").count(),91);
  await capture("gallery");
  await page.tap(".shelf-invites");
  assert.equal(await page.locator(".shelf-card:visible").count(),55);
  await page.goto(home+"garden&plot=0");
  await page.waitForSelector(ready+" #garden-board");
  await capture("garden");
  await page.goto(root+"store/?id=chess");
  await page.waitForSelector('.game-reel[data-game="chess"] canvas');
  await page.tap('[aria-label="Next screenshot"]');
  assert.match(await page.innerText(".scene-current"),/2 \/ 3/);
  await capture("store");
  await page.goto(home+"chess");
  await page.waitForSelector(ready+" .midway-scene");
  await page.fill("#command","e2e4");
  await page.press("#command","Enter");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).plies===2);
  await page.locator(".midway-scene").scrollIntoViewIfNeeded();
  await capture("chess");
  for(const [id,tape,outcome] of [
    ["lantern-boxes","xxxdxxxxxxxxx","B"],["fleet-five","dxzbdxdxzzddxdxzdxz","delivered"],
    ["orchard-eights","xxxxx","won"],["gilded-draw","xdzaazxxxxxxxxzdzdzx","won"]
  ]) {
    await page.goto(home+id+"&seed=0");
    await page.waitForSelector(ready+" .midway-scene");
    for (const k of tape) await key(page,k);
    assert.equal((await records(page)).app_result.outcome,outcome,id);
    if(id==="gilded-draw") await capture("cards");
  }
  assert.deepEqual(errors,[]);
  console.log("Hosted",engine.name(),"OK · shelf, invitations, garden read, store, chess, board, dice, cards, casino");
  await page.close();
}
async function local(browser,engine) {
  const page=await browser.newPage(device);
  const external=[],errors=[];
  page.setDefaultTimeout(15000);
  page.on("pageerror",err=>errors.push(err.message));
  await page.route(/^https?:/,route=>{external.push(route.request().url());return route.abort()});
  if(engine!==webkit) await page.context().setOffline(true);
  await page.goto(pathToFileURL(file).href);
  await page.waitForSelector("body[data-state=ready]");
  const ids=await page.locator("#games option").evaluateAll(nodes=>nodes.map(n=>n.value));
  assert.equal(new Set(ids).size,90);
  for(const id of ids) {
    await page.selectOption("#games",id);
    await page.waitForSelector('body[data-state=ready][data-midway="'+id+'"] .midway-scene');
  }
  await page.tap("#browse");
  await page.waitForSelector("#game-dialog .shelf-card canvas");
  assert.equal(await page.locator("#game-dialog .shelf-card canvas").count(),90);
  assert.deepEqual(errors,[]);
  assert.deepEqual(external,[]);
  console.log("Offline",engine.name(),ids.length,"OK · no network requests");
  await page.close();
}
try {
  console.log("Public version",await (await read(root+"../version")).json());
  assert.equal((await (await read(root+"player/profile")).json()).id,null);
  assert.equal((await (await read(root+"garden/api?plot=0")).json()).cells.length,1024);
  await writeFile(file,new Uint8Array(await (await read(root+"midway.download")).arrayBuffer()));
  for(const engine of [chromium,firefox,webkit]) {
    let browser;
    try {
      browser=await engine.launch();
      console.log("Browser",engine.name(),browser.version());
      for(const check of [hosted,local,...(engine===chromium && args.includes("--relay")?[relay]:[])]) {
        try { await check(browser,engine); }
        catch(e){ console.error(engine.name(),check.name,e); process.exitCode=1; }
      }
    } catch(e) { console.error("Browser failed",engine.name(),e);process.exitCode=1; }
    finally { await browser?.close(); }
  }
} finally { await rm(folder,{recursive:true,force:true}); }
