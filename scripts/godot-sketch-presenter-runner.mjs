// Operator CLI contract: no arguments; check before imports or side effects.
if (process.argv.length !== 2) {
  console.error("Usage: node scripts/godot-sketch-presenter-runner.mjs (no arguments)");
  process.exit(2);
}
// Playwright protocol debugging may echo addInitScript arguments. Disable it
// before importing the library; the credential is injected only in memory.
delete process.env.DEBUG;
delete process.env.PWDEBUG;
delete process.env.NODE_DEBUG;
const { chromium } = await import("playwright");
const { spawn } = await import("node:child_process");
const { createServer, request } = await import("node:http");
const { readFile, writeFile, mkdir } = await import("node:fs/promises");
const { resolve, extname, sep } = await import("node:path");
const { websocketMetadata } = await import("./godot-websocket-metadata.mjs");
const { webDiagnostic } = await import("./godot-web-diagnostics.mjs");
const { upstreamWebSocketHeaders } = await import("./godot-websocket-proxy.mjs");
const tmp = process.env.ID_GODOT_SMOKE_TMP;
const exportRoot = process.env.ID_GODOT_EXPORT_DIR ?? `${tmp}/export`;
const capability = process.env.ID_WORLD_CAPABILITY;
const upstream = new URL(process.env.ID_WORLD_WS_URL);
const world = process.env.ID_WORLD_NAME;
const fixture = JSON.parse(process.env.ID_GODOT_HOST_REPORT);
if (!tmp || !capability || !world) throw new Error("presenter fixture environment is incomplete");
const markers = ["Sketch Canvas", "visible=0", "tombstones=0", "outcome=init"];
const expectedFailure = process.env.ID_GODOT_EXPECT_FAILURE === "1";
const receipt = { oracle: "unchanged Sketch host snapshot and initial view markers, read back from drawn RichTextLabel", engine: "4.7.2.stable.official.ed1daf0bf", desktop: null, web: null };
function validate(result) {
  if (!result || result.drawn !== true || !/^[0-9a-f]{64}$/.test(result.active_module_hash) ||
      result.active_module_hash !== fixture.active_module_hash ||
      result.snapshot?.world_id !== fixture.snapshot.world_id ||
      !Number.isInteger(result.snapshot?.current_sequence) ||
      result.snapshot.current_sequence < fixture.snapshot.current_sequence ||
      typeof result.view_text !== "string" || !markers.every(marker => result.view_text.includes(marker))) {
    throw new Error("scene result did not satisfy the host/drawn-text oracle");
  }
  // Never serialize an untrusted result wholesale (or leak a capability echoed
  // by a faulty scene). Receipts contain only the explicit safe result schema.
  const safe = { active_module_hash: result.active_module_hash,
    snapshot: { world_id: result.snapshot.world_id, current_sequence: result.snapshot.current_sequence },
    view_text: result.view_text, drawn: true, markers };
  if (JSON.stringify(safe).includes(capability)) throw new Error("scene result contains credential material");
  return safe;
}
function nativeScene() {
  return new Promise((done, reject) => {
    const child = spawn("xvfb-run", ["-a", "-s", "-screen 0 1280x720x24", `${exportRoot}/id-godot-shell.x86_64`,
      "--rendering-method", "gl_compatibility", "--audio-driver", "Dummy"], {
      env: { ...process.env, ID_GODOT_SMOKE: "1", LIBGL_ALWAYS_SOFTWARE: "1" },
      stdio: ["ignore", "pipe", "pipe"], detached: true,
    });
    let output = "";
    let tooMuch = false;
    const capture = chunk => {
      // Keep runtime output in memory only, even on timeout/failure.
      if (output.length + chunk.length > 1_000_000) tooMuch = true;
      else output += chunk.toString();
    };
    child.stdout.on("data", capture);
    child.stderr.on("data", capture);
    let timedOut = false;
    const timer = setTimeout(() => {
      timedOut = true;
      try { process.kill(-child.pid, "SIGKILL"); } catch {}
    }, 35_000);
    child.on("error", () => { clearTimeout(timer); reject(new Error("desktop process could not start")); });
    child.on("close", code => {
      clearTimeout(timer);
      // Fixed schema only: diagnose startup/admission without forwarding logs.
      let preflight;
      try { preflight = JSON.parse(output.split(/\r?\n/).find(line => line.startsWith("ID_GODOT_PREFLIGHT "))?.slice("ID_GODOT_PREFLIGHT ".length)); } catch {}
      const httpStatus = Number.isInteger(preflight?.http_status) ? preflight.http_status : null;
      console.log("ID_GODOT_NATIVE_DIAGNOSTIC " + JSON.stringify({
        preflight_hash_valid: /^ID_GODOT_HASH_VALID$/m.test(output), join_sent: /^ID_GODOT_JOIN_SENT$/m.test(output),
        preflight_http_status: httpStatus, display_error: /Xvfb failed|Failed to open display|cannot open display/i.test(output),
        expected_failure: expectedFailure, exit_code: code, timed_out: timedOut,
        output_overflow: tooMuch, script_error: /SCRIPT ERROR|Parse Error/i.test(output),
        missing_library: /error while loading shared libraries/i.test(output),
        result_seen: /^ID_GODOT_RESULT /m.test(output), refusal_seen: /^ID_GODOT_REFUSAL /m.test(output),
        frame_types: [...output.matchAll(/^ID_GODOT_FRAME (error|snapshot|view|event|reply)$/gm)].map(match => match[1]),
      }));
      if (tooMuch || /SCRIPT ERROR|Parse Error|error while loading shared libraries/i.test(output)) {
        return reject(new Error("desktop runtime/import failure (raw output intentionally withheld)"));
      }
      const line = output.split(/\r?\n/).find(line => line.startsWith("ID_GODOT_RESULT "));
      if (expectedFailure) {
        if (line) return reject(new Error("negative desktop regression unexpectedly produced a drawn result"));
        const refusal = output.split(/\r?\n/).find(line => line.startsWith("ID_GODOT_REFUSAL "));
        let record;
        try { record = JSON.parse(refusal?.slice("ID_GODOT_REFUSAL ".length)); } catch {}
        if (timedOut || code !== 0 || record?.reason !== "host-error" || record.snapshot_received !== false) {
          return reject(new Error("negative desktop regression did not observe host refusal before snapshot admission"));
        }
        return done({ expected_failure: true, reason: "host refused missing-hash join; no snapshot or drawn result", snapshot_received: false });
      }
      if (timedOut || code !== 0 || !line) return reject(new Error("desktop scene did not return a drawn result"));
      try { done(validate(JSON.parse(line.slice("ID_GODOT_RESULT ".length)))); }
      catch { reject(new Error("desktop result failed the drawn-text oracle")); }
    });
  });
}
// Same-origin API/WS proxy avoids browser CORS without changing host policy.
// No request bodies, headers or URLs containing credentials are persisted.
const webRoot = resolve(exportRoot, "web");
const server = createServer(async (req, res) => {
  if (req.url?.startsWith("/api/world/current-release?")) {
    const target = new URL(req.url, `http://${upstream.host}`);
    const proxy = request(target, { method: "GET", headers: { authorization: req.headers.authorization ?? "" } }, response => {
      res.writeHead(response.statusCode ?? 502, { "content-type": "application/json" });
      response.pipe(res);
    });
    proxy.on("error", () => { res.writeHead(502); res.end(); });
    proxy.end();
    return;
  }
  try {
    const pathname = new URL(req.url, "http://localhost").pathname;
    const file = resolve(webRoot, `.${pathname === "/" ? "/index.html" : pathname}`);
    if (!file.startsWith(webRoot + sep)) { res.writeHead(403); res.end(); return; }
    const mime = { ".html": "text/html", ".js": "application/javascript", ".wasm": "application/wasm", ".pck": "application/octet-stream", ".png": "image/png" };
    res.writeHead(200, { "content-type": mime[extname(file)] ?? "application/octet-stream" });
    res.end(await readFile(file));
  } catch { res.writeHead(404); res.end(); }
});
const nativeWire = { outbound: websocketMetadata(), inbound: websocketMetadata(), upgraded: false, closed: false };
const webWire = { upgrade_received: false, path_rejected: false, origin_rejected: false,
  upstream_upgraded: false, upstream_status: null, proxy_error: false };
let nativePhase = false;
let webPhase = false;
let expectedBrowserHost = null;
const sockets = new Set();
server.on("connection", socket => { sockets.add(socket); socket.on("close", () => sockets.delete(socket)); });
server.on("upgrade", (req, socket, head) => {
  if (webPhase) webWire.upgrade_received = true;
  if (req.url !== "/ws/world") {
    if (webPhase) webWire.path_rejected = true;
    socket.destroy(); return;
  }
  const headers = upstreamWebSocketHeaders(req.headers, upstream.host, webPhase ? expectedBrowserHost : null);
  if (headers === null) {
    if (webPhase) webWire.origin_rejected = true;
    socket.destroy(); return;
  }
  const proxy = request({ hostname: upstream.hostname, port: upstream.port, path: upstream.pathname, headers });
  proxy.on("upgrade", (response, peer, peerHead) => {
    if (webPhase) {
      webWire.upstream_upgraded = response.statusCode === 101;
      webWire.upstream_status = Number.isInteger(response.statusCode) ? response.statusCode : null;
    }
    sockets.add(peer); peer.on("close", () => sockets.delete(peer));
    socket.write(`HTTP/1.1 ${response.statusCode} Switching Protocols\r\n`);
    for (const [key, value] of Object.entries(response.headers)) socket.write(`${key}: ${value}\r\n`);
    socket.write("\r\n");
    if (nativePhase) {
      nativeWire.upgraded = true;
      nativeWire.inbound.observe(peerHead);
      nativeWire.outbound.observe(head);
      peer.on("data", chunk => nativeWire.inbound.observe(chunk));
      socket.on("data", chunk => nativeWire.outbound.observe(chunk));
      peer.on("close", () => { nativeWire.closed = true; });
    }
    if (peerHead.length) socket.write(peerHead);
    if (head.length) peer.write(head);
    peer.pipe(socket).pipe(peer);
    socket.on("error", () => peer.destroy()); peer.on("error", () => socket.destroy());
    socket.on("close", () => peer.destroy()); peer.on("close", () => socket.destroy());
  });
  proxy.on("error", () => {
    if (webPhase) webWire.proxy_error = true;
    socket.destroy();
  });
  proxy.on("response", response => {
    if (webPhase) webWire.upstream_status = Number.isInteger(response.statusCode) ? response.statusCode : null;
    socket.destroy();
  });
  proxy.end();
});
let browser;
let stage = "desktop scene";
try {
  await new Promise(done => server.listen(0, "127.0.0.1", done));
  const port = server.address().port;
  expectedBrowserHost = `127.0.0.1:${port}`;
  // Use the same transparent proxy as the Web scene. Native config remains
  // environment-only, and the observer cannot alter forwarded bytes.
  const originalUrl = process.env.ID_WORLD_WS_URL;
  process.env.ID_WORLD_WS_URL = `ws://127.0.0.1:${port}/ws/world`;
  nativePhase = true;
  try { receipt.desktop = await nativeScene(); }
  finally {
    process.env.ID_WORLD_WS_URL = originalUrl;
    nativePhase = false;
    console.log("ID_GODOT_NATIVE_WIRE " + JSON.stringify({ upgraded: nativeWire.upgraded,
      closed: nativeWire.closed, outbound: nativeWire.outbound.report, inbound: nativeWire.inbound.report }));
  }
  stage = "browser launch";
  webPhase = true;
  browser = await chromium.launch({ headless: true, args: ["--no-sandbox", "--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"] });
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  const protocol = { join_sent: false, join_hash_present: false, missing_hash: false,
    refused: false, snapshot: false, view: false };
  const webDiagnostics = { preflight_status: null, page_errors: 0, request_failures: 0,
    presenter_preflight_result: null, presenter_preflight_status: null, presenter_hash_valid: false,
    connect_result: null, peer_state: null, peer_packets: null, peer_close_code: null, join_marker: false,
    frame_error: false, frame_snapshot: false, frame_view: false,
    upgrade_received: false, path_rejected: false, upstream_upgraded: false,
    upstream_status: null, proxy_error: false };
  page.on("pageerror", () => { webDiagnostics.page_errors += 1; });
  page.on("requestfailed", () => { webDiagnostics.request_failures += 1; });
  page.on("console", message => {
    const text = message.text();
    if (text === "ID_GODOT_WEB_HASH_VALID") webDiagnostics.presenter_hash_valid = true;
    else if (text === "ID_GODOT_WEB_JOIN_SENT") webDiagnostics.join_marker = true;
    else if (text === "ID_GODOT_WEB_FRAME error") webDiagnostics.frame_error = true;
    else if (text === "ID_GODOT_WEB_FRAME snapshot") webDiagnostics.frame_snapshot = true;
    else if (text === "ID_GODOT_WEB_FRAME view") webDiagnostics.frame_view = true;
    else if (text.startsWith("ID_GODOT_WEB_PREFLIGHT ")) {
      try {
        const marker = JSON.parse(text.slice("ID_GODOT_WEB_PREFLIGHT ".length));
        if (Number.isInteger(marker.result)) webDiagnostics.presenter_preflight_result = marker.result;
        if (Number.isInteger(marker.http_status)) webDiagnostics.presenter_preflight_status = marker.http_status;
      } catch {}
    } else if (text.startsWith("ID_GODOT_WEB_CONNECT_RESULT ")) {
      const value = Number(text.slice("ID_GODOT_WEB_CONNECT_RESULT ".length));
      if (Number.isInteger(value) && value >= 0 && value <= 255) webDiagnostics.connect_result = value;
    } else if (text.startsWith("ID_GODOT_WEB_PEER_STATE ")) {
      const values = text.slice("ID_GODOT_WEB_PEER_STATE ".length).split(" ").map(Number);
      if (values.length === 3 && Number.isInteger(values[0]) && values[0] >= 0 && values[0] <= 3 &&
          Number.isInteger(values[1]) && values[1] >= 0 && values[1] <= 4096 &&
          Number.isInteger(values[2]) && values[2] >= -2 && values[2] <= 65_535) {
        webDiagnostics.peer_state = values[0];
        webDiagnostics.peer_packets = values[1];
        webDiagnostics.peer_close_code = values[2];
      }
    }
  });
  page.on("response", response => {
    try {
      if (new URL(response.url()).pathname === "/api/world/current-release") {
        webDiagnostics.preflight_status = response.status();
      }
    } catch {}
  });
  page.on("websocket", socket => {
    socket.on("framesent", event => {
      try {
        const frame = JSON.parse(String(event.payload));
        if (frame.type === "join") {
          protocol.join_sent = true;
          protocol.join_hash_present = typeof frame.expected_module_hash === "string" &&
            /^[0-9a-f]{64}$/.test(frame.expected_module_hash);
          protocol.missing_hash = !("expected_module_hash" in frame);
        }
      } catch {}
    });
    socket.on("framereceived", event => {
      try {
        const frame = JSON.parse(String(event.payload));
        if (frame.type === "error") protocol.refused = true;
        if (frame.type === "snapshot") protocol.snapshot = true;
        if (frame.type === "view") protocol.view = true;
      } catch {}
    });
  });
  await page.addInitScript(config => { window.__ID_GODOT_SMOKE = config; }, {
    url: `ws://127.0.0.1:${port}/ws/world`, capability, world,
  });
  stage = "Web scene startup";
  await page.goto(`http://127.0.0.1:${port}/`, { waitUntil: "load" });
  // Scene _ready consumes/deletes the runtime configuration. A browser startup
  // or script-import failure must not count as the expected negative result.
  await page.waitForFunction(() => window.__ID_GODOT_SMOKE === undefined, undefined, { timeout: 35_000 });
  const smokeConfigConsumed = true;
  stage = "Web drawn result";
  let result;
  try {
    await page.waitForFunction(() => window.__ID_GODOT_RESULT !== undefined, undefined, { timeout: 35_000 });
    result = await page.evaluate(() => window.__ID_GODOT_RESULT);
  } catch {
    console.log("ID_GODOT_WEB_DIAGNOSTIC " + JSON.stringify(
      webDiagnostic(protocol, { ...webDiagnostics, ...webWire }, smokeConfigConsumed, false)));
    if (!expectedFailure) throw new Error("Web scene did not return a drawn result");
  }
  if (expectedFailure) {
    if (result !== undefined || !protocol.join_sent || !protocol.missing_hash || !protocol.refused || protocol.snapshot) {
      throw new Error("negative Web regression did not demonstrate a refused missing-hash join");
    }
    receipt.web = { expected_failure: true, reason: "missing-hash join refused; no snapshot or drawn result", protocol };
  } else receipt.web = validate(result);
  const out = resolve("fleet-output/godot-sketch-presenter-smoke");
  await mkdir(out, { recursive: true });
  const json = JSON.stringify(receipt, null, 2) + "\n";
  if (json.includes(capability)) throw new Error("receipt contains credential material");
  await writeFile(`${out}/${expectedFailure ? "missing-hash" : "receipt"}.json`, json, { mode: 0o644 });
  console.log(json);
} catch {
  // Playwright exceptions can include injected script arguments. Do not print
  // exception objects, traces, browser console output or raw native logs.
  console.error(`godot-sketch-presenter-smoke: ${stage} oracle failed; raw runtime diagnostics withheld`);
  process.exitCode = 1;
} finally {
  for (const socket of sockets) socket.destroy();
  server.closeAllConnections?.();
  server.close();
  if (browser) {
    let cleanupTimer;
    const closeResult = await Promise.race([
      browser.close().then(() => true),
      new Promise(resolve => { cleanupTimer = setTimeout(() => resolve(false), 15_000); }),
    ]);
    clearTimeout(cleanupTimer);
    if (!closeResult) {
      console.error("godot-sketch-presenter-smoke: browser cleanup timed out");
      process.exit(1);
    }
  }
}
