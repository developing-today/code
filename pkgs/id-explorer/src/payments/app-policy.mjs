// Live admission is synchronous. The host supplies an authoritative local
// AppBindings projection on the sequencer's storage lane. Never accept an
// app, key version or suspension state asserted by the payment request.
import { registeredPolicy } from "./registered-unit.mjs";
import { commitment, verifies } from "./signing.mjs";
import { LedgerError, publicKey, requireLedger } from "./stage.mjs";

const graphId = value => typeof value === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(value);
const fingerprint = data => commitment("app-policy", data);
const requireBinding = yes => requireLedger(yes, "app-binding-unavailable");

function checkHead(head, id, at) {
  requireBinding(graphId(id) && head?.app === id && head.status === "active" &&
    publicKey(head.key) && publicKey(head.publisher) && graphId(head.namespace) &&
    graphId(head.world) && Array.isArray(head.path) && graphId(head.id) &&
    Number.isSafeInteger(head.at) && head.at <= at &&
    Number.isSafeInteger(head.version) && head.version > 0);
  return head;
}

export function boundApp(registry, id) {
  const head = checkHead(registry.resolve(id, "currency"), id, Date.now());
  return Object.freeze({ id, key: head.key, path: Object.freeze([...head.path]), world: head.world,
    active: true, binding_id: head.id, version: head.version });
}

function reference(head) {
  return { app: head.app, key: head.key, binding_id: head.id, version: head.version };
}

function subjects({ account, app, proposal }) {
  const keys = new Map();
  const add = (key, required = false) => {
    if (publicKey(key)) keys.set(key, required || keys.get(key) === true);
    else if (required) requireBinding(false);
  };
  add(account);
  if (app) add(app.key, true);
  const ops = proposal?.intent?.ops;
  if (Array.isArray(ops)) {
    requireBinding(ops.length <= 64);
    for (const op of ops) {
      add(op?.actor?.signer, ["delegated", "app-self"].includes(op?.actor?.mode));
      add(op?.actor?.principal);
      if (op?.proposal) add(op.proposal.key, true);
      // A retired app key cannot return as either direct transfer party.
      if (["transfer", "object-transfer", "marketplace-order"].includes(op?.kind)) add(op.to);
    }
  }
  return keys;
}

// A purchase pays a shop. A transfer, treasury award or balance read
// does not. The shop comes from the authenticated binding, never a
// request field. A platform shop accepts only the registered platform
// unit. An opted-in world uses the issuer's current acceptance list.
export function shopPayment(env, world, unit) {
  const registry = env.CURRENCY_REGISTRY, shops = env.WORLD_STORE_UNITS;
  if (!registry && shops === undefined) return null;
  requireBinding(graphId(world) && registry && (shops === undefined ||
    (shops && typeof shops === "object" && !Array.isArray(shops))));
  const payment = registry.resolve(unit);
  requireBinding(payment);
  const specified = shops !== undefined && Object.hasOwn(shops, world);
  // Provisional payments have their own mandatory signed commerce
  // check. A platform-only shop cannot be widened by that exception.
  if (!specified && payment.kind === "provisional") return null;
  const receiver = specified ? registry.resolve(shops[world]) : payment;
  requireBinding(receiver && (receiver.kind === "platform" ||
    (receiver.kind === "world" && receiver.world === world)) &&
    registry.accepts(receiver.unit, unit));
  return receiver.head;
}

function shopHeads(env, unit, request, policy) {
  const heads = [];
  for (const op of request.proposal?.intent?.ops ?? []) {
    if (!["charge", "purchase"].includes(op?.kind) && !(op?.kind === "marketplace-order" && op.proposal)) continue;
    const key = op.kind === "charge" ? op.actor?.signer : op.proposal?.key;
    const binding = policy.bindings?.[key];
    if (binding) heads.push(shopPayment(env, binding.world, unit));
    else requireBinding(env.WORLD_STORE_UNITS === undefined);
  }
  return heads;
}

function project(env, unit, request, at) {
  const registry = env.APP_BINDINGS;
  const base = registeredPolicy(env, unit, !!request.proposal);
  requireBinding(base);
  if (registry === undefined) {
    // Compatibility for pre-registry units. A managed unit may never
    // resume on an old key map when the registry is unavailable.
    requireBinding(base.require_app_bindings !== true);
    return { policy: base, bindings: [], shops: shopHeads(env, unit, request, base) };
  }
  requireBinding(typeof registry?.byKey === "function" && typeof registry.resolve === "function");
  const policy = { ...base, apps: { ...base.apps }, bindings: { ...base.bindings } };
  const bindings = [];
  for (const [key, required] of subjects(request)) {
    const original = registry.byKey(key);
    if (original === null) {
      requireBinding(!required && !Object.hasOwn(policy.apps, key) && !Object.hasOwn(policy.bindings, key));
      continue;
    }
    const head = checkHead(registry.resolve(original.app, "currency"), original.app, at);
    requireBinding(original.key === key && head.key === key && !policy.disabled_keys?.includes(key));
    const entry = policy.bindings[key];
    requireBinding((!entry || (entry.app === head.app && entry.world === head.world &&
      fingerprint(entry.path) === fingerprint(head.path))) &&
      (!Object.hasOwn(policy.apps, key) || policy.apps[key] === head.publisher));
    policy.apps[key] = head.publisher;
    policy.bindings[key] = { app: head.app, namespace: head.namespace, publisher: head.publisher,
      world: head.world, path: [...head.path] };
    bindings.push(reference(head));
    if (key === request.app?.key) {
      const { id, binding_id, version } = request.app;
      requireBinding(id === head.app && (binding_id === undefined || binding_id === head.id) &&
        (version === undefined || version === head.version));
    }
  }
  return { policy, bindings, shops: shopHeads(env, unit, request, policy) };
}

export function appPolicy(env, unit, request, at = Date.now()) {
  try {
    const first = project(env, unit, request, at);
    const snapshot = fingerprint(first);
    return { ...first, current() {
      try { return snapshot === fingerprint(project(env, unit, request, Date.now())); }
      catch { return false; }
    } };
  } catch (error) {
    if (error instanceof LedgerError) throw error;
    throw new LedgerError("app-binding-unavailable");
  }
}

// Verify the old authority result and the actual app signature against
// signed history at the act. A present suspension or rotation has no veto.
export async function verifyAppTransaction(registry, evidence, authority) {
  try {
    const { tx, proposal } = structuredClone(evidence);
    const { signature, ops, reversed_by, ...record } = tx;
    const { intent } = proposal;
    const { unit, caller, idempotency_key: nonce } = intent;
    const intentHash = commitment("intent", intent);
    const proofs = record.app_bindings;
    if (record.status !== "settled" || record.authority !== authority || record.unit !== unit ||
      !Array.isArray(proofs) || !proofs.length || proofs.length > 128 ||
      record.proposal_hash !== commitment("proposal", proposal) || record.intent_hash !== intentHash ||
      fingerprint(ops) !== fingerprint(intent.ops) ||
      record.tx_id !== commitment("transaction", { unit, caller, nonce, intentHash }) ||
      !await verifies(authority, signature, "outputs", record)) return false;
    const expected = new Map();
    for (const op of ops) {
      if (op.actor.mode !== "direct") expected.set(op.actor.signer, true);
      if (op.proposal) expected.set(op.proposal.key, true);
    }
    if (expected.size !== proofs.length) return false;
    for (const proof of proofs) {
      if (!expected.delete(proof.key)) return false;
      const head = checkHead(registry.asOfTime(proof.app, record.at, proof.binding_id), proof.app, record.at);
      if (fingerprint(reference(head)) !== fingerprint(proof)) return false;
      const verify = (set, domain) => verifies(head.key,
        set?.find(item => item.signer === head.key)?.signature, domain, intent);
      if (ops.some(op => op.actor.signer === head.key) && !await verify(proposal.signatures, "intent")) return false;
      if (ops.some(op => op.proposal?.key === head.key) && !await verify(proposal.proposals, "proposal")) return false;
      for (const op of ops) {
        if (op.proposal?.key === head.key &&
          (op.proposal.app !== head.app || op.proposal.world !== head.world)) return false;
        if (op.actor.signer !== head.key) continue;
        const chain = proposal.chains.find(items => commitment("chain", items) === op.actor.chain_hash);
        if (!chain?.length || chain.at(-1).grant.id !== op.actor.capability_id ||
          ![head.key, head.app].includes(chain.at(-1).grant.delegate) ||
          fingerprint(op.path) !== fingerprint(head.path)) return false;
        for (const link of chain) {
          if (link.grant.app !== head.app || link.grant.world !== head.world ||
            !await verifies(link.grant.issuer, link.signature, "grant", link.grant)) return false;
        }
      }
    }
    return true;
  } catch {
    return false;
  }
}
