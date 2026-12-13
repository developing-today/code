// Usage from pkgs/id-explorer after building the standalone file on Fleet:
// CHROME_BIN="$(command -v chromium)" node test/reach-portable.mjs --relay
// Exactly one --relay opts into live Iroh traffic. No HTTP server, account,
// WebSocket stub or browser security overrides. Never log an invitation.
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
import { resolve } from "node:path";
import { relayHosts } from "../player/club/iroh-relays.mjs";

if (process.argv.length !== 3 || process.argv[2] !== "--relay") {
  const bad = process.argv[2] === "--relay" ? process.argv[3] : process.argv[2];
  console.error(bad === undefined ? "Missing --relay" : "Unexpected argument " + bad);
  console.error("usage: node test/reach-portable.mjs --relay");
  process.exit(2);
}
const { chromium } = await import("playwright-core");
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const file = pathToFileURL(resolve("../../fleet-output/ID-Last-Rescue.html")).href;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
const players = new Map(), issues = [];
const redact = text => String(text).replace(/#meet=\S+|ar1\.[a-f0-9.]+|[a-f0-9]{32,}/gi, "[private]").slice(0, 320);
let phase = "loading the isolated file";
let connecting = false;

async function player(name, width) {
  const page = await browser.newPage({
    hasTouch: true, viewport: { width, height: 840 }, serviceWorkers: "block",
  });
  players.set(name, page);
  page.setDefaultTimeout(12000);
  await page.context().setOffline(true);
  page.on("console",msg=>{
    if(msg.type()==="error") console.error(name,redact(msg.text()));
  });
  page.on("pageerror", e => issues.push(name + " " + redact(e.message)));
  page.on("websocket", ws => {
    const u = new URL(ws.url());
    if (!(connecting && u.protocol === "wss:" && relayHosts.includes(u.hostname) && u.pathname === "/relay")) {
      issues.push(name + " unexpected WebSocket " + u.origin);
    }
  });
  page.context().on("request", request => {
    const u = new URL(request.url());
    if (["file:", "blob:", "data:"].includes(u.protocol)) return;
    if (connecting && relayHosts.includes(u.hostname) &&
        ((u.protocol === "https:" && u.pathname === "/ping") ||
         (u.protocol === "wss:" && u.pathname === "/relay"))) return;
    issues.push(name + " unexpected request " + u.origin);
  });
  // Also detect requests rejected before a network connection can be made.
  await page.addInitScript(() => {
    window.cspErrors = [];
    addEventListener("securitypolicyviolation", e => window.cspErrors.push(e.violatedDirective));
  });
  await page.goto(file+"#free");
  assert.ok(await page.locator('meta[http-equiv="Content-Security-Policy" i]').count(), "embedded CSP missing");
  await position(page, 4, 8);
  await count(page, "score", 0);
  await count(page, "nearby", 0);
  return page;
}
async function crew(page, open) {
  if (await page.locator("#crew").evaluate(el => el.open) !== open) await page.tap("#crew summary");
  assert.equal(await page.locator("#crew").evaluate(el => el.open), open);
}
async function position(page, x, y) {
  await page.waitForFunction(value => document.getElementById("position").textContent === value, x + ", " + y);
}
async function count(page, id, n) {
  await page.waitForFunction(([name, value]) => document.getElementById(name).textContent === String(value),
    [id, n], { timeout: connecting ? 50000 : 12000 });
}
async function moveTo(page, x, y) {
  await crew(page, true);
  await page.fill("#x", String(x));
  await page.fill("#y", String(y));
  await page.tap("#travel [type=submit]");
  await position(page, x, y);
  await crew(page, false);
}

try {
  const host = await player("host", 360);
  phase = "sailing and restoring an offline save";
  // Oracle: the tutorial starts four cells west of a beacon. Reaching it
  // on par earns 100 points plus a 25 point bonus, retained across reload.
  for (let x = 5; x <= 8; x++) {
    await host.tap('[data-key="d"]');
    await position(host, x, 8);
  }
  await count(host, "score", 125);
  await count(host, "visits", 1);
  await host.reload();
  await position(host, 8, 8);
  await count(host, "score", 125);
  await count(host, "visits", 1);
  await count(host, "lit", 1);
  const guest = await player("guest", 1200);
  await moveTo(host, 71, 72);
  await count(host, "lit", 0);
  assert.deepEqual(issues, []);
  console.log("Standalone Aurora Reach passed offline sailing, scoring, save reload and profile isolation");

  phase = "opening the Iroh relay";
  for (const page of players.values()) await page.context().setOffline(false);
  connecting = true;
  await crew(host, true);
  await host.tap("#host");
  await host.waitForFunction(() => document.querySelector("#link").value.length > 0 ||
    document.querySelector("#mode").textContent.includes("!"), null, { timeout: 50000 });
  const link = await host.evaluate(() => document.querySelector("#link").value);
  assert.ok(link.startsWith("https://id-launchpad.developing-today.workers.dev/try/reach/#"), "public invitation base");
  const data = new URLSearchParams(link.split("#")[1]);
  assert.equal(data.get("meet"), "71,72");
  assert.ok(/^ar1\.[0-9a-f]{32}\.[0-9a-f]{64}\.[0-3]$/.test(data.get("invite")), "private ticket format");
  phase = "joining the private voyage";
  await crew(guest, true);
  await guest.evaluate(value => { document.querySelector("#invite").value = value; }, link);
  await guest.tap("#join");
  await position(guest, 71, 72);
  for (const page of players.values()) await crew(page, false);
  await Promise.all([host, guest].map(page => count(page, "nearby", 1)));
  for (const page of players.values()) {
    await count(page, "lit", 0);
    assert.equal(new URL(page.url()).protocol, "file:");
  }

  // Two separate beacon bits. Each skipper sees the other light one
  // without moving, and both finish with the union of their charts.
  phase = "relaying a guest beacon to the host";
  await guest.tap('[data-key="d"]');
  await position(guest, 72, 72);
  await position(host, 71, 72);
  await count(guest, "lit", 1);
  await count(host, "lit", 1);
  phase = "relaying the host beacon to the guest";
  await moveTo(host, 88, 72);
  await position(guest, 72, 72);
  for (const page of players.values()) {
    await count(page, "lit", 2);
    await count(page, "nearby", 1);
    assert.deepEqual(await page.evaluate(() => window.cspErrors), []);
  }
  assert.deepEqual(issues, []);
  console.log("Standalone Aurora Reach passed live Iroh join, reciprocal visibility and two shared beacons without cloud sockets");
} catch (error) {
  console.error(phase, redact(error.message), issues);
  for (const [name, page] of players) {
    const info = await page.evaluate(() => Object.fromEntries(
      ["mode","status","message","nearby","lit","score","position"].map(id => [id, document.getElementById(id)?.textContent])
    )).catch(() => ({}));
    console.error(name, redact(JSON.stringify(info)));
  }
  process.exitCode = 1;
} finally {
  await browser.close();
}
