import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  E2EAssertionError,
  MissingArtifactError,
  TimeoutError,
} from '../assertions.mjs';
import { buildToolchainEnv } from '../targets.mjs';
import { startMockHttpServer } from './http.mjs';

const CHROME_CANDIDATES = [
  () => process.env.CHROME_EXECUTABLE,
  () => '/usr/bin/google-chrome',
  () => '/usr/bin/google-chrome-stable',
  () => '/opt/ms-playwright/chromium-1255/chrome-linux64/chrome',
  () => '/opt/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-linux64/chrome-headless-shell',
];

/**
 * Locate an offline local Chrome/Chromium executable.
 */
export function findChromeExecutable() {
  for (const fn of CHROME_CANDIDATES) {
    const candidate = fn();
    if (candidate && fs.existsSync(candidate)) {
      return candidate;
    }
  }
  throw new MissingArtifactError('headless Chrome executable', '/usr/bin/google-chrome');
}

/**
 * Pick a short writable temp base for Chrome user-data-dir & TMPDIR so that
 * `<base>/e2e-chrome-dump-XXXXXX/t/com.google.Chrome.XXXXXX/SingletonSocket`
 * stays well below Linux's 107-byte AF_UNIX sun_path limit.
 */
function resolveShortChromeTmpBase() {
  const sysTmp = os.tmpdir();
  if (Buffer.byteLength(sysTmp, 'utf8') <= 24) {
    return sysTmp;
  }
  try {
    fs.accessSync('/tmp', fs.constants.W_OK | fs.constants.X_OK);
    return '/tmp';
  } catch {
    return sysTmp;
  }
}

class CdpSession {
  constructor(wsUrl) {
    this.wsUrl = wsUrl;
    this.ws = null;
    this.nextId = 1;
    this.pending = new Map();
    this.eventListeners = new Map();
    this.activeWaiters = new Set();
    this.pageErrors = [];
    this.consoleErrors = [];
    this.closed = false;
  }

  async connect(timeoutMs = 10000) {
    return new Promise((resolve, reject) => {
      const ws = new WebSocket(this.wsUrl);
      this.ws = ws;
      let settled = false;
      const timer = setTimeout(() => {
        if (settled) return;
        settled = true;
        reject(new TimeoutError(`CDP WebSocket connect (${this.wsUrl})`, timeoutMs));
        try { ws.close(); } catch { /* ignore */ }
      }, timeoutMs);

      ws.addEventListener('open', () => {
        if (settled) {
          try { ws.close(); } catch { /* ignore */ }
          return;
        }
        settled = true;
        clearTimeout(timer);
        resolve();
      }, { once: true });

      ws.addEventListener('error', (ev) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        reject(new E2EAssertionError(`CDP WebSocket error: ${ev.message || 'failed'}`));
      }, { once: true });

      ws.addEventListener('message', (ev) => {
        let msg;
        try {
          msg = JSON.parse(String(ev.data));
        } catch {
          return;
        }
        if (msg.id !== undefined) {
          const entry = this.pending.get(msg.id);
          if (entry) {
            this.pending.delete(msg.id);
            clearTimeout(entry.timer);
            if (msg.error) {
              entry.reject(new E2EAssertionError(`CDP ${entry.method} error: ${msg.error.message} (${msg.error.code})`));
            } else {
              entry.resolve(msg.result ?? {});
            }
          }
        } else if (msg.method) {
          if (msg.method === 'Runtime.exceptionThrown') {
            const desc = msg.params?.exceptionDetails?.exception?.description
              || msg.params?.exceptionDetails?.text
              || 'Uncaught exception';
            this.pageErrors.push(desc);
          } else if (msg.method === 'Runtime.consoleAPICalled' && msg.params?.type === 'error') {
            const text = (msg.params.args ?? []).map((a) => a.value ?? a.description ?? '').join(' ');
            this.consoleErrors.push(text);
          }
          const listeners = this.eventListeners.get(msg.method);
          if (listeners) {
            for (const fn of [...listeners]) {
              fn(msg.params ?? {});
            }
          }
        }
      });

      ws.addEventListener('close', () => {
        const wasClosed = this.closed;
        this.closed = true;
        for (const [, entry] of this.pending) {
          clearTimeout(entry.timer);
          entry.reject(new E2EAssertionError('CDP WebSocket closed while command pending'));
        }
        this.pending.clear();
        for (const waiter of [...this.activeWaiters]) {
          if (wasClosed) {
            waiter.cancel();
          } else {
            waiter.abort(new E2EAssertionError('CDP WebSocket closed while waiting for event'));
          }
        }
        this.activeWaiters.clear();
      });
    });
  }

  on(method, fn) {
    if (!this.eventListeners.has(method)) {
      this.eventListeners.set(method, new Set());
    }
    this.eventListeners.get(method).add(fn);
    return () => this.eventListeners.get(method)?.delete(fn);
  }

  createEventWaiter(method, timeoutMs = 15000) {
    let settled = false;
    let timer = null;
    let unsub = () => {};
    let rejectFn = null;

    const waiter = {
      promise: null,
      cancel() {
        if (settled) return;
        settled = true;
        if (timer !== null) {
          clearTimeout(timer);
          timer = null;
        }
        unsub();
        selfWaiters.delete(waiter);
      },
      abort(err) {
        if (settled) return;
        settled = true;
        if (timer !== null) {
          clearTimeout(timer);
          timer = null;
        }
        unsub();
        selfWaiters.delete(waiter);
        if (rejectFn) rejectFn(err);
      },
    };
    const selfWaiters = this.activeWaiters;

    waiter.promise = new Promise((resolve, reject) => {
      rejectFn = reject;
      unsub = this.on(method, (params) => {
        if (settled) return;
        settled = true;
        if (timer !== null) {
          clearTimeout(timer);
          timer = null;
        }
        unsub();
        selfWaiters.delete(waiter);
        resolve(params);
      });
      timer = setTimeout(() => {
        if (settled) return;
        settled = true;
        timer = null;
        unsub();
        selfWaiters.delete(waiter);
        reject(new TimeoutError(`CDP event ${method}`, timeoutMs));
      }, timeoutMs);
    });

    this.activeWaiters.add(waiter);
    return waiter;
  }

  waitForEvent(method, timeoutMs = 15000) {
    return this.createEventWaiter(method, timeoutMs).promise;
  }

  send(method, params = {}, timeoutMs = 15000) {
    if (this.closed || !this.ws) {
      return Promise.reject(new E2EAssertionError(`CDP session closed before sending ${method}`));
    }
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new TimeoutError(`CDP ${method}`, timeoutMs));
      }, timeoutMs);
      this.pending.set(id, { method, resolve, reject, timer });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }

  async close() {
    for (const waiter of [...this.activeWaiters]) {
      waiter.cancel();
    }
    this.activeWaiters.clear();
    for (const [, entry] of this.pending) {
      clearTimeout(entry.timer);
    }
    if (this.closed || !this.ws) return;
    this.closed = true;
    return new Promise((resolve) => {
      const t = setTimeout(resolve, 500);
      t.unref?.();
      this.ws.addEventListener('close', () => { clearTimeout(t); resolve(); }, { once: true });
      try { this.ws.close(); } catch { clearTimeout(t); resolve(); }
    });
  }
}

class PageController {
  constructor(cdp, targetId, debugPort) {
    this.cdp = cdp;
    this.targetId = targetId;
    this.debugPort = debugPort;
  }

  async init({ width = 1280, height = 800, mobile = false } = {}) {
    await this.cdp.send('Page.enable');
    await this.cdp.send('Runtime.enable');
    await this.setViewport(width, height, { mobile });
  }

  async setViewport(width, height, { deviceScaleFactor = 1, mobile = false } = {}) {
    // CRITICAL: mobile MUST default to false so Chrome does NOT trigger legacy
    // 980px desktop-fallback layout viewports on pages lacking <meta viewport>.
    await this.cdp.send('Emulation.setDeviceMetricsOverride', {
      width,
      height,
      deviceScaleFactor,
      mobile,
    });
  }

  async goto(url, { timeoutMs = 15000 } = {}) {
    const deadline = Date.now() + timeoutMs;
    const loadWaiter = this.cdp.createEventWaiter('Page.loadEventFired', timeoutMs);
    // Attach rejection handler immediately so a failed/timed-out Page.navigate
    // can NEVER trigger an UnhandledPromiseRejection!
    loadWaiter.promise.catch(() => {});
    try {
      const nav = await this.cdp.send('Page.navigate', { url }, timeoutMs);
      if (nav.errorText) {
        loadWaiter.cancel();
        throw new E2EAssertionError(`Navigation to ${url} failed: ${nav.errorText}`, {
          code: 'NAVIGATION_FAILED',
        });
      }
      await loadWaiter.promise;
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw new TimeoutError(`Navigation to ${url} exceeded timeout before readyState complete`, timeoutMs);
      }
      await this.waitForReadyStateComplete(remaining);
    } finally {
      loadWaiter.cancel();
    }
  }

  async waitForReadyStateComplete(timeoutMs = 10000) {
    const deadline = Date.now() + timeoutMs;
    while (true) {
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw new TimeoutError('waitForReadyStateComplete', timeoutMs);
      }
      const state = await this.evaluate('document.readyState', { timeoutMs: remaining });
      if (state === 'complete') return;
      const sleepMs = Math.min(25, Math.max(0, deadline - Date.now()));
      if (sleepMs <= 0) {
        throw new TimeoutError('waitForReadyStateComplete', timeoutMs);
      }
      await new Promise((r) => setTimeout(r, sleepMs));
    }
  }

  async setContent(html, { timeoutMs = 10000 } = {}) {
    const deadline = Date.now() + timeoutMs;
    const { frameTree } = await this.cdp.send('Page.getFrameTree', {}, timeoutMs);
    const rem1 = Math.max(1, deadline - Date.now());
    await this.cdp.send('Page.setDocumentContent', {
      frameId: frameTree.frame.id,
      html,
    }, rem1);
    const rem2 = Math.max(1, deadline - Date.now());
    await this.waitForReadyStateComplete(rem2);
  }

  async evaluate(expression, { timeoutMs = 15000 } = {}) {
    const res = await this.cdp.send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true,
    }, timeoutMs);
    if (res.exceptionDetails) {
      const detail = res.exceptionDetails.exception?.description
        || res.exceptionDetails.text
        || 'JS evaluation error';
      throw new E2EAssertionError(`Browser evaluate failed: ${detail}`, {
        code: 'BROWSER_EVAL_ERROR',
        details: res.exceptionDetails,
      });
    }
    return res.result?.value;
  }

  evalJs(expression, opts) {
    return this.evaluate(expression, opts);
  }

  async queryInfo(selector, opts = {}) {
    const selJson = JSON.stringify(selector);
    return this.evaluate(`(() => {
      const nodes = Array.from(document.querySelectorAll(${selJson}));
      if (nodes.length === 0) return { exists: false, count: 0, visible: false, text: '', attrs: {}, rect: null, styles: null };
      const el = nodes[0];
      const cs = window.getComputedStyle(el);
      const rect = el.getBoundingClientRect();
      const visible = cs.display !== 'none' && cs.visibility !== 'hidden' && parseFloat(cs.opacity || '1') > 0 && (rect.width > 0 || rect.height > 0);
      const attrs = {};
      for (const a of el.attributes) attrs[a.name] = a.value;
      return {
        exists: true,
        count: nodes.length,
        visible,
        text: el.textContent ?? '',
        attrs,
        rect: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
        styles: {
          display: cs.display,
          visibility: cs.visibility,
          color: cs.color,
          backgroundColor: cs.backgroundColor,
          fontWeight: cs.fontWeight,
        },
      };
    })()`, opts);
  }

  async click(selector) {
    const selJson = JSON.stringify(selector);
    const clicked = await this.evaluate(`(() => {
      const el = document.querySelector(${selJson});
      if (!el) return false;
      el.click();
      return true;
    })()`);
    if (!clicked) {
      throw new E2EAssertionError(`click(${selector}): element not found`);
    }
  }

  async fill(selector, value) {
    const selJson = JSON.stringify(selector);
    const valJson = JSON.stringify(String(value));
    const ok = await this.evaluate(`(() => {
      const el = document.querySelector(${selJson});
      if (!el) return false;
      el.focus();
      el.value = ${valJson};
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
      return true;
    })()`);
    if (!ok) {
      throw new E2EAssertionError(`fill(${selector}): element not found`);
    }
  }

  async pressKey(key) {
    await this.cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key, text: key.length === 1 ? key : '' });
    await this.cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key });
  }

  async waitForSelector(selector, { visible = true, timeoutMs = 10000 } = {}) {
    const deadline = Date.now() + timeoutMs;
    while (true) {
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw new TimeoutError(`waitForSelector(${selector})`, timeoutMs);
      }
      const info = await this.queryInfo(selector, { timeoutMs: remaining });
      if (info.exists && (!visible || info.visible)) {
        return info;
      }
      const sleepMs = Math.min(50, Math.max(0, deadline - Date.now()));
      if (sleepMs <= 0) {
        throw new TimeoutError(`waitForSelector(${selector})`, timeoutMs);
      }
      await new Promise((r) => setTimeout(r, sleepMs));
    }
  }

  async checkNoHorizontalOverflow(tolerancePx = 1) {
    return this.evaluate(`(() => {
      const innerWidth = window.innerWidth;
      const clientWidth = document.documentElement.clientWidth;
      const scrollWidth = Math.max(
        document.documentElement.scrollWidth,
        document.body ? document.body.scrollWidth : 0,
      );
      const effectiveWidth = clientWidth > 0 ? clientWidth : innerWidth;
      const overflowPx = Math.max(0, scrollWidth - effectiveWidth);
      return {
        ok: scrollWidth <= effectiveWidth + ${Number(tolerancePx)},
        innerWidth,
        clientWidth,
        scrollWidth,
        overflowPx,
      };
    })()`);
  }

  async verifyResponsiveBreakpoints(breakpoints = [
    { name: 'XL', width: 1440, height: 900 },
    { name: 'LG', width: 1100, height: 800 },
    { name: 'MD', width: 768, height: 800 },
    { name: 'SM', width: 375, height: 667 },
    { name: 'XL-return', width: 1440, height: 900 },
  ], { tolerancePx = 1, probeExpr = null } = {}) {
    const token = `e2e-session-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    await this.evaluate(`window.__e2eSessionToken = ${JSON.stringify(token)}; true;`);

    const snapshots = [];
    for (const bp of breakpoints) {
      await this.setViewport(bp.width, bp.height, { mobile: false });
      // Allow two animation frames for CSS media queries & ResizeObservers to settle
      await this.evaluate('new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))');
      const overflow = await this.checkNoHorizontalOverflow(tolerancePx);
      const currentToken = await this.evaluate('window.__e2eSessionToken');
      const dims = await this.evaluate('({ innerWidth: window.innerWidth, innerHeight: window.innerHeight })');
      const probe = probeExpr ? await this.evaluate(probeExpr) : null;
      snapshots.push({
        name: bp.name,
        requestedWidth: bp.width,
        requestedHeight: bp.height,
        actualWidth: dims.innerWidth,
        actualHeight: dims.innerHeight,
        overflow,
        sessionPreserved: currentToken === token,
        probe,
      });
    }

    const ok = snapshots.every(
      (s) => s.overflow.ok && s.sessionPreserved && s.actualWidth === s.requestedWidth,
    );
    return { ok, token, snapshots, pageErrors: this.getPageErrors() };
  }

  getPageErrors() {
    return [...this.cdp.pageErrors];
  }

  getConsoleErrors() {
    return [...this.cdp.consoleErrors];
  }

  async close() {
    await this.cdp.close();
  }
}

/**
 * Launch an isolated offline headless Chrome process controlled via pure Node 22 CDP WebSocket.
 */
export async function launchBrowser({ executablePath = null, timeoutMs = 15000 } = {}) {
  const chromePath = executablePath || findChromeExecutable();
  if (!chromePath || !fs.existsSync(chromePath)) {
    throw new MissingArtifactError('headless Chrome executable', chromePath);
  }
  const tmpBase = resolveShortChromeTmpBase();
  const userDataDir = fs.mkdtempSync(path.join(tmpBase, 'e2e-chrome-'));
  const chromeTmpDir = path.join(userDataDir, 't');
  fs.mkdirSync(chromeTmpDir, { recursive: true });

  const args = [
    '--headless=new',
    '--no-sandbox',
    '--disable-setuid-sandbox',
    '--disable-gpu',
    '--disable-dev-shm-usage',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-networking',
    '--disable-extensions',
    '--remote-debugging-port=0',
    `--user-data-dir=${userDataDir}`,
    'about:blank',
  ];

  const child = spawn(chromePath, args, {
    env: buildToolchainEnv({ TMPDIR: chromeTmpDir }),
    stdio: ['ignore', 'pipe', 'pipe'],
    detached: true,
  });

  const killChrome = (sig) => {
    try {
      if (child.pid) process.kill(-child.pid, sig);
    } catch {
      try { child.kill(sig); } catch { /* ignore */ }
    }
  };

  let exited = false;
  let exitCode = null;
  const exitPromise = new Promise((resolve) => {
    const done = (code, signal) => {
      if (exited) return;
      exited = true;
      exitCode = code;
      resolve({ code, signal });
    };
    child.once('exit', (code, signal) => done(code, signal));
    child.once('error', () => done(null, null));
  });

  let stderrBuf = '';
  const debugPort = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new TimeoutError('Chrome DevTools startup', timeoutMs, { stderr: stderrBuf.slice(-500) }));
    }, timeoutMs);

    child.stderr.on('data', (chunk) => {
      stderrBuf += chunk.toString('utf8');
      const m = /DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)\//.exec(stderrBuf);
      if (m) {
        clearTimeout(timer);
        resolve(Number(m[1]));
      }
    });

    child.once('error', (err) => {
      clearTimeout(timer);
      reject(err);
    });

    child.once('exit', (code) => {
      clearTimeout(timer);
      reject(new E2EAssertionError(`Chrome exited prematurely with code ${code}: ${stderrBuf.slice(-500)}`));
    });
  }).catch(async (err) => {
    if (!exited) {
      killChrome('SIGKILL');
    }
    await exitPromise;
    await fs.promises.rm(userDataDir, { recursive: true, force: true, maxRetries: 6, retryDelay: 50 }).catch(() => {});
    throw err;
  });

  const openPages = [];
  let usedInitialTarget = false;

  async function listPageTargets() {
    let lastErr;
    for (let attempt = 0; attempt < 3; attempt += 1) {
      try {
        const res = await fetch(`http://127.0.0.1:${debugPort}/json/list`, {
          signal: AbortSignal.timeout(5000),
        });
        if (!res.ok) {
          throw new Error(`DevTools /json/list returned HTTP ${res.status}`);
        }
        const list = await res.json();
        return list.filter((t) => t.type === 'page' && t.webSocketDebuggerUrl);
      } catch (err) {
        lastErr = err;
        if (attempt < 2) {
          await new Promise((r) => setTimeout(r, 150));
        }
      }
    }
    throw lastErr;
  }

  async function createNewPageTarget() {
    const res = await fetch(`http://127.0.0.1:${debugPort}/json/new?about:blank`, {
      method: 'PUT',
      signal: AbortSignal.timeout(5000),
    });
    if (!res.ok) {
      // Fallback for older DevTools endpoints that accept GET
      const resGet = await fetch(`http://127.0.0.1:${debugPort}/json/new?about:blank`, {
        signal: AbortSignal.timeout(5000),
      });
      return resGet.json();
    }
    return res.json();
  }

  return {
    debugPort,
    userDataDir,
    async openPage(url = null, { width = 1280, height = 800, mobile = false, timeoutMs: pageTimeout = timeoutMs } = {}) {
      let target;
      if (!usedInitialTarget) {
        usedInitialTarget = true;
        const targets = await listPageTargets();
        target = targets[0] ?? (await createNewPageTarget());
      } else {
        target = await createNewPageTarget();
      }

      const cdp = new CdpSession(target.webSocketDebuggerUrl);
      await cdp.connect(pageTimeout);
      const page = new PageController(cdp, target.id, debugPort);
      await page.init({ width, height, mobile });
      openPages.push(page);

      if (url) {
        await page.goto(url, { timeoutMs: pageTimeout });
      }
      return page;
    },

    async close() {
      // 1. Close all CDP page WebSockets
      for (const p of openPages) {
        try { await p.close(); } catch { /* ignore */ }
      }
      openPages.length = 0;

      // 2. Terminate Chrome and AWAIT actual process exit BEFORE removing userDataDir!
      if (!exited) {
        try { child.kill('SIGTERM'); } catch { /* ignore */ }
        const killFallback = setTimeout(() => {
          if (!exited) {
            killChrome('SIGKILL');
          }
        }, 2500);
        await exitPromise;
        clearTimeout(killFallback);
      }

      // 3. Safely remove --user-data-dir after process exit (eliminates ENOTEMPTY race)
      await fs.promises.rm(userDataDir, {
        recursive: true,
        force: true,
        maxRetries: 6,
        retryDelay: 50,
      });
      return { exitCode };
    },
  };
}

export const openBrowser = launchBrowser;

/**
 * Opaque-box DOM check for `roc-web-wasm/web/renderer.mjs`:
 * Serves the target renderer JS over an ephemeral loopback HTTP server,
 * imports `renderScreen` inside real headless Chrome, renders a Screen JSON v1
 * document carrying `"length"` style spans, and inspects the resulting styled
 * `<span>` DOM elements. Directly catches the `s.len` vs `s.length` bug!
 */
export async function verifyRendererScreenSpans(rendererJsPath, screenDoc = {
  kind: 'screen',
  version: 1,
  width: 6,
  height: 1,
  rows: ['Hi E2E'],
  styles: [[{ x: 0, length: 2, fg: 196, bg: 21, bold: true }]],
}, { timeoutMs = 15000 } = {}) {
  if (!rendererJsPath || !fs.existsSync(rendererJsPath)) {
    throw new MissingArtifactError('renderer.mjs', rendererJsPath);
  }
  const rendererSrc = fs.readFileSync(rendererJsPath, 'utf8');
  const html = `<!doctype html>
<html>
<head><meta charset="utf-8"><title>Renderer Probe</title></head>
<body>
  <div id="mount"></div>
  <script type="module">
    import { renderScreen } from '/renderer.mjs';
    const doc = ${JSON.stringify(screenDoc).replace(/</g, '\\u003c')};
    const mount = document.getElementById('mount');
    renderScreen(mount, doc);
    window.__rendered = true;
  </script>
</body>
</html>`;

  const rendererDir = path.resolve(path.dirname(rendererJsPath));
  const rendererDirReal = fs.realpathSync(rendererDir);
  const rendererBasename = path.basename(rendererJsPath);
  const MIME_BY_EXT = {
    '.mjs': 'application/javascript; charset=utf-8',
    '.js': 'application/javascript; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.json': 'application/json; charset=utf-8',
  };

  const server = await startMockHttpServer((req, res) => {
    const rawPathname = (req.url || '/').split('?')[0];
    if (rawPathname === '/' || rawPathname === '/index.html') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(html);
      return;
    }
    if (rawPathname === '/renderer.mjs' || rawPathname === `/${rendererBasename}`) {
      res.writeHead(200, { 'content-type': 'application/javascript; charset=utf-8' });
      res.end(rendererSrc);
      return;
    }

    let decoded;
    try {
      decoded = decodeURIComponent(rawPathname);
    } catch {
      res.writeHead(400, { 'content-type': 'text/plain; charset=utf-8' });
      res.end('Bad request');
      return;
    }
    if (decoded.includes('\0')) {
      res.writeHead(400, { 'content-type': 'text/plain; charset=utf-8' });
      res.end('Bad request');
      return;
    }
    const ext = path.extname(decoded).toLowerCase();
    const mime = MIME_BY_EXT[ext];
    if (mime) {
      const relReq = decoded.replace(/^\/+/, '');
      const candidate = path.resolve(rendererDir, relReq);
      const relFromDir = path.relative(rendererDir, candidate);
      if (
        relFromDir
        && !relFromDir.startsWith('..')
        && !path.isAbsolute(relFromDir)
        && fs.existsSync(candidate)
      ) {
        let realCandidate = null;
        let isFile = false;
        try {
          realCandidate = fs.realpathSync(candidate);
          isFile = fs.statSync(realCandidate).isFile();
        } catch {
          realCandidate = null;
        }
        const realRel = realCandidate ? path.relative(rendererDirReal, realCandidate) : null;
        if (
          realCandidate
          && isFile
          && realRel
          && !realRel.startsWith('..')
          && !path.isAbsolute(realRel)
        ) {
          res.writeHead(200, { 'content-type': mime });
          res.end(fs.readFileSync(realCandidate));
          return;
        }
      }
    }

    res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
    res.end('Not found');
  });

  const deadline = Date.now() + timeoutMs;
  const requireRemainingMs = (phase) => {
    const rem = deadline - Date.now();
    if (rem <= 0) {
      throw new TimeoutError(`verifyRendererScreenSpans (${phase})`, timeoutMs);
    }
    return rem;
  };

  let browser = null;
  try {
    browser = await launchBrowser({ timeoutMs: requireRemainingMs('launchBrowser') });
    const page = await browser.openPage(`${server.url}/`, {
      width: 800,
      height: 400,
      timeoutMs: requireRemainingMs('openPage'),
    });
    const pollRemainingMs = requireRemainingMs('render poll');
    const inPagePollCapMs = Math.min(5000, pollRemainingMs);
    await page.evaluate(`new Promise((resolve, reject) => {
      const start = performance.now();
      const poll = () => {
        if (window.__rendered) return resolve(true);
        if (performance.now() - start >= ${inPagePollCapMs}) return reject(new Error('Renderer did not finish'));
        setTimeout(poll, 20);
      };
      poll();
    })`, { timeoutMs: pollRemainingMs });

    const domResult = await page.evaluate(`(() => {
      const spans = Array.from(document.querySelectorAll('#mount .screen-grid .screen-row span')).map((el) => ({
        text: el.textContent,
        color: el.style.color,
        backgroundColor: el.style.backgroundColor,
        fontWeight: el.style.fontWeight,
      }));
      const rows = Array.from(document.querySelectorAll('#mount .screen-grid .screen-row')).map((r) => r.textContent);
      return { spanCount: spans.length, spans, rowCount: rows.length, rows };
    })()`, { timeoutMs: requireRemainingMs('dom inspect') });

    const pageErrors = page.getPageErrors();
    const expectedSpans = (screenDoc.styles ?? []).reduce((acc, r) => acc + (Array.isArray(r) ? r.length : 0), 0);
    const ok = pageErrors.length === 0 && domResult.spanCount >= expectedSpans && expectedSpans > 0;
    return {
      ok,
      expectedSpans,
      ...domResult,
      pageErrors,
      rendererJsPath,
    };
  } finally {
    try {
      if (browser) await browser.close();
    } finally {
      await server.close();
    }
  }
}

/**
 * Lightweight one-shot `--dump-dom` helper using local headless Chrome.
 * Uses a detached process group and explicit SIGKILL timeout because Chrome
 * `--headless=new` catches SIGTERM and exits 0 with empty stdout.
 */
export async function dumpDomFast(url, opts = {}) {
  if (typeof url !== 'string' || url.trim().length === 0) {
    throw new E2EAssertionError('dumpDomFast requires a non-empty URL string', { code: 'INVALID_OPTIONS' });
  }
  if (opts !== undefined && (opts === null || typeof opts !== 'object' || Array.isArray(opts))) {
    throw new E2EAssertionError('dumpDomFast options must be a plain object', { code: 'INVALID_OPTIONS' });
  }
  const { timeoutMs = 15000, executablePath = null } = opts ?? {};
  if (typeof timeoutMs !== 'number' || !Number.isFinite(timeoutMs) || timeoutMs <= 0 || timeoutMs > 2147483647) {
    throw new E2EAssertionError('dumpDomFast timeoutMs must be a positive finite number <= 2147483647', {
      code: 'INVALID_OPTIONS',
    });
  }

  const chromePath = executablePath || findChromeExecutable();
  if (!chromePath || !fs.existsSync(chromePath)) {
    throw new MissingArtifactError('headless Chrome executable', chromePath);
  }

  const MAX_STDOUT_BYTES = 16 * 1024 * 1024;
  const MAX_STDERR_TAIL_CHARS = 8192;
  const tmpBase = resolveShortChromeTmpBase();
  const userDataDir = fs.mkdtempSync(path.join(tmpBase, 'e2e-chrome-dump-'));
  const chromeTmpDir = path.join(userDataDir, 't');
  fs.mkdirSync(chromeTmpDir, { recursive: true });

  const args = [
    '--headless=new',
    '--no-sandbox',
    '--disable-setuid-sandbox',
    '--disable-gpu',
    '--disable-dev-shm-usage',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-networking',
    '--disable-extensions',
    `--user-data-dir=${userDataDir}`,
    '--dump-dom',
    url,
  ];

  try {
    const child = spawn(chromePath, args, {
      env: buildToolchainEnv({ TMPDIR: chromeTmpDir }),
      stdio: ['ignore', 'pipe', 'pipe'],
      detached: true,
    });

    const killGroup = (sig) => {
      try {
        if (child.pid) process.kill(-child.pid, sig);
      } catch {
        try { child.kill(sig); } catch { /* ignore */ }
      }
    };

    const stdoutChunks = [];
    let stdoutBytes = 0;
    let stderrTail = '';
    let timedOut = false;
    let overflowed = false;

    const result = await new Promise((resolve) => {
      let settled = false;
      let postExitGuard = null;

      const finish = (outcome) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        if (postExitGuard !== null) {
          clearTimeout(postExitGuard);
          postExitGuard = null;
        }
        resolve(outcome);
      };

      const timer = setTimeout(() => {
        if (settled) return;
        timedOut = true;
        killGroup('SIGKILL');
      }, timeoutMs);

      child.stdout.on('data', (chunk) => {
        if (timedOut || overflowed || settled) return;
        stdoutBytes += chunk.length;
        if (stdoutBytes > MAX_STDOUT_BYTES) {
          overflowed = true;
          killGroup('SIGKILL');
          return;
        }
        stdoutChunks.push(chunk);
      });

      child.stderr.on('data', (chunk) => {
        if (settled) return;
        stderrTail += chunk.toString('utf8');
        if (stderrTail.length > MAX_STDERR_TAIL_CHARS) {
          stderrTail = stderrTail.slice(-MAX_STDERR_TAIL_CHARS);
        }
      });

      child.once('error', (err) => {
        finish({ code: null, signal: null, spawnErr: err });
      });

      child.once('exit', (code, signal) => {
        if (settled) return;
        if (timedOut || overflowed) {
          postExitGuard = setTimeout(() => {
            if (settled) return;
            try { child.stdout?.destroy(); } catch { /* ignore */ }
            try { child.stderr?.destroy(); } catch { /* ignore */ }
            finish({ code, signal, spawnErr: null });
          }, 500);
          postExitGuard.unref?.();
        }
      });

      child.once('close', (code, signal) => {
        finish({ code, signal, spawnErr: null });
      });
    });

    const stderrSnippet = stderrTail.trim().slice(-500);
    if (timedOut) {
      throw new TimeoutError(`dumpDomFast(${url})`, timeoutMs, { stderr: stderrSnippet });
    }
    if (overflowed) {
      throw new E2EAssertionError(`dumpDomFast(${url}) stdout exceeded ${MAX_STDOUT_BYTES} bytes`, {
        code: 'DUMP_DOM_BUFFER_EXCEEDED',
      });
    }
    if (result.spawnErr) {
      throw new E2EAssertionError(`dumpDomFast(${url}) failed to spawn Chrome: ${result.spawnErr.message}`, {
        code: 'DUMP_DOM_FAILED',
      });
    }
    if (result.code !== 0 || result.signal !== null) {
      throw new E2EAssertionError(
        `dumpDomFast(${url}) failed (code=${result.code}, signal=${result.signal})${stderrSnippet ? `: ${stderrSnippet}` : ''}`,
        { code: 'DUMP_DOM_FAILED' },
      );
    }

    const stdout = Buffer.concat(stdoutChunks).toString('utf8');
    if (stdout.trim().length === 0) {
      throw new E2EAssertionError(
        `dumpDomFast(${url}) produced empty DOM output${stderrSnippet ? `: ${stderrSnippet}` : ''}`,
        { code: 'DUMP_DOM_EMPTY' },
      );
    }
    return stdout;
  } finally {
    await fs.promises.rm(userDataDir, { recursive: true, force: true, maxRetries: 6, retryDelay: 50 }).catch(() => {});
  }
}
