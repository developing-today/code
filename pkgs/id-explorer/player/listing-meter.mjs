// Only the trusted host may mount this view, after admitting an exact
// release. No app command, account ID or session token crosses the observer.
import { demoMeterScope } from "./isolation/release-demo.mjs";
import { createRunMeter, runObservation, runScope } from "./run-metering.mjs";
import { showRunDashboard } from "./run-dashboard.mjs";

const active = new WeakMap();

export function listingMeter({ region, signal, allowed, record, budget, cache = "unknown",
  windowMs = 900_000, settingsHash, sizes, publish, publishFrames }) {
  if (!region?.isConnected || !(signal instanceof AbortSignal) || typeof allowed !== "function" ||
      [publish, publishFrames].some(fn => fn !== undefined && typeof fn !== "function")) throw Error("invalid listing meter");
  active.get(region)?.();
  const tags = runScope({ ...demoMeterScope(record, settingsHash), source: budget.source, cache });
  const { appId, buildSha256, source, variantHash } = tags;
  const lifetime = new AbortController();
  let meter = createRunMeter(tags, { retentionMs: windowMs });
  let unmount;
  function close() {
    if (!meter) return;
    meter = undefined;
    signal.removeEventListener("abort", close);
    if (active.get(region) === close) active.delete(region);
    lifetime.abort();
    unmount?.();
  }
  function current() {
    try {
      if (meter && region.isConnected && !signal.aborted && active.get(region) === close &&
          allowed(tags) === true && !lifetime.signal.aborted) return true;
    } catch { /* authorization is unavailable */ }
    close();
    return false;
  }
  function report() {
    if (!current()) throw Error("listing meter unavailable");
    return meter.report(windowMs);
  }
  function refresh() {
    if (!current()) return false;
    unmount?.refresh();
    return current();
  }
  function observe(receipt, measurements) {
    if (!current()) return false;
    try {
      if (!meter.observe(receipt, measurements)) {
        refresh();
        return false;
      }
      // The existing receipt allowlist drops text, arguments and payloads.
      // Never send the original object or wait for a collector during play.
      if (publish && current()) {
        try {
          const row = runObservation(tags, receipt, measurements);
          if (current()) Promise.resolve(publish(tags, row, lifetime.signal)).catch(() => {});
        } catch { /* a failed collector cannot interrupt execution */ }
      }
      return refresh();
    } catch { return false; }
  }
  // Measure only consecutive visible host frames while an interaction
  // is in flight. Never include idle time between commands or a hidden tab.
  let stopFrames;
  function trackFrames() {
    if (!current() || stopFrames) return;
    const doc = region.ownerDocument, screen = doc.defaultView;
    const queue = [];
    let previous, scheduled, stopped = false;
    function publishBatch() {
      if (!queue.length || !current()) return;
      const batch = queue.splice(0);
      try { Promise.resolve(publishFrames(tags, batch, lifetime.signal)).catch(() => {}); }
      catch { /* A collector failure cannot interrupt the interaction. */ }
    }
    function reset() { previous = undefined; }
    function cancel() {
      if (stopped) return;
      stopped = true;
      stopFrames = undefined;
      lifetime.signal.removeEventListener("abort", cancel);
      doc.removeEventListener("visibilitychange", reset);
      screen.cancelAnimationFrame(scheduled);
    }
    function tick(at) {
      if (stopped || !current()) return;
      if (doc.visibilityState !== "visible") reset();
      else {
        const interval = at - previous;
        previous = at;
        if (interval > 0 && meter.frame(interval) && publishFrames) {
          queue.push(interval);
          if (queue.length === 256) publishBatch();
        }
      }
      if (!stopped) scheduled = screen.requestAnimationFrame(tick);
    }
    scheduled = screen.requestAnimationFrame(tick);
    stopFrames = cancel;
    doc.addEventListener("visibilitychange", reset);
    lifetime.signal.addEventListener("abort", cancel, { once: true });
    return () => {
      if (stopped) return;
      cancel();
      publishBatch();
    };
  }
  active.set(region, close);
  if (!current()) throw Error("listing meter unavailable");
  signal.addEventListener("abort", close, { once: true });
  try {
    unmount = showRunDashboard(region, { signal: lifetime.signal, appId, buildSha256, source,
      sizes, windowMs, variants: [{ variantHash, [cache]: report }] });
    if (!current()) throw Error("listing meter unavailable");
  } catch (error) {
    close();
    throw error;
  }
  return Object.freeze({ observe, report, refresh, close, trackFrames,
    frame: ms => current() && meter.frame(ms) });
}
