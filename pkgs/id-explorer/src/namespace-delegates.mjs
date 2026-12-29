// Private, authoritative catalog. The trust callbacks are synchronous
// projections of verified host records. No caller-provided key, group list,
// target availability, ownership or ceiling is accepted in their place.
import { activeAccount, catalogRoot, initializeControl, liveState } from "./namespace-state.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord, stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { snapshotNamespaceAction, verifyNamespaceAction } from "./namespace-signatures.mjs";
import { attenuates, permits, MAX_DELEGATION_DEPTH } from "./meadowcap.mjs";
import { TakedownPolicy } from "./takedown-policy.mjs";
import { versionRank, splitName } from "./graph-names.mjs";

const hexKey = key => typeof key === "string" && /^[0-9a-f]{64}$/.test(key);
const graphId = id => typeof id === "string" && stableId.test(id);
const actionId = signed => graphRecord({ schema: "id.namespace.signed/v1", signed }).id;
const chainId = ids => graphRecord({ schema: "id.namespace.chain/v1", ids }).id;
const recordId = row => graphRecord({ schema: "id.namespace.authorization-record/v1", ...row }).id;

function check(value) {
  if (!value) throw Error("Namespace action refused");
}

async function verifyActor(key, signed) {
  check(hexKey(key));
  const bytes = Uint8Array.from(key.match(/../g), pair => parseInt(pair, 16));
  const signer = await crypto.subtle.importKey("raw", bytes, "Ed25519", false, ["verify"]);
  check(await verifyNamespaceAction(signer, signed));
}

function decode(row) {
  check(row);
  const record = JSON.parse(row.record);
  // Restores can recompute the outer ID. No unsigned fields may
  // shadow signed content when we project a binding from the journal.
  check(record && Object.keys(record).length === 3 &&
    ["signed", "receipt", "chain"].every(key => Object.hasOwn(record, key)) && Array.isArray(record.chain));
  const { event } = record.signed;
  check(recordId(record) === row.id && event.namespace === row.namespace &&
    row.actor === event.actor && row.nonce === event.nonce && row.path === (event.path ?? null) &&
    row.rank === (event.path ? versionRank(event.version) : null) &&
    row.revoked === (event.operation === "revoke" ? event.target : null) &&
    record.receipt.event.classification === row.classification &&
    record.receipt.event.action === actionId(record.signed) && record.receipt.event.chain === chainId(record.chain));
  return { id: row.id, event, signed: record.signed, receipt: record.receipt, chain: record.chain };
}

export function initializeNamespaceActions(sql) {
  initializeControl(sql);
  sql(`CREATE TABLE IF NOT EXISTS namespace_actions(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, namespace TEXT NOT NULL, classification TEXT NOT NULL,
    actor TEXT NOT NULL, nonce TEXT NOT NULL, record TEXT NOT NULL, path TEXT, rank TEXT,
    revoked TEXT UNIQUE, UNIQUE(actor,nonce))`);
  sql("CREATE INDEX IF NOT EXISTS namespace_bindings ON namespace_actions(namespace,path,rank,seq)");
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS immutable_namespace_action_${op}
    BEFORE ${op} ON namespace_actions BEGIN SELECT RAISE(ABORT,'immutable namespace action'); END`);
}

export class NamespaceDelegates {
  #takedowns;

  constructor(authority, trust) {
    this.authority = authority;
    this.#takedowns = new TakedownPolicy(authority);
    this.trust = trust;
    initializeNamespaceActions(authority.sql);
  }

  #principal(namespace) {
    const { sql } = this.authority;
    const root = catalogRoot(sql, namespace);
    if (root) return root;
    // A group assertion can never confer authority over a reserved root.
    if (sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='namespace_canonical'").length)
      check(!sql("SELECT 1 FROM namespace_canonical WHERE id=?", namespace).length);
    // Pinning a foreign root never makes its path a local group, even
    // after expiry or withdrawal of the mirror.
    if (sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='namespace_mirrors'").length)
      check(!sql("SELECT 1 FROM namespace_mirrors WHERE namespace=? LIMIT 1", namespace).length);
    const group = this.trust.group?.(namespace);
    check(group && group.namespace === namespace && typeof group.owner === "string" &&
      group.owner.startsWith("group:") && graphId(group.owner.slice(6)) && graphId(group.era));
    return liveState(sql, namespace, group);
  }

  #grant(id, event) {
    const row = decode(this.authority.sql(`SELECT * FROM namespace_actions WHERE id=? AND namespace=?
      AND NOT EXISTS(SELECT 1 FROM namespace_actions WHERE revoked=?)`, id, event.namespace, id)[0]);
    check(row.event.operation === "grant" && row.event.owner === event.owner && row.event.era === event.era);
    return row;
  }

  // Re-evaluate the whole path, including revocation and classification,
  // again in the insertion transaction after every asynchronous check.
  #review(event, draft = false, binding) {
    const { namespace, owner, era, actor, grant, operation } = event;
    const { sql } = this.authority;
    const current = this.#principal(namespace);
    check(current.freeze === "none" || (current.freeze === "control" && operation === "publish"));
    const key = this.trust.key(actor), ceiling = this.trust.ceiling(actor);
    const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
    const at = Date.now();
    check(activeAccount(sql, actor) && hexKey(home) && hexKey(key) && current.owner === owner && current.era === era &&
      canReadNamespace(current.classification, ceiling) && event.at <= at);
    check(!sql("SELECT 1 FROM namespace_actions WHERE actor=? AND nonce=?", actor, event.nonce).length);
    // Control operations and unpublished drafts do not resolve a name.
    // A prior binding's restriction does not govern a replacement binding.
    if (operation === "publish" && !draft) {
      check(this.trust.exists(event.target, current.classification) === true);
      check(!this.#takedowns.bindingMarks({ ...event, binding }).some(mark => mark.state === "suspended"));
    }
    if (operation === "grant") check(event.area.end > at && event.area.start >= event.at);
    const target = operation === "revoke" ? this.#grant(event.target, event).event.area : null;
    const lineage = [];
    let member = null;
    if (grant === null) {
      if (owner.startsWith("group:")) {
        member = this.trust.membership(owner, actor, operation, namespace, era);
        check(graphId(member));
      } else check(actor === owner);
    } else {
      let child = event;
      while (child.grant !== null) {
        check(lineage.length <= MAX_DELEGATION_DEPTH);
        const parent = this.#grant(child.grant, event);
        const area = parent.event.area;
        const action = child.operation === "publish" ? "publish" :
          child.operation === "revoke" && target.role !== "publish" ? "admin" : "manage-delegates";
        const path = child.operation === "grant" ? child.area.prefix :
          child.operation === "revoke" ? target.prefix : child.path;
        check(parent.receipt.event.timestamp <= child.at && area.start <= child.at &&
          permits(area, { namespace, at, path, recipient: child.actor, operation: action }));
        if (child.operation === "grant") check(attenuates(area, child.area));
        check(parent.receipt.event.classification === current.classification &&
          activeAccount(sql, parent.event.actor) && this.trust.key(parent.event.actor) === parent.receipt.event.key);
        lineage.unshift(parent);
        child = parent.event;
      }
      if (owner.startsWith("group:")) {
        const proof = this.trust.membership(owner, child.actor, "grant", namespace, era);
        check(graphId(proof) && proof === lineage[0].receipt.event.member);
      } else check(child.actor === owner);
    }
    const ids = lineage.map(row => row.id);
    return { home, key, member, disputed: current.freeze === "control", classification: current.classification, ids, at, lineage };
  }

  async #verifyLineage({ home, ids, lineage }) {
    for (const [index, row] of lineage.entries()) {
      const evidence = row.receipt.event;
      check(evidence.action === actionId(row.signed) && evidence.chain === chainId(ids.slice(0, index)) &&
        await verifyActionReceipt(row.receipt, home));
      await verifyActor(evidence.key, row.signed);
    }
  }

  // Eligibility for a private draft, never a namespace binding. A real
  // publication still requires the signed action and existing target.
  // The submitting actor must hold BOTH current group authority and a
  // non-empty delegated path. Recheck synchronously at the package write.
  async publisherScope({ namespace, grant, actor, path }) {
    const { owner, era } = this.#principal(namespace);
    check(owner.startsWith("group:") && graphId(grant) && graphId(era) && graphId(namespace));
    const event = { actor, namespace, owner, era, grant, path, operation: "publish",
      at: Date.now(), nonce: crypto.randomUUID() };
    const membership = () => this.trust.membership(owner, actor, "publish", namespace, era);
    const member = membership();
    check(graphId(member));
    const before = this.#review(event, true);
    await this.#verifyLineage(before);
    const lineage = chainId(before.ids);
    const current = () => {
      const live = this.#review(event, true);
      check(live.key === before.key && live.home === before.home && live.at >= before.at &&
        live.classification === before.classification && live.disputed === before.disputed &&
        chainId(live.ids) === lineage && membership() === member);
      return true;
    };
    current();
    return Object.freeze({ actor, owner, era, namespace, path, member, grant, lineage, current });
  }

  async commit(input) {
    const signed = snapshotNamespaceAction(input);
    const { event } = signed;
    const key = this.trust.key(event.actor);
    await verifyActor(key, signed);
    const { sql, atomic } = this.authority;
    const before = atomic(() => this.#review(event));
    check(before.key === key);
    const { home, classification, ids, member, at, disputed } = before;
    await this.#verifyLineage(before);
    const receipt = await this.authority.attestAction(actionId(signed), chainId(ids), member, classification, key, at, disputed);
    const attested = receipt.event;
    check(Boolean(attested.underDispute) === disputed && attested.action === actionId(signed) && attested.chain === chainId(ids) &&
      attested.classification === classification && attested.member === member &&
      attested.timestamp === at && attested.key === key && await verifyActionReceipt(receipt, home));
    const record = { signed, receipt, chain: ids };
    const id = recordId(record);
    return atomic(() => {
      const final = this.#review(event, false, id);
      check(final.disputed === disputed && final.at >= at && final.home === home && final.key === key && final.member === member &&
        final.classification === classification && chainId(final.ids) === receipt.event.chain);
      const row = sql(`INSERT INTO namespace_actions(id,namespace,classification,actor,nonce,record,path,rank,revoked)
        VALUES(?,?,?,?,?,?,?,?,?) RETURNING *`, id, event.namespace, classification, event.actor, event.nonce,
      JSON.stringify(record), event.path ?? null, event.path ? versionRank(event.version) : null,
      event.operation === "revoke" ? event.target : null)[0];
      return decode(row);
    });
  }

  // Only the host supplies a reader ceiling. Revoke and expiry affect new
  // acts. Committed bindings retain the original signer and chain IDs.
  history(namespace, path, ceiling, before = Number.MAX_SAFE_INTEGER) {
    check(splitName(namespace + "/" + path)?.path === path && graphId(namespace) &&
      Number.isSafeInteger(before) && before > 0);
    const current = this.#principal(namespace);
    check(current.freeze !== "full" && canReadNamespace(current.classification, ceiling));
    return this.authority.sql(`SELECT * FROM namespace_actions WHERE namespace=? AND path=?
      AND seq<? ORDER BY seq DESC LIMIT 50`, namespace, path, before)
      .filter(row => canReadNamespace(row.classification, ceiling))
      .map(row => ({ ...decode(row), seq: row.seq }));
  }
}

export { actionId, chainId, recordId, verifyActor, decode };
