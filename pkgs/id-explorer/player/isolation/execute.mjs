// Worker-only execution. Do not invoke from a UI thread. The outer watchdog
// covers validation, transformation, compilation, guest and host operations.
import { WebWasmApp, computeWasmSha256, parseTickIntervals } from "../../../id/examples/roc-web-wasm/web/runtime.mjs";
import { digest } from "../../graph/pack.mjs";
import { MAX_ANSWER, createGraphReader, validGraphRequest } from "../graph-read.mjs";
import { check, instrument, Refusal } from "./instrument.mjs";
import { journalRef, rangeArgs, sameRequest, workerReads } from "./reads.mjs";

const decode = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const token = text => typeof text === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(text);

export async function execute({ bytes, seed, admission, actions, budget, replay, graph }, progress, send = fetch) {
  // One worker clock. Publish only finished stages, including on refusal.
  const started = performance.now();
  const used = { inputBytes: 0, outputBytes: 0, bandwidthBytes: 0, effects: 0, moduleBytes: bytes.length };
  const events = [], results = [], allowed = new Set(admission.allowed);
  let ex, reads, remaining = budget.fuel;
  function counters() {
    const left = ex ? Math.max(0, Number(ex._id_fuel.value)) : remaining;
    return { ...used, ...reads?.counters(), fuel: budget.fuel - left, memoryBytes: ex?.memory.buffer.byteLength ?? 0 };
  }
  function spend(metric, amount) {
    check(Number.isSafeInteger(amount) && amount >= 0 && amount <= budget[metric] - used[metric], metric);
    used[metric] += amount;
  }
  function debit(amount) {
    if (ex) remaining = Number(ex._id_fuel.value);
    remaining -= amount;
    if (ex) ex._id_fuel.value = BigInt(remaining);
    check(remaining >= 0, "fuel");
  }
  class BoundedApp extends WebWasmApp {
    lastError() { return ""; } // Never call untrusted diagnostic exports after a trap.
    _readOut(pointer) {
      const length = ex.web_out_len() >>> 0, start = pointer >>> 0;
      spend("outputBytes", length);
      debit(length);
      check(start + length <= ex.memory.buffer.byteLength, "outputBounds");
      return decode.decode(new Uint8Array(ex.memory.buffer, start, length));
    }
    _withInputBytes(data, call) {
      spend("inputBytes", data.length);
      debit(data.length);
      return super._withInputBytes(data, call);
    }
  }

  // Exact hashes only. No credentialed request, caller-selected URL, redirects,
  // unbounded response.json(), or access to the signed-in browser object cache.
  async function object(ref) {
    const room = Math.min(MAX_ANSWER, budget.bandwidthBytes - used.bandwidthBytes);
    check(room > 0, "bandwidthBytes");
    const response = await send("/try/graph/api?" + new URLSearchParams({ blob: ref }), {
      credentials: "omit", redirect: "error", referrerPolicy: "no-referrer", cache: "no-store",
      headers: { Range: "bytes=0-" + (room - 1) },
    });
    try {
      check(response.status === 206 && response.body, "unavailable");
      const range = /^bytes 0-(\d+)\/(\d+)$/.exec(response.headers.get("content-range"));
      check(range && !response.headers.has("content-encoding"), "bad_range");
      const total = Number(range[2]), declared = response.headers.get("content-length");
      check(total <= room, "bandwidthBytes");
      check(total > 0 && Number(range[1]) + 1 === total &&
        (declared === null || Number(declared) === total), "bad_range");
      const reader = response.body.getReader(), data = new Uint8Array(total);
      let size = 0;
      try {
        for (;;) {
          const { value, done } = await reader.read();
          if (done) break;
          used.bandwidthBytes += value.length;
          check(used.bandwidthBytes <= budget.bandwidthBytes, "bandwidthBytes");
          check(value.length > 0 && size + value.length <= total, "bad_range");
          data.set(value, size);
          size += value.length;
        }
        check(size === total, "bad_range");
        return data;
      } finally { reader.releaseLock(); }
    } finally { response.body?.cancel().catch(() => {}); }
  }

  let intervals = [];
  function wants(app) {
    const raw = app.wantsRaw();
    let value;
    try { value = JSON.parse(raw); } catch { throw new Refusal("wants"); }
    check(value && typeof value === "object" && !Array.isArray(value), "wants");
    const { subscribe = [], requests = [] } = value;
    check(Array.isArray(subscribe) && Array.isArray(requests) &&
      subscribe.length <= 64 && requests.length <= 256, "wants");
    for (const name of subscribe) {
      check(typeof name === "string" && /^time\.tick:[1-9][0-9]{0,8}$/.test(name) &&
        allowed.has("time.tick"), "capability");
    }
    intervals = parseTickIntervals(value);
    const ids = new Set();
    for (const request of requests) {
      check(request?.cap === "graph.get" && token(request.id) && !ids.has(request.id) &&
        (validGraphRequest(request.args) || (reads && rangeArgs(request.args))) && allowed.has(request.args.ref) &&
        Object.keys(request).every(k => ["cap", "id", "args"].includes(k)), "capability");
      ids.add(request.id);
    }
    reads?.reconcile(requests);
    return requests;
  }

  async function answer(app, request) {
    const { id, args: { ref } } = request;
    spend("effects", 1);
    debit(256);
    progress(counters());
    const recorded = replay?.[events.length];
    if (rangeArgs(request.args)) {
      if (replay) check(recorded?.binding && recorded.id === id, "replay");
      const event = await reads.next(request);
      spend("outputBytes", event.value.size);
      debit(event.value.size);
      check(Date.now() < admission.expires, "revoked");
      app.sendHostEvent(event);
      events.push(null); // splice in the stream journal at its original position
      return;
    }
    if (replay) check(recorded && !recorded.binding && recorded.id === id && recorded.ref === ref, "replay");
    if (reads) await reads.scalar(ref);
    const data = replay ? recorded.bytes : await object(ref);
    check(data.length <= MAX_ANSWER, "result_too_large");
    spend("outputBytes", data.length); // retained private effect transcript
    debit(data.length);
    check(digest(data) === ref, "bad_content");
    const read = createGraphReader({
      digest, upstreams: [], objects: { get: async key => key === ref ? data : null },
    });
    const value = await read({ ref });
    if (reads) await reads.scalar(ref);
    check(Date.now() < admission.expires, "revoked");
    app.sendHostEvent({ cap: "result", id, ok: true, value });
    events.push({ id, ref, bytes: data });
  }

  try {
    check(await computeWasmSha256(bytes) === admission.buildSha256, "artifact");
    if (graph) reads = workerReads({ graph, admission, budget, replay, spend, debit,
      refund: bytes => { used.bandwidthBytes -= bytes; }, progress: () => progress(counters()) });
    const code = instrument(bytes, budget.pages);
    const verified = performance.now();
    used.verificationMs = verified - started;
    const { instance } = await WebAssembly.instantiate(code, {});
    ex = instance.exports;
    ex._id_fuel.value = BigInt(remaining);
    check(ex.web_abi_version() === 1, "abi");
    used.instantiateMs = performance.now() - verified;
    progress(counters());
    const init = performance.now();
    const app = new BoundedApp(ex, ex.web_init(seed), { seed, buildSha256: admission.buildSha256 });
    let pending = wants(app);
    const initialized = performance.now();
    used.initMs = initialized - init;
    for (const action of actions) {
      check(Date.now() < admission.expires, "revoked");
      debit(1);
      switch (action.op) {
        case "tick":
          // Only the recorded input sequence supplies time, never Date.now().
          check(allowed.has("time.tick") && intervals.includes(action.interval), "capability");
          spend("effects", 1);
          app.sendHostEvent({ cap: "time.tick", interval: action.interval, now: action.now });
          break;
        case "input":
        case "touch": app.update(action.participant, action.text); break;
        case "restore": app.restore(action.text); break;
        case "view":
          results.push(app.view());
          // A guest view is ready. Only the browser can observe a paint
          // or attest that controls became interactive.
          used.firstViewMs ??= performance.now() - started;
          continue;
        case "snapshot": results.push(app.snapshot()); continue;
        case "records": results.push(app.recordsRaw()); continue;
        case "effects": {
          // One settlement round. Re-check outstanding grants after each result.
          for (const request of pending) {
            if (!wants(app).some(r => sameRequest(r, request))) continue;
            await answer(app, request);
          }
          break;
        }
        default: throw new Refusal("input");
      }
      pending = wants(app);
    }
    if (actions.length) used.actionsMs = performance.now() - initialized;
    check(!replay || replay.length === events.length, "replay");
    if (reads) {
      const journal = reads.finish();
      let next = 0;
      for (let i = 0; i < events.length; ++i) if (events[i] === null) events[i] = journal[next++];
    }
    const evidence = events.some(e => e.binding) ? { journalRef: journalRef(events) } : {};
    return { ok: true, results, events, ...evidence, counters: counters() };
  } catch (error) {
    const reason = ex?._id_oom.value ? "memory" : ex && ex._id_fuel.value < 0n ? "fuel" :
      error instanceof Refusal ? error.code : "guest";
    return { ok: false, reason, counters: counters() };
  } finally {
    reads?.reconcile([]);
    graph?.port.close();
  }
}
