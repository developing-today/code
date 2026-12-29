// #32564. Signed graph title and money change hands in the same SQLite
// transaction. Every object has a single authoritative unit, authenticated
// by the title resolver. A subsequent owner must cite the last settlement.
import { isBundle, verifyBundle } from "./bundle-terms.mjs";
import { commitment } from "./signing.mjs";
import { requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "bundle-unavailable");
const slot = object => "bundle-owner:" + object;

export function bundleAccess(book, policy) {
  const { unit, env } = book;
  check(policy.currency_id && policy.transferable === true && !policy.provisional_policy && !policy.currency_frozen);
  const resolver = env.BUNDLE_OBJECTS;
  const participant = key => !policy.disabled_keys?.includes(key) && !Object.hasOwn(policy.apps ?? {}, key) &&
    !env.APP_BINDINGS?.byKey(key) && book.postingAccount(key) === key;
  return {
    unit,
    unused: intent => !book.read("SELECT 1 FROM ledger_nonce WHERE caller=? AND nonce=?",
      intent.caller, intent.idempotency_key) &&
      !book.read("SELECT 1 FROM ledger_submission WHERE submission=?", intent.submission_id),
    object: op => resolver.object(op, unit),
    provenance: op => resolver.provenance(op, unit),
    current(op) {
      if (!participant(op.from) || !participant(op.to) || book.account(op.from).frozen_by) return false;
      if (op.kind === "transfer") return true;
      if (!resolver || resolver !== env.BUNDLE_OBJECTS || resolver.current(op, unit) !== true) return false;
      const owner = book.load(slot(op.object));
      return !owner || (owner.object === op.object && owner.hash === op.hash && owner.owner === op.from &&
        owner.unit === unit && owner.provenance === op.provenance);
    },
  };
}

export async function admitBundle(book, proposal, policy) {
  if (!proposal.intent.ops.some(op => op && (op.kind === "object-transfer" || Object.hasOwn(op, "contingent"))))
    return null;
  const bundle = await verifyBundle(proposal, bundleAccess(book, policy));
  check(isBundle(bundle));
  return bundleSettlement(book, bundle, policy, proposal);
}

export function bundleSettlement(book, bundle, policy, proposal) {
  const { unit } = book;
  const objects = bundle.intent.ops.filter(op => op.kind === "object-transfer")
    .map(({ object, hash, provenance, from, to }) => ({ object, hash, provenance, from, to }));
  const cash = bundle.intent.ops.filter(op => op.kind === "transfer");
  return {
    record: { id: bundle.id, objects },
    current: () => bundle.current() && commitment("intent", proposal.intent) === bundle.id,
    stage(at, id) {
      // Walk cash legs in signed order. The existing engine accumulates
      // staged credits and charges the flat fee once. Pure barter produces
      // no artificial zero-value money, fee or escrow postings.
      return cash.length ? book.stagePayments(cash, at, policy.fees, id) :
        { accounts: new Map(), holds: new Map(), reversed: new Set(), outputs: [] };
    },
    commit(id) {
      for (const { object, hash, to } of objects)
        book.save(slot(object), { object, hash, owner: to, provenance: id, unit });
    },
  };
}
