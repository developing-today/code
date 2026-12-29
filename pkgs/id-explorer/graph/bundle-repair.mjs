// Private receiver for a signed #32487 container over #32491 partial sync.
// No whole-object request, assembly cache or alternate extraction path.
import { extractBundle } from "./bundle.mjs";
import { storeChunkedObject } from "./chunks.mjs";
import { PARTIAL_DISCREPANCY, partialStore, syncPartial } from "./partial.mjs";
import { graphId, natural, requireRead as check } from "./read-pull.mjs";

const workspaces = new WeakMap();
const installations = new WeakMap();
const maxWireBytes = 40 << 20; // #32487 outer wire limit, independent of decoded member sizes

// Only a dedicated transfer workspace may be cleared. The host can stage
// an existing #32483 tree here and resume an interrupted pull in this scope.
export function createBundleScratch(scope) {
  check(scope === undefined || typeof scope === "string" && /^[a-zA-Z0-9._:/-]{1,160}$/.test(scope),
    "forbidden");
  const scratch = new Map();
  workspaces.set(scratch, { scope, busy: false });
  return scratch;
}

/**
 * tree is the pinned #32483 descriptor of the canonical container bytes.
 * hash and receipt refer to the original signed bundle, independently of
 * the transport. The host provides a scoped member store and both grants.
 */
export async function repairBundle({
  tree, hash, receipt, trust, scope, authorizeTransfer, authorize, store, report, signal,
  scratch, held, pull, budget, decodeBrotli,
}) {
  const resumable = scratch !== undefined;
  if (!resumable) scratch = createBundleScratch(scope);
  const owner = workspaces.get(scratch);
  check(owner && owner.scope === scope && !owner.busy && scratch !== store &&
    !workspaces.has(store) && typeof store?.get === "function" && typeof store.set === "function", "store");
  check(graphId(hash) && graphId(tree?.id) && typeof report === "function", "descriptor");
  const object = tree.id;
  // Separate workspaces for the same target must not race the durable
  // discrepancy marker or the final install in a shared scoped store.
  if (!installations.has(store)) installations.set(store, new Set());
  const active = installations.get(store);
  check(!active.has(object), "busy");
  active.add(object);
  owner.detach?.();
  owner.detach = undefined;
  owner.busy = true;
  let interrupted = false;
  try {
    const limits = { ...budget };
    const maxObjectBytes = limits.wireBytes ?? maxWireBytes;
    check(natural(maxObjectBytes) && maxObjectBytes <= maxWireBytes, "budget");
    check(typeof authorizeTransfer === "function" && typeof authorize === "function", "forbidden");
    const file = structuredClone(tree.file);
    const proof = structuredClone(receipt), signer = { ...trust };
    check(proof?.record?.hash === hash && signer.key, "receipt");
    const target = Object.freeze({ object, hash });
    async function permitted() {
      signal?.throwIfAborted();
      let decision;
      try { decision = await authorizeTransfer(target, scope, signal); }
      catch { decision = false; }
      signal?.throwIfAborted();
      return decision === true;
    }
    check(await permitted(), "forbidden");

    // An old or damaged container is only a source of candidate chunks.
    // Its hash, header and signature never select what will be installed.
    if (held !== undefined) {
      check(held instanceof Uint8Array && held.length <= maxObjectBytes, "budget");
      await storeChunkedObject([new Uint8Array(held)], partialStore(scratch), { maxBytes: maxObjectBytes, signal });
    }

    // Keep the no-retry marker across transfer disposal. All other keys,
    // including the completed body and its transport descriptor, are local
    // to this scratch space. They must never become graph member reads.
    const storage = key => key.startsWith(PARTIAL_DISCREPANCY) ? store : scratch;
    const transfer = {
      get: key => storage(key).get(key),
      set: (key, value) => storage(key).set(key, value),
    };
    let synced;
    try {
      synced = await syncPartial({ object, file, expectedHash: hash, store: transfer,
        maxObjectBytes, bandwidthBytes: limits.bandwidthBytes, signal, report, pull, authorize: permitted });
    } catch (error) {
      interrupted = resumable && error?.code === "interrupted" && !signal?.aborted && await permitted();
      throw error;
    }
    check(await permitted(), "forbidden");
    const extracted = await extractBundle({
      bytes: synced.bytes, hash, receipt: proof, trust: signer, scope, signal, budget: limits, decodeBrotli,
      authorize: async row => await permitted() && authorize(row, scope),
      store: { async set(key, value) {
        check(await permitted(), "forbidden");
        await store.set(key, value);
      } },
    });
    check(await permitted(), "forbidden");
    return { ...extracted, metering: synced.metering };
  } finally {
    if (!interrupted || signal?.aborted) scratch.clear();
    else if (signal) {
      // A paused transfer still belongs to the original viewer. A later
      // sign-out must invalidate these bytes even before a resume attempt.
      const discard = () => scratch.clear();
      signal.addEventListener("abort", discard, { once: true });
      owner.detach = () => signal.removeEventListener("abort", discard);
    }
    active.delete(object);
    owner.busy = false;
  }
}
