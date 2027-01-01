// Run after build-starter.sh in starter-tools.nix with browser=true.
// This exercises the normal packaged player against its staged assets and real Checklist WASM.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";
import { verifyOwnedIsolation } from "./owned-isolation.mjs";

if (process.argv.length !== 2) throw new Error("usage: node checklist-localization-browser.mjs");
const root = "built";
const assets = {
  async fetch(request) {
    const url = new URL(request.url);
    const file = root + url.pathname + (url.pathname.endsWith("/") ? "index.html" : "");
    const mime = {
      css:"text/css", html:"text/html", ftl:"text/plain", js:"text/javascript",
      json:"application/json", mjs:"text/javascript", wasm:"application/wasm",
    };
    try {
      return new Response(await readFile(file), {
        headers:{"content-type":mime[file.split(".").pop()] ?? "application/octet-stream"},
      });
    } catch {
      return new Response("Not found",{status:404});
    }
  },
};
const catalog = JSON.parse(await readFile("src/packaged.json","utf8"));
const checklistRelease = catalog.find(row=>row.id==="checklist")?.version;
assert.ok(checklistRelease,"packaged Checklist release is present");

const browser = await chromium.launch({executablePath:process.env.CHROME_BIN || "chromium"});
try {
  const page = await browser.newPage({viewport:{width:900,height:900},hasTouch:true});
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on("pageerror",error=>errors.push(error.message));
  await page.route("**/*",async route=>{
    try {
      const response = await starterResponse(new Request(route.request().url()),assets);
      await route.fulfill({status:response.status,headers:Object.fromEntries(response.headers),
        body:Buffer.from(await response.arrayBuffer())});
    } catch (error) {
      errors.push(error.message);
      await route.abort();
    }
  });
  await page.goto("https://id.test/try/player/?app=checklist");
  await page.waitForFunction(()=>document.body.dataset.state==="ready" && document.querySelector(".task-shell"));
  await verifyOwnedIsolation(page);

  const shell = page.locator(".task-shell");
  const locale = page.getByRole("combobox",{name:"Checklist display language"});
  assert.equal(await shell.getAttribute("data-app-id"),"checklist");
  assert.equal(await shell.getAttribute("data-app-release"),checklistRelease);
  assert.equal(await locale.inputValue(),"en-US");
  assert.equal(await page.locator(".task-empty").textContent(),"No items yet");

  await locale.selectOption("ar");
  assert.equal(await shell.getAttribute("data-selected-locale"),"ar");
  assert.equal(await shell.getAttribute("data-app-release"),checklistRelease);
  assert.equal(await page.locator(".task-title").textContent(),"قائمة التحقق: todo");
  assert.equal(await page.locator(".task-locale-count").textContent(),"لا عناصر");
  assert.equal(await page.locator(".task-empty").textContent(),"No items yet");
  assert.equal(await page.locator(".task-empty").getAttribute("data-fallback"),"missing_message_fallback");
  const provenance = await page.locator(".task-locale-provenance").textContent();
  assert.match(provenance,/0\.1\.0/);
  assert.match(provenance,/checklist-ar-example-v1/);
  assert.match(provenance,/example:checklist-translations/);

  // A stable item created in English keeps the same identity through host-only locale changes.
  await locale.selectOption("en-US");
  await page.getByRole("textbox",{name:"New task"}).fill("Milk");
  await page.getByRole("textbox",{name:"ID (optional)"}).fill("stable-item");
  await page.getByRole("button",{name:"Add task"}).click();
  const records = async()=>JSON.parse(await page.locator("#records").textContent());
  const baseline = await records();
  assert.equal(baseline.tasks[0].id,"stable-item");
  assert.equal(baseline.ops,1);
  await locale.selectOption("ar");
  const afterLocale = await records();
  assert.deepEqual(afterLocale,baseline,"locale selection must not append or rewrite guest events");
  assert.equal(await page.locator(".task-locale-count").textContent(),"عنصر واحد");

  const row = page.locator('.task-row[data-task="stable-item"]');
  await row.locator('button[data-op="edit"]').click();
  await row.locator('.task-edit [name="text"]').fill("Milk updated");
  await row.locator('button[data-op="save"]').click();
  const edited = await records();
  assert.equal(edited.tasks[0].id,baseline.tasks[0].id);
  assert.equal(edited.tasks[0].text,"Milk updated");
  assert.equal(edited.ops,baseline.ops+1);
  await row.locator('button[data-op="toggle"]').click();
  const ticked = await records();
  assert.equal(ticked.tasks[0].id,baseline.tasks[0].id);
  assert.equal(ticked.tasks[0].done,true);
  assert.equal(ticked.ops,baseline.ops+2);

  await page.reload();
  await row.waitFor();
  assert.deepEqual(await records(),ticked);

  // Real CHK1 output from acf30897, before #21857. Commands were as bob,
  // list chores, add m1 Milk, check m1, filter open.
  // This is an exact guest serialization, not a format-friendly JSON file.
  const legacy = await readFile(new URL("./checklist-before-locale.bytes",import.meta.url),"utf8");
  assert.equal(createHash("sha256").update(legacy).digest("hex"),
    "e9d5174143176d7d771a47c1c4c196701cccc34d089de2d7ac546f698268b08b",
    "legacy save fixture must retain the original guest bytes");
  const key = "id-activity/v1/checklist";
  const seed = async state=>{
    const raw = await page.evaluate(({key,state})=>{
      const data = JSON.parse(localStorage.getItem(key));
      const raw = JSON.stringify({...data,state});
      localStorage.setItem(key,raw);
      return raw;
    },{key,state});
    await page.reload();
    await shell.waitFor();
    return raw;
  };
  const stored = ()=>page.evaluate(key=>localStorage.getItem(key),key);
  const original = await seed(legacy);
  const migrated = await records();
  assert.equal(migrated.replica,"bob");
  assert.equal(migrated.list,"chores");
  assert.equal(migrated.show_done,false);
  assert.equal(migrated.tasks[0].id,"m1");
  assert.equal(migrated.tasks[0].done,true);
  assert.equal(migrated.ops,2);
  await locale.selectOption("ar");
  assert.deepEqual(await records(),migrated);
  assert.equal(await stored(),original);

  await page.locator('[data-filter="all"]').click();
  await page.locator('[data-task="m1"] button[data-op="toggle"]').click();
  await page.reload();
  await shell.waitFor();
  const continued = await records();
  assert.equal(continued.replica,"bob");
  assert.equal(continued.tasks[0].done,false);
  assert.equal(continued.ops,3);
  assert.equal(JSON.parse(JSON.parse(await stored()).state).locale,"en-US");

  const broken = await seed(legacy.replace("create","invalid"));
  await page.locator("#recovery summary").click();
  await page.locator("#activity-original").waitFor();
  await page.locator("#activity-retry").click();
  assert.equal(await stored(),broken);
  assert.match(await page.locator("#activity").textContent(),/needs recovery/);

  assert.deepEqual(errors,[],"browser console/page errors");
  console.log(JSON.stringify({app:"checklist",release:checklistRelease,selected_locale:"ar",
    item_id:ticked.tasks[0].id,operations:ticked.ops,fallback:"missing_message_fallback",browser:"chromium"}));
} finally {
  await browser.close();
}
