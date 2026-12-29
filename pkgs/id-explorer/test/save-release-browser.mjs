// From pkgs/id-explorer, point ID_PREVIOUS_PLAYER_DIR at an earlier
// built/try/player and run node --experimental-transform-types test/save-release-browser.mjs.
// Keep Checklist's compiled guest fixed. Only the player changes between builds.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {join} from "node:path";
import {chromium} from "playwright-core";
import {starterResponse} from "../src/starter.ts";

const previous = process.env.ID_PREVIOUS_PLAYER_DIR;
if (!previous || process.argv.length !== 2)
  throw new Error("usage: ID_PREVIOUS_PLAYER_DIR=.../built/try/player node test/save-release-browser.mjs");
// Previous players can predate the backup button or already contain it.
const previousBackup = (await readFile(join(previous,"index.html"),"utf8")).includes('id="copy-backup"');
const base = "https://id.test/try/player/";
const web = "../id/examples/roc-web-wasm/web/";
const shared = ["runtime.mjs","live-session.mjs", "run-replay.mjs","midway.mjs","renderer.mjs","styles.css"];
const catalog = JSON.parse(await readFile("src/packaged.json")).filter(row=>!row.service);
const errors = [];
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});

async function open(context, build) {
  const page = await context.newPage();
  page.setDefaultTimeout(7000);
  page.on("pageerror",err=>errors.push(err.message));
  const assets = {
    async fetch(req) {
      for(const asset of ["community/target.mjs","community/portraits.mjs"]) if(req.url===new URL("../"+asset,base).href) {
        const target=build==="previous" ? join(previous,"..",asset) : asset;
        return new Response(await readFile(target),{headers:{"Content-Type":"text/javascript"}});
      }
      assert.ok(req.url.startsWith(base),req.url);
      const path = req.url.slice(base.length) || "index.html";
      const root = build==="previous" || path.startsWith("apps/") ? previous :
        shared.includes(path) ? web : "player/";
      const type = path.endsWith(".css") ? "text/css" : path.endsWith(".html") ? "text/html" : "application/json";
      // Simulate only the version change for the refusal case.
      const body = path==="catalog.json" && build!=="previous" ?
        JSON.stringify(catalog.map(row=>build==="incompatible" && row.id==="checklist" ?
          {...row,version:row.version+".next"} : row)) : await readFile(join(root,path));
      return new Response(body,{headers:{"Content-Type":type}});
    },
  };
  await page.route("**/*",async route=>{
    const url = route.request().url();
    try {
      const res = await starterResponse(new Request(url),assets);
      await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
    } catch (err) {
      errors.push(url+" "+err.message);
      await route.abort();
    }
  });
  await page.goto(base+"?app=checklist");
  await page.waitForSelector('body[data-state="ready"]');
  await page.tap("#copies summary");
  assert.equal(await page.locator("#copy-backup").count(),build==="previous" && !previousBackup ? 0 : 1);
  page.on("request",req=>errors.push("unexpected request "+req.url()));
  return page;
}

const stored = page=>page.evaluate(()=>localStorage.getItem("id.player-save/v1/checklist"));
const records = async page=>JSON.parse(await page.textContent("#records"));
const status = (page,text)=>page.locator("#copy-status").filter({hasText:text}).waitFor();
async function command(page,text,items,done) {
  await page.fill("#command",text);
  await page.press("#command","Enter");
  const state = await records(page);
  assert.deepEqual([state.items,state.done],[items,done]);
  return state;
}
async function confirm(page,button,text) {
  page.once("dialog",dialog=>dialog.accept());
  await page.tap(button);
  await status(page,text);
}
async function download(page,button,name) {
  const [file] = await Promise.all([page.waitForEvent("download"),page.tap(button)]);
  assert.equal(file.suggestedFilename(),name);
  return readFile(await file.path());
}

try {
  const context = await browser.newContext({hasTouch:true,viewport:{width:360,height:820},serviceWorkers:"block"});
  const old = await open(context,"previous");
  const before = await command(old,"add one Return books",1,0);
  await old.tap("#copy-save");
  await status(old,"Saved in this browser");
  const original = await stored(old);

  const current = await open(context,"current");
  await confirm(current,"#copy-load","Opened in this tab");
  assert.deepEqual(await records(current),before);
  assert.equal(await current.innerText("#surface"),await old.innerText("#surface"));
  const after = await command(current,"check one",1,1);
  assert.deepEqual(after,await command(old,"check one",1,1));
  await confirm(current,"#copy-save","Saved in this browser");
  const saved = await stored(current);
  assert.notEqual(saved,original);
  const next = await command(current,"add two Pack bag",2,1);
  await command(old,"add three Extra",2,1);
  await confirm(old,"#copy-load","Opened in this tab");
  assert.deepEqual(await records(old),after);
  assert.deepEqual(await command(old,"add two Pack bag",2,1),next);

  const newer = await open(context,"incompatible");
  await context.setOffline(true);
  const draft = await command(newer,"add draft Keep this",1,0);
  newer.on("dialog",dialog=>{ errors.push(dialog.message()); return dialog.dismiss(); });
  await newer.tap("#copy-load");
  await status(newer,"different version");
  await newer.tap("#copy-save");
  await status(newer,"cannot reopen the saved copy");
  const rescued = await download(newer,"#copy-backup","checklist.saved.id-save.json");
  assert.deepEqual(rescued,Buffer.from(saved));
  const active = await download(newer,"#copy-download","checklist.id-save.json");
  assert.notEqual(JSON.parse(active).snapshot,JSON.parse(saved).snapshot);
  assert.deepEqual(await records(newer),draft);
  assert.equal(await stored(newer),saved);

  old.once("dialog",dialog=>dialog.accept());
  await old.setInputFiles("#copy-file",{name:"recovered.json",mimeType:"application/json",buffer:rescued});
  await status(old,"Opened in this tab");
  assert.deepEqual(await records(old),after);
  assert.deepEqual(await command(old,"add two Pack bag",2,1),next);
  // Deterministically interleave a change at the confirmation boundary. A
  // competing write must win even if the user just approved the old prompt.
  for (const button of ["#copy-save","#copy-load","#copy-clear"]) {
    await current.evaluate(({original,saved})=>{
      const key = "id.player-save/v1/checklist";
      localStorage.setItem(key,saved);
      const ask = window.confirm;
      window.confirm = ()=>{
        window.confirm = ask;
        localStorage.setItem(key,original);
        return true;
      };
    },{original,saved});
    await current.tap(button);
    await status(current,"changed in another tab");
    assert.equal(await stored(current),original);
    assert.deepEqual(await records(current),next);
  }
  await confirm(current,"#copy-clear","Saved copy removed");
  assert.equal(await stored(current),null);
  assert.ok(await current.isDisabled("#copy-backup"));
  assert.deepEqual(await records(current),next);
  assert.deepEqual(errors,[]);
  console.log("Verified Checklist across player builds, continued edits, version refusal, saved and active downloads, and recovery");
} finally { await browser.close(); }
