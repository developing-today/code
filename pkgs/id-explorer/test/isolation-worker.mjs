// Adapter for the same module worker entry that is bundled in build-starter.
import { parentPort, workerData } from "node:worker_threads";

globalThis.self = { postMessage: payload => parentPort.postMessage(payload) };
globalThis.fetch = async (url, options) => {
  // An unresolved promise alone would let Node exit when the message
  // listener has been removed. Keep this simulated I/O live past the deadline.
  if (workerData.hang) return new Promise((_, reject) =>
    setTimeout(() => reject(Error("watchdog failed to stop fetch")), 10_000));
  if (workerData.missing) return new Response(null, { status: 404 });
  if (!url.startsWith("/try/graph/api?blob=") || options.credentials !== "omit" ||
      options.redirect !== "error" || !workerData.blob) throw Error("unexpected fetch");
  const range = /^bytes=0-(\d+)$/.exec(options.headers.Range);
  // graph.mjs returns 416 for any byte range against a zero-byte file.
  if (workerData.unsatisfied || (range && !workerData.blob.length))
    return new Response("unsatisfied", { status: 416, headers: { "Content-Range": "bytes */0" } });
  if (!range && workerData.undeclared) return new Response(workerData.blob);
  if (!range || workerData.ignoreRange) return new Response(workerData.blob, { headers: {
    "Content-Length": workerData.declaredEmpty ? "0" : String(workerData.blob.length),
  } });
  const total = workerData.blob.length, length = Math.min(total, Number(range[1]) + 1);
  const body = workerData.blob.slice(0, workerData.truncate ? length - 1 : length);
  return new Response(body, { status: 206, headers: {
    "Content-Range": "bytes 0-" + (length - 1) + "/" + total, "Content-Length": String(length),
  } });
};
await import("../player/isolation/worker.mjs");
parentPort.once("message", data => self.onmessage({ data }));
