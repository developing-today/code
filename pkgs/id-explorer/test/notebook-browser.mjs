// Usage from pkgs/id-explorer after building the Notebook web guest:
// CHROME_BIN=... node --experimental-transform-types test/notebook-browser.mjs
// Oracle: live Roc results, new-page restore, file round trip and second-tab refusal.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {chromium,firefox,webkit} from "playwright-core";
import {checkFiles} from "./notebook-files-browser.mjs";
import {starterResponse} from "../src/starter.ts";
if (process.argv.length !== 2) throw Error("usage: node test/notebook-browser.mjs");
const selected = JSON.parse(await readFile("src/packaged.json")).filter(row=>row.id==="notebook");
const base = "https://id.test/try/player/";
const web = "../id/examples/roc-web-wasm/web/";
const assets = {
  async fetch(req) {
    for(const asset of ["community/target.mjs","community/portraits.mjs"]) if(req.url===new URL("../"+asset,base).href) {
      return new Response(await readFile(asset),{headers:{"Content-Type":"text/javascript"}});
    }
    assert.ok(req.url.startsWith(base),req.url);
    const path = req.url.slice(base.length) || "index.html";
    const shared = ["runtime.mjs","live-session.mjs", "run-replay.mjs","midway.mjs","renderer.mjs","styles.css"];
    const root = shared.includes(path) || path.startsWith("apps/") ? web : "player/";
    const type = path.endsWith(".css") ? "text/css" : path.endsWith(".html") ? "text/html" : "application/json";
    const body = path==="catalog.json" ? JSON.stringify(selected) : await readFile(root+path);
    return new Response(body,{headers:{"Content-Type":type}});
  },
};
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const engine = new Map([["chromium",chromium],["firefox",firefox],["webkit",webkit]]).get(process.env.ID_TEST_BROWSER ?? "chromium");
if (!engine) throw Error("ID_TEST_BROWSER must be chromium, firefox or webkit");
const browser = await engine.launch(engine === chromium ? {executablePath:process.env.CHROME_BIN} : {});
const records = async page=>JSON.parse(await page.textContent("#records"));
async function open(context,id,errors,native=false) {
  const origin=native ? "https://appassets.androidplatform.net" : "https://id.test";
  const page = await context.newPage();
  page.setDefaultTimeout(6000);
  const modules = [];
  page.on("pageerror",err=>errors.push(err.message));
  await page.route("**/*",async route=>{
    const url = route.request().url().replace(origin+"/","https://id.test/");
    try {
      if (url.endsWith(".wasm")) modules.push(url);
      const res = await starterResponse(new Request(url),assets);
      await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
    } catch (err) {
      errors.push(url+" "+err.message);
      await route.abort();
    }
  });
  await page.goto(base.replace("https://id.test",origin)+"?app="+id+(native ? "&offline=1" : ""));
  await page.waitForSelector("body[data-state]");
  assert.equal(await page.getAttribute("body","data-state"),"ready",
    id+" · "+await page.textContent("#status")+" · "+errors.join(", "));
  assert.deepEqual(modules,[base+"apps/"+id+"-web.wasm"]);
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  return page;
}
try {
  const errors = [];
  const context = await browser.newContext({hasTouch:true,viewport:{width:360,height:760}});
  const a = await open(context,"notebook",errors);
  const b = await open(context,"notebook",errors);
  const click = name => a.getByRole("button",{name,exact:true}).tap();
  const message = (page,text) => page.locator("#progress-note").filter({hasText:text}).waitFor();
  await a.getByLabel("Code · c_base").fill("base = 27");
  await a.setViewportSize({width:320,height:540});
  await a.getByLabel("Code · c_base").press("Control+Enter");
  await a.locator(".nb-cell output").filter({hasText:/^54$/}).waitFor();
  await click("+ Text");
  const notes = "Trip budget\n東京 · <button> Test";
  await a.locator(".nb-cell textarea").last().fill(notes);
  const unfinished = await open(context,"notebook",errors);
  assert.equal(await unfinished.locator(".nb-cell textarea").last().inputValue(),notes);
  await unfinished.getByText(/Recovered draft/).waitFor();
  assert.equal(await unfinished.locator(".nb-cell output").count(),0);
  await unfinished.close();
  await click("Save here");
  await message(a,"Progress saved");
  const saved = await records(a);
  assert.equal(saved.cells.at(-1).source,notes);
  assert.ok(await a.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  await b.tap("#save-local");
  await message(b,"Another tab");
  await b.tap("#load-local");
  await message(b,"Progress restored");
  assert.deepEqual(await records(b),saved);
  await b.close();
  const [file] = await Promise.all([a.waitForEvent("download"),click("Download .ipynb")]);
  const body = await readFile(await file.path());
  assert.equal(JSON.parse(body).cells.at(-1).source,notes);
  for (const [label,ext,part] of [["HTML","html","<!doctype html>"],["Roc","roc","app [main]"]]) {
    const [download] = await Promise.all([a.waitForEvent("download"),click(label)]);
    assert.equal(download.suggestedFilename(),"Notebook."+ext);
    assert.ok((await readFile(await download.path(),"utf8")).includes(part));
  }
  await click("New notebook");
  assert.equal(await a.locator(".nb-cell").count(),0);
  await a.setInputFiles(".nb-editor input",{name:"bad.ipynb",mimeType:"application/json",buffer:Buffer.from("[]")});
  await a.getByText(/Could not open/).waitFor();
  a.once("dialog",d=>d.accept());
  await a.setInputFiles(".nb-editor input",{name:"trip.ipynb",mimeType:"application/json",buffer:body});
  await a.getByText(/Review these cells/).waitFor();
  await click("Run all");
  await a.locator(".nb-cell output").filter({hasText:/^54$/}).waitFor();
  assert.deepEqual((await records(a)).cells,saved.cells);
  await a.setViewportSize({width:1240,height:850});
  await click("Move c_base up");
  await click("Run all");
  // Draft mode clears prior records until the replacement guest finishes.
  await a.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).cells?.[1]?.id==="c_base");
  await click("+ Code");
  await a.locator(".nb-cell textarea").last().fill("1 / 0");
  await click("Run all");
  await a.locator(".nb-error").filter({hasText:"ZeroDivisionError"}).waitFor();
  a.once("dialog",d=>d.accept());
  await a.locator(".nb-cell").last().getByRole("button",{name:/^Remove/}).tap();
  await click("Run all");
  await a.locator(".nb-cell output").filter({hasText:/^54$/}).waitFor();
  await a.close();
  const c = await open(context,"notebook",errors);
  await c.tap("#load-local");
  await message(c,"Progress restored");
  assert.deepEqual(await records(c),saved);
  await context.close();
  await checkFiles(browser,open,errors);
  assert.deepEqual(errors,[]);
  console.log(engine.name(),"Verified responsive editing, dependency results, file exchange, two tabs, cold restore, named versions and picker exchange.");
} finally { await browser.close(); }
