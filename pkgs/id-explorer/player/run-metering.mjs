// One trusted host owns this window for a single principal and release.
// Give the sandbox only observe, never the read handles. Discard the window
// on sign-out. The collector has no shared user index or external exporter.
const workerCounters = ["moduleBytes", "inputBytes", "outputBytes", "memoryBytes",
  "bandwidthBytes", "effects", "fuel", "pulls", "retries", "verifiedChunks", "dataBytes", "metadataBytes"];
const transferCounters = ["requests", "transferredBytes", "dependencyReads", "dependencyBytes",
  "bootPackReads", "bootPackBytes", "syncs", "syncBytes", "cacheHits", "cacheBytes"];
const durations = ["fetch", "verification", "init", "boot", "packVerification"];
const workerTimings = ["verificationMs", "instantiateMs", "initMs", "firstViewMs", "actionsMs"];
const demoPasses = ["run", "reload", "replay"];
// The collector and the private dashboard share this closed vocabulary.
// Never promote an arbitrary worker, transport or permission error to a label.
export const runOutcomeLabels = Object.freeze({
  complete: "Completed", budget: "Invalid budget", admission: "Admission", provenance: "Provenance",
  review: "Review", library: "Library", privileges: "Privileges", capability: "Capability",
  revoked: "Revoked", disconnected: "Disconnected", input: "Input", replay: "Replay", time: "Time limit",
  cancelled: "Cancelled", worker: "Worker failure", size: "Module size", profile: "Profile",
  invalid_wasm: "Invalid Wasm", imports: "Imports", abi: "ABI", start: "Start function",
  instrumentation: "Instrumentation", artifact: "Artifact mismatch", memory: "Memory limit",
  fuel: "Fuel limit", inputBytes: "Input byte limit", outputBytes: "Output byte limit",
  bandwidthBytes: "Bandwidth limit", outputBounds: "Output bounds", effects: "Effect limit", wants: "Wants",
  unavailable: "Unavailable", bad_range: "Invalid range", result_too_large: "Result size",
  bad_content: "Invalid content", guest: "Guest failure", maxOpen: "Open read limit",
  inFlightBytes: "In-flight byte limit", maxObjectBytes: "Object size limit",
  not_found: "Object missing", cursor: "Invalid page cursor", bad_page: "Invalid page",
  "duplicate-scope": "Duplicate permission scope",
});
const outcomes = new Set(Object.keys(runOutcomeLabels));
const incomplete = new Set(["worker", "time", "cancelled", "revoked", "disconnected"]);
const hash = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const tag = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const count = value => Number.isSafeInteger(value) && value >= 0;
const milliseconds = value => Number.isFinite(value) && value >= 0 && value <= Number.MAX_SAFE_INTEGER;

function requireValid(ok) {
  if (!ok) throw new TypeError("Invalid metering observation or scope");
}

// Timings must come from the same monotonic clock. Stages may overlap.
// Never infer an unobserved phase from total execution time.
function startupMetrics(startup) {
  const { start, firstInteractive } = startup;
  requireValid(milliseconds(start));
  const metrics = {};
  if (firstInteractive !== undefined) {
    requireValid(milliseconds(firstInteractive) && firstInteractive >= start);
    metrics.firstInteractiveMs = firstInteractive - start;
  }
  for (const key of durations) {
    const phase = startup[key];
    if (phase === undefined) continue;
    const { begin, end } = phase;
    requireValid(milliseconds(begin) && milliseconds(end) && start <= begin && begin <= end &&
      (firstInteractive === undefined || end <= firstInteractive));
    metrics[key + "Ms"] = end - begin;
  }
  if (startup.boot !== undefined) {
    requireValid(startup.boot.begin === start);
    for (const part of [startup.fetch, startup.packVerification])
      if (part !== undefined) requireValid(part.end <= startup.boot.end);
  }
  return metrics;
}

function copyCounters(target, input, fields) {
  for (const key of fields) {
    const value = input[key];
    if (value === undefined) continue;
    requireValid(count(value));
    target[key] = value;
  }
}

// Only host-issued trace context, never baggage, URLs or free-form names.
// Trace identifiers can link receipts but must not multiply metric series.
export function copyTrace(row, { traceId, spanId, parentSpanId }) {
  const span = value => typeof value === "string" && /^[0-9a-f]{16}$/.test(value) && !/^0+$/.test(value);
  requireValid(typeof traceId === "string" && /^[0-9a-f]{32}$/.test(traceId) && !/^0+$/.test(traceId) &&
    span(spanId) && (parentSpanId === undefined || span(parentSpanId) && parentSpanId !== spanId));
  row.traceId = traceId;
  row.spanId = spanId;
  if (parentSpanId !== undefined) row.parentSpanId = parentSpanId;
}

// Exact nearest ranks. A percentile needs at least one observation in its
// upper tail. n=0 is missing, otherwise null means insufficient coverage.
export function distribution(values) {
  values.sort((a, b) => a - b);
  const n = values.length;
  const rank = p => n * (100 - p) >= 100 ? values[Math.ceil(n * p / 100) - 1] : null;
  return { n, p50: rank(50), p90: rank(90), p99: rank(99) };
}

function summarize(receipts) {
  const outcomes = {};
  for (const { outcome } of receipts) outcomes[outcome] = (outcomes[outcome] ?? 0) + 1;
  // A terminated worker's last counters are only lower bounds. Its parent
  // measured elapsedMs and each reported worker stage already finished.
  const complete = receipts.filter(row => !row.partial);
  const metrics = {}, totals = {};
  for (const key of ["elapsedMs", ...workerCounters, ...transferCounters,
    ...workerTimings, "fetchMs", "firstInteractiveMs", "bootMs", "packVerificationMs"]) {
    const rows = workerCounters.includes(key) ? complete : receipts;
    const values = rows.map(row => row[key]).filter(value => value !== undefined);
    metrics[key] = distribution(values);
    if (transferCounters.includes(key)) {
      const total = values.reduce((sum, value) => sum + value, 0);
      totals[key] = values.length && Number.isSafeInteger(total) ? total : null;
    }
  }
  return { n: receipts.length, partial: receipts.length - complete.length, outcomes, metrics, totals };
}

// Full sampling with bounded retention. Keep frame pressure independent of
// run receipts, and disclose when a requested range has lost observations.
function ring(capacity, retentionMs) {
  const rows = new Array(capacity);
  let first = 0, length = 0, overwritten = 0, lastLost = -Infinity;
  function remove() {
    rows[first] = undefined;
    first = (first + 1) % capacity;
    --length;
  }
  function expire(at) {
    while (length && rows[first].at <= at - retentionMs) remove();
  }
  return {
    push(row) {
      expire(row.at);
      if (length === capacity) {
        lastLost = rows[first].at;
        ++overwritten;
        remove();
      }
      rows[(first + length++) % capacity] = Object.freeze(row);
    },
    read(at, since) {
      expire(at);
      const samples = [];
      for (let i = 0; i < length; ++i) {
        const row = rows[(first + i) % capacity];
        if (row.at > since) samples.push(row);
      }
      return { samples, truncated: lastLost > since, overwritten };
    },
  };
}

// Shared with the host's SQLite Durable Object. Never store the input
// object. Only the checked fields below may cross the collection boundary.
export function runObservation({ appId, buildSha256, variantHash, source }, receipt, measurements = {}) {
  const { elapsedMs, outcome, partial } = receipt;
  requireValid(receipt.source === source && outcomes.has(outcome) && milliseconds(elapsedMs) &&
    partial === incomplete.has(outcome));
  const row = { elapsedMs, outcome, partial };
  copyCounters(row, receipt, workerCounters);
  copyCounters(row, measurements, transferCounters);
  if (measurements.demoPass !== undefined) {
    requireValid(demoPasses.includes(measurements.demoPass) && measurements.appId === appId &&
      measurements.buildSha256 === buildSha256 && measurements.variantHash === variantHash);
    row.demoPass = measurements.demoPass;
  }
  for (const key of workerTimings) {
    if (receipt[key] === undefined) continue;
    requireValid(milliseconds(receipt[key]));
    row[key] = receipt[key];
  }
  // Explicit host startup spans take precedence when supplied.
  if (measurements.startup !== undefined) Object.assign(row, startupMetrics(measurements.startup));
  if (measurements.trace !== undefined) copyTrace(row, measurements.trace);
  return row;
}

export function runReport({ receipts, frames, ...window }) {
  const summary = summarize(receipts);
  if (receipts.some(row => row.demoPass)) {
    summary.demo = Object.fromEntries(demoPasses.map(pass =>
      [pass, summarize(receipts.filter(row => row.demoPass === pass))]));
  }
  const intervals = frames.map(row => row.frameMs);
  summary.metrics.frameMs = distribution(intervals);
  const fps = intervals.length ? 1000 * intervals.length / intervals.reduce((sum, ms) => sum + ms, 0) : null;
  return { ...window, ...summary, fps };
}

export function runScope({ appId, buildSha256, variantHash, cache, source }) {
  requireValid(tag(appId) && hash(buildSha256) && hash(variantHash) && tag(source) &&
    ["cold", "warm", "partial", "unknown"].includes(cache));
  return Object.freeze({ appId, buildSha256, variantHash, cache, source });
}

export function runFrame(frameMs) {
  requireValid(milliseconds(frameMs) && frameMs > 0 && Number.isFinite(1000 / frameMs));
  return { frameMs };
}

/**
 * Trusted tags come from admission, the pinned dependency/settings variant,
 * the measured cache state and the host budget. Observe receives exactly the
 * runIsolated metering object plus optional host measurements. Wire bytes
 * must be measured independently of guest memory and decoded object sizes.
 * Receipt timestamps are host ingestion times in epoch ms. Read windows
 * exclude the lower bound and include the upper bound.
 */
export function createRunMeter(input,
  { now = Date.now, retentionMs = 900_000, capacity = 512, frameCapacity = 4096 } = {}) {
  const tags = runScope(input);
  requireValid(count(capacity) && capacity > 0 && capacity <= 4096 &&
    count(frameCapacity) && frameCapacity > 0 && frameCapacity <= 65536 &&
    count(retentionMs) && retentionMs > 0 && retentionMs <= 86_400_000 && typeof now === "function");
  const runs = ring(capacity, retentionMs), frames = ring(frameCapacity, retentionMs);
  let last = 0, droppedRuns = 0, droppedFrames = 0;
  function clock() {
    const at = now();
    requireValid(count(at) && at >= last);
    last = at;
    return at;
  }
  function observe(receipt, measurements = {}) {
    try {
      const row = runObservation(tags, receipt, measurements);
      runs.push({ ...row, at: clock() });
      return true;
    } catch {
      ++droppedRuns;
      return false;
    }
  }
  function frame(frameMs) {
    try {
      frames.push({ ...runFrame(frameMs), at: clock() });
      return true;
    } catch {
      ++droppedFrames;
      return false;
    }
  }
  function read(windowMs = retentionMs) {
    requireValid(count(windowMs) && windowMs > 0 && windowMs <= retentionMs);
    const through = clock(), since = through - windowMs;
    const run = runs.read(through, since), frame = frames.read(through, since);
    return {
      tags, since, through, truncated: { runs: run.truncated, frames: frame.truncated },
      lifetimeLoss: { droppedRuns, droppedFrames, overwrittenRuns: run.overwritten, overwrittenFrames: frame.overwritten },
      receipts: run.samples, frames: frame.samples,
    };
  }
  function report(windowMs = retentionMs) {
    return runReport(read(windowMs));
  }
  return Object.freeze({ observe, frame, read, report });
}

// Shared by warm listing interactions and signed release demonstrations.
// Never bridge a hidden interval or flush a pending batch after withdrawal.
export function trackVisibleFrames({ document: doc, signal, current, observe, publish, done }) {
  const screen = doc.defaultView, queue = [];
  let previous, scheduled, stopped = false;
  function publishBatch() {
    if (!queue.length || !current()) return;
    const batch = queue.splice(0);
    try { Promise.resolve(publish(batch)).catch(() => {}); }
    catch { /* A collector failure cannot interrupt the interaction. */ }
  }
  function reset() { previous = undefined; }
  function cancel() {
    if (stopped) return;
    stopped = true;
    signal.removeEventListener("abort", cancel);
    doc.removeEventListener("visibilitychange", reset);
    screen.cancelAnimationFrame(scheduled);
    done();
  }
  function tick(at) {
    if (stopped || !current()) return cancel();
    if (doc.visibilityState !== "visible") reset();
    else {
      const interval = at - previous;
      previous = at;
      if (interval > 0 && observe(interval) && publish) {
        queue.push(interval);
        if (queue.length === 256) publishBatch();
      }
    }
    if (!stopped) scheduled = screen.requestAnimationFrame(tick);
  }
  if (signal.aborted) return;
  scheduled = screen.requestAnimationFrame(tick);
  doc.addEventListener("visibilitychange", reset);
  signal.addEventListener("abort", cancel, { once: true });
  return () => {
    if (stopped) return;
    cancel();
    publishBatch();
  };
}
