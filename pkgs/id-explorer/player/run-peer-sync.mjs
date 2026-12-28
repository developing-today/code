// Private receiving host only. The independently authenticated session
// supplies the expected parent. A mismatched header starts a fresh trace.
// The caller still supplies every grant, store, pin and transport budget.
import { syncPartial } from "../graph/partial.mjs";
import { matchRunParent, measureRunStage } from "./run-trace.mjs";

export function measurePeerSync(options, { header, expected, observe } = {}) {
  let parent;
  try { parent = matchRunParent(header, expected); } catch { /* unlinked */ }
  return measureRunStage({
    parent, stage: "sync", query: "pull", observe,
    counters({ metering }) {
      // The sync budget reserves a requested length before each pull.
      // Only on success does it equal actual metadata plus body bytes.
      return { requests: metering.pulls, transferredBytes: metering.bandwidthBytes,
        cacheHits: metering.reusedChunks, cacheBytes: metering.reusedBytes };
    },
  }, () => syncPartial(options));
}
