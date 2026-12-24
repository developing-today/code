import { hasOverride } from "./target.mjs";

const listeners = new Set();
let socket = null;
let retryTimer = null;
let failures = 0;
let ready = false;
let authStopped = false;
let lifecycleBound = false;

function streamAllowed() {
  if (typeof window === "undefined" || typeof WebSocket !== "function") return false;
  if (!/^https?:$/.test(location.protocol)) return false;
  return !hasOverride(new URLSearchParams(location.search));
}

function clearRetry() {
  if (retryTimer !== null) {
    clearTimeout(retryTimer);
    retryTimer = null;
  }
}

function disconnect() {
  clearRetry();
  const old = socket;
  socket = null;
  ready = false;
  if (old) {
    try {
      old.close(1000);
    } catch {
      /* Already closed. */
    }
  }
}

function scheduleReconnect() {
  clearRetry();
  if (!listeners.size || authStopped || !streamAllowed() || document.hidden || navigator.onLine === false) return;
  const base = Math.min(30_000, 1000 * 2 ** Math.min(failures++, 5));
  retryTimer = setTimeout(() => {
    retryTimer = null;
    connect();
  }, base + Math.floor(Math.random() * 400));
}

function connect() {
  if (!listeners.size || socket || authStopped || !streamAllowed() || document.hidden || navigator.onLine === false) return;
  const url = (location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/try/community/stream";
  let ws;
  try {
    ws = new WebSocket(url);
  } catch {
    scheduleReconnect();
    return;
  }
  socket = ws;
  ready = false;

  ws.onmessage = (event) => {
    if (ws !== socket || typeof event.data !== "string" || event.data.length > 2048) return;
    let msg;
    try {
      msg = JSON.parse(event.data);
    } catch {
      return;
    }
    if (!msg || typeof msg !== "object") return;
    if (msg.type === "ready") {
      ready = true;
      failures = 0;
    }
    window.dispatchEvent(new CustomEvent("id-private-stream", { detail: msg }));
    for (const fn of [...listeners]) {
      try {
        fn(msg);
      } catch {
        /* Isolate subscriber errors. */
      }
    }
  };

  ws.onerror = () => {
    /* Close handler drives retry or silent fallback. */
  };

  ws.onclose = (event) => {
    if (ws !== socket) return;
    const wasReady = ready;
    socket = null;
    ready = false;
    if (!wasReady && (event.code === 1008 || failures >= 2)) {
      // Avoid noisy retries when signed out or upgrades are blocked.
      authStopped = true;
      return;
    }
    scheduleReconnect();
  };
}

function bindLifecycle() {
  if (lifecycleBound || typeof window === "undefined") return;
  lifecycleBound = true;
  const resume = () => {
    if (!document.hidden && navigator.onLine !== false) {
      authStopped = false;
      connect();
    }
  };
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) disconnect();
    else resume();
  });
  window.addEventListener("online", resume);
  window.addEventListener("offline", disconnect);
  window.addEventListener("pagehide", disconnect);
  window.addEventListener("pageshow", (event) => {
    if (event.persisted) resume();
  });
}

export function subscribePrivateStream(handler) {
  if (typeof handler !== "function") return () => {};
  bindLifecycle();
  listeners.add(handler);
  authStopped = false;
  connect();
  return () => {
    listeners.delete(handler);
    if (!listeners.size) disconnect();
  };
}
