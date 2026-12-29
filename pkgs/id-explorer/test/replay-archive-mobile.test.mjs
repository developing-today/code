import assert from "node:assert/strict";
import { cpSync, mkdtempSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { WebWasmApp, computeWasmSha256 } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { RunSession, canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { cdpConnect, chromePath, launchChrome } from "./replay-browser.mjs";

const PKG_DIR = fileURLToPath(new URL("..", import.meta.url));

test("Oracle: mobile Chromium replays an archived binary with a broken current build, steps, detects missing and corrupt IDs",
  { skip: !chromePath, timeout: 60000 }, async t => {
    const stage = mkdtempSync(join(tmpdir(), "replay-phone-"));
    let browser, page, chrome, server;
    t.after(async () => {
      page?.close(); browser?.close();
      await chrome?.close();
      server?.close();
      rmSync(stage, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
    });
    const files = new Map();
    const requests = [];
    const bytes = process.env.REPLAY_OLD_WASM ? readFileSync(process.env.REPLAY_OLD_WASM) : buildSyntheticRocWasmBytes();
    const digest = await computeWasmSha256(bytes);
    const guest = await WebWasmApp.instantiate(bytes, 17n);
    const run = new RunSession({ appId: "bricks", buildSha256: digest, seed: 17n, guest, checkpointStride: 1 });
    run.start();
    run.input("a");
    run.end();
    const bundle = run.exportBundle();
    const algorithm = "Ed25519";
    const keys = await crypto.subtle.generateKey(algorithm, true, ["sign", "verify"]);
    const rawKey = await crypto.subtle.exportKey("raw", keys.publicKey);
    const publicKey = Buffer.from(rawKey).toString("hex");
    const keyId = sha256HexSync(rawKey);
    server = createServer((req, res) => {
      requests.push(req.url);
      if (!files.has(req.url)) return res.writeHead(404).end();
      const mime = req.url === "/" ? "text/html" : req.url.endsWith(".mjs") ? "text/javascript" :
        req.url.endsWith(".css") ? "text/css" : req.url.endsWith(".wasm") ? "application/wasm" : "application/json";
      res.writeHead(200, { "Content-Type": mime,
        "Content-Security-Policy": req.url.endsWith("worker.mjs") ?
          "default-src 'none'; script-src 'wasm-unsafe-eval'; connect-src 'none'; worker-src 'none'" :
          "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'" });
      res.end(files.get(req.url));
    });
    await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
    const issuer = "http://127.0.0.1:" + server.address().port;
    const revision = "a".repeat(40);
    const details = {
      format: "id.run.receipt/v1", issuer, runId: bundle.header.runId, appId: bundle.header.appId,
      mode: "replay", receivedAt: bundle.frames.at(-1).nowMs, revision, abi: "id.roc-web-wasm/v1",
      buildSha256: digest, validatorSha256: digest,
      evidenceSha256: sha256HexSync(canonicalRunJson({ header: bundle.header, frames: bundle.frames })),
    };
    const signed = { ...details, resultId: sha256HexSync(canonicalRunJson(details)) };
    const sig = await crypto.subtle.sign(algorithm, keys.privateKey,
      new TextEncoder().encode("id.run.receipt/v1\n" + canonicalRunJson(signed)));
    bundle.summary.receipt = { ...signed, signature: { algorithm, keyId, signature: Buffer.from(sig).toString("hex") } };
    files.set("/.well-known/id-run-keys.json", JSON.stringify({ issuer, keys: [{ algorithm, publicKey, keyId }] }));
    files.set("/try/player/club/score-proof.mjs", readFileSync(join(PKG_DIR, "player/club/score-proof.mjs")));
    const archive = "/try/validators/v1/sha256/";
    files.set(archive + digest + ".wasm", bytes);
    files.set(archive + "1".repeat(64) + ".wasm", bytes);
    files.set("/try/player/apps/bricks-web.wasm", Buffer.from("later build"));
    files.set("/try/runs/" + bundle.header.runId + "?format=json", JSON.stringify(bundle));
    files.set("/", '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">' +
      '<link rel="stylesheet" href="/try/player/replay.css"><main data-run-viewer data-run-id="' + bundle.header.runId +
      '"></main><script type="module" src="/try/player/replay-viewer.mjs"></script>');
    const player = join(stage, "player");
    mkdirSync(join(player, "club"), { recursive: true });
    mkdirSync(join(stage, "community"));
    for (const file of ["runtime.mjs", "renderer.mjs", "live-session.mjs", "run-replay.mjs"]) {
      const src = join(PKG_DIR, "../id/examples/roc-web-wasm/web", file);
      cpSync(src, join(player, file));
      files.set("/try/player/" + file, readFileSync(src));
    }
    for (const file of ["replay.css", "replay-viewer.mjs", "replay-overlay.mjs"]) files.set("/try/player/" + file, readFileSync(join(PKG_DIR, "player", file)));
    for (const file of ["player/replay-worker.mjs", "player/club/app-services.mjs", "player/club/score-proof.mjs", "community/target.mjs"]) {
      cpSync(join(PKG_DIR, file), join(stage, file));
    }
    const built = await build({ entryPoints: [join(player, "replay-worker.mjs")], bundle: true, format: "esm", write: false });
    const archivedWorker = "/try/validators/v1/release/" + revision + "/player/replay-worker.mjs";
    files.set(archivedWorker, built.outputFiles[0].contents);
    chrome = launchChrome(join(stage, "profile"));
    const ws = await chrome.ready;
    browser = await cdpConnect(ws);
    const { targetInfos } = await browser.call("Target.getTargets");
    const tab = targetInfos.find(target => target.type === "page");
    page = await cdpConnect(ws.replace(/\/devtools\/browser\/.*$/, "/devtools/page/" + tab.targetId));
    await page.call("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
    await page.call("Page.navigate", { url: issuer + "/" });
    async function evaluate(expression) {
      const { result, exceptionDetails } = await page.call("Runtime.evaluate", { expression, returnByValue: true });
      assert.ok(!exceptionDetails, JSON.stringify(exceptionDetails));
      return result.value;
    }
    async function waitStatus(pattern) {
      let status;
      for (let i = 0; i < 160; ++i) {
        status = await evaluate('document.querySelector("#replay-verify-status")?.textContent');
        if (pattern.test(status)) return;
        await new Promise(resolve => setTimeout(resolve, 50));
      }
      assert.fail(JSON.stringify({ status, requests }));
    }
    await waitStatus(/^Verified/);
    assert.ok(requests.includes(archive + digest + ".wasm"));
    assert.ok(requests.includes(archivedWorker));
    assert.ok(!requests.includes("/try/player/replay-worker.mjs"));
    assert.ok(!requests.includes("/try/player/apps/bricks-web.wasm"));
    assert.ok(await evaluate('document.querySelector("#replay-stage").textContent.length > 0'));
    assert.ok(await evaluate('document.querySelector("#replay-validator").getBoundingClientRect().right <= innerWidth'));
    await evaluate('document.querySelector("#replay-step").click()');
    assert.equal(await evaluate('document.querySelector("#replay-scrubber").value'), "1");
    for (const [digit, error] of [["0", /Missing validator version/], ["1", /digest mismatch/]]) {
      await evaluate('document.querySelector("#replay-validator").value="archive";' +
        'document.querySelector("#replay-validator").onchange();' +
        'document.querySelector("#replay-validator-id").value="' + digit.repeat(64) + '";' +
        'document.querySelector("#replay-verify").click()');
      await waitStatus(error);
    }
  });
