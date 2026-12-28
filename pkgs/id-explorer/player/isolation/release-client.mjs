// The port belongs to the trusted player, never to the guest. Its peer is
// serveRelease. Local trust roots, budgets, wallet and observer do not cross.
import { releaseQuery, resolveRelease } from "../../src/named-release.mjs";
import { requireListingRegion, showSourceListing } from "./source-listing.mjs";

const unavailable = () => Error("release-unavailable");
const pingMs = 1000, waitMs = 3000;

function connect(port, input, runtime) {
  const query = releaseQuery(input);
  const channel = crypto.randomUUID();
  const stop = new AbortController();
  const { signal } = stop;
  let seq = 0, pending, heartbeat, snapshot, deadline = Infinity, queued = 0, attached = false;
  let tail = Promise.resolve();
  function close(reason = "disconnected") {
    if (signal.aborted) return;
    clearTimeout(heartbeat);
    if (pending) {
      clearTimeout(pending.timer);
      pending.reject(unavailable());
      pending = undefined;
    }
    if (snapshot?.files instanceof Map) snapshot.files.clear();
    stop.abort(reason);
    try { port.postMessage({ op: "close" }); } catch {}
    port.close();
  }
  const disconnect = () => close();
  const live = () => {
    if (!signal.aborted && performance.now() >= deadline) close();
    return !signal.aborted;
  };
  function receive({ data }) {
    if (!live()) return;
    if (data?.closed === "revoked") return close("revoked");
    if (!pending || data?.channel !== channel || data.seq !== seq) return close();
    const { resolve, timer } = pending;
    pending = undefined;
    clearTimeout(timer);
    deadline = performance.now() + pingMs + waitMs;
    resolve(data.value);
    // No retries. Silence, a replay or loss of the authority ends this
    // binding and the existing sandbox withdraws every live worker.
    heartbeat = setTimeout(() => current().catch(disconnect), pingMs);
    heartbeat.unref?.();
  }
  function request(op) {
    if (queued >= 8) {
      close();
      return Promise.reject(unavailable());
    }
    queued++;
    const result = tail.then(() => new Promise((resolve, reject) => {
      if (!live()) return reject(unavailable());
      clearTimeout(heartbeat);
      const timeout = op === "open" ? 10_000 : waitMs;
      deadline = Math.min(deadline, performance.now() + timeout);
      pending = { resolve, reject, timer: setTimeout(disconnect, Math.max(0, deadline - performance.now())) };
      try {
        port.postMessage({ channel, seq: ++seq, op, ...(op === "open" ? { query, reader: runtime.reader } : {}) });
      } catch { close(); }
    })).finally(() => { queued--; });
    tail = result.catch(disconnect);
    return result;
  }
  async function current() {
    if (await request("current") !== true) {
      close("revoked");
      throw unavailable();
    }
    return true;
  }
  async function host() {
    snapshot = await request("open");
    if (!live() || !runtime.reader || snapshot?.reader !== runtime.reader ||
        !(snapshot.files instanceof Map) || snapshot.files.size > 67 ||
        !Number.isSafeInteger(snapshot.revision) || snapshot.revision < 0) throw unavailable();
    const { binding, source, files, revision, admission } = snapshot;
    const claim = JSON.parse(admission.record);
    const bound = projection => live() && projection.binding === binding.id &&
      projection.target === binding.signed.event.target;
    return {
      ...runtime, releaseSignal: signal, ceiling: () => snapshot.ceiling,
      resolve: () => binding, current: bound,
      // The trusted host rechecks the admission ledger on every refresh.
      // Match its pins against the separately verified signed manifest.
      servicesCurrent(target, identity, pins) {
        const expected = snapshot.services ?? [];
        return live() && target === binding.signed.event.target && Array.isArray(expected) &&
          expected.length === pins.length && pins.every((pin, i) => pin === expected[i]) &&
          (runtime.servicesCurrent === undefined || runtime.servicesCurrent(target, identity, pins) === true);
      },
      catalog: {
        publicationRevision: () => revision,
        published: (app, publisher, hash, rev) => live() && app === claim.app &&
          publisher === claim.publisher && hash === claim.buildSha256 && revision === rev,
        watchPublication() { attached = true; return disconnect; },
      },
      admission: () => admission,
      acceptListing: runtime.acceptListing &&
        (release => runtime.acceptListing(release, admission.record)),
      status: async (app, hash, abort, record) =>
        app === claim.app && hash === claim.buildSha256 && record === admission.record &&
        !abort.aborted && await current() && !abort.aborted && live() ? "active" : "revoked",
      sourceAllowed: id => live() && id === source && !!source,
      read: id => id === source && source ? request("source") : files.get(id),
      buildEvidence: id => files.get(id),
    };
  }
  port.addEventListener("message", receive, { signal });
  port.addEventListener("messageerror", disconnect, { signal });
  port.addEventListener("close", disconnect, { signal });
  for (const cancellation of [runtime.signal, runtime.releaseSignal]) {
    if (cancellation?.aborted) close();
    else cancellation?.addEventListener("abort", disconnect, { signal, once: true });
  }
  if (!signal.aborted) port.start();
  return { query, host, disconnect, attached: () => attached };
}

async function use(port, input, runtime, open) {
  let session;
  try {
    session = connect(port, input, runtime);
    const result = await open(session.query, await session.host());
    // The listing may handle an invalid packet by rendering its own error.
    // A failed mount must not leave the authenticated heartbeat running.
    if (!session.attached()) session.disconnect();
    return result;
  } catch {
    session?.disconnect();
    port.close();
    throw unavailable();
  }
}

export function openConnectedRelease(port, input, runtime) {
  return use(port, input, runtime, resolveRelease);
}

export async function showConnectedRelease(region, port, input, runtime) {
  // Do not fetch a private closure for a frame or detached listing.
  // showSourceListing repeats this guard when the handshake finishes.
  try { requireListingRegion(region); }
  catch (error) { port.close(); throw error; }
  return use(port, input, runtime, (query, host) => showSourceListing(region, query, host));
}
