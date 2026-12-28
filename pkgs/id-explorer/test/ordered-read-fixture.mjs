// Fixed public data. No credentials, private browser state or live network.
import { descriptor, digest } from "../graph/pack.mjs";
import { orderedReads, orderedCache } from "../graph/ordered-reads.mjs";
import { serveBatch } from "../graph/batch.mjs";

const data = new TextEncoder().encode("fixture drawing");
const file = { label: "shared", format: "text", kind: "file", sources: [], hash: digest(data), size: data.length };
const object = descriptor(file);
const name = { name: "u-" + "d".repeat(64) + "/drawing", version: "3" };
const binding = { version: "3.0.0", target: object, via: "version", seq: 5 };
const policy = "public", scope = "anonymous-v1";
const ref = { ref: object };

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
  throw Error("unknown phase");
}

export const expectations = {
  cold: [["relay", "home"], "ok", "home", "fixture drawing", "version", 5],
  disconnected: [[], "fixture drawing", "kept", "not-held", "not-held"],
  repair: [["lost", "peer"], "not-held", "ok", "peer", "fixture drawing"],
  retract: [["home"], "retracted", "not-held"],
};
