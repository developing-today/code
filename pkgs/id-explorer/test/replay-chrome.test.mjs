// Real headless Google Chrome (CDP over Node 22 WebSocket) browser test
// against staged player/, replay-viewer.mjs, replay.css, and Miniflare workerd /try/runs/*.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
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

const chromePath = [process.env.CHROME_BIN, "/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"]
  .find((p) => p && existsSync(p));

async function cdpConnect(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", reject, { once: true });
  });
  let seq = 0;
  const pending = new Map();
  const events = [];
  ws.addEventListener("message", (msg) => {
    const data = JSON.parse(msg.data);
    if (data.id && pending.has(data.id)) {
      const { resolve, reject } = pending.get(data.id);
      pending.delete(data.id);
      if (data.error) reject(new Error(data.error.message));
      else resolve(data.result);
    } else if (data.method) {
      events.push(data);
    }
  });
  const call = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = ++seq;
      pending.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });
  return { call, events, close: () => ws.close() };
}

test("Oracle: real Chrome drives staged player.mjs, #step next_tick, playable #restart, Replay Viewer, Clear Cache, and /try/runs/:id?format=html",
  { skip: !chromePath },
  async (t) => {
    const stage = mkdtempSync(join(tmpdir(), "m2a-chrome-stage-"));
    const userData = mkdtempSync(join(tmpdir(), "m2a-chrome-prof-"));
    let chrome = null;
    let chromeExited = null;
    let browser = null;
    let page = null;
    let server = null;
    let mf = null;
    t.after(async () => {
      try { page?.close(); } catch {}
      try { browser?.close(); } catch {}
      if (chrome && chrome.exitCode === null && chrome.signalCode === null) {
        try { chrome.kill("SIGKILL"); } catch {}
        await chromeExited;
      }
      try { server?.close(); } catch {}
      try { await mf?.dispose(); } catch {}
      rmSync(stage, { recursive: true, force: true });
      rmSync(userData, { recursive: true, force: true });
    });

    const wasmBytes = buildSyntheticRocWasmBytes();
    const wasmSha = await computeWasmSha256(wasmBytes);
    const tryRoot = join(stage, "try");
    const playerDir = join(tryRoot, "player");
    mkdirSync(join(playerDir, "apps"), { recursive: true });
    cpSync("player", playerDir, { recursive: true });
    cpSync("community", join(tryRoot, "community"), { recursive: true });
    for (const file of ["renderer.mjs", "runtime.mjs", "live-session.mjs", "midway.mjs", "styles.css"]) {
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

    server = http.createServer(async (req, res) => {
      try {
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
        res.writeHead(workerRes.status, outHeaders);
        res.end(Buffer.from(await workerRes.arrayBuffer()));
      } catch (err) {
        res.writeHead(500);
        res.end(String(err));
      }
    });
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    const base = `http://127.0.0.1:${server.address().port}`;

    chrome = spawn(chromePath, [
      "--headless=new",
      "--no-sandbox",
      "--disable-gpu",
      "--remote-debugging-port=0",
      `--user-data-dir=${userData}`,
      "about:blank",
    ], { stdio: ["ignore", "pipe", "pipe"] });
    chromeExited = new Promise((resolve) => {
      if (chrome.exitCode !== null || chrome.signalCode !== null) return resolve();
      chrome.once("exit", resolve);
      chrome.once("error", resolve);
    });

    const wsUrl = await new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("Chrome CDP timeout")), 10000);
      let buf = "";
      const onData = (chunk) => {
        buf += chunk.toString();
        const m = buf.match(/DevTools listening on (ws:\/\/[^\s]+)/);
        if (m) {
          clearTimeout(timer);
          resolve(m[1]);
        }
      };
      chrome.stderr.on("data", onData);
      chrome.stdout.on("data", onData);
    });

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

    // Seed protected id-launchpad-device key to assert Clear Cache leaves it untouched
    await evalJs('localStorage.setItem("id-launchpad-device", "chrome-device-secret")');

    // Check narrow layout overflow and touch-target height >= 44px
    const layoutCheck = await evalJs(`(() => {
      const overflow = document.documentElement.scrollWidth > window.innerWidth;
      document.getElementById("replay-panel").open = true;
      document.getElementById("cache-panel").open = true;
      const targets = [...document.querySelectorAll("#replay-panel button, #replay-panel select, #replay-panel input, #cache-panel button")];
      const minH = targets.reduce((m, el) => el.offsetParent ? Math.min(m, el.getBoundingClientRect().height) : m, Infinity);
      return { overflow, minH, count: targets.length };
    })()`);
    assert.equal(layoutCheck.overflow, false, "390px viewport must not overflow");
    assert.ok(layoutCheck.minH >= 44, `Touch targets must be >= 44px (got ${layoutCheck.minH})`);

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

    // 5. Clear Cache in real Chrome (mock confirm -> true) -> verifies 0 B readback & id-launchpad-device intact
    await evalJs('window.confirm = () => true; document.getElementById("cache-clear").click()');
    await waitFor('document.getElementById("cache-status").textContent.includes("0 B verified")');
    assert.equal(await evalJs('localStorage.getItem("id-launchpad-device")'), "chrome-device-secret");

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

    // 6. Navigate to /try/runs/:id?format=html in real Chrome
    await page.call("Page.navigate", { url: `${base}/try/runs/${uploadedRunId}?format=html` });
    await waitFor('document.getElementById("replay-verify-status")?.dataset?.verifyState === "verified"');
    const standaloneMsg = await evalJs('document.getElementById("replay-verify-status").textContent');
    assert.match(standaloneMsg, /^Verified · \d+ updates/);
    assert.deepEqual(pageErrors, [], "Zero runtime exceptions in real Chrome");
  },
);
