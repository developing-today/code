# Automatic reads and presence in ID apps

Many panels can coexist in one window. Import the shared module once by
its canonical URL so the store, embedded discussions, groups and Haven
use the same local queue. Another tab or iframe has its own JS realm and
queue. Every watch retains its own credentials, results and lifetime.

## Add a live view

```js
import { readJson, retryAfter, watchReads } from "/try/community/refresh.mjs";

export function showFeed({ element, url, render, showFailure, isEditing }) {
  const lifetime = new AbortController();
  const refresh = watchReads({
    immediate: true,
    interval: 30_000,
    signal: lifetime.signal,
    enabled: () => element.isConnected && !element.hidden && !isEditing(),
    async read(signal) {
      const response = await fetch(url, { signal, cache: "no-store", mode: "same-origin" });
      const result = await readJson(response);
      if (!response.ok) {
        throw Object.assign(new Error(result.error || "Feed unavailable"), {
          retryAfterMs: retryAfter(response),
        });
      }
      return result;
    },
    apply: render,
    onError: showFailure,
  });
  return {
    beforeEdit: refresh.defer,
    disconnect: () => lifetime.abort(),
  };
}
```

The watch also exposes `invalidate()`. Call it on a change hint from a
WebSocket, local replica or tab switch. An idle watcher advances its deadline.
A busy watcher schedules one follow-up. Hints cannot bypass Retry-After or
start reads more often than once per second for intervals longer than that.
The timer remains a fallback when events are unavailable.

Call `beforeEdit()` before an explicit action. It cancels an active read and
delays the next automatic read by one normal interval. Use `disconnect()`
or the returned watch's `stop()` on route, viewer or resource changes.
Capture a specific resource per watch. Recheck the response's viewer before
showing any private data. Clearing a watcher does not clear rendered content.

Keep `enabled`, `apply` and `onError` synchronous. The scheduler rechecks
eligibility before applying a result. If a legacy reader renders internally,
check its signal and selection again after each await. All asynchronous
work must settle on abort, including body consumption. An uncooperative
reader keeps its slot until it settles, even after a timeout. This preserves
the concurrency bound. Only repeat safe operations, including the explicit
group read command. Never use automatic reads to retry publication,
purchases, saves or other mutations.

## Host policy

- The browser pool defaults to `concurrency = 4` active reads and
  `capacity = 4096` subscriptions per realm. `createReadPool` throws
  `RangeError("Invalid read pool limits")` if either limit is not a positive
  safe integer, and `watch()` throws `RangeError("Read pool is full")` once
  active registrations reach `capacity`. Mount active views only. Use
  explicit pagination for long lists.
- One indexed deadline queue holds at most one entry per watch. A shared
  timer wakes due work in deadline order, with FIFO ties. `watch()` defaults
  to `minSpacing = 1000` ms and `timeout = 15000` ms, enforces positive safe
  integers up to `2147483647` ms (`maxWait`), and passes
  `Error("Background read timed out")` to `onError` on timeout. One watch
  never overlaps itself.
- Intervals start after completion with up to 20% jitter. Hidden, offline
  and page-cache transitions abort automatic reads. Resume spreads them
  over up to five seconds. Failure doubles the interval up to five minutes
  or the normal interval, whichever is longer, scheduling the next attempt
  after `Math.max(hint, backoff) + jitter(Math.min(5000, backoff / 4))`. A
  longer server Retry-After delay survives reconnects. Success resets the
  delay.
- For headless hosts import `createReadPool`, pass `concurrency` and
  `capacity`, and call `pool.watch(options)`. Use `pool.pause(true)` on
  disconnect and `pool.pause(false)` on return. The optional `now`,
  `random`, `schedule` and `clear` hooks support virtual clocks.
  `pool.stats()` returns `{ started, peak, failed, timeouts, cancelled,
skipped, running, paused, watching, queued }` without retaining payloads.

## Presence

`presenceClient(send, { now = Date.now, uuid = () => globalThis.crypto?.randomUUID?.() })`
from `/try/community/presence.mjs` returns a launch function. Give it a
catalog `id`, `shard` and signed-in `owner`. Call `ping()` on launch and
every 30 seconds, then `leave()` on close. Use keepalive for leave on page
exit. The handle coalesces simultaneous pings, closes once, and auto-closes
(`closed = true`) if a `ping()` ack returns `{ applied: false }`. `leave()`
does not await a pending `ping()` so its incremented `revision` supersedes
the in-flight ping immediately. New servers use session IDs, start times
and increasing revisions to reject reordered commands. A v1 endpoint
accepts these fields but cannot enforce ordering. Hosts without secure UUID
generation continue to send legacy commands. Server time determines
occupancy.

`/try/community/presence.mjs` also exports standalone player presence
helpers so launches outside the Store modal iframe report activity without
double-counting:

- `isEmbeddedInStore(env = globalThis)` returns `true` only when running
  inside `/try/store/` (checking same-origin parent pathname, `#session` +
  `#player` frame markers, and same-origin `document.referrer`) and returns
  `false` for top-level `/try/player/?app=...`, Android WebView, Super
  Arcade `/try/super/` cabinet iframes, and cross-origin embeds.
- `shouldReportPlayerPresence(env = globalThis, { appId, edition = null,
  hasOverride = false } = {})` requires `http:`/`https:`, a hosted player
  (`data-launchpad` body attribute or `IDLaunchpadAndroid/` user agent),
  no `edition` or `hasOverride`, and `!isEmbeddedInStore(env)`.
- `startPlayerPresence({ appId, env, fetchImpl, setIntervalImpl,
  clearIntervalImpl, intervalMs = 30_000, apiPath = "/try/store/api",
  profilePath = "/try/player/profile", edition = null,
  hasOverride = false, now, uuid } = {})` resolves `profilePath` and runs
  a `presenceClient` lease (`shard: 1`, 30 s renewals, keepalive `leave` on
  `stop()`) for signed-in `u-<64 hex>` accounts (rejecting the all-zero
  `u-000...000` guest sentinel), sends a single keepalive
  `{ op: "open", id: appId }` POST for signed-out guests, aborts without
  guest-open fallback on profile HTTP/JSON errors, and clears the renewal
  timer and closes locally on non-429 4xx responses or `{ applied: false }`
  ping acknowledgements while retrying transient 5xx/429 errors.

## Verification on Fleet

Run `node --test test/refresh.test.mjs test/presence.test.mjs test/player-presence.test.mjs`
from `pkgs/id-explorer` (`test/player-presence.test.mjs` adds five named
oracles covering `isEmbeddedInStore`, `shouldReportPlayerPresence`, and
`startPlayerPresence`). The deterministic tests model request timing and
reconnect distribution. They do not measure a public server. With project
dependencies, Playwright and matching browser engines installed, run
`node test/refresh-browser.mjs` with `ID_TEST_BROWSER` set to `chromium`,
`firefox` or `webkit`. The browser fixture serves the real modules on an
isolated origin and controls graph replies. The separate discussion, store
and Haven integration suites exercise persistence, staged assets and writes.

Run `node test/store-worker.mjs --load` to drive 2,048 synthetic accounts
against catalog listing `id = "irc"` through one local SQLite Durable
Object. The test uses the same presence client as Launchpad. Up to 64
requests run concurrently. It checks distinct
saved libraries, 2,048 simultaneously live leases, renewals, departures and
the final peak. Reported percentiles include local routing and JSON parsing.
The harness supplies authenticated publisher IDs directly to the store and
omits sign-in, WAN latency and the public edge. Keep this test isolated.
