// Private host projection (#32439). No ambient graph, catalog, network,
// signer, worker or read grants. Bind the immutable manifest with a normal
// signed #32492 publish action. The executable target is its Wasm file.
import { descriptor, digest } from "../graph/pack.mjs";
import { demoMeterScope } from "../player/isolation/release-demo.mjs";
import { admit, defaultBudget } from "../player/isolation/sandbox.mjs";
import { reportReleaseSession, startDemoFrames } from "./release-session.mjs";
import { connectedRelease } from "./connected-release.mjs";
import { splitName, versionRank } from "./graph-names.mjs";
import { actionId, chainId, recordId, verifyActor } from "./namespace-delegates.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { TakedownPolicy } from "./takedown-policy.mjs";
import { stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { admitAppRelease } from "./payments/app-admission.mjs";
import { digest as sha256 } from "./run-evidence.mjs";

const schema = "id.roc.release/v1";
const encode = value => new TextEncoder().encode(JSON.stringify(value));
const text = bytes => new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
const graph = id => typeof id === "string" && stableId.test(id);
const hex = id => typeof id === "string" && /^[0-9a-f]{64}$/.test(id);
const verified = new WeakMap();
const localPolicies = new WeakMap();
const admitted = new WeakMap();
const brokers = new WeakSet();
export const isAdmissionBroker = value => brokers.has(value);
export function brokerAdmission(broker) {
  requireRelease(isAdmissionBroker(broker) && hasAppAdmission(broker.release));
  return admitted.get(broker.release).record;
}
const unavailable = () => Error("release-unavailable");
function requireRelease(ok) {
  if (!ok) throw unavailable();
}

export function releaseQuery({ namespace, name, version = null, pin = null }) {
  requireRelease(graph(namespace) && typeof name === "string" &&
    splitName(namespace + "/" + name)?.path === name &&
    (version === null || versionRank(version) !== null) &&
    (pin === null || (graph(pin?.binding) && graph(pin?.target))));
  return Object.freeze({ namespace, name, version,
    pin: pin === null ? null : Object.freeze({ binding: pin.binding, target: pin.target }) });
}

// Local catalog adapter. A precise version chooses the latest binding at
// its numeric rank. Only an explicit binding AND target pin allows history.
// The native history projection enforces the current namespace ceiling and
// freeze as well as each binding's original classification.
export function releaseNames(delegates, { home, ceiling, eligible }) {
  const { sql, atomic } = delegates.authority;
  function resolve(input) {
    const { namespace, name, version, pin } = releaseQuery(input);
    return atomic(() => {
      requireRelease(eligible(namespace, name) === true &&
        sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home === home);
      const rank = version === null ? null : versionRank(version);
      const row = sql(`SELECT seq,id FROM namespace_actions WHERE namespace=? AND path=?
        AND (? IS NULL OR rank=?) AND (? IS NULL OR id=?) ORDER BY rank DESC,seq DESC LIMIT 1`,
        namespace, name, rank, rank, pin?.binding ?? null, pin?.binding ?? null)[0];
      requireRelease(row && Number.isSafeInteger(row.seq + 1));
      const item = delegates.history(namespace, name, ceiling(), row.seq + 1)[0];
      requireRelease(item?.id === row.id && (!pin || pin.target === item.event.target));
      return item;
    });
  }
  // Preserve the catalog that actually verified the binding, even when
  // host adapters spread the resolver or change after opening a release.
  localPolicies.set(resolve, new TakedownPolicy({ sql }));
  return Object.freeze({ home, ceiling, resolve, current(projection) {
    try {
      const row = resolve(projection);
      return row.id === projection.binding && row.event.target === projection.target;
    } catch { return false; }
  } });
}

async function authorizedName(input, host) {
  const request = releaseQuery(input);
  const { home, resolve } = host;
  const { id, signed, receipt, chain } = structuredClone(await resolve.call(host, request));
  const event = signed.event, stamp = receipt.event;
  requireRelease(hex(home) && graph(id) && recordId({ signed, receipt, chain }) === id &&
    event.operation === "publish" && event.namespace === request.namespace && event.path === request.name &&
    (request.version === null || versionRank(event.version) === versionRank(request.version)) &&
    (!request.pin || (id === request.pin.binding && event.target === request.pin.target)) &&
    Array.isArray(chain) && chain.every(graph) && new Set(chain).size === chain.length &&
    event.grant === (chain.at(-1) ?? null) &&
    (event.grant !== null || (event.owner.startsWith("group:") ? graph(stamp.member) : event.actor === event.owner)) &&
    stamp.timestamp >= event.at && stamp.timestamp <= Date.now() && stamp.action === actionId(signed) &&
    stamp.chain === chainId(chain) && await verifyActionReceipt(receipt, home));
  await verifyActor(stamp.key, signed);
  const projection = Object.freeze({ ...request, binding: id, target: event.target });
  const current = () => host.home === home && canReadNamespace(stamp.classification, host.ceiling()) &&
    host.current(projection) === true;
  requireRelease(current());
  return { projection, event, current, timestamp: stamp.timestamp, policy: localPolicies.get(resolve) };
}

// The audit reader is a separate host permission. Knowing a public name
// or being able to launch it does not disclose actor IDs or grant edges.
export async function releaseBindingEvidence(input, host) {
  const hidden = { status: "withheld" };
  try {
    const query = releaseQuery(input);
    if (host.auditAllowed?.(query) !== true) return hidden;
    const { projection, current, event, timestamp, policy } = await authorizedName(query, host);
    if (!current() || host.auditAllowed(projection) !== true) return hidden;
    const takedowns = policy?.provenance({ target: projection.target, namespace: projection.namespace,
      binding: projection.binding, path: projection.name });
    return Object.freeze({ status: "verified", binding: projection.binding, object: projection.target,
      ...(takedowns?.length ? { takedowns } : {}),
      actor: event.actor, owner: event.owner, operation: event.operation, at: timestamp,
      grant: event.grant, namespace: event.namespace, version: event.version });
  } catch { return { status: "unavailable" }; }
}

// A first-party release pins its platform as a graph object. Authorship
// and license travel with each reusable dependency in the signed binding.
// Older manifests omit this section and keep their existing identity.
function builtInDetails(input, claim, source, boot) {
  requireRelease(claim.route === "first-party" && graph(source) && graph(boot) &&
    graph(input?.platform) && input.platform !== source && Array.isArray(input.shared) && input.shared.length <= 48);
  const ids = new Set([source, input.platform]);
  const label = value => typeof value === "string" && value.trim() === value &&
    value.length > 0 && value.length <= 160 && !/[\u0000-\u001f\u007f]/u.test(value);
  const shared = input.shared.map(item => {
    requireRelease(graph(item?.object) && !ids.has(item.object) &&
      ["art", "code"].includes(item.kind) && label(item.author) && label(item.license));
    ids.add(item.object);
    return Object.freeze({ object: item.object, kind: item.kind, author: item.author, license: item.license });
  });
  shared.sort((a, b) => a.object < b.object ? -1 : 1);
  return Object.freeze({ platform: input.platform, shared: Object.freeze(shared) });
}

// Construct content only. A manifest is neither a namespace authorization
// nor an admission. Renewal can change expiry but not the variant (compiler,
// closure, privileges, privileged pins or exact reviewer approval).
export function releaseManifest({ record, artifact, source = null, demos, boot = null, builtIn = null, services = [] }) {
  const { variantHash, buildSha256, appId: app } = demoMeterScope(record);
  const claim = JSON.parse(record);
  requireRelease(graph(artifact) && Array.isArray(demos) && demos.length > 0 && demos.length <= 64 &&
    demos.every(graph) && new Set(demos).size === demos.length);
  if (claim.route === "service-roc") requireRelease(graph(source));
  else requireRelease(["reviewed", "first-party"].includes(claim.route) &&
    (source === null ? claim.sourceId == null && claim.source == null :
      graph(source) && claim.sourceId === source && hex(claim.source)));
  requireRelease(boot === null || graph(boot));
  // Service pins are independent of the Wasm digest and its admission.
  // Omit empty lists to preserve the identity of earlier releases.
  requireRelease(Array.isArray(services) && services.length <= 32 &&
    services.every(graph) && new Set(services).size === services.length);
  const bytes = encode({ schema, app, publisher: claim.publisher, buildSha256, variantHash, artifact, source, demos,
    ...(boot === null ? {} : { boot }),
    ...(services.length ? { services } : {}),
    ...(builtIn === null ? {} : { builtIn: builtInDetails(builtIn, claim, source, boot) }) });
  requireRelease(bytes.length <= 65536);
  const file = { kind: "file", format: "record", label: schema, hash: digest(bytes), size: bytes.length, sources: [] };
  return { id: descriptor(file), file, bytes };
}

function object(item, id, format, limit, label) {
  const file = structuredClone(item?.file);
  requireRelease(file?.kind === "file" && file.format === format && (!label || file.label === label) &&
    file.size > 0 && file.size <= limit && descriptor(file) === id &&
    item.bytes instanceof Uint8Array && item.bytes.length === file.size);
  const bytes = new Uint8Array(item.bytes);
  requireRelease(digest(bytes) === file.hash);
  return { id, file, bytes };
}

async function approval(host, manifest, id, signal) {
  const { record, signature } = await host.admission(manifest.artifact);
  requireRelease(signature instanceof Uint8Array && signature.length === 64);
  const signed = { record, signature: new Uint8Array(signature) };
  await admit(signed, host, signal);
  requireRelease(releaseManifest({ ...manifest, record }).id === id);
  return signed;
}

async function provenance(host, manifest, claim) {
  if (claim.route !== "service-roc") return "apps/" + claim.app + "/web/main.roc";
  // admitRocBuild already verified the builder and signed this exact graph
  // evidence ID. Open its private projection to bind the source descriptor,
  // not just a different label that happens to have identical source bytes.
  const id = "content/raw-blake3-256." + claim.build;
  const proof = object(await host.buildEvidence(id), id, "record", 1 << 20, "id.roc.build/v1");
  const build = JSON.parse(JSON.parse(text(proof.bytes)).record);
  const { recipe, result } = build;
  const { sourceRoot = recipe.app } = recipe;
  requireRelease(typeof sourceRoot === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(sourceRoot));
  const path = "apps/" + sourceRoot + "/web/main.roc";
  requireRelease(build.schema === "id.roc.build/v1" && recipe.schema === "id.roc.recipe/v1" &&
    recipe.source === manifest.source && recipe.compiler === claim.compiler &&
    recipe.app === claim.app && recipe.publisher === claim.publisher && recipe.abi === claim.abi &&
    recipe.options[3] === path &&
    JSON.stringify(recipe.priv ?? { askedFor: [], canAskFor: [], noAdditional: true }) === JSON.stringify(claim.priv) &&
    recipe.inputs.some(input => input.id === recipe.source && input.path === path && input.sha256 === claim.source) &&
    result.id === manifest.artifact && result.sha256 === claim.buildSha256);
  return path;
}

function demo(item, id, variant) {
  const { bytes } = object(item, id, "record", 256 << 10, "id.roc.demo/v1");
  const script = JSON.parse(text(bytes));
  requireRelease(script.schema === "id.roc.demo/v1" && graph(script.output) &&
    Array.isArray(script.actions) && script.actions.length > 0 && script.actions.length <= 1024 &&
    digest(encode([script.release, null])).slice(-64) === variant);
  // A declared demo is not a successful demo. checkDemo still has to replay
  // and compare every output in isolation before any success is displayed.
  return bytes;
}

// Never return the private manifest, raw admission, or source evidence to
// the caller. Distinguish absence, denial and transport loss only to the host.
async function sourceAccess(host, manifest, claim, sourcePath, active) {
  const id = manifest.source;
  function omit(reason) {
    try { host.sourceNotice?.(reason); } catch {}
    return null;
  }
  if (!id) return omit("absent");
  if (host.sourceAllowed?.(id) !== true) return omit("denied");
  requireRelease(active());
  let item;
  try { item = await host.read(id); }
  catch { return omit("unavailable"); }
  requireRelease(active());
  if (!item || item.status === "denied" || host.sourceAllowed(id) !== true) return omit("denied");
  if (item.status === "unavailable") return omit("unavailable");
  const source = object(item, id, "text", 6 << 20, sourcePath);
  requireRelease(await sha256(source.bytes) === claim.source && text(source.bytes).trim() && active());
  return host.sourceAllowed(id) === true ? source : omit("denied");
}

export const isNamedRelease = release => verified.has(release);

// Only a local catalog resolver can authorize publication or rank. Keep
// the private policy and SQL authority off the release returned to players.
export function publicationGuard(release, files) {
  const policy = verified.get(release);
  if (!policy) return () => false;
  const { namespace, binding, name, manifest } = release;
  const nameId = digest(new TextEncoder().encode(name));
  return policy.watchPublication(files.map(({ target, file }) => ({
    target, file, hash: file?.hash, ...(target === manifest ? { namespace, binding, nameId } : {}),
  })));
}

// Only the trusted publication path can mint an app-bound lease. An
// ordinary release with identical public fields cannot stand in for it.
export function hasAppAdmission(release, record, revision) {
  const pin = admitted.get(release);
  return !!pin && release.current() && (record === undefined ||
    (pin.record === record && pin.revision === revision));
}

export async function resolveRelease(input, host) {
  try { return await open(input, host); }
  catch { throw unavailable(); }
}

// Use this entry point in the authenticated publisher host. Keep the broker
// here: only its restricted named release goes to the listing. Guests get
// sandbox commands, never a signing callback, key or secret challenge.
export async function admitNamedRelease(input, host, trusted) {
  try {
    requireRelease(typeof trusted?.registry?.watchBinding === "function" &&
      typeof host.catalog?.publicationRevision === "function");
    return await open(input, host, { ...trusted });
  } catch { throw unavailable(); }
}

async function open(input, host, trusted) {
  const { projection: slot, event, current: bound, policy } = await authorizedName(input, host);
  const stop = new AbortController();
  requireRelease(host.releaseSignal instanceof AbortSignal);
  const signal = AbortSignal.any([stop.signal, host.releaseSignal, ...(host.signal ? [host.signal] : [])]);
  const permitted = () => !signal.aborted && bound();
  requireRelease(permitted());
  const entry = object(await host.read(slot.target), slot.target, "record", 65536, schema);
  const manifest = JSON.parse(text(entry.bytes));
  const { artifact, demos } = manifest;
  requireRelease(graph(artifact) && typeof manifest.app === "string" && permitted());
  const { catalog } = host;
  // Even a withdraw + restore of identical bytes ends this live lease.
  const revision = catalog.publicationRevision?.(manifest.app);
  const first = await approval(host, manifest, slot.target, signal);
  const claim = JSON.parse(first.record);
  const { app, publisher, buildSha256, expires, route } = claim;
  const identity = { app, publisher, buildSha256 };
  const services = Object.freeze(manifest.services ?? []);
  // Recheck exact service versions throughout a live lease. A callback
  // can also reject a second binding that stripped the reviewed pins.
  const servicesCurrent = () => !services.length && host.servicesCurrent === undefined ||
    host.servicesCurrent?.(slot.target, { ...identity }, [...services]) === true;
  const approved = () => permitted() && Date.now() < expires &&
    catalog.published(app, publisher, buildSha256, revision) === true &&
    servicesCurrent() && claim.libraries.every(pin => host.pins?.get(pin.id) === pin.sha256);
  requireRelease(approved());
  const sourcePath = await provenance(host, manifest, claim);
  requireRelease(approved());
  // A trusted host can opt into bundle delivery of the artifact and
  // demos. The source and build evidence retain their independent policy.
  // No fallback after a failed pack check. Legacy hosts still load by ID.
  let packed;
  if (manifest.boot && host.openBoot) {
    packed = await host.openBoot({ id: manifest.boot, variant: demoMeterScope(first.record),
      artifact, demos: [...demos], source: manifest.source, signal, approved });
    requireRelease(approved());
  }
  const media = async id => packed ? packed.read(id) : host.read(id);
  const result = object(await media(artifact), artifact, "bytes", defaultBudget.moduleBytes);
  requireRelease(await sha256(result.bytes) === buildSha256 && approved());
  for (const id of demos) {
    demo(await media(id), id, manifest.variantHash);
    requireRelease(approved());
  }
  const source = (await sourceAccess(host, manifest, claim, sourcePath, approved))?.id ?? null;
  await approval(host, manifest, slot.target, signal);
  let timer, broker, unwatch;
  function current() {
    try {
      if (approved() && (!source || host.sourceAllowed(source) === true) &&
          (!broker || trusted.registry.resolve(broker.binding.app)?.id === broker.binding.id)) return true;
    } catch {}
    stop.abort("revoked");
    return false;
  }
  function disconnect() { stop.abort("disconnected"); }
  requireRelease(current());
  const lens = {
    publicationRevision: () => revision,
    published: current,
    watchPublication: (id, refresh) => catalog.watchPublication(id, refresh),
  };
  const controls = {
    ...host, releaseSignal: signal, demoIds: new Set(demos),
    async status(...args) {
      if (!current()) return "revoked";
      try {
        // Broker actions include asynchronous signatures and redemptions.
        // Check for a replaced approval even with unchanged Wasm bytes.
        if (trusted) await fresh();
        if (await host.status(...args) === "active" && current()) return "active";
      } catch {}
      stop.abort("revoked");
      return "revoked";
    },
  };
  if (trusted) {
    broker = await admitAppRelease(lens, await fresh(), controls, {
      ...trusted,
      async namespaceOf(publisher, listing) {
        const scope = structuredClone(await trusted.namespaceOf(publisher, listing));
        // Another namespace can bind a name to this release but cannot
        // provision or borrow its publisher's delegate identity.
        requireRelease(scope.namespace === slot.namespace && current());
        return scope;
      },
      async signPublisher(request) {
        await fresh();
        const signature = await trusted.signPublisher(request);
        await fresh();
        return signature;
      },
    });
  }
  const connection = trusted ? broker.release : connectedRelease(lens, identity, controls);
  function cleanup() {
    clearTimeout(timer);
    unwatch?.();
    connection.disconnect();
  }
  try {
    if (broker) unwatch = trusted.registry.watchBinding(broker.binding.app, () => stop.abort("revoked"));
    requireRelease(current());
  } catch {
    cleanup();
    throw unavailable();
  }
  signal.addEventListener("abort", cleanup, { once: true });
  timer = setTimeout(() => stop.abort("expired"), Math.min(expires - Date.now(), 2_147_483_647));
  timer.unref?.();

  async function fresh() {
    try {
      requireRelease(current());
      const signed = await approval(host, manifest, slot.target, signal);
      if (packed) object(await media(artifact), artifact, "bytes", defaultBudget.moduleBytes);
      requireRelease(current());
      // #32871 pins the exact opening admission, not a renewed packet.
      // Renewals may confirm its variant but cannot extend its lifetime.
      return { ...(trusted ? first : signed), bytes: result.bytes };
    } catch {
      stop.abort("revoked");
      throw unavailable();
    }
  }
  const release = Object.freeze({
    ...identity, route, namespace: slot.namespace, name: slot.name, version: event.version,
    binding: slot.binding, manifest: slot.target, artifact, source, compiledBytes: result.bytes.byteLength,
    ...(packed ? { bootBytes: packed.wireBytes } : {}),
    ...(services.length ? { services } : {}),
    ...(manifest.builtIn ? { builtIn: builtInDetails(manifest.builtIn, claim, manifest.source, manifest.boot) } : {}),
    sourceLabel: source ? "source" : "source not available", demos: Object.freeze(demos),
    signal, expires, current, disconnect,
    async readSource() {
      try {
        requireRelease(source && current());
        const item = await sourceAccess(host, manifest, claim, sourcePath, current);
        await fresh();
        requireRelease(item && current());
        return item;
      } catch { throw unavailable(); }
    },
    async checkDemo(id) {
      try {
        requireRelease(demos.includes(id) && current());
        const raw = demo(await media(id), id, manifest.variantHash);
        const admitted = await fresh();
        const stop = packed && startDemoFrames({ host, packed, demo: id, current,
          boot: manifest.boot, record: first.record });
        let checked;
        try { checked = await connection.checkDemo(admitted, id, raw); }
        finally { try { stop?.(); } catch { /* optional measurement */ } }
        requireRelease(current());
        if (packed) {
          // Keep measurements best-effort and independent of admission.
          reportReleaseSession({ host, current, packed, checked, boot: manifest.boot,
            record: first.record, bytes: result.bytes }).catch(() => {});
        }
        return checked;
      } catch { throw Error("demo-unavailable"); }
    },
    async run({ seed, actions, replay, ...extra } = {}) {
      requireRelease(Object.keys(extra).length === 0);
      const execution = await connection.run({ ...await fresh(), seed, actions, replay });
      requireRelease(current());
      return execution;
    },
  });
  verified.set(release, policy);
  if (broker) admitted.set(release, { record: first.record, revision });
  if (!broker) return release;
  const admissionBroker = Object.freeze({ ...broker, release });
  brokers.add(admissionBroker);
  return admissionBroker;
}
