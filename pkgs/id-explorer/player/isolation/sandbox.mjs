// The trusted caller supplies policy. An uploaded manifest never chooses the
// worker, the admission key, the grants, the budget or the status provider.
import { check, Refusal } from "./instrument.mjs";

const hash = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const ref = value => typeof value === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(value);
const encode = value => new TextEncoder().encode(value);
const token = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const max = {
  timeMs: 60_000, fuel: 10_000_000_000, pages: 1024, moduleBytes: 24 << 20,
  inputBytes: 1 << 20, outputBytes: 4 << 20, bandwidthBytes: 4 << 20, effects: 256,
};
export const defaultBudget = Object.freeze({
  source: "launchpad-probe-v1", timeMs: 5000, fuel: 500_000_000, pages: 1024,
  moduleBytes: 24 << 20, inputBytes: 256 << 10, outputBytes: 1 << 20,
  bandwidthBytes: 1 << 20, effects: 16,
});
function limits(policy) {
  const budget = { ...defaultBudget, ...policy };
  check(token(budget.source), "budget");
  for (const [key, ceiling] of Object.entries(max)) {
    check(Number.isSafeInteger(budget[key]) && budget[key] >= 0 && budget[key] <= ceiling, "budget");
  }
  check(budget.timeMs > 0 && budget.pages > 0, "budget");
  return Object.freeze(budget);
}

async function admit({ record, signature }, { authority, status, pins, grants }, signal) {
  check(typeof record === "string" && record.length <= 65536 &&
    signature instanceof Uint8Array && signature.length === 64, "admission");
  const verified = await crypto.subtle.verify("Ed25519", authority, signature, encode(record));
  check(verified, "admission");
  const claim = JSON.parse(record);
  check(claim.schema === "id.roc.admission/v1" && token(claim.publisher) && token(claim.app) &&
    hash(claim.buildSha256) && claim.abi === "id.roc-web-wasm/v1" &&
    Number.isSafeInteger(claim.expires) && claim.expires > Date.now(), "admission");
  if (claim.route === "service-roc") {
    // Only the isolated build authority can issue this attestation. The
    // complete build record (including closure and options) lives at build.
    check(hash(claim.source) && hash(claim.compiler) && hash(claim.build), "provenance");
  } else {
    check((claim.route === "reviewed" || claim.route === "first-party") &&
      hash(claim.approval), "review");
  }
  check(Array.isArray(claim.libraries) && claim.libraries.length <= 64, "library");
  const libraries = new Set();
  for (const { id, sha256 } of claim.libraries) {
    check(token(id) && !libraries.has(id) && hash(sha256) && pins?.get(id) === sha256, "library");
    libraries.add(id);
  }
  const { askedFor, canAskFor, noAdditional } = claim.priv ?? {};
  check(Array.isArray(askedFor) && Array.isArray(canAskFor) && typeof noAdditional === "boolean" &&
    Object.keys(claim.priv).length === 3, "privileges");
  const allowed = new Set();
  // The first profile admits only exact public graph reads and explicit
  // input events. No namespace wildcard, file or network grant is implied.
  for (const zone of [askedFor, canAskFor]) {
    for (const scope of zone) {
      check((scope?.op === "graph.get" && ref(scope.ref) && Object.keys(scope).length === 2) ||
        (scope?.op === "time.tick" && Object.keys(scope).length === 1), "capability");
      const key = scope.op === "graph.get" ? scope.ref : scope.op;
      if (zone === askedFor && grants?.has(key)) allowed.add(key);
    }
  }
  // Deny missing or stale decisions. A trusted host can abort the worker
  // when a new takedown arrives via its revocation signal.
  check(typeof status === "function" &&
    await status(claim.app, claim.buildSha256, signal, record) === "active", "revoked");
  check(claim.expires > Date.now() && !signal.aborted, "revoked");
  return { buildSha256: claim.buildSha256, expires: claim.expires, allowed: [...allowed] };
}

function boundedInput(input, budget) {
  const { bytes, seed = 0n, actions = [], replay } = input;
  check(bytes instanceof Uint8Array && bytes.byteLength > 0 && bytes.byteLength <= budget.moduleBytes, "size");
  check(typeof seed === "bigint" && seed >= 0n && seed <= 0xffffffffffffffffn, "input");
  check(Array.isArray(actions) && actions.length <= 4096, "input");
  let size = 0;
  let clock = -1;
  const commands = actions.map(({ op, text, participant, now, interval }) => {
    if (op === "tick") {
      check(Number.isSafeInteger(now) && now >= 0 && now >= clock &&
        Number.isSafeInteger(interval) && interval > 0 && interval <= 999999999, "input");
      clock = now;
      return { op, now, interval };
    }
    check(["input", "touch", "restore", "snapshot", "view", "records", "effects"].includes(op), "input");
    if (["input", "touch", "restore"].includes(op)) {
      check(typeof text === "string" && text.length <= budget.inputBytes, "input");
      size += encode(text).length;
      check(size <= budget.inputBytes, "input");
      if (op === "restore") return { op, text };
      check(Number.isSafeInteger(participant) && participant > 0 && participant <= 0xffffffff, "input");
      return { op, participant, text };
    }
    return { op };
  });
  // Exact replay supplies only recorded content. Neither an ID mismatch nor a
  // missing answer ever falls through to the network.
  let recorded;
  if (replay !== undefined) {
    check(Array.isArray(replay) && replay.length <= budget.effects, "replay");
    let total = 0;
    recorded = replay.map(({ id, ref: key, bytes: data }) => {
      check(token(id) && ref(key) && data instanceof Uint8Array, "replay");
      total += data.length;
      check(total <= budget.outputBytes, "replay");
      return { id, ref: key, bytes: new Uint8Array(data) };
    });
  }
  return { bytes: new Uint8Array(bytes), actions: commands, seed, replay: recorded };
}

function workerForRun() {
  return new Worker(new URL("./worker.mjs", import.meta.url), { type: "module" });
}

/** One bounded run. No guest callback or synchronous guest work on the UI thread. */
export async function runIsolated(input, host) {
  const start = performance.now(), controller = new AbortController();
  let budget, worker, timer, finish, cancelled, reason, releaseBytes, counters = {};
  const done = new Promise(resolve => { finish = resolve; });
  const stop = code => {
    if (reason) return;
    reason = code;
    controller.abort();
    worker?.terminate();
    finish({ ok: false, reason });
  };
  const withdrawn = () => stop(host.releaseSignal.reason === "disconnected" ? "disconnected" : "revoked");
  try {
    budget = limits(host.budget);
    timer = setTimeout(() => stop("time"), budget.timeMs);
    cancelled = () => stop("cancelled");
    if (host.releaseSignal?.aborted) withdrawn();
    else host.releaseSignal?.addEventListener("abort", withdrawn, { once: true });
    if (host.signal?.aborted) cancelled();
    host.signal?.addEventListener("abort", cancelled, { once: true });
    if (!reason) {
      const payload = boundedInput(input, budget);
      const signed = { record: input.record, signature: input.signature instanceof Uint8Array ?
        new Uint8Array(input.signature.subarray(0, 65)) : null };
      const admission = await Promise.race([admit(signed, host, controller.signal), done]);
      if (!reason) {
        const validFor = admission.expires - Date.now();
        const remaining = budget.timeMs - (performance.now() - start);
        const left = Math.min(remaining, validFor);
        const expiration = validFor <= remaining ? "revoked" : "time";
        if (left <= 0) stop(expiration);
        else {
          clearTimeout(timer);
          timer = setTimeout(() => stop(expiration), left);
          worker = (host.createWorker ?? workerForRun)();
          worker.onerror = () => stop("worker");
          worker.onmessageerror = () => stop("worker");
          worker.onmessage = ({ data }) => {
            if (reason) return;
            if (data.counters) counters = data.counters;
            if (performance.now() - start >= budget.timeMs) return stop("time");
            if (Date.now() >= admission.expires) return stop("revoked");
            if (data.progress) return;
            if (!data.ok) return stop(data.reason);
            finish(data);
          };
          // Keep the bounded private snapshot only for a connected cache.
          // Otherwise transfer ownership and avoid a second copy.
          if (host.acceptRelease) releaseBytes = payload.bytes;
          worker.postMessage({ ...payload, admission, budget }, releaseBytes ? [] : [payload.bytes.buffer]);
        }
      }
    }
  } catch (error) {
    stop(error instanceof Refusal ? error.code : "admission");
  }
  let result = await done;
  // A withdrawal can race the microtask delivering a completed worker reply.
  // Commit the connected cache and authorize delivery in this same turn.
  if (result.ok && !reason && host.acceptRelease) {
    try { if (host.acceptRelease(releaseBytes) !== true) stop("revoked"); }
    catch { stop("disconnected"); }
  }
  if (reason && result.ok) result = { ok: false, reason };
  clearTimeout(timer);
  host.releaseSignal?.removeEventListener("abort", withdrawn);
  host.signal?.removeEventListener("abort", cancelled);
  worker?.terminate();
  const metering = {
    ...counters, elapsedMs: performance.now() - start, source: budget?.source,
    // A terminated worker can report only its last delivered counters.
    partial: ["worker", "time", "cancelled", "revoked", "disconnected"].includes(result.reason),
    outcome: result.ok ? "complete" : result.reason,
  };
  // Never let reporting failure authorize execution or swallow a refusal.
  try { Promise.resolve(host.observe?.(structuredClone(metering))).catch(() => {}); } catch {}
  return { ...result, metering };
}
