// Fleet acceptance suite. No network, credentials, mailboxes or live calls.
// Run with CHROME_BIN set and node test/mail-panel-browser.mjs.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { chromium } from "playwright-core";
import { mailPanelScript } from "../src/mail/panel.mjs";

const key = n => "content/raw-blake3-256." + n.toString(16).padStart(64, "0");
const viewer = key(1), id = key(2), older = key(3);
const shells = {
  "id.test": "../store/index.html",
  "pm.test": "../../../pm-stack/console/public/index.html",
};

test("Chromium: one metadata-only mail panel on both shells shares explicit read marks and forgets stale viewers", async t => {
  // Oracle: every POST reaches only its shell's origin. One shared receipt
  // changes solely on an explicit mark with the original viewer and ID.
  assert.ok(process.env.CHROME_BIN, "Set CHROME_BIN on the Fleet runner");
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN, headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 360, height: 740 }, serviceWorkers: "block" });
  page.setDefaultTimeout(6000);
  const script = mailPanelScript();
  assert.match(script.headers.get("cache-control"), /no-store/);
  const body = await script.text();
  const html = {};
  for (const [host, path] of Object.entries(shells)) {
    const shell = await readFile(new URL(path, import.meta.url), "utf8");
    assert.equal(shell.match(/<script defer src="\/private\/mail-panel.js"><\/script>/g)?.length, 1);
    // Keep the actual shell, referrer policy, header, and mail script.
    html[host] = shell.replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, tag =>
      tag.includes("/private/mail-panel.js") ? tag : "").replace(/<link\b[^>]*>/gi, "");
  }
  const errors = [], calls = [];
  let mode = "allow", read = false;
  page.on("pageerror", error => errors.push(error.message));
  await page.route("**/*", async route => {
    const request = route.request();
    const { hostname, origin, pathname } = new URL(request.url());
    if (!Object.hasOwn(html, hostname)) return route.abort();
    if (pathname === "/") return route.fulfill({ contentType: "text/html", body: html[hostname] });
    if (pathname === "/private/mail-panel.js") return route.fulfill({ contentType: "text/javascript", body });
    if (pathname !== "/private/mail-notifications") return route.abort();
    const data = request.postDataJSON();
    calls.push({ host:hostname, data });
    if (request.method() !== "POST" || request.headers().origin !== origin ||
        request.headers()["content-type"] !== "application/json") errors.push("wrong request");
    if (mode === "deny") return route.fulfill({ status:404, body:"" });
    if (data.op === "mark") {
      if (data.viewer !== viewer || data.id !== id || typeof data.read !== "boolean") errors.push("wrong mark");
      read = data.read;
      return route.fulfill({ json:{ id, read } });
    }
    if (data.op !== "list" || (data.before && (data.viewer !== viewer || data.before !== id)))
      errors.push("wrong page");
    const row = { id:data.before ? older : id, ref:key(4), at:1700000000000, read:data.before ? true : read };
    if (mode === "extra") row.sender = "private content";
    return route.fulfill({ json:{ items:[row], viewer:mode === "switch" ? key(5) : viewer, next:data.before ? null : id } });
  });
  const entry = page.getByRole("button", { name:"Mail notifications", exact:true });
  const panel = page.getByRole("dialog", { name:"Mail notifications" });
  const action = name => panel.getByRole("button", { name, exact:true });
  const marks = () => calls.filter(call => call.data.op === "mark");
  await page.goto("https://id.test/");
  await entry.click();
  await action("Mark read").waitFor();
  assert.deepEqual(calls[0].data, {op:"list"});
  assert.equal(await panel.locator("code").textContent(), id);
  assert.ok(await panel.locator("time").textContent());
  assert.ok(await panel.evaluate(node => node.scrollWidth <= node.clientWidth));
  await action("Older mail").click();
  await action("Newest mail").waitFor();
  assert.equal(await panel.locator("code").textContent(), older);
  await action("Newest mail").click();
  await action("Mark read").waitFor();
  assert.equal(marks().length,0);
  await action("Mark read").click();
  await action("Mark unread").waitFor();
  assert.deepEqual(marks(), [{host:"id.test", data:{op:"mark",viewer,id,read:true}}]);
  await action("Close").click();
  assert.equal(await panel.count(),0);
  // The shell scripts are stripped. Reproduce the host's Linked IDs open
  // and close events against its real buttons and shared account dialog.
  await page.evaluate(() => {
    const ids = document.querySelector("#manage-ids");
    const modal = document.querySelector("#modal");
    ids.hidden = false;
    ids.onclick = () => modal.showModal();
    document.querySelector("#close").onclick = () => modal.close();
  });
  const beforeClose = calls.length;
  await page.locator("#manage-ids").click();
  assert.equal(await page.locator("[data-mail-panel]").count(), 0);
  await page.locator("#close").click();
  await entry.waitFor();
  assert.deepEqual(calls.slice(beforeClose), [{host:"id.test",data:{op:"list"}}]);
  assert.equal(await panel.count(), 0);
  // A request can outlive the dialog. Nothing may start while sign-in
  // or a linked-ID switch is pending, even after a visibility change.
  await page.locator("#manage-ids").click();
  const started = await page.evaluate(() => {
    let count = 0;
    const send = window.fetch;
    window.fetch = (...args) => { count++; return send(...args); };
    window.dispatchEvent(new Event("id-session-pending"));
    window.dispatchEvent(new Event("id-session-pending"));
    return new Promise(resolve => {
      document.querySelector("#modal").addEventListener("close", () => {
        document.dispatchEvent(new Event("visibilitychange"));
        window.dispatchEvent(new Event("id-session-recheck"));
        resolve(count);
      }, {once:true});
      document.querySelector("#close").click();
    });
  });
  assert.equal(started, 0);
  assert.equal(await page.locator("[data-mail-panel]").count(), 0);
  await page.evaluate(() => window.dispatchEvent(new Event("id-session-recheck")));
  await entry.waitFor();
  assert.deepEqual(calls.slice(beforeClose + 1), [{host:"id.test",data:{op:"list"}}]);
  // A completed switch suppresses recovery even if a concurrent attempt
  // fails or a stale dialog closes before the host reloads.
  await page.locator("#manage-ids").click();
  await page.evaluate(() => {
    for (const name of ["id-session-pending","id-session-pending","id-account-changed","id-session-recheck"])
      window.dispatchEvent(new Event(name));
    return new Promise(resolve => {
      document.querySelector("#modal").addEventListener("close", () => {
        document.dispatchEvent(new Event("visibilitychange"));
        resolve();
      }, {once:true});
      document.querySelector("#close").click();
    });
  });
  assert.equal(await page.locator("[data-mail-panel]").count(), 0);
  assert.equal(calls.length, beforeClose + 2);
  await page.goto("https://pm.test/");
  await entry.click();
  await action("Mark unread").waitFor();
  assert.equal(await panel.locator("code").textContent(),id);
  await action("Mark unread").click();
  await action("Mark read").waitFor();
  assert.deepEqual(marks().at(-1), {host:"pm.test",data:{op:"mark",viewer,id,read:false}});
  for (const fault of ["switch","extra","deny","storage","logout"]) {
    if (fault === "storage") await page.evaluate(() =>
      window.dispatchEvent(new StorageEvent("storage",{key:"id.launchpad.auth-changed"})));
    else if (fault === "logout") await page.evaluate(() => window.dispatchEvent(new Event("logout")));
    else {
      mode = fault;
      await action("Refresh").click();
    }
    await entry.waitFor({state:"detached"});
    assert.equal(await panel.count(),0);
    assert.doesNotMatch(await page.locator("body").textContent(),/private content|content\/raw-blake3-256\./);
    if (fault !== "logout") {
      mode = "allow";
      await page.reload();
      await entry.click();
      await action("Mark read").waitFor();
    }
  }
  assert.equal(marks().length,2);
  assert.deepEqual(errors,[]);
});
