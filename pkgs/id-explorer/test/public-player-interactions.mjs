// Read-only published browser surface. Fresh anonymous contexts, service
// workers blocked, GET-only same origin, interaction state stays local.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
const origin = "https://id-launchpad.developing-today.workers.dev";
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
export function parseArgs(args) {
  assert.ok(args.length === 2 && args[0] === "--expected-sha" && /^[a-f0-9]{40}$/.test(args[1]), "Use --expected-sha <full SHA>");
  return args[1];
}
export function allowed(method, url) {
  return method === "GET" && new URL(url).origin === origin;
}
async function main(version) {
  const get = async path => {
    const response = await fetch(origin + path, { method: "GET", credentials: "omit", cache: "no-store", redirect: "error", signal: AbortSignal.timeout(20_000) });
    assert.equal(response.status, 200, path);
    return response;
  };
  const exact = async () => assert.equal((await (await get("/version")).json()).version, version, "publication revision changed");
  await exact();
  const catalog = await (await get("/try/player/catalog.json")).json();
  const { chromium } = await import(process.env.PLAYWRIGHT_CORE || "playwright-core");
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  const receipts = [];
  try {
    for (const id of ["url-codec", "crest-tricks", "calc-basic"]) {
      const entries = catalog.filter(row => row.id === id);
      assert.equal(entries.length, 1);
      const entry = entries[0];
      assert.equal(entry.sourceCommit, version, id);
      assert.match(entry.wasmSha256, /^[a-f0-9]{64}$/);
      const wasmUrl = origin + "/try/player/apps/" + id + "-web.wasm";
      for (const width of [390, 1280]) {
        const context = await browser.newContext({ viewport: { width, height: 844 }, hasTouch: width === 390, serviceWorkers: "block" });
        const denied = [], errors = [];
        try {
          await context.route("**/*", async route => {
            const request = route.request();
            if (!allowed(request.method(), request.url())) {
              denied.push({ method: request.method(), path: new URL(request.url()).pathname });
              return route.abort();
            }
            return route.continue();
          });
          const page = await context.newPage();
          page.setDefaultTimeout(15_000);
          page.on("pageerror", error => errors.push(error.message));
          const loaded = page.waitForResponse(response => response.url() === wasmUrl);
          await page.goto(origin + "/try/player/?app=" + id + "&seed=0", { waitUntil: "domcontentloaded" });
          await page.waitForSelector('body[data-state="ready"] #surface');
          const wasm = await loaded;
          assert.equal(wasm.status(), 200);
          assert.equal(sha(await wasm.body()), entry.wasmSha256, id + " served module");
          const surface = page.locator("#surface");
          const records = async () => JSON.parse(await page.textContent("#records"));
          assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), id + " viewport overflow");
          if (id === "url-codec") {
            const form = page.locator('.tool-form[data-tool-id="url-codec"] form');
            await form.getByLabel("Text", { exact: true }).fill("Synthetic QA & test?");
            await form.getByRole("button", { name: "Encode or decode", exact: true }).click();
            await surface.getByText(/Synthetic%20QA%20%26%20test%3F/).first().waitFor();
          } else if (id === "calc-basic") {
            const panel = page.locator('.tool-form[data-tool-id="calc-basic"]');
            const form = panel.locator("form");
            const round = panel.getByRole("group", { name: "Actions", exact: true }).getByRole("button", { name: "Round", exact: true });
            if (width === 390) await round.tap(); else await round.click();
            assert.equal(await round.getAttribute("aria-pressed"), "true", "Round action selected");
            // A wrapped select's label text can include its option text.
            // Bind each control through its exact visible label span and
            // check the explicit HTML label association instead.
            const field = async (name, tag) => {
              const label = form.locator("label").filter({ has: page.getByText(name, { exact: true }) });
              assert.equal(await label.count(), 1, name);
              const input = label.locator(tag);
              assert.equal(await label.getAttribute("for"), await input.getAttribute("id"), name + " label association");
              return input;
            };
            const precision = await field("Decimal places", "select");
            const rounding = await field("Rounding mode", "select");
            const expression = await field("Expression", "input");
            await precision.selectOption("2");
            await rounding.selectOption("half-up");
            await expression.fill("9.995");
            const submit = form.locator('button[type="submit"]');
            if (width === 390) await submit.tap(); else await submit.click();
            assert.equal((await records()).ans, "10");
            assert.equal((await records()).tape.at(-1).result, "10.00");
            await rounding.selectOption("half-even");
            await expression.fill("1.005");
            if (width === 390) await submit.tap(); else await submit.click();
            assert.equal((await records()).ans, "1");
            assert.equal((await records()).tape.at(-1).result, "1.00");
            assert.match(await surface.textContent(), /Display: 1\.00/);
          } else {
            const button = name => page.locator("#keys").getByRole("button", { name, exact: true });
            assert.ok(await button("Next").isDisabled());
            if (width === 390) { await button("Right").tap(); await button("Play").tap(); }
            else { await button("Right").click(); await button("Play").click(); }
            assert.equal((await records()).turn, 1);
          }
          const after = await records();
          const reloaded = page.waitForResponse(response => response.url() === wasmUrl);
          await page.reload({ waitUntil: "domcontentloaded" });
          await page.waitForSelector('body[data-state="ready"] #surface');
          assert.equal(sha(await (await reloaded).body()), entry.wasmSha256, id + " reload module");
          assert.deepEqual(await records(), after, id + " local state readback");
          if (id === "calc-basic")
            assert.match(await surface.textContent(), /Display: 1\.00/, "rounded display survives browser reload");
          assert.deepEqual(errors, [], id + " page errors");
          await exact();
          receipts.push({ id, version, width, surface: "published-browser-local", wasmSha256: entry.wasmSha256, localReload: true, blockedRequests: denied });
        } finally { await context.close(); }
      }
    }
  } finally { await browser.close(); }
  for (const receipt of receipts) console.log(JSON.stringify(receipt));
  console.log("PUBLIC_PLAYER_INTERACTIONS_OK", receipts.length);
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main(parseArgs(process.argv.slice(2)));
