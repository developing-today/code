// The host side of an app's `graph.get` request. An app has no imports, so
// asking the host is its only way to reach the graph. The host finds the
// object, checks its bytes against its hash and answers once. The player
// records that answer in the run, so a replay never asks again.
//
//   { cap: "graph.get", args: { ref: "content/raw-blake3-256.<hash>" } }
//   { cap: "graph.get", args: { name: "u-<id>/art/hero", version: "1.2" } }
//
// Both answer { ref, size, encoding, data }. A graph object ID works too, but
// the answer's `ref` is always the hash of the bytes themselves. A named
// request also returns { name, version, via }, where `via` is "newest",
// "version", or "kept" when offline and the last known meaning was used.
const REF = /^content\/raw-blake3-256\.[0-9a-f]{64}$/;
// Host events are capped at 64 KiB. This leaves room for base64 and labels.
export const MAX_ANSWER = 44 * 1024;
const MAX_TEXT = 61_000;
const MAX_OPEN = 16;
const API = "/try/graph/api";
// A peer cannot assert a definitive negative by including a field in JSON.
const authoritativeMiss = Symbol("authoritative name miss");

const refusal = (error, reason) => Object.assign(new Error(reason), { code: error });

export function validGraphRequest(args) {
  if (!args || typeof args !== "object" || Array.isArray(args)) return false;
  const keys = Object.keys(args);
  if (Object.hasOwn(args, "ref")) return keys.length === 1 && typeof args.ref === "string" && REF.test(args.ref);
  return keys.every(key => key === "name" || key === "version") && typeof args.name === "string" &&
    args.name.length > 0 && (args.name.length <= 512 ||
      /^content\/raw-blake3-256\.[0-9a-f]{64}\/.{1,445}$/.test(args.name)) &&
    (args.version === undefined || (typeof args.version === "string" && /^\d{1,9}(\.\d{1,9}){0,2}$/.test(args.version)));
}

// The scalar reader and the batch host keep the same bounded projection.
// Historical offline entries may lack a sequence or a registry claim.
export function graphBinding(binding, requestedVersion) {
  const { target, version = null, via, seq, created, namespaceId, claimId } = binding;
  const id = x => typeof x === "string" && REF.test(x);
  if (!id(target) || !["newest", "version", "kept"].includes(via) ||
      !(version === null || typeof version === "string" && /^\d{1,9}(\.\d{1,9}){0,2}$/.test(version)) ||
      ![seq, created].every(n => n === undefined || Number.isSafeInteger(n) && n >= 0) ||
      ![namespaceId, claimId].every(x => x === undefined || id(x))) return null;
  if (requestedVersion !== undefined) {
    const rank = s => (s + ".0.0").split(".").slice(0, 3).map(Number).join(".");
    if (via === "newest" || version === null || rank(version) !== rank(requestedVersion)) return null;
  } else if (via === "version") return null;
  const row = { target, version, via };
  for (const [k, v] of Object.entries({ seq, created, namespaceId, claimId })) {
    if (v !== undefined) row[k] = v;
  }
  return row;
}

/** Anonymous public objects only. Never use this shared store for account or private reads. */
export function browserObjects(idb = globalThis.indexedDB) {
  let opening;
  const open = () => opening ??= new Promise((resolve, reject) => {
    const request = idb.open("id-graph-objects-v1", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("objects");
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
    request.onblocked = () => reject(new Error("Local graph store is busy"));
  }).catch(error => { opening = undefined; throw error; });
  const run = async (mode, act) => {
    const db = await open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction("objects", mode), request = act(tx.objectStore("objects"));
      tx.oncomplete = () => resolve(request.result);
      tx.onerror = tx.onabort = () => reject(tx.error);
    });
  };
  // Resolve only after the database commits. A failed keep, eviction or
  // inventory write must undo every earlier change in this transaction.
  async function transaction(job) {
    const db = await open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction("objects", "readwrite"), table = tx.objectStore("objects");
      let value, failure;
      tx.oncomplete = () => resolve(value);
      tx.onabort = () => reject(failure ?? tx.error ?? Error("aborted"));
      const wait = request => new Promise((ok, fail) => {
        request.onsuccess = () => ok(request.result);
        request.onerror = () => fail(request.error);
      });
      // Only await this transaction's own requests inside the callback.
      Promise.resolve().then(() => job({
        get: key => wait(table.get(key)),
        put: (key, data) => wait(table.put(data, key)),
        delete: key => wait(table.delete(key)),
        keys: prefix => wait(table.getAllKeys(IDBKeyRange.bound(prefix, prefix + "\uffff"))),
      })).then(result => { value = result; }, error => {
        failure = error;
        try { tx.abort(); } catch { reject(error); }
      });
    });
  }
  return {
    transaction,
    get: ref => run("readonly", store => store.get(ref)),
    set: (ref, bytes) => run("readwrite", store => store.put(bytes, ref)),
    delete: ref => run("readwrite", store => store.delete(ref)),
  };
}

// Resolver metadata is host input too. Apply a bound before JSON decoding.
async function readBytes(response, limit) {
  if (Number(response.headers.get("content-length")) > limit) {
    await response.body?.cancel();
    throw refusal("result_too_large", "This object is too large for one answer.");
  }
  const parts = [], reader = response.body.getReader();
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > limit) {
      await reader.cancel();
      throw refusal("result_too_large", "This object is too large for one answer.");
    }
    parts.push(value);
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const part of parts) { bytes.set(part, offset); offset += part.length; }
  return bytes;
}

async function readMetadata(response) {
  return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(await readBytes(response, MAX_TEXT)));
}

/** Read from an ID graph server. Another host can supply any object with the same three methods. */
export function httpUpstream(base = API, send = (...args) => fetch(...args)) {
  const ask = async (query, signal) => {
    let response;
    const url = base + "?" + new URLSearchParams(query);
    try {
      response = await send(url, {
        credentials: "omit", redirect: "error", referrerPolicy: "no-referrer", signal,
        ...(query.name ? { cache: "no-store" } : {}),
      });
    } catch { throw refusal("unavailable", "The graph cannot be reached."); }
    if (signal?.aborted) {
      void response.body?.cancel().catch(() => {});
      throw refusal("unavailable", "The graph took too long to answer.");
    }
    if (response.status === 404) {
      if (!query.name || base !== API) {
        void response.body?.cancel().catch(() => {});
        return null;
      }
      // Only the authenticated same-origin graph resolver can retire its
      // own binding. An HTTP error page or a peer miss cannot do so.
      if (globalThis.location?.protocol === "https:" &&
          response.type === "basic" && !response.redirected &&
          response.url === new URL(url, location.origin).href &&
          response.headers.get("content-type")?.split(";")[0] === "application/json") {
        const problem = await readMetadata(response).catch(() => null);
        if (problem?.error === "Unknown graph name") return authoritativeMiss;
      }
      await response.body?.cancel().catch(() => {});
      throw refusal("unavailable", "The resolver did not confirm absence.");
    }
    if (!response.ok) {
      void response.body?.cancel().catch(() => {});
      throw refusal("unavailable", "The graph could not answer.");
    }
    return response;
  };
  return {
    async object(ref, limit, signal) {
      const response = await ask({ blob: ref }, signal);
      if (!response) return null;
      return readBytes(response, limit);
    },
    async describe(id, signal) {
      const response = await ask({ id }, signal);
      return response && (await readMetadata(response)).object;
    },
    async name(name, version, signal) {
      const response = await ask({ name, ...(version === undefined ? {} : { version }) }, signal);
      return response === authoritativeMiss ? response : response && readMetadata(response);
    },
  };
}

function encode(bytes) {
  try {
    const data = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    if (new TextEncoder().encode(JSON.stringify(data)).length <= MAX_TEXT) return { encoding: "utf8", data };
  } catch { /* Not text. */ }
  let binary = "";
  for (let i = 0; i < bytes.length; i += 8192) binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
  return { encoding: "base64", data: btoa(binary) };
}

/**
 * @param {object} options
 * @param {(bytes: Uint8Array) => string} options.digest content hash of some bytes
 * @param {(object: object) => string} options.descriptor graph ID of an object's description
 * @param {{get:Function,set:Function,delete:Function}} [options.objects] local store
 * @param {{object:Function,describe:Function,name:Function}[]} options.upstreams asked in order
 * @param {number} [options.timeoutMs] total upstream allowance per joined lookup
 * @param {number} [options.hopMs] maximum duration of one upstream attempt
 */
export function createGraphReader({ digest, descriptor, objects, upstreams, timeoutMs = 4000, hopMs = 1200 }) {
  if (!Array.isArray(upstreams) || upstreams.length > 16 ||
      !Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 30000 ||
      !Number.isSafeInteger(hopMs) || hopMs < 1 || hopMs > 30000)
    throw new RangeError("Invalid graph lookup budget.");
  const peers = upstreams.slice(), open = new Map();

  // Fetch aborts both the request and its response stream. Race even a
  // custom adapter that ignores cancellation. Only the winner may write
  // to storage, and a late blob must never trigger another request.
  async function attempt(lookup, job) {
    const remaining = lookup.deadline - performance.now();
    const expired = () => refusal("unavailable", "The graph took too long to answer.");
    if (remaining <= 0) throw expired();
    const controller = new AbortController();
    let timer;
    const timeout = new Promise((_, reject) => {
      timer = setTimeout(() => {
        // A final slice consumes the lookup even if the clock rounds down.
        if (remaining <= hopMs) lookup.deadline = 0;
        reject(expired());
        controller.abort();
      }, Math.min(hopMs, Math.ceil(remaining)));
    });
    try {
      return await Promise.race([timeout, job(controller.signal)]);
    } finally {
      clearTimeout(timer);
    }
  }

  const describes = (file, ref) => {
    try { return file?.kind === "file" && typeof file.hash === "string" && REF.test(file.hash) && descriptor(file) === ref; }
    catch { return false; }
  };
  // A blocked or full local store must not stop an online app.
  const kept = async ref => {
    try { return await objects?.get(ref); } catch { return undefined; }
  };
  const keep = async (ref, value) => {
    try { await objects?.set(ref, value); } catch { /* No offline guarantee. */ }
  };
  let staleAllowed = true;
  async function forget(ref) {
    try { await objects?.delete(ref); }
    catch { staleAllowed = false; }
  }

  function scalarSize(size) {
    if (size > MAX_ANSWER) throw refusal("result_too_large", "This object is too large for one answer.");
  }

  function bound(bytes) {
    if (!(bytes instanceof Uint8Array)) throw refusal("bad_content", "Expected bytes.");
    scalarSize(bytes.length);
    return digest(bytes);
  }

  function checkSize(file, bytes) {
    if (file.size !== bytes.length) throw refusal("bad_content", "The file length does not match its description.");
  }

  async function local(ref) {
    const found = await kept(ref);
    if (found === undefined) return null;
    if (found instanceof Uint8Array && bound(found) === ref) return { ref, bytes: found };
    if (describes(found?.file, ref)) {
      scalarSize(found.file.size);
      const bytes = await kept(found.file.hash);
      if (bytes instanceof Uint8Array && bound(bytes) === found.file.hash) {
        checkSize(found.file, bytes);
        return { ref: found.file.hash, bytes };
      }
      return null;
    }
    await forget(ref);
    return null;
  }

  async function find(ref) {
    const here = await local(ref);
    if (here) return here;
    let problem = null;
    const lookup = { deadline: peers.length ? performance.now() + timeoutMs : 0 };
    for (const upstream of peers) {
      try {
        const hit = await attempt(lookup, async signal => {
          const bytes = await upstream.object(ref, MAX_ANSWER, signal);
          if (!bytes || signal.aborted) return null;
          const hash = bound(bytes);
          if (hash === ref) return { hash, bytes };
          // The blob and its matching descriptor share one hop allowance.
          const file = await upstream.describe(ref, signal);
          if (!describes(file, ref) || file.hash !== hash)
            throw refusal("bad_content", "The bytes do not match the requested hash.");
          checkSize(file, bytes);
          return { hash, bytes, file };
        });
        if (!hit) continue;
        if (hit.file) await keep(ref, { file: hit.file });
        await keep(hit.hash, hit.bytes);
        return { ref: hit.hash, bytes: hit.bytes };
      } catch (error) {
        problem = error.code ? error : refusal("bad_content", "The graph sent an invalid answer.");
      }
    }
    throw problem ?? refusal("not_found", "No known graph holds this object.");
  }

  function join(key, operation) {
    if (!open.has(key)) {
      if (open.size >= MAX_OPEN) throw refusal("failed", "Too many graph reads at once.");
      open.set(key, operation().finally(() => open.delete(key)));
    }
    return open.get(key);
  }

  async function resolve(name, version) {
    const key = "name:" + name + "@" + (version ?? "");
    let problem = null, away = peers.length === 0;
    const lookup = { deadline: peers.length ? performance.now() + timeoutMs : 0 };
    for (const upstream of peers) {
      try {
        const found = await attempt(lookup, signal => upstream.name(name, version, signal));
        if (found === authoritativeMiss) {
          await forget(key);
          return null;
        }
        if (!found) continue;
        const binding = graphBinding({ ...found, via: version === undefined ? "newest" : "version" }, version);
        if (!binding) throw refusal("bad_content", "Invalid graph name.");
        await keep(key, { binding });
        return binding;
      } catch (error) {
        // Only the resolver's private marker can confirm a name miss.
        if (error.code === "not_found") continue;
        if (error.code === "unavailable") away = true;
        problem = error.code ? error : refusal("bad_content", "The graph sent an invalid answer.");
      }
    }
    // Without a connection, keep using what this name last meant here. The
    // answer says so, because the name may have moved since.
    const last = away && staleAllowed ? (await kept(key))?.binding : null;
    if (last) {
      const binding = graphBinding({ ...last, via: "kept" }, version);
      if (binding) return binding;
    }
    throw problem ?? refusal("unavailable", "No upstream could resolve this name.");
  }

  /** Answer one validated request. Rejects with a stable `code`. */
  return async function read(args, onBinding) {
    if (!validGraphRequest(args)) throw refusal("bad_args", "Ask for one exact hash, or a name and version.");
    const { name, version, ref: requested } = args;
    const label = requested ? null : await join(JSON.stringify([name, version]), () => resolve(name, version));
    if (!requested && !label) throw refusal("not_found", "The authority has no such name.");
    const target = requested ?? label.target;
    // Named and exact requests can share the same download. Missing bytes
    // do not disprove a binding, so translate the outcome per caller.
    const { ref, bytes } = await join(target, () => find(target)).catch(error => {
      if (label && error.code === "not_found") throw refusal("unavailable", "The named object is unavailable.");
      throw error;
    });
    const answer = {
      ref, size: bytes.length, ...encode(bytes),
      ...(label ? { name, version: label.version, via: label.via } : {}),
    };
    // Give each host call its own copy, even for joined downloads. No
    // resolver metadata extends the guest ABI or the host event byte cap.
    if (label && typeof onBinding === "function") onBinding({ ...label });
    return answer;
  };
}

// The recorder also checks the complete pending request at settlement.
// Reject stale replies before invoking an update, including a reused id.
export function canDeliverGraph(permissions, request, pending, canonical) {
  if (!permissions?.includes("graph.get") || request.cap !== "graph.get") return false;
  const expected = canonical(request);
  return pending.some(r => r?.id === request.id && canonical(r) === expected);
}

// A binding belongs to the run that actually delivered the answer. Keep
// it outside id.run/v1, whose events may be exported, ranked or uploaded.
const journals = new WeakMap();

function checksum(api, runId, request, frame, binding) {
  return api.sha256HexSync(api.canonicalRunJson([runId, request, frame, binding]));
}

export function resolveGraphRead(session, call, value, binding, api) {
  const frame = call.resolve(value);
  if (!frame || !binding || session.truncated) return;
  if (!journals.has(session)) journals.set(session, []);
  journals.get(session).push({ completion: frame.seq, binding,
    sha256: checksum(api, session.runId, call.request, frame, binding) });
}

// Snapshot with exportBundle(), before the local write joins its queue.
// Truncated transcripts may have already dropped the issuing checkpoint.
export function localGraphFields(session) {
  const entries = journals.get(session);
  return entries && !session.truncated ? { graphBindings: entries.slice() } : {};
}

// Check accidental corruption and mismatched runs without consulting a
// resolver. This checksum cannot confer authority or ranking eligibility.
export function verifyLocalGraph(record, api) {
  const entries = record.graphBindings;
  if (entries === undefined) return; // Older runs contain just the guest answer.
  const invalid = () => { throw Error("The saved graph binding does not match this replay."); };
  if (record.runId !== record.header.runId || !Array.isArray(entries) || !entries.length) invalid();
  const pending = new Map();
  let index = 0;
  for (const frame of record.frames) {
    const { effect, event } = frame.payload ?? {};
    if (effect?.stream !== "graph.get") continue;
    if (effect.op === "issue") {
      pending.set(effect.id, effect.request);
      continue;
    }
    const request = pending.get(effect.id);
    pending.delete(effect.id);
    if (effect.op !== "resolve" || !request?.args?.name) continue;
    const row = entries[index++];
    if (row?.completion !== frame.seq || !row.binding ||
        row.sha256 !== checksum(api, record.runId, request, frame, row.binding) ||
        event?.value?.name !== request.args.name || event.value.version !== row.binding.version ||
        event.value.via !== row.binding.via) invalid();
  }
  if (index !== entries.length) invalid();
}
