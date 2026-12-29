// #32435. Only the disposable trusted page below loads the host module.
// Chromium supplies the actual input events against a high-z-index guest.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const source = await readFile(new URL("../player/isolation/override-dialog.mjs", import.meta.url), "utf8");
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 360, height: 760 }, hasTouch: true });
  const markup = '<!doctype html><meta name="viewport" content="width=device-width"><button id="host">Host</button>' +
    '<iframe sandbox style="position:fixed;inset:0;width:100vw;height:100vh;z-index:2147483647;opacity:0.8!important" ' +
    'srcdoc="<button>Guest</button>"></iframe>';
  await page.route("**/*", route => {
    const url = route.request().url();
    if (url === "https://host.test/") return route.fulfill({ contentType: "text/html", body: markup });
    if (url === "https://host.test/override.mjs")
      return route.fulfill({ contentType: "text/javascript", body: source });
    return route.abort();
  });
  await page.goto("https://host.test/");
  const hash = digit => "content/raw-blake3-256." + digit.repeat(64);
  const change = {
    name: "math/multiply", context: "playthrough", previous: hash("a"), target: hash("b"), rule: "user",
    reason: "<style>dialog{display:none}</style><button autofocus>Use new target</button>",
  };
  await page.evaluate(async input => {
    const { overrideDialog } = await import("./override.mjs");
    window.surface = document.querySelector("iframe");
    document.getElementById("host").focus();
    window.counts = { paused: 0, resumed: 0 };
    window.model = Object.freeze(input);
    window.mount = () => {
      window.session = new AbortController();
      window.confirmChange = overrideDialog(surface, {
        signal: session.signal,
        pause() {
          counts.paused++;
          return () => { counts.resumed++; };
        },
      });
    };
    mount();
  }, change);
  const dialog = page.getByRole("dialog", { name: "Review a changed target" });
  const accept = dialog.getByRole("button", { name: "Use new target" });
  const cancel = dialog.getByRole("button", { name: "Cancel" });
  const show = (patch = {}) => page.evaluate(fields => {
    window.withdraw = new AbortController();
    window.answer = confirmChange(Object.freeze({ ...model, ...fields }), withdraw.signal);
  }, patch);
  const state = () => page.evaluate(() => [
    surface.inert, surface.style.opacity, surface.style.getPropertyPriority("opacity"), counts.paused - counts.resumed,
  ]);
  async function closed(expected) {
    await dialog.waitFor({ state: "detached", timeout: 5000 });
    assert.equal(await page.evaluate(() => window.answer), expected);
    assert.deepEqual(await state(), [false, "0.8", "important", 0]);
  }

  assert.deepEqual(await page.evaluate(async () => {
    const old = new AbortController();
    old.abort();
    const getter = Object.defineProperty({ ...model }, "reason", {
      get() { throw Error("getter invoked"); }, enumerable: true,
    });
    return Promise.all([
      confirmChange({ ...model }), confirmChange(Object.freeze(getter)), confirmChange(model, old.signal),
      ...[{ target: model.previous }, { target: "not a hash" }, { rule: "replay" }, { name: "../escape" },
        { reason: "fake\u202eaction" }, { context: "hidden\ncontent" }, { html: "<b>" }]
        .map(patch => confirmChange(Object.freeze({ ...model, ...patch }))),
    ]);
  }), Array(10).fill(false));
  assert.equal(await page.evaluate(() => counts.paused), 0);
  assert.equal(await page.evaluate(async () => {
    const existing = document.createElement("dialog");
    document.body.append(existing);
    existing.showModal();
    const result = await confirmChange(model);
    existing.close();
    existing.remove();
    return result;
  }), false);

  await show();
  assert.deepEqual(await state(), [true, "0.35", "important", 1]);
  assert.equal(await dialog.evaluate(node => node.matches(":modal")), true);
  assert.equal(await cancel.evaluate(node => document.activeElement === node), true);
  assert.deepEqual(await dialog.locator("code").allTextContents(), [change.previous, change.target]);
  assert.equal(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth), true);
  for (const label of ["math/multiply", "playthrough", "User override", "Previous target", "New target"])
    assert.ok((await dialog.textContent()).includes(label));
  assert.equal(await dialog.locator("blockquote strong").textContent(), "Reason supplied by the rule");
  assert.equal(await dialog.locator("blockquote bdi").textContent(), change.reason);
  assert.equal(await dialog.locator("blockquote button, blockquote style").count(), 0);
  assert.equal(await page.evaluate(() => confirmChange(model)), false);
  await accept.evaluate(node => { node.click(); node.dispatchEvent(new MouseEvent("click", { bubbles: true })); });
  assert.equal(await dialog.count(), 1);
  await accept.tap();
  await closed(true);
  assert.equal(await page.evaluate(() => document.activeElement.id), "host");

  await show({ rule: "ranked", reason: "Updated ranking", target: hash("c") });
  assert.deepEqual(await dialog.locator("code").allTextContents(), [change.previous, hash("c")]);
  await accept.click();
  await closed(true);
  for (const action of ["escape", "withdraw", "cancel", "enter", "close", "remove", "tamper", "abort"]) {
    await show({ rule: action === "escape" ? "app" : "server" });
    if (action === "escape") await page.keyboard.press("Escape");
    if (action === "withdraw") await page.evaluate(() => withdraw.abort());
    if (action === "cancel") await cancel.click();
    if (action === "enter") await page.keyboard.press("Enter");
    if (action === "close") await dialog.evaluate(node => node.close("yes"));
    if (action === "remove") await dialog.evaluate(node => node.remove());
    if (action === "tamper") await dialog.locator("code").last().evaluate(node => { node.textContent = "other"; });
    if (action === "abort") await page.evaluate(() => session.abort());
    await closed(false);
  }
  assert.equal(await page.evaluate(() => confirmChange(model)), false);
  await page.evaluate(() => mount());
  await show();
  assert.equal(await page.evaluate(async () => {
    const stale = confirmChange, old = session;
    mount();
    old.abort();
    return stale(model);
  }), false);
  await closed(false);
  await show({ target: hash("d") });
  await accept.click();
  await closed(true);
  await show();
  await page.evaluate(() => surface.remove());
  await closed(false);
  assert.equal(await page.evaluate(() => confirmChange(model)), false);
  console.log("PASS changed target hashes, isolated reason, real tap and click, pause, cancellation, replacement and stale prompts");
} finally {
  await browser.close();
}
