// Usage: from pkgs/id-explorer, node platforms/browser.mjs after build-starter.sh.
// Oracle: known behavior of the shipped guests on each platform. All requests
// run against the staged asset tree with the production starter headers.
import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";
import { platforms } from "./listings.mjs";
import { profiles } from "./profiles.mjs";

const examples = "../id/examples";
const ids = new Set(platforms.map(p=>p.id));
assert.equal(ids.size,profiles.length);
for (const name of await readdir(examples)) {
  if (!name.startsWith("roc-") || name === "roc-web-wasm") continue;
  const files = await readdir(examples+"/"+name).catch(()=>[]);
  if (files.includes("platform.roc")) assert.ok(ids.has(name),"Missing platform "+name);
}
for (const name of ["chip-8","wasm-4","roc-world-pure","roc-egui","roc-iced","rust-world","zig-sdk","flock-roc"]) {
  assert.ok(ids.has(name),"Missing platform "+name);
}

const origin = "https://id.test";
const assets = {
  async fetch(request) {
    let path = new URL(request.url).pathname;
    assert.ok(path.startsWith("/try/"));
    if (path.endsWith("/")) path += "index.html";
    const type = {html:"text/html",css:"text/css",mjs:"text/javascript",js:"text/javascript",
      wasm:"application/wasm",json:"application/json"}[path.split(".").at(-1)];
    return new Response(await readFile("built"+path),{headers:{"content-type":type||"application/octet-stream"}});
  },
};
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page = await browser.newPage({viewport:{width:360,height:820},reducedMotion:"reduce"});
  page.setDefaultTimeout(8000);
  const faults = [];
  page.on("pageerror",err=>faults.push(err.message));
  await page.route("**/*",async route=>{
    try {
      const url = new URL(route.request().url());
      assert.equal(url.origin,origin);
      const response = await starterResponse(new Request(url),assets);
      const body = Buffer.from(await response.arrayBuffer());
      await route.fulfill({status:response.status,headers:Object.fromEntries(response.headers),body});
    } catch(err) {
      faults.push(String(err));
      await route.abort();
    }
  });
  const records = async ()=>JSON.parse(await page.locator("#records pre").textContent());
  const click = name=>page.getByRole("button",{name,exact:true}).click();
  for (const p of profiles) {
    const listing = platforms.find(item=>item.id===p.id);
    try {
      assert.ok((await readFile("built"+listing.asset)).length > 0);
      await page.goto(origin+listing.launch);
      if (p.type === "flock") {
        await page.click("#step");
        assert.equal(await page.locator("#frame").textContent(),"Tick 1");
      } else {
        await page.waitForFunction(()=>document.body.dataset.ready || document.querySelector("#error").textContent);
        assert.equal(await page.locator("#error").textContent(),"");
        assert.equal(await page.locator("body").getAttribute("data-ready"),p.id);
        if (p.type === "world" || p.type === "protocol") {
          assert.equal((await records()).count,0);
          await click("Increment");
          assert.equal((await records()).count,1);
          assert.match(await page.locator("#screen").textContent(),/1/);
          if (p.type === "world") {
            await click("Save checkpoint");
            await click("Increment");
            await click("Rewind");
            assert.equal((await records()).count,1);
          } else assert.equal((await records()).platform,p.id);
        } else if (p.type === "stdio") {
          const start = await records();
          await click("Next quote");
          assert.notEqual((await records()).selected_index,start.selected_index);
        } else if (p.type === "study") {
          const storageKey = "id-explorer.study-preview.v1."+p.id;
          assert.equal((await records()).cards,3);
          await click("Reveal / hide");
          assert.ok((await records()).answer);
          await click("Remembered");
          const reviewed = await records();
          const savedProgress = reviewed.progress_export;
          assert.ok(savedProgress);
          await page.reload();
          await page.waitForFunction(()=>document.body.dataset.ready || document.querySelector("#error").textContent);
          assert.equal((await records()).progress_export,savedProgress,"review state survives reload");
          assert.equal(await page.evaluate(key=>localStorage.getItem(key),storageKey) !== null,true);
          if (p.id === "roc-egui") {
            await page.locator("#actions input").fill("add custom prompt | custom answer");
            await page.locator("#actions input").press("Enter");
            const custom = await records();
            assert.equal(custom.cards,4);
            const customSnapshot = await page.evaluate(key=>localStorage.getItem(key),storageKey);
            await page.reload();
            await page.waitForFunction(()=>document.body.dataset.ready || document.querySelector("#error").textContent);
            assert.equal((await records()).cards,4,"custom cards survive reload");
            assert.equal(await page.evaluate(key=>localStorage.getItem(key),storageKey),customSnapshot);
            const icedKey = "id-explorer.study-preview.v1.roc-iced";
            assert.equal(await page.evaluate(key=>localStorage.getItem(key),icedKey),null,"preview keys are isolated");
            await page.goto(origin+"/try/platforms/?id=roc-iced");
            await page.waitForFunction(()=>document.body.dataset.ready || document.querySelector("#error").textContent);
            assert.equal((await records()).due_today,3,"Iced preview does not inherit egui review progress");
            await page.goto(origin+"/try/platforms/?id=roc-egui");
            await page.waitForFunction(()=>document.body.dataset.ready || document.querySelector("#error").textContent);
          }
          const corrupt = "{not a Study snapshot";
          await page.evaluate(({key,value})=>localStorage.setItem(key,value),{key:storageKey,value:corrupt});
          await page.reload();
          await page.waitForFunction(()=>document.body.dataset.ready || document.querySelector("#error").textContent);
          assert.equal((await records()).cards,3,"corrupt snapshot falls back to the bundled deck");
          assert.equal(await page.evaluate(key=>localStorage.getItem(key),storageKey),corrupt,"corrupt data is preserved, not overwritten");
        } else if (p.type === "chip") {
          await click("Step");
          assert.equal((await records()).v[0],1);
        } else if (p.type === "trail") {
          const pixel = ()=>page.locator("canvas").evaluate(c=>c.getContext("2d").getImageData(81,80,1,1).data[0]);
          assert.equal(await pixel(),7);
          await page.keyboard.press("ArrowRight");
          assert.equal(await pixel(),124);
          await click("Change ink");
          assert.equal(await pixel(),255);
          await click("Change ink");
          assert.equal(await pixel(),124);
        } else assert.fail("No launch oracle for "+p.id);
        assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
      }
      assert.deepEqual(faults,[]);
      console.log("Verified platform",p.id);
    } catch(err) {
      console.error("Failed platform",p.id,faults,(await page.locator("body").innerText()).slice(0,800));
      throw err;
    }
  }
  // Explicit destinations survive platform navigation, even when empty.
  await page.goto(origin+"/try/platforms/?id=chip-8&iroh_id=");
  const debuggerLink = page.getByRole("link",{name:"Full debugger →"});
  const debuggerURL = new URL(await debuggerLink.getAttribute("href"),origin);
  assert.equal(debuggerURL.searchParams.get("app"),"chip8");
  assert.equal(debuggerURL.searchParams.get("iroh_id"),"");
  await page.goto(origin+"/try/platforms/?id=flock-roc&dns=here");
  await page.waitForURL("**/live.html?dns=here");
  assert.deepEqual(faults,[]);
} finally { await browser.close(); }
