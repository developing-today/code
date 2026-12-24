// Run after build-starter.sh on Fleet, with the same Chromium as store-browser.mjs.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

const base = "https://id.test/try/services/";
const assets = {
  async fetch(req) {
    assert.ok(req.url.startsWith(base),req.url);
    let path = new URL(req.url).pathname;
    if (path.endsWith("/")) path += "index.html";
    const mime = {html:"text/html",mjs:"text/javascript",css:"text/css"}[path.split(".").pop()];
    return new Response(await readFile("built" + path), {headers:{"content-type":mime}});
  },
};
async function exported(page,button) {
  const [file] = await Promise.all([page.waitForEvent("download"),button.click()]);
  return readFile(await file.path(),"utf8");
}
async function notes(page) {
  // Oracle: the current orchard pair from apps/atlas-notes/notebook.json.
  // The guest can open the exact shared revision only, including after edits.
  await page.goto(base+"atlas-notes/");
  await page.click("#publish");
  async function query(text) {
    await page.fill("#query",text);
    await page.click("#search button");
    return page.locator("#hits article").count();
  }
  assert.equal(await query("orchard"),2);
  assert.match(await page.innerText("#hits"),/Linked revision · note-b@r1/);
  await page.click("#grant");
  await page.selectOption("#reader","reader-b");
  assert.equal(await query("orchard"),1);
  assert.doesNotMatch(await page.innerText("#hits"),/note-b/);
  await page.getByText("Open exact revision").click();
  const text = "The orchard ledger records spring grafts.";
  assert.equal(await page.innerText("#text"),text);
  const content = await exported(page,page.getByText("Export revision as JSON"));
  assert.deepEqual(JSON.parse(content),{format:"id.atlas-note.v1",
    source:{source_id:"note-a",revision_id:"r2"},provenance_id:"pub-a2",text});
  await page.selectOption("#reader","reader-a");
  await page.fill("#draft","Orchard café visit");
  await page.click("#editor button");
  assert.equal(await query("café"),1);
  assert.match(await page.innerText("#hits"),/pub-local-note-a-r3/);
  await page.selectOption("#reader","reader-b");
  assert.equal(await query("orchard"),0);
  await page.selectOption("#reader","reader-a");
  await page.click("#grant");
  await page.click("#revoke");
  await page.selectOption("#reader","reader-b");
  assert.equal(await query("café"),0);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
}
async function planner(page) {
  // Oracle: meeting.py's US/UK transition fixture and test_meeting.py's
  // independent offset, closing-time and folded Unicode calendar checks.
  await page.goto(base+"meeting-planner/");
  const title = "Budget, review; " + "界".repeat(30);
  await page.fill("[name=title]",title);
  async function plan(at, occurrence = "ask") {
    await page.fill("[name=at]",at);
    await page.selectOption("[name=occurrence]",occurrence);
    await page.click("#plan button.primary");
  }
  await plan("2026-03-12T08:30");
  const first = page.locator("#slots article").first();
  assert.match(await first.innerText(),/2026-03-12 09:00.*09:30/);
  assert.match(await first.innerText(),/2026-03-12 14:00.*14:30/);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const calendar = await exported(page,first.locator("button"));
  assert.match(calendar,/DTSTART:20260312T140000Z\r\nDTEND:20260312T143000Z/);
  assert.match(calendar,/UID:[\da-f-]+@meeting-planner.id/);
  for (const line of calendar.split("\r\n")) assert.ok(Buffer.byteLength(line) <= 75);
  assert.ok(calendar.replaceAll("\r\n ","").includes("SUMMARY:Budget\\, review\\; " + "界".repeat(30)));
  await plan("2026-03-08T02:30");
  assert.match(await page.innerText("#error"),/does not exist/);
  assert.ok(await page.isHidden("#requested"));
  await plan("2026-11-01T01:30");
  assert.match(await page.innerText("#error"),/occurs twice/);
  for (const [occurrence,hour] of [["earlier","06"],["later","07"]]) {
    await plan("2026-11-01T01:30",occurrence);
    const event = await exported(page,page.locator("#requested button"));
    assert.ok(event.includes("DTSTART:20261101T"+hour+"3000Z"));
  }
  await page.fill("[name=origin]","UTC");
  await page.fill("[name=minutes]","60");
  await plan("2026-03-13T16:30");
  assert.match(await page.innerText("#slots"),/No shared working hours/);
  await page.goto(base+"meeting-planner/?date=2026-03-08&expires_at=2000-01-01T00:00:00Z");
  assert.match(await page.innerText("#error"),/expired/);
}
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const width of [360,1200]) {
    const page = await browser.newPage({viewport:{width,height:860}});
    page.setDefaultTimeout(8000);
    const errors = [];
    page.on("pageerror", err => errors.push(err.message));
    await page.route("**/*",async route => {
      try {
        const request = route.request();
        assert.equal(request.method(),"GET");
        const result = await starterResponse(new Request(request.url()),assets);
        assert.ok(result.ok);
        await route.fulfill({status:result.status,headers:Object.fromEntries(result.headers),
          body:Buffer.from(await result.arrayBuffer())});
      } catch (error) {
        errors.push(String(error));
        await route.abort();
      }
    });
    try {
      await notes(page);
      await planner(page);
      assert.deepEqual(errors,[]);
      console.log("Verified browser-local notes and meeting planner at width",width);
    } catch (e) {
      console.error(errors,(await page.locator("body").innerText()).slice(-1500));
      throw e;
    } finally { await page.close(); }
  }
} finally { await browser.close(); }
