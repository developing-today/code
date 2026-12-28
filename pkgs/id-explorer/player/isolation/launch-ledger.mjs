// Private wallet records for #32570. One signed selection is the complete
// root grant. It cannot be delegated further. The app signs a commitment
// to actual uses, never the permission it is being granted.
import { descriptor, digest } from "../../graph/pack.mjs";
import { commitment, verifies } from "../../src/payments/signing.mjs";
import { keyOf } from "./scopes.mjs";
import { paymentOp } from "./currency-scope.mjs";

const hash = id => typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id);
const natural = n => Number.isSafeInteger(n) && n >= 0;
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const encoder = new TextEncoder();
const hex = bytes => Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
function check(value) {
  if (!value) throw Error("launch-evidence");
}

function graph(value) {
  const data = JSON.stringify(value), bytes = encoder.encode(data);
  check(bytes.length <= 524288);
  const file = { kind: "file", format: "record", label: value.schema, hash: digest(bytes),
    size: bytes.length, sources: [] };
  return { id: descriptor(file), data };
}

export function selection(proof) {
  return graph({ schema: "id.wallet.launch-selection/v1", proof });
}

// The catalog broker has already checked the exact app genesis, publisher
// binding, release and build. Pin the stable recipient, not its rotating key.
export function recipient(host) {
  const owner = host.launchDelegate;
  if (!owner) return undefined;
  const { app, namespace, world, path, key } = owner.binding;
  check(owner.current() && [app, namespace, world].every(hash) &&
    (!host.escalation || host.escalation.appKey === key));
  return Object.freeze({ app, namespace, world, path: Object.freeze([...path]) });
}

// Persistence without a fixed expiry is an explicit, signed choice for
// broker-backed graph and clock scopes only. Plain session selections
// and currency approvals cannot become durable by omitting an expiry.
export function walletLifetimeEligible(declared) {
  return !!declared.recipient && declared.asked.length > 0 &&
    declared.asked.every(key => key === "time.tick" || hash(key));
}

function operations(declared, selected, limited) {
  return selected.flatMap(key => {
    const scope = declared.bounds?.[key] ??
      (key === "time.tick" ? { op: key } : { op: "graph.get", ref: key });
    // The currency library issues its own ledger-enforced scope. Never
    // give a worker generic spend authority over a wallet selection.
    if (paymentOp(scope.op)) return [];
    return [{ ...scope, ...(limited?.[key] && { maxUses: limited[key] }) }];
  });
}

// The same projection is used on issuance and verified restoration.
// Only the signed host declaration can introduce a scope or a recipient.
export async function withCapability(event, publicKey) {
  const { declared, selected, limited, expires, once, decision, at } = event;
  const target = declared.recipient;
  if (!target) return event;
  const signer = hex(new Uint8Array(await crypto.subtle.exportKey("raw", publicKey)));
  const scopes = operations(declared, selected, limited);
  return { ...event, actor: { mode: "direct", principal: event.user, signer },
    surface: "private-launch", capability: decision === "deny" || decision === "revoke" || !scopes.length ?
      null : { issuer: signer, delegate: target.app, parent: null, depth: 0, world: target.world,
        namespace: target.namespace, path: target.path, scopes, start: at, end: expires, once } };
}

// Consume only the projection verified by the wallet signer. A receipt
// imported by a caller cannot introduce an area or reactivate a binding.
export function launchRights(grant, delegate) {
  const { capability } = grant;
  if (!capability) return () => false;
  check(delegate.current() && capability.delegate === delegate.binding.app &&
    capability.depth === 0 && capability.parent === null &&
    same(capability.scopes, operations(grant.declared, grant.selected, grant.limited)));
  const scopes = new Map(capability.scopes.map(scope => [keyOf(scope), scope]));
  return (key, at) => {
    const scope = scopes.get(key);
    return !!scope && delegate.current() && at >= capability.start &&
      (capability.end === null || at < capability.end) && (scope.expires === undefined || at < scope.expires);
  };
}

function counts(grant, attempts, effects) {
  check(Array.isArray(attempts) && attempts.length <= 256 && natural(effects) && effects <= 256);
  const scopes = operations(grant.declared, grant.selected, grant.limited);
  const totals = Object.fromEntries(scopes.map(scope => {
    const key = scope.ref ?? scope.op;
    return [key, grant.usage?.totals[key] ?? 0];
  }));
  const seen = new Set();
  let total = 0;
  for (const [key, count] of attempts) {
    const scope = scopes.find(scope => (scope.ref ?? scope.op) === key);
    check(scope && !seen.has(key) && natural(count) && count > 0 &&
      (scope.maxUses === undefined || count <= scope.maxUses));
    seen.add(key);
    total += count;
    totals[key] += count;
    check(natural(totals[key]));
  }
  check(total <= effects);
  return totals;
}

function actor(grant, key) {
  const capability_id = selection(grant.proof).id;
  return { mode: "delegated", signer: key, principal: grant.user, capability_id,
    chain_hash: commitment("chain", [capability_id]) };
}

async function verifyUsage(grant, record, delegate) {
  const { event, proof } = record;
  const { key, app, subject, binding, build } = proof.body;
  check(record.schema === "id.wallet.launch-usage/v1" &&
    event.schema === "id.wallet.launch-effects/v1" && subject === graph(event).id &&
    event.binding === binding && hash(binding) && app === grant.declared.recipient.app &&
    event.build === build && event.sequence === grant.uses && event.started === grant.lastUsed &&
    (event.sequence === 1 ? event.previous === null : hash(event.previous)) &&
    (!delegate || delegate.witnessed(proof.body.at, binding, key)) &&
    same(event.actor, actor(grant, key)) && proof.domain === "app-record" &&
    await verifies(key, proof.signature, proof.domain, proof.body));
  const totals = counts({ ...grant, usage: undefined }, event.attempts, event.effects);
  if (event.sequence === 1) check(same(totals, event.totals));
  check(same(Object.keys(totals), Object.keys(event.totals)) && Object.entries(totals).every(([key, value]) =>
    natural(event.totals[key]) && event.totals[key] >= value));
  return { id: graph(record).id, capability: event.actor.capability_id, totals: event.totals };
}

export function launchLedger(rows, user, provider) {
  rows(`CREATE TABLE IF NOT EXISTS wallet_launch_objects(
    user TEXT NOT NULL, provider TEXT NOT NULL, id TEXT NOT NULL, data TEXT NOT NULL,
    PRIMARY KEY(user,provider,id))`);
  for (const verb of ["UPDATE", "DELETE"]) rows(`CREATE TRIGGER IF NOT EXISTS wallet_launch_immutable_${verb}
    BEFORE ${verb} ON wallet_launch_objects BEGIN SELECT RAISE(ABORT,'immutable launch evidence'); END`);
  function read(id) {
    check(hash(id));
    const row = rows("SELECT data FROM wallet_launch_objects WHERE user=? AND provider=? AND id=?",
      user, provider, id)[0];
    check(row && row.data.length <= 524288);
    try {
      const record = JSON.parse(row.data);
      check(["id.wallet.launch-selection/v1", "id.wallet.launch-usage/v1",
        "id.wallet.permission-usage/v1"].includes(record?.schema));
      check(graph(record).id === id && JSON.stringify(record) === row.data);
      return record;
    } catch {
      // Corrupt private bytes must not leak through JSON or descriptor errors.
      throw Error("launch-evidence");
    }
  }
  function put(item) {
    rows("INSERT INTO wallet_launch_objects(user,provider,id,data) VALUES(?,?,?,?) ON CONFLICT DO NOTHING",
      user, provider, item.id, item.data);
    read(item.id);
  }
  async function restore(grant, id, delegate) {
    const capability = selection(grant.proof);
    check(same(read(capability.id).proof, grant.proof));
    return verifyUsage({ ...grant, user }, read(id), delegate);
  }
  async function prepare(grant, delegate, run, attempts, effects) {
    const { binding } = delegate;
    const { recipient: target } = grant.declared;
    check(natural(grant.uses) && grant.uses > 0 && (grant.uses === 1 || hash(grant.usage?.id)));
    const totals = counts(grant, attempts, effects);
    check(binding.app === target.app && delegate.current());
    const event = { schema: "id.wallet.launch-effects/v1", actor: actor({ ...grant, user }, binding.key),
      binding: binding.id, ...run, started: grant.lastUsed, sequence: grant.uses,
      previous: grant.usage?.id ?? null, attempts, effects, totals, nonce: crypto.randomUUID() };
    const proof = await delegate.record(graph(event).id);
    check(delegate.current() && proof.body.binding === binding.id && proof.body.key === binding.key);
    const record = { schema: "id.wallet.launch-usage/v1", event, proof };
    const usage = await verifyUsage({ ...grant, user }, record, delegate);
    return { usage, authorize: () => check(delegate.current()), write() {
      check(delegate.bindingCurrent ? delegate.bindingCurrent() : delegate.current());
      read(usage.capability);
      put(graph(record));
    } };
  }
  async function permission(receipt, delegate, attempt, current) {
    const { binding } = delegate;
    const actor = { mode: "delegated", signer: binding.key, principal: user,
      capability_id: receipt.id, chain_hash: commitment("chain", [receipt.id]) };
    const event = { schema: "id.wallet.permission-effect/v1", actor, binding: binding.id,
      ...attempt, nonce: crypto.randomUUID() };
    const subject = graph(event).id, proof = await delegate.record(subject);
    check(current() && proof.domain === "app-record" && proof.body.subject === subject &&
      proof.body.app === binding.app && proof.body.key === binding.key && proof.body.binding === binding.id &&
      delegate.witnessed(proof.body.at, binding.id, binding.key) &&
      await verifies(binding.key, proof.signature, proof.domain, proof.body) && current());
    put(graph({ schema: "id.wallet.permission-usage/v1", event, proof,
      decision: new TextDecoder().decode(receipt.bytes) }));
  }
  return { retain: proof => put(selection(proof)), restore, prepare, permission };
}
