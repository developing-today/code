// Private service boundary for a single authenticated, named release.
// The embedding host supplies both the trusted request and a dedicated port.
// No URL, store command, upload or publisher token creates one.
import { storeCatalog } from "./store.mjs";
import { hasAppAdmission, releaseNames, releaseQuery, resolveRelease } from "./named-release.mjs";
import { NamespaceDelegates } from "./namespace-delegates.mjs";
import { TakedownPolicy } from "./takedown-policy.mjs";

const sessions = new WeakMap();

// Private host revalidation for mediated actions. No session hash or
// browser credential crosses the release channel.
export async function releaseReader(service, appRelease) {
  const read = sessions.get(service);
  requireLive(read);
  return read(appRelease);
}

function requireLive(value) {
  if (!value) throw Error("release-unavailable");
}

// Never clone a full archive row or its backing buffer into the client.
// The named-release verifier validates descriptors, content and type limits.
function project(item) {
  requireLive(item?.bytes instanceof Uint8Array && item.bytes.length <= 24 << 20);
  return { file: structuredClone(item.file), bytes: new Uint8Array(item.bytes) };
}

export function serveRelease(port, request, host) {
  return connect(port, request, host, false);
}

// The publisher already admitted this exact release. Only the read-only
// release handle comes here. The broker stays with the trusted host.
export function serveAdmittedRelease(port, request, host, appRelease) {
  return connect(port, request, host, true, appRelease);
}

function connect(port, request, {
  storage, accounts, home, authority, pins, archive, policy, signal,
}, bound, appRelease) {
  const catalog = storeCatalog(storage);
  // Only the committed history reader is used. No signing authority or
  // delegation-writing trust callbacks are assigned to this connection.
  const delegates = new NamespaceDelegates(accounts.namespaces, {});
  const local = new TakedownPolicy(accounts.namespaces);
  // Optional source is separate from the approved executable. Omit a
  // withdrawn source on a new session. Prior offers remain in its guard.
  const sourceEligible = (target, hash) =>
    !local.provenance({ target, hash }).some(mark => mark.state === "suspended");
  let delivery;
  const lifetime = new AbortController();
  const live = lifetime.signal;
  let account, release, signed, proofId, timer, busy = false, channel, serial = 0;
  let ready = false;
  let remaining = 64 << 20;
  function close(reason = "disconnected") {
    if (live.aborted) return;
    clearTimeout(timer);
    lifetime.abort(reason);
    release?.disconnect();
    try { port.postMessage({ closed: reason }); } catch {}
    port.close();
  }
  function arm() {
    clearTimeout(timer);
    timer = setTimeout(() => close(), 12_000);
    timer.unref?.();
  }
  function charge(size) {
    remaining -= size;
    requireLive(remaining >= 0);
  }
  async function authenticate() {
    const session = await accounts.sessionInfo(request);
    requireLive(!live.aborted && session?.expires > Date.now());
    account ??= session;
    requireLive(session.sessionHash === account.sessionHash && session.id === account.id &&
      session.root === account.root && session.expires === account.expires);
  }
  function authorized() {
    if (!bound) return true;
    if (!release) return hasAppAdmission(appRelease);
    return appRelease.binding === release.binding && appRelease.manifest === release.manifest &&
      appRelease.namespace === release.namespace && appRelease.name === release.name &&
      hasAppAdmission(appRelease, signed.record, catalog.publicationRevision(release.app));
  }
  function permitted() {
    return !live.aborted && authorized() && account.expires > Date.now() && delivery.current() &&
      (!proofId || policy.evidenceAllowed(account.id, proofId) === true);
  }
  async function admission(artifact) {
    const packet = await archive.admission(account.id, artifact, live);
    requireLive(permitted() && typeof packet?.record === "string" && packet.record.length <= 65536 &&
      packet.signature instanceof Uint8Array && packet.signature.length === 64);
    if (!signed) signed = { record: packet.record, signature: new Uint8Array(packet.signature) };
    // Replacing or renewing an admission requires a fresh session, even
    // when the binary and variant are unchanged.
    requireLive(packet.record === signed.record &&
      signed.signature.every((byte, index) => packet.signature[index] === byte));
    return signed;
  }
  async function status(app, hash, abort, record) {
    let result;
    try { result = await archive.status(account.id, app, hash, abort, record); }
    catch { close(); return "revoked"; }
    if (!["active", "revoked", "suspended", "hidden"].includes(result)) close();
    return result === "active" && permitted() ? "active" : "revoked";
  }
  async function refresh() {
    requireLive(!live.aborted && authorized() && release.current());
    await admission(release.artifact);
    requireLive(await status(release.app, release.buildSha256, live, signed.record) === "active");
    // The decision can rotate while its status is in flight.
    await admission(release.artifact);
    await authenticate();
    requireLive(permitted() && release.current());
  }
  async function open(input, expectedReader) {
    const query = releaseQuery(input);
    await authenticate();
    const reader = account.id;
    requireLive(reader === expectedReader && authorized());
    const names = releaseNames(delegates, {
      home, ceiling: () => policy.ceiling(reader),
      eligible: (ns, name) => policy.eligible(reader, ns, name),
    });
    let binding;
    const objects = new Map();
    // Only resolveRelease can select objects. Authenticate the signed name,
    // publication, receipt and complete demo closure before releasing bytes.
    release = await resolveRelease(query, {
      ...names, authority, catalog, pins, admission, status, releaseSignal: live,
      servicesCurrent: policy.servicesCurrent,
      resolve(q) {
        binding = names.resolve(q);
        delivery = local.watchDelivery({ ...q, binding: binding.id, target: binding.signed.event.target });
        requireLive(delivery.current());
        return binding;
      },
      sourceAllowed: id => policy.sourceAllowed(reader, id) === true && sourceEligible(id),
      async read(id) {
        const row = await archive.read(reader, id, live);
        if (row?.status === "denied" || row?.status === "unavailable") return { status: row.status };
        const object = project(row);
        if (object.file.format === "text" && !sourceEligible(id, object.file.hash)) return { status: "denied" };
        delivery.include(id, object.file.hash);
        requireLive(delivery.current());
        if (object.file.format !== "text") objects.set(id, object);
        return object;
      },
      async buildEvidence(id) {
        proofId = id;
        requireLive(permitted());
        const object = project(await archive.buildEvidence(reader, id, live));
        delivery.include(id, object.file.hash);
        requireLive(delivery.current());
        objects.set(id, object);
        return object;
      },
    });
    release.signal.addEventListener("abort", () => close("revoked"), { once: true, signal: live });
    await refresh();
    // No text source in the handshake. Its independent grant is checked
    // again for each request. Files outside the verified closure never cross.
    const files = new Map();
    for (const id of [release.manifest, release.artifact, ...release.demos, ...(proofId ? [proofId] : [])]) {
      const file = objects.get(id);
      charge(file.bytes.length);
      files.set(id, file);
    }
    const { id, chain, receipt, signed: action } = binding;
    return {
      reader, binding: { id, chain, receipt, signed: action }, admission: signed, files,
      source: release.source, revision: catalog.publicationRevision(release.app),
      ...(release.services ? { services: release.services } : {}),
      ceiling: names.ceiling(),
    };
  }
  async function handle({ data }) {
    if (data?.op === "close") return close();
    if (busy || live.aborted) return close("revoked");
    busy = true;
    try {
      requireLive(data && data.seq === serial + 1 && data.seq <= 4096 &&
        typeof data.channel === "string" && /^[a-f0-9-]{36}$/.test(data.channel));
      channel ??= data.channel;
      requireLive(channel === data.channel);
      const { seq, op } = data;
      serial = seq;
      let value;
      if (seq === 1) {
        requireLive(op === "open" && Object.keys(data).length === 5);
        value = await open(data.query, data.reader);
      } else {
        requireLive((op === "current" || op === "source") && Object.keys(data).length === 3);
        await refresh();
        if (op === "source") {
          requireLive(release.source);
          value = project(await release.readSource());
          charge(value.bytes.length);
          await refresh();
        } else value = true;
      }
      requireLive(permitted() && release.current());
      port.postMessage({ channel, seq, value });
      ready = true;
      arm();
    } catch { close("revoked"); }
    finally { busy = false; }
  }

  arm();
  const off = () => close();
  port.addEventListener("message", handle, { signal: live });
  port.addEventListener("messageerror", off, { signal: live });
  port.addEventListener("close", off, { signal: live });
  signal?.addEventListener("abort", off, { signal: live, once: true });
  if (bound) {
    if (!hasAppAdmission(appRelease)) close("revoked");
    else appRelease.signal.addEventListener("abort", () =>
      close(appRelease.signal.reason === "disconnected" ? "disconnected" : "revoked"),
      { signal: live, once: true });
  }
  if (signal?.aborted || live.aborted) close();
  else port.start();
  const service = Object.freeze({ signal: live, disconnect: off });
  if (bound) sessions.set(service, async expected => {
    requireLive(ready && release && !live.aborted && appRelease === expected);
    try {
      await refresh();
      requireLive(permitted() && release.current());
      return account.id;
    } catch {
      close("revoked");
      throw Error("release-unavailable");
    }
  });
  return service;
}
