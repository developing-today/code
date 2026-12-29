// Worker-only execution. Do not invoke from a UI thread. The outer watchdog
// covers validation, transformation, compilation, guest and host operations.
import { WebWasmApp, computeWasmSha256, parseTickIntervals } from "../../../id/examples/roc-web-wasm/web/runtime.mjs";
import { digest } from "../../graph/pack.mjs";
import { MAX_ANSWER, createGraphReader, validGraphRequest } from "../graph-read.mjs";
import { check, instrument, Refusal } from "./instrument.mjs";
import { pageArgs } from "../graph-pages.mjs";
import { journalRef, rangeArgs, sameRequest, workerPolicy, workerReads } from "./reads.mjs";
import { paymentOp } from "./currency-scope.mjs";

const decode = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const token = text => typeof text === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(text);

export async function execute({ bytes, seed, admission, actions, budget, replay, graph, permissionPort, countLaunch }, progress, send = fetch) {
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
  async function object(ref, content) {
    // No HTTP byte range overlaps an empty representation. Request the
    // whole object only for the exact empty digest. A successful response
    // still has to prove existence, zero length and an empty body.
    const empty = content === digest(new Uint8Array());
    const room = Math.min(MAX_ANSWER, budget.bandwidthBytes - used.bandwidthBytes);
    check(room > 0, "bandwidthBytes");
    let response;
    try {
      response = await send("/try/graph/api?" + new URLSearchParams({ blob: ref }), {
        credentials: "omit", redirect: "error", referrerPolicy: "no-referrer", cache: "no-store",
        headers: empty ? {} : { Range: "bytes=0-" + (room - 1) },
      });
    } catch { throw new Refusal("unavailable"); }
    try {
      check(response.status !== 404, "not_found");
      check(response.status === (empty ? 200 : 206), "unavailable");
      check(!response.headers.has("content-encoding"), "bad_range");
      const declared = response.headers.get("content-length");
      let total = 0;
      if (empty) {
        // workerd may omit Content-Length. Still require EOF before
        // accepting any byte and reject inconsistent framing.
        check((declared === null || declared === "0") && !response.headers.has("content-range"), "bad_range");
        if (!response.body) return new Uint8Array();
      } else {
        check(response.body, "unavailable");
        const range = /^bytes 0-(\d+)\/(\d+)$/.exec(response.headers.get("content-range"));
        check(range, "bad_range");
        total = Number(range[2]);
        check(total <= room, "bandwidthBytes");
        check(total > 0 && Number(range[1]) + 1 === total &&
          (declared === null || Number(declared) === total), "bad_range");
      }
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

  // This set permits parsing a newly requested operation. Only the host
  // table can authorize each actual use. No guest-provided grant fields.
  const additional = new Set(), answered = new Set();
  const limits = new Map(admission.limits);
  const attempts = new Map();
  function chargeScope(key) {
    if (countLaunch && allowed.has(key)) attempts.set(key, (attempts.get(key) ?? 0) + 1);
    const bound = limits.get(key);
    if (!bound) return;
    check(bound.expires === undefined || Date.now() < bound.expires, "capability");
    if (bound.maxUses !== undefined) check(bound.maxUses-- > 0, "capability");
  }
  const known = key => allowed.has(key) || additional.has(key);
  const permission = request => request?.cap === "permission.request";
  function askHost(message) {
    return new Promise((resolve, reject) => {
      permissionPort.onmessage = ({ data }) => {
        permissionPort.onmessage = null;
        if (data.error) reject(new Refusal(data.error));
        else resolve(data);
      };
      permissionPort.postMessage(message);
    });
  }
  async function authorize(op, key) {
    const reply = await askHost({ op, key });
    check(Date.now() < reply.expires && Date.now() < admission.expires, "capability");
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
        known("time.tick"), "capability");
    }
    intervals = parseTickIntervals(value);
    const ids = new Set();
    for (const request of requests) {
      check(token(request?.id) && !ids.has(request.id) &&
        Object.keys(request).every(k => ["cap", "id", "args"].includes(k)), "capability");
      if (permission(request) || paymentOp(request.cap)) {
        check(!replay, "replay");
        check(permissionPort && request.args && JSON.stringify(request).length <= 4096, "capability");
      } else {
        check(request.cap === "graph.get" &&
          (validGraphRequest(request.args) || (reads && (rangeArgs(request.args) || pageArgs(request.args)))) &&
          known(request.args.ref), "capability");
      }
      ids.add(request.id);
    }
    reads?.reconcile(requests.filter(r => r.cap === "graph.get"));
    return requests.filter(r => r.cap === "graph.get" || !answered.has(r.id));
  }

  function chargeEffects(count) {
    spend("effects", count);
    debit(256 * count);
    progress(counters());
  }

  function permissionResult(app, id, value) {
    check(Date.now() < admission.expires, "revoked");
    if (value.status === "grant") {
      const { scope } = value.capability;
      additional.add(scope.op === "graph.get" ? scope.ref : scope.op);
    }
    answered.add(id);
    app.sendHostEvent({ cap: "result", id, ok: true, value });
  }

  const outstanding = (current, request) => current.some(r => r.cap === request.cap && (r.cap !== "graph.get" ?
    JSON.stringify(r) === JSON.stringify(request) : sameRequest(r, request)));

  async function permissions(app, pending, index, current) {
    // The private port can only preflight a bounded prefix. No prompt,
    // signature or grant is possible until every grouped effect is paid.
    const effects = [];
    const limit = Math.min(8, budget.effects - used.effects);
    for (let i = index; i < pending.length && effects.length < limit; ++i) {
      const next = pending[i];
      if (!permission(next) || !outstanding(current, next)) break;
      effects.push(next);
    }
    const { count } = effects.length > 1 ? await askHost({ op: "plan", effects }) : { count: 0 };
    check(Number.isInteger(count) && count >= 0 && count <= effects.length, "capability");
    if (count < 2) {
      chargeEffects(1);
      const effect = pending[index];
      permissionResult(app, effect.id, await askHost({ op: "request", effect }));
      return 1;
    }
    chargeEffects(count);
    check((await askHost({ op: "present" })).count === count, "capability");
    for (const [i, effect] of effects.slice(0, count).entries()) {
      // Never deliver or install a withdrawn or substituted permission.
      if (i && !outstanding(wants(app), effect)) continue;
      const { id } = effect;
      permissionResult(app, id, await askHost({ op: "collect", id }));
    }
    return count;
  }

  async function answer(app, request) {
    const { id } = request;
    chargeEffects(1);
    const { ref } = request.args;
    chargeScope(ref);
    if (additional.has(ref)) await authorize("begin", ref);
    const recorded = replay?.[events.length];
    const page = pageArgs(request.args);
    if (rangeArgs(request.args) || page) {
      if (replay) check(recorded?.binding && recorded.id === id, "replay");
      const event = await reads.next(request);
      const size = page ? new TextEncoder().encode(JSON.stringify(event.value)).length : event.value.size;
      spend("outputBytes", size);
      debit(size);
      if (additional.has(ref)) await authorize("deliver", ref);
      check(Date.now() < admission.expires, "revoked");
      app.sendHostEvent(event);
      events.push(null); // splice in the stream journal at its original position
      return;
    }
    if (replay) check(recorded && !recorded.binding && recorded.id === id && recorded.ref === ref, "replay");
    const pin = await reads?.scalar(ref, !replay);
    const content = pin?.content ?? ref;
    let error = recorded?.error, data, value;
    if (pin?.size > MAX_ANSWER) error = "result_too_large";
    else if (!error) {
      try {
        data = replay ? recorded.bytes : pin?.bytes ?? await object(ref, content);
      } catch (e) {
        if (!pin?.descriptor || !(e instanceof Refusal) || !["not_found", "unavailable"].includes(e.code)) throw e;
        error = e.code;
      }
    }
    if (!error) {
      check(data.length <= MAX_ANSWER, "result_too_large");
      spend("outputBytes", data.length);
      debit(data.length);
      if (digest(data) !== content || (pin?.size !== undefined && data.length !== pin.size)) {
        check(pin?.descriptor && !replay, "bad_content");
        error = "bad_content";
      }
    }
    if (!error) {
      const read = createGraphReader({
        digest, upstreams: [], objects: { get: async key => key === content ? data : null },
      });
      value = await read({ ref: content });
    } else {
      check(pin?.descriptor, "replay");
      value = { error };
      data = new Uint8Array();
      spend("outputBytes", error.length);
    }
    const event = { cap: "result", id, ok: !error, value };
    const entry = { id, ref, bytes: data };
    if (error) entry.error = error;
    if (reads) {
      const now = await reads.scalar(ref);
      check(now.content === content && now.size === pin.size && now.descriptor === pin.descriptor, "bad_content");
      if (pin.descriptor) {
        // Identical to the native journal. A refused read retains the
        // authorized identity and outcome, never the rejected bytes.
        entry.scalar = digest(new TextEncoder().encode(JSON.stringify([
          "id.graph.scalar/v1", id, ref, pin.descriptor, content,
          workerPolicy(admission, graph.policy), JSON.stringify(event),
        ])));
      }
    }
    if (replay) check(entry.scalar === recorded.scalar && error === recorded.error, "replay");
    if (additional.has(ref)) await authorize("deliver", ref);
    check(Date.now() < admission.expires, "revoked");
    app.sendHostEvent(event);
    events.push(entry);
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
          check(known("time.tick") && intervals.includes(action.interval), "capability");
          spend("effects", 1);
          chargeScope("time.tick");
          if (additional.has("time.tick")) {
            debit(256);
            progress(counters());
            await authorize("begin", "time.tick");
            await authorize("deliver", "time.tick");
          }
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
          for (let i = 0; i < pending.length; ++i) {
            const current = wants(app), request = pending[i];
            if (!outstanding(current, request)) continue;
            if (permission(request)) i += await permissions(app, pending, i, current) - 1;
            else if (paymentOp(request.cap)) {
              // Settle once per effect id. Refuse replay before opening a
              // channel, and debit the effect budget before any interaction.
              chargeEffects(1);
              // Refuse before a possible debit if even its bounded reply
              // would not fit. A unit amount is at most 39 decimal digits.
              const longest = request.cap === "currency.charge" ? "insufficient-funds" :
                { unit: request.args.unit, available: "9".repeat(39), held: "9".repeat(39) };
              const reserve = new TextEncoder().encode(JSON.stringify({
                cap: "result", id: request.id, ok: true, value: longest,
              })).length;
              check(reserve <= budget.outputBytes - used.outputBytes, "outputBytes");
              const { value } = await askHost({ op: "currency", effect: request });
              const event = { cap: "result", id: request.id, ok: true, value };
              const size = new TextEncoder().encode(JSON.stringify(event)).length;
              spend("outputBytes", size);
              debit(size);
              answered.add(request.id);
              app.sendHostEvent(event);
            } else await answer(app, request);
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
    const evidence = events.some(e => e.binding || e.scalar) ? { journalRef: journalRef(events) } : {};
    return { ok: true, results, events, ...evidence, counters: counters(),
      ...(countLaunch && { launchAttempts: [...attempts] }) };
  } catch (error) {
    const reason = ex?._id_oom.value ? "memory" : ex && ex._id_fuel.value < 0n ? "fuel" :
      error instanceof Refusal ? error.code : "guest";
    return { ok: false, reason, counters: counters() };
  } finally {
    reads?.reconcile([]);
    graph?.port.close();
    permissionPort?.close();
  }
}
