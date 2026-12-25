// Usage: node test/drafts-browser.mjs after build-starter.sh in the browser shell.
// Oracle: compare typed Markdown and tasks with both the reloaded fields and
// the installed Roc guests' records. Unsubmitted edits must stay out of records.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

if (process.argv.length !== 2) throw new Error("usage: node test/drafts-browser.mjs");
const base = "https://id.test/try/player/";
const assets = {
  async fetch(req) {
    assert.ok(req.url.startsWith(base) || ["target","portraits"].some(name=>req.url===new URL("../community/"+name+".mjs",base).href),req.url);
    const path = new URL(req.url).pathname;
    const file = "built"+(path.endsWith("/") ? path+"index.html" : path);
    const mime = {html:"text/html",mjs:"text/javascript",css:"text/css",wasm:"application/wasm",json:"application/json"};
    return new Response(await readFile(file),{headers:{"content-type":mime[file.split(".").pop()]}});
  },
};
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page = await browser.newPage({hasTouch:true,viewport:{width:360,height:820}});
  page.setDefaultTimeout(8000);
  const errors = [];
  page.on("pageerror",e=>errors.push(e.message));
  await page.route("**/*",async route=>{
    const url = route.request().url();
    try {
      const res = await starterResponse(new Request(url),assets);
      await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
    } catch (e) {
      errors.push(e.message);
      await route.abort();
    }
  });
  async function open(id) {
    if (id) await page.goto(base+"?app="+id);
    else await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
  }
  const records = async()=>JSON.parse(await page.textContent("#records"));
  const fitsPhone = async()=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  const accept = ()=>page.once("dialog",dialog=>dialog.accept());
  const title = page.locator('.vault-editor [name="name"]');
  const body = page.locator('.vault-editor [name="content"]');
  const saveNote = ()=>page.tap('.vault-editor [type="submit"]');
  const route = "---\nseason: winter\n---\nPack for [[Montréal]].\n✓";
  await open("vault");
  await page.setInputFiles("#vault-import",{name:"Packing.md",mimeType:"text/markdown",buffer:Buffer.from(route)});
  await page.waitForFunction(text=>document.querySelector('.vault-editor [name="content"]').value===text,route);
  await open();
  assert.equal(await title.inputValue(),"Packing");
  assert.equal(await body.inputValue(),route);
  assert.equal((await records()).notes.length,0);
  await saveNote();
  await open("obsidian");
  assert.equal((await records()).active_note,"Packing");
  assert.equal(await body.inputValue(),route);
  assert.equal(await page.locator(".vault-badge").count(),0);
  await page.tap('[data-link="Montréal"]');
  await body.fill("Confirm reservations");
  await saveNote();
  await page.tap('[data-backlink="Packing"]');
  await body.fill(route+"\nGloves");
  await page.tap("#vault-new");
  await title.fill("Food");
  await body.fill("Make sandwiches");
  await open("vault");
  assert.equal(await title.inputValue(),"Food");
  assert.equal(await body.inputValue(),"Make sandwiches");
  assert.equal((await records()).notes.length,2);
  await page.tap('[data-note="Packing"]');
  assert.equal(await body.inputValue(),route+"\nGloves");
  await fitsPhone();
  accept();
  await page.tap("#vault-discard");
  assert.equal(await body.inputValue(),route);
  await open();
  assert.equal(await body.inputValue(),route);
  assert.equal(await page.locator(".vault-badge").count(),1);

  const add = page.locator('.task-add [name="text"]');
  const id = page.locator('.task-add [name="id"]');
  const edit = page.locator('.task-edit [name="text"]');
  const row = page.locator('[data-task="pack"]');
  const op = name=>row.locator('[data-op="'+name+'"]').tap();
  await open("checklist");
  await add.fill("Pack shoes");
  await id.fill("pack");
  await open();
  assert.equal(await add.inputValue(),"Pack shoes");
  assert.equal(await id.inputValue(),"pack");
  assert.equal((await records()).items,0);
  await page.tap('[data-op="add"]');
  await open();
  assert.equal((await records()).tasks[0].text,"Pack shoes");
  assert.equal(await add.inputValue(),"");
  assert.equal(await id.inputValue(),"");
  await page.tap("#copies summary");
  await page.tap("#copy-save");
  await page.waitForSelector("#copy-load:enabled");
  const [file] = await Promise.all([page.waitForEvent("download"),page.tap("#copy-download")]);
  const original = await readFile(await file.path());

  // A rejected duplicate ID keeps both fields, independently of a row edit.
  await add.fill("Buy milk");
  await id.fill("pack");
  await page.tap('[data-op="add"]');
  assert.equal((await records()).items,1);
  await op("edit");
  await edit.fill("Pack winter boots");
  await open();
  assert.equal((await records()).tasks[0].text,"Pack shoes");
  assert.equal(await edit.inputValue(),"Pack winter boots");
  assert.equal(await add.inputValue(),"Buy milk");
  assert.equal(await id.inputValue(),"pack");
  await fitsPhone();
  await op("save");
  accept();
  await page.tap('[data-op="discard-add"]');
  await open();
  assert.equal((await records()).tasks[0].text,"Pack winter boots");
  assert.equal(await add.inputValue(),"");
  await op("edit");
  assert.equal(await edit.inputValue(),"Pack winter boots");
  assert.equal(await page.isVisible('[data-op="discard-edit"]'),false);

  // Restore the older file. A newer draft must not silently replace the
  // imported row, even though its ID matches. Recover it as a second task.
  await edit.fill("Pack hiking boots");
  await page.tap("#copies summary");
  accept();
  await page.setInputFiles("#copy-file",{name:"list.json",mimeType:"application/json",buffer:original});
  await page.waitForSelector(".task-recovery");
  await open();
  assert.equal((await records()).tasks[0].text,"Pack shoes");
  assert.match(await page.textContent(".task-recovery"),/Pack hiking boots/);
  await page.tap('[data-op="recover"]');
  assert.equal(await add.inputValue(),"Pack hiking boots");
  assert.equal(await id.inputValue(),"");
  await page.tap('[data-op="add"]');
  await open();
  assert.deepEqual((await records()).tasks.map(t=>t.text),["Pack shoes","Pack hiking boots"]);
  assert.equal(await page.locator(".task-recovery").count(),0);
  // Local lists keep independent inputs across navigation.
  await add.fill("Get trail maps");
  await page.tap(".task-options summary");
  await page.locator(".task-choice").first().locator('[name="name"]').fill("errands");
  await page.tap('[data-op="new-list"]');
  assert.equal(await add.inputValue(),"");
  await add.fill("Buy groceries");
  await open();
  assert.equal(await add.inputValue(),"Buy groceries");
  await page.tap(".task-options summary");
  await page.selectOption('.task-choice [aria-label="List"]',"todo");
  assert.equal(await add.inputValue(),"Get trail maps");
  await open("obsidian");
  await page.tap("[data-draft]");
  assert.equal(await body.inputValue(),"Make sandwiches");
  assert.deepEqual(errors,[]);
  console.log("Verified mobile draft recovery, imports, edits, duplicate IDs and conflicting task restores");
} finally {
  await browser.close();
}
