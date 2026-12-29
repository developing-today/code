// The catalog is the only writer. Control commands never confer delegated
// authority. The host's trust adapter reads authenticated account evidence.
import { initializeEvents } from "./account-notification-events.mjs";
import { deliverOwnerNotice } from "./namespace-owner-notices.mjs";
import { initializeStanding, applyStanding } from "./namespace-standing.mjs";
import { initializeSuccession, applySuccession } from "./namespace-succession.mjs";
import { initializeDormancy, applyDormancy, dormantList } from "./namespace-dormancy.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { graphRecord, stableId, verifyActionReceipt } from "./namespace-registry.mjs";
import { activeAccount, catalogRoot, initializeControl, initializeNames } from "./namespace-state.mjs";
import { canReadNamespace, reservedNamespace } from "./namespace-policy.mjs";
import { snapshotControl, verifyControl } from "./namespace-control-signatures.mjs";
import { initializeTransfers, applyTransfer, forceTransfer } from "./namespace-transfer.mjs";
import { initializeDisputes, applyDispute, disputeFreeze, disputeView } from "./namespace-disputes.mjs";

const succession = new Set(["designate", "cancel-designation", "activate"]);
const dormancy = new Set(["detect", "notice", "request-claim", "approve-claim"]);
const transfer = new Set(["offer", "withdraw", "accept", "expire", "merge", "merge-appeal"]);
const graphId = id => typeof id === "string" && stableId.test(id);
const recordId = (signed, receipt) => graphRecord({ schema: "id.namespace.control-record/v1", signed, receipt }).id;
function check(ok) {
  if (!ok) throw Error("Namespace control refused");
}

export class NamespaceControl {
  constructor(authority, trust) {
    this.authority = authority;
    this.trust = trust;
    const { sql } = authority;
    initializeNames(authority);
    initializeControl(sql);
    initializeStanding(sql);
    initializeDormancy(sql);
    initializeSuccession(sql);
    initializeTransfers(sql);
    initializeDisputes(sql);
    initializeEvents(sql);
    for (const table of ["namespace_dispute_notices", "namespace_dormancy_notices"])
      sql(`CREATE INDEX IF NOT EXISTS pending_${table} ON ${table}(created,event_id) WHERE delivered IS NULL`);
    sql(`CREATE TABLE IF NOT EXISTS namespace_controls(
      seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, namespace TEXT NOT NULL, actor TEXT NOT NULL,
      nonce TEXT NOT NULL, signed TEXT NOT NULL, receipt TEXT NOT NULL, UNIQUE(actor, nonce))`);
    sql("CREATE INDEX IF NOT EXISTS namespace_commands ON namespace_controls(namespace,seq)");
    for (const table of ["namespace_controls","namespace_eras"]) {
      for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS protect_${table}_${op}
        BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable control event'); END`);
    }
  }

  #lookup(namespace) {
    check(graphId(namespace));
    const root = catalogRoot(this.authority.sql, namespace);
    check(root);
    return root;
  }

  #record(id) {
    check(graphId(id));
    const row = this.authority.sql("SELECT * FROM namespace_controls WHERE id=?", id)[0];
    check(row);
    const signed = JSON.parse(row.signed), receipt = JSON.parse(row.receipt);
    check(recordId(signed, receipt) === id);
    return { id, event: signed.event, signed, receipt, now: receipt.event.timestamp };
  }

  #context(signed, receipt, id) {
    const { sql } = this.authority, { event } = signed, { actor, namespace } = event;
    const trust = this.trust, now = Date.now();
    const lookup = key => this.#lookup(key);
    const root = lookup(namespace);
    check(activeAccount(sql, actor) && root.era === event.era && receipt.event.timestamp <= now && event.at <= receipt.event.timestamp &&
      root.classification === receipt.event.classification && canReadNamespace(root.classification, trust.ceiling(actor)) &&
      receipt.event.key === trust.key(actor) && receipt.event.home === sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home);
    const operator = trust.operator?.(actor) === true;
    const acts = principal => principal === actor || (typeof principal === "string" && principal.startsWith("group:") &&
      graphId(trust.membership?.(principal, actor, event.operation, namespace, event.era)));
    const freeze = key => disputeFreeze(sql, key);
    const owned = owner => sql(`WITH all_roots AS (
        SELECT id,actor FROM primary_namespaces UNION ALL SELECT id,actor FROM named_namespace_claims)
      SELECT id FROM all_roots WHERE coalesce((SELECT owner FROM namespace_eras
        WHERE namespace=id ORDER BY seq DESC LIMIT 1),actor)=? ORDER BY id`, owner).map(row => row.id);
    const move = (key, recipient, reason) => {
      const item = lookup(key);
      check(item.owner !== recipient && canReadNamespace(item.classification, trust.ceiling(actor)));
      if (reason === "forced") check(operator && event.operation === "decide" && key === namespace);
      else check(freeze(key) === "none");
      if (item.claimClass === "primary") check(reason === "merge" || reason === "merge-appeal");
      if (validPersonID(recipient)) {
        check(reason === "merge-appeal" || activeAccount(sql, recipient));
      }
      else check(typeof recipient === "string" && recipient.startsWith("group:") && graphId(recipient.slice(6)) &&
        trust.groupExists?.(recipient) === true);
      const era = graphRecord({ schema: "id.namespace.era/v1", namespace: key, command: id, prior: item.era }).id;
      sql("INSERT INTO namespace_eras(namespace,prior,owner,era,reason,started) VALUES(?,?,?,?,?,?)",
        key, item.owner, recipient, era, reason, now);
    };
    const rename = (raw, until) => {
      check(operator && event.operation === "decide" && root.normalized && Number.isSafeInteger(until) && until > now);
      const name = trust.normalize(raw);
      check(name.raw === raw && name.normalized !== root.normalized && !reservedNamespace(name.normalized) &&
        trust.eligibleRename?.(namespace, name) === true);
      check(!sql("SELECT 1 FROM namespace_alias WHERE normalized=? AND until_ms>?", name.normalized, now).length);
      sql("DELETE FROM namespace_alias WHERE normalized IN (?,?) AND until_ms<=?", root.normalized, name.normalized, now);
      sql("INSERT INTO namespace_alias VALUES(?,?,?)", root.normalized, namespace, until);
      check(sql("UPDATE namespace_spelling SET raw=?,normalized=?,skeleton=? WHERE id=? RETURNING id",
        raw, name.normalized, name.skeleton, namespace).length === 1);
    };
    const revokeClaim = () => {
      check(operator && event.operation === "decide");
      check(sql("DELETE FROM namespace_spelling WHERE id=? RETURNING id", namespace).length === 1);
      sql("DELETE FROM namespace_alias WHERE namespace=?", namespace);
    };
    const priorOwner = who => !!sql("SELECT 1 FROM namespace_eras WHERE namespace=? AND prior=? LIMIT 1",
      namespace, who).length;
    const ctx = { sql, event, now, id, trust, root, lookup, acts, operator, freeze, owned, move, priorOwner,
      rename, revokeClaim, record: key => this.#record(key), force: recipient => forceTransfer(ctx, recipient) };
    return ctx;
  }

  async commit(input) {
    const signed = snapshotControl(input), { event } = signed;
    const { actor, namespace, era, operation } = event, { sql, atomic } = this.authority;
    const pin = this.trust.key(actor);
    check(typeof pin === "string" && /^[0-9a-f]{64}$/.test(pin));
    const key = await crypto.subtle.importKey("raw", Uint8Array.from(pin.match(/../g), pair => parseInt(pair,16)),
      "Ed25519", false, ["verify"]);
    check(await verifyControl(key, signed));
    const root = this.#lookup(namespace), at = Date.now();
    check(event.at <= at && root.era === era && (operation === "standing" || transfer.has(operation) || root.claimClass !== "primary"));
    const action = graphRecord({ schema: "id.namespace.signed-control/v1", signed }).id;
    const home = sql("SELECT home FROM namespace_signer WHERE slot=1")[0]?.home;
    const receipt = await this.authority.attestAction(action, era, null, root.classification, pin, at);
    check(receipt.event.action === action && receipt.event.chain === era && receipt.event.member === null &&
      receipt.event.timestamp === at && await verifyActionReceipt(receipt, home));
    const id = recordId(signed, receipt);
    return atomic(() => {
      const ctx = this.#context(signed, receipt, id);
      sql("INSERT INTO namespace_controls(id,namespace,actor,nonce,signed,receipt) VALUES(?,?,?,?,?,?)",
        id, namespace, actor, event.nonce, JSON.stringify(signed), JSON.stringify(receipt));
      const handler = transfer.has(operation) ? applyTransfer :
        operation === "standing" ? applyStanding : succession.has(operation) ? applySuccession :
        dormancy.has(operation) ? applyDormancy : applyDispute;
      const outcome = handler(ctx);
      deliverOwnerNotice(sql, id, event);
      const level = ctx.freeze(namespace);
      check(["none","control","full"].includes(level));
      sql(`INSERT INTO namespace_freeze VALUES(?,?) ON CONFLICT(namespace)
        DO UPDATE SET level=excluded.level`, namespace, level);
      return { id, signed, receipt, outcome };
    });
  }

  // Both arguments come from the authenticated read host.
  disputes(namespace, reader) {
    const classification = this.#lookup(namespace).classification;
    return disputeView(this.authority.sql, namespace, this.trust.ceiling(reader), classification,
      this.trust.operator?.(reader) === true);
  }

  dormant(reader, options) {
    const { sql } = this.authority;
    check(activeAccount(sql, reader));
    return dormantList(sql, this.trust.ceiling(reader), this.trust.operator?.(reader) === true,
      this.trust, Date.now(), options);
  }

  inspect(namespace, reader) {
    const root = this.#lookup(namespace), { sql } = this.authority;
    check(root.freeze !== "full" && canReadNamespace(root.classification, this.trust.ceiling(reader)));
    const edits = sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='namespace_actions'").length ?
      sql(`SELECT count(*) AS n FROM namespace_actions WHERE namespace=? AND path IS NOT NULL
        AND json_extract(record,'$.signed.event.era')=?`, namespace, root.era)[0].n : 0;
    return { ...root, edits };
  }
}
