// Fleet-only stdin/stdout fixture invoked by the signed Rust membership
// test. No CLI arguments. No listener, service, key handoff or public URL.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

if (process.argv.length !== 2 || !process.env.ID_GRAPH_GROUP_BROWSER) {
  console.error("Use the signed group document test with ID_GRAPH_GROUP_BROWSER=1.");
  process.exit(2);
}

const require = createRequire(new URL("../../../id-explorer/package.json", import.meta.url));
const { build } = require("esbuild");
const { chromium } = require("playwright-core");
const script = (await build({
  stdin: { contents: `
    import { openPrivateGroupEditor, graphDocumentId, savedPM } from "./src/collab-graph";
    import { descriptor, digest } from "../../id-explorer/graph/pack.mjs";
    window.mount = async ({ opening, descriptor: d, author, writable, roster }) => {
      const active = new AbortController();
      const pm = { type: "doc", content: [{ type: "paragraph" }] };
      const bytes = savedPM(pm);
      const snapshot = digest(bytes);
      const saved = { descriptor: d, newVersion: snapshot.slice(-64), snapshot: {
        schema: "id.collab.snapshot/v1", doc: opening.doc, classification: "private", head: d.origin,
        parents: [], through: null, snapshot, bytes: bytes.length, manifest: null,
      } };
      const target = { doc: opening.doc, session: opening.session, host: opening.host,
        head: opening.initialHead, roster, writable };
      let delivery;
      const host = {
        enabled: true, signal: active.signal, author, build: d.editor.build, descriptor, digest,
        async join() { return target; },
        async initial() { return { saved, pm }; },
        async verifySnapshot(record, actual) {
          return record.snapshot.doc === opening.doc && digest(actual) === snapshot;
        },
        async send(frame) { return window.transmit([...frame]); },
        async receive() {
          if (!delivery) throw Error("missing delivery");
          const item = delivery;
          delivery = undefined;
          return item;
        },
      };
      let blocked = false;
      try { graphDocumentId(d, host); } catch { blocked = true; }
      if (!blocked) throw Error("plaintext path accepted a private group");
      const editor = await openPrivateGroupEditor(document.querySelector("main"), opening, host);
      window.propose = () => editor.flush();
      window.withdraw = () => active.abort();
      window.apply = async ({ batch, frame, own }) => {
        if (!own) {
          delivery = { batch, frame: Uint8Array.from(frame) };
          await editor.receive();
        }
        target.head = batch.operation;
      };
      window.change = async update => {
        Object.assign(target, update);
        return editor.refresh();
      };
    };
  `, resolveDir: fileURLToPath(new URL("../", import.meta.url)) },
  bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].contents;

const input = createInterface({ input: process.stdin })[Symbol.asyncIterator]();
const send = value => process.stdout.write(JSON.stringify(value) + "\n");
const take = async action => {
  const item = JSON.parse((await input.next()).value);
  assert.equal(item.action, action);
  return item;
};
const origin = "https://group.invalid";
const browser = await chromium.launch();
const pages = [];
let unexpected = 0;

async function mount(request, index) {
  const page = await browser.newPage();
  page.setDefaultTimeout(15000);
  page.on("pageerror", () => ++unexpected);
  await page.route("**/*", route => {
    const url = route.request().url();
    if (url === origin + "/") return route.fulfill({ contentType: "text/html",
      body: '<!doctype html><main></main><script type="module" src="/editor.mjs"></script>' });
    if (url === origin + "/editor.mjs") return route.fulfill({ contentType: "text/javascript", body: Buffer.from(script) });
    ++unexpected;
    return route.abort();
  });
  let pending;
  await page.exposeBinding("transmit", async ({ frame }, data) => {
    assert.equal(frame.url(), origin + "/");
    assert.ok(pending);
    const { version } = pending;
    pending = undefined;
    send({ version, frame: data });
    const response = await take("confirmed");
    assert.deepEqual(response.frame, data);
    assert.equal(response.batch.author, request.authors[index]);
    assert.equal(response.batch.baseVersion, version);
    assert.equal(response.batch.steps, 1);
    page.receipt = response;
    return response.batch;
  });
  await page.goto(origin + "/");
  await page.evaluate(config => window.mount(config), { opening: request.opening, descriptor: request.descriptor,
    author: request.authors[index], writable: request.writers[index], roster: request.roster });
  const pm = page.locator(".ProseMirror");
  page.edit = async (version, text) => {
    assert.ok(await pm.isEditable());
    await pm.click();
    await page.keyboard.press("End");
    await page.keyboard.insertText(text);
    pending = { version };
    await page.evaluate(() => window.propose());
    assert.equal(pending, undefined);
    return page.receipt;
  };
  page.checkReadOnly = async () => {
    await page.getByRole("status").filter({ hasText: "Read only" }).waitFor();
    assert.equal(await pm.evaluate(node => node.isContentEditable), false);
    const before = await pm.innerText();
    await pm.click();
    await page.keyboard.insertText("read-only edit");
    assert.equal(await pm.innerText(), before);
    assert.equal(await page.evaluate(() => window.propose()), null);
  };
  pages.push(page);
}

async function confirm(sender, recipients, version, text) {
  const { batch, frame } = await sender.edit(version, text);
  for (const page of [sender, ...recipients]) {
    await page.evaluate(value => window.apply(value), { batch, frame, own: page === sender });
    assert.ok((await page.locator(".ProseMirror").innerText()).includes(text));
  }
  send({ accepted: true });
}

try {
  const request = await take("open");
  for (let i = 0; i < 3; i++) await mount(request, i);
  const [owner, member, guest] = pages;
  await guest.checkReadOnly();
  await confirm(member, [owner, guest], 0, "private member edit");
  const { roster, writable } = await take("demoted");
  assert.equal(await member.evaluate(update => window.change(update), { roster, writable }), false);
  await member.checkReadOnly();
  send({ accepted: true });
  const next = await take("removed");
  await member.evaluate(() => window.withdraw());
  assert.equal(await member.locator("main").innerText(), "");
  for (const page of [owner, guest]) {
    await page.evaluate(roster => window.change({ roster }), next.roster);
  }
  await guest.checkReadOnly();
  await confirm(owner, [guest], 1, "post-removal edit");
  assert.equal(await member.locator("main").innerText(), "");
  assert.equal(await owner.locator(".ProseMirror").innerText(), await guest.locator(".ProseMirror").innerText());
  assert.equal(unexpected, 0);
  console.error("Private group Chromium passed: three contexts, signed roles, two edits, removal, rekey and read-only grant.");
} finally {
  await browser.close();
  process.stdin.destroy();
}
