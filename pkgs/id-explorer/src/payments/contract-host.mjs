// #32578. Private adapter on the CurrencyLedger storage lane. A stage is
// either one ordinary settlement boundary or a whole all-atomic subtree.
// A completed quorum is the only entry point. No caller-supplied override
// or alternate signature type is accepted by the ordinary submit API.
import { appPolicy } from "./app-policy.mjs";
import { bundleAccess, bundleSettlement } from "./bundle-admission.mjs";
import { verifyObject } from "./bundle-terms.mjs";
import { executionIntent, verifyContractProof } from "./contract-proof.mjs";
import { ContractStages } from "./contract-stages.mjs";
import { ContractBook, isContractOrder } from "./contract-terms.mjs";
import { receiptPolicy } from "./evidence.mjs";
import { exchangeAccess, exchangeVisible } from "./exchange.mjs";
import { commitment } from "./signing.mjs";
import { LedgerError, requireLedger } from "./stage.mjs";

async function prepare(ledger, step) {
  const { order, stages, at, unit, position, attempt, actors } = step;
  requireLedger(isContractOrder(order) && order.current() && unit === ledger.unit, "invalid-contract-host");
  const contract = { id: order.contract, order: order.id, attempt, position, epoch: order.epoch,
    action: order.action, actors, unbounded: order.terms.unbounded };
  const intent = executionIntent(contract, order.terms, stages.flatMap(s => s.ops));
  const proposal = { intent, contract_proof: JSON.stringify(order.proof) };
  const { caller, idempotency_key: nonce, submission_id, ops } = intent;
  const intentHash = commitment("intent", intent);
  const tx_id = commitment("transaction", { unit, caller, nonce, intentHash });
  const proposal_hash = commitment("proposal", proposal);
  const previous = ledger.tip().tip;
  exchangeAccess(ledger, intent);
  await verifyContractProof(proposal, contract, at);
  const admission = appPolicy(ledger.env, unit, { proposal }, at);
  const { policy } = admission;
  requireLedger(policy.authority === ledger.policy.authority && policy.currency_id === ledger.policy.currency_id,
    "contract-currency-changed");
  const access = bundleAccess(ledger, policy);
  const current = () => {
    exchangeVisible(ledger);
    return ledger.tip().tip === previous && admission.current() && access.unused(intent);
  };
  const bundle = bundleSettlement(ledger, { id: intentHash, intent,
    current: () => current() && ops.every(access.current) }, policy, proposal);
  const cash = [];
  let staged;
  for (const [index, leaf] of stages.entries()) {
    if (!step.check(index)) return { failure: "condition", index, reason: "condition-unmet", current };
    try {
      for (const op of leaf.ops) {
        requireLedger(access.current(op), "bundle-unavailable");
        if (op.kind === "transfer") cash.push(op);
        else {
          requireLedger(await access.provenance(op) === true, "invalid-provenance");
          verifyObject(op, await access.object(op));
        }
      }
      // Replay the bounded prefix against the original state. This also
      // charges the batch flat fee only once across nested validations.
      if (index + 1 === stages.length) staged = bundle.stage(at, tx_id);
      else if (cash.length) ledger.stagePayments(cash, at, policy.fees, tx_id);
    } catch (error) {
      if (!(error instanceof LedgerError)) throw error;
      return { failure: "leg", index, reason: error.message, current };
    }
  }
  const result = await ledger.record("outputs", { tx_id, submission_id, intent_hash: intentHash, at,
    status: "settled", reason: null, outputs: staged.outputs, bundle: bundle.record, contract,
    currency_id: policy.currency_id, registry_head: policy.registry_head, proposal_hash,
    receipt: receiptPolicy(ops, at, policy) });
  const tx = { ...result.record, signature: result.signature, ops };
  const journal = await ledger.prepareJournal(tx, result, proposal_hash, staged);
  await ledger.schedule(at);
  return {
    transaction: tx_id, digest: commitment("outputs", result.record),
    current: () => bundle.current() && staged.addressesCurrent?.() !== false,
    commit() {
      for (const [id, account] of staged.accounts) ledger.save("account:" + id, account);
      ledger.writeJournal({ intent, proposal, tx, journal, authenticated: true });
      bundle.commit(tx_id);
    },
  };
}

export function ledgerContracts(ledger, trust = {}) {
  requireLedger(ledger.unit && ledger.policy?.currency_id, "invalid-contract-host");
  const stages = new ContractStages(ledger.storage, { now: trust.now, rate: trust.rate,
    prepare: step => prepare(ledger, step) });
  const book = new ContractBook(ledger.storage, { ...trust, inFlight: id => stages.inFlight(id),
    totals: id => stages.totals(id), execute: order => ledger.serial(() => stages.run(order, book)) });
  return Object.freeze({ book, stages, recover: id => ledger.serial(() => stages.recover(book, id)) });
}
