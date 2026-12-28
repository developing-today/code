// #32497. One private registry, with a locally pinned operator set. A
// registration can identify candidates. It cannot authorize local writes.
import { validPersonID } from "./linked-ids.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";
import { catalogRoot, initializeControl } from "./namespace-state.mjs";
import { verifyOrigin } from "./namespace-federation.mjs";

const schema = "id.namespace.home/v1";
const fields = ["schema", "registry", "home", "namespace", "proof", "owner", "era", "raw", "normalized",
  "classification", "claimClass", "sequence", "previous", "issued", "expires", "active"];
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });
const graphId = value => typeof value === "string" && stableId.test(value);
const key = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const signature = value => typeof value === "string" && /^[0-9a-f]{128}$/.test(value);
const unhex = value => Uint8Array.from(value.match(/../g), pair => parseInt(pair, 16));
const bytes = (domain, value) => encoder.encode(domain + "\n" + JSON.stringify(value));
const fresh = (state, now) => state.issued <= now && now < state.expires;

function check(ok) {
  if (!ok) throw Object.assign(Error("Namespace registration refused"), { code: "federation" });
}

// Snapshot before any await. Only plain, bounded JSON records are admitted.
// Inputs cannot install getters or serialization hooks in signed bytes.
function snapshot(input) {
  let remaining = 512, units = 65536;
  function copy(value, depth) {
    check(--remaining >= 0 && depth <= 8);
    if (value === null || typeof value === "boolean" || Number.isSafeInteger(value) && !Object.is(value, -0))
      return value;
    if (typeof value === "string") {
      check((units -= value.length) >= 0 && !/[\ud800-\udfff]/u.test(value));
      return value;
    }
    check(value && typeof value === "object");
    const array = Array.isArray(value);
    check(array ? Object.getPrototypeOf(value) === Array.prototype :
      [Object.prototype, null].includes(Object.getPrototypeOf(value)));
    const names = Reflect.ownKeys(value);
    if (array) check(names.pop() === "length" && names.length === value.length && names.length <= 32);
    check(names.length <= 32);
    const output = array ? [] : {};
    for (const [index, name] of names.entries()) {
      check(typeof name === "string" && /^[a-zA-Z0-9]{1,32}$/.test(name) &&
        !["constructor", "prototype", "toJSON"].includes(name) && (!array || name === String(index)));
      const field = Object.getOwnPropertyDescriptor(value, name);
      check(field?.enumerable && Object.hasOwn(field, "value"));
      output[name] = copy(field.value, depth + 1);
    }
    return Object.freeze(output);
  }
  return copy(input, 0);
}
export { snapshot as federationSnapshot };

function exact(value, keys) {
  check(value && typeof value === "object" && !Array.isArray(value));
  const actual = Object.keys(value);
  check(actual.length === keys.length && keys.every((name, i) => name === actual[i]));
}

async function sign(privateKey, message) {
  const data = await crypto.subtle.sign("Ed25519", privateKey, message);
  return Array.from(new Uint8Array(data), byte => byte.toString(16).padStart(2, "0")).join("");
}

async function verify(signer, proof, message) {
  check(key(signer) && signature(proof));
  const publicKey = await crypto.subtle.importKey("raw", unhex(signer), "Ed25519", false, ["verify"]);
  check(await crypto.subtle.verify("Ed25519", publicKey, unhex(proof), message));
}

function state(current) {
  exact(current, fields);
  const { registry, home, namespace, proof, owner, era, raw, normalized, classification, claimClass,
    sequence, previous, issued, expires, active } = current;
  check(current.schema === schema && graphId(registry) && key(home) && graphId(namespace) &&
    graphId(proof) && graphId(era) && (validPersonID(owner) ||
      typeof owner === "string" && owner.startsWith("group:") && graphId(owner.slice(6))) &&
    [raw, normalized].every(s => typeof s === "string" && s.length && encoder.encode(s).length <= 256) &&
    classification === "public" && ["primary", "standard", "verified"].includes(claimClass) &&
    typeof active === "boolean" && Number.isSafeInteger(sequence) && sequence > 0 &&
    (sequence === 1 ? previous === null && active : graphId(previous)) &&
    Number.isSafeInteger(issued) && issued >= 0 && Number.isSafeInteger(expires) &&
    issued < expires && expires - issued <= 30 * 86_400_000);
  return current;
}

export async function signHome(privateKey, input) {
  const packet = snapshot(input);
  exact(packet, ["home", "genesis", "claim", "current"]);
  check(packet.home === state(packet.current).home);
  const signature = await sign(privateKey, bytes(schema, packet.current));
  return Object.freeze({ ...packet, signature });
}

// The authenticated home pins an exact original receipt and the current
// ownership era. A new owner cannot inherit the old verification badge.
export async function verifyHome(input, { registry, home, normalize }) {
  const entry = snapshot(input);
  exact(entry, ["home", "genesis", "claim", "current", "signature"]);
  const current = state(entry.current);
  check(entry.home === home && current.home === home && current.registry === registry);
  await verify(home, entry.signature, bytes(schema, current));
  const original = await verifyOrigin(home, entry.genesis, entry.claim, normalize);
  check(original.home === home && original.namespace === current.namespace && original.proof === current.proof &&
    original.classification === "public" && original.timestamp <= current.issued);
  const { owner, era, raw, normalized, claimClass } = current;
  check(era !== original.proof || owner === original.owner);
  if (original.claimClass === "primary") {
    // A consolidated account keeps its original permanent primary alias.
    check(claimClass === "primary" && validPersonID(owner) &&
      raw === original.raw && normalized === original.normalized);
  } else {
    check(claimClass !== "primary" && normalize(raw).normalized === normalized &&
      !/^u-[0-9a-f]{64}$/.test(normalized) && !graphId(normalized));
    if (claimClass === "verified") check(original.claimClass === "verified" &&
      era === original.proof && normalized === original.normalized);
  }
  check(fresh(current, Date.now()));
  return current;
}

// Trusted catalog exporter. No secret material crosses the authority API.
// A local claim never automatically becomes a global listing.
export async function registerLocal(authority, { registry, namespace, normalize, sequence, previous, expires, active }) {
  const { sql } = authority;
  initializeControl(sql);
  function read() {
    const root = catalogRoot(sql, namespace);
    check(root?.classification === "public" && (!active || (root.freeze !== "full" && root.raw)));
    const table = root.claimClass === "primary" ? "primary_namespaces" : "named_namespace_claims";
    const row = sql("SELECT genesis,claim,claim_id FROM " + table + " WHERE id=?", namespace)[0];
    const claim = JSON.parse(row.claim);
    const genesis = JSON.parse(decoder.decode(new Uint8Array(row.genesis)));
    const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0].home;
    return { root, home, genesis, claim, proof: row.claim_id };
  }
  const pinned = read();
  const { root, home, genesis, claim, proof } = pinned;
  const current = state(Object.freeze({
    schema, registry, home, namespace, proof, owner: root.owner, era: root.era,
    raw: root.raw ?? claim.event.raw, normalized: root.normalized ?? claim.event.normalized,
    classification: root.classification, claimClass: root.claimClass, sequence, previous,
    issued: Date.now(), expires, active,
  }));
  const entry = snapshot({ home, genesis, claim, current, signature: await authority.signHomeState(current) });
  await verifyHome(entry, { registry, home, normalize });
  check(JSON.stringify(read()) === JSON.stringify(pinned));
  return entry;
}

function approvalMessage(operator, entry) {
  const registration = graphRecord({ schema: "id.namespace.registration/v1", entry }).id;
  return bytes("id.namespace.approval/v1", { registry: entry.current.registry, home: entry.home, registration, operator });
}

export async function approveHome(privateKey, operator, input) {
  const entry = snapshot(input);
  check(key(operator));
  return Object.freeze({ operator, signature: await sign(privateKey, approvalMessage(operator, entry)) });
}

export const registrationId = (entry, approvals) => graphRecord({ schema: "id.namespace.global/v1", entry, approvals }).id;
const newest = `NOT EXISTS(SELECT 1 FROM registry_entries newer WHERE newer.registry=e.registry
  AND newer.namespace=e.namespace AND newer.sequence>e.sequence)`;

export class GlobalRegistry {
  #operators;
  #threshold;
  #registry;
  #normalize;
  #authority;

  constructor(authority, { registry, operators, threshold = 2, normalize }) {
    const roster = snapshot(operators);
    check(graphId(registry) && Array.isArray(roster) && Number.isInteger(threshold) && threshold >= 2 &&
      roster.length >= threshold && roster.every(key) && new Set(roster).size === roster.length &&
      typeof normalize === "function");
    this.#authority = authority;
    this.#operators = new Set(roster);
    this.#threshold = threshold;
    this.#registry = registry;
    this.#normalize = normalize;
    const policy = graphRecord({ schema: "id.namespace.governance/v1", registry,
      operators: [...roster].sort(), threshold }).id;
    const { sql, atomic } = authority;
    sql("CREATE TABLE IF NOT EXISTS registry_policy(registry TEXT PRIMARY KEY, policy TEXT NOT NULL)");
    sql(`CREATE TABLE IF NOT EXISTS registry_entries(
      id TEXT PRIMARY KEY, registry TEXT NOT NULL, home TEXT NOT NULL, namespace TEXT NOT NULL,
      normalized TEXT NOT NULL, sequence INTEGER NOT NULL, issued INTEGER NOT NULL,
      expires INTEGER NOT NULL, active INTEGER NOT NULL, record TEXT NOT NULL,
      UNIQUE(registry,namespace,sequence))`);
    sql("CREATE INDEX IF NOT EXISTS registry_names ON registry_entries(registry,normalized,home,namespace)");
    for (const table of ["registry_policy", "registry_entries"]) for (const op of ["UPDATE", "DELETE"])
      sql(`CREATE TRIGGER IF NOT EXISTS immutable_${table}_${op} BEFORE ${op} ON ${table}
        BEGIN SELECT RAISE(ABORT,'immutable registry record'); END`);
    atomic(() => {
      sql("INSERT OR IGNORE INTO registry_policy VALUES(?,?)", registry, policy);
      check(sql("SELECT policy FROM registry_policy WHERE registry=?", registry)[0]?.policy === policy);
    });
  }

  async #verify(entry, approvals) {
    check(Array.isArray(approvals) && approvals.length >= this.#threshold && approvals.length <= this.#operators.size);
    await verifyHome(entry, { registry: this.#registry, home: entry.home, normalize: this.#normalize });
    const seen = new Set();
    for (const approval of approvals) {
      exact(approval, ["operator", "signature"]);
      const { operator, signature } = approval;
      check(this.#operators.has(operator) && !seen.has(operator));
      seen.add(operator);
      await verify(operator, signature, approvalMessage(operator, entry));
    }
    check(fresh(entry.current, Date.now()));
  }

  #stored(row) {
    const proof = snapshot(JSON.parse(row.record));
    exact(proof, ["id", "entry", "approvals"]);
    const { id, entry, approvals } = proof;
    const value = state(entry.current);
    check(JSON.stringify(proof) === row.record && id === row.id && registrationId(entry, approvals) === id &&
      value.registry === this.#registry && row.registry === value.registry &&
      value.home === entry.home && value.home === row.home && value.namespace === row.namespace &&
      value.normalized === row.normalized && value.sequence === row.sequence && value.issued === row.issued &&
      value.expires === row.expires && Number(value.active) === row.active);
    return proof;
  }

  async submit(input, votes) {
    const entry = snapshot(input), approvals = snapshot(votes);
    await this.#verify(entry, approvals);
    const ordered = Object.freeze([...approvals].sort((a, b) => a.operator < b.operator ? -1 : 1));
    const id = registrationId(entry, ordered);
    const proof = Object.freeze({ id, entry, approvals: ordered });
    const { namespace, home, sequence, previous, normalized, issued, expires, active } = entry.current;
    const { sql, atomic } = this.#authority;
    return atomic(() => {
      const now = Date.now();
      check(fresh(entry.current, now));
      const prior = sql(`SELECT * FROM registry_entries WHERE registry=? AND namespace=?
        ORDER BY sequence DESC LIMIT 1`, this.#registry, namespace)[0];
      if (prior) {
        const last = this.#stored(prior).entry.current;
        check(prior.home === home && prior.id === previous && last.sequence + 1 === sequence &&
          last.issued <= issued && last.proof === entry.current.proof &&
          (last.owner === entry.current.owner || last.era !== entry.current.era));
      } else check(sequence === 1);
      // Spelling uniqueness is per home. Across homes, preserve every ID.
      if (active) check(!sql(`SELECT 1 FROM registry_entries e WHERE registry=? AND home=? AND normalized=?
        AND namespace<>? AND active=1 AND expires>? AND ${newest} LIMIT 1`,
      this.#registry, home, normalized, namespace, now).length);
      sql("INSERT INTO registry_entries VALUES(?,?,?,?,?,?,?,?,?,?)", id, this.#registry, home, namespace,
        normalized, sequence, issued, expires, active ? 1 : 0, JSON.stringify(proof));
      return proof;
    });
  }

  // Synchronous head check for the mirror's final transaction. Heads are
  // append-only and the newest row wins even if withdrawn or expired.
  current(id) {
    try {
      if (!graphId(id)) return false;
      const row = this.#authority.sql(`SELECT * FROM registry_entries e WHERE registry=? AND id=?
        AND active=1 AND ${newest}`, this.#registry, id)[0];
      return !!row && fresh(this.#stored(row).entry.current, Date.now());
    } catch { return false; }
  }

  async recognize(input, proof) {
    const entry = snapshot(input), saved = snapshot(proof);
    exact(saved, ["id", "entry", "approvals"]);
    check(JSON.stringify(entry) === JSON.stringify(saved.entry) &&
      registrationId(entry, saved.approvals) === saved.id && this.current(saved.id));
    await this.#verify(entry, saved.approvals);
    check(this.current(saved.id));
    return Object.freeze({ id: saved.id, ...entry.current });
  }

  async discover(raw) {
    const normalized = this.#normalize(raw).normalized, now = Date.now();
    const rows = this.#authority.sql(`SELECT * FROM registry_entries e WHERE registry=? AND normalized=?
      AND active=1 AND issued<=? AND expires>? AND ${newest} ORDER BY home,namespace`,
    this.#registry, normalized, now, now);
    const results = [];
    for (const row of rows) {
      const proof = this.#stored(row);
      await this.recognize(proof.entry, proof);
      results.push(proof);
    }
    return Object.freeze(results.filter(proof => this.current(proof.id)));
  }
}
