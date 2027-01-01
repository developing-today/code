// Real-browser regression for the asynchronous runtime-preview source pin.
import assert from "node:assert/strict";
import http from "node:http";
import test from "node:test";
import { launchHeadlessChrome } from "../helpers/env.mjs";
import { openRuntimePreview } from "./live_deployment_e2e.mjs";

test("preview navigation awaits late revision request and refuses incorrect revisions", async () => {
  const expected = "ab".repeat(20);
  let returnedSha = expected;
  let completed = 0;
  const server = http.createServer((req, res) => {
    if (req.url === "/version") {
      res.writeHead(200, { "Content-Type": "application/json", "Cache-Control": "no-store" });
      // Headers alone are insufficient: delay the second half of the body.
      res.write('{"version":"');
      setTimeout(() => {
        completed += 1;
        res.end(returnedSha + '"}');
      }, 250);
      return;
    }
    if (req.url === "/favicon.ico") {
      res.writeHead(204);
      res.end();
      return;
    }
    res.writeHead(200, { "Content-Type": "text/html" });
    // The guest is ready immediately, but networkidle can precede this GET.
    res.end('<body data-ready="fixture"><script>setTimeout(() => fetch("/version").then(r => r.json()), 750)</script></body>');
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try {
    ({ browser } = await launchHeadlessChrome());
    const page = await browser.newPage();
    const failed = [];
    page.on("requestfailed", request => failed.push(request.url()));
    for (const path of ["/first", "/second"]) {
      const navigation = await openRuntimePreview(page, origin + path, origin, 5000, expected);
      assert.equal(navigation.status(), 200);
      assert.equal(await page.getAttribute("body", "data-ready"), "fixture");
    }
    assert.equal(completed, 2);
    assert.deepEqual(failed, []);
    returnedSha = "cd".repeat(20);
    await assert.rejects(openRuntimePreview(page, origin + "/wrong", origin, 5000, expected), /deployment mismatch/);
    assert.equal(completed, 3);
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
  }
});

test("leaving a preview cancels an unfinished source pin, while an active failure fails the gate", { timeout: 20000 }, async () => {
  const canceled = Promise.withResolvers();
  const started = Promise.withResolvers();
  const server = http.createServer((req, res) => {
    if (req.url === "/version") {
      started.resolve();
      res.on("close", () => canceled.resolve(res.writableEnded));
      return;
    }
    res.setHeader("Content-Type", "text/html");
    res.end(req.url === "/next" ? "next" :
      '<body data-ready="fixture"><script>fetch("/version").then(r => r.json()).catch(() => {})</script></body>');
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try {
    ({ browser } = await launchHeadlessChrome());
    const page = await browser.newPage();
    page.setDefaultTimeout(5000);
    const preview = origin + "/try/platforms/?id=chip-8";
    const isVersion = event => event.url() === origin + "/version";
    await page.goto(preview);
    await started.promise;
    await page.goto(origin + "/next");
    assert.equal(await canceled.promise, false);

    const failed = page.waitForEvent("requestfailed", isVersion);
    await page.route(origin + "/version", route => route.abort("aborted"));
    await assert.rejects(openRuntimePreview(page, preview, origin, 5000, "ab".repeat(20)),
      /GET \/version failed: net::ERR_ABORTED/);
    assert.match((await failed).failure().errorText, /ERR_ABORTED/);
    assert.equal(page.url(), preview);
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
  }
});
