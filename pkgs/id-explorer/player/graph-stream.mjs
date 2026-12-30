// One instance per admitted app run. Trusted host code owns policy,
// transport, budgets and the private effect journal. Never expose these
// objects (or unverified fragments) to a guest.
import { chunkAccumulator, CDC, readChunkedObject } from "../graph/chunks.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphId, natural, requireRead } from "../graph/read-pull.mjs";
import { MAX_ANSWER } from "./graph-read.mjs";

const token = value => typeof value === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(value);
const encoder = new TextEncoder(), decoder = new TextDecoder("utf-8", { fatal: true });
const encode = x => encoder.encode(JSON.stringify(x));
// Base reservation for one covering chunk, its verified slice and two
// frame copies. Larger metadata nodes grow the reservation before allocation.
export const READ_WINDOW = CDC.max * 2 + MAX_ANSWER * 2;
const toBase64 = data => {
  let binary = "";
  for (let i = 0; i < data.length; i += 8192) binary += String.fromCharCode(...data.subarray(i, i + 8192));
  return btoa(binary);
};

export function createGraphStreamHost({ budget, policy, authorize, pull, pageSource, verifyPage, replay }) {
  requireRead(token(policy) && token(budget?.source) && typeof authorize === "function" &&
    ["maxObjectBytes", "maxOpen", "inFlightBytes", "bandwidthBytes", "outputBytes", "effects"]
      .every(k => natural(budget[k])) && (replay === undefined || Array.isArray(replay)), "budget");
  const limits = Object.freeze({ ...budget });
  const events = [];
  const used = { source: limits.source, open: 0, inFlightBytes: 0, bandwidthBytes: 0, outputBytes: 0,
    effects: 0, pulls: 0, retries: 0, verifiedChunks: 0, dataBytes: 0, metadataBytes: 0 };
  function spend(metric, amount) {
    requireRead(natural(amount) && amount <= limits[metric] - used[metric], metric);
    used[metric] += amount;
  }
  function reserve(window) {
    requireRead(used.open < limits.maxOpen, "maxOpen");
    spend("inFlightBytes", window);
    used.open++;
    return () => { used.inFlightBytes -= window; used.open--; };
  }
  async function allowed(binding, signal) {
    signal?.throwIfAborted();
    requireRead(await authorize(binding, signal) === true, "forbidden");
    signal?.throwIfAborted();
  }

  // Reserve before I/O so overlapping pulls cannot overspend. Unknown
  // transfer after interruption costs the full reservation. Successful
  // pulls report exact entity bytes, separately from wire headers.
  async function receive(binding, signal, kind, count, send) {
    await allowed(binding, signal);
    spend("bandwidthBytes", count);
    used.pulls++;
    const frame = await send();
    const bytes = frame?.bytes;
    requireRead(bytes instanceof Uint8Array && bytes.length > 0 && bytes.length <= count && !frame.encoding);
    used.bandwidthBytes -= count - bytes.length;
    used[kind === "chunk" ? "dataBytes" : "metadataBytes"] += bytes.length;
    signal?.throwIfAborted();
    return frame;
  }
  function remoteStore(binding, signal, reserveMetadata) {
    const ask = (kind, index, offset, count) => receive(binding, signal, kind, count,
      () => pull({ kind, object: binding.object, index, offset, count }, signal));
    async function retryOnce(receiveUnit) {
      try { return await receiveUnit(); }
      catch (error) {
        signal.throwIfAborted();
        if (error.code !== "interrupted") throw error;
        // Discard all unverified fragments of this unit, never a committed prefix.
        used.retries++;
        return receiveUnit();
      }
    }
    return {
      getNode(id, limit, group) {
        const kind = group === null ? "manifest" : "group", index = group ?? 0;
        return retryOnce(async () => {
          let bytes;
          for (let offset = 0; ; offset += MAX_ANSWER) {
            const count = Math.min(MAX_ANSWER, (bytes?.length ?? limit) - offset);
            const frame = await ask(kind, index, offset, count);
            requireRead(frame.hash === id && frame.index === index && frame.offset === offset &&
              natural(frame.length) && frame.length > offset && frame.length <= limit &&
              (!bytes || frame.length === bytes.length) &&
              frame.bytes.length === Math.min(count, frame.length - offset), "metadata");
            if (!bytes) {
              requireRead(frame.length - frame.bytes.length <= limits.bandwidthBytes - used.bandwidthBytes,
                "bandwidthBytes");
              reserveMetadata(frame.length);
              bytes = new Uint8Array(frame.length);
            }
            bytes.set(frame.bytes, offset);
            // The object reader verifies the entire graph descriptor and
            // canonical encoding before using a single group or chunk ID.
            if (offset + frame.bytes.length === bytes.length) return bytes;
          }
        });
      },
      getChunk(hash, length, index) {
        return retryOnce(async () => {
          const accept = chunkAccumulator(index, hash, length);
          for (let offset = 0; offset < length; offset += MAX_ANSWER) {
            const count = Math.min(MAX_ANSWER, length - offset);
            const frame = await ask("chunk", index, offset, count);
            requireRead(frame.bytes.length === count);
            const complete = accept(frame);
            if (complete) return complete;
          }
          requireRead(false);
        });
      },
    };
  }

  // Retain only guest-visible payloads, never the rest of a covering chunk.
  // A trusted run journal binds effect order, request identity and payload
  // hash. This verifies playback integrity, not a score or publication.
  function recorded(binding, id, offset) {
    const entry = replay[events.length];
    requireRead(entry && entry.id === id && entry.offset === offset &&
      JSON.stringify(entry.binding) === JSON.stringify(binding) &&
      entry.bytes instanceof Uint8Array && entry.bytes.length <= MAX_ANSWER &&
      digest(entry.bytes) === entry.ref, "replay");
    return new Uint8Array(entry.bytes);
  }
  function record(binding, id, offset, bytes) {
    spend("outputBytes", bytes.length);
    events.push({ id, ref: digest(bytes), bytes: new Uint8Array(bytes), binding, offset });
  }

  function open({ object, file, start = 0, end = file?.size }) {
    requireRead(graphId(object) && file?.kind === "file" && descriptor(file) === object &&
      file.size <= limits.maxObjectBytes && natural(start) && natural(end) && start <= end && end <= file.size,
    "bad_args");
    const pinned = structuredClone(file);
    const binding = Object.freeze({ schema: "id.graph.range/v1", object, content: pinned.hash, start, end, policy });
    const release = reserve(READ_WINDOW);
    let extra = 0;
    function reserveMetadata(size) {
      const needed = size - MAX_ANSWER;
      if (needed <= extra) return;
      spend("inFlightBytes", needed - extra);
      extra = needed;
    }
    const controller = new AbortController(), { signal } = controller;
    const chunks = replay ? null : readChunkedObject(remoteStore(binding, signal, reserveMetadata), object, pinned,
      { start, end, maxBytes: limits.maxObjectBytes, signal });
    let pending, offset = start, busy = false, closed = false, released = false;
    function close() {
      closed = true;
      controller.abort();
      if (!busy && !released) {
        released = true;
        pending = null;
        void chunks?.return().catch(() => {});
        used.inFlightBytes -= extra;
        release();
      }
    }
    async function next(id) {
      requireRead(!closed && !busy && token(id), "bad_state");
      busy = true;
      try {
        spend("effects", 1);
        await allowed(binding, signal);
        let bytes;
        if (replay) {
          bytes = recorded(binding, id, offset);
          requireRead(bytes.length <= end - offset && (bytes.length > 0 || start === end), "replay");
        } else {
          if (!pending?.length) {
            const part = await chunks.next();
            requireRead(!part.done || start === end, "incomplete");
            if (!part.done) used.verifiedChunks++;
            pending = part.value ?? new Uint8Array(0);
          }
          bytes = pending.subarray(0, MAX_ANSWER);
          pending = pending.length === bytes.length ? null : pending.subarray(bytes.length);
          // A grant may expire during I/O or between draining frames.
          await allowed(binding, signal);
        }
        const done = offset + bytes.length === end;
        const value = { object, ref: pinned.hash, offset, size: bytes.length, done,
          encoding: "base64", data: toBase64(bytes) };
        record(binding, id, offset, bytes);
        offset += bytes.length;
        if (done) closed = true;
        return { cap: "result", id, ok: true, value };
      } catch (error) {
        closed = true;
        throw error;
      } finally {
        busy = false;
        if (closed) close();
      }
    }
    return { next, close };
  }

  // Pages project a bounded ordered list of exact graph IDs. The query
  // string is a canonical host query, not SQL or an app-selected URL.
  async function page(id, { query, limit, snapshot = null, cursor = null }, signal) {
    requireRead(token(id) && typeof query === "string" && query.length > 0 && query.length <= 512 &&
      natural(limit) && limit > 0 && limit <= 250 && (snapshot === null || graphId(snapshot)), "bad_args");
    const context = position => digest(encode({ query, limit, snapshot, policy, position }));
    requireRead(cursor === null || (token(cursor?.position) && cursor.context === context(cursor.position)), "cursor");
    const binding = Object.freeze({ schema: "id.graph.page/v1", query, limit, snapshot, policy,
      position: cursor?.position ?? null });
    const release = reserve(MAX_ANSWER);
    try {
      spend("effects", 1);
      await allowed(binding, signal);
      const bytes = replay ? recorded(binding, id, 0) :
        (await receive(binding, signal, "page", MAX_ANSWER, () => pageSource(binding, signal))).bytes;
      const page = JSON.parse(decoder.decode(bytes));
      requireRead(Array.isArray(page?.items) && page.items.length <= limit && page.items.every(graphId) &&
        (page.next === null || token(page.next)) && Object.keys(page).length === 2, "bad_page");
      // Verify every delivered ID against the retained grant projection,
      // including a replay with a previously valid receipt.
      if (verifyPage) requireRead(await verifyPage(binding, page, signal) === true, "bad_page");
      await allowed(binding, signal);
      record(binding, id, 0, bytes);
      return { cap: "result", id, ok: true, value: { items: page.items,
        cursor: page.next === null ? null : { context: context(page.next), position: page.next } } };
    } finally { release(); }
  }

  return {
    open, page,
    metering: () => ({ ...used }),
    finish() {
      requireRead(used.open === 0 && (!replay || events.length === replay.length), "incomplete");
      return events;
    },
  };
}
