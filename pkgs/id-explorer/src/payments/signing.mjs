// The ID signer's raw Ed25519 public key is its account ID. Keys used for
// authorization are resolved by the unit, never chosen by the submitter.
import { codepointOrder, digest } from "../../graph/pack.mjs";
import { appBinding, applyConditions, checkScope } from "./capability-conditions.mjs";
import { amountOf, identifier, OP_KINDS, publicKey, requireLedger } from "./stage.mjs";

export const hex = buffer => Array.from(new Uint8Array(buffer), b => b.toString(16).padStart(2, "0")).join("");
const unhex = value => Uint8Array.from(value.match(/../g), pair => parseInt(pair, 16));
const encoder = new TextEncoder();

function canonical(value, depth = 0) {
  requireLedger(depth <= 16, "intent-too-deep");
  if (Array.isArray(value)) return value.map(child => canonical(child, depth + 1));
  if (value != null && typeof value === "object") {
    requireLedger(Object.getPrototypeOf(value) === Object.prototype, "bad-record");
    return Object.fromEntries(Object.keys(value).sort(codepointOrder).map(key =>
      [key, canonical(value[key], depth + 1)]));
  }
  requireLedger(value === null || typeof value === "string" || typeof value === "boolean" ||
    Number.isSafeInteger(value), "bad-scalar");
  return value;
}

export function signingBytes(domain, body) {
  return encoder.encode("id.ledger/" + domain + "/v1\n" + JSON.stringify(canonical(body)));
}
export const commitment = (domain, body) => digest(signingBytes(domain, body));

export async function sign(secret, domain, body) {
  return hex(await crypto.subtle.sign("Ed25519", secret, signingBytes(domain, body)));
}

export async function verifies(key, signature, domain, body) {
  if (!publicKey(key) || typeof signature !== "string" || !/^[0-9a-f]{128}$/.test(signature)) return false;
  try {
    const imported = await crypto.subtle.importKey("raw", unhex(key), "Ed25519", false, ["verify"]);
    return await crypto.subtle.verify("Ed25519", imported, unhex(signature), signingBytes(domain, body));
  } catch {
    return false;
  }
}

export async function authorityKey(pkcs8, expected) {
  if (typeof pkcs8 !== "string" || !/^(?:[0-9a-f]{2}){1,256}$/.test(pkcs8)) throw Error("Missing ledger key");
  const key = await crypto.subtle.importKey("pkcs8", unhex(pkcs8), "Ed25519", false, ["sign"]);
  if (!await verifies(expected, await sign(key, "key-check", expected), "key-check", expected))
    throw Error("Ledger signer mismatch");
  return key;
}

function fields(value, allowed) {
  requireLedger(value && typeof value === "object" && !Array.isArray(value) &&
    Object.keys(value).every(key => allowed.includes(key)), "unknown-field");
}

const live = (policy, key) => publicKey(key) && !policy.disabled_keys?.includes(key);

// Payment scopes use the Meadowcap attenuation rule. Unsupported condition
// fields are rejected, never treated as if they placed no restriction.
const accessKinds = ["account", "statement", "hold-read", "submit", "after", "contest",
  "queue", "escalate", "escalations"];
export async function walkGrant(actor, chain, root, op, intent, policy, now, use, totals = new Map()) {
  // The Worker explicitly passes null for caller access. It cannot turn a
  // submit permission into debit authority or strip a user spending limit.
  const access = use === null;
  const read = op.kind === "balance.read";
  requireLedger(access ? accessKinds.includes(op.kind) && op.amount === undefined : use instanceof Map,
    "bad-grant-scope");
  requireLedger(Array.isArray(chain) && chain.length > 0 && chain.length <= 8 &&
    commitment("chain", chain) === actor.chain_hash && chain.at(-1)?.grant?.id === actor.capability_id,
  "bad-chain");
  // Existing unscoped units retain their key-only grants. A unit with
  // registered app bindings requires the signed app and world on every
  // link. Access grants to the trusted library never activate app scopes.
  const binding = !access && (read || policy.bindings !== undefined) ? appBinding(policy, actor.signer) : null;
  requireLedger(op.purpose === undefined || (binding && identifier(op.purpose)), "bad-purpose");
  if (binding && op.kind === "charge") requireLedger(op.to === actor.signer, "bad-destination");
  let parent, approval = false;
  for (const link of chain) {
    fields(link, ["grant", "signature"]);
    const g = link.grant;
    fields(g, ["id", "parent", "issuer", "delegate", "unit", "path", "kinds",
      "per_tx", "total", "valid_until", "depth", ...(binding ? ["app", "world", "conditions"] : [])]);
    if (binding) checkScope(binding, g.app, g.world, op.path);
    const identityLeaf = binding && link === chain.at(-1) && g.delegate === binding.app;
    requireLedger(identifier(g.id) && g.issuer === (parent?.delegate ?? root) &&
      live(policy, g.issuer) && (identityLeaf || live(policy, g.delegate)) &&
      !policy.revoked_grants?.includes(g.id) && g.unit === intent.unit &&
      Array.isArray(g.kinds) && g.kinds.includes(op.kind) &&
      (!read || (g.kinds.length === 1 && !Object.hasOwn(g, "per_tx") && !Object.hasOwn(g, "total"))) &&
      (read || !g.kinds.includes("balance.read")) &&
      (!access || (g.kinds.every(kind => accessKinds.includes(kind)) &&
        !Object.hasOwn(g, "per_tx") && !Object.hasOwn(g, "total"))) &&
      Array.isArray(g.path) && g.path.every(identifier) &&
      Array.isArray(op.path) && op.path.every(identifier) &&
      g.path.every((part, i) => part === op.path[i]) &&
      Number.isSafeInteger(g.valid_until) && now < g.valid_until &&
      Number.isSafeInteger(g.depth ?? 0) && (g.depth ?? 0) >= 0 &&
      await verifies(g.issuer, link.signature, "grant", g), "bad-grant");
    if (parent) {
      requireLedger(g.parent === commitment("grant", parent) &&
        (g.depth ?? 0) < (parent.depth ?? 0) && g.valid_until <= parent.valid_until &&
        g.kinds.every(kind => parent.kinds.includes(kind)) &&
        parent.path.every((part, i) => part === g.path[i]) &&
        (access || read || (amountOf(g.per_tx) <= amountOf(parent.per_tx) && amountOf(g.total) <= amountOf(parent.total))),
      "grant-widened");
    } else requireLedger(g.parent === null, "untrusted-root");
    if (!access) {
      const id = commitment("grant", g);
      if (!read) {
        const total = (use.get(id)?.amount ?? 0n) + amountOf(op.amount);
        requireLedger(total <= amountOf(g.per_tx), "transaction-cap");
        const cap = amountOf(g.total);
        requireLedger(total <= cap, "cumulative-cap");
        use.set(id, { amount: total, cap });
      }
      if (applyConditions({ grant: g, binding, actor, op, policy, use, totals,
        counter: index => commitment("condition", { grant: id, index }) })) approval = true;
    }
    parent = g;
  }
  requireLedger(parent.delegate === actor.signer || (binding && parent.delegate === binding.app), "wrong-delegate");
  return approval;
}

// Host-only preflight uses the same signed grant, trust roots, attenuation
// and conditions as settlement. The app never receives ledger credentials.
export async function evaluateCapability({ chain, app, account, unit, kind, amount, to, purpose,
  policy, now = Date.now() }) {
  requireLedger(["charge", "grant", "balance.read", "purchase"].includes(kind) &&
    identifier(unit) && Array.isArray(chain) && chain.length > 0 && chain.length <= 8 &&
    live(policy, account) && Number.isSafeInteger(now), "bad-capability");
  const binding = appBinding(policy, app?.key);
  checkScope(binding, app.id, app.world, app.path);
  const treasury = kind === "grant";
  requireLedger(treasury ? account === app.key : !Object.hasOwn(policy.apps, account), "wrong-principal");
  if (kind === "balance.read") requireLedger(to === undefined && amount === undefined, "bad-read-grant");
  else requireLedger((kind === "purchase" && to === undefined) || (publicKey(to) && to !== account),
    "bad-destination");
  const root = treasury ? policy.apps[app.key] : account;
  const actor = Object.freeze({ mode: treasury ? "app-self" : "delegated", signer: app.key, principal: account,
    capability_id: chain.at(-1)?.grant?.id, chain_hash: commitment("chain", chain) });
  const op = { kind, from: account, to, amount, path: app.path, purpose };
  const approval = await walkGrant(actor, chain, root, op, { unit }, policy, now, new Map());
  return Object.freeze({ actor, approval });
}

const extraFields = {
  issuance: [],
  "purchase-issuance": ["purchase_id", "policy_id", "method"],
  transfer: ["fee", "proposal"],
  "marketplace-order": ["fee", "order_id", "listing_id", "proposal", "path"],
  grant: ["fee", "path", "purpose"],
  charge: ["fee", "path", "purpose"],
  conversion: ["hold_id", "purchase_id", "issuance", "exchange_id", "target_unit", "rationale"],
  hold: ["hold_id", "order_id", "listing_id", "minted", "purchase_id", "issuance", "exchange_id", "custodian", "conditions", "expires", "on_expiry", "path"],
  refund: ["hold_id", "rationale", "order_id", "listing_id", "fee"],
  release: ["hold_id", "rationale", "order_id", "listing_id", "fee"],
  freeze: ["rationale"],
  revocation: ["rationale", "freeze_id", "purchase_id", "issuance"],
  reversal: ["reversal_of", "rationale"],
};

export async function verifyParties(proposal, policy, now) {
  fields(proposal, ["intent", "signatures", "chains", "proposals"]);
  const { intent, signatures, chains = [], proposals = [] } = proposal;
  fields(intent, ["unit", "submission_id", "caller", "idempotency_key", "valid_until", "ops"]);
  // Authenticate the caller before an expired intent can consume a nonce.
  requireLedger(Number.isSafeInteger(intent.valid_until), "bad-expiry");
  requireLedger(Array.isArray(signatures) && signatures.length <= 128 &&
    Array.isArray(chains) && chains.length <= 64 && Array.isArray(proposals) && proposals.length <= 64, "bad-proof");
  const signed = new Set(), use = new Map(), needed = new Set();
  const totals = new Map(), proposers = new Set(), requiredProposers = new Set();
  for (const proof of proposals) {
    fields(proof, ["signer", "signature"]);
    requireLedger(live(policy, proof.signer) && !proposers.has(proof.signer) &&
      await verifies(proof.signer, proof.signature, "proposal", intent), "bad-proposal");
    proposers.add(proof.signer);
  }
  for (const proof of signatures) {
    fields(proof, ["signer", "signature"]);
    requireLedger(live(policy, proof.signer) && !signed.has(proof.signer) &&
      await verifies(proof.signer, proof.signature, "intent", intent), "bad-signature");
    signed.add(proof.signer);
  }
  const grants = new Map(chains.map(chain => [commitment("chain", chain), chain]));
  for (const op of intent.ops) {
    requireLedger(OP_KINDS.includes(op?.kind) && Object.hasOwn(extraFields, op.kind), "unsupported-kind");
    fields(op, ["kind", "actor", "from", ...(op.kind === "freeze" ? [] : ["to", "amount"]),
      ...extraFields[op.kind]]);
    const actor = op.actor;
    const instrument = ["freeze", "reversal", "revocation"].includes(op.kind);
    fields(actor, ["mode", "signer", "principal", "capability_id", "chain_hash",
      ...(instrument ? ["admin_id"] : [])]);
    const { mode, signer, principal, capability_id, chain_hash } = actor;
    requireLedger(live(policy, signer) && live(policy, principal) && signed.has(signer), "missing-signature");
    if (instrument) requireLedger(mode === "direct" && intent.caller === policy.operator &&
      identifier(actor.admin_id) && actor.admin_id === (policy.admin_id ?? policy.operator), "operator-only");
    needed.add(signer);
    if (mode === "direct") {
      requireLedger(signer === principal && chain_hash === undefined && !Object.hasOwn(policy.apps ?? {}, signer),
        "wrong-principal");
    } else {
      requireLedger((mode === "delegated" && signer !== principal && !Object.hasOwn(policy.apps ?? {}, principal)) ||
        (mode === "app-self" && signer === principal), "bad-mode");
      // An intermediate delegate may be a user, but only a bound app key
      // may act as the leaf. A chain alone cannot establish that binding.
      requireLedger(Object.hasOwn(policy.apps ?? {}, signer) && publicKey(policy.apps[signer]),
        "unbound-app");
      const root = mode === "app-self" ? policy.apps?.[principal] : principal;
      requireLedger(live(policy, root), "untrusted-root");
      // A catalog order spends the same purchase grant (including all
      // conditions and cumulative limits) checked in the currency library.
      const scope = op.kind === "marketplace-order" ? { ...op, kind: "purchase" } : op;
      const approval = await walkGrant(actor, grants.get(chain_hash), root, scope, intent, policy, now, use, totals);
      if (approval) {
        requireLedger(signed.has(principal), "approval-required");
        needed.add(principal);
      }
    }
    switch (op.kind) {
      case "purchase-issuance":
      case "issuance":
        requireLedger(mode === "direct" && principal === policy.issuer && capability_id === undefined,
          "issuer-only");
        break;
      case "freeze":
      case "revocation":
      case "reversal":
      case "conversion":
      case "refund":
      case "release":
        // The escrow policy engine (#32540) attests the condition decision.
        // No end user may release or redirect a hold by signing alone.
        requireLedger(mode === "direct" && principal === policy.operator && identifier(capability_id) &&
          capability_id === policy.operator_capability && !policy.revoked_grants?.includes(capability_id) &&
          (identifier(op.rationale) || (op.kind === "revocation" && op.rationale === undefined)), "operator-only");
        if (op.kind === "revocation") requireLedger(policy.revocation === "operator", "revocation-disabled");
        break;
      case "marketplace-order":
        // Acceptance of the seller's offer alone cannot authorize a debit.
        requireLedger(principal === op.from && intent.caller === principal && live(policy, op.to) &&
          !Object.hasOwn(policy.apps ?? {}, op.to) && intent.ops.length === 1 &&
          ((mode === "direct" && capability_id === undefined) ||
            (mode === "delegated" && op.proposal?.key === signer)), "bad-market-party");
        if (op.proposal !== undefined) {
          fields(op.proposal, ["app", "world", "key"]);
          const { key, app, world } = op.proposal;
          checkScope(appBinding(policy, key), app, world, op.path);
          requireLedger(proposers.has(key), "bad-proposal");
          requiredProposers.add(key);
        } else requireLedger(op.path === undefined, "bad-market-party");
        break;
      case "transfer":
        requireLedger(policy.transferable !== false, "non-transferable");
        if (op.proposal !== undefined) {
          fields(op.proposal, ["app", "world", "key"]);
          const { key, app, world } = op.proposal;
          const binding = appBinding(policy, key);
          requireLedger(policy.transferable === true && proposers.has(key) &&
            binding.app === app && binding.world === world && !Object.hasOwn(policy.apps, op.to), "bad-proposal");
          requiredProposers.add(key);
        }
        requireLedger(mode === "direct" && capability_id === undefined && signed.has(op.to), "transfer-consent");
        needed.add(op.to);
        break;
      case "grant": requireLedger(mode === "app-self", "treasury-only"); break;
      case "charge": requireLedger(mode === "delegated", "spend-grant-required"); break;
      case "hold": requireLedger(mode !== "direct" || capability_id === undefined, "bad-capability"); break;
      default: requireLedger(false, "unsupported-kind");
    }
    if (["transfer", "grant", "charge", "hold"].includes(op.kind))
      requireLedger(principal === op.from, "wrong-principal");
  }
  requireLedger(intent.ops.some(op => op.actor.principal === intent.caller) &&
    signed.size === needed.size, "wrong-caller");
  requireLedger(requiredProposers.size === proposers.size, "bad-proposal");
  return use;
}
