// Trusted host orchestration over #32484 batches. An upstream is a
// configured transport, never a resolver supplied by the guest.
import { graphGetValue, loadBatch, recordGraphGet } from "./batch.mjs";
import { natural, requireRead as check } from "./read-pull.mjs";
import { descriptor, digest } from "./pack.mjs";
import { createGraphReader, MAX_ANSWER, validGraphRequest } from "../player/graph-read.mjs";

const token = s => typeof s === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(s);
const denied = "denied-by-classification";
const stop = status => ({ status });
const terminal = new Set(["retracted", "authoritative-missing"]);

async function bounded(parent, ms, job) {
  const lease = new AbortController();
  const signal = parent ? AbortSignal.any([parent, lease.signal]) : lease.signal;
  signal.throwIfAborted();
  const timer = setTimeout(() => lease.abort(), ms);
  let abort;
  try {
    const timeout = new Promise((_, reject) => {
      abort = () => reject(Error("unavailable"));
      signal.addEventListener("abort", abort, { once: true });
    });
    return await Promise.race([timeout, job(signal)]);
  } finally {
    clearTimeout(timer);
    signal.removeEventListener("abort", abort);
    lease.abort();
  }
}

export function orderedKey(scope, policy, id) {
  check(token(scope) && token(policy) && typeof id === "string", "configuration");
  return JSON.stringify(["id.ordered/v1", scope, policy, id]);
}

// Use the same adapter when extracting eligible pack entries. Opaque string
// keys also work with IndexedDB, KV and durable object storage. A global
// content hash must not become a lookup into another account's private cache.
export function orderedCache(cache, scope, policy) {
  check(token(scope) && token(policy) && typeof cache?.get === "function" &&
    typeof cache.set === "function", "configuration");
  const partition = id => orderedKey(scope, policy, id);
  return {
    get: id => cache.get(partition(id)),
    set: (id, value) => cache.set(partition(id), value),
  };
}

// cache is the backing store. The scope includes its
// server and eligibility epoch. Only the host can change the current epoch.
// verify independently checks named bindings, continued offline eligibility
// and negative evidence. An ordinary peer or HTTP 404 cannot attest absence.
export function orderedReads({
  node, scope, policy, current, cache, verify, authorize, authority, canForward,
  held, upstreams = [], maxHops = 4, timeoutMs = 4000, hopMs = 1200, allowStale = false,
}) {
  check([node, scope, policy].every(token) && [current, verify, authorize, authority, canForward]
    .every(fn => typeof fn === "function") && typeof allowStale === "boolean", "configuration");
  const store = orderedCache(cache, scope, policy);
  check(natural(maxHops) && maxHops <= 16 && natural(timeoutMs) && timeoutMs > 0 && timeoutMs <= 30000 &&
    natural(hopMs) && hopMs > 0 && Array.isArray(upstreams) && upstreams.length <= 16, "budget");
  const peers = upstreams.map(({ id, send, forward = false }) => {
    check(token(id) && typeof forward === "boolean" && typeof send === "function", "upstream");
    return { id, send, forward };
  });
  const open = new Map(), memory = new Map();
  const retained = held === undefined ? undefined : bootMembers.get(held);
  check(held === undefined || retained, "configuration");
  function remember(index, answer) {
    if (answer.status !== "ok") return;
    memory.set(index, { ...structuredClone(answer), from: "local" });
    if (memory.size > 128) memory.delete(memory.keys().next().value);
  }
  const key = args => JSON.stringify([args.ref, args.name, args.version]);
  const eligible = (row, signal) => !signal?.aborted && current(scope) === true &&
    authorize(structuredClone(row)) === true;
  const inspect = async (row, peer, signal, cached) => {
    if (!eligible(row, signal)) return false;
    if (!row.args.name && row.status === "ok") return true;
    const valid = await verify(structuredClone(row), peer, { cached, signal });
    return valid === true && eligible(row, signal);
  };
  async function search(args, visited, left, signal) {
    const item = { id: "get", priority: "boot", args };
    const index = key(args);
    const budget = { effects: 1, outputBytes: MAX_ANSWER, maxObjectBytes: MAX_ANSWER,
      inFlightBytes: MAX_ANSWER, bandwidthBytes: MAX_ANSWER + 16384 };
    const permitted = row => eligible(row, signal);
    if (!permitted(item)) return stop(denied);
    const common = { policy, items: [item], budget, authorize: permitted };
    async function deliver(row, from, evidence, stale = false) {
      const value = await graphGetValue(row);
      if (!permitted(row)) return stop(denied);
      if (stale) value.via = "kept";
      return { status: "ok", value, from, stale, evidence: structuredClone(evidence) };
    }
    async function local() {
      if (!permitted(item)) return stop(denied);
      try {
        const entry = structuredClone(await store.get(index));
        if (!entry && args.ref) {
          // Pack extraction already stores the hash and optional descriptor.
          // No name or authority can be inferred from these bytes.
          const objects = { get: async id => {
            if (!permitted({ ...item, args: { ref: id } })) return undefined;
            const value = await store.get(id);
            // The scalar reader rejects oversized bytes before hashing or
            // encoding. Do not clone a stream-sized object just to refuse it.
            return value instanceof Uint8Array && value.length > MAX_ANSWER ? value : structuredClone(value);
          }, delete() {} };
          const value = await createGraphReader({ digest, descriptor, objects, upstreams: [] })(args);
          if (!permitted(item) || !permitted({ ...item, args: { ref: value.ref } })) return stop(denied);
          return { status: "ok", from: "local", stale: false, value, evidence: { ...item, hash: value.ref } };
        }
        if (!entry || entry.scope !== scope || entry.policy !== policy ||
            key(entry.journal.args) !== index || !token(entry.from) ||
            !await inspect(entry.journal, entry.from, signal, true)) return null;
        // The same verifier and pinned descriptor used during receipt
        // recheck content after reopening a local store or an extracted pack.
        const result = await loadBatch({ ...common, signal, replay: [entry.journal], store });
        const [row] = result.items;
        if (row.status !== "ok") return null;
        return deliver(row, "local", entry.journal, Boolean(args.name));
      } catch (error) {
        signal.throwIfAborted();
        if (error?.code === "result_too_large") return stop("result_too_large");
        return null;
      }
    }
    if (args.ref) {
      // A retained media object stays under its boot lease. Never revive
      // withdrawn material through a cache or a new transport.
      const member = retained?.get(args.ref);
      if (member) {
        if (!permitted({ ...item, object: member.object, hash: member.hash })) return stop(denied);
        try {
          const { file, bytes } = await member.read(member.object);
          if (!permitted(item)) return stop(denied);
          check(file.hash === member.hash && bytes instanceof Uint8Array &&
            bytes.length === file.size && file.size <= MAX_ANSWER, "bad_content");
          const result = { status: "ok", object: member.object, file };
          const value = await graphGetValue({ ...result, bytes: bytes.slice(), hash: file.hash, size: file.size });
          const evidence = await recordGraphGet({ item, policy, result, value });
          if (!permitted(evidence)) return stop(denied);
          return { status: "ok", value, from: "boot", stale: false, evidence };
        } catch {
          signal.throwIfAborted();
          return stop(permitted(item) ? "unavailable" : denied);
        }
      }
      const saved = memory.get(index);
      if (saved) {
        if (permitted(saved.evidence)) return structuredClone(saved);
        memory.delete(index);
        return stop(denied);
      }
      const hit = await local();
      if (hit) return hit;
    }
    const seen = new Set([...visited, node]);
    let unavailable = false;
    for (const { id, send, forward } of peers) {
      if (seen.has(id) || !left) continue;
      if (!permitted(item)) return stop(denied);
      if (canForward(id, structuredClone(args)) !== true) continue;
      seen.add(id);
      left--;
      // A recursive call spends the rest of this path. Never issue the
      // same remaining allowance to another branch of the search.
      const delegated = forward ? left : 0;
      left -= delegated;
      try {
        const result = await bounded(signal, hopMs, async hop => {
          // Stage privately until both identity and the authority decision
          // have been checked. No untrusted binding enters the reusable store.
          const stage = new Map();
          const { items: [row], journal: [journal] } = await loadBatch({ ...common,
            store: stage, signal: hop, send: (body, s) => send(body, s,
              { visited: [...seen].filter(x => x !== id), left: delegated }) });
          if (!permitted(row)) return stop(denied);
          if (row.status === "not-held") return stop("not-held");
          if (row.status === denied && authority(structuredClone(args)) !== id) return stop("not-held");
          if (terminal.has(row.status) && authority(structuredClone(args)) !== id) return stop("not-held");
          if (!await inspect(journal, id, hop, false)) return stop("not-held");
          hop.throwIfAborted();
          return { row, journal, stage, status: row.status };
        });
        if (result.status === denied) {
          // An authoritative denial must not leave a last-known alias behind.
          memory.delete(index);
          try { await store.set(index, null); } catch { /* eligibility is rechecked on read */ }
          return stop(denied);
        }
        if (result.status === "not-held") continue;
        const { row, journal, stage } = result;
        if (!permitted(row)) return stop(denied);
        if (terminal.has(row.status)) {
          // Invalidate even if a lower-priority peer still has old bytes.
          memory.delete(index);
          try { await store.set(index, null); } catch { /* verify rechecks cached authority */ }
          return permitted(row) ? stop(row.status) : stop(denied);
        }
        const entry = { from: id, scope, policy, journal };
        try {
          for (const [ref, value] of stage) {
            if (!permitted(row)) return stop(denied);
            await store.set(ref, value);
          }
          if (!permitted(row)) return stop(denied);
          await store.set(index, entry);
        } catch { signal.throwIfAborted(); }
        if (!permitted(row)) return stop(denied);
        const answer = await deliver(row, id, journal);
        if (args.ref) remember(index, answer);
        return answer;
      } catch {
        signal.throwIfAborted();
        unavailable = true;
      }
    }
    if (args.name && allowStale) {
      const hit = await local();
      if (hit) return hit;
    }
    return stop(unavailable ? "unavailable" : "not-held");
  }
  return async function read(input, { visited = [], left = maxHops } = {}) {
    check(validGraphRequest(input) && Array.isArray(visited) && visited.length <= 16 &&
      visited.every(token) && natural(left) && left <= 16, "bad_args");
    if (visited.includes(node)) return stop("not-held");
    const args = structuredClone(input);
    const id = JSON.stringify([key(args), visited, left]);
    if (!open.has(id)) {
      if (open.size >= 16) return stop("unavailable");
      const request = bounded(null, timeoutMs, signal =>
        search(args, [...visited], Math.min(left, maxHops, 16 - visited.length), signal));
      open.set(id, request.catch(() => stop("unavailable")).finally(() => open.delete(id)));
    }
    const result = await open.get(id);
    return current(scope) === true && authorize({ args }) === true &&
      (!result.evidence || authorize(structuredClone(result.evidence)) === true) ?
      structuredClone(result) : stop(denied);
  };
}
// Wire the same batch exchange to an explicit host-approved direct peer.
// The guest never specifies a destination. Identity and visibility checks
// still run in orderedReads and the peer's own resolver.
export function orderedHttp({ id, endpoint, forward = false, transport = fetch }) {
  const url = new URL(endpoint);
  check((url.protocol === "https:" || (url.protocol === "http:" &&
    ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname))) &&
    !url.username && !url.password && !url.hash && !url.search && token(id) &&
    typeof forward === "boolean" && typeof transport === "function", "upstream");
  return { id, forward, async send(batch, signal, path) {
    const reply = await transport(url.href, {
      method: "POST", headers: { "Content-Type": "application/json", Accept: "application/octet-stream" },
      credentials: "omit", redirect: "manual", referrerPolicy: "no-referrer", cache: "no-store",
      signal, body: JSON.stringify({ batch, path }),
    });
    if (reply.status !== 200 || reply.redirected || (reply.url && reply.url !== url.href)) {
      void reply.body?.cancel().catch(() => {});
      throw Error("peer unavailable");
    }
    return reply;
  } };
}

// The launch host selects the exact demo and artifact descriptors from
// its verified plan. The boot reader independently rechecks membership,
// account, policy and bytes on every read. No copy enters a second store.
const bootMembers = new WeakMap();
export function retainedMedia(delivery, rows) {
  check(typeof delivery?.read === "function" && Array.isArray(rows) &&
    rows.length > 0 && rows.length <= 1000, "configuration");
  const members = new Map();
  for (const { object, file } of rows) {
    check(file?.kind === "file" && descriptor(file) === object, "configuration");
    const member = { object, hash: file.hash, read: delivery.read.bind(delivery) };
    members.set(object, member);
    if (!members.has(file.hash)) members.set(file.hash, member);
  }
  const handle = Object.freeze({});
  bootMembers.set(handle, members);
  return handle;
}
