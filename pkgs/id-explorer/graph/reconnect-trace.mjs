// Measure a trusted reconnect attempt. Never put a trace, private graph
// reference or account information in a checkpoint or transport message.
import { measureRunStage } from "../player/run-trace.mjs";

export function reconnectStage(host, query, perform) {
  let parent, observe;
  try {
    ({ parent, observe } = host.reconnectTrace ?? {});
  } catch { /* A missing observer must not affect the transfer. */ }
  if (typeof observe !== "function") return perform(null);
  const counters = {};
  return measureRunStage({
    parent, stage: "sync", query,
    observe: row => observe({ ...row, ...counters }),
  }, () => perform(counters));
}

// Count attempted pulls and returned frame payloads separately. The
// partial-transfer budget reserves a maximum length before the request.
// Those reservations do not measure actual traffic on a failed transfer.
export function measuredPull(pull, counters) {
  if (!counters || typeof pull !== "function") return pull;
  counters.requests = counters.transferredBytes = 0;
  return async (request, signal) => {
    ++counters.requests;
    const frame = await pull(request, signal);
    try {
      if (frame?.bytes instanceof Uint8Array) counters.transferredBytes += frame.bytes.byteLength;
    } catch { /* Leave frame validation to the transfer protocol. */ }
    return frame;
  };
}
