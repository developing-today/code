// #32496. Private account-catalog authority for explicit server answers.
// Reserved roots are never primary, name-claim, group or control principals.
import { digest } from "../graph/pack.mjs";
import { splitName, versionRank } from "./graph-names.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { actionId, chainId, decode, initializeNamespaceActions, recordId, verifyActor } from "./namespace-delegates.mjs";
import { canReadNamespace, RESERVED_NAMESPACES } from "./namespace-policy.mjs";
import { graphRecord, primaryGenesis, stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { snapshotNamespaceAction } from "./namespace-signatures.mjs";
import { TakedownPolicy } from "./takedown-policy.mjs";
import { activeAccount, initializeNames } from "./namespace-state.mjs";

const via = "server-canonical";
const graphId = id => typeof id === "string" && stableId.test(id);
const hex = key => typeof key === "string" && /^[0-9a-f]{64}$/.test(key);

function check(ok) {
  if (!ok) throw Object.assign(Error("Canonical namespace refused"), { code: "canonical" });
}

function origin(home, operator, normalized) {
  return graphRecord({ schema: "id.namespace.genesis/v1", home, creator: operator, reserved: normalized });
}

function direct(event, root) {
  check(event.operation === "publish" && event.namespace === root.namespace && event.era === root.era &&
    event.owner === root.owner && event.actor === root.owner && event.grant === null);
}

function binding(root, record, seq, rule) {
  const { namespace, normalized, owner, home, classification } = root;
  const { path, version, target } = record.event;
  const trace = { via, namespace, normalized, operator: owner, home, binding: record.id, rule };
  return { ...record, seq, namespace, normalized, owner, classification, path, version, target, via, trace };
}

export class CanonicalNamespaces {
  #authority;
  #operator;
  #normalize;
  #key;
  #exists;
  #takedowns;

  constructor(authority, { operator, key, normalize, exists }) {
    check(validPersonID(operator) && [key, normalize, exists].every(fn => typeof fn === "function"));
    this.#authority = authority;
    this.#takedowns = new TakedownPolicy(authority);
    this.#operator = operator;
    this.#normalize = normalize;
    this.#key = key;
    this.#exists = exists;
    const { sql, atomic } = authority;
    initializeNames(authority);
    initializeNamespaceActions(sql);
    sql(`CREATE TABLE IF NOT EXISTS namespace_canonical(
      id TEXT PRIMARY KEY, normalized TEXT UNIQUE NOT NULL, home TEXT NOT NULL,
      operator TEXT NOT NULL REFERENCES primary_namespaces(actor), genesis BLOB NOT NULL)`);
    for (const op of ["UPDATE", "DELETE"])
      sql(`CREATE TRIGGER IF NOT EXISTS immutable_canonical_${op} BEFORE ${op} ON namespace_canonical
        BEGIN SELECT RAISE(ABORT,'immutable canonical namespace'); END`);
    atomic(() => {
      // Install only actual reserved strings. The shape reservations for
      // primary accounts and graph IDs are never operator namespaces.
      const home = this.#home();
      for (const normalized of RESERVED_NAMESPACES) {
        const previous = sql("SELECT id FROM namespace_canonical WHERE normalized=?", normalized)[0];
        if (previous) {
          check(this.namespace(previous.id).normalized === normalized);
          continue;
        }
        const genesis = origin(home, operator, normalized);
        check(!sql("SELECT 1 FROM namespace_spelling WHERE normalized=?", normalized).length &&
          !sql("SELECT 1 FROM namespace_alias WHERE normalized=? AND until_ms>?", normalized, Date.now()).length &&
          !sql("SELECT 1 FROM namespace_actions WHERE namespace=? LIMIT 1", genesis.id).length);
        sql("INSERT INTO namespace_canonical VALUES(?,?,?,?,?)", genesis.id, normalized, home, operator, genesis.bytes.buffer);
      }
    });
  }

  #home() {
    const { sql } = this.#authority;
    const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
    check(hex(home) && sql("SELECT id FROM primary_namespaces WHERE actor=?", this.#operator)[0]?.id ===
      primaryGenesis(home, this.#operator).id);
    return home;
  }

  namespace(key) {
    const { sql } = this.#authority;
    const home = this.#home(), owner = this.#operator;
    let row;
    if (graphId(key)) row = sql("SELECT * FROM namespace_canonical WHERE id=?", key)[0];
    else {
      check(typeof key === "string");
      const name = this.#normalize(key);
      check(name?.raw === key && RESERVED_NAMESPACES.includes(name.normalized));
      row = sql("SELECT * FROM namespace_canonical WHERE normalized=?", name.normalized)[0];
    }
    check(row && RESERVED_NAMESPACES.includes(row.normalized) && row.home === home && row.operator === owner);
    const genesis = origin(home, owner, row.normalized);
    check(genesis.id === row.id && digest(new Uint8Array(row.genesis)) === genesis.file.hash);
    return { namespace: row.id, normalized: row.normalized, owner, home, era: row.id, genesis,
      classification: "public", via };
  }

  #review(event, key, binding) {
    const { sql } = this.#authority;
    const root = this.namespace(event.namespace);
    direct(event, root);
    check(activeAccount(sql, root.owner) && this.#key(root.owner) === key &&
      this.#exists(event.target, root.classification) === true &&
      !this.#takedowns.bindingMarks({ ...event, binding }).some(mark => mark.state === "suspended") &&
      !sql("SELECT 1 FROM namespace_actions WHERE actor=? AND nonce=?", root.owner, event.nonce).length);
    const at = Date.now();
    check(event.at <= at);
    return { root, at };
  }

  async commit(input) {
    const signed = snapshotNamespaceAction(input), { event } = signed;
    const { sql, atomic } = this.#authority;
    direct(event, this.namespace(event.namespace));
    const key = this.#key(this.#operator);
    await verifyActor(key, signed);
    const { root, at } = atomic(() => this.#review(event, key));
    const action = actionId(signed), chain = [];
    const receipt = await this.#authority.attestAction(action, chainId(chain), null, "public", key, at);
    const stamp = receipt.event;
    check(stamp.action === action && stamp.chain === chainId(chain) && stamp.member === null &&
      stamp.classification === "public" && !stamp.underDispute && stamp.key === key && stamp.timestamp === at &&
      await verifyActionReceipt(receipt, root.home));
    const record = { signed, receipt, chain }, id = recordId(record);
    return atomic(() => {
      const final = this.#review(event, key, id);
      check(final.root.home === root.home && final.at >= at);
      const row = sql(`INSERT INTO namespace_actions(id,namespace,classification,actor,nonce,record,path,rank,revoked)
        VALUES(?,?,'public',?,?,?,?,?,NULL) RETURNING *`, id, root.namespace,
        root.owner, event.nonce, JSON.stringify(record), event.path, versionRank(event.version))[0];
      return binding(root, decode(row), row.seq, "publish");
    });
  }

  #read(key, path, ceiling) {
    check(canReadNamespace("public", ceiling));
    const root = this.namespace(key);
    check(typeof path === "string" && splitName(root.namespace + "/" + path)?.path === path);
    return root;
  }

  // Check both signatures with the historical actor key vouched for by
  // this home. A later operator key rotation does not erase earlier acts.
  async #verify(root, row) {
    const record = decode(row);
    const { receipt, signed, chain } = record, stamp = receipt.event;
    check(record.id === row.id && record.event === signed.event);
    direct(signed.event, root);
    check(Array.isArray(chain) && !chain.length && stamp.member === null && !stamp.underDispute &&
      stamp.classification === "public" && stamp.timestamp >= record.event.at &&
      await verifyActionReceipt(receipt, root.home));
    await verifyActor(stamp.key, signed);
    return record;
  }

  async resolve(key, path, ceiling, version = null) {
    const root = this.#read(key, path, ceiling);
    const rank = version === null ? null : versionRank(version);
    check(version === null || (rank !== null && rank !== ""));
    const select = () => this.#authority.sql(`SELECT * FROM namespace_actions WHERE namespace=? AND path=?
      ${rank === null ? "" : "AND rank=?"} ORDER BY rank DESC,seq DESC LIMIT 1`,
      root.namespace, path, ...(rank === null ? [] : [rank]))[0];
    const row = select();
    check(row);
    const record = await this.#verify(root, row);
    // Do not return a superseded result if a repoint raced verification.
    check(this.namespace(key).namespace === root.namespace && select()?.id === record.id &&
      this.#exists(record.event.target, "public") === true);
    const result = binding(root, record, row.seq, rank === null ? "newest" : "version");
    const marks = this.#takedowns.bindingMarks({ ...record.event, binding: record.id });
    check(!marks.some(mark => mark.state === "suspended"));
    if (marks.length) result.trace.takedowns = marks;
    return result;
  }

  async history(key, path, ceiling, before = Number.MAX_SAFE_INTEGER) {
    const root = this.#read(key, path, ceiling);
    check(Number.isSafeInteger(before) && before > 0);
    const rows = this.#authority.sql(`SELECT * FROM namespace_actions WHERE namespace=? AND path=?
      AND seq<? ORDER BY seq DESC LIMIT 50`, root.namespace, path, before);
    const records = await Promise.all(rows.map(row => this.#verify(root, row)));
    check(this.namespace(key).namespace === root.namespace);
    return records.map((record, i) => this.#exists(record.event.target, "public") === true ?
      binding(root, record, rows[i].seq, "history") :
      { seq: rows[i].seq, via, trace: { via }, status: "withheld" });
  }
}
