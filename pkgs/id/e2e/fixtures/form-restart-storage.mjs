// Browser-only boundary: no receiving host and no acknowledgement are simulated.
// Run with an actual compiled world-form.ts module and Playwright.
// Pass chromium (default) or webkit as the optional second CLI argument.
// Both use a fresh temporary profile and reopen it in a second process.
import assert from "node:assert/strict";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, webkit } from "@playwright/test";

const bundlePath = process.argv[2];
assert.ok(bundlePath, "pass the compiled world-form module");
const engine = process.argv[3] ?? "chromium";
assert.ok(engine === "chromium" || engine === "webkit", "browser must be chromium or webkit");
const browser = engine === "webkit" ? webkit : chromium;
const bundle = await readFile(bundlePath);
const pageHtml = `<!doctype html><html lang="en"><meta charset="utf-8"><title>Local form fixture</title>
<main></main>
<script type="module">
  import { createFormPresenter } from "/presenter.mjs";
  const revision = Number(new URLSearchParams(location.search).get("revision"));
  const token = new URLSearchParams(location.search).get("token");
  const sent = [];
  const presenter = createFormPresenter(document.querySelector("main"), {
    send(frame) {
      sent.push(frame);
      return true; // locally transported, intentionally never acknowledged
    },
  });
  const shown = presenter.present({
    version: 1,
    form_id: "fixture-inspection",
    revision,
    presentation_token: token,
    title: "Synthetic inspection fixture",
    fields: [{ kind: "text", id: "summary", label: "Summary", required: true, max_length: 64 }],
    actions: [{ id: "submit", label: "Send" }],
  });
  window.fixture = { shown, sent };
</script></html>`;
const server = createServer((request, response) => {
  if (request.url === "/presenter.mjs") {
    response.writeHead(200, { "content-type": "text/javascript; charset=utf-8", "cache-control": "no-store" });
    response.end(bundle);
  } else if (request.url?.startsWith("/?")) {
    response.writeHead(200, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" });
    response.end(pageHtml);
  } else {
    response.writeHead(404).end();
  }
});

const profile = await mkdtemp(join(tmpdir(), "id-form-browser-profile-"));
const tokens = ["0123456789abcdef0123456789abcdef", "fedcba9876543210fedcba9876543210"];
try {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const origin = `http://127.0.0.1:${server.address().port}`;
  const show = async (context, revision, token) => {
    const page = context.pages()[0] ?? await context.newPage();
    await page.goto(`${origin}/?revision=${revision}&token=${token}`);
    await page.waitForFunction(() => window.fixture !== undefined);
    return page;
  };
  const firstProcess = await browser.launchPersistentContext(profile, { headless: true });
  let original;
  try {
    const first = await show(firstProcess, 4, tokens[0]);
    assert.equal(await first.evaluate(() => window.fixture.shown), true);
    await first.getByLabel("Summary").fill("Synthetic café");
    await first.getByRole("button", { name: "Send" }).click();
    const captured = await first.evaluate(() => window.fixture.sent);
    assert.equal(captured.length, 1);
    [original] = captured;
    assert.equal(typeof original.attempt_id, "string");
    assert.deepEqual(original.values, { summary: "Synthetic café" });
  } finally {
    await firstProcess.close();
  }

  const restartedProcess = await browser.launchPersistentContext(profile, { headless: true });
  try {
    const reopened = await show(restartedProcess, 4, tokens[1]);
    const field = reopened.locator('[data-world-form-field="summary"]');
    assert.equal(await field.inputValue(), "Synthetic café");
    assert.equal(await field.isDisabled(), true);
    await reopened.getByRole("button", { name: "Retry submission" }).click();
    const retried = await reopened.evaluate(() => window.fixture.sent);
    assert.deepEqual(retried, [{ ...original, presentation_token: tokens[1] }]);

    const changed = await show(restartedProcess, 5, tokens[0]);
    assert.equal(await changed.evaluate(() => window.fixture.shown), false);
    assert.match(await changed.locator("[data-world-form-revision-warning]").textContent(), /revision 4/);
    assert.deepEqual(await changed.evaluate(() => window.fixture.sent), []);
  } finally {
    await restartedProcess.close();
  }
  console.log("FORM_WHOLE_BROWSER_RESTART_ORACLE_PASSED");
  console.log("FORM_WHOLE_BROWSER_RESTART_ENGINE=" + engine);
} finally {
  if (server.listening) {
    const closed = once(server, "close");
    server.close();
    await closed;
  }
  await rm(profile, { recursive: true, force: true });
}
