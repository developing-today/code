// The app-private WebView origin has durable IndexedDB. Only public
// immutable content is available to offline first-party player effects.
// Account objects and mutable authority never share this reader.
import { browserObjects, MAX_ANSWER, validGraphRequest } from "../player/graph-read.mjs";
import { orderedReads } from "./ordered-reads.mjs";

const scope = "anonymous-v1", policy = "public";
function installed() {
  return globalThis === globalThis.top && location.origin === "https://appassets.androidplatform.net" &&
    location.pathname === "/try/player/" && new URL(location.href).searchParams.get("offline") === "1";
}

export function androidObjects() {
  if (!installed()) throw Error("offline-player-required");
  const store = browserObjects();
  // Match the partition produced by orderedCache. A different account,
  // policy or epoch cannot publish into the shared anonymous namespace.
  function admitted(key) {
    if (!installed() || typeof key !== "string" || key.length > 8192) return false;
    try {
      const parts = JSON.parse(key);
      return Array.isArray(parts) && parts.length === 4 && parts[0] === "id.ordered/v1" &&
        parts[1] === scope && parts[2] === policy && typeof parts[3] === "string";
    } catch { return false; }
  }
  return Object.freeze({
    async get(key) {
      if (!admitted(key)) return undefined;
      const value = await store.get(key);
      // A full pack may hold media larger than a single scalar effect.
      if (!admitted(key) || (value instanceof Uint8Array && value.length > MAX_ANSWER)) return undefined;
      return value;
    },
    async set(key, value) {
      if (!admitted(key)) throw Error("outside-public-cache");
      return value === null ? store.delete(key) : store.set(key, value);
    },
  });
}

export function androidGraphReader() {
  const cache = androidObjects();
  const read = orderedReads({
    node: "android", scope, policy, cache, upstreams: [],
    current: epoch => epoch === scope && installed(),
    authorize: row => validGraphRequest(row.args) && Object.hasOwn(row.args, "ref"),
    authority: () => null, verify: () => false, canForward: () => false,
  });
  return async args => {
    const result = await read(args);
    if (result.status === "ok") return result.value;
    // An offline cache miss is never an authoritative name or object denial.
    throw Object.assign(Error("Graph answer unavailable offline"), { code: "unavailable" });
  };
}
