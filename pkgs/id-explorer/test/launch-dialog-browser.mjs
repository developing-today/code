// Oracle: a trusted touch decides, synthetic clicks and overlapping prompts cannot.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const source = await readFile(new URL("../player/isolation/launch-dialog.mjs", import.meta.url), "utf8");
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
  console.log("PASS host modal, inert surface, text quarantine, touch selection, cancel and withdrawal");
} finally {
  await browser.close();
}
