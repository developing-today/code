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
