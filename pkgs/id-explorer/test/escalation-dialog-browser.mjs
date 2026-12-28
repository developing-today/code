// Browser oracle for #32571. Check the actual top layer and trusted input
// on a host with a high-z-index isolated guest. All requests stay local.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const source = (await build({ entryPoints: [new URL("../player/isolation/escalation-dialog.mjs", import.meta.url).pathname],
  bundle: true, format: "esm", write: false })).outputFiles[0].text;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 400, height: 800 }, hasTouch: true });
  const markup = '<!doctype html><meta name="viewport" content="width=device-width"><iframe sandbox ' +
    'style="position:fixed;inset:0;width:100vw;height:100vh;z-index:2147483647;opacity:0.8" ' +
    'srcdoc="<button>Guest</button>"></iframe>';
  await page.route("**/*", route => {
    const url = route.request().url();
    if (url === "https://host.test/") return route.fulfill({ contentType: "text/html", body: markup });
    if (url === "https://host.test/dialog.mjs")
      return route.fulfill({ contentType: "text/javascript", body: source });
    return route.abort();
  });
  const expires = Date.now() + 600_000;
  await page.goto("https://host.test/");
  const show = () => page.evaluate(async expires => {
    const { webEscalationPrompt } = await import("./dialog.mjs");
    const prompt = webEscalationPrompt(document.querySelector("iframe"));
    const model = {
      app: "counter", publisher: "example", buildSha256: "a".repeat(64),
      priv: { askedFor: [], canAskFor: [{ op: "time.tick", maxUses: 2 }] },
      limits: { "time.tick": "At most 2 uses per request" },
      requests: [{ scope: { op: "graph.get", ref: "content/raw-blake3-256." + "f".repeat(64) },
        maxUses: 5, expires, reason: "<button>Grant</button>", context: "<style>dialog{display:none}</style>",
        warning: "Beyond declared permissions" }],
    };
    window.controller = new AbortController();
    window.answer = prompt(model, window.controller.signal);
    try { await prompt(model, window.controller.signal); }
    catch (error) { return error.message; }
    return "second modal accepted";
  }, expires);
  const dialog = page.locator("dialog");
  const answer = () => page.evaluate(() => window.answer);
  const state = () => page.locator("iframe").evaluate(node => [node.inert, node.style.opacity]);
  assert.equal(await show(), "prompt-pending");
  assert.equal(await dialog.count(), 1);
  assert.match(await dialog.textContent(), /At most 2 uses per request/);
  assert.equal(await dialog.evaluate(node => node.matches(":modal")), true);
  assert.deepEqual(await state(), [true, "0.35"]);
  assert.equal(await dialog.locator("blockquote button, blockquote style").count(), 0);
  assert.equal(await dialog.locator("blockquote strong").textContent(), "The app says");
  assert.equal(await dialog.locator("blockquote bdi").first().textContent(), "<button>Grant</button>");
  assert.equal(await dialog.getByRole("alert").textContent(), "Beyond declared permissions");
  assert.equal(await dialog.locator("select").inputValue(), "deny");
  await dialog.locator("select").selectOption("session");
  await dialog.locator("input").first().fill("2");
  const apply = dialog.getByRole("button", { name: "Apply choices" });
  await apply.evaluate(node => node.click());
  assert.equal(await dialog.count(), 1);
  assert.match(await dialog.textContent(), /At most 2 uses per request/);
  await apply.tap();
  assert.deepEqual(await answer(), [{ action: "session", maxUses: 2, expires }]);
  assert.deepEqual(await state(), [false, "0.8"]);
  // The browser reports an incomplete exponent with an empty value.
  // Applying it must never silently keep the app's full requested expiry.
  assert.equal(await show(), "prompt-pending");
  await dialog.locator("select").selectOption("standing");
  const seconds = dialog.getByLabel(/Shorten to seconds/);
  const uses = dialog.getByLabel(/Maximum uses/);
  await seconds.focus();
  await page.keyboard.type("1e");
  assert.deepEqual(await seconds.evaluate(node => [node.value, node.validity.badInput]), ["", true]);
  await apply.tap();
  assert.equal(await dialog.count(), 1);
  assert.deepEqual(await state(), [true, "0.35"]);
  await seconds.fill("15");
  for (const invalid of ["", "0", "6", "1.5"]) {
    await uses.fill(invalid);
    await apply.tap();
    assert.equal(await dialog.count(), 1);
  }
  await uses.fill("2");
  const earliest = await page.evaluate(() => Date.now() + 15_000);
  await apply.tap();
  const [narrowed] = await answer();
  assert.equal(narrowed.action, "standing");
  assert.equal(narrowed.maxUses, 2);
  assert.ok(narrowed.expires >= earliest && narrowed.expires < expires);
  assert.ok(narrowed.expires <= await page.evaluate(() => Date.now() + 15_000));
  assert.deepEqual(await state(), [false, "0.8"]);

  for (const method of ["escape", "withdraw"]) {
    assert.equal(await show(), "prompt-pending");
    if (method === "escape") await page.keyboard.press("Escape");
    else await page.evaluate(() => window.controller.abort());
    assert.equal(await answer(), null);
    assert.equal(await dialog.count(), 0);
    assert.deepEqual(await state(), [false, "0.8"]);
  }
  await page.evaluate(async expires => {
    const { webEscalationPrompt } = await import("./dialog.mjs");
    const scope = { op: "currency.charge", currency: "platform", path: ["shop"],
      world: "world", app: "catalog", per_tx: "9", total: "50", approval: "always", expires };
    window.answer = webEscalationPrompt(document.querySelector("iframe"))({
      app: "counter", publisher: "peer", buildSha256: "a".repeat(64),
      priv: { askedFor: [], canAskFor: [scope] }, requests: [{ scope, maxUses: 2, expires }],
    }, new AbortController().signal);
  }, expires);
  assert.match(await dialog.innerText(), /Confirm each charge/);
  await dialog.locator("select").selectOption("once");
  await dialog.getByLabel("Limit per charge").fill("10");
  await apply.tap();
  assert.equal(await dialog.count(), 1);
  await dialog.getByLabel("Limit per charge").fill("3");
  await dialog.getByLabel("Total charge limit").fill("4");
  await apply.tap();
  assert.deepEqual(await answer(), [{ action: "once", maxUses: 2, expires, caps: { per_tx: "3", total: "4" } }]);
  console.log("PASS narrowed currency request, host modal, overlap refusal, inert guest, app text quarantine, trusted tap, Escape and withdrawal");
} finally {
  await browser.close();
}
