// One trusted, named opening, including its first successful authored demo.
// These identities are host-side. A cloned handle, another variant or a
// second verification cannot claim the opening's transport a second time.
import { measureReleaseSizes } from "../player/release-sizes.mjs";
import { demoMeterScope } from "../player/isolation/release-demo.mjs";
import { runObservation } from "../player/run-metering.mjs";

const deliveries = new WeakMap();
const demonstrations = new WeakMap();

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
  if (typeof host.observeReleaseSession !== "function") return;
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
    cache: transfer.requests === 0 ? "warm" : transfer.cacheHits ? "partial" : "cold",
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
