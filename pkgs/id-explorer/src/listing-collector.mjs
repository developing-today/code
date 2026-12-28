// Inside the trusted actor only. The host derives options from the verified
// session and release. No inbound field chooses the partition or the clock.
import { durableRunMeter } from "./durable-run-meter.mjs";
import { runObservation, runScope } from "../player/run-metering.mjs";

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
    const metrics = { ...row };
    const startup = { start: 0 };
    if (row.firstInteractiveMs !== undefined) startup.firstInteractive = row.firstInteractiveMs;
    if (row.fetchMs !== undefined) startup.fetch = { begin: 0, end: row.fetchMs };
    if (Object.keys(startup).length > 1) metrics.startup = startup;
    if (!matches(row, runObservation(tags, receipt, metrics))) return false;
    const meter = durableRunMeter(ctx, { ...options, tags,
      allowed: (action, ...args) => current() && options.allowed(action, ...args) === true });
    return await meter.observe(receipt, metrics);
  } catch { return false; }
}
