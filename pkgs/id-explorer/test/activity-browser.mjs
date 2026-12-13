// Run on Fleet with playwright-core and CHROME_BIN or a matching Chromium.
// Use real HTTP so the fixture observes actual cookie and referrer behavior.
import assert from "node:assert/strict";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { chromium } from "playwright-core";

const launchpad = "https://id-launchpad.developing-today.workers.dev";
const actor = "u-" + "a".repeat(64);
const target = "https://example.invalid/links?q=1#section";
const post = (seq, room, text) => ({
  seq, room, text, actor, created: 1700000000000 + seq,
  id: "content/raw-blake3-256." + seq.toString(16).padStart(64, "0"),
});
const forum = post(103, "forum", "<b>Play chess?</b>");
const link = { ...post(102, "links", "Link discussion"), target };
const pack = { ...post(101, "connections"), label: "Local maps" };
const errors = [], reads = [];
let bridge = false, fail = false;

async function serve(req, res) {
  const {pathname, searchParams} = new URL(req.url, "http://localhost");
  if (pathname === "/try/player/") {
    res.writeHead(200, {"Content-Type":"text/html"});
    res.end('<!doctype html><body data-public-activity><script type="module" src="/try/community/visit.mjs"></script>');
    return;
  }
  if (pathname === "/try/store/" || pathname === "/try/graph/") {
    bridge = pathname === "/try/graph/";
    res.writeHead(200, {"Content-Type":"text/html", "Set-Cookie":"session=fixture; Path=/; HttpOnly"});
    res.end('<!doctype html><meta name="viewport" content="width=device-width"><body' +
      (bridge ? "" : " data-public-activity") + '><button hidden data-activity-open>Activity</button>' +
      '<script type="module" src="/try/community/activity.mjs"></script>');
    return;
  }
  if (/^\/try\/community\/[a-z-]+\.(css|mjs)$/.test(pathname)) {
    const body = await readFile(new URL(".." + pathname.slice(4), import.meta.url));
    res.writeHead(200, {"Content-Type":pathname.endsWith(".css") ? "text/css" : "text/javascript"});
    res.end(body);
    return;
  }
  if (pathname !== "/try/graph/api") return res.writeHead(404).end();
  const params = Object.fromEntries(searchParams);
  reads.push(params);
  const { feed, before, room } = params;
  assert.equal(req.method, "GET");
  assert.equal(req.headers.referer, undefined);
  assert.equal(req.headers.cookie, bridge || feed === "mine" ? "session=fixture" : undefined);
  if (feed === "mine") return res.writeHead(401).end();
  if (fail) return res.writeHead(503).end();
  if (bridge) res.setHeader("X-ID-Public-Origin", launchpad);
  res.setHeader("Content-Type", "application/json");
  if (feed === "room") return res.end(JSON.stringify({items:[post(98, room, "From " + room)], next:null}));
  if (feed === "target") return res.end(JSON.stringify({items:[{...link, text:"On this subject"}], next:null}));
  if (before) return res.end(JSON.stringify({items:[pack], next:null}));
  res.end(JSON.stringify({items:[forum, link], next:link.seq}));
}

async function exercise(page, origin) {
  page.setDefaultTimeout(8000);
  page.on("pageerror", err => errors.push(err.message));
  const last = () => reads.at(-1);
  const store = origin + "/try/store/";
  const graph = origin + "/try/graph/";
  const list = page.locator("#activity-list");
  const entries = list.locator("li > a");
  const status = page.locator("#activity-status");
  const feed = page.locator("#activity-feed");
  const room = page.locator("#activity-room");
  const href = async i => new URL(await entries.nth(i).getAttribute("href"), origin);
  const recent = {feed:"recent", limit:"10"};
  const player = origin + "/try/player/?app=checkers&room=private-room#draft";
  await page.goto(player);
  await page.goto(store + "?id=private-listing&draft=local");
  await page.locator("[data-activity-open]").waitFor();
  assert.deepEqual(reads, []);
  await page.click("[data-activity-open]");
  await list.getByText(forum.text).waitFor();
  assert.deepEqual(reads, [recent]);
  assert.equal(await list.locator("b").count(), 0);
  assert.match(await page.textContent("#activity-recents"), /Recent apps/i);
  assert.deepEqual(Object.fromEntries((await href(0)).searchParams), {app:"phpbb", room:"forum", thread:forum.id});
  assert.deepEqual(Object.fromEntries((await href(1)).searchParams), {app:"irc", room:"links", thread:link.id, target});
  assert.equal((await href(1)).origin, origin);
  assert.ok(await page.locator("#activity").evaluate(el => el.scrollWidth <= el.clientWidth && el.offsetWidth <= innerWidth));
  await page.click("#activity-older");
  await list.getByText(/Local maps/).waitFor();
  assert.deepEqual(last(), {...recent, before:"102"});
  assert.equal((await href(0)).searchParams.get("pack"), pack.id);
  assert.ok(await page.isDisabled("#activity-older"));
  await page.click("#activity-newer");
  await list.getByText(forum.text).waitFor();
  assert.deepEqual(last(), recent);
  await list.locator("button.activity-subject").click();
  await list.getByText("On this subject").waitFor();
  assert.deepEqual(last(), {feed:"target", target, limit:"10"});

  await feed.selectOption("room");
  await room.fill("chess");
  await room.press("Enter");
  await list.getByText("From chess").waitFor();
  assert.deepEqual(last(), {feed:"room", room:"chess", limit:"10"});
  fail = true;
  await feed.selectOption("recent");
  await status.filter({hasText:/try again/i}).waitFor();
  assert.equal(await entries.count(), 0);
  fail = false;
  await page.click("#activity-refresh");
  await list.getByText(forum.text).waitFor();
  await list.getByRole("button", {name:"Show activity in forum"}).click();
  await list.getByText("From forum").waitFor();
  assert.equal(await room.inputValue(), "forum");
  await feed.selectOption("mine");
  await status.getByRole("link", {name:/Sign in/}).waitFor();
  assert.deepEqual(last(), {feed:"mine", limit:"10"});

  // Device history starts empty, stores only the catalog destination,
  // deduplicates visits and can be erased independently of public posts.
  const remember = page.locator("#remember-apps");
  const visits = page.locator("#activity-recents ol li a");
  async function expandRecents() {
    if (!await remember.isVisible()) await page.click("#activity-recents summary");
    await remember.waitFor();
  }
  await expandRecents();
  assert.equal(await remember.isChecked(), false);
  assert.equal(await visits.count(), 0);
  await remember.check();
  await page.click("#activity-close");
  await page.locator("#activity").waitFor({state:"hidden"});
  const beforeVisits = reads.length;
  await page.goto(player);
  await page.reload();
  assert.equal(reads.length, beforeVisits);
  await page.goto(store + "#activity");
  await list.getByText(forum.text).waitFor();
  await expandRecents();
  assert.equal(await remember.isChecked(), true);
  assert.equal(await visits.count(), 1);
  const visit = new URL(await visits.first().getAttribute("href"), origin);
  assert.equal(visit.href, origin + "/try/player/?app=checkers");
  await page.click("#clear-recents");
  assert.equal(await visits.count(), 0);

  const second = await page.context().newPage();
  await second.goto(store+"#activity");
  await second.locator("#activity-recents summary").click();
  await second.locator("#remember-apps").uncheck();
  await page.waitForFunction(() => !document.querySelector("#remember-apps").checked);
  assert.ok(await page.isDisabled("#clear-recents"));
  await second.close();

  await page.goto(store + "#activity/room/checkers");
  await list.getByText("From checkers").waitFor();
  assert.deepEqual(last(), {feed:"room",limit:"10",room:"checkers"});
  await page.keyboard.press("Escape");
  await page.waitForURL(url => !url.hash);
  await page.setViewportSize({width:1120, height:760});
  await page.goto(graph + "?localState=skip#activity");
  await list.getByText(forum.text).waitFor();
  assert.deepEqual(last(), recent);
  assert.equal(await feed.locator('option[value="mine"]').count(), 0);
  assert.equal(await list.locator("button.activity-subject").count(), 0);
  assert.equal((await href(0)).origin, launchpad);
  assert.equal((await href(1)).origin, launchpad);
  assert.equal((await href(1)).searchParams.get("target"), target);
  await page.keyboard.press("Escape");
  await page.waitForURL(url => !url.hash);
  const count = reads.length;
  for (const url of [store + "?iroh_id=#activity", graph + "?dns=peer.invalid#activity"]) {
    await page.goto(url);
    assert.ok(await page.locator("[data-activity-open]").isHidden());
    assert.equal(await page.locator("#activity[open]").count(), 0);
  }
  assert.equal(reads.length, count);
  assert.deepEqual(errors, []);
  console.log("Verified mobile activity, paging, room and subject filters, retry, credentials, opt-in app history, Explorer links and destination isolation");
}

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const server = createServer((req, res) => serve(req, res).catch(error => {
  console.error(error);
  errors.push(error.message);
  res.writeHead(500).end();
}));
let browser;
try {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const origin = "http://127.0.0.1:" + server.address().port;
  browser = await chromium.launch({executablePath:process.env.CHROME_BIN, args:["--no-proxy-server"]});
  const context = await browser.newContext({viewport:{width:360, height:760}, serviceWorkers:"block"});
  const page = await context.newPage();
  await context.route("**/*", route => {
    if (new URL(route.request().url()).origin === origin) return route.continue();
    errors.push("Unexpected external request");
    return route.abort();
  });
  await exercise(page, origin);
} finally {
  await browser?.close();
  server.close();
}
