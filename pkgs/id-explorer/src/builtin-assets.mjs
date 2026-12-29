// Host adapter for small, independently verified art and code. Both
// the release declaration and the player's normal grants must allow a
// read. Never fall through to the anonymous network on a cache miss.
import { descriptor, digest } from "../graph/pack.mjs";
import { graphId, natural } from "../graph/read-pull.mjs";

function check(ok) {
  if (!ok) throw Error("builtin-asset");
}

export function sharedAssets({ store, maxFetchBytes, observe, replayRef }) {
  check(typeof store?.get === "function" && typeof store.set === "function" &&
    natural(maxFetchBytes) && maxFetchBytes <= 32 << 20);
  check(replayRef === undefined || graphId(replayRef));
  const inventory = new Map();
  let release, proof, remaining = maxFetchBytes;
  function allowed(signal) {
    check(!signal?.aborted && proof?.current() && release.current());
  }
  function bind(app, retained) {
    check(!release && retained.current() && app.current());
    for (const { object } of app.builtIn.shared) {
      const file = retained.member(object);
      check(descriptor(file) === object && graphId(file.hash));
      // Identical payloads may carry several attributions. Only this
      // release's public members get a content alias.
      const entry = { object, file };
      inventory.set(object, entry);
      if (!inventory.has(file.hash)) inventory.set(file.hash, entry);
    }
    release = app;
    proof = retained;
  }
  function resolve({ app, publisher, buildSha256, object }, signal) {
    allowed(signal);
    const entry = inventory.get(object);
    if (!entry || app !== release.app || publisher !== release.publisher ||
        buildSha256 !== release.buildSha256) return null;
    return { visibility: "public", file: structuredClone(entry.file) };
  }
  async function local(ref, limit, signal) {
    allowed(signal);
    const entry = inventory.get(ref);
    check(entry && natural(limit) && entry.file.size <= limit);
    const { object, file } = entry;
    const cached = await store.get(file.hash);
    allowed(signal);
    let bytes = cached instanceof Uint8Array && cached.length === file.size ? new Uint8Array(cached) : null;
    const hit = bytes !== null && digest(bytes) === file.hash;
    if (!hit) {
      // Reserve before I/O, including across concurrent launches. Failed
      // reads spend their reservation. Replay never enters this method.
      check(remaining >= file.size);
      remaining -= file.size;
      const item = await proof.read(object);
      allowed(signal);
      check(item.bytes instanceof Uint8Array && item.bytes.length === file.size);
      bytes = new Uint8Array(item.bytes);
      check(digest(bytes) === file.hash);
      await store.set(file.hash, bytes.slice());
      allowed(signal);
    }
    try {
      await observe?.({ hit, bytes: hit ? 0 : bytes.length, reused: hit ? bytes.length : 0 });
    } catch {}
    allowed(signal);
    return bytes;
  }
  return Object.freeze({ bind, graph: Object.freeze({ policy: "builtin-assets-v1", resolve, local, replayRef }) });
}
