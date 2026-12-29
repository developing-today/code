// Release integration. Run from pkgs/id-explorer with built/try from a
// digest-checked release, Node 24, Playwright Chromium and playwright-core.
// All account keys, R2 buckets, Durable Objects and D1 ledgers are ephemeral.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { pathToFileURL } from "node:url";
import { basename, resolve } from "node:path";
import test from "node:test";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { launchRelease, revision } from "./score-release-fixture.mjs";
import { runServices } from "../src/run-evidence.mjs";
import { origin } from "./launchpad-fixture.mjs";

const game = readFileSync("built/try/player/apps/bricks-web.wasm");
const digest = sha256HexSync(game);
const classic = process.env.ID_BRICKS_CLASSIC === "1";
const points = classic ? 50 : 65;
const policy = classic ? "bricks-classic-v1" : "bricks-combo-v2";
const web = resolve("../id/examples/roc-web-wasm/web");

async function launch(t) {
  const { mf, account } = await launchRelease(t);
  const packages = await mf.getR2Bucket("PACKAGES");
  const replay = await build({
    entryPoints: ["player/replay-worker.mjs"], bundle: true, format: "esm", write: false,
    plugins: [{ name: "player-runtime", setup(builder) {
      builder.onResolve({ filter: /^\.\/(runtime|live-session)\.mjs$/ }, args => ({ path: resolve(web, args.path) }));
    } }],
  });
  const script = replay.outputFiles[0].contents, workerSha256 = sha256HexSync(script);
  await packages.put("validators-v1-sha256-" + digest + ".wasm", game);
  await packages.put("validators-v1-sha256-" + workerSha256 + ".mjs", script);
  await packages.put("validators-v1-release-" + revision + ".json", JSON.stringify({
    schema: "id.validator.release/v1", revision, workerSha256, abi: "id.roc-web-wasm/v1",
    apps: [{ appId: "bricks", buildSha256: digest, validatorSha256: digest }],
  }));
  return { mf, account };
}

// No fake API responses. Only the containing HTML and staged static assets
// come from the fixture. The browser cannot contact an external host.
async function connect(t, mf, account) {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  t.after(() => browser.close());
  const page = await browser.newPage({ hasTouch: true, viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(10000);
  const [name, value] = account.cookie.split("=");
  await page.context().addCookies([{ name, value, url: origin + "/", secure: true, httpOnly: true }]);
  const calls = [], errors = [], receipts = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", msg => { if (msg.type() === "error") console.error(msg.text().slice(0, 200)); });
  await page.route("**/*", async route => {
    const req = route.request(), url = new URL(req.url()), path = url.pathname;
    if (url.origin !== origin) return route.abort();
    if (path === "/") return route.fulfill({ contentType: "text/html", body:
      '<meta name="viewport" content="width=device-width,initial-scale=1">' +
      '<link rel="stylesheet" href="/try/player/player.css"><div id="status"></div><details id="scorebook"></details>' });
    if (path === "/try/player/replays/") return route.fulfill({
      contentType: "text/html", body: readFileSync("player/replays/index.html"),
    });
    if (path === "/try/player/replay-library.mjs" || path === "/try/player/replay-inspect.mjs") {
      return route.fulfill({ contentType: "text/javascript", body: readFileSync(
        path.endsWith("library.mjs") ? "src/replay-library.mjs" : "src/run-evidence.mjs") });
    }
    if (path === "/try/player/apps/bricks-web.wasm") return route.fulfill({ body: game, contentType: "application/wasm" });
    if (/^\/try\/(player|community)\/[a-z0-9./-]+\.(mjs|css)$/.test(path) && !path.includes("..")) {
      const file = /^\/try\/player\/((runtime|renderer|live-session|run-replay)\.mjs|styles\.css)$/.test(path)
        ? resolve(web, basename(path)) : path.slice(5);
      if (!existsSync(file)) return route.fulfill({ status: 404, body: "Missing static asset" });
      return route.fulfill({ body: readFileSync(file), contentType: path.endsWith(".css") ? "text/css" : "text/javascript" });
    }
    const headers = await req.allHeaders();
    const res = await mf.dispatchFetch(req.url(), {
      method: req.method(), headers, ...(req.postDataBuffer() ? { body: req.postDataBuffer() } : {}),
    });
    const body = Buffer.from(await res.arrayBuffer());
    calls.push({ path, status: res.status, method: req.method() });
    if (!res.ok) console.error(path, res.status, body.toString().slice(0, 220));
    if (path.endsWith("/verify")) {
      const result = JSON.parse(body);
      if (result.receipt) receipts.push(result.receipt);
      else console.error("Verification", result.status, result.reason);
    }
    return route.fulfill({ body, status: res.status, headers: Object.fromEntries(res.headers) });
  });
  await page.goto(origin);
  return { page, calls, errors, receipts };
}

test("Release oracle: Chromium publishes a real Bricks loss, authenticates both modes and replays the ranked proof",
  { timeout: 90000 }, async t => {
    const { mf, account } = await launch(t);
    const keyPath = "/.well-known/id-run-keys.json";
    const registry = await (await mf.dispatchFetch(origin + keyPath)).json();
    assert.equal(registry.issuer, origin);
    const alias = await mf.dispatchFetch("https://alias.test" + keyPath, {
      headers: { origin, "x-forwarded-host": new URL(origin).host },
    });
    assert.equal(alias.status, 503);
    const { page, calls, errors, receipts } = await connect(t, mf, account);
    try {
      await page.evaluate(async hash => {
        const { WebWasmApp } = await import("/try/player/runtime.mjs");
        const { RunSession, canonicalRunJson } = await import("/try/player/live-session.mjs");
        const { mountScorebook } = await import("/try/player/club/scores.mjs");
        const { createAppServices } = await import("/try/player/club/app-services.mjs");
        const bytes = await (await fetch("/try/player/apps/bricks-web.wasm")).arrayBuffer();
        const fresh = async offline => {
          const guest = await WebWasmApp.instantiate(bytes, 1n);
          const session = new RunSession({
            appId: "bricks", appVersion: "0.1.0", settings: { appVersion: "0.1.0" },
            seed: 1n, guest, offline, buildSha256: hash, participants: [{ seat: 1, playerId: "local" }],
          });
          session.start();
          window.finish = async () => {
            for (let i = 1; i <= 200 && guest.records().lives; i++) {
              if (!offline) await new Promise(resolve => setTimeout(resolve, 100));
              session.tick({ interval: 100, now: offline ? session.header.startedAt + i * 100 : Date.now() });
            }
            session.end();
            const result = guest.records();
            if (result.lives !== 0 || result.bricks_left !== 35) throw Error("Unexpected release terminal state");
          };
          return session;
        };
        const offline = await fresh(true);
        await window.finish();
        const services = createAppServices({ id: "bricks", hosted: true, canonicalRunJson, request: fetch.bind(window) });
        window.scoreServices = services;
        window.offlineBundle = offline.exportBundle();
        window.freshSession = fresh;
        mountScorebook({ id: "bricks", game: { name: "Bricks" }, host: document.querySelector("#scorebook"),
          redraw() {}, exportRun: () => window.offlineBundle,
          services,
          restartForWitness: () => fresh(false),
        });
      }, digest);
      const preview = await page.evaluate(async actor => {
        const reviewed = await window.scoreServices.review(window.offlineBundle, actor, true);
        await reviewed.publish();
        return JSON.parse(reviewed.json);
      }, account.actor);
      const tap = name => page.getByRole("button", { name, exact: true }).tap();
      await page.locator("#scorebook > summary").tap();
      await tap("Public standings");
      const rows = page.locator(".verified-scores li");
      await rows.getByText(/Replay checked/).waitFor();
      // Narrowing directly from a receipt starts in the default "All
      // ranked" mode. Only live and replay proofs carry a build digest.
      await page.locator(".verified-scores summary").filter({hasText:/Build /}).first().tap();
      await tap("Show only this build");
      await rows.getByText(/Replay checked/).waitFor();
      assert.equal(await page.getByLabel("Build SHA-256").inputValue(),digest);
      const [offline] = receipts;
      assert.equal(offline.evidenceSha256, sha256HexSync(canonicalRunJson(preview)));
      assert.equal(offline.issuer, origin);
      assert.equal(offline.mode, "replay");
      assert.equal(offline.score, points);
      assert.equal(offline.scoringPolicy, policy);
      assert.match(offline.objectId, /^[a-f0-9]{64}$/);
      const liveText = await page.evaluate(async actor => {
        const session = await window.freshSession(false);
        const done = new Promise(resolve => {
          window.scoreServices.witness(session, actor, (text, r, finished) => { if (finished) resolve(text); });
        });
        await window.finish();
        return await done;
      }, account.actor);
      assert.match(liveText, /Live witnessed/);
      const live = receipts[1];
      assert.equal(live.issuer, origin);
      assert.equal(live.mode, "live");
      assert.equal(live.playerId, account.actor);
      assert.equal(live.score, points);
      assert.equal(live.scoringPolicy, policy);
      assert.ok(live.observation.batches >= 3);
      await tap("Refresh");
      await rows.getByText(/Live witnessed/).waitFor();
      await page.getByText(/Filter by release or date/).tap();
      await page.getByLabel("Build SHA-256").fill(digest);
      await page.getByLabel("Source revision").fill(revision);
      await page.getByLabel("Validation mode").selectOption("verified");
      await tap("Apply filters");
      await rows.getByText(/Replay checked/).waitFor();
      const href = await rows.getByRole("link", { name: "Watch replay" }).getAttribute("href");
      assert.equal(href, offline.replayUrl);
      await page.context().clearCookies();
      await page.goto(origin + href);
      await page.locator("#replay-verify-status").filter({ hasText: /^Verified/ }).waitFor();
      assert.ok(calls.some(c => c.path === "/try/validators/v1/release/" + revision + "/player/replay-worker.mjs"));
      // A fresh offline browser has neither the release nor any cached scripts.
      const dir = mkdtempSync(resolve(tmpdir(), "id-offline-"));
      t.after(() => rmSync(dir, { recursive:true, force:true }));
      const pending = page.waitForEvent("download", {timeout:15000});
      await page.locator("#replay-offline-verifier").evaluate(button => button.click());
      const saved = resolve(dir, "replay.html");
      await (await pending).saveAs(saved);
      const local = await page.context().browser().newPage({offline:true});
      const requests = [];
      local.on("request", r => { if (/^https?:/.test(r.url())) requests.push(r.url()); });
      await local.goto(pathToFileURL(saved).href);
      await local.waitForFunction(() => !document.querySelector("#result")?.textContent.startsWith("Checking"),null,{timeout:20000});
      assert.equal(await local.locator("#result").textContent(), "Locally reproduced score " + points);
      assert.ok(await local.locator("#frame").isVisible());
      await local.locator("#frame").press("End");
      const last = Number(await local.locator("#frame").getAttribute("max")) + 1;
      assert.equal(await local.locator("#position").textContent(), `Frame ${last} of ${last}`);
      await local.getByText("Run details", {exact:true}).click();
      assert.match(await local.locator("#identity").innerText(), new RegExp(revision));
      const original = readFileSync(saved,"utf8");
      for (const part of ["worker","guest","evidence"]) {
        const bad = resolve(dir, part + ".html");
        writeFileSync(bad, original.replace(new RegExp('id="' + part + '">.'), m => m.slice(0,-1) + (m.endsWith("A") ? "B" : "A")));
        await local.goto(pathToFileURL(bad).href);
        await local.locator("#result").filter({hasText:"Changed or missing " + part}).waitFor({timeout:4000});
        assert.ok(await local.locator("#frame").isHidden());
      }
      assert.deepEqual(requests, []);
      await local.close();
      console.log("Offline replay reproduced " + points + ", rejected three altered components with zero network requests");
      // Independently signed copies from a different issuer. This peer is
      // unreachable to the client and has no key in the hosted registry.
      const files = [];
      const store = { get: () => null, transaction: callback => callback(store), put() {} };
      const issuer = "https://other.invalid";
      const peer = runServices(store, { put(name, bytes) {
        files.push({ name: basename(name) + ".json", mimeType: "application/json", buffer: Buffer.from(bytes) });
      } }, issuer);
      const pin = (await peer.runKey()).publicKey;
      const run = await peer.publishRunEvidence({ kind: "run", data: preview });
      const { resultId, signature, ...result } = offline;
      Object.assign(result, { issuer, objectId: run.id });
      const signed = { ...result, resultId: sha256HexSync(canonicalRunJson(result)) };
      const data = { ...signed, signature: await peer.signRunReceipt(canonicalRunJson(signed)) };
      await peer.publishRunEvidence({ kind: "receipt", previous: run.id, data });
      const copies = process.env.ID_REPLAY_BIN
        ? await (await import("./peer-handoff.mjs")).relayFiles(files, pin, process.env.ID_REPLAY_BIN)
        : files;
      await page.goto(origin + "/try/player/replays/");
      await page.locator("#routes summary").tap();
      await page.locator("#commands").filter({hasText:"fetch --origin " + origin + " --mirror"}).waitFor();
      const directory = await page.evaluate(async () => (await (await fetch("/.well-known/id-graph")).json()).replays);
      assert.equal(directory.inventory, origin + "/try/replay-objects/v1/");
      assert.deepEqual(directory.providers, []);
      await page.locator("#local summary").tap();
      await page.locator("#peer-files").setInputFiles(copies.reverse());
      await page.locator("#pin").fill(registry.keys[0].publicKey);
      await tap("Open locally");
      await page.locator("#peer-notice").filter({ hasText: /Could not open/ }).waitFor();
      await page.locator("#pin").fill(pin);
      const before = calls.length;
      await tap("Open locally");
      await page.locator("#peer-notice").filter({ hasText: /Peer envelopes checked/ }).waitFor();
      await page.locator("#replay-verify").tap();
      await page.locator("#replay-verify-status").filter({ hasText: /^Verified/ }).waitFor();
      assert.match(await page.locator("#check").textContent(), /Peer signature checked · claimed host https:\/\/other.invalid/);
      assert.match(await page.locator("#check").textContent(), new RegExp("Computed score " + points));
      assert.ok(calls.slice(before).every(c => c.method === "GET" && c.path.startsWith("/try/validators/")));
      const peerText = await page.locator("#check").textContent();
      assert.match(peerText, /Locally checked · client-simulated/);
      assert.doesNotMatch(peerText, /Live server-verified|Server-replayed/);
      const peerDownload = page.waitForEvent("download", {timeout:15000});
      await page.locator("#replay-offline-verifier").evaluate(button => button.click());
      const peerSaved = resolve(dir, "peer.html");
      await (await peerDownload).saveAs(peerSaved);
      const remoteCopy = await page.context().browser().newPage({offline:true});
      remoteCopy.on("request", r => { if (/^https?:/.test(r.url())) requests.push(r.url()); });
      await remoteCopy.goto(pathToFileURL(peerSaved).href);
      await remoteCopy.getByText("Locally reproduced score " + points, {exact:true}).waitFor({timeout:20000});
      assert.match(await remoteCopy.locator("body").innerText(), /claimed host is unconfirmed/);
      await remoteCopy.getByText("Run details", {exact:true}).click();
      assert.ok((await remoteCopy.locator("#identity").innerText()).includes("Pinned peer key " + pin));
      assert.deepEqual(requests, []);
      await remoteCopy.close();
      console.log("Peer replay checked locally and offline with foreign pin and historical validator");
      assert.deepEqual(errors, []);
      console.log("Release Bricks", digest, "accepted offline and live, " + points + " points,", live.observation.batches,
        "witness batches, filtered by build and revision, anonymous replay verified");
    } catch (error) {
      console.error("Browser diagnostics", errors, calls.slice(-8),
        (await page.locator("body").innerText()).slice(-1400));
      throw error;
    }
  });
