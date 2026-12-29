// Oracle: a trusted touch decides, synthetic clicks and overlapping prompts cannot.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const source = (await build({ entryPoints: [new URL("../player/isolation/launch-dialog.mjs", import.meta.url).pathname],
  bundle: true, format: "esm", write: false })).outputFiles[0].text;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 400, height: 800 }, hasTouch: true });
  const removed = "content/raw-blake3-256." + "b".repeat(64);
  const retained = "content/raw-blake3-256." + "c".repeat(64);
  await page.route("**/*", route => {
    switch (route.request().url()) {
      case "https://host.test/":
        return route.fulfill({ contentType: "text/html", body:
          '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main style="filter:opacity(0.8)"><button>Guest surface</button></main>' });
      case "https://host.test/launch-dialog.mjs":
        return route.fulfill({ contentType: "text/javascript", body: source });
      default: return route.abort();
    }
  });
  await page.goto("https://host.test/");
  const show = () => page.evaluate(async ({ removed, retained }) => {
    const { launchDialog } = await import("./launch-dialog.mjs");
    const display = launchDialog(document.querySelector("main"));
    window.overlap = () => display({}, new AbortController().signal).catch(error => error.message);
    window.controller = new AbortController();
    window.answer = display({
      app: "list", publisher: "peer", buildSha256: "a".repeat(64), reason: "changed",
      walletLifetime: true, recipient: { app: removed, world: retained, path: ["album", "review"] },
      windowMs: 30 * 86_400_000, added: ["time.tick"], removed: [removed], retained: [retained],
      limits: { "time.tick": "At most 2 uses per run" },
      uses: { "time.tick": { max: 2, value: 2 } },
      previousLimits: { [removed]: "Namespace library, path albums/**" },
      noAdditional: true, laterCount: 0, libraries: ["priv@" + "e".repeat(64)],
      explanation: "<img src=x onerror=alert(1)>\u202EAllow all",
    }, window.controller.signal);
  }, { removed, retained });
  const answer = () => page.evaluate(() => window.answer);
  const surface = page.locator("main");
  const dialog = page.locator("dialog");
  const restored = async () => {
    assert.equal(await dialog.count(), 0);
    assert.equal(await surface.evaluate(node => node.inert), false);
    assert.equal(await surface.evaluate(node => node.style.filter), "opacity(0.8)");
  };
  await show();
  assert.equal(await page.evaluate(() => window.overlap()), "prompt-pending");
  assert.equal(await dialog.evaluate(node => node.matches(":modal")), true);
  assert.equal(await surface.evaluate(node => node.inert), true);
  assert.equal(await surface.evaluate(node => node.style.filter), "brightness(55%)");
  assert.equal(await dialog.locator("img").count(), 0);
  assert.equal(await dialog.locator("aside strong").textContent(), "Explanation from the app");
  assert.equal(await dialog.locator("aside bdi").textContent(), "<img src=x onerror=alert(1)> Allow all");
  assert.equal(await dialog.locator("h2").textContent(), "Permissions changed");
  assert.match(await dialog.innerText(), /Pinned privileged libraries/);
  assert.ok((await dialog.innerText()).includes("App identity " + removed));
  assert.ok((await dialog.innerText()).includes("World " + retained + " · Path /album/review"));
  assert.ok((await dialog.innerText()).includes(removed));
  assert.match(await dialog.innerText(), /At most 2 uses per run/);
  assert.match(await dialog.innerText(), /Namespace library, path albums/);
  const toggles = dialog.locator('input[type="checkbox"]');
  assert.equal(await toggles.count(), 2);
  assert.equal(await toggles.first().isChecked(), false);
  assert.equal(await toggles.last().isChecked(), true);
  assert.equal(await dialog.locator("select").inputValue(), "default");
  await toggles.first().tap();
  await dialog.locator("select").selectOption("once");
  await dialog.evaluate(node => {
    for (const action of node.querySelectorAll("button")) action.click();
    node.dispatchEvent(new Event("cancel"));
  });
  assert.equal(await dialog.evaluate(node => node.matches(":modal")), true);
  const cap = dialog.getByRole("spinbutton");
  assert.equal(await cap.inputValue(), "2");
  await cap.fill("3");
  await dialog.getByRole("button", { name: "Open with selected access" }).tap();
  assert.equal(await dialog.count(), 1);
  await cap.fill("1");
  await dialog.getByRole("button", { name: "Open with selected access" }).tap();
  assert.deepEqual(await answer(), { selected: ["time.tick", retained], uses: { "time.tick": 1 }, duration: "once" });
  await restored();
  await show();
  assert.equal(await dialog.locator("select").inputValue(), "default");
  await dialog.locator("select").selectOption({ label: "Until I revoke on this wallet" });
  await dialog.getByRole("button", { name: "Open with selected access" }).tap();
  assert.deepEqual(await answer(), { selected: [retained], duration: "wallet-until-revoked" });
  await restored();
  await show();
  await dialog.getByRole("button", { name: "Open without access" }).tap();
  assert.equal(await answer(), null);
  await restored();
  await show();
  await page.keyboard.press("Escape");
  assert.equal(await answer(), null);
  await restored();
  await show();
  await page.evaluate(() => window.controller.abort());
  assert.equal(await answer(), null);
  await restored();
  for (const blocked of [true, false]) {
    await page.evaluate(async ({ blocked, retained }) => {
      const { launchDialog } = await import("./launch-dialog.mjs");
      window.answer = launchDialog(document.querySelector("main"))({
        app: "list", publisher: "peer", buildSha256: "d".repeat(64), reason: "changed",
        windowMs: 30 * 86_400_000, added: [], removed: [], retained: ["time.tick"],
        noAdditional: blocked, laterCount: blocked ? 0 : 1, libraries: [],
        laterChanges: { added: [retained], removed: [retained], restrictionChanged: true },
        previousLimits: { [retained]: "At most 2 uses per run" },
        limits: { [retained]: "At most 3 uses per run" },
      }, new AbortController().signal);
    }, { blocked, retained });
    assert.equal(await dialog.locator('option[value="wallet-until-revoked"]').count(), 0);
    const text = await dialog.innerText();
    assert.match(text, /These changes do not grant access/);
    assert.match(text, blocked ? /can no longer ask/ : /can now ask/);
    assert.ok(text.includes("No longer declared for later · Read public graph object " + retained + " · At most 2 uses"));
    assert.ok(text.includes("Newly declared for later · Read public graph object " + retained + " · At most 3 uses"));
    assert.equal(await toggles.count(), 1);
    assert.equal(await dialog.locator("input").count(), 1);
    await dialog.getByRole("button", { name: "Open with selected access" }).tap();
    assert.deepEqual(await answer(), { selected: ["time.tick"], duration: "default" });
    await restored();
  }
  await page.evaluate(async () => {
    const { launchDialog } = await import("./launch-dialog.mjs");
    const charge = "currency.charge/platform", read = "currency.balance.read/platform";
    window.answer = launchDialog(document.querySelector("main"))({
      app: "store", publisher: "peer", buildSha256: "b".repeat(64), reason: "first",
      windowMs: 30 * 86_400_000, added: [charge, read], removed: [], retained: [],
      limits: { [charge]: "Minor units • 9 per charge • 50 in total", [read]: "Balance only. Cannot spend." },
      charges: { [charge]: { currency: "platform", per_tx: "9", total: "50" } },
      noAdditional: true, laterCount: 0, libraries: ["id.currency@" + "c".repeat(64)],
    }, new AbortController().signal);
  });
  assert.match(await dialog.innerText(), /Allow charges in platform/);
  assert.match(await dialog.innerText(), /Read your balance in platform/);
  assert.equal(await toggles.first().isChecked(), false);
  assert.equal(await toggles.last().isChecked(), false);
  await toggles.first().tap();
  const each = dialog.getByLabel("Per charge limit for platform");
  const total = dialog.getByLabel("Total limit for platform");
  const apply = dialog.getByRole("button", { name: "Open with selected access" });
  for (const [per, all] of [["10", "50"], ["4", "51"], ["4", "2"], ["0", "5"], ["4.9", "5"]]) {
    await each.fill(per);
    await total.fill(all);
    await apply.tap();
    assert.equal(await dialog.count(), 1);
  }
  await each.fill("4");
  await total.fill("5");
  await apply.tap();
  assert.deepEqual(await answer(), { selected: ["currency.charge/platform"],
    uses: { "currency.charge/platform": { per_tx: "4", total: "5" } }, duration: "default" });
  await restored();
  console.log("PASS currency limits, host modal, inert surface, text quarantine, touch selection, cancel and withdrawal");
} finally {
  await browser.close();
}
