// Helper for realms-browser.mjs. Use the same released Worker, HTTPS
// session and browser as the other Loomdeep modes.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { mkdtemp, copyFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";

export async function checkHollowIcon(page, offline) {
  const icon = await readFile("realms/hollow.svg", "utf8");
  const href = await page.locator('head link[rel="icon"]').getAttribute("href");
  if (offline) {
    assert.equal(href, "data:image/svg+xml," + encodeURIComponent(icon));
  } else {
    assert.equal(href, "./hollow.svg");
    const asset = await page.evaluate(async path => {
      const response = await fetch(path);
      return { status: response.status, type: response.headers.get("content-type"), svg: await response.text() };
    }, href);
    assert.equal(asset.status, 200);
    assert.match(asset.type, /^image\/svg\+xml(?:;|$)/i);
    assert.equal(asset.svg, icon);
  }
  // Network success alone misses a browser image-policy refusal.
  assert.ok(await page.evaluate(async path => {
    const img = new Image();
    img.src = path;
    await img.decode();
    return img.naturalWidth > 0 && img.naturalHeight > 0;
  }, href));
}

export async function playHollow(browser, context, origin) {
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", e=>errors.push(e.message));
  page.on("console", m=>{
    if (m.type() !== "error") return;
    if (/favicon|Loading the image|img-src/i.test(m.text())) errors.push(m.text().slice(0,260));
    else console.warn(m.text().slice(0,260));
  });
  page.setDefaultTimeout(11000);
  const fit = async () => assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  const ready = () => page.locator("body[data-state=ready]").waitFor();
  const close = ()=>page.click("#close");
  const down = async () => {
    await page.keyboard.down("ArrowDown");
    await page.waitForFunction(()=>Number(document.querySelector('#haul [data-item="copper"]').textContent)>0);
    await page.keyboard.up("ArrowDown");
  };
  try {
    await page.setViewportSize({width:360,height:800});
    await page.goto(origin+"/try/realms/hollow.html");
    await checkHollowIcon(page, false);
    await ready();
    await fit();
    assert.equal(await page.locator("[data-lot]").count(),6);
    assert.equal(await page.locator("[data-npc]").count(),3);
    const art = async selector=>assert.ok(await page.locator(selector).evaluate(c=>{
      const a = c.getContext("2d").getImageData(0,0,c.width,c.height);
      return new Set(new Uint32Array(a.data.buffer)).size > 60;
    }));
    await art("#square");
    await page.click("[data-npc='0']");
    await page.click(".bh-questions summary");
    assert.ok(await page.isDisabled('[data-order="quest 0"]'));
    await page.click("#track");
    await close();
    // The first seam always pays exactly enough for a storehouse.
    await page.click("#depart");
    await page.locator("#shaft").waitFor();
    await fit();
    await art("#shaft");
    assert.match(await page.textContent("#tracker"),/Nella/);
    await page.click("[data-key=down]");
    await page.waitForFunction(()=>document.querySelector('#haul [data-item="stone"]').textContent==="1");
    await down();
    await page.click("#pause");
    await page.locator("#resume").waitFor();
    await page.reload();
    await ready();
    await page.click("#resume");
    assert.ok(Number(await page.textContent('#haul [data-item="stone"]'))>=2);
    await page.click("#home");
    await page.click("#firstBuild");
    await page.click('[data-order="build 0 store"]');
    await page.click(".bh-move summary");
    await page.click('[data-move="5"]');
    await page.click(".bh-move summary");
    await page.click('[data-move="0"]');
    await close();
    assert.match(await page.textContent("[data-lot='0']"),/Storehouse/);
    await page.click("[data-mode='2']");
    await page.click("#depart");
    assert.match(await page.textContent("#pack"),/18/);
    assert.match(await page.textContent("#depth"),/s$/);
    await page.click("[data-key=flare]");
    await page.waitForFunction(()=>document.querySelector("[data-key=flare]").disabled);
    await down();
    await page.click("#home");
    await page.click("#visitTown");
    await page.click("[data-npc='0']");
    await page.click('[data-order="quest 0"]');
    await close();
    await page.click("[data-npc='1']");
    await page.click('[data-order="quest 1"]');
    await close();
    assert.match(await page.textContent("#townStats"),/2 quests/);
    await page.click("[data-tab=bag]");
    await page.locator('[data-order="sell copper"]').waitFor({state:"attached"});
    await close();
    await page.click("[data-tab=workshop]");
    await page.locator('[data-order="buy drill"]').waitFor();
    await close();
    await page.click("[data-tab=quests]");
    await fit();
    await close();
    // A save exported after building and trading must survive switching
    // to a second town, a rejected file and a fresh browser navigation.
    await page.click("#saves");
    const [download] = await Promise.all([page.waitForEvent("download"),page.click("#export")]);
    const file = await download.path();
    assert.ok((await readFile(file,"utf8")).includes("BH1|"));
    await page.click("[data-slot='1']");
    assert.match(await page.textContent("[data-lot='0']"),/Build/);
    await page.click("#saves");
    await page.setInputFiles("#import",{name:"invalid.json",mimeType:"application/json",buffer:Buffer.from("{}")});
    await page.locator("#feedback:not([hidden])").waitFor();
    page.once("dialog",d=>d.accept());
    await page.setInputFiles("#import",file);
    await page.locator("#modal").waitFor({state:"hidden"});
    await page.reload();
    await ready();
    assert.match(await page.textContent("#townTitle"),/2/);
    assert.match(await page.textContent("[data-lot='0']"),/Storehouse/);
    await page.setViewportSize({width:1200,height:860});
    await page.emulateMedia({reducedMotion:"reduce"});
    await fit();
    await page.click("[data-mode='1']");
    await page.click("#depart");
    await down();
    await page.click("#pack");
    await page.click("[data-press=stone]");
    await page.locator("#feedback:not([hidden])").waitFor();
    await close();
    await page.keyboard.down("ArrowDown");
    await page.locator("#visitTown").waitFor({timeout:65000});
    await page.keyboard.up("ArrowDown");
    assert.equal(await page.getAttribute("body","data-layer"),"2");
    await page.click("#visitTown");
    await page.click("#help");
    await close();
    assert.deepEqual(errors,[]);
    console.log("HOLLOW BROWSER verified mobile and desktop controls, three modes, saved mine, building, residents, quests, consumable, next layer, backups");
  } catch(e) {
    console.error("HOLLOW failure", errors, await page.locator("#title,#feedback,#warning,#depth,#toast,#pack,#townStats").allTextContents());
    throw e;
  } finally { await page.close(); }

  // No HTTP request may be made by the downloadable edition at play time.
  const temp = await mkdtemp(resolve(tmpdir(),"bell-hollow-"));
  const offline = await browser.newContext({offline:true,hasTouch:true,viewport:{width:360,height:800}});
  const game = await offline.newPage();
  game.setDefaultTimeout(10000);
  const requests = [];
  game.on("request",r=>{if (/^https?:/.test(r.url())) requests.push(r.url());});
  game.on("pageerror",e=>errors.push(e.message));
  try {
    const path = resolve(temp,"Bell-Hollow.html");
    await copyFile("built/try/hollow.download",path);
    await game.goto(pathToFileURL(path).href);
    await checkHollowIcon(game, true);
    await game.tap("#depart");
    const box = await game.locator("[data-key=down]").boundingBox();
    const session = await offline.newCDPSession(game);
    await session.send("Input.dispatchTouchEvent",{type:"touchStart",touchPoints:[{x:box.x+box.width/2,y:box.y+box.height/2}]});
    await game.waitForFunction(()=>Number(document.querySelector('#haul [data-item="copper"]').textContent)>0);
    await session.send("Input.dispatchTouchEvent",{type:"touchEnd",touchPoints:[]});
    await game.tap("#home");
    await game.tap("#visitTown");
    await game.reload();
    await game.locator("body[data-trips='1']").waitFor();
    assert.deepEqual(requests,[]);
    assert.deepEqual(errors,[]);
    console.log("HOLLOW OFFLINE verified a touch-only haul and reload with no network");
  } finally {
    await offline.close();
    await rm(temp,{recursive:true,force:true});
  }
}
