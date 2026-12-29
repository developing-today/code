// One trusted, named opening, including its first successful authored demo.
// These identities are host-side. A cloned handle, another variant or a
// second verification cannot claim the opening's transport a second time.
import { measureReleaseSizes } from "../player/release-sizes.mjs";
import { demoMeterScope } from "../player/isolation/release-demo.mjs";
import { createRunMeter, runObservation, runScope, trackVisibleFrames } from "../player/run-metering.mjs";

const deliveries = new WeakMap();
const demonstrations = new WeakMap();
const monitors = new WeakMap();
const cacheClass = transfer => transfer.requests === 0 ? "warm" : transfer.cacheHits ? "partial" : "cold";

// A trusted host pins one principal, script, release and budget. Give the
// dashboard this read-only variant. Only this module retains write handles.
export function releaseSessionMeter({ record, settingsHash, budget, demo, allowed, signal, document,
  publish, publishFrames, retentionMs }) {
  if (!(signal instanceof AbortSignal) || signal.aborted || typeof allowed !== "function" ||
      typeof demo !== "string" || !/^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(demo) ||
      [publish, publishFrames].some(fn => fn !== undefined && typeof fn !== "function"))
    throw Error("Invalid release meter");
  const scope = demoMeterScope(record, settingsHash), source = budget.source;
  const variant = { variantHash: scope.variantHash }, stores = new Map();
  function granted(action, tags) {
    try { return !signal.aborted && allowed(action, tags) === true && !signal.aborted; }
    catch { return false; }
  }
  for (const cache of ["cold", "warm", "partial"]) {
    const tags = runScope({ ...scope, source, cache });
    stores.set(cache, { tags, meter: createRunMeter(tags, { retentionMs }) });
    variant[cache] = ms => {
      if (!granted("aggregate", tags)) throw Error("Release meter unavailable");
      return stores.get(cache).meter.report(ms);
    };
  }
  let tracking;
  monitors.set(variant, (delivery, requested, budgetSource) => {
    if (requested !== demo || budgetSource !== source ||
        !Object.entries(scope).every(([k, v]) => delivery.scope[k] === v)) return;
    const { transfer, startup, finished } = delivery;
    const { tags, meter } = stores.get(cacheClass(transfer));
    const permitted = () => granted("write", tags);
    if (!permitted()) return;
    return {
      frames(current) {
        if (tracking || !document) return;
        tracking = trackVisibleFrames({ document, signal,
          current() {
            try { return permitted() && current(); } catch { return false; }
          },
          observe: ms => meter.frame(ms),
          publish: publishFrames && (values => publishFrames(tags, values, signal)),
          done: () => { tracking = undefined; },
        });
        return tracking;
      },
      record(observations) {
        // The wire cost is shared by all three passes. Attribute it only
        // to run. Keep pack checks distinct from worker verification.
        for (const [i, row] of observations.entries()) {
          if (!permitted()) return;
          const receipt = { ...row, source };
          const metrics = { ...scope, demoPass: ["run", "reload", "replay"][i] };
          if (!i) Object.assign(metrics, transfer, { startup: {
            start: startup.start, boot: { begin: startup.start, end: finished },
            fetch: startup.fetch, packVerification: startup.verification,
          } });
          if (!meter.observe(receipt, metrics) || !publish || !permitted()) continue;
          try {
            const sample = runObservation(tags, receipt, metrics);
            Promise.resolve(publish(tags, sample, signal)).catch(() => {});
          } catch { /* Delivery cannot change the verified result. */ }
        }
      },
    };
  });
  signal.addEventListener("abort", () => {
    monitors.delete(variant);
    stores.clear();
  }, { once: true });
  return Object.freeze(variant);
}

// Frame intervals describe a visible host during a demo attempt, never
// the wait for the viewer to choose a demo or the later size calculation.
export function startDemoFrames({ host, packed, demo, current, boot, record }) {
  try {
    const monitor = monitors.get(host.sessionMeter), delivery = deliveries.get(packed);
    if (monitor && delivery?.id === boot && current() &&
        demoMeterScope(record, host.settingsHash).variantHash === delivery.scope.variantHash)
      return monitor(delivery, demo, host.budget.source)?.frames(current);
  } catch { /* Optional host instrumentation. */ }
}

export function recordDelivery(handle, id, scope, transfer, startup) {
  deliveries.set(handle, {
    id, scope: { ...scope }, transfer: { ...transfer }, startup: structuredClone(startup),
    finished: performance.now(),
  });
  return handle;
}

export function recordDemonstration(verified, metering) {
  demonstrations.set(verified, metering);
  return verified;
}

const phase = span => span === undefined ? null : span.end - span.begin;

// This is deliberately outside the execution and authorization path.
// The caller handles any observer failure. No artifact, script, source
// path, account or graph reference crosses the callback boundary.
export async function reportReleaseSession({ host, current, packed, checked, boot, record, bytes }) {
  const monitor = monitors.get(host.sessionMeter);
  if (!monitor && typeof host.observeReleaseSession !== "function") return;
  const scope = demoMeterScope(record, host.settingsHash);
  const { signal, summary: { steps, buildSha256: demoBuild } } = checked;
  const delivery = deliveries.get(packed);
  const receipts = demonstrations.get(checked);
  if (!delivery || delivery.id !== boot || receipts?.length !== 3 || signal.aborted ||
      !current() || delivery.scope.appId !== scope.appId || delivery.scope.variantHash !== scope.variantHash ||
      delivery.scope.buildSha256 !== scope.buildSha256 || demoBuild !== scope.buildSha256) return;
  deliveries.delete(packed);
  demonstrations.delete(checked);
  const { transfer, startup, finished } = delivery;
  const source = host.budget.source;
  const observations = receipts.map(receipt => runObservation({ ...scope, source }, receipt));
  // verifyDemo checks every pass offline with no effects or live graph
  // authority. Its 0 bytes apply only to those passes, never a later run.
  if (observations.some(row => row.outcome !== "complete" || row.partial || row.bandwidthBytes !== 0 ||
      row.moduleBytes !== bytes.length || (row.pulls ?? 0) !== 0)) return;
  try { monitor?.(delivery, checked.summary.demo, source)?.record(observations); }
  catch { /* The independent sizes report remains available. */ }
  if (typeof host.observeReleaseSession !== "function") return;
  const [run] = observations;
  const passes = observations.map((row, i) => Object.freeze({
    pass: ["run", "reload", "replay"][i], elapsedMs: row.elapsedMs,
    graphPulls: row.pulls ?? 0, graphBytes: row.bandwidthBytes,
  }));
  const { appId, buildSha256, variantHash } = scope;
  const sourceLengths = await host.releaseSourceLengths?.({ appId, buildSha256, variantHash });
  if (signal.aborted || !current()) return;
  const sizes = await measureReleaseSizes({ appId, buildSha256, bytes, sourceLengths });
  if (signal.aborted || !current()) return;
  // Boot traffic, bytes satisfied by the local inventory and measured
  // gzip size overlap. They are separate measures, never additive.
  const report = Object.freeze({
    schema: "id.roc.release-session/v1", appId, buildSha256, variantHash,
    scope: "Verified boot payload and offline demo only",
    cache: cacheClass(transfer),
    sizes, transfer: Object.freeze({
      requests: transfer.requests, transferredBytes: transfer.transferredBytes,
      bootPackReads: transfer.bootPackReads, bootPackBytes: transfer.bootPackBytes,
      cacheHits: transfer.cacheHits, cacheBytes: transfer.cacheBytes,
    }),
    startup: Object.freeze({
      bootMs: finished - startup.start,
      fetchMs: phase(startup.fetch), packVerificationMs: phase(startup.verification),
      workerVerificationMs: run.verificationMs, instantiateMs: run.instantiateMs,
      initMs: run.initMs, firstViewMs: run.firstViewMs,
    }),
    demo: Object.freeze({
      steps, passes: Object.freeze(passes),
      graphPulls: passes.reduce((n, pass) => n + pass.graphPulls, 0),
      graphBytes: passes.reduce((n, pass) => n + pass.graphBytes, 0),
    }),
  });
  await host.observeReleaseSession(report);
}
