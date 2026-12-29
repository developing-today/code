import { spawn } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { extname, join, posix, relative, resolve, sep } from "node:path";
import {
  ID_EXPLORER_ROOT,
  REPO_ROOT,
  loadPlaywright,
  resolveBrowserExecutable,
  resolveConfig,
  resolveIdBinary,
  resolveWranglerPackage,
} from "./env.mjs";
import { MissingArtifactError, ProtocolViolationError, TimeoutError } from "./oracles.mjs";

const MIME_TYPES = Object.freeze({
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json; charset=utf-8",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".webmanifest": "application/manifest+json",
  ".txt": "text/plain; charset=utf-8",
});

const ALLOWED_LOCAL_SUBDIRS = new Set([
  "super",
  "store",
  "community",
  "pages",
  "graph",
  "tables",
  "realms",
  "player",
  "garden",
  "services",
  "starter",
]);

function isWithin(base, target) {
  return target === base || target.startsWith(base.endsWith(sep) ? base : base + sep);
}

function isRegularFile(path) {
  try {
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

export function requireLiveOrMiniflareTarget(config) {
  const cfg = config ?? resolveConfig();
  if (cfg.target === "live") {
    if (!cfg.liveUrl) {
      throw new Error("Super E2E live target missing SUPER_E2E_LIVE_URL");
    }
    return cfg;
  }
  if (cfg.baseUrl || cfg.bootMiniflare) {
    return cfg;
  }
  throw new Error(
    "Super E2E target missing: set SUPER_E2E_BASE_URL or SUPER_E2E_BOOT=miniflare (or --target live)",
  );
}

export function isBlockedLocalRelFile(relFile) {
  const normalized = posix
    .normalize(String(relFile).replaceAll("\\", "/").replace(/\/+/g, "/"))
    .replace(/^\/+/, "")
    .replace(/\/+$/, "");
  const lower = normalized.toLowerCase();
  return (
    lower.endsWith(".test.mjs") ||
    lower === "super/shop-server.mjs" ||
    lower === "super/places-server.mjs" ||
    lower === "super/world.mjs"
  );
}

async function resolveLocalAsset(pathname, esbuild, bundleCache) {
  if (!pathname.startsWith("/try/")) return null;
  const rel = pathname.slice("/try/".length);
  const relFile = rel === "" ? "index.html" : rel.endsWith("/") ? rel + "index.html" : rel;
  if (isBlockedLocalRelFile(relFile)) return null;

  // 1. Prefer real built/try assets if staged.
  const builtDir = resolve(ID_EXPLORER_ROOT, "built/try");
  if (existsSync(builtDir)) {
    const builtPath = resolve(builtDir, relFile);
    if (
      isWithin(builtDir, builtPath) &&
      !isBlockedLocalRelFile(relative(builtDir, builtPath).replaceAll(sep, "/")) &&
      isRegularFile(builtPath)
    ) {
      return { body: await readFile(builtPath), ext: extname(builtPath) };
    }
  }

  // 2. Virtualized / source-mapped routes when built/ is absent in a clean worktree.
  // Map the browser platform modules used by Super and the Player.
  if (
    relFile === "platforms/first-load-notice.mjs" ||
    relFile === "platforms/notices-panel.mjs" ||
    relFile === "platforms/system-registry.mjs" ||
    relFile === "platforms/diagnostics-panel.mjs" ||
    /^platforms\/notices\/[a-z0-9-]+\.json$/.test(relFile)
  ) {
    const p = resolve(ID_EXPLORER_ROOT, relFile);
    if (isRegularFile(p)) return { body: await readFile(p), ext: extname(p) };
  }
  if (relFile === "runtime.mjs" || relFile === "store/runtime.mjs" || relFile === "player/runtime.mjs") {
    const p = resolve(REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web/runtime.mjs");
    if (isRegularFile(p)) return { body: await readFile(p), ext: ".mjs" };
  }
  if (
    relFile === "player/renderer.mjs" ||
    relFile === "player/midway.mjs" ||
    relFile === "player/live-session.mjs" ||
    relFile === "player/run-replay.mjs" ||
    relFile === "player/styles.css"
  ) {
    const p = resolve(REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web", relFile.slice("player/".length));
    if (isRegularFile(p)) return { body: await readFile(p), ext: extname(p) };
  }
  if (relFile === "live/run-replay.mjs") {
    const p = resolve(REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web/run-replay.mjs");
    if (isRegularFile(p)) return { body: await readFile(p), ext: ".mjs" };
  }
  if (relFile === "player/replay-library.mjs") {
    const p = resolve(ID_EXPLORER_ROOT, "src/replay-library.mjs");
    if (isRegularFile(p)) return { body: await readFile(p), ext: ".mjs" };
  }
  if (relFile === "player/catalog.json") {
    const packagedPath = resolve(ID_EXPLORER_ROOT, "src/packaged.json");
    if (existsSync(packagedPath)) {
      const raw = JSON.parse(readFileSync(packagedPath, "utf8"));
      return {
        body: Buffer.from(JSON.stringify(raw.filter((x) => !x.service))),
        ext: ".json",
      };
    }
  }

  // Esbuild bundles matching build-starter.sh
  const esbuildBundles = {
    "pages/app.mjs": {
      entry: "pages/app.mjs",
      external: ["../community/people.mjs", "../player/club/identity.mjs"],
    },
    "graph/pack.mjs": { entry: "graph/pack.mjs", external: [] },
    "graph/app.mjs": { entry: "graph/app.mjs", external: [] },
    "player/replay-graph.mjs": { entry: "graph/remote.mjs", external: [] },
    "player/replay-inspect.mjs": {
      stdin: { contents: 'export { inspect } from "./src/run-evidence.mjs"', resolveDir: ID_EXPLORER_ROOT },
      external: [],
    },
  };
  if (Object.hasOwn(esbuildBundles, relFile)) {
    if (!bundleCache.has(relFile)) {
      const spec = esbuildBundles[relFile];
      const { outputFiles } = await esbuild.build({
        ...(spec.stdin ? { stdin: spec.stdin } : { entryPoints: [resolve(ID_EXPLORER_ROOT, spec.entry)] }),
        bundle: true,
        format: "esm",
        write: false,
        external: spec.external,
      });
      bundleCache.set(relFile, Buffer.from(outputFiles[0].contents));
    }
    return { body: bundleCache.get(relFile), ext: ".mjs" };
  }

  // Root /try/* maps to starter/* if present
  if (!relFile.includes("/")) {
    const starterDir = resolve(ID_EXPLORER_ROOT, "starter");
    const starterFile = resolve(starterDir, relFile);
    if (
      isWithin(starterDir, starterFile) &&
      !isBlockedLocalRelFile(relative(starterDir, starterFile).replaceAll(sep, "/")) &&
      isRegularFile(starterFile)
    ) {
      return { body: await readFile(starterFile), ext: extname(starterFile) };
    }
    return null;
  }

  // Allowlist only real browser app subdirectories (never serve package.json, test/, src/, node_modules/).
  const topDir = relFile.split("/")[0];
  if (!ALLOWED_LOCAL_SUBDIRS.has(topDir)) {
    return null;
  }
  const subdirBase = resolve(ID_EXPLORER_ROOT, topDir);
  const direct = resolve(ID_EXPLORER_ROOT, relFile);
  if (
    isWithin(subdirBase, direct) &&
    !isBlockedLocalRelFile(relative(ID_EXPLORER_ROOT, direct).replaceAll(sep, "/")) &&
    isRegularFile(direct)
  ) {
    return { body: await readFile(direct), ext: extname(direct) };
  }
  return null;
}

export async function bootMiniflareLaunchpad(opts = {}) {
  const esbuild = resolveWranglerPackage("esbuild");
  const { Miniflare, convertV4MiniflareOptions } = resolveWranglerPackage("miniflare");
  const { Agent, fetch: undiciFetch, WebSocket: UndiciWebSocket } = resolveWranglerPackage("undici");

  const { outputFiles } = await esbuild.build({
    stdin: {
      contents: `
        export { default } from "./src/public.ts";
        import { PublicLaunchpad as Catalog } from "./src/public.ts";
        import { runServices } from "./src/run-evidence.mjs";
        export class PublicLaunchpad extends Catalog {
          constructor(state, env) {
            const fixtureEnv = { ...env };
            super(state, fixtureEnv);
            this.fixtureEnv = fixtureEnv;
            this.catalogStorage = state.id.toString() === env.STORE.idFromName("catalog").toString()
              ? state.storage : undefined;
          }
          fetch(request) {
            const url = new URL(request.url);
            // This optional issuer exists only in the loopback Miniflare harness.
            if (this.fixtureEnv.SUPER_E2E_REPLAY_ISSUER && this.catalogStorage &&
                url.hostname === "127.0.0.1" && !this.fixtureEnv.RUN_SERVICES) {
              this.fixtureEnv.RUN_SERVICES = runServices(this.catalogStorage, this.fixtureEnv.PACKAGES, url.origin);
            }
            return super.fetch(request);
          }
        }
        export { SuperWorld } from "./super/world.mjs";
      `,
      sourcefile: "super-e2e-worker-entry.ts",
      resolveDir: ID_EXPLORER_ROOT,
    },
    bundle: true,
    write: false,
    format: "esm",
    target: "es2022",
    external: ["cloudflare:*", "node:*"],
  });

  const ownTempDir = !opts.persistDir;
  const persistDir = opts.persistDir || (await mkdtemp(join(tmpdir(), "super-e2e-mf-")));
  const bundleCache = new Map();

  const starterHandler = async (request) => {
    const url = new URL(request.url);
    try {
      const asset = await resolveLocalAsset(url.pathname, esbuild, bundleCache);
      if (!asset) {
        return new Response("Not found", { status: 404 });
      }
      return new Response(asset.body, {
        status: 200,
        headers: {
          "content-type": MIME_TYPES[asset.ext] || "application/octet-stream",
        },
      });
    } catch (err) {
      return new Response(`Asset error: ${err.message}`, { status: 500 });
    }
  };

  const mfOptions = {
    host: "127.0.0.1",
    port: opts.port ?? 0,
    https: opts.https ?? true,
    cf: {},
    resourcePersistencePath: persistDir,
    isolatedResourcePersistencePath: persistDir,
    durableObjectsPersist: persistDir,
    d1Persist: persistDir,
    r2Persist: persistDir,
    workers: [
      {
        name: "launchpad",
        modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
        compatibilityDate: "2026-10-01",
        compatibilityFlags: ["nodejs_compat"],
        bindings: {
          VERSION: opts.version || "super-e2e-local",
          SUPER_E2E_REPLAY_ISSUER: Boolean(opts.localReplayIssuer),
          ...(opts.bindings || {}),
        },
        durableObjects: {
          STORE: { className: "PublicLaunchpad", useSQLite: true },
          SUPER_WORLD: { className: "SuperWorld", useSQLite: true },
        },
        serviceBindings: { STARTER: starterHandler },
        d1Databases: { GRAPH: opts.d1Name || "super-e2e-graph" },
        r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
        ...(opts.outboundService ? { outboundService: opts.outboundService } : {}),
      },
    ],
  };

  let mf;
  let tlsDispatcher;
  let port;
  let origin;
  try {
    mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(mfOptions) : mfOptions);
    const ready = await mf.ready;
    port = ready.port || Number(ready.url?.port);
    const proto = mfOptions.https ? "https" : "http";
    origin = `${proto}://127.0.0.1:${port}`;
    tlsDispatcher = new Agent({ connect: { rejectUnauthorized: false } });
  } catch (err) {
    if (mf) await mf.dispose().catch(() => {});
    if (tlsDispatcher) await tlsDispatcher.close().catch(() => {});
    if (ownTempDir) await rm(persistDir, { recursive: true, force: true }).catch(() => {});
    throw err;
  }

  const openSockets = new Set();
  let disposed = false;

  const target = {
    kind: "miniflare",
    mf,
    port,
    origin,
    url: origin,
    persistDir,
    tlsDispatcher,
    undiciFetch,
    UndiciWebSocket,
    openSockets,
    dispatchFetch(input, init) {
      const targetUrl = input.startsWith("http") ? input : origin + (input.startsWith("/") ? input : "/" + input);
      return mf.dispatchFetch(targetUrl, init);
    },
    async dispose({ keepPersistDir = false } = {}) {
      if (disposed) return;
      disposed = true;
      for (const ws of openSockets) {
        try {
          ws.close(1000, "harness dispose");
        } catch {
          // already closed
        }
      }
      openSockets.clear();
      try {
        await mf.dispose();
      } finally {
        try {
          await tlsDispatcher.close();
        } finally {
          if (ownTempDir && !keepPersistDir) {
            await rm(persistDir, { recursive: true, force: true }).catch(() => {});
          }
        }
      }
    },
  };
  return target;
}

export function externalHttpTarget(baseUrl, kind = "local") {
  const origin = String(baseUrl).replace(/\/+$/, "");
  if (!/^https?:\/\//i.test(origin)) {
    throw new Error(`Invalid target baseUrl '${baseUrl}': expected http(s)://...`);
  }
  const { Agent, fetch: undiciFetch, WebSocket: UndiciWebSocket } = resolveWranglerPackage("undici");
  const isLoopback = /^https?:\/\/(?:127\.0\.0\.1|localhost|\[::1\])(?::\d+)?$/i.test(origin);
  const tlsDispatcher = isLoopback ? new Agent({ connect: { rejectUnauthorized: false } }) : undefined;
  const openSockets = new Set();
  return {
    kind,
    origin,
    url: origin,
    tlsDispatcher,
    undiciFetch,
    UndiciWebSocket,
    openSockets,
    async dispose() {
      for (const ws of openSockets) {
        try {
          ws.close(1000, "harness dispose");
        } catch {
          // already closed
        }
      }
      openSockets.clear();
      if (tlsDispatcher) await tlsDispatcher.close();
    },
  };
}

export async function acquireTarget(overrides = {}) {
  const cfg = requireLiveOrMiniflareTarget(resolveConfig(overrides));
  if (cfg.target === "live") {
    return externalHttpTarget(cfg.liveUrl, "live");
  }
  if (cfg.baseUrl && !cfg.bootMiniflare) {
    return externalHttpTarget(cfg.baseUrl, cfg.target || "local");
  }
  return bootMiniflareLaunchpad(overrides);
}

export async function httpFetch(target, pathOrUrl, init = {}) {
  if (!target || !target.origin) {
    throw new Error("httpFetch requires a booted target from acquireTarget() or bootMiniflareLaunchpad()");
  }
  const fullUrl = pathOrUrl.startsWith("http")
    ? pathOrUrl
    : target.origin + (pathOrUrl.startsWith("/") ? pathOrUrl : "/" + pathOrUrl);
  const t0 = performance.now();
  let response;
  if (target.dispatchFetch && !init.viaNetwork) {
    response = await target.dispatchFetch(fullUrl, init);
  } else {
    const fetchFn = target.undiciFetch ?? globalThis.fetch;
    response = await fetchFn(fullUrl, {
      ...init,
      ...(target.tlsDispatcher ? { dispatcher: target.tlsDispatcher } : {}),
    });
  }
  const elapsedMs = performance.now() - t0;
  return Object.assign(response, { elapsedMs, requestUrl: fullUrl });
}

const MINIFLARE_CLIENT_IP_COUNTERS = new WeakMap();
const TEST_NET_PREFIXES = Object.freeze(["198.51.100", "203.0.113", "192.0.2"]);

function allocateTestClientIp(target) {
  const next = (MINIFLARE_CLIENT_IP_COUNTERS.get(target) ?? 0) + 1;
  const maxClients = TEST_NET_PREFIXES.length * 254;
  if (next > maxClients) {
    throw new Error(`Exhausted ${maxClients} synthetic RFC-5737 test client IPs for Miniflare target`);
  }
  MINIFLARE_CLIENT_IP_COUNTERS.set(target, next);
  const blockIdx = Math.floor((next - 1) / 254);
  const host = ((next - 1) % 254) + 1;
  return `${TEST_NET_PREFIXES[blockIdx]}.${host}`;
}

export async function signInLaunchpad(target, opts = {}) {
  const origin = opts.origin || target.origin;
  const clientIp =
    opts.clientIp !== undefined
      ? opts.clientIp
      : target?.kind === "miniflare"
        ? allocateTestClientIp(target)
        : null;
  const authPost = async (command) => {
    const headers = {
      origin,
      "content-type": "application/json",
    };
    if (clientIp) {
      headers["cf-connecting-ip"] = clientIp;
    }
    const res = await httpFetch(target, `${origin}/try/store/auth`, {
      method: "POST",
      viaNetwork: opts.viaNetwork,
      headers,
      body: JSON.stringify(command),
    });
    if (!res.ok) {
      throw new ProtocolViolationError(`/try/store/auth failed with HTTP ${res.status}: ${await res.text()}`);
    }
    return res;
  };

  const keyRes = await authPost({ op: "key" });
  const { ticket, options } = await keyRes.json();
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const rawPub = await crypto.subtle.exportKey("raw", keys.publicKey);
  const pubHex = Buffer.from(rawPub).toString("hex");
  const sig = await crypto.subtle.sign("Ed25519", keys.privateKey, Buffer.from(options.challenge));
  const sigHex = Buffer.from(sig).toString("hex");

  const finishRes = await authPost({
    op: "finish",
    ticket,
    response: { id: pubHex, signature: sigHex },
  });
  const setCookie = finishRes.headers.get("set-cookie");
  if (!setCookie) {
    throw new ProtocolViolationError("/try/store/auth finish did not return Set-Cookie");
  }
  const cookie = setCookie.split(";")[0];
  const eq = cookie.indexOf("=");
  const cookieName = cookie.slice(0, eq);
  const cookieValue = cookie.slice(eq + 1);
  return {
    actorId: `u-${pubHex}`,
    pubHex,
    cookie,
    cookieName,
    cookieValue,
    headers: { cookie, origin },
  };
}

export async function openWebSocket(target, pathOrUrl, opts = {}) {
  const origin = opts.origin || target.origin;
  const httpUrl = pathOrUrl.startsWith("http")
    ? pathOrUrl
    : origin + (pathOrUrl.startsWith("/") ? pathOrUrl : "/" + pathOrUrl);

  const headers = {
    Origin: origin,
    ...(opts.cookie ? { Cookie: opts.cookie } : {}),
    ...(opts.headers || {}),
  };

  let ws;
  let upgradeStatus = 101;
  const useDispatch = Boolean(target.dispatchFetch && opts.viaNetwork !== true && !opts.protocols);
  if (useDispatch) {
    const res = await target.dispatchFetch(httpUrl, {
      headers: {
        ...headers,
        Upgrade: "websocket",
      },
    });
    upgradeStatus = res.status;
    if (res.status !== 101 || !res.webSocket) {
      throw new ProtocolViolationError(`WebSocket upgrade to ${httpUrl} failed with HTTP ${res.status}: ${await res.text()}`, {
        status: res.status,
      });
    }
    ws = res.webSocket;
    ws.accept();
  } else {
    const wsUrl = httpUrl.replace(/^http(s?):/, "ws$1:");
    const WS = target.UndiciWebSocket ?? globalThis.WebSocket;
    ws = new WS(wsUrl, {
      ...(opts.protocols ? { protocols: opts.protocols } : {}),
      headers,
      ...(target.tlsDispatcher ? { dispatcher: target.tlsDispatcher } : {}),
    });
    await new Promise((resolveOpen, rejectOpen) => {
      let settled = false;
      const failAndClose = (err) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        try {
          ws.close();
        } catch {
          // already closing/closed
        }
        try {
          ws.terminate?.();
        } catch {
          // optional
        }
        rejectOpen(err);
      };
      const timer = setTimeout(
        () => failAndClose(new TimeoutError(`WebSocket connect timeout for ${wsUrl}`)),
        opts.timeoutMs ?? 8000,
      );
      ws.addEventListener("open", () => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        resolveOpen();
      });
      ws.addEventListener("error", (ev) => {
        failAndClose(new ProtocolViolationError(`WebSocket error connecting to ${wsUrl}: ${ev?.message || "error"}`));
      });
    });
  }

  target.openSockets?.add(ws);
  const queue = [];
  const waiters = [];
  const frames = [];
  let closed = null;
  const closeWaiters = [];

  ws.addEventListener("message", (event) => {
    const raw = event.data;
    const isBinary = typeof raw !== "string";
    let parsed = null;
    if (!isBinary) {
      try {
        parsed = JSON.parse(raw);
      } catch {
        parsed = null;
      }
    }
    const item = { raw, isBinary, json: parsed, receivedAt: performance.now() };
    frames.push(item);

    const idx = waiters.findIndex((w) => w.match(item));
    if (idx >= 0) {
      const [w] = waiters.splice(idx, 1);
      w.resolve(item);
    } else {
      queue.push(item);
    }
  });

  ws.addEventListener("close", (event) => {
    target.openSockets?.delete(ws);
    closed = { code: event.code, reason: event.reason || "" };
    for (const w of waiters.splice(0)) {
      w.reject(new ProtocolViolationError(`WebSocket closed (${closed.code}: ${closed.reason})`));
    }
    for (const cw of closeWaiters.splice(0)) {
      cw(closed);
    }
  });

  return {
    ws,
    upgradeStatus,
    frames,
    sendJson(obj) {
      ws.send(JSON.stringify(obj));
    },
    sendRaw(payload) {
      ws.send(payload);
    },
    nextFrame(predicate = () => true, timeoutMs = 6000) {
      const i = queue.findIndex(predicate);
      if (i >= 0) return Promise.resolve(queue.splice(i, 1)[0]);
      if (closed) {
        return Promise.reject(new ProtocolViolationError(`WebSocket already closed (${closed.code})`));
      }
      return new Promise((resolveMsg, rejectMsg) => {
        const timer = setTimeout(() => {
          const pos = waiters.findIndex((w) => w.timer === timer);
          if (pos >= 0) waiters.splice(pos, 1);
          rejectMsg(new TimeoutError(`Timed out awaiting WebSocket frame after ${timeoutMs}ms`));
        }, timeoutMs);
        waiters.push({
          timer,
          match: predicate,
          resolve(v) {
            clearTimeout(timer);
            resolveMsg(v);
          },
          reject(err) {
            clearTimeout(timer);
            rejectMsg(err);
          },
        });
      });
    },
    async nextJson(typeOrPred, timeoutMs = 6000) {
      const pred =
        typeof typeOrPred === "string"
          ? (f) => f.json && f.json.type === typeOrPred
          : typeof typeOrPred === "function"
            ? (f) => f.json && typeOrPred(f.json)
            : (f) => Boolean(f.json);
      const frame = await this.nextFrame(pred, timeoutMs);
      return frame.json;
    },
    waitForClose(timeoutMs = 5000) {
      if (closed) return Promise.resolve(closed);
      return new Promise((resolveClose, rejectClose) => {
        const timer = setTimeout(() => rejectClose(new TimeoutError("Timed out awaiting WebSocket close")), timeoutMs);
        closeWaiters.push((info) => {
          clearTimeout(timer);
          resolveClose(info);
        });
      });
    },
    close(code = 1000, reason = "done") {
      try {
        ws.close(code, reason);
      } catch {
        // ignore if already closing
      }
    },
  };
}

export async function openBrowserSession(target, opts = {}) {
  if (!target?.origin) {
    throw new Error("openBrowserSession requires a booted target with an origin URL");
  }
  const browserName = opts.browser || "chromium";
  const pw = await loadPlaywright(opts.playwrightCore);
  const launcher = pw[browserName];
  if (!launcher) {
    throw new MissingArtifactError(`Playwright driver does not export browser '${browserName}'`);
  }
  const executablePath = opts.executablePath ?? resolveBrowserExecutable(browserName);
  const launchOpts = {
    headless: opts.headless ?? true,
    ...(executablePath ? { executablePath } : {}),
  };
  if (browserName === "chromium") {
    launchOpts.args = ["--no-proxy-server", "--ignore-certificate-errors"];
  }

  const browser = await launcher.launch(launchOpts);
  try {
    const context = await browser.newContext({
      ignoreHTTPSErrors: true,
      serviceWorkers: opts.serviceWorkers ?? "block",
      viewport: opts.viewport ?? { width: 1280, height: 800 },
      isMobile: opts.isMobile ?? false,
      hasTouch: opts.hasTouch ?? false,
      reducedMotion: opts.reducedMotion ?? "no-preference",
      ...(opts.userAgent ? { userAgent: opts.userAgent } : {}),
    });

    if (opts.cookie) {
      const eq = opts.cookie.indexOf("=");
      await context.addCookies([
        {
          name: opts.cookie.slice(0, eq),
          value: opts.cookie.slice(eq + 1),
          url: target.origin + "/",
          secure: target.origin.startsWith("https://"),
          httpOnly: true,
          sameSite: "Strict",
        },
      ]);
    }

    const page = await context.newPage();
    page.setDefaultTimeout(opts.defaultTimeoutMs ?? 12000);
    const pageErrors = [];
    const consoleErrors = [];
    const failedAssets = [];
    page.on("pageerror", (err) => pageErrors.push(err.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") consoleErrors.push(msg.text());
    });
    page.on("response", (res) => {
      if (res.status() >= 400) {
        failedAssets.push({
          url: res.url(),
          status: res.status(),
          resourceType: res.request().resourceType(),
        });
      }
    });

    return {
      browser,
      context,
      page,
      pageErrors,
      consoleErrors,
      failedAssets,
      async goto(path = "/try/super/", waitOpts = { waitUntil: "domcontentloaded" }) {
        const dest = path.startsWith("http") ? path : target.origin + (path.startsWith("/") ? path : "/" + path);
        return page.goto(dest, waitOpts);
      },
      async setOffline(offline) {
        await context.setOffline(Boolean(offline));
      },
      async close() {
        await context.close().catch(() => {});
        await browser.close().catch(() => {});
      },
    };
  } catch (err) {
    await browser.close().catch(() => {});
    throw err;
  }
}

export async function runIdCli(args, opts = {}) {
  const effectiveEnv = opts.env ? { ...process.env, ...opts.env } : process.env;
  let bin;
  if (opts.bin !== undefined) {
    if (typeof opts.bin !== "string" || !opts.bin.trim()) {
      throw new Error("Explicit opts.bin must be a non-empty string");
    }
    bin = opts.bin;
  } else {
    bin = resolveIdBinary(opts.repoRoot || REPO_ROOT, effectiveEnv);
  }
  if (
    opts.stdin !== undefined &&
    opts.stdin !== null &&
    typeof opts.stdin !== "string" &&
    !(opts.stdin instanceof Uint8Array) &&
    !Buffer.isBuffer(opts.stdin)
  ) {
    throw new TypeError("opts.stdin must be a string, Uint8Array, Buffer, null, or undefined");
  }
  const timeoutMs = opts.timeoutMs ?? 30_000;
  return new Promise((resolveRun, rejectRun) => {
    const t0 = performance.now();
    const child = spawn(bin, args, {
      cwd: opts.cwd || REPO_ROOT,
      env: effectiveEnv,
      stdio: ["pipe", "pipe", "pipe"],
    });
    const stdoutChunks = [];
    const stderrChunks = [];
    let killed = false;
    const timer = setTimeout(() => {
      killed = true;
      child.kill("SIGKILL");
      rejectRun(new TimeoutError(`id ${args.join(" ")} timed out after ${timeoutMs}ms`));
    }, timeoutMs);

    let stdinErr = null;
    child.stdout.on("data", (c) => stdoutChunks.push(c));
    child.stderr.on("data", (c) => stderrChunks.push(c));
    child.stdin.on("error", (err) => {
      if (err.code !== "EPIPE" && err.code !== "ERR_STREAM_DESTROYED") {
        stdinErr = err;
      }
    });
    child.on("error", (err) => {
      clearTimeout(timer);
      rejectRun(err);
    });
    child.on("close", (code, signal) => {
      clearTimeout(timer);
      if (killed) return;
      if (stdinErr) {
        rejectRun(stdinErr);
        return;
      }
      const wallUs = (performance.now() - t0) * 1000;
      const stdoutBuf = Buffer.concat(stdoutChunks);
      const stderrBuf = Buffer.concat(stderrChunks);
      resolveRun({
        exitCode: code ?? -1,
        signal,
        stdout: stdoutBuf.toString("utf8"),
        stderr: stderrBuf.toString("utf8"),
        stdoutBuf,
        stderrBuf,
        wallUs,
      });
    });

    try {
      if (opts.stdin !== undefined && opts.stdin !== null) {
        child.stdin.write(opts.stdin);
      }
      child.stdin.end();
    } catch (err) {
      killed = true;
      clearTimeout(timer);
      child.kill("SIGKILL");
      rejectRun(err);
    }
  });
}
