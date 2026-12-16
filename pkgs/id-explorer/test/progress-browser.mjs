// Run from pkgs/id-explorer after staging the player, checklist and lantern-boxes.
// MIDWAY_STAGE=built node test/progress-browser.mjs
// Real player, WASM guests, signed sessions and workerd storage. The loopback
// proxy maps browser test cookies onto ephemeral credentials in the fixture.
import assert from "node:assert/strict";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { chromium, firefox, webkit } from "playwright-core";
import { worker, signIn as register, origin as workerOrigin } from "./launchpad-fixture.mjs";

const root = process.env.MIDWAY_STAGE || "built";
const player = "/try/player/";
const catalog = JSON.parse(await readFile(root + player + "catalog.json", "utf8"));
const version = catalog.find(row => row.id === "checklist").version;
const mime = { html:"text/html", mjs:"text/javascript", css:"text/css", wasm:"application/wasm", json:"application/json" };
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;

async function exercise(browser, server, mf) {
  const alice = await register(mf), bob = await register(mf), owner = alice.actor;
  const origin = "http://127.0.0.1:" + server.address().port;
  const base = origin + player;
  const errors = [], copies = [], requests = [];
  async function serve(req, res) {
    const path = new URL(req.url, origin).pathname;
    const session = req.headers.cookie === "test-session=alice" ? alice :
      req.headers.cookie === "test-session=bob" ? bob : null;
    if (path === player + "profile" || path === player + "progress") {
      const headers = session ? {cookie:session.cookie} : {};
      const init = {method:req.method,headers};
      if (path === player + "progress") {
        assert.equal(req.method, "POST");
        assert.equal(req.headers.origin, origin);
        if (req.headers.referer) assert.equal(req.headers.referer, origin + "/");
        const chunks = [];
        for await (const chunk of req) chunks.push(chunk);
        init.body = Buffer.concat(chunks).toString();
        headers.origin = workerOrigin;
        headers["content-type"] = req.headers["content-type"];
        const cmd = JSON.parse(init.body);
        requests.push(cmd);
        assert.equal(cmd.owner, session?.actor);
        assert.equal(cmd.app, "checklist");
        assert.equal(cmd.version, version);
      }
      const response = await mf.dispatchFetch(workerOrigin+path,init);
      const data = await response.json();
      if (data.history) copies.splice(0,copies.length,...data.history);
      return res.writeHead(response.status, {
        "content-type":"application/json", "cache-control":"private, no-store",
      }).end(JSON.stringify(data));
    }
    if (path === "/favicon.ico") return res.writeHead(204).end();
    // Only the loopback fixture impersonates a private save identity.
    // Real credential issuance is covered by the public Worker tests.
    if (path==="/try/community/private-saves.mjs") {
      res.writeHead(200,{"content-type":mime.mjs});
      return res.end(`
        export async function saveOwner() {
          return (await (await fetch("/try/player/profile")).json()).id;
        }
        export async function isDeviceOwner(id) { return id===${JSON.stringify(owner)}; }
        export function backupsEnabled() { return !localStorage.getItem("pause-test"); }
      `);
    }
    assert.ok(path.startsWith(player) || ["/try/community/target.mjs","/try/community/portraits.mjs"].includes(path), path);
    const file = root + (path === player ? path + "index.html" : path);
    const body = await readFile(file);
    res.writeHead(200, {"content-type":mime[file.split(".").pop()]});
    const marker = new URL(req.url,origin).searchParams.has("fixtureSaves") ? " data-private-saves" : "";
    res.end(path === player ? body.toString().replace("<body", "<body data-launchpad"+marker) : body);
  }
  server.on("request", (req, res) => serve(req, res).catch(error => {
    console.error(req.url, error);
    errors.push(error.message);
    res.writeHead(500).end();
  }));

  async function device(width) {
    const context = await browser.newContext({
      viewport:{width, height:820}, hasTouch:true, serviceWorkers:"block",
    });
    const page = await context.newPage();
    page.setDefaultTimeout(20000); // Automatic cloud writes are throttled for ten seconds.
    page.on("dialog", dialog => dialog.accept());
    page.on("pageerror", error => errors.push(error.message));
    await page.route("**/*", route => {
      if (new URL(route.request().url()).origin === origin) return route.continue();
      errors.push("Unexpected external request");
      return route.abort();
    });
    return page;
  }
  const signIn = (page, value = "alice") => page.context().addCookies([{url:origin, name:"test-session", value}]);
  const records = async page => JSON.parse(await page.textContent("#records"));
  const status = (page, text) => page.locator("#auto-note").filter({hasText:text}).waitFor();
  async function open(page, app = "checklist", automatic=false) {
    if (app) await page.goto(base+"?app="+app+(automatic?"&fixtureSaves=1":""));
    else await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    const panel = page.locator("#autosave");
    if (!await panel.evaluate(el => el.open)) await panel.locator("summary").click();
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  }
  async function command(page, text) {
    await page.fill("#command", text);
    await page.press("#command", "Enter");
  }
  async function restore(page, selector, expected) {
    await page.click(selector);
    try {
      await page.waitForFunction(state => document.querySelector("#records").textContent === state, expected);
    } catch (error) {
      console.error("Failed recovery", selector, await page.textContent("#auto-note"),
        await page.textContent("#status"), await page.textContent("#records"), expected);
      throw error;
    }
  }
  async function freshAccount(page) {
    await status(page, /Back up this app/i);
    await page.waitForSelector("#auto-cloud:visible:enabled");
    assert.equal(await page.isChecked("#auto-cloud"), false);
    assert.equal(await page.isVisible("#auto-resume:enabled"), false);
    assert.equal((await records(page)).items, 0);
  }
  async function write(page, action, expectedStatus = 200) {
    const [response] = await Promise.all([
      page.waitForResponse(res => res.url() === base + "progress" && res.request().postDataJSON().op === "write"),
      action(),
    ]);
    assert.equal(response.status(), expectedStatus);
    await status(page, expectedStatus === 409 ? /another device/i : /Backed up\s*$/i);
  }

  const phone = await device(360);
  await open(phone);
  await status(phone, /On this device/i);
  await command(phone, "add local GuestOnly");
  await status(phone, /Saved on device\s*$/i);
  const guest = await phone.textContent("#records");
  assert.equal((await records(phone)).items, 1);
  await open(phone, null);
  assert.equal(await phone.textContent("#records"), guest);
  await restore(phone, "#auto-resume", guest);
  assert.match(await phone.textContent("#surface"), /GuestOnly/);
  await phone.click("#task-transfer > summary");
  await phone.fill("#task-paste", "- [ ] Buy fruit\n- [x] Return books\n- [ ] Buy fruit");
  await phone.click('[data-op="import-tasks"]');
  await phone.locator("#task-transfer-note").filter({hasText:"Added 2"}).waitFor();
  const imported = await records(phone);
  assert.deepEqual([imported.items, imported.done], [3, 1]);
  const batch = await phone.textContent("#records");
  await status(phone, /Saved on device\s*$/i);

  await open(phone, "lantern-boxes");
  await status(phone, /On this device/i);
  assert.equal((await records(phone)).turns, 0);
  await phone.click('#keys [data-key="x"]');
  assert.equal((await records(phone)).turns, 1);
  await status(phone, /Saved on device\s*$/i);
  const move = await phone.textContent("#records");
  await open(phone, null);
  assert.equal(await phone.textContent("#records"), move);
  await restore(phone, "#auto-resume", move);
  assert.deepEqual(requests, [], "Guest play must stay local");

  await signIn(phone);
  await open(phone);
  await freshAccount(phone);
  await phone.check("#auto-cloud");
  // A dropped POST leaves a local copy. A reconnect must retry without
  // requiring another edit or sending the guest session to the cloud.
  let failWrite = true;
  await phone.route(base + "progress", route => {
    if (failWrite && route.request().postDataJSON().op === "write") {
      failWrite = false;
      return route.abort();
    }
    return route.continue();
  });
  await command(phone, "add one Pick up books");
  await status(phone, /retry/i);
  assert.equal(failWrite, false);
  assert.equal(copies.length, 0);
  await write(phone, () => phone.evaluate(() => window.dispatchEvent(new Event("online"))));
  assert.equal(copies.length, 1);
  const first = await phone.textContent("#records");
  const original = copies[0].id;

  const desktop = await device(1200);
  await signIn(desktop);
  await open(desktop);
  await freshAccount(desktop);
  await desktop.check("#auto-cloud");
  await restore(desktop, "#auto-history button >> nth=0", first);
  assert.match(await desktop.textContent("#surface"), /Pick up books/);
  await write(desktop, () => command(desktop, "check one"));
  assert.equal((await records(desktop)).done, 1);
  const checked = await desktop.textContent("#records");
  const latest = copies[0].id;
  assert.notEqual(latest, original);

  // The phone's base is stale. Keep its edit open, leaving the remote head
  // untouched until the player explicitly chooses the phone's version.
  await write(phone, () => command(phone, "add two Pack bag"), 409);
  assert.equal(copies[0].id, latest);
  assert.equal((await records(phone)).items, 2);
  await write(phone, () => phone.click("#auto-keep"));
  assert.deepEqual(copies.slice(1).map(row => row.id), [latest, original]);
  await open(phone, null);
  await restore(phone, "#auto-history button >> nth=1", checked);
  assert.equal(requests.filter(cmd => cmd.op === "read").at(-1).id, latest);
  assert.ok(requests.every(cmd => cmd.owner === owner && !cmd.payload?.includes("GuestOnly")));

  // An ID change in this same browser must not inherit recovery, an enabled
  // cloud setting or a pending upload. Signing out recovers only guest work.
  await status(phone, /Earlier version/);
  await phone.click("#auto-clear");
  await status(phone, /^Saved on device$/);
  assert.equal(await phone.isChecked("#auto-cloud"),false);
  assert.equal(copies.length,0);
  await signIn(phone, "bob");
  await phone.evaluate(()=>window.dispatchEvent(new Event("focus")));
  await phone.waitForSelector('body[data-state="locked"]');
  assert.equal(await phone.isVisible("#surface"),false);
  await phone.getByRole("button",{name:"Reopen app"}).waitFor();
  await open(phone, null);
  await freshAccount(phone);
  await phone.context().clearCookies();
  await open(phone, null);
  await restore(phone, "#auto-resume", batch);
  assert.match(await phone.textContent("#surface"), /GuestOnly/);
  // A delayed editor must not overwrite the first tab's committed copy.
  const delayed = await phone.context().newPage();
  delayed.on("dialog", dialog => dialog.accept());
  await open(delayed);
  await restore(delayed, "#auto-resume", batch);
  await command(phone, "add three Call library");
  await status(phone, /Saved on device$/);
  const final = await phone.textContent("#records");
  await command(delayed, "add other Unexpected edit");
  await status(delayed, /another tab/i);
  await open(phone, null);
  await restore(phone, "#auto-resume", final);
  await phone.click("#auto-forget");
  await status(phone, /On this device/);
  await open(phone, null);
  await status(phone, /On this device/);
  assert.equal(await phone.isDisabled("#auto-resume"),true);
  assert.equal((await records(phone)).items,0);

  // Oracle: introduce device-backed private saves to a browser with a
  // preexisting guest row. Its first upload goes to that device only.
  const migrated=await device(390);
  const autoOpen=p=>open(p,"checklist",true);
  await open(migrated);
  await command(migrated,"add older Before private saves");
  await status(migrated,/Saved on device$/);
  const before=await migrated.textContent("#records");
  await migrated.click("#copies summary");
  await migrated.click("#copy-save");
  await migrated.waitForSelector("#copy-load:enabled");
  await signIn(migrated);
  await write(migrated,()=>autoOpen(migrated));
  assert.equal(await migrated.isChecked("#auto-cloud"),true);
  assert.equal(await migrated.textContent("#records"),before);
  assert.equal(await migrated.isEnabled("#copy-load"),true);
  const firstDeviceCopy=copies[0].id;
  // Another identity gets neither the device's copy nor its pending edits.
  await signIn(migrated,"bob");
  await autoOpen(migrated);
  await status(migrated,/Private backup on/);
  assert.equal((await records(migrated)).items,0);
  assert.equal(await migrated.isEnabled("#copy-load"),false);
  assert.equal(await migrated.isEnabled("#auto-resume"),false);
  assert.equal(requests.some(c=>c.owner===bob.actor && c.op==="write"),false);
  // A clean browser sees the cloud history. Resume fetches the actual
  // content-addressed revision before replacing the running model.
  const other=await device(820);
  await signIn(other);
  await autoOpen(other);
  await status(other,/Backup available/);
  await restore(other,"#auto-resume",before);
  assert.equal(requests.filter(c=>c.op==="read").at(-1).id,firstDeviceCopy);
  const preference=enabled=>other.evaluate(enabled=>{
    if (enabled) localStorage.removeItem("pause-test");
    else localStorage.setItem("pause-test","1");
    window.dispatchEvent(new Event("id-backup-preference"));
  },enabled);
  await preference(false);
  const count=requests.filter(c=>c.op==="write").length;
  await command(other,"add new Hold until enabled");
  await status(other,/Cloud backups paused/);
  assert.equal(requests.filter(c=>c.op==="write").length,count);
  await write(other,()=>preference(true));
  assert.notEqual(copies[0].id,firstDeviceCopy);

  // A browser can refuse the backup cookie even though the device key
  // is valid. Retry a rejected request once, then keep editing locally.
  const blocked=await device(390);
  await signIn(blocked);
  let refused=0;
  await blocked.route(base+"progress",route=>{
    refused++;
    return route.fulfill({status:401,body:"{}"});
  });
  await autoOpen(blocked);
  await status(blocked,/retry/i);
  assert.equal(refused,2);
  await command(blocked,"add pending Still local");
  await blocked.waitForSelector("#auto-resume:enabled");
  assert.equal((await records(blocked)).items,1);
  assert.deepEqual(errors, []);
}

for (const engine of process.env.ID_TEST_BROWSER==="chromium" ? [chromium] : [chromium, firefox, webkit]) {
  const server = createServer();
  const browser = await engine.launch(engine===chromium && process.env.CHROME_BIN ? {executablePath:process.env.CHROME_BIN} : {});
  const mf = await worker();
  try {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    await exercise(browser, server, mf);
    console.log(engine.name(), "checklist import, guest and game recovery, account isolation, retry, stale edit and version restore OK");
  } finally {
    await browser.close();
    server.close();
    await mf.dispose();
  }
}
