// Trusted, internal release tooling. The catalog pins the result alongside
// the release. No guest-supplied key, resolver, scope, worker or input log.
import { assertBootCacheAccess, manageBoot } from "./boot-cache.mjs";
import { bootMembers, descriptor, digest } from "./pack.mjs";
import { assembleBundle, checkBundleSet, extractBundle, localBundleMember, serveBundle } from "./bundle.mjs";
import { graphId, natural, requireRead as check } from "./read-pull.mjs";
import { admit, runIsolated } from "../player/isolation/sandbox.mjs";
import { demoMeterScope } from "../player/isolation/release-demo.mjs";

const encode = value => new TextEncoder().encode(JSON.stringify(value));
const pin = plan => digest(encode(["id.boot/v1", plan]));

async function build(rows, options) {
  const { read, signal } = options;
  await checkBundleSet(rows, options);
  const items = [];
  for (const row of rows) {
    signal?.throwIfAborted();
    const raw = await read(row.file.hash, row.file.size, signal);
    check(raw instanceof Uint8Array && raw.length === row.file.size, "content");
    items.push({ ...row, bytes: new Uint8Array(raw) });
  }
  return assembleBundle({ ...options, items });
}

export async function publishBootPack({
  release, host, rounds = 1, authorRefs = [], resolve, target = "web", ...options
}) {
  check(natural(rounds) && rounds > 0 && rounds <= 256, "rounds");
  const listed = bootMembers([], authorRefs).map(row => row.ref);
  const { bytes, record, signature, seed = 0n } = release;
  check(signature instanceof Uint8Array && signature.length === 64, "admission");
  const signed = { record, signature: new Uint8Array(signature) };
  const signal = AbortSignal.any([options.signal, host.signal, host.releaseSignal].filter(Boolean));
  const actions = Array.from({ length: rounds }, () => ({ op: "effects" }));
  actions.push({ op: "view" });
  const run = await runIsolated({ ...signed, bytes, seed, actions }, {
    ...host, signal, openPermissions: undefined, acceptRelease: undefined,
  });
  check(run.ok, run.reason);
  const variant = demoMeterScope(record, host.settingsHash);
  const trace = bootMembers(run.events, listed);
  const members = new Map();
  for (const item of trace) {
    signal.throwIfAborted();
    const file = structuredClone(await resolve(item.ref, signal));
    const object = descriptor(file);
    check(file.kind === "file" && (item.ref === object || item.ref === file.hash) &&
      (item.content === undefined || item.content === file.hash), "descriptor");
    members.set(object, { object, file });
    item.object = object;
  }
  const rows = [...members.keys()].sort().map(key => members.get(key));
  const bundle = rows.length ? await build(rows, { ...options, signal, target }) : null;
  await admit(signed, host, signal);
  const plan = { variant, target, hash: bundle?.hash ?? null, wireBytes: bundle?.bytes.length ?? 0, rows };
  return { plan, id: pin(plan), bundle, evidence: { trace, rounds, seed: String(seed),
    completeClosure: false, metering: run.metering } };
}

// Both the release binding and expected ID are trusted catalog inputs.
// The transport supplies neither. A partial reply is signed separately
// and can only populate the exact subset requested.
async function pinned({ id, plan: input, variant, ...options }) {
  check(graphId(id) && Array.isArray(input?.rows) && input.rows.length <= 1000, "membership");
  const plan = structuredClone(input);
  check(pin(plan) === id && JSON.stringify(variant) === JSON.stringify(plan.variant) &&
    (plan.rows.length ? graphId(plan.hash) : plan.hash === null), "release");
  await checkBundleSet(plan.rows, options);
  return plan;
}

export async function serveBootPack(requested, options) {
  check(Array.isArray(requested) && requested.length && requested.length <= 1000 &&
    requested.every(graphId), "membership");
  const wanted = new Set(requested);
  check(wanted.size === requested.length, "membership");
  const { rows, hash, target } = await pinned(options);
  const subset = rows.filter(row => wanted.has(row.object));
  check(subset.length === wanted.size, "membership");
  const bundle = subset.length === rows.length ? options.bundle : await build(subset, { ...options, target });
  return serveBundle({ ...options, bytes: bundle.bytes, receipt: bundle.receipt,
    hash: subset.length === rows.length ? hash : bundle.hash, expectedObjects: subset.map(row => row.object) });
}

async function receive(response, expected, limit, signal) {
  const receipt = response.headers.get("x-id-bundle-receipt");
  const hash = response.headers.get("x-id-bundle-hash");
  const size = Number(response.headers.get("content-length"));
  const reader = response.body?.getReader();
  const abort = () => reader?.cancel().catch(() => {});
  signal?.addEventListener("abort", abort, { once: true });
  try {
    check(response.status === 200 && !response.redirected && reader && !response.headers.has("content-encoding") &&
      receipt && receipt.length <= 2048 && graphId(hash) && (!expected || hash === expected), "response");
    check(natural(size) && size > 0 && size <= limit, "budget");
    const bytes = new Uint8Array(size);
    let used = 0;
    for (;;) {
      signal?.throwIfAborted();
      const { value, done } = await reader.read();
      if (done) break;
      check(value instanceof Uint8Array && value.length && value.length <= size - used, "size");
      bytes.set(value, used);
      used += value.length;
    }
    signal?.throwIfAborted();
    check(used === size, "size");
    return { bytes, hash, receipt: JSON.parse(receipt) };
  } finally {
    signal?.removeEventListener("abort", abort);
    abort();
  }
}

export async function loadBootPack(options) {
  const start = performance.now();
  options = { ...options };
  if (options.cache !== undefined) assertBootCacheAccess(options.cache);
  const plan = await pinned(options);
  if (options.cache !== undefined)
    return manageBoot({ ...options, plan }, plan, checked => loadVerified(checked, plan, start));
  return loadVerified(options,plan,start);
}

async function loadVerified(options, { rows, hash }, start) {
  const { request, store, local, signal } = options;
  const missing = [];
  let cacheBytes = 0;
  const sources = [id => store.get(id)];
  if (local) sources.push(local);
  for (const row of rows) {
    let found = false;
    for (const read of sources) {
      if (await localBundleMember({ ...options, ...row, read })) {
        found = true;
        cacheBytes += row.file.size;
        break;
      }
    }
    if (!found) missing.push(row.object);
  }
  let transferredBytes = 0;
  const startup = { start };
  if (missing.length) {
    await checkBundleSet(rows, options);
    const begin = performance.now();
    const response = await request([...missing], signal);
    const packet = await receive(response, missing.length === rows.length ? hash : null,
      options.budget?.wireBytes ?? 40 << 20, signal);
    const end = performance.now();
    startup.fetch = { begin, end };
    transferredBytes = packet.bytes.length;
    if (missing.length === rows.length) check(transferredBytes === options.plan.wireBytes, "size");
    await extractBundle({ ...options, ...packet, expectedObjects: missing });
    startup.verification = { begin: end, end: performance.now() };
  }
  await checkBundleSet(rows, options);
  const requests = Number(missing.length > 0);
  return { startup, transfer: { requests, transferredBytes, bootPackReads: requests,
    bootPackBytes: transferredBytes, cacheHits: rows.length - missing.length, cacheBytes } };
}
