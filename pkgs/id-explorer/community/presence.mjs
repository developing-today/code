// Presence is an explicit command stream. The server expires leases on its
// clock. Client start time orders successive launches and is never a TTL.
export function presenceClient(send, {now=Date.now, uuid=()=>globalThis.crypto?.randomUUID?.()}={}) {
  let last = 0;
  return function launch({id, shard, owner}) {
    const session=uuid();
    const started=last=Math.max(now(),last+1);
    let revision=0, closed=false, pending=false;
    function command(op, extra = null) {
      // Older clients without a secure UUID source retain the v1 protocol.
      const lease=session ? {session,started,revision:++revision} : undefined;
      return {op,id,shard,owner,...(lease && {lease}),...(extra && extra)};
    }
    return {
      command(op, extra = null) {
        if (closed) return null;
        if (op === "leave") closed = true;
        return command(op, extra);
      },
      async ping({ throttled = false } = {}) {
        if (closed || pending) return;
        pending=true;
        try {
          const ack=await send(command("ping", throttled ? { throttled: true } : null));
          if (ack?.applied===false) closed=true;
        } catch (error) {
          if (closed) return;
          // Keep leave available if the acknowledgement was lost. Do not
          // retransmit an opening command on an uncertain outcome.
          throw error;
        } finally {
          pending=false;
        }
      },
      async leave() {
        if (closed) return;
        closed=true;
        // Do not await a pending ping. The final revision supersedes it.
        return send(command("leave"));
      },
    };
  };
}

const PERSONAL_ID = /^u-[a-f0-9]{64}$/;
const GUEST_SENTINEL = "u-" + "0".repeat(64);

// An opaque location has no origin to compare, even with another opaque frame.
function concreteOrigin(origin) {
  if (origin === "null") return;
  if (typeof origin === "string" && origin) return origin;
}

/**
 * Returns true when running inside the Launchpad Store modal iframe (`/try/store/`).
 * Returns false for top-level `/try/player/?app=...`, Android WebView, Super Arcade
 * cabinet iframes (`/try/super/`), and cross-origin embeds (catching SecurityError).
 */
export function isEmbeddedInStore(env = globalThis) {
  const win = env?.window ?? env;
  if (!win) return false;
  let parent;
  try {
    parent = win.parent;
  } catch {
    return false;
  }
  if (!parent || parent === win) return false;
  const origin = concreteOrigin(win.location?.origin);
  try {
    const location = parent.location;
    const parentOrigin = concreteOrigin(location?.origin);
    if (!origin || parentOrigin !== origin) return false;
    const parentPath = location.pathname;
    if (typeof parentPath === "string") {
      return parentPath === "/try/store" || parentPath.startsWith("/try/store/");
    }
  } catch {
    // Cross-origin parent throws SecurityError; fall back to referrer check below.
  }
  try {
    const frameId = win.frameElement?.id;
    const parentDoc = parent.document;
    if (origin && frameId === "session" && parentDoc?.querySelector?.("#player")) {
      return true;
    }
  } catch {
    // Cross-origin parent throws SecurityError.
  }
  const referrer = env?.document?.referrer ?? win.document?.referrer ?? "";
  if (typeof referrer === "string" && referrer) {
    try {
      // A sandboxed player can still compare the referrer with its own
      // hosted URL to avoid counting the Store launch twice.
      const href = win.location?.href;
      const site = origin ?? concreteOrigin(new URL(href).origin);
      const ref = new URL(referrer, href || undefined);
      if (site && ref.origin === site &&
          (ref.pathname === "/try/store" || ref.pathname.startsWith("/try/store/"))) {
        return true;
      }
    } catch {}
  }
  return false;
}

export function shouldReportPlayerPresence(env = globalThis, { appId, edition = null, hasOverride = false } = {}) {
  if (!appId || typeof appId !== "string" || edition || hasOverride) return false;
  const win = env?.window ?? env;
  const protocol = win?.location?.protocol ?? "";
  if (!/^https?:$/.test(protocol)) return false;
  const doc = env?.document ?? win?.document;
  const ua = env?.navigator?.userAgent ?? win?.navigator?.userAgent ?? "";
  const hosted = Boolean(doc?.body?.hasAttribute?.("data-launchpad") || /IDLaunchpadAndroid\//.test(ua));
  if (!hosted) return false;
  return !isEmbeddedInStore(env);
}

/**
 * Starts standalone player presence reporting against `/try/store/api`:
 * - Signed-in accounts run a `presenceClient` lease (opening ping, 30s renewals,
 *   `visibilitychange`/`pagehide` flushes with `navigator.sendBeacon` fallback, `leave` on stop).
 * - Guests send a single `{ op: "open", id: appId }` POST (no pings, no unique user count).
 * - Launches embedded inside `/try/store/` are skipped so they never double-count.
 */
export function startPlayerPresence({
  appId,
  env = globalThis,
  fetchImpl = globalThis.fetch?.bind(globalThis),
  sendBeaconImpl = null,
  setIntervalImpl = globalThis.setInterval?.bind(globalThis),
  clearIntervalImpl = globalThis.clearInterval?.bind(globalThis),
  intervalMs = 30_000,
  apiPath = "/try/store/api",
  profilePath = "/try/player/profile",
  edition = null,
  hasOverride = false,
  now,
  uuid,
} = {}) {
  if (!shouldReportPlayerPresence(env, { appId, edition, hasOverride }) || typeof fetchImpl !== "function") {
    return { active: false, ready: Promise.resolve({ mode: "skipped" }), flush() {}, stop() {} };
  }
  const win = env?.window ?? env;
  const doc = env?.document ?? win?.document;
  const nav = env?.navigator ?? win?.navigator;
  const beacon = typeof sendBeaconImpl === "function"
    ? sendBeaconImpl
    : (typeof nav?.sendBeacon === "function" ? nav.sendBeacon.bind(nav) : null);

  let stopped = false;
  let sessionClosed = false;
  let timer = null;
  let session = null;
  let guestActive = false;
  let guestLastFlushAt = 0;
  let lastHiddenAt = 0;
  const nowFn = () => (now ?? Date.now)();

  function clearTimer() {
    if (timer !== null && typeof clearIntervalImpl === "function") {
      clearIntervalImpl(timer);
      timer = null;
    }
  }

  function closeSessionLocally() {
    sessionClosed = true;
    clearTimer();
    session = null;
  }

  function sendBeaconPayload(command) {
    if (!beacon || !command) return false;
    try {
      const payload = JSON.stringify(command);
      const body = typeof Blob === "function"
        ? new Blob([payload], { type: "application/json" })
        : payload;
      return Boolean(beacon(apiPath, body));
    } catch {
      return false;
    }
  }

  async function sendStore(command) {
    const res = await fetchImpl(apiPath, {
      method: "POST",
      referrerPolicy: "same-origin",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(command),
      keepalive: command.op === "leave" || command.op === "open" || command.op === "guest_play" || command.throttled === true,
    });
    if (!res?.ok) {
      const status = Number(res?.status);
      if (status >= 400 && status < 500 && status !== 429) {
        if (command.op === "ping") closeSessionLocally();
        return { applied: false };
      }
      return null;
    }
    const data = await res.json().catch(() => null);
    if (command.op === "ping" && data?.applied === false) {
      closeSessionLocally();
    }
    return data;
  }

  function flushGuestPlay({ useBeacon = false } = {}) {
    if (!guestActive || !guestLastFlushAt) return false;
    const current = nowFn();
    const rawElapsed = current - guestLastFlushAt;
    guestLastFlushAt = current;
    const guestPlayMs = Math.min(Math.max(0, Math.floor(rawElapsed)), Math.max(intervalMs * 2, 60_000));
    if (guestPlayMs <= 0) return false;
    const cmd = { op: "guest_play", id: appId, guestPlayMs };
    if (useBeacon && beacon && sendBeaconPayload(cmd)) return true;
    sendStore(cmd).catch(() => {});
    return true;
  }

  function flush({ useBeacon = false, throttled = false } = {}) {
    if (stopped) return false;
    if (guestActive) return flushGuestPlay({ useBeacon });
    if (sessionClosed || !session) return false;
    if (useBeacon && beacon) {
      const cmd = session.command("ping", throttled ? { throttled: true } : null);
      if (cmd && sendBeaconPayload(cmd)) return true;
      if (cmd) {
        sendStore(cmd).catch(() => {});
        return true;
      }
      return false;
    }
    session.ping({ throttled }).catch(() => {});
    return true;
  }

  const onVisibilityChange = () => {
    if (stopped) return;
    if (guestActive) {
      if (doc?.visibilityState === "hidden") {
        flushGuestPlay({ useBeacon: true });
      } else if (doc?.visibilityState === "visible") {
        guestLastFlushAt = nowFn();
      }
      return;
    }
    if (sessionClosed || !session) return;
    if (doc?.visibilityState === "hidden") {
      lastHiddenAt = nowFn();
      flush({ useBeacon: true });
    } else if (doc?.visibilityState === "visible") {
      const elapsed = lastHiddenAt ? nowFn() - lastHiddenAt : 0;
      lastHiddenAt = 0;
      flush({ throttled: elapsed >= intervalMs });
    }
  };

  const onPageHide = () => {
    stop({ useBeacon: true });
  };

  if (typeof doc?.addEventListener === "function") {
    doc.addEventListener("visibilitychange", onVisibilityChange);
  }
  if (typeof win?.addEventListener === "function") {
    win.addEventListener("pagehide", onPageHide);
  }

  function detachListeners() {
    if (typeof doc?.removeEventListener === "function") {
      doc.removeEventListener("visibilitychange", onVisibilityChange);
    }
    if (typeof win?.removeEventListener === "function") {
      win.removeEventListener("pagehide", onPageHide);
    }
  }

  const ready = (async () => {
    let owner = null;
    try {
      const res = await fetchImpl(profilePath, { cache: "no-store" });
      if (stopped) return { mode: "stopped" };
      if (!res?.ok) return { mode: "error" };
      const profile = await res.json();
      if (stopped) return { mode: "stopped" };
      if (profile === null || typeof profile !== "object" || Array.isArray(profile)) {
        return { mode: "error" };
      }
      if (
        typeof profile.id === "string" &&
        profile.id !== GUEST_SENTINEL &&
        PERSONAL_ID.test(profile.id)
      ) {
        owner = profile.id;
      }
    } catch {
      return { mode: stopped ? "stopped" : "error" };
    }
    if (stopped) return { mode: "stopped" };
    if (owner) {
      const launch = presenceClient(sendStore, { ...(now && { now }), ...(uuid && { uuid }) });
      session = launch({ id: appId, shard: 1, owner });
      try {
        await session.ping();
      } catch {}
      if (!stopped && !sessionClosed && session && typeof setIntervalImpl === "function") {
        timer = setIntervalImpl(() => {
          if (!stopped && !sessionClosed && session) session.ping().catch(() => {});
        }, intervalMs);
      }
      return { mode: "presence", owner };
    }
    try {
      await sendStore({ op: "open", id: appId });
    } catch {}
    if (!stopped) {
      guestActive = true;
      guestLastFlushAt = nowFn();
      if (typeof setIntervalImpl === "function") {
        timer = setIntervalImpl(() => {
          if (!stopped && guestActive && doc?.visibilityState !== "hidden") {
            flushGuestPlay({ useBeacon: false });
          }
        }, intervalMs);
      }
    }
    return { mode: "guest-open" };
  })();

  function stop({ useBeacon = false } = {}) {
    if (stopped) return;
    if (guestActive) {
      flushGuestPlay({ useBeacon });
      guestActive = false;
    }
    stopped = true;
    clearTimer();
    detachListeners();
    const activeSession = session;
    session = null;
    if (!activeSession) return;
    if (useBeacon && beacon) {
      const cmd = activeSession.command("leave");
      if (cmd && sendBeaconPayload(cmd)) return;
      if (cmd) {
        sendStore(cmd).catch(() => {});
        return;
      }
    }
    activeSession.leave().catch(() => {});
  }

  return { active: true, ready, flush, stop };
}
