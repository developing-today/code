// #32497. Private recognition catalog. Foreign roots never enter a local
// ownership, spelling or delegate table. Even an expired mirror reserves
// its graph ID against a local write through a fallback group authority.
import { federationSnapshot as snapshot, registrationId } from "./namespace-global.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord, namedGenesis, primaryGenesis, stableId,
  verifyNamedClaim, verifyPrimaryClaim } from "./namespace-registry.mjs";
import { catalogRoot, initializeControl, initializeNames } from "./namespace-state.mjs";

const decoder = new TextDecoder("utf-8", { fatal: true });
const encoder = new TextEncoder();
const homeKey = s => typeof s === "string" && /^[0-9a-f]{64}$/.test(s);
const graphId = s => typeof s === "string" && stableId.test(s);
const bounded = s => typeof s === "string" && s.length > 0 && s.length <= 256 &&
  !/[\ud800-\udfff]/u.test(s) && encoder.encode(s).length <= 256;

function check(ok) {
  if (!ok) throw Object.assign(Error("Namespace recognition refused"), { code: "federation" });
}

function nameKey(normalize, raw) {
  check(bounded(raw));
  const name = normalize(raw);
  check(name?.raw === raw && bounded(name.normalized));
  return name;
}

// The caller pins the home separately. Reconstruct the canonical genesis
// bytes instead of accepting an ID supplied by the publishing server.
export async function verifyOrigin(home, genesis, claim, normalize) {
  check(homeKey(home));
  const g = snapshot(genesis), signed = snapshot(claim);
  check(g?.home === home && validPersonID(g.creator) && typeof g.primary === "boolean");
  const original = g.primary ? primaryGenesis(home, g.creator) : namedGenesis(home, g.creator, g.nonce);
  const event = signed?.event;
  check(JSON.stringify(g) === decoder.decode(original.bytes) &&
    event?.namespace === original.id && event.actor === g.creator && event.home === home);
  if (g.primary) {
    check(await verifyPrimaryClaim(signed, home));
  } else {
    const name = nameKey(normalize, event.raw);
    check(name.normalized === event.normalized && name.skeleton === event.skeleton &&
      !/^u-[a-f0-9]{64}$/.test(event.normalized) && !graphId(event.normalized) &&
      await verifyNamedClaim(signed, home));
  }
  return Object.freeze({
    namespace: original.id, home, owner: event.actor, raw: event.raw, normalized: event.normalized,
    classification: g.primary ? "public" : event.classification, claimClass: event.claimClass,
    proof: graphRecord(signed).id, timestamp: event.timestamp,
  });
}

function candidate(root, home, genesis, claim, registration = null) {
  const { namespace, owner, era, raw, normalized, classification, claimClass } = root;
  const mirror = registration !== null;
  return Object.freeze({ namespace, home, owner, era, raw, normalized, classification, claimClass,
    proof: graphRecord(claim).id, registration: registration?.id ?? null, mirror, readOnly: mirror,
    provenance: Object.freeze({ genesis, claim, registration }) });
}

export class NamespaceFederation {
  constructor(authority, { normalize, registry, pin, rank }) {
    check(typeof normalize === "function" && typeof pin === "function" &&
      typeof registry?.recognize === "function" && typeof registry.current === "function");
    this.authority = authority;
    this.normalize = normalize;
    this.registry = registry;
    this.pin = pin;
    this.rank = rank;
    const { sql } = authority;
    initializeNames(authority);
    initializeControl(sql);
    sql(`CREATE TABLE IF NOT EXISTS namespace_mirrors(
      registration TEXT PRIMARY KEY, namespace TEXT NOT NULL, home TEXT NOT NULL,
      normalized TEXT NOT NULL, sequence INTEGER NOT NULL, record TEXT NOT NULL,
      UNIQUE(namespace,sequence))`);
    sql("CREATE INDEX IF NOT EXISTS mirror_spelling ON namespace_mirrors(normalized,home)");
    for (const op of ["DELETE", "UPDATE"]) sql(`CREATE TRIGGER IF NOT EXISTS immutable_mirror_${op}
      BEFORE ${op} ON namespace_mirrors BEGIN SELECT RAISE(ABORT,'immutable foreign receipt'); END`);
  }

  #home() {
    const home = this.authority.sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
    check(homeKey(home));
    return home;
  }

  #live(home, registration, current) {
    return home !== this.#home() && this.pin(home) === true && current.active === true &&
      current.issued <= Date.now() && Date.now() < current.expires && this.registry.current(registration) === true;
  }

  async recognize(input, proof) {
    const entry = snapshot(input), registration = snapshot(proof);
    const { home, genesis, claim, current } = entry;
    check(homeKey(home) && home !== this.#home() && this.pin(home) === true && graphId(registration?.id) &&
      JSON.stringify(registration.entry) === JSON.stringify(entry));
    const origin = await verifyOrigin(home, genesis, claim, this.normalize);
    check(origin.classification === "public" && current.home === home && current.namespace === origin.namespace &&
      current.proof === origin.proof && current.classification === origin.classification);
    const head = await this.registry.recognize(entry, registration);
    check(head?.id === registration.id && Object.keys(current).every(k => head[k] === current[k]));
    const { sql, atomic } = this.authority, { namespace, normalized, sequence } = current;
    const record = JSON.stringify(registration);
    return atomic(() => {
      check(this.#live(home, registration.id, current) && !catalogRoot(sql, namespace));
      if (sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='namespace_actions'").length)
        check(!sql("SELECT 1 FROM namespace_actions WHERE namespace=? LIMIT 1", namespace).length);
      const known = sql("SELECT * FROM namespace_mirrors WHERE namespace=? ORDER BY sequence DESC LIMIT 1", namespace)[0];
      if (known?.registration === registration.id) check(known.record === record);
      else {
        check(!known || (known.home === home && known.sequence < sequence));
        sql("INSERT INTO namespace_mirrors VALUES(?,?,?,?,?,?)",
          registration.id, namespace, home, normalized, sequence, record);
      }
      return candidate(current, home, genesis, claim, registration);
    });
  }

  #foreign(column, value, ceiling, home = null) {
    if (!canReadNamespace("public", ceiling)) return [];
    const { sql } = this.authority;
    const rows = sql(`SELECT m.* FROM namespace_mirrors m WHERE m.${column}=?
      AND NOT EXISTS(SELECT 1 FROM namespace_mirrors r WHERE r.namespace=m.namespace AND r.sequence>m.sequence)
      ORDER BY m.home,m.namespace`, value);
    const results = [], homes = new Set();
    for (const row of rows) {
      if (home !== null && row.home !== home) continue;
      const registration = snapshot(JSON.parse(row.record));
      const { home: issuer, current, genesis, claim } = registration.entry;
      check(JSON.stringify(registration) === row.record && Object.keys(registration).join(",") === "id,entry,approvals" &&
        registrationId(registration.entry, registration.approvals) === row.registration &&
        issuer === row.home && current.home === issuer && current.namespace === row.namespace &&
        current.normalized === row.normalized && current.sequence === row.sequence && registration.id === row.registration &&
        current.classification === "public" && current.proof === graphRecord(claim).id);
      if (!this.#live(issuer, registration.id, current)) continue;
      check(!homes.has(issuer));
      homes.add(issuer);
      results.push(candidate(current, issuer, genesis, claim, registration));
    }
    return results;
  }

  async #local(key, ceiling) {
    const { sql } = this.authority;
    const find = () => {
      if (graphId(key)) return key;
      if (validPersonID(key)) return sql("SELECT id FROM primary_namespaces WHERE actor=?", key)[0]?.id;
      return sql("SELECT id FROM namespace_spelling WHERE normalized=?", key)[0]?.id ??
        sql("SELECT namespace FROM namespace_alias WHERE normalized=? AND until_ms>?", key, Date.now())[0]?.namespace;
    };
    const namespace = find();
    if (!namespace) return null;
    const root = catalogRoot(sql, namespace);
    if (!root || root.freeze === "full" || !canReadNamespace(root.classification, ceiling)) return null;
    const table = root.claimClass === "primary" ? "primary_namespaces" : "named_namespace_claims";
    const row = sql(`SELECT claim,claim_id,genesis FROM ${table} WHERE id=?`, namespace)[0];
    const bytes = decoder.decode(row.genesis);
    const genesis = snapshot(JSON.parse(bytes)), claim = snapshot(JSON.parse(row.claim));
    check(JSON.stringify(genesis) === bytes && JSON.stringify(claim) === row.claim);
    const home = this.#home(), origin = await verifyOrigin(home, genesis, claim, this.normalize);
    const current = () => find() === namespace && this.#home() === home &&
      JSON.stringify(root) === JSON.stringify(catalogRoot(sql, namespace));
    check(origin.namespace === namespace && origin.proof === row.claim_id && origin.classification === root.classification &&
      current());
    return Object.freeze({ root: candidate(root, home, genesis, claim), current });
  }

  #mirror(column, key, ceiling, home) {
    const root = this.#foreign(column, key, ceiling, home)[0];
    if (!root) return null;
    const current = () => this.#foreign(column, key, ceiling, home)[0]?.registration === root.registration;
    return Object.freeze({ root, current });
  }

  // Bare strings are local. A qualified reference or exact graph ID
  // bypasses the ranker and cannot fall back to another home on a miss.
  async resolve(reference, ceiling) {
    const scope = await this.prepare(reference, ceiling);
    return scope?.current() ? scope.root : null;
  }

  // Hold the exact name lookup through an asynchronous publication check.
  // The synchronous guard belongs to this process and cannot be serialized.
  async prepare(reference, ceiling) {
    if (graphId(reference)) {
      const local = await this.#local(reference, ceiling);
      return local ?? this.#mirror("namespace", reference, ceiling, null);
    }
    let raw = reference, home = this.#home();
    if (typeof reference === "string") {
      // A malformed qualifier must not become a lookup at the local home.
      const separator = raw.lastIndexOf("@");
      if (separator >= 0) {
        home = raw.slice(separator + 1);
        raw = raw.slice(0, separator);
        check(homeKey(home));
      }
    } else {
      const ref = snapshot(reference);
      check(ref && Object.keys(ref).length === 2 && homeKey(ref.home));
      ({ raw, home } = ref);
    }
    const { normalized } = nameKey(this.normalize, raw);
    if (home === this.#home()) return this.#local(normalized, ceiling);
    return this.#mirror("normalized", normalized, ceiling, home);
  }

  async global(raw, ceiling) {
    const { normalized } = nameKey(this.normalize, raw);
    const local = (await this.#local(normalized, ceiling))?.root;
    const mirrors = this.#foreign("normalized", normalized, ceiling);
    const candidates = Object.freeze(local ? [local, ...mirrors] : mirrors);
    // Ranking has no authority over recognition or provenance. It can
    // only reorder the exact set of eligible, distinct namespace IDs.
    const ranked = candidates.length < 2 ? candidates : this.rank?.(candidates);
    check(Array.isArray(ranked) && ranked.length === candidates.length);
    const available = new Set(candidates), result = [...ranked];
    for (const item of result) check(available.delete(item));
    check(available.size === 0);
    for (const item of mirrors) {
      check(this.#live(item.home, item.registration, item.provenance.registration.entry.current));
    }
    if (local) {
      const current = catalogRoot(this.authority.sql, local.namespace);
      check(current && current.freeze !== "full" && current.era === local.era && current.normalized === local.normalized &&
        current.classification === local.classification);
    }
    return Object.freeze(result);
  }
}
