// Host-only delivery. Cache hints never grant access. The caller supplies
// pinned descriptors, a scoped store and authenticated transport adapters.
import { serveBatch, loadBatch } from "./batch.mjs";
import { assembleBundle, extractBundle, serveBundle } from "./bundle.mjs";
import { checkBundleManifest } from "./bundle-manifest.mjs";
import { cacheMembership, takeBloomObservation } from "./cache-summary.mjs";
import { readChunkManifest, readChunkGroup } from "./chunks.mjs";
import { descriptor, digest } from "./pack.mjs";
import { partialStore, syncPartial, PARTIAL_DISCREPANCY } from "./partial.mjs";
import { natural, requireRead as check } from "./read-pull.mjs";
import { decideTransfer } from "./transfer-strategy.mjs";

const ceilings = { maxObjectBytes: 64 << 20, outputBytes: 64 << 20, bandwidthBytes: 65 << 20,
  inFlightBytes: 64 << 20, effects: 1000 };
const chunked = row => row.file.label === "id.chunked/v1";
const pin = ({ object, file }) => ({ object, file: structuredClone(file) });
const valid = (bytes, size, hash) => bytes instanceof Uint8Array && bytes.length === size && digest(bytes) === hash;

function context(host) {
  const { signal, authorize, store, meter } = host;
  check(typeof meter?.observe === "function" && typeof authorize === "function" &&
    typeof store?.get === "function" && typeof store.set === "function", "bad_args");
  const budget = { ...ceilings, ...host.budget };
  for (const [name, limit] of Object.entries(ceilings))
    check(natural(budget[name]) && budget[name] <= limit, "budget");
  check(Array.isArray(host.items) && host.items.length <= budget.effects, "effects");
  const rows = new Map();
  for (const item of host.items) {
    const row = pin(item);
    check(row.file?.kind === "file" && descriptor(row.file) === row.object &&
      !rows.has(row.object), "descriptor");
    check(row.file.size <= budget.maxObjectBytes, "maxObjectBytes");
    check(row.file.size <= budget.inFlightBytes, "inFlightBytes");
    rows.set(row.object, { ...row, ratio: item.ratio, count: item.count, compressed: item.compressed });
  }
  async function permit(row) {
    signal?.throwIfAborted();
    const access = await authorize(pin(row), signal);
    signal?.throwIfAborted();
    check(access === "public" || access === "scoped", "forbidden");
    return access;
  }
  const ctx = { rows, permit, signal, budget, store, meter, actualBytes: 0, evidence: {} };
  // Byte enforcement is independent of observation success. No raw bytes,
  // object identities or private labels are exposed to either observer.
  ctx.charge = bytes => {
    check(bytes instanceof Uint8Array && bytes.length <= budget.bandwidthBytes - ctx.actualBytes,
      "bandwidthBytes");
    ctx.actualBytes += bytes.length;
    try { host.onBytes?.(bytes.length); } catch { ctx.counterFailed = true; }
  };
  return ctx;
}

// Derive the difference from a verified two-level manifest. The optional
// source index can supply missing metadata without trusting client lengths.
async function difference(ctx, row, index) {
  const { object, file } = row;
  const held = partialStore(ctx.store), tree = index ?? held;
  await ctx.permit(row);
  let root;
  try { root = await readChunkManifest(tree, object, file, ctx.budget.maxObjectBytes); }
  catch (error) {
    if (!error.message?.startsWith("Invalid chunked object:")) throw error;
    return;
  }
  let diffBytes = 0;
  const missing = new Set();
  for (const [i, group] of root.groups.entries()) {
    await ctx.permit(row);
    let entries;
    try { entries = await readChunkGroup(tree, root, i); }
    catch (error) {
      if (!error.message?.startsWith("Invalid chunked object:")) throw error;
      diffBytes += group[1];
      continue;
    }
    for (const [hash, size] of entries) {
      if (missing.has(hash)) continue;
      await ctx.permit(row);
      if (!valid(await held.getChunk(hash, size), size, hash)) {
        diffBytes += size;
        missing.add(hash);
      }
    }
  }
  await ctx.permit(row);
  return { diffBytes, objectBytes: file.size };
}

async function negotiate(ctx, host) {
  const { summary } = host;
  const measure = takeBloomObservation(summary);
  const trials = measure ? new Map() : null;
  const held = summary === undefined ? () => false : await cacheMembership(summary, host.cache);
  const misses = [];
  for (const row of ctx.rows.values()) {
    await ctx.permit(row);
    const { object, file } = row;
    if (chunked(row)) check(!await ctx.store.get(PARTIAL_DISCREPANCY + object + ":" + file.hash), "discrepancy");
    // False positives, evictions and corruption all join the exact delta.
    // A chunked hit additionally needs its committed tree to be reproducible.
    const suggested = held(file.hash);
    trials?.set(file.hash, suggested);
    if (suggested && chunked(row)) {
      try {
        await syncPartial({ ...pin(row), signal: ctx.signal, store: ctx.store, report: host.report,
          maxObjectBytes: ctx.budget.maxObjectBytes, authorize: async () => { await ctx.permit(row); return true; } });
        continue;
      } catch (error) {
        if (error.code !== "not-held") throw error;
      }
    } else if (suggested && valid(await ctx.store.get(file.hash), file.size, file.hash)) {
      await ctx.permit(row);
      await ctx.store.set(object, { file: structuredClone(file) });
      continue;
    }
    misses.push(row);
  }
  return { misses, measure, trials };
}

function bundleBudget(ctx) {
  const { maxObjectBytes, outputBytes, inFlightBytes, bandwidthBytes } = ctx.budget;
  return { maxObjectBytes: Math.min(maxObjectBytes, 24 << 20),
    outputBytes: Math.min(outputBytes, inFlightBytes, 32 << 20),
    wireBytes: Math.min(inFlightBytes, bandwidthBytes - ctx.actualBytes, 40 << 20) };
}

// A candidate can contain already-held members, but no unrelated objects.
// Compare the supplied index with the signed container before sending.
async function candidateFor(ctx, misses, candidate) {
  if (!candidate || !misses.length) return;
  const manifest = checkBundleManifest(candidate.manifest);
  const byId = new Map(misses.map(({ object }, i) => [object, i]));
  const covered = [];
  let wasteBytes = 0;
  for (const entry of manifest.items) {
    const row = ctx.rows.get(entry.object);
    if (!row || await ctx.permit(row) !== "public") return;
    if (byId.has(entry.object)) covered.push(byId.get(entry.object));
    else wasteBytes += entry.length;
  }
  if (!covered.length) return;
  const { file, hash, receipt, trust, edgeHot, edgeBandwidth } = candidate;
  check(file?.kind === "file" && file.label === "id.bundle/v1" && file.hash === hash &&
    descriptor(file) === candidate.object && file.size <= 40 << 20, "descriptor");
  const bundle = { hash, receipt: structuredClone(receipt), trust: { ...trust }, manifest };
  covered.sort((a, b) => a - b);
  const inputs = { bundleBytes: file.size, wasteBytes, covered, edgeHot };
  if (edgeBandwidth !== undefined) inputs.edgeBandwidth = edgeBandwidth;
  return { bundle, inputs, get edge() { return candidate.edge; },
    load: () => candidate.load ? candidate.load(hash, ctx.signal) : candidate.bytes };
}

// Consult only a host-supplied public edge cache. A miss can fall back
// to the pinned origin. A corrupt entry cannot fall back or be counted.
async function readEdge(ctx, { cache, key }, size, rows) {
  const response = await cache.match(key);
  const reader = response?.body?.getReader();
  const cancel = () => reader?.cancel().catch(() => {});
  ctx.signal?.addEventListener("abort", cancel, { once: true });
  try {
    for (const row of rows) check(await ctx.permit(row) === "public", "forbidden");
    if (response === undefined) return;
    check(response?.status === 200 && reader && !response.redirected &&
      !response.headers.has("content-encoding"), "unavailable");
    const bytes = new Uint8Array(size);
    let at = 0;
    for (;;) {
      ctx.signal?.throwIfAborted();
      const { done, value } = await reader.read();
      ctx.signal?.throwIfAborted();
      if (done) break;
      check(value instanceof Uint8Array && value.length > 0 && value.length <= bytes.length - at, "content");
      bytes.set(value, at);
      at += value.length;
    }
    check(at === bytes.length, "content");
    return bytes;
  } finally {
    ctx.signal?.removeEventListener("abort", cancel);
    await cancel();
  }
}

function verifyIndex(bundle, size) {
  check(valid(bundle.bytes, size, bundle.hash), "content");
  const offset = "id.bundle/v1\n".length;
  check(size >= offset + 4, "manifest");
  const length = new DataView(bundle.bytes.buffer, bundle.bytes.byteOffset, size).getUint32(offset);
  check(length <= 1 << 20 && offset + 4 + length <= size, "manifest");
  const header = JSON.parse(new TextDecoder().decode(bundle.bytes.subarray(offset + 4, offset + 4 + length)));
  check(JSON.stringify(header.manifest) === JSON.stringify(bundle.manifest), "manifest");
}

async function individual(ctx, host, items, policy) {
  if (!items.length) return;
  const { budget, store, signal } = ctx;
  const rows = new Map(items.map(row => [row.object, row]));
  const options = { policy, signal, budget, authorize: async ({ args }) => {
    await ctx.permit(rows.get(args.ref));
    return true;
  } };
  const batch = await loadBatch({
    ...options, store, items: items.map(({ object }, i) => ({ id: "item-" + i, priority: "boot", args: { ref: object } })),
    async send(body) {
      const response = await serveBatch(body, {
        ...options,
        resolve({ ref }) { const row = rows.get(ref); return { ...pin(row), count: row.count, status: "ok" }; },
        source: row => host.source(pin(row), signal),
      });
      const reader = response.body.getReader();
      return new Response(new ReadableStream({
        async pull(controller) {
          try {
            const { done, value } = await reader.read();
            if (done) return controller.close();
            ctx.charge(value);
            controller.enqueue(value);
          } catch (error) {
            await reader.cancel().catch(() => {});
            throw error;
          }
        },
        cancel: () => reader.cancel(),
      }, { highWaterMark: 0 }));
    },
  });
  check(batch.items.every((row, i) => row.status === "ok" && row.object === items[i].object), "delivery");
}

async function partial(ctx, host, row) {
  const { budget, signal, store } = ctx;
  const result = await syncPartial({
    ...pin(row), signal, store, report: host.report, maxObjectBytes: budget.maxObjectBytes,
    bandwidthBytes: budget.bandwidthBytes,
    authorize: async () => { await ctx.permit(row); return true; },
    async pull(query) {
      const frame = await host.pull(query, signal);
      // A frame without a payload costs zero bytes. Let the #32491 receiver
      // quarantine it using the same evidence path as any other bad frame.
      if (frame?.bytes instanceof Uint8Array) ctx.charge(frame.bytes);
      return frame;
    },
  });
  ctx.evidence.diffBytes = result.metering.dataBytes;
  ctx.evidence.objectBytes = row.file.size;
}

async function bundled(ctx, host, misses, candidate, decision) {
  const reusable = decision.strategy === "reusable";
  const { signal, store, evidence } = ctx;
  const rows = reusable ? candidate.bundle.manifest.items.map(({ object }) => ctx.rows.get(object)) : misses;
  const selected = new Map(rows.map(row => [row.object, row]));
  const authorize = ({ object }) => selected.has(object) && ctx.permit(selected.get(object));
  const budget = bundleBudget(ctx);
  let bundle, scope;
  if (reusable) {
    check(candidate.inputs.bundleBytes <= budget.wireBytes, "budget");
    for (const row of rows) check(await ctx.permit(row) === "public", "forbidden");
    // A cost prediction cannot establish an actual cache hit. The private
    // edge adapter looks up the pinned container only on the selected path.
    let bytes;
    const { edge } = candidate;
    if (edge) {
      bytes = await readEdge(ctx, edge, candidate.inputs.bundleBytes, rows);
      ctx.edgeHit = bytes !== undefined;
    }
    if (bytes === undefined) bytes = await candidate.load();
    bundle = { ...candidate.bundle, bytes };
    verifyIndex(bundle, candidate.inputs.bundleBytes);
  } else {
    const { signer, trust, target, scope: session } = host.bundle ?? {};
    check(typeof session === "string" && session.length > 0, "scope");
    scope = session;
    const items = [];
    for (const row of rows) {
      await ctx.permit(row);
      const bytes = await host.source(pin(row), signal);
      items.push({ ...pin(row), compressed: row.compressed, bytes });
    }
    const start = performance.now();
    bundle = await assembleBundle({ items, authorize, scope, signer, target, budget, signal });
    evidence.assemblyMs = performance.now() - start;
    evidence.assembledBytes = rows.reduce((sum, row) => sum + row.file.size, 0);
    evidence.load = decision.inputs.load;
    bundle.trust = trust;
  }
  const options = { ...bundle, authorize, scope, budget, signal };
  const response = await serveBundle(options);
  const bytes = new Uint8Array(await response.arrayBuffer());
  ctx.charge(bytes);
  await extractBundle({ ...options, bytes, store, decodeBrotli: host.decodeBrotli });
  const stats = new Map();
  for (const { object, codec, length } of bundle.manifest.items) {
    const { format, size } = selected.get(object).file;
    const type = ["text", "json"].includes(format) ? format : "other";
    const key = type + "-" + codec;
    if (!stats.has(key)) stats.set(key, { type, codec, original: 0, packed: 0 });
    const entry = stats.get(key);
    entry.original += size;
    entry.packed += length;
  }
  evidence.compression = [...stats.values()];
  if (reusable) {
    evidence.reusableBytes = bytes.length;
    evidence.wasteBytes = candidate.inputs.wasteBytes;
    await individual(ctx, host, misses.filter(row => !selected.has(row.object)), decision.policy);
  }
}

export async function deliverTransfer(host) {
  const ctx = context(host);
  const { misses, measure, trials } = await negotiate(ctx, host);
  const candidate = await candidateFor(ctx, misses, host.candidate);
  const { parallel, overheadMs, latencyMs, bandwidth, load, assemblyMs, bundleRatio } = host.inputs;
  const inputs = { parallel, overheadMs, latencyMs, bandwidth, load, assemblyMs, bundleRatio,
    sizes: misses.map(row => row.file.size), ratios: misses.map(row => row.ratio) };
  if (candidate) inputs.candidate = candidate.inputs;
  if (misses.length === 1 && chunked(misses[0])) Object.assign(inputs, await difference(ctx, misses[0], host.tree));
  const { policy, expectedVersion, authority } = host;
  const choice = decideTransfer({ policy, expectedVersion, authority, inputs });
  let completed = false, decision, observed = false, bloom;
  try {
    const delivered = new Set(misses);
    if (choice.strategy === "reusable") {
      for (const { object } of candidate.bundle.manifest.items) delivered.add(ctx.rows.get(object));
    }
    const output = [...delivered].reduce((total, row) => total + row.file.size, 0);
    check(output <= ctx.budget.outputBytes && output <= ctx.budget.inFlightBytes, "budget");
    if (choice.strategy === "individual") await individual(ctx, host, misses, choice.policy);
    else if (choice.strategy === "partial") await partial(ctx, host, misses[0]);
    else if (choice.strategy !== "none") await bundled(ctx, host, misses, candidate, choice);
    if (measure) bloom = await measure(trials);
    const publicRows = ctx.edgeHit === undefined ? null : new Set();
    for (const row of ctx.rows.values()) if (await ctx.permit(row) === "public") publicRows?.add(row.object);
    if (publicRows && candidate.bundle.manifest.items.every(({ object }) => publicRows.has(object))) {
      // Only the explicit public allowlist may identify a bundle. The
      // meter independently rechecks its own allowlist on write and read.
      const bundle = candidate.bundle.hash.slice("content/raw-blake3-256.".length);
      try {
        if (host.publicBundle?.(bundle) === true) Object.assign(ctx.evidence, { bundle, edgeHit: ctx.edgeHit });
      } catch { /* Retain the decision without an edge series. */ }
    }
    completed = true;
  } finally {
    decision = { ...choice, actualBytes: ctx.actualBytes, completed };
    try {
      const evidence = { decision: structuredClone(decision), ...ctx.evidence, ...(completed && bloom) };
      observed = await ctx.meter.observe(evidence) === true;
    } catch { /* Preserve the transfer outcome if telemetry is unavailable. */ }
    if (!observed || ctx.counterFailed) {
      try { await host.onMeasurementFailure?.({ completed, actualBytes: ctx.actualBytes }); } catch {}
    }
  }
  return { decision, observed };
}
