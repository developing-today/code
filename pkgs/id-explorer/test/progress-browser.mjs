// Run from pkgs/id-explorer after staging the player, checklist and lantern-boxes.
// MIDWAY_STAGE=built node test/progress-browser.mjs
// Exercise the actual player and WASM guests. Only account and cloud I/O use fixtures.
import assert from "node:assert/strict";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { chromium, firefox, webkit } from "playwright-core";
import { digest } from "../graph/pack.mjs";

const root = process.env.MIDWAY_STAGE || "built";
const player = "/try/player/";
const catalog = JSON.parse(await readFile(root + player + "catalog.json", "utf8"));
const version = catalog.find(row => row.id === "checklist").version;
const mime = { html:"text/html", mjs:"text/javascript", css:"text/css", wasm:"application/wasm", json:"application/json" };
const owner = "u-" + "a".repeat(64);
const other = "u-" + "b".repeat(64);
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;

async function exercise(browser, server) {
  const origin = "http://127.0.0.1:" + server.address().port;
  const base = origin + player;
  const errors = [], copies = [], requests = [];
  async function serve(req, res) {
    const path = new URL(req.url, origin).pathname;
    const json = (data, status = 200) => res.writeHead(status, {
      "content-type":"application/json", "cache-control":"private, no-store",
    }).end(JSON.stringify(data));
    const id = req.headers.cookie === "test-session=alice" ? owner :
      req.headers.cookie === "test-session=bob" ? other : null;
    if (path === player + "profile") return json({id});
    if (path === player + "progress") {
      assert.equal(req.method, "POST");
      const chunks = [];
      for await (const chunk of req) chunks.push(chunk);
      const cmd = JSON.parse(Buffer.concat(chunks));
      requests.push(cmd);
      if (!id || cmd.owner !== id) return json({}, 403);
      assert.equal(cmd.app, "checklist");
      assert.equal(cmd.version, version);
      if (id === other) {
        assert.equal(cmd.op, "list", "The second account has not opted in to backup");
        return json({head:null, history:[]});
      }
      const list = () => ({
        head:copies[0]?.id ?? null,
        history:copies.map(({id, savedAt, bytes}) => ({id, savedAt, bytes})),
      });
      if (cmd.op === "list") return json(list());
      if (cmd.op === "read") {
        const copy = copies.find(row => row.id === cmd.id);
        return copy ? json({id:copy.id, payload:copy.payload}) : json({}, 404);
      }
      assert.ok(["write", "clear"].includes(cmd.op));
      assert.ok(Object.hasOwn(cmd, "base"));
      if (cmd.base !== list().head) return json(list(), 409);
      if (cmd.op === "clear") copies.length = 0;
      else {
        const payload = cmd.payload;
        assert.equal(typeof payload, "string");
        if (copies[0]?.payload === payload) return json(list());
        const id = digest(Buffer.from(JSON.stringify([requests.length, payload])));
        copies.unshift({id, payload, savedAt:Date.now(), bytes:Buffer.byteLength(payload)});
        copies.splice(3);
      }
      return json(list());
    }
    if (path === "/favicon.ico") return res.writeHead(204).end();
    assert.ok(path.startsWith(player) || path === "/try/community/target.mjs", path);
    const file = root + (path === player ? path + "index.html" : path);
    const body = await readFile(file);
    res.writeHead(200, {"content-type":mime[file.split(".").pop()]});
    res.end(path === player ? body.toString().replace("<body", "<body data-launchpad") : body);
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
  async function open(page, app = "checklist") {
    if (app) await page.goto(base + "?app=" + app);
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
  assert.equal((await records(phone)).items, 0);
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
  assert.equal((await records(phone)).turns, 0);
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
  await signIn(phone, "bob");
  await open(phone, null);
  await freshAccount(phone);
  await phone.context().clearCookies();
  await open(phone, null);
  await restore(phone, "#auto-resume", batch);
  assert.match(await phone.textContent("#surface"), /GuestOnly/);
  // A delayed editor must not overwrite the first tab's committed copy.
  const delayed = await phone.context().newPage();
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
  assert.deepEqual(errors, []);
}

for (const engine of [chromium, firefox, webkit]) {
  const server = createServer();
  const browser = await engine.launch();
  try {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    await exercise(browser, server);
    console.log(engine.name(), "checklist import, guest and game recovery, account isolation, retry, stale edit and version restore OK");
  } finally {
    await browser.close();
    server.close();
  }
}
