// Inside the trusted actor only. The host derives options from the verified
// session and release. No inbound field chooses the partition or the clock.
import { durableRunMeter } from "./durable-run-meter.mjs";
import { runFrame, runObservation, runScope } from "../player/run-metering.mjs";

function matches(input, expected) {
  return input && typeof input === "object" && !Array.isArray(input) &&
    Object.keys(input).length === Object.keys(expected).length &&
    Object.entries(expected).every(([k, v]) => Object.hasOwn(input, k) && input[k] === v);
}

// Browser observations are user-side measurements, never policy evidence,
// backend timestamps or trace authority. Recheck even a valid local sample.
export async function collectListingRun(ctx, options, observedTags, row) {
  try {
    const tags = runScope(options.tags);
    const current = () => options.allowed("listing", options.scope, tags) === true;
    if (!matches(observedTags, tags) || !current() || !row || typeof row !== "object" ||
        Array.isArray(row) || Object.keys(row).length > 48) return false;
    // Reuse runObservation's counter, duration, partial-outcome and payload
    // rules. Rebase the measured durations to zero on one relative clock.
    const receipt = { ...row, source: tags.source };
    // A demo pass belongs to the already authorized release. Its tag
    // projection must never come from the browser's measurement body.
    const metrics = { ...row, ...tags };
    const startup = { start: 0 };
    if (row.firstInteractiveMs !== undefined) startup.firstInteractive = row.firstInteractiveMs;
    for (const phase of ["fetch", "boot", "packVerification"]) {
      const duration = row[phase + "Ms"];
      if (duration !== undefined) startup[phase] = { begin: 0, end: duration };
    }
    if (Object.keys(startup).length > 1) metrics.startup = startup;
    if (!matches(row, runObservation(tags, receipt, metrics))) return false;
    const meter = durableRunMeter(ctx, { ...options, tags,
      allowed: (action, ...args) => current() && options.allowed(action, ...args) === true });
    return await meter.observe(receipt, metrics);
  } catch { return false; }
}

// Separate from run receipts. A client can offer a bounded batch of
// intervals but cannot set the collector's timestamps or frame capacity.
export async function collectListingFrames(ctx, options, observedTags, values) {
  try {
    const tags = runScope(options.tags);
    const current = () => options.allowed("listing", options.scope, tags) === true;
    if (!matches(observedTags, tags) || !current() || !Array.isArray(values) ||
        !values.length || values.length > 256 || Object.keys(values).length !== values.length) return false;
    const intervals = Array.from(values, value => runFrame(value).frameMs);
    const meter = durableRunMeter(ctx, { ...options, tags,
      allowed: (action, ...args) => current() && options.allowed(action, ...args) === true });
    return await meter.frames(intervals);
  } catch { return false; }
}
