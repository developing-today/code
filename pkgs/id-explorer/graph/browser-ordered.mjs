// Trusted player host for anonymous public reads only. Guest input never
// supplies an endpoint, identity, classification or storage allowance.
import { browserObjects, createGraphReader, httpUpstream } from "../player/graph-read.mjs";
import { descriptor, digest, MAX_PACK } from "./pack.mjs";
import { publicOrderedCache } from "./ordered-cache.mjs";
import { orderedCache } from "./ordered-reads.mjs";

export function browserGraphReader({ offline = false, bytes = MAX_PACK } = {}) {
  const store = browserObjects(), scope = "anonymous-v1";
  const cache = publicOrderedCache({ store, scope, bytes });
  const shared = orderedCache(cache, scope, "public");
  const objects = {
    async get(id) {
      const value = await shared.get(id);
      // Prior versions kept anonymous scalars under their raw IDs. They
      // remain readable offline and go through the same digest checks.
      if (value !== undefined) return value;
      return store.get(id);
    },
    async set(id, value) {
      // A superseded legacy name must never reappear after eviction.
      if (id.startsWith("name:")) await store.delete(id);
      await shared.set(id, value);
    },
    async delete(id) {
      await store.delete(id);
      await shared.set(id, null);
    },
  };
  return createGraphReader({ digest, descriptor, objects, upstreams: offline ? [] : [httpUpstream()] });
}
