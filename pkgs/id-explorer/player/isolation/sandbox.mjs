// The trusted caller supplies policy. An uploaded manifest never chooses the
// worker, the admission key, the grants, the budget or the status provider.
import { paymentOp } from "./currency-scope.mjs";
import { descriptor } from "../../graph/pack.mjs";
import { pageArgs, pageReaders } from "../graph-pages.mjs";
import { workerPolicy } from "./reads.mjs";
import { MAX_ANSWER } from "../graph-read.mjs";
import { check, Refusal } from "./instrument.mjs";
import { activeScope, ceiling, keyOf, privileges } from "./scopes.mjs";

const hash = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const ref = value => typeof value === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(value);
const encode = value => new TextEncoder().encode(value);
const token = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const max = {
  timeMs: 60_000, fuel: 10_000_000_000, pages: 1024, moduleBytes: 24 << 20,
  inputBytes: 1 << 20, outputBytes: 4 << 20, bandwidthBytes: 4 << 20, effects: 256,
  maxObjectBytes: 2 ** 40, maxOpen: 16, inFlightBytes: 16 << 20,
};
export const defaultBudget = Object.freeze({
  source: "launchpad-probe-v1", timeMs: 5000, fuel: 500_000_000, pages: 1024,
  moduleBytes: 24 << 20, inputBytes: 256 << 10, outputBytes: 1 << 20,
  bandwidthBytes: 1 << 20, effects: 16, maxObjectBytes: 64 << 20, maxOpen: 2, inFlightBytes: 2 << 20,
});
export function executionBudget(policy) {
  return limits({ ...defaultBudget, ...policy });
}
function limits(budget) {
  check(token(budget.source), "budget");
  for (const [key, ceiling] of Object.entries(max)) {
    check(Number.isSafeInteger(budget[key]) && budget[key] >= 0 && budget[key] <= ceiling, "budget");
  }
  check(budget.timeMs > 0 && budget.pages > 0, "budget");
  return Object.freeze(budget);
}

export async function admit({ record, signature }, host, signal) {
  const { authority, status, pins, grants } = host;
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
  const { askedFor, canAskFor } = privileges(claim.priv);
  if ([...askedFor, ...canAskFor].some(scope => paymentOp(scope.op)))
    check(libraries.has("id.currency"), "library");
  // Deny missing or stale decisions. A trusted host can abort the worker
  // when a new takedown arrives via its revocation signal.
  check(typeof status === "function" &&
    await status(claim.app, claim.buildSha256, signal, record) === "active", "revoked");
  check(claim.expires > Date.now() && !signal.aborted, "revoked");
  const allowed = [], bounded = [];
  for (const scope of askedFor) {
    // A currency grant is read by the admitted library on the host. It
    // must never be installed as a generic Worker effect or graph grant.
    if (paymentOp(scope.op)) continue;
    const key = keyOf(scope);
    if (grants?.has(key) !== true || !activeScope(scope, claim, host)) continue;
    allowed.push(key);
    if (ceiling(scope)) {
      const limit = grants.maxUses?.(key);
      check(limit === undefined || (Number.isSafeInteger(limit) && limit > 0 && limit <= scope.maxUses),
        "capability");
      bounded.push(limit === undefined ? scope : { ...scope, maxUses: limit });
    }
  }
  return { app: claim.app, publisher: claim.publisher, buildSha256: claim.buildSha256,
    expires: claim.expires, allowed, bounded };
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
    recorded = replay.map(({ id, ref: key, bytes: data, binding, offset, scalar, error }) => {
      check(token(id) && ref(key) && data instanceof Uint8Array, "replay");
      total += data.length;
      check(total <= budget.outputBytes, "replay");
      const entry = { id, ref: key, bytes: new Uint8Array(data) };
      if (scalar !== undefined) {
        check(ref(scalar) && binding === undefined, "replay");
        entry.scalar = scalar;
      }
      if (error !== undefined) {
        check(scalar && !data.length &&
          ["not_found", "unavailable", "result_too_large", "bad_content"].includes(error), "replay");
        entry.error = error;
      }
      if (binding?.schema === "id.graph.page/v1") {
        const { schema, query, limit, snapshot, policy, position } = binding;
        check(Object.keys(binding).length === 6 && token(policy) && offset === 0 && data.length <= MAX_ANSWER &&
          pageArgs({ query, limit, ref: snapshot, cursor: position === null ? null :
            { context: snapshot, position } }), "replay");
        entry.binding = { schema, query, limit, snapshot, policy, position };
        entry.offset = 0;
      } else if (binding !== undefined) {
        const { schema, object, content, start, end, policy } = binding ?? {};
        check(schema === "id.graph.range/v1" && Object.keys(binding).length === 6 &&
          ref(object) && ref(content) && token(policy) && Number.isSafeInteger(start) &&
          Number.isSafeInteger(end) && Number.isSafeInteger(offset) && start >= 0 &&
          start <= offset && offset <= end && data.length <= end - offset, "replay");
        entry.binding = { schema, object, content, start, end, policy };
        entry.offset = offset;
      }
      return entry;
    });
  }
  return { bytes: new Uint8Array(bytes), actions: commands, seed, replay: recorded };
}

function workerForRun() {
  return new Worker(new URL("./worker.mjs", import.meta.url), { type: "module" });
}

// One port per run. Only trusted worker code can use it. Keep the viewer,
// transport configuration and all policy callbacks outside the worker.
function publicReads(host, admission, signal, replay, permissions, budget) {
  const { policy, resolve, pull, replayRef } = host.publicGraph;
  check(token(policy) && typeof resolve === "function", "capability");
  const { app, publisher, buildSha256, expires, allowed } = admission;
  const pages = host.publicGraph.pages;
  const expected = workerPolicy(admission, policy);
  const { port1, port2 } = new MessageChannel();
  port1.onmessage = async ({ data: { object, fragment, scalar, page } }) => {
    const active = () => !signal.aborted && Date.now() < expires && ref(object) &&
      ((allowed.includes(object) && host.grants?.has(object)) || permissions?.allows(object));
    try {
      check(active() && host.publicGraph.policy === policy, "capability");
      // A local policy lookup over the host's pinned inventory, including
      // on replay. A digest by itself grants no access to a descriptor.
      const row = await resolve({ app, publisher, buildSha256, policy, object, replay }, signal);
      check(active() && host.publicGraph.policy === policy && row?.visibility === "public", "capability");
      if (page) {
        const { binding, op, value } = page;
        check(pages && binding?.snapshot === object && binding.policy === expected &&
          typeof pages.visible === "function" && typeof pages.resolve === "function", "capability");
        const live = () => active() && host.publicGraph.policy === policy && host.publicGraph.pages === pages;
        const source = pageReaders({
          maxPageSize: pages.maxPageSize, maxObjectBytes: budget.maxObjectBytes,
          resolve: (b, signal) => pages.resolve(b, signal),
          async visible(b, id, signal) {
            if (!live() || await pages.visible(b, id, signal) !== true || !live()) return false;
            // Check each item separately. Snapshot membership does not
            // assert that an item is still public or still available.
            if (id === object) return true;
            const item = await resolve({ app, publisher, buildSha256, policy, object: id, replay }, signal);
            return live() && item?.visibility === "public";
          },
        });
        try {
          let reply;
          if (op === "read" && !replay) reply = await source.pageSource(binding, signal);
          else if (op === "verify") reply = { ok: await source.verifyPage(binding, value, signal) };
          else {
            check(op === "authorize", "replay");
            reply = { ok: await source.authorize(binding, signal) };
          }
          check(live() && reply.ok !== false, "capability");
          return port1.postMessage(reply);
        } catch (error) {
          if (error instanceof Refusal) throw error;
          throw new Refusal(["cursor", "bad_page", "maxObjectBytes"].includes(error?.code)
            ? error.code : "capability");
        }
      }
      // Apply visibility and use checks to host-shipped files and
      // extracted bytes. Never consult either store on replay.
      if (scalar !== undefined) {
        const file = row.file;
        const id = file && descriptor(file);
        if (file) check(file.kind === "file" && (id === object || file.hash === object), "bad_content");
        const pin = { content: file?.hash ?? object, size: file?.size, descriptor: id };
        if (scalar && !replay && !(pin.size > MAX_ANSWER) && host.publicGraph.local) {
          const input = await host.publicGraph.local(pin.content, MAX_ANSWER, signal);
          check(active() && host.publicGraph.policy === policy, "capability");
          if (input != null) {
            check(input instanceof Uint8Array && input.length <= MAX_ANSWER, "bad_content");
            const bytes = new Uint8Array(input);
            return port1.postMessage({ ...pin, bytes }, [bytes.buffer]);
          }
        }
        return port1.postMessage(pin);
      }
      if (!fragment) {
        if (!row.file) return port1.postMessage({ file: null });
        const { kind, format, label, hash, size, sources } = row.file;
        check(kind === "file" && format === "bytes" && label === "id.chunked/v1" && ref(hash) &&
          Number.isSafeInteger(size) && size >= 0 && Array.isArray(sources) && sources.length === 1 &&
          typeof sources[0] === "string" && sources[0].startsWith("id:chunks/v1/") &&
          ref(sources[0].slice("id:chunks/v1/".length)), "bad_content");
        port1.postMessage({ file: { kind, format, label, hash, size, sources: [sources[0]] } });
        return;
      }
      check(!replay && typeof pull === "function" && fragment.object === object, "capability");
      const { index, hash, length, offset, bytes, encoding } = await pull(fragment, signal);
      check(active() && host.publicGraph.policy === policy, "capability");
      check(!encoding && ref(hash) && [index, length, offset].every(Number.isSafeInteger) &&
        bytes instanceof Uint8Array && bytes.length <= fragment.count, "bad_content");
      // Never transfer an underlying store buffer (including adjacent bytes).
      const copy = new Uint8Array(bytes);
      port1.postMessage({ frame: { index, hash, length, offset, bytes: copy } }, [copy.buffer]);
    } catch (error) {
      if (!signal.aborted) port1.postMessage({ error: error instanceof Refusal ? error.code :
        error?.code === "interrupted" ? "interrupted" : "unavailable" });
    }
  };
  return { port1, port2, policy, replayRef: replay && ref(replayRef) ? replayRef : null };
}

/** One bounded run. No guest callback or synchronous guest work on the UI thread. */
export async function runIsolated(input, host) {
  const start = performance.now(), controller = new AbortController();
  let budget, worker, timer, finish, cancelled, reason, releaseBytes, reads, permissions, counters = {};
  let authorized, source;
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
    // Snapshot once. A refused limit can still be attributed to a valid
    // budget source. Never copy an invalid source into the receipt.
    const requested = { ...defaultBudget, ...host.budget };
    if (token(requested.source)) source = requested.source;
    budget = limits(requested);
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
          const transfer = releaseBytes ? [] : [payload.bytes.buffer];
          // Replay never opens a live decision channel. One channel and
          // one use table live only for the existing, timed worker run.
          if (host.openPermissions && payload.replay === undefined) {
            permissions = host.openPermissions(admission.allowed, controller.signal);
            payload.permissionPort = permissions.port;
            transfer.push(permissions.port);
          }
          const scopes = new Map(admission.bounded.map(scope => [keyOf(scope), scope]));
          const grants = { has(key) {
            const scope = scopes.get(key);
            return host.grants?.has(key) === true && (!scope || activeScope(scope, admission, host));
          } };
          authorized = () => admission.allowed.every(key => grants.has(key));
          if (host.publicGraph) {
            reads = publicReads({ ...host, grants }, admission, controller.signal, payload.replay !== undefined, permissions, budget);
            payload.graph = { port: reads.port2, policy: reads.policy, replayRef: reads.replayRef };
            transfer.push(reads.port2);
          }
          // The worker counts attempts, including replay. The inventory
          // and its namespace/path labels remain on the trusted side.
          const { bounded, ...verified } = admission;
          verified.limits = bounded.map(scope => [keyOf(scope), {
            maxUses: scope.maxUses, expires: scope.expires,
          }]);
          if (host.prepareLaunchUsage) payload.countLaunch = true;
          worker.postMessage({ ...payload, admission: verified, budget }, transfer);
        }
      }
    }
  } catch (error) {
    stop(error instanceof Refusal ? error.code : "admission");
  }
  let result = await done;
  // Bound evidence signing by the same watchdog. Only the trusted host
  // sees the worker's per-scope counters, never a guest-supplied journal.
  if (result.ok && !reason && host.prepareLaunchUsage) {
    const { launchAttempts } = result;
    delete result.launchAttempts;
    try {
      if (!authorized()) stop("capability");
      else await host.prepareLaunchUsage(launchAttempts, counters.effects, controller.signal);
      if (performance.now() - start >= budget.timeMs) stop("time");
    } catch { stop("provenance"); }
  }
  // A withdrawal can race the microtask delivering a completed worker reply.
  // Recheck all launch grants, even those without a path selector. Do this
  // after the worker reply and before committing any connected cache.
  if (result.ok && !reason) {
    try { if (!authorized()) stop("capability"); }
    catch { stop("capability"); }
  }
  if (result.ok && !reason && host.acceptRelease) {
    try { if (host.acceptRelease(releaseBytes) !== true) stop("revoked"); }
    catch { stop("disconnected"); }
  }
  if (reason && result.ok) result = { ok: false, reason };
  clearTimeout(timer);
  host.releaseSignal?.removeEventListener("abort", withdrawn);
  host.signal?.removeEventListener("abort", cancelled);
  reads?.port1.close();
  reads?.port2.close();
  permissions?.close();
  worker?.terminate();
  const metering = {
    ...counters, elapsedMs: performance.now() - start, source,
    // A terminated worker can report only its last delivered counters.
    partial: ["worker", "time", "cancelled", "revoked", "disconnected"].includes(result.reason),
    outcome: result.ok ? "complete" : result.reason,
  };
  // Never let reporting failure authorize execution or swallow a refusal.
  try { Promise.resolve(host.observe?.(structuredClone(metering))).catch(() => {}); } catch {}
  return { ...result, metering };
}

// Staged hosts must create pinned projections in the same module instance
// as pageReaders, which recognizes only its own immutable snapshots.
export { graphPageSnapshot, projectGraphPages } from "../graph-pages.mjs";
