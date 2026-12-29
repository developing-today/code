// #32495. Only the signed control catalog calls this handler, synchronously
// in the same transaction as the command receipt and any ownership change.
import { validPersonID } from "./linked-ids.mjs";
import { stableId } from "./namespace-registry.mjs";

const graphId = id => typeof id === "string" && stableId.test(id);
const principal = id => validPersonID(id) ||
  (typeof id === "string" && id.startsWith("group:") && graphId(id.slice(6)));
const instant = n => Number.isSafeInteger(n) && n >= 0;

function check(ok) {
  if (!ok) throw Object.assign(Error("Namespace succession refused"), { code: "succession" });
}

function exact(data, ...keys) {
  check(data && typeof data === "object" && !Array.isArray(data) &&
    Reflect.ownKeys(data).length === keys.length && keys.every(key => Object.hasOwn(data, key)));
}

export function initializeSuccession(sql) {
  // The last command in an era selects the active designation. The signed
  // journal, not a second mutable projection, supplies its terms.
  sql(`CREATE TABLE IF NOT EXISTS namespace_successions(
    seq INTEGER PRIMARY KEY, namespace TEXT NOT NULL, era TEXT NOT NULL, owner TEXT NOT NULL,
    designation TEXT NOT NULL, command TEXT UNIQUE NOT NULL, operation TEXT NOT NULL,
    proof TEXT UNIQUE, next_era TEXT)`);
  sql("CREATE INDEX IF NOT EXISTS succession_by_era ON namespace_successions(namespace,era,seq)");
  for (const op of ["UPDATE", "DELETE"])
    sql(`CREATE TRIGGER IF NOT EXISTS immutable_namespace_successions_${op}
      BEFORE ${op} ON namespace_successions BEGIN SELECT RAISE(ABORT,'immutable succession record'); END`);
}

function terms(data, owner) {
  const bounded = Object.hasOwn(data, "expires");
  exact(data, "recipient", "conditions", ...(bounded ? ["expires"] : []));
  const { recipient, conditions } = data;
  check(principal(recipient) && recipient !== owner && graphId(conditions) &&
    (!bounded || instant(data.expires)));
  return { recipient, conditions, expires: bounded ? data.expires : null };
}

function active(ctx) {
  const { namespace, era, at } = ctx.event;
  const row = ctx.sql(`SELECT * FROM namespace_successions
    WHERE namespace=? AND era=? ORDER BY seq DESC LIMIT 1`, namespace, era)[0];
  if (!row) return null;
  const signed = ctx.record(row.command);
  check(row.owner === ctx.root.owner && signed?.event.operation === row.operation &&
    signed.event.namespace === namespace && signed.event.era === era && signed.now <= at);
  if (row.operation === "cancel-designation") return null;
  check(row.operation === "designate" && row.designation === row.command);
  const data = terms(signed.event.data, row.owner);
  if (data.expires !== null && ctx.now >= data.expires) return null;
  return { designation: row.command, ...data };
}

export function applySuccession(ctx) {
  const { root, id, now, event, sql } = ctx;
  const { actor, operation, data, namespace, era, at } = event;
  const { owner } = root;
  check(graphId(id) && validPersonID(actor) && graphId(namespace) && namespace === root.namespace &&
    graphId(era) && era === root.era && principal(owner) && ["standard", "verified"].includes(root.claimClass) &&
    instant(now) && instant(at) && at <= now && at >= (root.started ?? 0) && ctx.freeze(namespace) === "none");
  const append = (designation, proof = null, next = null) => sql(`INSERT INTO namespace_successions
    (namespace,era,owner,designation,command,operation,proof,next_era) VALUES(?,?,?,?,?,?,?,?)`,
    namespace, era, owner, designation, id, operation, proof, next);

  const current = active(ctx);
  if (operation === "designate") {
    check(!current && ctx.acts(owner) === true);
    const proposed = terms(data, owner);
    check(proposed.expires === null || now < proposed.expires);
    append(id);
    return { designation: id, ...proposed };
  }
  // There is no operator override in this handler. Recovery without an
  // active owner designation goes through the dispute adjudicator.
  check(current && graphId(data.designation) && data.designation === current.designation);
  const { designation, recipient, conditions } = current;
  if (operation === "cancel-designation") {
    exact(data, "designation");
    check(ctx.acts(owner) === true);
    append(designation);
    return { designation, cancellation: id };
  }
  exact(data, "designation", "proof");
  const { proof } = data;
  check(operation === "activate" && ctx.operator === true && graphId(proof));
  // The host must independently verify the conditions and fresh evidence
  // for these exact principals, era and designation under the write lock.
  check(ctx.trust.succession?.(proof, Object.freeze({
    designation, namespace, era, owner, recipient, conditions, operator: actor, now,
  })) === true);
  ctx.move(namespace, recipient, "succession");
  const after = ctx.lookup(namespace);
  check(after.namespace === namespace && after.owner === recipient && after.claimClass === "standard" &&
    graphId(after.era) && after.era !== era);
  append(designation, proof, after.era);
  return { designation, activation: id, proof, from: owner, to: recipient, era: after.era };
}
