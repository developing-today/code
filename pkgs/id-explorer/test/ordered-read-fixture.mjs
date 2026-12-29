// Fixed public data. No credentials, private browser state or live network.
import { descriptor, digest, pack, unpack } from "../graph/pack.mjs";
import { orderedReads, orderedCache } from "../graph/ordered-reads.mjs";
import { serveBatch } from "../graph/batch.mjs";

const data = new TextEncoder().encode("fixture drawing");
const file = { label: "shared", format: "text", kind: "file", sources: [], hash: digest(data), size: data.length };
const object = descriptor(file);
const name = { name: "u-" + "d".repeat(64) + "/drawing", version: "3" };
const binding = { version: "3.0.0", target: object, via: "version", seq: 5 };
const policy = "public", scope = "anonymous-v1";
const ref = { ref: object };

// Each host reopens the same store with a reduced allowance.
export const capacity = phase => ["pressure", "remove", "removed"].includes(phase) ? 1200 : 256 * 1024;
async function refused(job) {
  try { await job(); return false; } catch { return true; }
}

export async function probe(cache, phase) {
  const trace = [];
  const upstream = (id, status) => ({ id, async send(body, signal) {
    trace.push(id);
    if (status === "offline") throw Error("unavailable");
    return serveBatch(body, { signal, policy, authorize: () => true, source: () => data,
      resolve: args => status === "ok" ? { status, file, object, binding: args.name ? binding : null } : { status } });
  } });
  const connect = (upstreams, extra = {}) => orderedReads({
    cache, scope, policy, node: "here", upstreams, canForward: () => true,
    authorize: () => true, current: () => true, authority: () => "home", allowStale: true,
    verify: (row, id) => id === "home" && (row.status !== "ok" ||
      row.binding?.target === object && row.binding.seq === 5 && row.args.name === name.name),
    ...extra,
  });
  if (phase === "cold") {
    const first = connect([upstream("relay", "authoritative-missing"), upstream("home", "ok")]);
    const [a, b] = await Promise.all([first(name), first(name)]);
    return [trace, a.status, a.from, a.value?.data, b.value?.via, b.evidence?.binding?.seq];
  }
  if (phase === "disconnected") {
    const local = connect([]);
    const different = connect([], { scope: "anonymous-v2" });
    return [trace, (await local(ref)).value?.data, (await local(name)).value?.via,
      (await different(ref)).status, (await different(name)).status];
  }
  if (phase === "repair") {
    const objects = orderedCache(cache, scope, policy);
    await objects.set(file.hash, new Uint8Array(file.size));
    const missing = await connect([])(ref);
    const repaired = await connect([upstream("lost", "offline"), upstream("peer", "ok")])(ref);
    return [trace, missing.status, repaired.status, repaired.from, repaired.value?.data];
  }
  if (phase === "retract") {
    const read = connect([upstream("home", "retracted"), upstream("old", "ok")]);
    return [trace, (await read(name)).status, (await connect([])(name)).status];
  }
  if (phase === "retain") {
    const objects = orderedCache(cache, scope, policy);
    const bundle = pack({ objects: new Map([[object, file]]), blobs: new Map([[file.hash, data]]) }, true);
    if (cache.importPack) {
      await cache.importPack(bundle, { refs: [file.hash, object],
        authorize: row => row.scope === scope && row.policy === policy &&
          (row.ref === object || row.ref === file.hash) });
    } else {
      // The native helper accepts individual verified rows via its serial queue.
      const parsed = unpack(bundle);
      for (const [hash, bytes] of parsed.blobs) await objects.set(hash, bytes);
      for (const [id, file] of parsed.objects) await objects.set(id, { file });
    }
    const local = connect([upstream("unused", "ok")]);
    const missing = await refused(() => cache.keep([object]));
    await cache.keep([file.hash, object]);
    return [trace, missing, (await local(ref)).from, (await local({ ref: file.hash })).value?.data];
  }
  if (phase === "pressure") {
    const objects = orderedCache(cache, scope, policy);
    const first = new Uint8Array(320).fill(3), second = new Uint8Array(320).fill(4);
    await objects.set(digest(first), first);
    const oversized = new Uint8Array(950);
    const quota = await refused(() => objects.set(digest(oversized), oversized));
    const intact = (await objects.get(digest(first)))?.[0];
    const evictions = await objects.set(digest(second), second);
    const replaced = await refused(() => objects.set(file.hash, first));
    const deleted = await refused(() => objects.set(object, null));
    return [trace, quota, intact, evictions, !await objects.get(digest(first)), replaced, deleted,
      (await connect([])(ref)).value?.data];
  }
  if (phase === "remove") {
    const before = await connect([])(ref);
    await cache.remove(object);
    await cache.remove(file.hash);
    const large = new Uint8Array(950);
    const objects = orderedCache(cache, scope, policy);
    return [trace, before.value?.data, await objects.set(digest(large), large), (await connect([])(ref)).status];
  }
  if (phase === "removed") {
    const local = connect([]);
    const objects = orderedCache(cache, scope, policy);
    return [trace, (await local(ref)).status, (await local({ ref: file.hash })).status,
      (await objects.get(digest(new Uint8Array(950))))?.length];
  }
  throw Error("unknown phase");
}

export const expectations = {
  cold: [["relay", "home"], "ok", "home", "fixture drawing", "version", 5],
  disconnected: [[], "fixture drawing", "kept", "not-held", "not-held"],
  repair: [["lost", "peer"], "not-held", "ok", "peer", "fixture drawing"],
  retract: [["home"], "retracted", "not-held"],
  retain: [[], true, "local", "fixture drawing"],
  pressure: [[], true, 3, 1, true, true, true, "fixture drawing"],
  remove: [[], "fixture drawing", 1, "not-held"],
  removed: [[], "not-held", "not-held", 950],
};
