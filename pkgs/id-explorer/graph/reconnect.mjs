// Internal, account-scoped reconnect. Only immutable graph IDs and confirmed
// heads enter the checkpoint. The host owns the private stores and transport.
import { measuredPull, reconnectStage } from "./reconnect-trace.mjs";
import { loadBatch, serveBatch } from "./batch.mjs";
import { readChunkedObject } from "./chunks.mjs";
import { descriptor, digest } from "./pack.mjs";
import { partialStore, syncPartial } from "./partial.mjs";
import { createPullSource, graphId, natural, requireRead as check } from "./read-pull.mjs";

const token = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const utf8 = new TextEncoder(), decoder = new TextDecoder("utf-8", { fatal: true });
const maxFiles = 32;
const batchBudget = { effects: maxFiles, maxObjectBytes: 4096, outputBytes: maxFiles * 4096,
  inFlightBytes: maxFiles * 4096, bandwidthBytes: 1 << 20 };

// The same SQLite interface as the private progress service. One atomic
// statement fences each transition, including two drains racing after a crash.
export function reconnectCheckpoints(sql) {
  sql.exec("CREATE TABLE IF NOT EXISTS graph_reconnect (key TEXT PRIMARY KEY, revision INTEGER NOT NULL, body TEXT NOT NULL)");
  // The same atomic checkpoint update advances this partial index.
  // Previously queued work participates without a second outbox write.
  const waiting = `json_extract(body, '$.blocked') IS NOT 1 AND
    (json_array_length(body,'$.heads') < json_array_length(body,'$.outgoing')
    OR json_extract(body,'$.received') < json_array_length(body,'$.incoming'))`;
  sql.exec(`CREATE INDEX IF NOT EXISTS graph_reconnect_pending
    ON graph_reconnect (json_extract(body,'$.owner'),json_extract(body,'$.policy')) WHERE ${waiting}`);
  return {
    pending(owner, policy, after) {
      check(token(owner) && token(policy) && natural(after), "scope");
      return sql.exec(`SELECT rowid AS sequence, json_extract(body,'$.job') AS job
        FROM graph_reconnect WHERE ${waiting}
        AND json_extract(body,'$.owner')=? AND json_extract(body,'$.policy')=? AND rowid>?
        ORDER BY rowid LIMIT 16`, owner, policy, after).toArray();
    },
    read(key) {
      const row = sql.exec("SELECT body FROM graph_reconnect WHERE key=?", key).toArray()[0];
      return row && JSON.parse(row.body);
    },
    compareAndSwap(key, expected, next) {
      const body = JSON.stringify(next);
      const result = expected === null
        ? sql.exec("INSERT OR IGNORE INTO graph_reconnect VALUES (?, ?, ?) RETURNING revision", key, next.revision, body)
        : sql.exec("UPDATE graph_reconnect SET revision=?, body=? WHERE key=? AND revision=? RETURNING revision",
          next.revision, body, key, expected);
      return result.toArray().length === 1;
    },
  };
}

function context(host) {
  const { owner, policy, job, account, authorize, signal, maxObjectBytes = 64 << 20 } = host;
  check([owner, policy, job].every(token) && typeof account === "function" && typeof authorize === "function" &&
    natural(maxObjectBytes) && maxObjectBytes <= 64 << 20, "scope");
  const scope = Object.freeze({ owner, policy, job });
  const key = JSON.stringify([owner, policy, job]);
  function active() {
    signal?.throwIfAborted();
    check(account() === owner, "forbidden");
  }
  async function gate(direction, object) {
    active();
    check(await authorize({ ...scope, direction, object }, signal) === true, "forbidden");
    active();
    return true;
  }
  function scopedStore(direction, object) {
    const io = async (op, ...args) => {
      await gate(direction, object);
      const value = await host.store[op](...args);
      await gate(direction, object);
      return value;
    };
    return { get: key => io("get", key), set: (key, value) => io("set", key, value) };
  }
  async function save(state, previous) {
    await gate("checkpoint");
    check(await host.checkpoints.compareAndSwap(key, previous, structuredClone(state)) === true, "conflict");
    active();
  }
  return { scope, key, maxObjectBytes, signal, active, gate, scopedStore, save };
}

function sameScope(scope, other) {
  return scope.owner === other?.owner && scope.policy === other.policy && scope.job === other.job;
}

function pinned(object, file, limit) {
  check(graphId(object) && file?.kind === "file" && file.format === "bytes" &&
    file.label === "id.chunked/v1" && file.size <= limit && descriptor(file) === object &&
    file.sources.length === 1 && file.sources[0].startsWith("id:chunks/v1/") &&
    graphId(file.sources[0].slice("id:chunks/v1/".length)), "descriptor");
}

function plan(ctx, outgoing, incoming) {
  check(Array.isArray(outgoing) && Array.isArray(incoming) &&
    outgoing.length + incoming.length <= maxFiles && outgoing.length + incoming.length > 0 &&
    incoming.every(graphId), "plan");
  const uploads = outgoing.map(({ object, file, base }) => {
    pinned(object, file, ctx.maxObjectBytes);
    check(base === null || graphId(base), "base");
    return { object, file: structuredClone(file), base };
  });
  return { outgoing: uploads, incoming: [...new Set(incoming)] };
}

// Enqueue offline from already durably staged #32483 trees. A caller must
// retain the source until acknowledgement and use a fresh job for new edits.
export async function queueReconnect(host, { outgoing = [], incoming = [] }) {
  const ctx = context(host);
  const state = { ...ctx.scope, ...plan(ctx, outgoing, incoming), revision: 0, heads: [], received: 0 };
  await ctx.gate("checkpoint");
  for (const { object, file } of state.outgoing) {
    const store = partialStore(ctx.scopedStore("upload", object));
    for await (const _ of readChunkedObject(store, object, file, {
      maxBytes: ctx.maxObjectBytes, signal: ctx.signal,
    })) { /* Verify the entire staged upload before persisting its intent. */ }
  }
  for (const object of state.incoming) await ctx.gate("download", object);
  await ctx.save(state, null);
}

const operation = ({ owner, policy, job, index, object, base }) =>
  digest(utf8.encode(JSON.stringify([owner, policy, job, index, object, base])));

// Reverse the same authenticated fragment transfer. The receiver's durable
// verified chunks are the upload cursor, including across a lost response.
export async function receiveUpload(host, request, pull) {
  const ctx = context(host);
  check(sameScope(ctx.scope, request) && natural(request.index) && request.index < maxFiles, "scope");
  const { object, file, base } = plan(ctx, [request], []).outgoing[0];
  const command = { ...ctx.scope, index: request.index, object, base };
  const id = operation(command);
  const allow = key => ctx.gate("upload", key);
  await allow(object);
  const result = await syncPartial({
    object, file, store: ctx.scopedStore("upload", object), authorize: allow, pull,
    maxObjectBytes: ctx.maxObjectBytes, signal: ctx.signal, report: host.report,
  });
  await allow(object);
  const receipt = await host.commit({ ...command, id, bytes: result.bytes }, ctx.signal);
  await allow(object);
  // Never overwrite progress on a conflicting current head. Preserve
  // the existing refusal code and let the scheduler surface that this
  // job needs resolution, without exposing the other device's head.
  if (receipt?.ok === false && graphId(receipt.head) && receipt.head !== base &&
      receipt.history?.[0]?.id === receipt.head)
    throw Object.assign(Error("Unresolved reconnect progress"), { code: "acknowledgement", unresolved: true });
  check(receipt?.ok === true && graphId(receipt.head) &&
    receipt.history?.[0]?.id === receipt.head, "acknowledgement");
  return { ok: true, id, head: receipt.head };
}

async function upload(ctx, host, row, index, counters) {
  const { object, file } = row;
  const request = { ...ctx.scope, index, ...row };
  let live = true;
  const store = partialStore(ctx.scopedStore("upload", object));
  const pull = createPullSource({
    maxObjectBytes: ctx.maxObjectBytes, lookup: () => ({ file, store }),
    authorize: async key => key === object && live && await ctx.gate("upload", object) && live,
  });
  await ctx.gate("upload", object);
  let receipt;
  try { receipt = await host.upload(structuredClone(request), measuredPull(pull, counters), ctx.signal); }
  finally { live = false; }
  await ctx.gate("upload", object);
  check(receipt?.ok === true && receipt.id === operation(request) && graphId(receipt.head), "acknowledgement");
  return receipt.head;
}

// The batch carries canonical file descriptor bytes by their *payload*
// hash (the exact graph object ID). Large payloads only travel via diff.
export async function serveReconnectBatch(host, body) {
  const ctx = context(host);
  check(sameScope(ctx.scope, body.scope), "scope");
  const rows = new Map();
  return serveBatch(body, {
    policy: ctx.scope.policy, signal: ctx.signal, budget: batchBudget,
    authorize: row => graphId(row.args.ref) && ctx.gate("download", row.args.ref),
    async resolve({ ref }) {
      await ctx.gate("download", ref);
      const target = await host.describe(ref, ctx.signal);
      await ctx.gate("download", ref);
      pinned(ref, target, ctx.maxObjectBytes);
      const bytes = utf8.encode(JSON.stringify(target, Object.keys(target).sort()));
      check(digest(bytes) === ref, "descriptor");
      rows.set(ref, bytes);
      const file = { kind: "file", label: "descriptor", format: "json", hash: ref, size: bytes.length, sources: [] };
      return { status: "ok", object: descriptor(file), file };
    },
    source: row => rows.get(row.hash),
  });
}

async function descriptions(ctx, host, targets, counters) {
  for (const object of targets) await ctx.gate("download", object);
  const batch = await loadBatch({
    items: targets.map((ref, i) => ({ id: "item-" + i, priority: "boot", args: { ref } })),
    policy: ctx.scope.policy, budget: batchBudget, signal: ctx.signal, store: new Map(),
    authorize: row => ctx.gate("download", row.args.ref),
    get networkMeter() { return host.networkMeter; },
    send: async (body, signal) => {
      for (const { args } of body.items) await ctx.gate("download", args.ref);
      return host.send({ ...body, scope: ctx.scope }, signal);
    },
  });
  if (counters) {
    const { requests, bandwidthBytes, cacheHits, cacheBytes } = batch.metering;
    Object.assign(counters, { requests, transferredBytes: bandwidthBytes, cacheHits, cacheBytes });
  }
  return batch.items.map((row, i) => {
    check(row.status === "ok" && row.hash === targets[i], "catchup");
    const file = JSON.parse(decoder.decode(row.bytes));
    pinned(targets[i], file, ctx.maxObjectBytes);
    return file;
  });
}

/** Drain once. A lost connection leaves the last acknowledged cursor
 * intact. Schedule another attempt only on current host authority. */
export async function drainReconnect(host) {
  const ctx = context(host);
  await ctx.gate("checkpoint");
  const state = structuredClone(await host.checkpoints.read(ctx.key));
  ctx.active();
  check(sameScope(ctx.scope, state), "scope");
  check(!state.blocked, "discrepancy");
  const { outgoing, incoming } = plan(ctx, state.outgoing, state.incoming);
  check(Array.isArray(state.heads) && state.heads.length <= outgoing.length && state.heads.every(graphId) &&
    natural(state.received) && state.received <= incoming.length &&
    state.revision === state.heads.length + state.received, "checkpoint");
  async function advance() {
    const previous = state.revision;
    state.revision++;
    await ctx.save(state, previous);
  }
  try {
    while (state.heads.length < outgoing.length) {
      const index = state.heads.length;
      state.heads.push(await reconnectStage(host, "push",
        counters => upload(ctx, host, outgoing[index], index, counters)));
      await advance();
    }
    const targets = incoming.slice(state.received);
    const files = targets.length ? await reconnectStage(host, "batch",
      counters => descriptions(ctx, host, targets, counters)) : [];
    for (const [index, object] of targets.entries()) {
      await reconnectStage(host, "pull", async counters => {
        const { metering } = await syncPartial({
          object, file: files[index], store: ctx.scopedStore("download", object),
          pull: measuredPull(host.pull, counters), authorize: id => ctx.gate("download", id),
          maxObjectBytes: ctx.maxObjectBytes, signal: ctx.signal, report: host.report,
        });
        if (counters) {
          counters.cacheHits = metering.reusedChunks;
          counters.cacheBytes = metering.reusedBytes;
        }
      });
      await ctx.gate("download", object);
      state.received++;
      await advance();
    }
  } catch (error) {
    if (error?.code === "discrepancy") {
      state.blocked = true;
      await advance();
    }
    throw error;
  }
  for (const { object } of outgoing) await ctx.gate("upload", object);
  for (const object of incoming) await ctx.gate("download", object);
  await ctx.gate("checkpoint");
  return { heads: state.heads, received: state.received };
}
