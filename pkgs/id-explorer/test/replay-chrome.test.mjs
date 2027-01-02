// Real headless Google Chrome (CDP over Node 22 WebSocket) browser test
// against staged player/, replay-viewer.mjs, replay.css, and Miniflare workerd /try/runs/*.
import assert from "node:assert/strict";
import { chromePath, launchChrome, cdpConnect } from "./replay-browser.mjs";
import { cpSync, existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { build } from "esbuild";
import { computeWasmSha256 } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

test("Oracle: real Chrome drives staged player.mjs, #step next_tick, playable #restart, Replay Viewer, Clear Cache, and /try/runs/:id?format=html",
  { skip: !chromePath },
  async (t) => {
    const stage = mkdtempSync(join(tmpdir(), "m2a-chrome-stage-"));
    const userData = mkdtempSync(join(tmpdir(), "m2a-chrome-prof-"));
    let chrome = null;
    let browser = null;
    let page = null;
    let server = null;
    let mf = null;
    t.after(async () => {
      try { page?.close(); } catch {}
      try { browser?.close(); } catch {}
      await chrome?.close();
      try { server?.close(); } catch {}
      try { await mf?.dispose(); } catch {}
      rmSync(stage, { recursive: true, force: true });
      // Chrome can still be writing its profile while it exits.
      rmSync(userData, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    });

    const wasmBytes = buildSyntheticRocWasmBytes();
    const wasmSha = await computeWasmSha256(wasmBytes);
    const tryRoot = join(stage, "try");
    const playerDir = join(tryRoot, "player");
    mkdirSync(join(playerDir, "apps"), { recursive: true });
    cpSync("player", playerDir, { recursive: true });
    cpSync("community", join(tryRoot, "community"), { recursive: true });
    cpSync("graph", join(tryRoot, "graph"), { recursive: true });
    mkdirSync(join(tryRoot, "src"), { recursive: true });
    cpSync(join("src", "ui-layout-prefs.mjs"), join(tryRoot, "src", "ui-layout-prefs.mjs"));
    mkdirSync(join(tryRoot, "platforms"), { recursive: true });
    for (const file of ["diagnostics-panel.mjs", "notices-panel.mjs", "system-registry.mjs", "first-load-notice.mjs"]) {
      cpSync(join("platforms", file), join(tryRoot, "platforms", file));
    }
    for (const file of ["renderer.mjs", "runtime.mjs", "live-session.mjs", "run-replay.mjs", "midway.mjs", "styles.css"]) {
      cpSync(join("../id/examples/roc-web-wasm/web", file), join(playerDir, file));
    }
    writeFileSync(join(playerDir, "apps/switchback-web.wasm"), wasmBytes);
    // Mark data-launchpad on player index.html for hosted sync testing
    const origHtml = readFileSync(join(playerDir, "index.html"), "utf8");
    writeFileSync(join(playerDir, "index.html"), origHtml.replace("<body>", '<body data-launchpad="">'));
    writeFileSync(
      join(playerDir, "catalog.json"),
      JSON.stringify([{ id: "switchback", title: "Switchback", version: "0.1.0", platforms: ["Web"], permissions: ["schedule.at"], wasmSha256: wasmSha }]),
    );

    const { outputFiles } = await build({
      entryPoints: ["src/public.ts"],
      format: "esm",
      bundle: true,
      write: false,
      external: ["cloudflare:*", "node:*"],
    });

    const mime = {
      ".html": "text/html; charset=utf-8",
      ".mjs": "text/javascript; charset=utf-8",
      ".css": "text/css; charset=utf-8",
      ".json": "application/json; charset=utf-8",
      ".wasm": "application/wasm",
    };
    const options = {
      cf: {},
      workers: [{
        name: "launchpad",
        modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
        compatibilityDate: "2026-10-01",
        compatibilityFlags: ["nodejs_compat"],
        durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
        serviceBindings: {
          STARTER: (req) => {
            const p = new URL(req.url).pathname;
            const filePath = join(stage, p.endsWith("/") ? p + "index.html" : p);
            if (!existsSync(filePath)) return new Response("Not found", { status: 404 });
            const ext = filePath.slice(filePath.lastIndexOf("."));
            return new Response(readFileSync(filePath), { headers: { "content-type": mime[ext] || "application/octet-stream" } });
          },
        },
        d1Databases: { GRAPH: "graph-test" },
        r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
      }],
    };
    mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);

    // Add an empty custom section. The stale module is valid and would run.
    const stale = Buffer.concat([Buffer.from(wasmBytes), Buffer.from([0, 2, 1, 120])]);
    assert.ok(WebAssembly.validate(stale));
    let moduleRequests = 0, staleOnly = false;
    const playerHeaders = new Map();
    server = http.createServer(async (req, res) => {
      try {
        // Simulate the separate archive binding at this exact content address.
        if (req.url === "/try/validators/v1/sha256/" + wasmSha + ".wasm") {
          res.writeHead(200, { "content-type": "application/wasm" });
          res.end(wasmBytes);
          return;
        }
        const chunks = [];
        for await (const ch of req) chunks.push(ch);
        const body = chunks.length ? Buffer.concat(chunks) : undefined;
        const url = `http://127.0.0.1:${server.address().port}${req.url}`;
        const headers = new Headers();
        for (const [k, v] of Object.entries(req.headers)) {
          if (v !== undefined) headers.set(k, Array.isArray(v) ? v.join(", ") : String(v));
        }
        const workerRes = await mf.dispatchFetch(url, {
          method: req.method,
          headers,
          body: req.method === "GET" || req.method === "HEAD" ? undefined : body,
        });
        const outHeaders = {};
        for (const [k, v] of workerRes.headers) {
          outHeaders[k] = v;
        }
        const payload = Buffer.from(await workerRes.arrayBuffer());
        const path = new URL(url).pathname;
        playerHeaders.set(path, workerRes.headers.get("cache-control"));
        if (path === "/try/player/apps/switchback-web.wasm" && (++moduleRequests === 1 || staleOnly)) {
          res.writeHead(200, { "content-type": "application/wasm", "cache-control": "no-store" });
          res.end(stale);
          return;
        }
        res.writeHead(workerRes.status, outHeaders);
        res.end(payload);
      } catch (err) {
        res.writeHead(500);
        res.end(String(err));
      }
    });
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    const base = `http://127.0.0.1:${server.address().port}`;

    chrome = launchChrome(userData);
    const wsUrl = await chrome.ready;
    browser = await cdpConnect(wsUrl);
    const { targetInfos } = await browser.call("Target.getTargets");
    const pageTarget = targetInfos.find((i) => i.type === "page") ?? targetInfos[0];
    const pageWs = wsUrl.replace(/\/devtools\/browser\/.*$/, `/devtools/page/${pageTarget.targetId}`);
    page = await cdpConnect(pageWs);

    await page.call("Runtime.enable");
    await page.call("Page.enable");
    await page.call("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });

    const pageErrors = [];
    wsHook: {
      const origOnEvent = page.events.push.bind(page.events);
      page.events.push = (ev) => {
        origOnEvent(ev);
        if (ev.method === "Runtime.exceptionThrown") {
          pageErrors.push(ev.params.exceptionDetails?.exception?.description || ev.params.exceptionDetails?.text || "exception");
        }
        if (ev.method === "Runtime.consoleAPICalled" && ev.params.type === "error") {
          pageErrors.push(ev.params.args?.map((a) => a.value ?? a.description).join(" "));
        }
      };
    }

    const evalJs = async (expression) => {
      const res = await page.call("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      if (res.exceptionDetails) throw new Error("Page eval error: " + JSON.stringify(res.exceptionDetails));
      return res.result?.value;
    };
    const waitFor = async (predicateExpr, timeoutMs = 8000) => {
      const deadline = Date.now() + timeoutMs;
      while (Date.now() < deadline) {
        if (await evalJs(predicateExpr)) return;
        await new Promise((r) => setTimeout(r, 40));
      }
      const diag = await evalJs('({ state: document.body?.dataset?.state, status: document.getElementById("status")?.textContent, verifyStatus: document.getElementById("replay-verify-status")?.textContent, verifyState: document.getElementById("replay-verify-status")?.dataset?.verifyState, body: document.body?.innerText?.slice(0, 300), href: location.href })').catch(() => null);
      throw new Error("Timed out waiting for: " + predicateExpr + " diag=" + JSON.stringify(diag) + " errors=" + JSON.stringify(pageErrors));
    };

    // 1. Open player in real Chrome at 390x844
    await page.call("Page.navigate", { url: `${base}/try/player/?app=switchback` });
    await waitFor('document.body?.dataset?.state === "ready"');

    assert.equal(moduleRequests, 2, "one stale response followed by one matching retry");
    assert.equal(playerHeaders.get("/try/player/catalog.json"), "no-cache");
    assert.equal(playerHeaders.get("/try/player/apps/switchback-web.wasm"), "no-cache");

    // Seed protected id-launchpad-device key to assert Clear Cache leaves it untouched
    await evalJs('localStorage.setItem("id-launchpad-device", "chrome-device-secret")');

    // Check narrow layout overflow and touch-target height >= 44px
    const layoutCheck = await evalJs(`(() => {
      // Direct games start in the play view. Open Options as a player would.
      document.getElementById("cabinet-tools").click();
      document.getElementById("replay-panel").open = true;
      document.getElementById("cache-panel").open = true;
      const targets = [...document.querySelectorAll("#replay-panel button, #replay-panel select, #replay-panel input, #cache-panel button")];
      const overflow = document.documentElement.scrollWidth > window.innerWidth;
      const visible = targets.filter(el => el.offsetParent);
      const minH = Math.min(...visible.map(el => el.getBoundingClientRect().height));
      const panels = new Set(visible.map(el => el.closest("details").id));
      return { overflow, minH, panels: [...panels] };
    })()`);
    assert.equal(layoutCheck.overflow, false, "390px viewport must not overflow");
    assert.ok(layoutCheck.panels.includes("replay-panel") && layoutCheck.panels.includes("cache-panel"),
      "Options must expose both replay and cache controls");
    assert.ok(layoutCheck.minH >= 44, `Touch targets must be >= 44px (got ${layoutCheck.minH})`);

    await evalJs('document.getElementById("cabinet-tools").click()');
    await evalJs('if (document.getElementById("pause").textContent !== "Pause") document.getElementById("pause").click()');

    // 2. Drive pause -> #step (next_tick) -> resume -> restart (without page reload!)
    const navCountBefore = await evalJs('performance.getEntriesByType("navigation").length');
    const holdCountBefore = await evalJs('document.querySelectorAll("#keys button[data-hold]").length');
    assert.ok(holdCountBefore > 0, "BLOCKING-B: switchback must mount installHold data-hold buttons on boot");
    // R2-BUG-1: wait for at least one auto-play tick, then click #step while playing
    await waitFor('JSON.parse(document.getElementById("records").textContent || "{}").steps >= 1');
    await evalJs('document.getElementById("step").click()');
    assert.equal(await evalJs('document.getElementById("pause").textContent'), "Resume");
    await evalJs('document.getElementById("step").click()'); // additional next_tick while paused
    assert.equal(await evalJs('document.getElementById("pause").textContent'), "Resume");

    await evalJs('document.getElementById("restart").click()');
    await waitFor('document.getElementById("replay-source").options.length >= 2');
    const navCountAfter = await evalJs('performance.getEntriesByType("navigation").length');
    assert.equal(navCountAfter, navCountBefore, "Solo playable #restart must NOT reload the page");
    assert.equal(await evalJs('document.getElementById("pause").textContent'), "Pause", "BLOCKING-4: timed midway #restart must stay unpaused");
    const holdCountAfter = await evalJs('document.querySelectorAll("#keys button[data-hold]").length');
    assert.equal(holdCountAfter, holdCountBefore, "BLOCKING-B: #restart must preserve installHold data-hold buttons");

    // 3. Load the archived run (captured with #step-while-playing!) in Replay Viewer and verify deterministically in real Chrome
    await evalJs(`(() => {
      const sel = document.getElementById("replay-source");
      sel.selectedIndex = 1;
      document.getElementById("replay-load").click();
    })()`);
    await waitFor('document.getElementById("replay-verify-status")?.dataset?.verifyState === "verified"');
    const verifyMsg = await evalJs('document.getElementById("replay-verify-status").textContent');
    assert.match(verifyMsg, /^Verified · \d+ updates/);
    assert.equal(await evalJs('document.getElementById("replay-banner").hidden'), false);

    // F-04: Play -> Pause toggles #replay-play.textContent back to "Play"
    await evalJs('document.getElementById("replay-play").click()');
    assert.equal(await evalJs('document.getElementById("replay-play").textContent'), "Pause");
    await evalJs('document.getElementById("replay-play").click()');
    assert.equal(await evalJs('document.getElementById("replay-play").textContent'), "Play");

    // F-05: Active Replay Mode blocks #step, #pause, #restart, #line submit, and surface keydown
    const beforeReplayState = await evalJs(`(async () => {
      const db = await new Promise((res, rej) => { const r = indexedDB.open("id-runs-v1", 1); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error); });
      const runs = await new Promise((res) => { const tx = db.transaction("runs", "readonly"); const g = tx.objectStore("runs").getAll(); tx.oncomplete = () => { db.close(); res(g.result); }; });
      const live = runs.filter(r => r.frames?.at(-1)?.kind !== "end").sort((a, b) => b.updatedAt - a.updatedAt)[0];
      return { records: document.getElementById("records").textContent, liveFrames: live?.frames?.length ?? 0, liveOpt: document.getElementById("replay-source").options[0]?.textContent || "" };
    })()`);
    await evalJs(`(() => {
      document.getElementById("step").click();
      document.getElementById("pause").click();
      document.getElementById("restart").click();
      document.getElementById("command").value = "blocked-input";
      document.getElementById("line").dispatchEvent(new Event("submit", { cancelable: true }));
      document.getElementById("surface").dispatchEvent(new KeyboardEvent("keydown", { key: "w", bubbles: true, cancelable: true }));
    })()`);
    await new Promise((r) => setTimeout(r, 120));
    const duringReplayState = await evalJs(`(async () => {
      const db = await new Promise((res, rej) => { const r = indexedDB.open("id-runs-v1", 1); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error); });
      const runs = await new Promise((res) => { const tx = db.transaction("runs", "readonly"); const g = tx.objectStore("runs").getAll(); tx.oncomplete = () => { db.close(); res(g.result); }; });
      const live = runs.filter(r => r.frames?.at(-1)?.kind !== "end").sort((a, b) => b.updatedAt - a.updatedAt)[0];
      return { records: document.getElementById("records").textContent, liveFrames: live?.frames?.length ?? 0, liveOpt: document.getElementById("replay-source").options[0]?.textContent || "" };
    })()`);
    assert.equal(duringReplayState.records, beforeReplayState.records, "F-05: background live game must not mutate during Replay Mode");
    assert.equal(duringReplayState.liveFrames, beforeReplayState.liveFrames, "F-05: active live run frame count must not grow during Replay Mode");
    assert.equal(duringReplayState.liveOpt, beforeReplayState.liveOpt, "F-05: live run selector text must not change during Replay Mode");
    await evalJs('document.getElementById("replay-exit").click()');
    assert.equal(await evalJs('document.getElementById("replay-banner").hidden'), true);

    // 4. Sign in via Ed25519 in browser, upload the archived run to /try/runs/*, then open /try/runs/:id?format=html in Chrome!
    const uploadedRunId = await evalJs(`(async () => {
      const origin = location.origin;
      const auth = (op, body) => fetch(origin + "/try/store/auth", {
        method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ op, ...body }),
      }).then(r => r.json());
      const { ticket, options } = await auth("key", {});
      const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
      const id = Array.from(new Uint8Array(await crypto.subtle.exportKey("raw", keys.publicKey)), b => b.toString(16).padStart(2, "0")).join("");
      const sig = Array.from(new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(options.challenge))), b => b.toString(16).padStart(2, "0")).join("");
      const finish = await fetch(origin + "/try/store/auth", {
        method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ op: "finish", ticket, response: { id, signature: sig } }),
      });
      if (!finish.ok) throw new Error("auth finish failed: " + finish.status);

      const db = await new Promise((res, rej) => { const r = indexedDB.open("id-runs-v1", 1); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error); });
      const runs = await new Promise((res) => { const tx = db.transaction("runs", "readonly"); const g = tx.objectStore("runs").getAll(); tx.oncomplete = () => { db.close(); res(g.result); }; });
      const target = runs.find(r => r.frames?.at(-1)?.kind === "end");
      const header = { ...target.header, consent: { privateArchive: true, publicGraph: true } };
      const rs = await fetch(origin + "/try/runs/start", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(header) });
      if (!rs.ok) throw new Error("runs start failed: " + rs.status + " " + await rs.text());
      const rf = await fetch(origin + "/try/runs/" + target.runId + "/frames", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ frames: target.frames }) });
      if (!rf.ok) throw new Error("runs frames failed: " + rf.status + " " + await rf.text());
      return target.runId;
    })()`);
    assert.ok(uploadedRunId);

    // 5. The current profile can verify a clean cache on a shared browser.
    const otherDraft = "id-activity/v1/rally/u-" + "b".repeat(64);
    await evalJs('localStorage.setItem(' + JSON.stringify(otherDraft) + ', "another profile")');
    await evalJs('window.confirm = () => true; document.getElementById("cache-clear").click()');
    await waitFor('document.getElementById("cache-status").textContent.includes("0 B verified")');
    assert.equal(await evalJs('localStorage.getItem("id-launchpad-device")'), "chrome-device-secret");

    assert.equal(await evalJs('localStorage.getItem(' + JSON.stringify(otherDraft) + ')'), "another profile");

    // F-06: Submitting non-timed input after Clear Cache saves cleanly with zero conflict error
    await evalJs(`(() => {
      document.getElementById("command").value = "probe-move";
      document.getElementById("line").dispatchEvent(new Event("submit", { cancelable: true }));
    })()`);
    await new Promise((r) => setTimeout(r, 150));
    const actAfter = await evalJs('({ text: document.getElementById("activity")?.textContent || "", unsaved: document.getElementById("activity")?.classList?.contains("unsaved") || false })');
    assert.equal(actAfter.unsaved, false, `F-06: activity autosave must not fail after Clear Cache (got ${JSON.stringify(actAfter)})`);
    assert.doesNotMatch(actAfter.text, /Another tab changed this save/);

    // R2-BUG-2 / BLOCKING-C: Reloading with an active id-activity/v1 autosave marks restoredFromSnapshot:true (no "State diverged at update 0")
    await page.call("Page.navigate", { url: `${base}/try/player/?app=switchback` });
    await waitFor('document.body?.dataset?.state === "ready"');
    const reloadCheck = await evalJs(`(async () => {
      document.getElementById("replay-panel").open = true;
      document.getElementById("replay-source").selectedIndex = 0;
      document.getElementById("replay-load").click();
      return true;
    })()`);
    assert.equal(reloadCheck, true);
    await waitFor('Boolean(document.getElementById("replay-verify-status")?.dataset?.verifyState)');
    const reloadVerify = await evalJs('({ state: document.getElementById("replay-verify-status").dataset.verifyState, text: document.getElementById("replay-verify-status").textContent, frame0: JSON.parse(document.getElementById("replay-frame-detail").textContent || "{}") })');
    assert.notEqual(reloadVerify.state, "diverged", `R2-BUG-2: reloaded autosave must not diverge (${JSON.stringify(reloadVerify)})`);
    assert.equal(reloadVerify.state, "ok");
    assert.match(reloadVerify.text, /continuation/i, `R2-BUG-2: expected continuation status text, got ${JSON.stringify(reloadVerify)}`);
    assert.equal(reloadVerify.frame0?.payload?.restoredFromSnapshot, true, "R2-BUG-2: start frame after autosave reload must set restoredFromSnapshot: true");

    // R3-BUG-1: deferred schedule alarm firing after #replay-exit via rawApp.sendHostEvent MUST NOT crash ("Invalid input seat")
    await evalJs(`(() => {
      const key = Object.keys(localStorage).find((k) => k.startsWith("id-activity/v1/switchback"));
      if (!key) throw new Error("Missing switchback activity key: " + JSON.stringify(Object.keys(localStorage)));
      const saved = JSON.parse(localStorage.getItem(key));
      saved.alarms = [["deferred-1", Date.now() + 450]];
      localStorage.setItem(key, JSON.stringify(saved));
    })()`);
    await page.call("Page.navigate", { url: `${base}/try/player/?app=switchback` });
    await waitFor('document.body?.dataset?.state === "ready"');
    await evalJs(`(() => {
      document.getElementById("replay-panel").open = true;
      document.getElementById("replay-source").selectedIndex = 0;
      document.getElementById("replay-load").click();
    })()`);
    await waitFor('document.getElementById("replay-banner")?.hidden === false');
    await new Promise((r) => setTimeout(r, 600));
    await evalJs('document.getElementById("replay-exit").click()');
    await waitFor(`(async () => {
      const db = await new Promise((res, rej) => { const r = indexedDB.open("id-runs-v1", 1); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error); });
      const runs = await new Promise((res) => { const tx = db.transaction("runs", "readonly"); const g = tx.objectStore("runs").getAll(); tx.oncomplete = () => { db.close(); res(g.result); }; });
      const live = runs.filter(r => r.frames?.at(-1)?.kind !== "end").sort((a, b) => b.updatedAt - a.updatedAt)[0];
      return Boolean(live?.frames?.some(f => f.kind === "host_event" && f.seat === 0 && f.payload?.event?.cap === "schedule" && f.payload?.event?.id === "deferred-1"));
    })()`);
    const alarmDiag = await evalJs('({ state: document.body.dataset.state, controlsHidden: document.getElementById("controls").hidden, status: document.getElementById("status").textContent })');
    assert.equal(alarmDiag.state, "ready", `R3-BUG-1: deferred alarm must not crash app (${JSON.stringify(alarmDiag)})`);
    assert.equal(alarmDiag.controlsHidden, false, `R3-BUG-1: #controls must remain visible (${JSON.stringify(alarmDiag)})`);
    assert.doesNotMatch(alarmDiag.status, /Invalid input seat/);

    // 6. The current app has since changed. The standalone viewer must load
    // the original digest without using a mutable app path.
    writeFileSync(join(playerDir, "apps/switchback-web.wasm"), Buffer.from("not the archived release"));
    await page.call("Page.navigate", { url: `${base}/try/runs/${uploadedRunId}?format=html` });
    await waitFor('document.getElementById("replay-verify-status")?.dataset?.verifyState === "verified"');
    const standaloneMsg = await evalJs('document.getElementById("replay-verify-status").textContent');
    assert.match(standaloneMsg, /^Verified · \d+ updates/);
    // R5-CHAL2-STANDALONE-CHROME: failed export on standalone page preserves verifyState === "verified"
    const standaloneExportErr = await evalJs(`(async () => {
      const orig = URL.createObjectURL;
      URL.createObjectURL = () => { throw new Error("standalone export boom"); };
      try {
        await document.getElementById("replay-export-json").onclick();
        const el = document.getElementById("replay-verify-status");
        return { state: el.dataset.verifyState, text: el.textContent };
      } finally {
        URL.createObjectURL = orig;
      }
    })()`);
    assert.equal(standaloneExportErr.state, "verified", `R5-CHAL2-STANDALONE-CHROME: ${JSON.stringify(standaloneExportErr)}`);
    assert.match(standaloneExportErr.text, /standalone export boom/);
    const beforeMismatch = moduleRequests;
    staleOnly = true;
    await page.call("Page.navigate", { url: base + "/try/player/?app=switchback" });
    await waitFor('document.body?.dataset?.state === "error"');
    assert.match(await evalJs('document.getElementById("status").textContent'), /does not match the catalog/);
    assert.equal(moduleRequests - beforeMismatch, 2, "persistent mismatch stops after one retry");
    assert.deepEqual(pageErrors, [], "Zero runtime exceptions in real Chrome");
  },
);

test("Oracle: real Chrome notebook preserves DOM/draft on #replay-exit (R5-CHAL2-NB-DOM-LOST) and rotates runSession on Run all (R5-CHAL2-NB-STALE-GUEST)",
  { skip: !chromePath },
  async (t) => {
    const stage = mkdtempSync(join(tmpdir(), "m2a-chrome-nb-stage-"));
    const userData = mkdtempSync(join(tmpdir(), "m2a-chrome-prof-"));
    let chrome = null;
    let browser = null;
    let page = null;
    let server = null;
    t.after(async () => {
      try { page?.close(); } catch {}
      try { browser?.close(); } catch {}
      await chrome?.close();
      try { server?.close(); } catch {}
      rmSync(stage, { recursive: true, force: true });
      // Chrome can still be writing its profile while it exits.
      rmSync(userData, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    });

    const tryRoot = join(stage, "try");
    const playerDir = join(tryRoot, "player");
    mkdirSync(join(playerDir, "apps"), { recursive: true });
    cpSync("player", playerDir, { recursive: true });
    cpSync("community", join(tryRoot, "community"), { recursive: true });
    cpSync("graph", join(tryRoot, "graph"), { recursive: true });
    mkdirSync(join(tryRoot, "src"), { recursive: true });
    cpSync(join("src", "ui-layout-prefs.mjs"), join(tryRoot, "src", "ui-layout-prefs.mjs"));
    mkdirSync(join(tryRoot, "platforms"), { recursive: true });
    for (const file of ["diagnostics-panel.mjs", "notices-panel.mjs", "system-registry.mjs", "first-load-notice.mjs"]) {
      cpSync(join("platforms", file), join(tryRoot, "platforms", file));
    }
    for (const file of ["renderer.mjs", "runtime.mjs", "live-session.mjs", "run-replay.mjs", "midway.mjs", "styles.css"]) {
      cpSync(join("../id/examples/roc-web-wasm/web", file), join(playerDir, file));
    }
    // Wrap runtime.mjs only inside the temp stage dir to expose a synthetic NB1 guest
    // while leaving player.mjs, notebook.mjs, and replay-viewer.mjs 100% unmodified.
    const realRuntime = readFileSync(join(playerDir, "runtime.mjs"), "utf8");
    writeFileSync(join(playerDir, "real-runtime.mjs"), realRuntime);
    writeFileSync(join(playerDir, "runtime.mjs"), `
export * from "./real-runtime.mjs";
window.__nbInsts = window.__nbInsts || [];
function makeNbGuest() {
  let state = {
    v: "NB1",
    mode: "roclet",
    cells: [{ id: "cell_1", cell_type: "code", source: "1 + 1", deps: [] }],
    steps: 0,
    last_reply: "INIT",
    stdio_lines: ["INIT"],
  };
  const inst = {
    snapshot() { return JSON.stringify(state); },
    restore(s) { state = JSON.parse(s); },
    update(_seat, cmd) { state = { ...state, steps: state.steps + 1, last_reply: String(cmd) }; },
    updateBytes(_seat, bytes) { state = { ...state, steps: state.steps + 1, last_reply: String(bytes?.length ?? 0) }; },
    sendHostEvent() {},
    reset() { state = { ...state, steps: 0 }; },
    configure() {},
    capabilities() { return []; },
    tickIntervals() { return []; },
    players() { return { min: 1, max: 1 }; },
    abiVersion() { return 1; },
    lastError() { return ""; },
    layout() { return this.view(); },
    wantsRaw() { return '{"subscribe":[],"requests":[]}'; },
    wants() { return { subscribe: [], requests: [] }; },
    records() {
      return {
        steps: state.steps,
        cycle_detected: false,
        cycle_nodes: [],
        execution_order: state.cells.filter((c) => c.cell_type === "code").map((c) => c.id),
        cells: state.cells.map((c) => ({ id: c.id, outputs: [] })),
        last_reply: state.last_reply,
        stdio_lines: state.stdio_lines,
      };
    },
    recordsRaw() { return JSON.stringify(this.records()); },
    view() { return JSON.stringify({ kind: "text", text: "nb steps=" + state.steps + " cells=" + state.cells.length }); },
  };
  window.__nbInsts.push(inst);
  return inst;
}
export const WebWasmApp = {
  async instantiate() { return makeNbGuest(); },
};
`);
    const dummyWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
    const wasmSha = await computeWasmSha256(dummyWasm);
    writeFileSync(join(playerDir, "apps/notebook-web.wasm"), dummyWasm);
    writeFileSync(
      join(playerDir, "catalog.json"),
      JSON.stringify([{ id: "notebook", title: "Notebook", version: "0.1.0", platforms: ["Web"], permissions: [], wasmSha256: wasmSha }]),
    );

    const mime = {
      ".html": "text/html; charset=utf-8",
      ".mjs": "text/javascript; charset=utf-8",
      ".css": "text/css; charset=utf-8",
      ".json": "application/json; charset=utf-8",
      ".wasm": "application/wasm",
    };
    server = http.createServer((req, res) => {
      const p = new URL(req.url, "http://127.0.0.1").pathname;
      const filePath = join(stage, p.endsWith("/") ? p + "index.html" : p);
      if (!existsSync(filePath)) {
        res.writeHead(404);
        res.end("Not found");
        return;
      }
      const ext = filePath.slice(filePath.lastIndexOf("."));
      res.writeHead(200, { "content-type": mime[ext] || "application/octet-stream" });
      res.end(readFileSync(filePath));
    });
    await new Promise((r) => server.listen(0, "127.0.0.1", r));
    const base = `http://127.0.0.1:${server.address().port}`;

    chrome = launchChrome(userData);
    const wsUrl = await chrome.ready;
    browser = await cdpConnect(wsUrl);
    const { targetId } = await browser.call("Target.createTarget", { url: `${base}/try/player/?app=notebook` });
    const { result: targets } = await fetch(`http://${new URL(wsUrl).host}/json/list`).then((r) => r.json().then((result) => ({ result })));
    const pageTarget = targets.find((x) => x.id === targetId);
    page = await cdpConnect(pageTarget.webSocketDebuggerUrl);
    await page.call("Runtime.enable");
    await page.call("Page.enable");
    await page.call("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });

    const pageErrors = [];
    page.events.push = (ev) => {
      if (ev.method === "Runtime.exceptionThrown") pageErrors.push(ev.params.exceptionDetails?.exception?.description || ev.params.exceptionDetails?.text || "exception");
      return Array.prototype.push.call(page.events, ev);
    };
    const evalJs = async (expr) => {
      const { result, exceptionDetails } = await page.call("Runtime.evaluate", {
        expression: expr,
        awaitPromise: true,
        returnByValue: true,
      });
      if (exceptionDetails) throw new Error(exceptionDetails.text + ": " + (exceptionDetails.exception?.description || ""));
      return result?.value;
    };
    const waitFor = async (expr, timeoutMs = 15000) => {
      const deadline = Date.now() + timeoutMs;
      while (Date.now() < deadline) {
        try {
          if (await evalJs(expr)) return;
        } catch {}
        await new Promise((r) => setTimeout(r, 80));
      }
      const diag = await evalJs('({ state: document.body?.dataset?.state, status: document.getElementById("status")?.textContent })').catch((e) => String(e));
      throw new Error(`Timed out waiting for: ${expr} (diag=${JSON.stringify(diag)}, errors=${JSON.stringify(pageErrors)})`);
    };

    await waitFor('document.body?.dataset?.state === "ready" && Boolean(document.querySelector(".nb-editor textarea"))');

    // Edit cell to create unsaved draft before entering Replay Mode
    await evalJs(`(() => {
      const ta = document.querySelector(".nb-editor textarea");
      ta.value = "99 + 1";
      ta.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    assert.equal(await evalJs('document.getElementById("surface").dataset.unsaved'), "true");

    // Enter Replay Mode -> replay view renders onto #surface and detaches .nb-editor
    await evalJs(`(() => {
      document.getElementById("replay-panel").open = true;
      document.getElementById("replay-source").selectedIndex = 0;
      document.getElementById("replay-load").click();
    })()`);
    await waitFor('document.getElementById("replay-banner")?.hidden === false');
    assert.equal(await evalJs('Boolean(document.querySelector(".nb-editor"))'), false);

    // Exit Replay Mode -> R5-CHAL2-NB-DOM-LOST: .nb-editor re-attaches with unsaved draft intact
    await evalJs('document.getElementById("replay-exit").click()');
    await waitFor('Boolean(document.querySelector(".nb-editor textarea"))');
    const afterExit = await evalJs(`({
      unsaved: document.getElementById("surface").dataset.unsaved,
      nbSurface: document.getElementById("surface").classList.contains("nb-surface"),
      draft: document.querySelector(".nb-editor textarea").value,
    })`);
    assert.equal(afterExit.unsaved, "true");
    assert.equal(afterExit.nbSurface, true);
    assert.equal(afterExit.draft, "99 + 1");

    // Click Run all (notebookEditor.replace) -> R5-CHAL2-NB-STALE-GUEST: rotates runSession to new guest
    const beforeInstCount = await evalJs("window.__nbInsts.length");
    await evalJs('[...document.querySelectorAll(".nb-editor button")].find((b) => b.textContent === "Run all").click()');
    await waitFor(`window.__nbInsts.length > ${beforeInstCount} && !document.querySelector(".nb-editor")?.classList?.contains("nb-pending")`);
    const replacedIdx = await evalJs("window.__nbInsts.length - 1");

    // Drive 65 updates through #command so checkpointStride=64 fires on the replaced notebook instance
    await evalJs(`(() => {
      for (let i = 0; i < 65; i++) {
        document.getElementById("command").value = "step-" + i;
        document.getElementById("line").dispatchEvent(new Event("submit", { cancelable: true }));
      }
    })()`);
    await waitFor(`(async () => {
      const db = await new Promise((res, rej) => { const r = indexedDB.open("id-runs-v1", 1); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error); });
      const runs = await new Promise((res) => { const tx = db.transaction("runs", "readonly"); const g = tx.objectStore("runs").getAll(); tx.oncomplete = () => { db.close(); res(g.result); }; });
      const live = runs.filter(r => r.frames?.at(-1)?.kind !== "end").sort((a, b) => b.updatedAt - a.updatedAt)[0];
      return Boolean(live?.frames?.length >= 66);
    })()`);
    const nbAudit = await evalJs(`(async () => {
      const db = await new Promise((res, rej) => { const r = indexedDB.open("id-runs-v1", 1); r.onsuccess = () => res(r.result); r.onerror = () => rej(r.error); });
      const runs = await new Promise((res) => { const tx = db.transaction("runs", "readonly"); const g = tx.objectStore("runs").getAll(); tx.oncomplete = () => { db.close(); res(g.result); }; });
      const live = runs.filter(r => r.frames?.at(-1)?.kind !== "end").sort((a, b) => b.updatedAt - a.updatedAt)[0];
      const archived = runs.filter(r => r.frames?.at(-1)?.payload?.reason === "notebook_replace");
      const out = {
        livePayload: live?.frames?.[0]?.payload || null,
        archivedCount: archived.length,
        archivedEndReason: archived[0]?.frames?.at(-1)?.payload?.reason || null,
        newInstSteps: window.__nbInsts[${replacedIdx}].records().steps,
        origInstSteps: window.__nbInsts[0].records().steps,
      };
      document.getElementById("replay-panel").open = true;
      document.getElementById("replay-source").selectedIndex = 0;
      document.getElementById("replay-load").click();
      return out;
    })()`);
    assert.equal(nbAudit.livePayload?.restoredFromSnapshot, true, JSON.stringify(nbAudit));
    assert.equal(nbAudit.livePayload?.notebookReplace, true, JSON.stringify(nbAudit));
    assert.equal(nbAudit.archivedCount >= 1, true, JSON.stringify(nbAudit));
    assert.equal(nbAudit.origInstSteps, 0);
    assert.equal(nbAudit.newInstSteps, 66);

    await waitFor('Boolean(document.getElementById("replay-verify-status")?.dataset?.verifyState)');
    const verifyAfterReplace = await evalJs('({ state: document.getElementById("replay-verify-status").dataset.verifyState, text: document.getElementById("replay-verify-status").textContent })');
    assert.notEqual(verifyAfterReplace.state, "diverged", JSON.stringify(verifyAfterReplace));
    assert.equal(verifyAfterReplace.state, "ok", JSON.stringify(verifyAfterReplace));
    assert.match(verifyAfterReplace.text, /continuation/i);
    assert.deepEqual(pageErrors, [], "Zero runtime exceptions in real Chrome notebook test");
  },
);

