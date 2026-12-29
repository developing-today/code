// Presence is an explicit command stream. The server expires leases on its
// clock. Client start time orders successive launches and is never a TTL.
export function presenceClient(send, {now=Date.now, uuid=()=>globalThis.crypto?.randomUUID?.()}={}) {
  let last = 0;
  return function launch({id, shard, owner}) {
    const session=uuid();
    const started=last=Math.max(now(),last+1);
    let revision=0, closed=false, pending=false;
    function command(op) {
      // Older clients without a secure UUID source retain the v1 protocol.
      const lease=session ? {session,started,revision:++revision} : undefined;
      return {op,id,shard,owner,...(lease && {lease})};
    }
    return {
      async ping() {
        if (closed || pending) return;
        pending=true;
        try {
          const ack=await send(command("ping"));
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
 * - Signed-in accounts run a `presenceClient` lease (opening ping, 30s renewals, `leave` on stop).
 * - Guests send a single `{ op: "open", id: appId }` POST (no pings, no unique user count).
 * - Launches embedded inside `/try/store/` are skipped so they never double-count.
 */
export function startPlayerPresence({
  appId,
  env = globalThis,
  fetchImpl = globalThis.fetch?.bind(globalThis),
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
    return { active: false, ready: Promise.resolve({ mode: "skipped" }), stop() {} };
  }
  let stopped = false;
  let sessionClosed = false;
  let timer = null;
  let session = null;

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

  async function sendStore(command) {
    const res = await fetchImpl(apiPath, {
      method: "POST",
      referrerPolicy: "same-origin",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(command),
      keepalive: command.op === "leave" || command.op === "open",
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
    return { mode: "guest-open" };
  })();

  function stop() {
    if (stopped) return;
    stopped = true;
    clearTimer();
    const activeSession = session;
    session = null;
    if (activeSession) activeSession.leave().catch(() => {});
  }

  return { active: true, ready, stop };
}
