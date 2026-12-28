// Optional private server for the scalar orderedHttp adapter. Authentication,
// classification and the upstream directory all belong to the host.
import { serveBatch } from "../graph/batch.mjs";
import { MAX_ANSWER } from "../player/graph-read.mjs";
import { readBoundedJson } from "./bounded-body.mjs";

const token = text => typeof text === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(text);
const count = n => Number.isSafeInteger(n) && n >= 0 && n <= 16;
const refused = () => new Response(null, { status: 403, headers: { "cache-control": "private, no-store" } });

export function orderedPeer({ node, policy, session, authorize, resolve, source, maxHops = 0 }) {
  if (!token(node) || !token(policy) || !count(maxHops) ||
      ![session, authorize, resolve, source].every(fn => typeof fn === "function"))
    throw Error("ordered peer configuration");
  return async request => {
    try {
      const url = new URL(request.url);
      if (url.protocol !== "https:" || url.search || request.method !== "POST" ||
          request.headers.get("content-type") !== "application/json" ||
          request.headers.has("origin") || request.headers.has("cookie")) return refused();
      const signal = AbortSignal.any([request.signal, AbortSignal.timeout(4000)]);
      const reader = await session(request, signal);
      const current = () => !signal.aborted && reader.current() === true;
      if (!token(reader?.node) || !current()) return refused();
      const { batch, path } = await readBoundedJson(request, 8192);
      const { visited, left } = path;
      if (!Array.isArray(visited) || !count(left) || visited.length + left > 16 ||
          !visited.every(token) || !visited.includes(reader.node) || visited.includes(node) ||
          new Set(visited).size !== visited.length || batch.policy !== policy || batch.delta !== false ||
          batch.summary !== undefined || batch.items?.length !== 1 || !current()) return refused();
      const route = Object.freeze({ visited: Object.freeze([...visited]), left: Math.min(left, maxHops) });
      const response = await serveBatch(batch, {
        policy, signal,
        budget: { effects: 1, maxObjectBytes: MAX_ANSWER, inFlightBytes: MAX_ANSWER,
          bandwidthBytes: MAX_ANSWER + 16384, outputBytes: MAX_ANSWER },
        authorize: row => current() && authorize(reader, row) === true,
        resolve(args, stop) {
          if (!current()) throw Error("unavailable");
          return resolve(reader, args, route, stop);
        },
        source(row, stop) {
          if (!current()) throw Error("unavailable");
          return source(reader, row, stop);
        },
      });
      if (current()) return response;
      await response.body?.cancel();
      return refused();
    } catch { return refused(); }
  };
}
