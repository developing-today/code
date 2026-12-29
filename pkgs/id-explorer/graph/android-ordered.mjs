// The app-private WebView origin has durable IndexedDB. Only public
// immutable content is available to offline first-party player effects.
// Account objects and mutable authority never share this reader.
import { browserObjects, MAX_ANSWER, validGraphRequest } from "../player/graph-read.mjs";
import { publicOrderedCache } from "./ordered-cache.mjs";
import { MAX_PACK } from "./pack.mjs";
import { orderedReads } from "./ordered-reads.mjs";

const scope = "anonymous-v1", policy = "public";
function installed() {
  return globalThis === globalThis.top && location.origin === "https://appassets.androidplatform.net" &&
    location.pathname === "/try/player/" && new URL(location.href).searchParams.get("offline") === "1";
}

export function androidObjects({ bytes = MAX_PACK } = {}) {
  if (!installed()) throw Error("offline-player-required");
  const options = { store: browserObjects(), scope, bytes };
  const cache = publicOrderedCache({ ...options, current: installed });
  return Object.freeze({
    ...cache,
    // Host-only operation. Once the installed player loses the foreground,
    // returning to it cannot resume a partially authorized import.
    async importPack(input, selection) {
      if (!installed()) throw Error("offline-player-required");
      const page = location.href;
      let active = true;
      const retire = () => { active = false; };
      const current = () => active && installed() && location.href === page &&
        document.visibilityState === "visible" && document.hasFocus();
      if (!current()) throw Error("foreground-player-required");
      document.addEventListener("visibilitychange", retire);
      globalThis.addEventListener("blur", retire);
      globalThis.addEventListener("pagehide", retire);
      try {
        return await publicOrderedCache({ ...options, current }).importPack(input, selection);
      } finally {
        document.removeEventListener("visibilitychange", retire);
        globalThis.removeEventListener("blur", retire);
        globalThis.removeEventListener("pagehide", retire);
      }
    },
    async get(key) {
      const value = await cache.get(key);
      // A full pack may hold media larger than a single scalar effect.
      if (!installed() || (value instanceof Uint8Array && value.length > MAX_ANSWER)) return undefined;
      return value;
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
