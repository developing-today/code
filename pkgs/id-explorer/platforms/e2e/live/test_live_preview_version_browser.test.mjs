// Real-browser regression for the asynchronous runtime-preview source pin.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import http from "node:http";
import test from "node:test";
import { launchHeadlessChrome } from "../helpers/env.mjs";
import { openRuntimePreview, inspectPhases, trackPreviewResources } from "./live_deployment_e2e.mjs";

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


test("timing cohort probes actual browser requests across one transient revision mismatch", { timeout: 30000 }, async () => {
  const expected = "ab".repeat(20);
  const stale = "cd".repeat(20);
  let catalogReads = 0, runReads = 0, versionReads = 0;
  let persistent = false;
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, "http://localhost");
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("Content-Type", "application/json");
    if (url.pathname === "/version") {
      versionReads++;
      res.end(JSON.stringify({ version: expected }));
    } else if (url.pathname === "/try/store/api" || url.pathname === "/try/runs") {
      const catalog = url.pathname === "/try/store/api";
      if (catalog) catalogReads++;
      else runReads++;
      const observed = catalog && (persistent || catalogReads === 1) ? stale : expected;
      res.setHeader("Server-Timing", 'compute;dur=0, id-release;desc="' + observed + '"' +
        (catalog ? ", catalog;dur=0, id-do;dur=0" : ", id-d1;dur=0"));
      res.end("{}");
    } else {
      res.writeHead(204);
      res.end();
    }
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try {
    ({ browser } = await launchHeadlessChrome());
    const evidence = await inspectPhases(browser, origin, 5000, expected, async () => {});
    assert.deepEqual(evidence.probes.map(probe => probe.phase), ["catalog", "runs"]);
    assert.equal(evidence.revisionRetries.length, 1);
    assert.match(evidence.revisionRetries[0], /wrong release/);
    assert.equal(catalogReads, 2);
    assert.equal(runReads, 1);
    assert.equal(versionReads, 3);
    persistent = true;
    await assert.rejects(inspectPhases(browser, origin, 5000, expected, async () => {}), /wrong release/);
    assert.equal(catalogReads, 6);
    assert.equal(runReads, 1);
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
  }
});

test("ORA-TAX-32083 accepts a busy preview but rejects a missing document", async () => {
  const expected = "ab".repeat(20);
  const server = http.createServer((req, res) => {
    if (req.url === "/background") {
      res.writeHead(200);
      res.write("still streaming");
    } else if (req.url === "/version") {
      res.end(JSON.stringify({ version: expected }));
    } else if (req.url === "/try/platforms/?id=wasm-4") {
      res.setHeader("Content-Type", "text/html");
      res.end(`<body><script>
        fetch("/background").then(() => {
          document.body.dataset.ready = "wasm-4";
          fetch("/version");
        });
      </script></body>`);
    } else {
      // Give Chromium a real HTTP error document; an empty 404 can instead
      // surface as a browser-generated ERR_HTTP_RESPONSE_CODE_FAILURE.
      res.writeHead(404, { "Content-Type": "text/html" });
      res.end("<html><body>Fixture document missing</body></html>");
    }
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try {
    ({ browser } = await launchHeadlessChrome());
    const page = await browser.newPage();
    await openRuntimePreview(page, origin + "/try/platforms/?id=wasm-4", origin, 2000, expected);
    assert.equal(await page.getAttribute("body", "data-ready"), "wasm-4");
    await assert.rejects(
      openRuntimePreview(page, origin + "/try/runtimes/v1/?id=roc-world", origin, 2000, expected),
      /HTTP 404/,
    );
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
  }
});

for (const type of ["script", "stylesheet"]) {
  const css = type === "stylesheet";
  const resource = css ? "/community/follow.css" : "/module.mjs";
  const mime = css ? "text/css" : "text/javascript";
  const prefix = css ? "body { color: " : "export const ready = ";
  const suffix = css ? "red; }" : "true;";
  const start = css
    ? `const link = document.createElement("link");
       link.rel = "stylesheet";
       link.href = "${resource}";
       document.head.append(link);`
    : `import("${resource}").catch(() => {});`;

  test(`preview ${type} drain completes delayed bodies without waiting for streams`, { timeout: 20000 }, async () => {
    let completed = 0;
    const server = http.createServer((req, res) => {
      if (req.url === "/version") {
        res.end(JSON.stringify({ version: "ab".repeat(20) }));
      } else if (req.url === resource) {
        res.writeHead(200, { "Content-Type": mime, "Cache-Control": "no-store" });
        res.write(prefix);
        setTimeout(() => { completed++; res.end(suffix); }, 400);
      } else if (req.url === "/background") {
        res.writeHead(200); res.write("stream");
      } else {
        res.setHeader("Content-Type", "text/html");
        res.end(`<body data-ready="fixture"><script>fetch("/background"); fetch("/version"); setTimeout(() => { ${start} }, 75)</script></body>`);
      }
    });
    await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
    const origin = `http://127.0.0.1:${server.address().port}`;
    let browser;
    try {
      ({ browser } = await launchHeadlessChrome());
      const page = await browser.newPage();
      const drain = trackPreviewResources(page);
      const failures = [];
      page.on("requestfailed", request => {
        if (request.url() === origin + resource) failures.push(request.url());
      });
      for (const url of ["/first", "/second"]) {
        await openRuntimePreview(page, origin + url, origin, 4000, "ab".repeat(20));
        await drain(4000);
      }
      assert.equal(completed, 2);
      assert.deepEqual(failures, []);
    } finally {
      await browser?.close();
      server.closeAllConnections();
      await new Promise(resolve => server.close(resolve));
    }
  });

  test(`preview ${type} drain rejects active abort, HTTP errors and hung bodies`, { timeout: 20000 }, async () => {
    let kind = "abort";
    const server = http.createServer((req, res) => {
      if (req.url === resource) {
        if (kind === "http") { res.writeHead(404); res.end(); }
        else { res.writeHead(200, {"Content-Type":mime}); res.write(prefix); }
      } else {
        res.setHeader("Content-Type", "text/html");
        res.end(`<body><script>${start}</script></body>`);
      }
    });
    await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
    const origin = `http://127.0.0.1:${server.address().port}`;
    let browser;
    try {
      ({ browser } = await launchHeadlessChrome());
      for (const [mode, expected] of [
        ["abort", /Preview resource request failed.*ERR_ABORTED/],
        ["http", /Preview resource request failed.*HTTP 404/],
        ["hang", /Preview resource settlement timed out.*(module\.mjs|follow\.css)/],
      ]) {
        kind = mode;
        const page = await browser.newPage();
        try {
          const drain = trackPreviewResources(page);
          if (kind === "abort") await page.route(origin + resource, route => route.abort("aborted"));
          await page.goto(origin, {waitUntil:"domcontentloaded"});
          await assert.rejects(drain(1200), expected);
        } finally { await page.close(); }
      }
    } finally {
      await browser?.close();
      server.closeAllConnections();
      await new Promise(resolve => server.close(resolve));
    }
  });
}

test("preview source pin bypasses stale /version and its independent background revalidation", { timeout: 30000 }, async () => {
  const stale = "ab".repeat(20);
  const current = "cd".repeat(20);
  const platform = readFileSync(new URL("../../platform.mjs", import.meta.url));
  const revalidating = Promise.withResolvers();
  let hits = 0;
  const server = http.createServer((req, res) => {
    const path = req.url.split("?")[0];
    if (path === "/version") {
      hits++;
      if (hits === 2) {
        revalidating.resolve(res);
        return;
      }
      res.writeHead(200, {
        "Content-Type": "application/json",
        "Cache-Control": "public, max-age=30, stale-while-revalidate=60",
        Age: "35",
      });
      return res.end(JSON.stringify({ version: hits <= 3 ? stale : current }));
    }
    if (path.endsWith(".mjs")) {
      res.setHeader("Content-Type", "text/javascript");
      if (path.endsWith("/platform.mjs")) return res.end(platform);
      if (path.endsWith("/profiles.mjs")) return res.end('export const allProfiles = [{id:"wasm-4",kind:"cartridge-machine",path:"platforms/fantasy-console"}]');
      return res.end("export const withTarget = value => value;");
    }
    res.setHeader("Content-Type", "text/html");
    res.end(path === "/try/platforms/" ?
      '<body><h1 id="title"></h1><p id="target"></p><p id="instructions"></p><a id="source"></a><script type="module" src="/try/platforms/platform.mjs"></script>' :
      "<body>control</body>");
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try {
    ({ browser } = await launchHeadlessChrome());
    const prime = async () => {
      const page = await browser.newPage();
      page.setDefaultTimeout(5000);
      await page.goto(origin + "/prime");
      const value = await page.evaluate(() => fetch("/version").then(res => res.json()));
      assert.equal(value.version, stale);
      return page;
    };
    // A normal cache read completes while Chromium owns a second GET.
    // Hold that GET until the next document has committed.
    const control = await prime();
    const cached = await control.evaluate(() => fetch("/version").then(res => res.json()));
    assert.equal(cached.version, stale);
    const refresh = await revalidating.promise;
    await control.goto(origin + "/next");
    assert.equal(refresh.writableEnded, false);
    refresh.end(JSON.stringify({ version: current }));
    await control.close();

    // Repeat with a separate, identically primed browser cache. Execute
    // the real platform module with only the guest and community stubbed.
    const page = await prime();
    const requests = [];
    page.on("request", req => {
      if (req.url() === origin + "/version") requests.push(req);
    });
    await openRuntimePreview(page, origin + "/try/platforms/?id=wasm-4", origin, 5000, current);
    await page.locator(`#source[href*="${current}"]`).waitFor({ state: "attached" });
    await page.goto(origin + "/done");
    assert.equal(requests.length, 1);
    assert.equal(requests[0].failure(), null);
    assert.equal(hits, 4);
  } finally {
    await browser?.close();
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
  }
});
