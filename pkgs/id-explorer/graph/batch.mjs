// Host-only transport. A request retains a row even when another request
// supplies the same bytes or when the object is already held. No public route.
import { bundleManifest, checkBundleManifest } from "./bundle-manifest.mjs";
import { takeBloomObservation } from "./cache-summary.mjs";
import { descriptor, digest } from "./pack.mjs";
import { CDC, storeChunkedObject } from "./chunks.mjs";
import { graphId, natural, requireRead as check } from "./read-pull.mjs";
import { createGraphReader, MAX_ANSWER, validGraphRequest } from "../player/graph-read.mjs";
import { createGraphStreamHost } from "../player/graph-stream.mjs";

const priorities = ["boot", "soon", "prefetch"];
const failures = ["not-held", "authoritative-missing", "denied-by-classification", "retracted"];
const denied = failures[2];
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const json = value => JSON.stringify(value);
const token = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const MAX_HEADER = 1 << 20;
const defaults = { maxObjectBytes: 24 << 20, inFlightBytes: 32 << 20,
  bandwidthBytes: 32 << 20, outputBytes: 32 << 20, effects: 128 };
const priorityOrder = items => [...items].sort((a, b) =>
  priorities.indexOf(a.priority) - priorities.indexOf(b.priority));
const refusal = (item, status) => ({ id: item.id, args: item.args, priority: item.priority, status });
const word = n => {
  const data = new Uint8Array(4);
  new DataView(data.buffer).setUint32(0, n);
  return data;
};

function setup(options, items) {
  const budget = { ...defaults, ...options.budget };
  check(token(options.policy) && typeof options.authorize === "function" &&
    Object.keys(defaults).every(key => natural(budget[key])), "budget");
  check(Array.isArray(items) && items.length > 0 && items.length <= Math.min(1000, budget.effects), "batch");
  const ids = new Set();
  const requests = items.map(item => {
    const { id, args, priority } = item;
    check(Object.keys(item).length === 3 && token(id) && !ids.has(id) &&
      priorities.includes(priority) && validGraphRequest(args), "bad_args");
    ids.add(id);
    return { id, args: structuredClone(args), priority };
  });
  return { budget, requests };
}

async function permitted(options, item) {
  options.signal?.throwIfAborted();
  let decision;
  try { decision = await options.authorize(structuredClone(item), options.signal); }
  catch { decision = false; }
  options.signal?.throwIfAborted();
  return decision === true;
}

function root(file) {
  if (file.label !== "id.chunked/v1") return null;
  const prefix = "id:chunks/v1/";
  check(file.sources.length === 1 && file.sources[0].startsWith(prefix) &&
    graphId(file.sources[0].slice(prefix.length)), "bad_content");
  return file.sources[0].slice(prefix.length);
}

function resolved(item, result, budget) {
  if (failures.includes(result?.status)) return refusal(item, result.status);
  const { object, file, binding } = result;
  check(result.status === "ok" && graphId(object) && file?.kind === "file" &&
    descriptor(file) === object && file.size <= Math.min(budget.maxObjectBytes, budget.inFlightBytes), "bad_content");
  const count = root(file) ? result.count : file.size ? 1 : 0;
  check(natural(count) && count <= Math.ceil(file.size / CDC.min) &&
    (!file.size || count > 0), "bad_content");
  let evidence = null;
  if (item.args.ref) {
    check(item.args.ref === object || item.args.ref === file.hash, "bad_content");
  } else {
    check(binding && (binding.target === object || binding.target === file.hash) &&
      ["newest", "version", "kept"].includes(binding.via), "binding");
    const { target, version = null, via, seq, created, namespaceId, claimId } = binding;
    check((version === null || typeof version === "string" && /^\d{1,9}(\.\d{1,9}){0,2}$/.test(version)) &&
      [seq, created].every(n => n === undefined || natural(n)) &&
      [namespaceId, claimId].every(id => id === undefined || graphId(id)), "binding");
    if (item.args.version !== undefined) {
      const rank = s => (s + ".0.0").split(".").slice(0, 3).map(Number).join(".");
      check(via !== "newest" && version !== null && rank(version) === rank(item.args.version), "binding");
    } else check(via !== "version", "binding");
    evidence = { target, version, via };
    for (const [k, v] of Object.entries({ seq, created, namespaceId, claimId })) {
      if (v !== undefined) evidence[k] = v;
    }
  }
  const determinism = result.determinism ?? (evidence ? "live" : "deterministic");
  check(["deterministic", "snapshot-bounded", "live"].includes(determinism), "binding");
  return { ...item, status: "ok", object, file: structuredClone(file), hash: file.hash,
    size: file.size, count, binding: evidence, determinism };
}

async function resolveItems(options, items, budget) {
  const memo = new Map(), rows = [];
  for (const item of items) {
    if (!await permitted(options, item)) {
      rows.push(refusal(item, denied));
      continue;
    }
    try {
      const key = json([item.args.ref, item.args.name, item.args.version]);
      if (!memo.has(key)) memo.set(key, Promise.resolve().then(() =>
        options.resolve(structuredClone(item.args), options.signal)));
      const row = resolved(item, await memo.get(key), budget);
      rows.push(row.status === "ok" && !await permitted(options, row) ? refusal(item, denied) : row);
    } catch {
      options.signal?.throwIfAborted();
      // A generic 404 or network error cannot establish an authoritative negative.
      rows.push(refusal(item, "not-held"));
    }
  }
  return rows;
}

// The source may expose the existing #32484 pull protocol. Verification
// occurs inside this transport and the recipient independently checks the
// descriptor, whole content and CDC commitment before installing the item.
async function* parts(row, options, budget) {
  if (root(row.file) && options.pull) {
    const stream = createGraphStreamHost({
      policy: options.policy, pull: options.pull, authorize: () => permitted(options, row),
      budget: { ...budget, maxOpen: 1, source: "graph-batch",
        effects: row.count + Math.ceil(row.size / MAX_ANSWER) + 1 },
    });
    const read = stream.open(row);
    const stop = () => read.close();
    options.signal?.addEventListener("abort", stop, { once: true });
    try {
      for (;;) {
        const { value } = await read.next(row.id);
        yield Uint8Array.from(atob(value.data), c => c.charCodeAt(0));
        if (value.done) break;
      }
    } finally {
      options.signal?.removeEventListener("abort", stop);
      read.close();
    }
    return;
  }
  const source = await options.source(row, options.signal);
  if (source instanceof Uint8Array) yield source;
  else yield* source;
}

function payload(row) {
  return { object: row.object, length: row.size, codec: "raw", chunkManifest: root(row.file) };
}

// Body framing is independent of storage offsets. A zero ends a payload.
// A refusal marker ends just that payload, including after a partial stream.
async function* transmit(header, slots, options, budget) {
  yield word(header.length);
  yield header;
  for (const row of slots) {
    let remaining = row.size, status, empty = false;
    try {
      check(await permitted(options, row), "forbidden");
      for await (const data of parts(row, options, budget)) {
        check(data instanceof Uint8Array && data.length <= remaining &&
          (data.length || (!row.size && !empty)), "size");
        empty = data.length === 0;
        remaining -= data.length;
        for (let i = 0; i < data.length; i += MAX_ANSWER) {
          const fragment = data.subarray(i, i + MAX_ANSWER);
          const packet = new Uint8Array(4 + fragment.length);
          packet.set(word(fragment.length));
          packet.set(fragment, 4);
          check(await permitted(options, row), "forbidden");
          yield packet;
        }
      }
      check(remaining === 0, "size");
      check(await permitted(options, row), "forbidden");
    } catch (error) {
      options.signal?.throwIfAborted();
      status = error?.code === "forbidden" ? denied : "not-held";
    }
    yield word(status ? MAX_ANSWER + 1 + failures.indexOf(status) : 0);
  }
}

/** Internal server. The scoped cache predicate is built by #32486. */
export async function serveBatch(body, options) {
  const { requests, budget } = setup(options, body.items);
  check(body.policy === options.policy, "policy");
  check(body.delta === false || (body.delta === true && body.summary === undefined &&
    requests.every(item => item.args.ref)), "delta");
  const rows = await resolveItems(options, requests, budget);
  const slots = [], held = new Map();
  let total = 0;
  for (const row of priorityOrder(rows)) {
    if (row.status !== "ok") continue;
    if (!held.has(row.hash)) {
      const skip = !body.delta && body.summary !== undefined && options.held?.(row.hash) === true;
      held.set(row.hash, skip ? null : slots.length);
      if (!skip) {
        total += row.size;
        check(total <= budget.bandwidthBytes, "bandwidthBytes");
        slots.push(row);
      }
    }
    row.slot = held.get(row.hash);
  }
  const manifest = bundleManifest(slots.map(payload));
  const header = encoder.encode(json({ policy: options.policy, rows, manifest }));
  check(header.length <= MAX_HEADER, "manifest");
  const cancel = new AbortController();
  const signal = options.signal ? AbortSignal.any([options.signal, cancel.signal]) : cancel.signal;
  const iterator = transmit(header, slots, { ...options, signal }, budget);
  const stream = new ReadableStream({
    async pull(controller) {
      const { done, value } = await iterator.next();
      if (done) controller.close();
      else controller.enqueue(value);
    },
    cancel() { cancel.abort(); return iterator.return(); },
  }, { highWaterMark: 0 });
  return new Response(stream, { headers: {
    "content-type": "application/octet-stream", "cache-control": "private, no-store, no-transform",
  } });
}

// Time only the outbound request and the awaited body reads. Pauses
// for verification, installs, callbacks and a concurrent exact repair
// are not transport wait. Never turn a zero duration into a rate.
function networkTrial(writer) {
  if (!writer) return;
  function now() {
    try { return performance.now(); } catch { return NaN; }
  }
  const start = now();
  let latencyMs, bytes = 0, waiting = 0, before;
  return {
    headers() { latencyMs = now() - start; },
    begin() { before = now(); },
    received(length) {
      const elapsed = now() - before;
      waiting += elapsed < 0 ? NaN : elapsed;
      bytes += length;
    },
    async report() {
      try {
        if (!(latencyMs >= 0 && latencyMs <= Number.MAX_SAFE_INTEGER) || !bytes) return;
        const row = { latencyMs };
        const rate = bytes / waiting;
        if (rate > 0 && rate <= Number.MAX_SAFE_INTEGER) row.bandwidth = rate;
        await writer.observe(row);
      } catch { /* Keep observation independent of delivery. */ }
    },
  };
}

function binary(response, budget, metering, signal, trial) {
  check(response?.status === 200 && response.body && !response.redirected &&
    !response.headers.has("content-encoding"), "unavailable");
  const reader = response.body.getReader();
  const stop = () => reader.cancel().catch(() => {});
  signal?.addEventListener("abort", stop, { once: true });
  let pending = new Uint8Array();
  async function take(size) {
    const result = new Uint8Array(size);
    for (let at = 0; at < size;) {
      if (!pending.length) {
        signal?.throwIfAborted();
        trial?.begin();
        const { value, done } = await reader.read();
        signal?.throwIfAborted();
        check(!done && value instanceof Uint8Array && value.length > 0, "incomplete");
        trial?.received(value.length);
        metering.bandwidthBytes += value.length;
        check(metering.bandwidthBytes <= budget.bandwidthBytes, "bandwidthBytes");
        pending = value;
      }
      const n = Math.min(size - at, pending.length);
      result.set(pending.subarray(0, n), at);
      pending = pending.subarray(n);
      at += n;
    }
    return result;
  }
  const number = async () => new DataView((await take(4)).buffer).getUint32(0);
  return {
    async header() {
      const length = await number();
      check(length > 0 && length <= Math.min(MAX_HEADER, budget.inFlightBytes), "manifest");
      const text = decoder.decode(await take(length)), header = JSON.parse(text);
      check(json(header) === text, "manifest");
      return header;
    },
    async receive(size) {
      const bytes = new Uint8Array(size);
      let offset = 0;
      for (;;) {
        const n = await number();
        if (n > MAX_ANSWER) {
          const status = failures[n - MAX_ANSWER - 1];
          check(status, "bad_frame");
          return { status };
        }
        if (!n) return offset === size ? { bytes } : { status: "not-held" };
        check(n <= size - offset, "bad_frame");
        bytes.set(await take(n), offset);
        metering.dataBytes += n;
        offset += n;
      }
    },
    async finish() {
      check(!pending.length && (await reader.read()).done, "trailing");
    },
    cancel() {
      signal?.removeEventListener("abort", stop);
      return stop();
    },
  };
}

function inspect(header, options, requests, budget, maySkip) {
  check(Object.keys(header).length === 3 && header.policy === options.policy && Array.isArray(header.rows) &&
    header.rows.length === requests.length, "manifest");
  const rows = header.rows.map((wire, i) => {
    const item = requests[i], row = resolved(item, wire, budget);
    if (row.status === "ok") row.slot = wire.slot;
    // Reject extra data, swapped requests and inconsistent derived fields.
    check(json(row) === json(wire), "manifest");
    return row;
  });
  const slots = [], seen = new Map();
  for (const row of priorityOrder(rows)) {
    if (row.status !== "ok") continue;
    if (!seen.has(row.hash)) {
      if (row.slot === null) check(maySkip, "unexpected_omission");
      else {
        check(row.slot === slots.length, "slot");
        slots.push(payload(row));
      }
      seen.set(row.hash, row.slot);
    }
    check(row.slot === seen.get(row.hash), "slot");
  }
  check(json(checkBundleManifest(header.manifest)) === json(bundleManifest(slots)), "manifest");
  return rows;
}

// Hash the complete payload before installation. For a CDC descriptor,
// reproduce the committed tree using #32483's writer and receiving verifier.
// Reuse the private buffer for reads instead of retaining payload copies.
async function verified(row, bytes, signal) {
  if (!(bytes instanceof Uint8Array) || bytes.length !== row.size || digest(bytes) !== row.hash) return false;
  if (!root(row.file)) return true;
  const nodes = new Map(), chunks = new Map();
  const result = await storeChunkedObject([bytes], {
    putNode(id, file, data) { nodes.set(id, data); },
    getNode: id => nodes.get(id),
    putChunk(hash, data, index, offset) { chunks.set(hash, bytes.subarray(offset, offset + data.length)); },
    getChunk: hash => chunks.get(hash),
  }, { maxBytes: row.size, expectedHash: row.hash, signal });
  return result.id === row.object && result.count === row.count;
}

// The retained evidence is per call, independent of transport, cache state,
// priority and slot. Only the private store holds the verified payload.
function evidence(row, policy) {
  const { priority, slot, bytes, ...entry } = row;
  return { ...structuredClone(entry), policy };
}

// Project onto the existing scalar ABI. The recorded binding is already
// pinned, so never invoke the current name resolver during delivery.
export async function graphGetValue(row) {
  check(row.status === "ok" && row.bytes?.length === row.size && row.size <= MAX_ANSWER, "bad_content");
  const objects = new Map([[row.hash, row.bytes]]);
  const value = await createGraphReader({ digest, descriptor, objects, upstreams: [] })({ ref: row.hash });
  return row.binding ? { ...value, name: row.args.name, version: row.binding.version, via: row.binding.via } : value;
}

// Independent scalar reads enter the same journal. Check both the host's
// resolution and the actual scalar answer before retaining their evidence.
export async function recordGraphGet({ item, policy, result, value }) {
  check(token(policy) && token(item.id) && validGraphRequest(item.args), "bad_args");
  const row = resolved(item, result, defaults);
  if (row.status === "ok") {
    check(row.size <= MAX_ANSWER && typeof value?.data === "string" && value.data.length <= 65536, "bad_content");
    const bytes = value.encoding === "utf8" ? encoder.encode(value.data)
      : Uint8Array.from(atob(value.data), c => c.charCodeAt(0));
    check(await verified(row, bytes) && json(await graphGetValue({ ...row, bytes })) === json(value), "bad_content");
  } else check(value === undefined, "bad_content");
  return evidence(row, policy);
}

async function cached(row, options) {
  if (!await permitted(options, row)) return { status: denied };
  try {
    const value = await options.store.get(row.hash);
    if (value instanceof Uint8Array && value.length === row.size) {
      const bytes = new Uint8Array(value);
      if (await verified(row, bytes, options.signal)) return { bytes };
    }
  } catch { options.signal?.throwIfAborted(); }
  return null;
}

async function install(row, bytes, options) {
  if (!await permitted(options, row)) return refusal(row, denied);
  await options.store.set(row.hash, new Uint8Array(bytes));
  if (!await permitted(options, row)) return refusal(row, denied);
  await options.store.set(row.object, { file: structuredClone(row.file) });
  if (!await permitted(options, row)) return refusal(row, denied);
  const { slot, ...item } = row;
  return { ...item, bytes };
}

/** Load one host batch, or replay its trusted item records without a transport. */
export async function loadBatch(options) {
  const { requests, budget } = setup(options, options.items);
  const { summary, policy, signal, replay } = options;
  check(summary === undefined || summary instanceof Uint8Array && summary.length <= MAX_HEADER, "summary");
  const measure = replay === undefined && takeBloomObservation(summary);
  let networkMeter, transferMeter;
  if (replay === undefined) {
    try { networkMeter = options.networkMeter; } catch { /* no observation */ }
  }
  if (measure) {
    try { transferMeter = options.transferMeter; } catch { /* no observation */ }
  }
  const metering = { requests: 0, dataBytes: 0, bandwidthBytes: 0, summaryBytes: 0,
    cacheHits: 0, cacheBytes: 0, deltaItems: 0 };
  const readers = [], payloads = new Map(), missing = new Map(), results = new Map();
  const verifiedObjects = new Map(), installed = new Set();
  const networkTrials = [];
  async function start(items, delta) {
    signal?.throwIfAborted();
    metering.requests++;
    const body = { items: structuredClone(items), policy, delta };
    if (!delta && summary !== undefined) {
      body.summary = new Uint8Array(summary);
      metering.summaryBytes = summary.length;
    }
    const trial = networkTrial(networkMeter);
    const response = await options.send(body, signal);
    trial?.headers();
    if (trial) networkTrials.push(trial);
    const stream = binary(response, budget, metering, signal, trial);
    readers.push(stream);
    const rows = inspect(await stream.header(), options, items, budget, body.summary !== undefined);
    return { stream, rows };
  }
  try {
    let initial, rows;
    if (replay !== undefined) {
      check(Array.isArray(replay) && replay.length === requests.length, "replay");
      rows = requests.map((item, i) => {
        const row = resolved(item, replay[i], budget);
        check(json(evidence(row, policy)) === json(replay[i]), "replay");
        return row;
      });
    } else {
      initial = await start(requests, false);
      rows = initial.rows;
    }
    const order = priorityOrder(rows);
    let output = 0;
    const unique = new Set();
    for (const row of order) {
      if (row.status !== "ok" || unique.has(row.hash)) continue;
      unique.add(row.hash);
      output += row.size;
      check(output <= budget.outputBytes, "outputBytes");
      check(output <= budget.inFlightBytes, "inFlightBytes");
      if (row.slot !== null && !replay) continue;
      const hit = await cached(row, options);
      if (hit) {
        payloads.set(row.hash, hit);
        if (hit.bytes) {
          verifiedObjects.set(row.object, row.count);
          metering.cacheHits++;
          metering.cacheBytes += hit.bytes.length;
        }
      } else {
        check(!replay, "replay");
        // Cache membership is about payload hashes. Pin the descriptor for
        // recovery so neither an alias nor a moving name can redirect it.
        missing.set(row.hash, { id: row.id, args: { ref: row.object }, priority: row.priority });
      }
    }
    let repair;
    if (missing.size) {
      metering.deltaItems = missing.size;
      repair = await start([...missing.values()], true);
    }
    let remainingBoot = requests.filter(item => item.priority === "boot").length;
    for (const row of order) {
      signal?.throwIfAborted();
      let result = row;
      if (row.status === "ok") {
        if (!payloads.has(row.hash)) {
          const delta = missing.has(row.hash), transport = delta ? repair : initial;
          const expected = delta ? repair.rows.shift() : row;
          if (expected.status !== "ok") payloads.set(row.hash, { status: expected.status });
          else {
            check(expected.object === row.object && expected.hash === row.hash && expected.size === row.size, "delta");
            payloads.set(row.hash, await transport.stream.receive(row.size));
          }
        }
        const { status, bytes } = payloads.get(row.hash);
        if (status) result = refusal(row, status);
        else if (!await permitted(options, row)) result = refusal(row, denied);
        else {
          if (!verifiedObjects.has(row.object) && await verified(row, bytes, signal))
            verifiedObjects.set(row.object, row.count);
          if (verifiedObjects.get(row.object) !== row.count) {
            check(!replay, "replay");
            result = refusal(row, "not-held");
          } else if (!await permitted(options, row)) result = refusal(row, denied);
          else if (replay || installed.has(row.object)) {
            const { slot, ...item } = row;
            result = { ...item, bytes };
          } else {
            try { result = await install(row, bytes, options); }
            catch {
              signal?.throwIfAborted();
              result = refusal(row, "not-held");
            }
            if (result.status === "ok") installed.add(row.object);
          }
        }
      }
      results.set(row.id, result);
      await options.onItem?.(structuredClone(result));
      if (row.priority === "boot" && --remainingBoot === 0) {
        const boot = [...results.values()];
        if (boot.every(item => item.status === "ok") &&
            (await Promise.all(boot.map(item => permitted(options, evidence(item, policy))))).every(Boolean))
          await options.onBoot?.(boot.map(item => structuredClone(item)));
      }
    }
    for (const reader of readers) await reader.finish();
    const items = requests.map(request => results.get(request.id));
    if (networkTrials.length && items.every(row => row.status === "ok"))
      for (const trial of networkTrials) if (!signal?.aborted) await trial.report();
    if (measure && transferMeter) {
      try {
        const trials = new Map();
        for (const row of rows) if (row.status === "ok" && results.get(row.id).status === "ok")
          trials.set(row.hash, row.slot === null);
        const observed = await measure(trials);
        if (observed && !signal?.aborted) await transferMeter.observe(observed);
      } catch { /* Collector failure cannot change delivery or its journal. */ }
    }
    return { items, journal: items.map(item => evidence(item, policy)), metering };
  } finally {
    await Promise.all(readers.map(reader => reader.cancel()));
  }
}
