// Private host wiring only. Eligibility belongs to the host independently
// of the decision to run an app. No catalog data can select a collector.
import { listingMeter } from "../player/listing-meter.mjs";

export function checklistMetrics({ signal: permission, allowed, publish, publishFrames, windowMs, settingsHash, sizes }) {
  if (!(permission instanceof AbortSignal) || typeof allowed !== "function" ||
      [publish, publishFrames].some(fn => fn !== undefined && typeof fn !== "function")) throw Error("private-metrics-required");
  return ({ region, signal, record, budget }) => listingMeter({
    region, record, budget, windowMs, allowed, publish, publishFrames, settingsHash, sizes,
    // Only runs after successful admission and materialization arrive
    // here. Initial network fetch time belongs to the boot measurements.
    cache: "warm", signal: AbortSignal.any([permission, signal]),
  });
}
