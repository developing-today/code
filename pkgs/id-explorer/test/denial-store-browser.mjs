// Oracle: a trusted touch in the actual escalation dialog saves a signed
// never receipt. A fresh page and a second live tab consult the same store.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const host = (await build({
  stdin: { resolveDir: process.cwd(), contents: [
    'export { createEscalation } from "./player/isolation/escalation.mjs";',
    'export { denialJournal } from "./player/isolation/denial-store.mjs";',
    'export { webEscalationPrompt } from "./player/isolation/escalation-dialog.mjs";',
    'export { verifiedLaunch, signDecision, verifyDecision } from "./player/isolation/launch.mjs";',
  ].join("\n") },
  bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].text;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const context = await browser.newContext({ viewport: { width: 400, height: 800 }, hasTouch: true });
  const errors = [];
  const origin = "https://denials.test/";
  context.on("page", page => page.on("pageerror", error => errors.push(String(error))));
  await context.route("**/*", route => {
    const url = route.request().url();
    if (url === origin) return route.fulfill({ contentType: "text/html", body:
      '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main>Paused app</main>',
      headers: { "content-security-policy": "default-src 'self'; connect-src 'none'" } });
    if (url === origin + "host.mjs") return route.fulfill({ contentType: "text/javascript", body: host });
    return route.abort();
  });
  // Ephemeral fixture signer retained by the test process across page loads.
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const wallet = {
    privateKey: await crypto.subtle.exportKey("jwk", pair.privateKey),
    publicKey: await crypto.subtle.exportKey("jwk", pair.publicKey),
  };
  async function open(page, actor = "alice", version = "a") {
    await page.goto(origin);
    await page.evaluate(async ({ wallet, actor, version }) => {
      const { createEscalation, denialJournal, webEscalationPrompt,
        verifiedLaunch, signDecision, verifyDecision } = await import("./host.mjs");
      const keys = {
        privateKey: await crypto.subtle.importKey("jwk", wallet.privateKey, "Ed25519", false, ["sign"]),
        publicKey: await crypto.subtle.importKey("jwk", wallet.publicKey, "Ed25519", false, ["verify"]),
      };
      const authority = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
      const app = "clock", publisher = "local", expires = Date.now() + 120_000;
      const scope = { op: "time.tick" };
      const record = JSON.stringify({ schema: "id.roc.admission/v1", app, publisher, expires,
        abi: "id.roc-web-wasm/v1", buildSha256: version.repeat(64), route: "first-party", approval: "1".repeat(64),
        libraries: [], priv: { askedFor: [], canAskFor: [scope], noAdditional: false } });
      const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", authority.privateKey, new TextEncoder().encode(record)));
      const signal = new AbortController().signal;
      const reports = [];
      const bind = denialJournal({ actor, signal, publicKey: keys.publicKey, report: code => reports.push(code) });
      const show = webEscalationPrompt(document.querySelector("main"));
      let prompted = 0, interactive = false;
      const gate = await createEscalation({ record, signature }, {
        actor, session: crypto.randomUUID(), signal, authority: authority.publicKey,
        keys, signDecision, verifyDecision, verifiedLaunch, status: () => "active", grants: new Set(["time.tick"]),
        pause: () => () => {},
        ...bind({
          publisher, app, appKey: version.repeat(64), retain: item => item.id,
          prompt(model, signal) { prompted++; return interactive ? show(model, signal) : [{ action: "once" }]; },
        }),
      });
      window.begin = touch => {
        interactive = touch;
        window.result = gate.request({ id: "request", cap: "permission.request",
          args: { scope, reason: "private guest reason", context: "private context", expires, maxUses: 1 } })
          .then(({ status }) => ({ status, prompted, reports }));
      };
    }, { wallet, actor, version });
  }
  const page = await context.newPage(), tab = await context.newPage();
  await open(tab);
  await open(page);
  await page.bringToFront();
  const ask = async (target, touch = false) => target.evaluate(touch => window.begin(touch), touch);
  const result = target => target.evaluate(() => window.result);
  await ask(page, true);
  const modal = page.getByRole("dialog", { name: "App permissions" });
  await modal.locator("select").selectOption("never");
  await modal.getByRole("button", { name: "Apply choices" }).tap();
  assert.deepEqual(await result(page), { status: "deny", prompted: 1, reports: [] });

  const blocked = { status: "deny", prompted: 0, reports: [] };
  await ask(tab);
  assert.deepEqual(await result(tab), blocked);
  await open(page, "alice", "b");
  await ask(page);
  assert.deepEqual(await result(page), blocked);
  assert.equal(await modal.count(), 0);
  await open(tab, "bob");
  await ask(tab);
  assert.deepEqual(await result(tab), { status: "grant", prompted: 1, reports: [] });

  // Inspect and then corrupt the private fixture. A damaged row cannot
  // reopen the prompt, authorize a request or surface the guest's text.
  const evidence = await page.evaluate(() => new Promise((resolve, reject) => {
    const opening = indexedDB.open("id.host.escalation-denials", 1);
    opening.onerror = () => reject(opening.error);
    opening.onsuccess = () => {
      const db = opening.result;
      const tx = db.transaction("receipts", "readwrite");
      const rows = tx.objectStore("receipts");
      const count = rows.count();
      const first = rows.openCursor();
      let raw;
      first.onsuccess = () => {
        const cursor = first.result;
        const item = cursor.value;
        raw = new TextDecoder().decode(item.bytes);
        item.bytes[0] ^= 1;
        cursor.update(item);
      };
      tx.onabort = () => reject(tx.error);
      tx.oncomplete = () => resolve({ count: count.result, raw });
      db.close();
    };
  }));
  assert.equal(evidence.count, 1);
  assert.doesNotMatch(evidence.raw, /private guest reason|private context/);
  assert.equal(JSON.parse(JSON.parse(evidence.raw).record).decision, "never");
  await open(page);
  await ask(page);
  assert.deepEqual(await result(page), { ...blocked, reports: ["denial-unavailable"] });
  assert.deepEqual(errors, []);
  console.log("PASS trusted permanent denial, IndexedDB reload, concurrent tab, rotation, wallet isolation and corruption");
} finally { await browser.close(); }
