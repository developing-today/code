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
    this.scriptExecutionDisabled = false;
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
          } else if (msg.method === 'Inspector.targetCrashed') {
            for (const [, entry] of this.pending) {
              clearTimeout(entry.timer);
              entry.reject(new E2EAssertionError(`CDP ${entry.method} aborted: target renderer crashed`, {
                code: 'CDP_TARGET_CRASHED',
              }));
            }
            this.pending.clear();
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
    return () => {
      const set = this.eventListeners.get(method);
      if (!set) return;
      set.delete(fn);
      if (set.size === 0) {
        this.eventListeners.delete(method);
      }
    };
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
      const wrappedResolve = (result) => {
        if (method === 'Emulation.setScriptExecutionDisabled') {
          this.scriptExecutionDisabled = Boolean(params?.value);
        }
        resolve(result);
      };
      this.pending.set(id, { method, resolve: wrappedResolve, reject, timer });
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

const INITIAL_TARGET_SETTLE_TIMEOUT_MS = 1500;
const NAV_ABORT_MAX_RETRIES = 2;
const NAV_ABORT_RETRY_DELAY_MS = 75;
const NAV_FALLBACK_POLL_MS = 50;

const CRITICAL_SUBRESOURCE_TYPES = new Set(['Script', 'Stylesheet']);
const CRITICAL_ASSET_URL_RE = /\.(?:wasm|m?js|css)(?:$|[?#])/i;

function isHttpLikeUrl(url) {
  return typeof url === 'string' && /^https?:\/\//i.test(url.trim());
}

function tryHttpOrigin(url) {
  if (typeof url !== 'string') return null;
  try {
    const parsed = new URL(url);
    return /^https?:$/i.test(parsed.protocol) ? parsed.origin : null;
  } catch {
    return null;
  }
}

function isCriticalSubresource(resourceType, reqUrl) {
  if (CRITICAL_SUBRESOURCE_TYPES.has(resourceType)) return true;
  if (
    (resourceType === 'Fetch' || resourceType === 'XHR' || resourceType === 'Other')
    && typeof reqUrl === 'string'
    && CRITICAL_ASSET_URL_RE.test(reqUrl)
  ) {
    return true;
  }
  return false;
}

function isChromeErrorUrl(url) {
  return typeof url === 'string' && url.startsWith('chrome-error://');
}

function isTransientEvalContextError(err) {
  const msg = err?.message || '';
  return (
    msg.includes('Execution context was destroyed')
    || msg.includes('Cannot find context with specified id')
    || msg.includes('Inspected target navigated or closed')
  );
}

class PageController {
  constructor(cdp, targetId, debugPort) {
    this.cdp = cdp;
    this.targetId = targetId;
    this.debugPort = debugPort;
    this.lastViewport = null;
  }

  async init({ width = 1280, height = 800, mobile = false, timeoutMs = 15000, settleInitial = true } = {}) {
    const deadline = Date.now() + timeoutMs;
    const rem = (phase) => {
      const left = deadline - Date.now();
      if (left <= 0) {
        throw new TimeoutError(`PageController.init (${phase})`, timeoutMs);
      }
      return left;
    };

    let initialLifecycleLoadSeen = false;
    let initialFrameStopped = false;
    let unsubLifecycle = null;
    let unsubStopped = null;
    if (settleInitial) {
      unsubLifecycle = this.cdp.on('Page.lifecycleEvent', (params) => {
        if (params?.name === 'load') {
          initialLifecycleLoadSeen = true;
        }
      });
      unsubStopped = this.cdp.on('Page.frameStoppedLoading', () => {
        initialFrameStopped = true;
      });
    }

    try {
      await this.cdp.send('Page.enable', {}, rem('Page.enable'));
      await this.cdp.send('Page.setLifecycleEventsEnabled', { enabled: true }, rem('Page.setLifecycleEventsEnabled'));
      await this.cdp.send('Runtime.enable', {}, rem('Runtime.enable'));
      // Bypass Chrome's asynchronous cold-profile HTTP disk cache init, which otherwise
      // intermittently aborts parallel ES module / WASM subresource fetches with status 0.
      await this.cdp.send('Network.enable', {}, rem('Network.enable'));
      await this.cdp.send('Network.setCacheDisabled', { cacheDisabled: true }, rem('Network.setCacheDisabled'));
      await this.setViewport(width, height, { mobile, timeoutMs: rem('setViewport') });

      if (settleInitial) {
        await this.settleInitialTarget(
          Math.min(INITIAL_TARGET_SETTLE_TIMEOUT_MS, rem('settleInitialTarget')),
          () => initialLifecycleLoadSeen || initialFrameStopped,
        );
      }
    } finally {
      if (unsubLifecycle) unsubLifecycle();
      if (unsubStopped) unsubStopped();
    }
  }

  async settleInitialTarget(timeoutMs = INITIAL_TARGET_SETTLE_TIMEOUT_MS, isEventSettled = () => false) {
    if (timeoutMs <= 0) return;
    const deadline = Date.now() + timeoutMs;

    while (Date.now() < deadline) {
      const remaining = deadline - Date.now();
      if (remaining <= 0) break;

      if (isEventSettled()) {
        try {
          const state = await this.evaluate(
            '({ readyState: document.readyState, href: window.location.href })',
            { timeoutMs: Math.min(remaining, 250) },
          );
          if (state?.readyState === 'complete') {
            return;
          }
        } catch (err) {
          if (this.cdp.closed) throw err;
          if (!isTransientEvalContextError(err) && !(err instanceof TimeoutError)) {
            throw err;
          }
        }
      } else {
        try {
          const { frameTree } = await this.cdp.send('Page.getFrameTree', {}, Math.min(remaining, 250));
          const frameUrl = frameTree?.frame?.url || '';
          if (frameUrl === 'about:blank') {
            const evalRemaining = Math.max(1, deadline - Date.now());
            const state = await this.evaluate(
              '({ readyState: document.readyState, href: window.location.href })',
              { timeoutMs: Math.min(evalRemaining, 250) },
            );
            if (state?.readyState === 'complete' && state?.href === 'about:blank') {
              return;
            }
          }
        } catch (err) {
          if (this.cdp.closed) throw err;
          if (!isTransientEvalContextError(err) && !(err instanceof TimeoutError)) {
            throw err;
          }
        }
      }

      const sleepMs = Math.min(20, Math.max(0, deadline - Date.now()));
      if (sleepMs <= 0) break;
      await new Promise((r) => setTimeout(r, sleepMs));
    }

    // Best-effort halt any lingering startup about:blank load before first navigation.
    if (!this.cdp.closed) {
      await this.cdp.send('Page.stopLoading', {}, 250).catch(() => {});
    }
  }

  async setViewport(width, height, { deviceScaleFactor = 1, mobile = false, timeoutMs = 15000 } = {}) {
    // CRITICAL: mobile MUST default to false so Chrome does NOT trigger legacy
    // 980px desktop-fallback layout viewports on pages lacking <meta viewport>.
    this.lastViewport = { width, height, deviceScaleFactor, mobile };
    await this.cdp.send('Emulation.setDeviceMetricsOverride', {
      width,
      height,
      deviceScaleFactor,
      mobile,
    }, timeoutMs);
  }

  async goto(url, { timeoutMs = 15000 } = {}) {
    const deadline = Date.now() + timeoutMs;
    const isHttpTarget = isHttpLikeUrl(url);
    const requireNonBlankHref = isHttpTarget
      || (typeof url === 'string' && /^(?:data|file):/i.test(url.trim()));
    const remainingMs = () => deadline - Date.now();
    const requireRemaining = (phase) => {
      const rem = remainingMs();
      if (rem <= 0) {
        throw new TimeoutError(`Navigation to ${url} (${phase})`, timeoutMs);
      }
      return rem;
    };

    const pageErrorsStartLen = this.cdp.pageErrors.length;
    const consoleErrorsStartLen = this.cdp.consoleErrors.length;

    for (let attempt = 0; attempt <= NAV_ABORT_MAX_RETRIES; attempt += 1) {
      const attemptEvents = [];
      const requestsById = new Map();
      const responsesById = new Map();
      const failedRequests = [];
      let signalResolve = null;
      const notifyEvent = () => {
        if (signalResolve) {
          const r = signalResolve;
          signalResolve = null;
          r();
        }
      };

      const findAbortedCriticalSubresources = (activeLoaderId, currentHref) => {
        if (!isHttpTarget || !activeLoaderId) return [];
        const targetOrigin = tryHttpOrigin(currentHref) || tryHttpOrigin(url);
        if (!targetOrigin) return [];
        const aborted = [];
        for (const fail of failedRequests) {
          if (fail.errorText !== 'net::ERR_ABORTED' || fail.blockedReason) continue;
          const req = requestsById.get(fail.requestId);
          if (!req) continue;
          // Strictly match THIS navigation's loaderId (ignore previous page's canceled requests)
          if (req.loaderId && req.loaderId !== activeLoaderId) continue;
          // Exclude the main document itself (already handled via nav.errorText / chrome-error://)
          if (fail.requestId === activeLoaderId || req.type === 'Document') continue;
          // CRITICAL: Ignore HTTP 4xx/5xx where a real HTTP response WAS received before Blink canceled body
          const resp = responsesById.get(fail.requestId);
          if (resp && resp.status > 0) continue;
          if (tryHttpOrigin(req.url) !== targetOrigin) continue;
          const effectiveType = fail.type || req.type;
          if (this.cdp.scriptExecutionDisabled && (effectiveType === 'Script' || /\.m?js(?:$|[?#])/i.test(req.url))) {
            continue;
          }
          if (!isCriticalSubresource(effectiveType, req.url)) continue;
          aborted.push({ url: req.url, type: effectiveType, canceled: fail.canceled });
        }
        return aborted;
      };

      let targetCrashed = false;
      const unsubs = [
        this.cdp.on('Network.requestWillBeSent', (params) => {
          if (params?.requestId) {
            requestsById.set(params.requestId, {
              url: params.request?.url || '',
              type: params.type || '',
              loaderId: params.loaderId || '',
              frameId: params.frameId || '',
            });
          }
        }),
        this.cdp.on('Network.responseReceived', (params) => {
          if (params?.requestId) {
            responsesById.set(params.requestId, {
              status: Number(params.response?.status ?? 0),
              url: params.response?.url || '',
            });
          }
        }),
        this.cdp.on('Network.loadingFailed', (params) => {
          if (params?.requestId) {
            failedRequests.push({
              requestId: params.requestId,
              type: params.type || '',
              errorText: params.errorText || '',
              canceled: Boolean(params.canceled),
              blockedReason: params.blockedReason || '',
            });
          }
        }),
        this.cdp.on('Page.lifecycleEvent', (params) => {
          attemptEvents.push({
            kind: 'lifecycle',
            name: params?.name || '',
            frameId: params?.frameId || '',
            loaderId: params?.loaderId || '',
          });
          notifyEvent();
        }),
        this.cdp.on('Page.frameNavigated', (params) => {
          attemptEvents.push({
            kind: 'frameNavigated',
            frameId: params?.frame?.id || '',
            loaderId: params?.frame?.loaderId || '',
            url: params?.frame?.url || '',
          });
          notifyEvent();
        }),
        this.cdp.on('Page.frameStoppedLoading', (params) => {
          attemptEvents.push({
            kind: 'frameStoppedLoading',
            frameId: params?.frameId || '',
          });
          notifyEvent();
        }),
        this.cdp.on('Page.navigatedWithinDocument', (params) => {
          attemptEvents.push({
            kind: 'navigatedWithinDocument',
            frameId: params?.frameId || '',
            url: params?.url || '',
          });
          notifyEvent();
        }),
        this.cdp.on('Inspector.targetCrashed', () => {
          targetCrashed = true;
          notifyEvent();
        }),
      ];

      let shouldRetry = false;
      let retryAfterCrash = false;
      try {
        const nav = await this.cdp.send('Page.navigate', { url }, requireRemaining('Page.navigate'));

        if (nav.errorText) {
          if (nav.errorText === 'net::ERR_ABORTED' && attempt < NAV_ABORT_MAX_RETRIES) {
            shouldRetry = true;
          } else {
            throw new E2EAssertionError(`Navigation to ${url} failed: ${nav.errorText}`, {
              code: 'NAVIGATION_FAILED',
            });
          }
        }

        if (!shouldRetry) {
          const targetFrameId = nav.frameId || '';
          const initialLoaderId = nav.loaderId || '';

          const evaluateAttemptEvents = () => {
            let activeLoaderId = initialLoaderId;
            let sawTargetLoader = !initialLoaderId;
            let loadSignal = false;
            let errorUrl = null;
            let clobberedByBlank = false;

            for (const ev of attemptEvents) {
              if (targetFrameId && ev.frameId && ev.frameId !== targetFrameId) {
                continue;
              }
              if (ev.kind === 'navigatedWithinDocument' && !initialLoaderId) {
                loadSignal = true;
              } else if (ev.kind === 'frameNavigated') {
                if (activeLoaderId && ev.loaderId === activeLoaderId) {
                  sawTargetLoader = true;
                  if (isChromeErrorUrl(ev.url)) {
                    errorUrl = ev.url;
                  }
                } else if (sawTargetLoader && ev.loaderId && ev.loaderId !== activeLoaderId) {
                  if (isChromeErrorUrl(ev.url)) {
                    errorUrl = ev.url;
                  } else if (requireNonBlankHref && ev.url === 'about:blank') {
                    clobberedByBlank = true;
                  } else if (ev.url) {
                    activeLoaderId = ev.loaderId;
                    loadSignal = false;
                  }
                }
              } else if (ev.kind === 'lifecycle') {
                if (activeLoaderId && ev.loaderId === activeLoaderId) {
                  sawTargetLoader = true;
                  if (ev.name === 'load') {
                    loadSignal = true;
                  }
                }
              } else if (ev.kind === 'frameStoppedLoading') {
                if (sawTargetLoader) {
                  loadSignal = true;
                }
              }
            }

            return { activeLoaderId, sawTargetLoader, loadSignal, errorUrl, clobberedByBlank };
          };

          let lastInspectedEventCount = -1;
          let blankClobberPolls = 0;
          let nextFallbackCheckAt = Date.now() + NAV_FALLBACK_POLL_MS;

          while (true) {
            if (targetCrashed) {
              if (attempt < NAV_ABORT_MAX_RETRIES) {
                shouldRetry = true;
                retryAfterCrash = true;
                break;
              }
              throw new E2EAssertionError(`Navigation to ${url} failed: target renderer crashed`, {
                code: 'CDP_TARGET_CRASHED',
              });
            }

            const evCountAtLoopStart = attemptEvents.length;
            const evState = evaluateAttemptEvents();

            if (evState.errorUrl) {
              throw new E2EAssertionError(`Navigation to ${url} failed: landed on ${evState.errorUrl}`, {
                code: 'NAVIGATION_FAILED',
              });
            }

            if (evState.clobberedByBlank) {
              if (attempt < NAV_ABORT_MAX_RETRIES) {
                shouldRetry = true;
                break;
              }
              throw new E2EAssertionError(`Navigation to ${url} failed: superseded by about:blank`, {
                code: 'NAVIGATION_FAILED',
              });
            }

            const now = Date.now();
            if (deadline - now <= 0) {
              throw new TimeoutError(`Navigation to ${url} exceeded timeout before readyState complete`, timeoutMs);
            }

            const hasNewLoadEvent = evState.loadSignal && evCountAtLoopStart !== lastInspectedEventCount;
            const shouldInspectDom = hasNewLoadEvent || now >= nextFallbackCheckAt;

            if (shouldInspectDom) {
              lastInspectedEventCount = evCountAtLoopStart;
              let frameCommitted = evState.sawTargetLoader;

              // On fallback polls (e.g. missed Page.loadEventFired during renderer swap),
              // verify via Page.getFrameTree that the target loaderId actually committed.
              if (!hasNewLoadEvent) {
                const { frameTree } = await this.cdp.send(
                  'Page.getFrameTree',
                  {},
                  requireRemaining('Page.getFrameTree'),
                );
                const mainFrame = frameTree?.frame;
                const frameUrl = mainFrame?.url || '';
                const frameLoaderId = mainFrame?.loaderId || '';
                if (isChromeErrorUrl(frameUrl)) {
                  throw new E2EAssertionError(`Navigation to ${url} failed: landed on ${frameUrl}`, {
                    code: 'NAVIGATION_FAILED',
                  });
                }
                if (
                  requireNonBlankHref
                  && frameUrl === 'about:blank'
                  && initialLoaderId
                  && frameLoaderId
                  && frameLoaderId !== initialLoaderId
                ) {
                  blankClobberPolls += 1;
                  if (blankClobberPolls >= 2 && attempt < NAV_ABORT_MAX_RETRIES) {
                    shouldRetry = true;
                    break;
                  }
                } else {
                  blankClobberPolls = 0;
                }
                frameCommitted = !evState.activeLoaderId
                  || (mainFrame?.id === targetFrameId && frameLoaderId === evState.activeLoaderId);
              }

              if (frameCommitted) {
                let pageState = null;
                try {
                  pageState = await this.evaluate(
                    '({ readyState: document.readyState, href: window.location.href })',
                    { timeoutMs: requireRemaining('readyState check') },
                  );
                } catch (err) {
                  if (err instanceof TimeoutError || this.cdp.closed) {
                    throw err;
                  }
                  if (!isTransientEvalContextError(err)) {
                    throw err;
                  }
                }

                if (pageState) {
                  if (isChromeErrorUrl(pageState.href)) {
                    throw new E2EAssertionError(`Navigation to ${url} failed: landed on ${pageState.href}`, {
                      code: 'NAVIGATION_FAILED',
                    });
                  }
                  const hrefAcceptable = !requireNonBlankHref
                    || (Boolean(pageState.href) && pageState.href !== 'about:blank');
                  if (pageState.readyState === 'complete' && hrefAcceptable) {
                    const abortedSubs = findAbortedCriticalSubresources(evState.activeLoaderId, pageState.href);
                    if (abortedSubs.length > 0) {
                      if (attempt < NAV_ABORT_MAX_RETRIES) {
                        shouldRetry = true;
                        break;
                      }
                      throw new E2EAssertionError(
                        `Navigation to ${url} aborted critical same-origin subresource(s): ${abortedSubs.map((s) => s.url).join(', ')}`,
                        { code: 'SUBRESOURCE_ABORTED', details: { aborted: abortedSubs } },
                      );
                    }
                    return;
                  }
                }
              }

              nextFallbackCheckAt = Date.now() + NAV_FALLBACK_POLL_MS;
            }

            if (attemptEvents.length !== evCountAtLoopStart) {
              continue;
            }

            const waitMs = Math.min(
              Math.max(1, nextFallbackCheckAt - Date.now()),
              Math.max(0, deadline - Date.now()),
            );
            if (waitMs <= 0) {
              throw new TimeoutError(`Navigation to ${url} exceeded timeout before readyState complete`, timeoutMs);
            }

            await new Promise((resolve) => {
              let done = false;
              const finish = () => {
                if (done) return;
                done = true;
                clearTimeout(timer);
                if (signalResolve === finish) {
                  signalResolve = null;
                }
                resolve();
              };
              const timer = setTimeout(finish, waitMs);
              signalResolve = finish;
              if (attemptEvents.length !== evCountAtLoopStart || targetCrashed || this.cdp.closed) {
                finish();
              }
            });
            if (this.cdp.closed) {
              throw new E2EAssertionError(`CDP session closed while navigating to ${url}`);
            }
          }
        }
      } catch (err) {
        if (err?.code === 'CDP_TARGET_CRASHED' && attempt < NAV_ABORT_MAX_RETRIES) {
          shouldRetry = true;
          retryAfterCrash = true;
        } else {
          throw err;
        }
      } finally {
        for (const unsub of unsubs) {
          unsub();
        }
      }

      if (shouldRetry) {
        const remBeforeBackoff = remainingMs();
        if (remBeforeBackoff <= 0) {
          throw new TimeoutError(`Navigation to ${url} timed out after retryable abort/crash`, timeoutMs);
        }
        const backoffMs = Math.min(NAV_ABORT_RETRY_DELAY_MS, remBeforeBackoff);
        await new Promise((r) => setTimeout(r, backoffMs));
        requireRemaining('retry backoff');
        if (retryAfterCrash) {
          await this.cdp.send('Page.setLifecycleEventsEnabled', { enabled: true }, Math.min(250, remainingMs())).catch(() => {});
          if (this.lastViewport) {
            await this.setViewport(this.lastViewport.width, this.lastViewport.height, {
              deviceScaleFactor: this.lastViewport.deviceScaleFactor,
              mobile: this.lastViewport.mobile,
              timeoutMs: Math.min(250, remainingMs()),
            }).catch(() => {});
          }
        } else {
          await this.cdp.send('Page.stopLoading', {}, Math.min(250, remainingMs())).catch(() => {});
        }
        // Roll back transient errors emitted solely by the aborted/crashed attempt;
        // errors from prior navigations (index < *StartLen) and from the clean retry are preserved.
        this.cdp.pageErrors.length = pageErrorsStartLen;
        this.cdp.consoleErrors.length = consoleErrorsStartLen;
        continue;
      }
      return;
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

  /**
   * Wait for a genuine new document navigation triggered by `actionFn` (e.g. clicking
   * a native `<form method="POST">` submit button). Combines CDP navigation/lifecycle
   * events with `Page.getFrameTree` + `document.readyState` fallback polling so missed
   * `Page.loadEventFired` events during Chrome `--headless=new` renderer swaps do not
   * hang, while still failing if no new navigation commits before `timeoutMs`.
   */
  async waitForNavigationAfter(actionFn, { timeoutMs = 10000 } = {}) {
    const deadline = Date.now() + timeoutMs;
    const remainingMs = () => deadline - Date.now();
    const requireRemaining = (phase) => {
      const rem = remainingMs();
      if (rem <= 0) {
        throw new TimeoutError(`waitForNavigationAfter (${phase})`, timeoutMs);
      }
      return rem;
    };

    const { frameTree: beforeTree } = await this.cdp.send(
      'Page.getFrameTree',
      {},
      requireRemaining('pre-action Page.getFrameTree'),
    );
    const targetFrameId = beforeTree?.frame?.id || '';
    const initialLoaderId = beforeTree?.frame?.loaderId || '';

    const events = [];
    let signalResolve = null;
    const notifyEvent = () => {
      if (signalResolve) {
        const r = signalResolve;
        signalResolve = null;
        r();
      }
    };

    let targetCrashed = false;
    const unsubs = [
      this.cdp.on('Page.frameNavigated', (params) => {
        events.push({
          kind: 'frameNavigated',
          frameId: params?.frame?.id || '',
          loaderId: params?.frame?.loaderId || '',
          url: params?.frame?.url || '',
        });
        notifyEvent();
      }),
      this.cdp.on('Page.lifecycleEvent', (params) => {
        events.push({
          kind: 'lifecycle',
          name: params?.name || '',
          frameId: params?.frameId || '',
          loaderId: params?.loaderId || '',
        });
        notifyEvent();
      }),
      this.cdp.on('Page.frameStoppedLoading', (params) => {
        events.push({
          kind: 'frameStoppedLoading',
          frameId: params?.frameId || '',
        });
        notifyEvent();
      }),
      this.cdp.on('Page.loadEventFired', () => {
        events.push({ kind: 'loadEventFired', frameId: targetFrameId });
        notifyEvent();
      }),
      this.cdp.on('Inspector.targetCrashed', () => {
        targetCrashed = true;
        notifyEvent();
      }),
    ];

    let recoverUrlAfterCrash = null;
    let recoveredLoaderId = '';
    try {
      await actionFn();

      let polledLoaderId = '';
      let polledNavigatedUrl = '';
      let lastInspectedEventCount = -1;
      let nextFallbackCheckAt = Date.now() + NAV_FALLBACK_POLL_MS;

      const evaluateEvents = () => {
        let activeLoaderId = polledLoaderId;
        let sawNewLoader = Boolean(activeLoaderId && activeLoaderId !== initialLoaderId);
        let navigatedUrl = polledNavigatedUrl;
        let loadSignal = false;
        let errorUrl = null;

        for (const ev of events) {
          if (targetFrameId && ev.frameId && ev.frameId !== targetFrameId) {
            continue;
          }
          if (ev.kind === 'frameNavigated') {
            if (isChromeErrorUrl(ev.url)) {
              errorUrl = ev.url;
            } else if (ev.loaderId && ev.loaderId !== initialLoaderId) {
              activeLoaderId = ev.loaderId;
              sawNewLoader = true;
              if (ev.url) navigatedUrl = ev.url;
              loadSignal = false;
            } else if (!initialLoaderId && ev.url) {
              sawNewLoader = true;
              navigatedUrl = ev.url;
              loadSignal = false;
            }
          } else if (ev.kind === 'lifecycle') {
            if (ev.loaderId && ev.loaderId !== initialLoaderId) {
              activeLoaderId = ev.loaderId;
              sawNewLoader = true;
              if (ev.name === 'load') {
                loadSignal = true;
              }
            }
          } else if (ev.kind === 'loadEventFired' || ev.kind === 'frameStoppedLoading') {
            if (sawNewLoader) {
              loadSignal = true;
            }
          }
        }

        return { activeLoaderId, sawNewLoader, navigatedUrl, loadSignal, errorUrl };
      };

      while (true) {
        const evCountAtLoopStart = events.length;
        const evState = evaluateEvents();

        if (evState.errorUrl) {
          throw new E2EAssertionError(`Navigation after action failed: landed on ${evState.errorUrl}`, {
            code: 'NAVIGATION_FAILED',
          });
        }

        if (targetCrashed) {
          if (evState.sawNewLoader && evState.navigatedUrl && !isChromeErrorUrl(evState.navigatedUrl)) {
            recoverUrlAfterCrash = evState.navigatedUrl;
            recoveredLoaderId = evState.activeLoaderId;
            break;
          }
          throw new E2EAssertionError('Navigation after action failed: target renderer crashed', {
            code: 'CDP_TARGET_CRASHED',
          });
        }

        const now = Date.now();
        if (deadline - now <= 0) {
          throw new TimeoutError('waitForNavigationAfter exceeded timeout before readyState complete', timeoutMs);
        }

        const hasNewLoadEvent = evState.loadSignal && evCountAtLoopStart !== lastInspectedEventCount;
        const shouldInspectDom = hasNewLoadEvent || now >= nextFallbackCheckAt;

        if (shouldInspectDom) {
          lastInspectedEventCount = evCountAtLoopStart;
          let frameCommitted = evState.sawNewLoader;

          if (!hasNewLoadEvent || !frameCommitted) {
            try {
              const { frameTree } = await this.cdp.send(
                'Page.getFrameTree',
                {},
                Math.min(requireRemaining('Page.getFrameTree'), 2000),
              );
              const mainFrame = frameTree?.frame;
              const frameUrl = mainFrame?.url || '';
              const frameLoaderId = mainFrame?.loaderId || '';
              if (isChromeErrorUrl(frameUrl)) {
                throw new E2EAssertionError(`Navigation after action failed: landed on ${frameUrl}`, {
                  code: 'NAVIGATION_FAILED',
                });
              }
              if (frameLoaderId && frameLoaderId !== initialLoaderId) {
                polledLoaderId = frameLoaderId;
                if (frameUrl) polledNavigatedUrl = frameUrl;
                frameCommitted = true;
              }
            } catch (err) {
              if (err?.code === 'CDP_TARGET_CRASHED' || targetCrashed) {
                targetCrashed = true;
                continue;
              }
              if (err instanceof TimeoutError && targetCrashed) {
                continue;
              }
              throw err;
            }
          }

          if (frameCommitted) {
            let pageState = null;
            try {
              pageState = await this.evaluate(
                '({ readyState: document.readyState, href: window.location.href })',
                { timeoutMs: Math.min(requireRemaining('readyState check'), 2000) },
              );
            } catch (err) {
              if (err?.code === 'CDP_TARGET_CRASHED' || targetCrashed) {
                targetCrashed = true;
                continue;
              }
              if (err instanceof TimeoutError || this.cdp.closed) {
                throw err;
              }
              if (!isTransientEvalContextError(err)) {
                throw err;
              }
            }

            if (pageState) {
              if (isChromeErrorUrl(pageState.href)) {
                throw new E2EAssertionError(`Navigation after action failed: landed on ${pageState.href}`, {
                  code: 'NAVIGATION_FAILED',
                });
              }
              if (pageState.readyState === 'complete') {
                return { url: pageState.href, loaderId: polledLoaderId || evState.activeLoaderId };
              }
            }
          }

          nextFallbackCheckAt = Date.now() + NAV_FALLBACK_POLL_MS;
        }

        if (events.length !== evCountAtLoopStart || targetCrashed) {
          continue;
        }

        const waitMs = Math.min(
          Math.max(1, nextFallbackCheckAt - Date.now()),
          Math.max(0, deadline - Date.now()),
        );
        if (waitMs <= 0) {
          throw new TimeoutError('waitForNavigationAfter exceeded timeout before readyState complete', timeoutMs);
        }

        await new Promise((resolve) => {
          let done = false;
          const finish = () => {
            if (done) return;
            done = true;
            clearTimeout(timer);
            if (signalResolve === finish) {
              signalResolve = null;
            }
            resolve();
          };
          const timer = setTimeout(finish, waitMs);
          signalResolve = finish;
          if (events.length !== evCountAtLoopStart || targetCrashed || this.cdp.closed) {
            finish();
          }
        });
        if (this.cdp.closed) {
          throw new E2EAssertionError('CDP session closed while waiting for post-action navigation');
        }
      }
    } finally {
      for (const unsub of unsubs) {
        unsub();
      }
    }

    if (recoverUrlAfterCrash) {
      // Chrome --headless=new intermittently crashes the renderer right after committing
      // a 303 redirect target that mounts WASM. Revive the renderer with a pure GET to the
      // already-committed post-redirect URL (never re-submitting any POST request).
      const rem = requireRemaining('crash recovery');
      await this.cdp.send('Page.setLifecycleEventsEnabled', { enabled: true }, Math.min(250, rem)).catch(() => {});
      if (this.lastViewport) {
        await this.setViewport(this.lastViewport.width, this.lastViewport.height, {
          deviceScaleFactor: this.lastViewport.deviceScaleFactor,
          mobile: this.lastViewport.mobile,
          timeoutMs: Math.min(250, rem),
        }).catch(() => {});
      }
      await this.goto(recoverUrlAfterCrash, { timeoutMs: requireRemaining('crash recovery goto') });
      return { url: recoverUrlAfterCrash, loaderId: recoveredLoaderId };
    }
    return { url: '', loaderId: '' };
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

  async waitForFunction(expression, { timeoutMs = 5000, pollMs = 25, label = 'waitForFunction' } = {}) {
    const deadline = Date.now() + timeoutMs;
    while (true) {
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw new TimeoutError(label, timeoutMs);
      }
      try {
        const value = await this.evaluate(expression, { timeoutMs: remaining });
        if (value) {
          return value;
        }
      } catch (err) {
        if (err instanceof TimeoutError || this.cdp.closed) {
          throw err;
        }
        if (!isTransientEvalContextError(err)) {
          throw err;
        }
      }
      const sleepMs = Math.min(pollMs, Math.max(0, deadline - Date.now()));
      if (sleepMs <= 0) {
        throw new TimeoutError(label, timeoutMs);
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
    '--no-proxy-server',
    '--disk-cache-size=1',
    '--disable-features=RenderDocument,BackForwardCache,PaintHolding,SpareRendererForSitePerProcess',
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
      const deadline = Date.now() + pageTimeout;
      const rem = (phase) => {
        const left = deadline - Date.now();
        if (left <= 0) {
          throw new TimeoutError(`openPage (${phase})`, pageTimeout);
        }
        return left;
      };

      // Always open a fresh page target instead of reusing Chrome's initial startup
      // about:blank tab, which can race with first-run browser initialization and abort
      // early subresource/module fetches with net::ERR_ABORTED.
      let target;
      try {
        target = await createNewPageTarget();
      } catch {
        const targets = await listPageTargets();
        target = targets[0];
      }
      if (!target || !target.webSocketDebuggerUrl) {
        throw new E2EAssertionError('Failed to allocate Chrome CDP page target');
      }

      const cdp = new CdpSession(target.webSocketDebuggerUrl);
      await cdp.connect(rem('cdp.connect'));
      const page = new PageController(cdp, target.id, debugPort);
      openPages.push(page);
      await page.init({ width, height, mobile, timeoutMs: rem('page.init'), settleInitial: true });

      if (url) {
        await page.goto(url, { timeoutMs: rem('page.goto') });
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
