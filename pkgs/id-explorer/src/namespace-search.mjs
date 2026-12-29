// Private #32463 bridge. Only the host can supply the discovery index,
// object evidence, reader, policy, weights and social graph projections.
import { descriptor, digest } from "../graph/pack.mjs";
import { verifiedTree } from "./closure-tree.mjs";
import { splitName } from "./graph-names.mjs";
import { actionId, chainId, decode, recordId, verifyActor } from "./namespace-delegates.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { publicInteractions } from "./namespace-public-interactions.mjs";
import { rankNamespaces } from "./namespace-ranking.mjs";
import { stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { matchesSignalOwner } from "./namespace-signals.mjs";
import { socialReader } from "./namespace-social.mjs";
import { catalogRoot } from "./namespace-state.mjs";
import { TakedownPolicy } from "./takedown-policy.mjs";

const graphId = id => typeof id === "string" && stableId.test(id);
const printable = (s, size) => typeof s === "string" && s.trim().length > 0 && s.length <= size &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(s);
const path = name => typeof name === "string" && splitName("u-" + "a".repeat(64) + "/" + name)?.path === name;
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const requiresBuild = /^(roc(?: fn| app| lib| library| module| platform)?|app|wasm|code|lib|module|library|platform|executable)$/i;

function check(ok, code = "search") {
  if (!ok) throw Object.assign(Error("Namespace search refused"), { code });
}

function fields(input, keys) {
  check(input && typeof input === "object" && [null, Object.prototype].includes(Object.getPrototypeOf(input)));
  const result = {};
  for (const key of Reflect.ownKeys(input)) {
    const prop = Object.getOwnPropertyDescriptor(input, key);
    check(keys.includes(key) && prop.enumerable && Object.hasOwn(prop, "value"));
    result[key] = prop.value;
  }
  return Object.freeze(result);
}

function request(input, options, scoped = false) {
  const query = fields(input, scoped ? ["name", "kind", "signature"] : ["name", "kind", "signature", "namespace"]);
  check(path(query.name) && (query.kind == null || printable(query.kind, 128)) &&
    (query.signature == null || printable(query.signature, 1024)) &&
    (query.namespace == null || graphId(query.namespace)));
  const { pin } = fields(options, ["pin"]);
  if (pin === undefined) return { query, pin: null };
  const exact = fields(pin, ["binding", "target"]);
  check((scoped || graphId(query.namespace)) && graphId(exact.binding) && graphId(exact.target));
  return { query, pin: exact };
}

function context(trust, query, reader, pin, preparedWeights) {
  const policy = trust.policy(reader), kind = query.kind ?? null;
  const weights = query.namespace != null ? null :
    preparedWeights ? preparedWeights(reader, kind) : trust.weights(reader, kind);
  const snapshot = trust.snapshot ? trust.snapshot(reader) : { mode: "live" };
  const ceiling = trust.ceiling(reader);
  check(graphId(policy) && (query.namespace != null || graphId(weights?.version)) && canReadNamespace("public", ceiling) &&
    ["live", "snapshot", "deterministic"].includes(snapshot?.mode));
  const rows = trust.index(query, reader, pin);
  check(Array.isArray(rows) && rows.length <= 1000);
  const entries = rows.filter(row => graphId(row.namespace) && graphId(row.binding) && path(row.path) &&
    (query.namespace == null || row.namespace === query.namespace) && (!pin || pin.binding === row.binding) &&
    trust.eligible(row.namespace, reader) === true);
  // Capture a private copy before any await. A change to the underlying
  // publication or discovery index will invalidate the entire resolution.
  return structuredClone({ policy, weights, snapshot, ceiling, entries });
}

// A private host supplies the complete set of discoverable local roots,
// never a binding or target from the request. Probe the existing composite
// index once per root, in one statement. The signed record, type, eligibility
// and full evidence closure still have to pass the ordinary resolver.
export function localNameIndex(authority, discover) {
  return (query, reader, pin) => {
    const roots = discover(query, reader);
    check(Array.isArray(roots) && roots.length <= 1000 && [...roots].every(graphId) &&
      new Set(roots).size === roots.length && path(query.name));
    const selected = query.namespace == null ? roots : roots.filter(id => id === query.namespace);
    if (!selected.length) return [];
    if (pin) check(graphId(query.namespace) && graphId(pin.binding));
    return authority.sql(`SELECT a.namespace,a.path,a.id AS binding FROM json_each(?) AS roots
      JOIN namespace_actions AS a ON a.seq=(
        SELECT h.seq FROM namespace_actions AS h WHERE h.namespace=roots.value AND h.path=?
          ${pin ? "AND h.id=?" : ""} ORDER BY h.rank DESC,h.seq DESC LIMIT 1)
      ORDER BY a.namespace`, JSON.stringify(selected), query.name, ...(pin ? [pin.binding] : []));
  };
}

function local(sql, entry, pin) {
  const row = sql(`SELECT * FROM namespace_actions WHERE namespace=? AND path=?
    ${pin ? "AND id=?" : ""} ORDER BY rank DESC,seq DESC LIMIT 1`,
    entry.namespace, entry.path, ...(pin ? [pin.binding] : []))[0];
  return row?.id === entry.binding ? decode(row) : null;
}

function mirror(sql, trust, entry, facts, reader, now) {
  const { registration, namespace } = entry;
  if (!graphId(registration) || !facts.readOnly || facts.registration !== registration ||
    !(facts.issued <= now && now < facts.expires) || trust.current?.(registration, reader) !== true) return false;
  const row = sql("SELECT * FROM namespace_mirrors WHERE namespace=? ORDER BY sequence DESC LIMIT 1", namespace)[0];
  if (row?.registration !== registration || row.home !== facts.home) return false;
  const head = JSON.parse(row.record).entry.current;
  const event = entry.record.signed.event;
  return head.active === true && head.era === facts.era && head.owner === event.owner &&
    head.namespace === namespace && head.home === facts.home && event.era === facts.era;
}

// A foreign home vouches for the actor key and ancestry, independently
// of the local catalog's verification of that home's registration.
async function foreign(entry, facts) {
  const record = entry.record;
  if (!record || recordId(record) !== entry.binding) return null;
  const { signed, receipt, chain } = record, stamp = receipt.event, event = signed.event;
  if (!Array.isArray(chain) || !chain.every(graphId) || stamp.action !== actionId(signed) ||
    stamp.chain !== chainId(chain) || stamp.timestamp < event.at || event.grant !== (chain.at(-1) ?? null) ||
    (event.grant === null && (event.owner.startsWith("group:") ? !graphId(stamp.member) : event.actor !== event.owner)) ||
    !await verifyActionReceipt(receipt, facts.home)) return null;
  await verifyActor(stamp.key, signed);
  return { id: entry.binding, signed, event, receipt, chain };
}

// A proof is a synchronous lookup in the host's verified #32473 records.
// Check every dependency, including runtime reads and effects. A verified
// root, a byte match or a live mirror alone can never satisfy this gate.
function closure(trust, base, reader, ceiling, now) {
  const pending = new Set([base.target]), hashes = new Set();
  let edges = 0, total = 0, metadata, expires = Number.MAX_SAFE_INTEGER;
  for (const id of pending) {
    const scope = Object.freeze({ ...base, id });
    const proof = trust.evidence(scope, reader);
    if (!proof || !Object.keys(scope).every(key => proof[key] === scope[key]) ||
      proof.status !== "verified" || proof.complete !== true || proof.retained !== true ||
      !Number.isSafeInteger(proof.expires) || now >= proof.expires ||
      !canReadNamespace(proof.classification, ceiling) || proof.classification !== "public" ||
      ![proof.authority, proof.provenance, proof.custody, proof.verifier].every(graphId) ||
      typeof proof.executable !== "boolean" || (requiresBuild.test(proof.kind) && !proof.executable)) return null;
    expires = Math.min(expires, proof.expires);
    const { file, bytes } = proof;
    try {
      if (descriptor(file) !== id) return null;
    } catch { return null; }
    if (file.kind === "file") {
      if ((total += file.size) > 64 * 1024 * 1024) return null;
      if (proof.streamed !== undefined) {
        if (bytes !== undefined || !verifiedTree(proof.streamed, id)) return null;
      } else if (!(bytes instanceof Uint8Array) || bytes.length !== file.size || digest(bytes) !== file.hash) return null;
      hashes.add(file.hash);
    }
    if (id === base.target) {
      if (!printable(proof.kind, 128) || (proof.signature !== null && !printable(proof.signature, 1024))) return null;
      metadata = { kind: proof.kind, signature: proof.signature };
    }
    if (proof.executable) {
      if (!graphId(proof.build) || proof.build === id || proof.approved !== true) return null;
      pending.add(proof.build);
    }
    const linked = file.kind === "link" ? [file.from, file.to] : file.kind === "property" ? [file.subject] : [];
    for (const list of [linked, proof.dependencies, proof.dynamic, proof.effects]) {
      if (!Array.isArray(list) || (edges += list.length) > 4096) return null;
      for (const ref of list) {
        if (!graphId(ref)) return null;
        pending.add(ref);
      }
    }
    if (pending.size > 512) return null;
  }
  return { metadata, expires, members: [...pending, ...hashes] };
}

function current(sql, trust, candidate, reader, pin, now) {
  const { entry, facts, record } = candidate;
  if (trust.eligible(entry.namespace, reader) !== true ||
    (trust.exists && trust.exists(record.event.target, facts.classification) !== true)) return false;
  if (facts.mirror) return mirror(sql, trust, entry, facts, reader, now);
  if (sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home !== facts.home ||
    !same(local(sql, entry, pin), record)) return false;
  if (facts.canonical) {
    const root = sql("SELECT * FROM namespace_canonical WHERE id=?", entry.namespace)[0];
    return root?.operator === record.event.actor && root.home === facts.home && root.normalized === facts.normalized &&
      record.event.grant === null && record.event.era === entry.namespace;
  }
  const root = catalogRoot(sql, entry.namespace);
  return root?.era === facts.era && root.freeze === facts.freeze && root.classification === facts.classification &&
    (facts.claimClass === "primary" || root.normalized === facts.normalized);
}

async function candidate(sql, trust, entry, reader, query, context, pin) {
  const { namespace, path, binding } = entry;
  const remote = entry.registration !== undefined;
  const facts = await (remote ? trust.mirrors : trust.signals)?.read(namespace, reader);
  if (!facts || facts.namespace !== namespace || !!facts.mirror !== remote || facts.freeze === "full" ||
    facts.revoked || facts.lapsed || !canReadNamespace(facts.classification, context.ceiling)) return null;
  const record = remote ? await foreign(entry, facts) : local(sql, entry, pin);
  if (!record) return null;
  const { event, receipt } = record, stamp = receipt.event;
  if (event.namespace !== namespace || event.path !== path || event.operation !== "publish" ||
    stamp.home !== facts.home || stamp.classification !== facts.classification ||
    (pin && pin.target !== event.target) || (remote && facts.canonical)) return null;
  if (!remote && !facts.eras.some(era => era.era === event.era)) return null;
  const base = Object.freeze({ namespace, home: facts.home, era: facts.era, bindingEra: event.era, name: query.name,
    path, binding, target: event.target, policy: context.policy });
  return { entry, facts, record, base };
}

export class NamespaceSearch {
  #authority;
  #trust;
  #takedowns;

  constructor(authority, trust) {
    this.#authority = authority;
    this.#trust = trust;
    this.#takedowns = new TakedownPolicy(authority);
  }

  async resolve(input, reader, options = {}) {
    const { query, pin } = request(input, options);
    return this.#resolve(query, reader, pin);
  }

  // Private account host only. No reader ID, relationship or owner is
  // accepted from the query. The regular resolver remains non-personalized
  // unless its host supplies a separate trusted social projection.
  async resolveForSession(accounts, http, input, options = {}) {
    const { query, pin } = request(input, options);
    const session = await socialReader(this.#authority, this.#trust, accounts, http);
    return this.#resolve(query, session.id, pin, null, session);
  }

  // Browser global lookup cannot choose a namespace, a pin, a policy or
  // a reader. Keep the prepared policy local to this request, including
  // when concurrent readers have different overlays on the same catalog.
  async resolvePublished(accounts, http, input, catalog, allowed) {
    const { query } = request(input, {}, true);
    const session = await socialReader(this.#authority, this.#trust, accounts, http);
    const guard = () => {
      session.current();
      check(allowed(session.id, query) === true, "stale");
    };
    const weights = await catalog.prepare(session.id, query.kind ?? null, guard);
    return this.#resolve(query, session.id, null, null, session, weights);
  }

  // Resolve the chosen home and spelling as well as the binding. Keep the
  // same synchronous name guard through the final evidence release.
  async resolveIn(reference, input, reader, options = {}) {
    const { query, pin } = request(input, options, true);
    const trust = this.#trust, { federation } = trust, ceiling = trust.ceiling(reader);
    check(federation?.authority === this.#authority && canReadNamespace("public", ceiling));
    const scope = await federation.prepare(reference, ceiling);
    if (!scope || trust.eligible(scope.root.namespace, reader) !== true) return null;
    const { namespace } = scope.root;
    const current = () => trust.federation === federation && trust.ceiling(reader) === ceiling &&
      trust.eligible(namespace, reader) === true && scope.current() === true;
    check(current(), "stale");
    return this.#resolve(Object.freeze({ ...query, namespace }), reader, pin, { root: scope.root, current });
  }

  async #resolve(query, reader, pin, scope = null, session = null, preparedWeights = null) {
    const { sql, atomic } = this.#authority, trust = this.#trust;
    session?.current();
    const observe = () => context(trust, query, reader, pin, preparedWeights);
    const before = observe();
    const provider = session && query.namespace == null ? trust.atlas : undefined;
    const activity = session && query.namespace == null ? trust.publicInteractions : undefined;
    const verified = [];
    for (const entry of before.entries) {
      const result = await candidate(sql, trust, entry, reader, query, before, pin);
      if (!result) continue;
      if (scope) {
        const { root } = scope;
        check(result.base.home === root.home && result.base.era === root.era &&
          (entry.registration ?? null) === root.registration, "stale");
      }
      verified.push(result);
    }
    // Resolve durable evidence outside the catalog transaction.
    // A configured provider owns the whole lookup with no fallback.
    if (scope) check(scope.current(), "stale");
    session?.current();
    const prepare = trust.prepareEvidence;
    const prepared = prepare ? await prepare(verified.map(item => item.base), reader) : null;
    // Only a direct, live session may opt into the bound Atlas door.
    // The query grant covers the name alone. No candidates or personal
    // signals are disclosed to the door, and a hit never admits a binding.
    let atlas;
    if (provider !== undefined && verified.some(({ facts }) => !facts.mirror && !facts.canonical)) {
      session.current();
      check(before.snapshot.mode === "live" && typeof provider === "function" && trust.atlas === provider &&
        same(before, observe()), "stale");
      atlas = await provider(Object.freeze({ reader, name: query.name, policy: before.policy,
        ceiling: before.ceiling, origin: trust.socialOrigin }), session.current);
      check(typeof atlas?.trusted === "function" && typeof atlas.current === "function", "stale");
    }
    let interactions;
    function active() {
      if (session && query.namespace == null)
        check(trust.atlas === provider && trust.publicInteractions === activity, "stale");
      if (interactions) {
        session.current();
        check(interactions.current(), "stale");
      }
      if (atlas) {
        session.current();
        check(atlas.current() === true, "stale");
      }
      if (prepare) check(prepared?.current() === true, "stale");
      if (scope) check(scope.current(), "stale");
      session?.current();
    }
    const takedowns = this.#takedowns;
    function admit(item, now) {
      if (!current(sql, trust, item, reader, pin, now)) {
        // Never rank a partial set after a verified ownership era changed.
        if (session && !item.facts.mirror && !item.facts.canonical)
          check(catalogRoot(sql, item.entry.namespace)?.era === item.facts.era, "stale");
        return null;
      }
      const proof = closure(prepared ?? trust, item.base, reader, before.ceiling, now);
      if (!proof || (query.kind != null && query.kind !== proof.metadata.kind) ||
          (query.signature != null && query.signature !== proof.metadata.signature)) return null;
      // Apply local rulings only after the entire proof, visibility and
      // requested type have passed. A hidden match cannot leave a mark.
      const marks = takedowns.bindingMarks(item.base, proof.members);
      return { metadata: proof.metadata, expires: proof.expires, marks,
        blocked: marks.some(mark => mark.state === "suspended") };
    }
    // Only an admitted, current-era public target can cross into the
    // public event index. Never send the reader or the search text to D1.
    if (activity !== undefined) {
      active();
      const scopes = atomic(() => {
        check(before.snapshot.mode === "live" && same(before, observe()), "stale");
        const offered = [], now = Date.now();
        for (const item of verified) {
          const { facts, base } = item;
          if (facts.classification !== "public" || facts.canonical || facts.mirror || base.bindingEra !== base.era) continue;
          const proof = admit(item, now);
          if (proof && !proof.blocked) offered.push(Object.freeze({ ...base, ...proof.metadata, classification: facts.classification }));
        }
        return offered;
      });
      interactions = await publicInteractions(activity, reader, scopes, active);
    }
    const admitted = new Set(), reviewed = [], marks = new Map();
    function recheck() {
      check(same(before, observe()), "stale");
      const release = Date.now();
      // Interaction verification may yield. Recheck excluded candidates
      // too, since their marks and the choice of fallback are observable.
      for (const { item, proof } of reviewed) {
        check(release < proof.expires && (interactions ? same(admit(item, release), proof) :
          current(sql, trust, item, reader, pin, release)), "stale");
      }
    }
    // A live release can read its own catalog transaction. Check
    // immediately around this synchronous one, with no intervening await.
    active();
    const answer = atomic(() => {
      check(same(before, observe()), "stale");
      const { policy, weights, snapshot, ceiling } = before;
      const now = Date.now(), candidates = [], canonical = new Set();
      for (const item of verified) {
        const proof = admit(item, now);
        if (!proof) continue;
        reviewed.push({ item, proof });
        for (const mark of proof.marks) marks.set(JSON.stringify(mark), mark);
        if (proof.blocked) continue;
        const { base, record, facts } = item, { metadata } = proof;
        const { namespace, target, binding, era, bindingEra, name } = base;
        let social = null;
        if (query.namespace == null && !facts.canonical) {
          const scope = Object.freeze({ ...base, ...metadata, id: target });
          social = session ? session.read(facts, snapshot.mode, scope, record.event.actor) : trust.social?.(scope, reader);
        }
        if (atlas && social && !facts.mirror && !facts.canonical && bindingEra === era) {
          const trusted = atlas.trusted(Object.freeze({ ...base, ...metadata }),
            owner => matchesSignalOwner(this.#authority, facts, reader, owner));
          check(typeof trusted === "boolean", "stale");
          social = Object.freeze({ ...social, trusted, trustedFriend: trusted && social.friend === true });
        }
        const publicFacts = interactions?.read(binding, metadata);
        if (publicFacts) social = Object.freeze({ ...social, ...publicFacts });
        admitted.add(binding);
        if (facts.canonical && !facts.mirror) canonical.add(binding);
        candidates.push({ namespace, era, bindingEra, target, binding, name, ...metadata, version: record.event.version,
          created: record.receipt.event.timestamp, signals: facts, social });
      }
      const result = rankNamespaces(query, candidates, {
        mode: snapshot.mode, state: snapshot.state, precisionMs: snapshot.precisionMs,
        asOf: snapshot.asOf ?? now, weights, ceiling, extensions: trust.extensions,
        admit: item => admitted.has(item.binding), canonical: item => canonical.has(item.binding),
      });
      recheck();
      const trace = { ...result.trace, policy, pin: pin !== null };
      if (marks.size) trace.takedowns = Object.freeze([...marks.values()]);
      if (scope && result.winner) {
        const { namespace, home, proof, registration } = scope.root;
        trace.scope = Object.freeze({ namespace, home, proof, registration });
      }
      return Object.freeze({ ...result, trace: Object.freeze(trace) });
    });
    active();
    if (interactions) {
      await interactions.verify();
      atomic(recheck);
      active();
    }
    return answer;
  }
}
