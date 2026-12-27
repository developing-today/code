// A contract signs the full template in advance. Its authority-signed
// receipt binds the ordered subset that actually settled. Keep raw party
// signatures, other stages and grant terms out of the public projection.
import { cycleUnits } from "./cycle-legs.mjs";
import { bundleIntent } from "./bundle-terms.mjs";
import { verifyExecutor } from "./contract-conditions.mjs";
import { stagePlan } from "./contract-stages.mjs";
import { contractGraph, contractTerms } from "./contract-terms.mjs";
import { graphId } from "./evidence.mjs";
import { commitment, verifies } from "./signing.mjs";
import { requireLedger } from "./stage.mjs";

const check = value => requireLedger(value, "contract-proof");
const positive = n => Number.isSafeInteger(n) && n > 0;
const historical = { platformRate: () => true };

export function executionIntent(contract, terms, ops) {
  const { id, order, attempt, position } = contract;
  const nonce = "ctr-" + commitment("contract-slot", { id, order, attempt, position }).split(".").at(-1);
  return bundleIntent({ unit: terms.unit, caller: ops[0].from, idempotency_key: nonce, submission_id: nonce,
    valid_until: terms.expires ?? Number.MAX_SAFE_INTEGER, ops });
}

export const cycleId = ({ id, order, position, attempt }) =>
  commitment("cycle", { contract: id, order, position, attempt });

export function cycleIntent(contract, terms, all, unit) {
  const ops = cycleUnits(all, terms.unit).get(unit);
  check(ops?.length);
  const nonce = "cyc-" + cycleId(contract).split(".").at(-1);
  return Object.freeze({ unit, caller: ops[0].from, idempotency_key: nonce, submission_id: nonce,
    valid_until: terms.expires ?? Number.MAX_SAFE_INTEGER, ops });
}

// Verify again before materializing a graph recording. Current revocation
// and rate state must not be substituted for the authority's decision at
// execution. The actor rechecks both live rights and balances on admission.
export async function verifyContractProof(proposal, contract, at, cycle) {
  const { id, order, position, epoch, attempt, action, actors, unbounded } = contract;
  check(graphId(id) && graphId(order) && positive(epoch) && positive(attempt) &&
    Number.isSafeInteger(position) && position >= 0 && ["execute", "continue", "resume"].includes(action));
  const { record, signature, approvals, submissions, prior } = JSON.parse(proposal.contract_proof);
  const terms = contractTerms(record, historical);
  check(contractGraph({ record: terms, signature }).id === id && unbounded === terms.unbounded &&
    await verifies(terms.creator, signature, "contract-create", terms));
  const plan = stagePlan(terms.template, historical);
  check(position < plan.length);
  const all = plan[position].stages.flatMap(s => s.ops);
  check(cycle === undefined || cycle === cycleId(contract));
  const intent = cycle === undefined ? executionIntent(contract, terms, all) :
    cycleIntent(contract, terms, all, proposal.intent.unit);
  check(commitment("intent", proposal.intent) === commitment("intent", intent) && at < intent.valid_until);
  const legs = plan.flatMap(step => step.stages.flatMap(s => s.ops.map(op => ({ ...op, unit: op.unit ?? terms.unit }))));
  const parties = new Set(legs.flatMap(op => [op.from, op.to]));
  for (const approval of approvals)
    check(parties.delete(approval.signer) && await verifies(approval.signer, approval.signature, "contract-arm", terms));
  check(!parties.size && submissions.length === actors.length && actors.length >= terms.threshold);
  const principals = new Set(actors.map(a => a.principal));
  check(principals.size === actors.length && new Set(actors.map(a => a.signer)).size === actors.length);
  for (const stage of plan[position].stages) if (stage.executors)
    check(stage.executors.filter(key => principals.has(key)).length >= stage.threshold);
  const hashes = [];
  for (const [i, signed] of submissions.entries()) {
    const command = signed.record;
    const { actor } = command;
    const automatic = command.index < position && action === "continue" && terms.scope === "per-unit";
    check(command.contract === id && command.at <= at && (command.valid_until === null || at < command.valid_until) &&
      (automatic ? ["execute", "resume", "continue"].includes(command.action) && command.epoch + position - command.index === epoch :
        command.action === action && command.index === position && command.epoch === epoch) &&
      commitment("executor", actor) === commitment("executor", actors[i]) &&
      await verifies(actor.signer, signed.signature, "contract-order", command));
    if (command.action !== "execute") {
      check(prior.contract === id && prior.index === command.index && prior.epoch === command.epoch &&
        command.prior === commitment("contract-receipt", prior) &&
        await verifies(actor.signer, signed.receipt, "contract-receipt", prior));
    } else check(command.prior === null);
    const executor = terms.executors.find(e => e.principal === actor.principal);
    check(executor);
    await verifyExecutor({ actor, contract: id, executor, chain: signed.chain, legs, at, active: () => true });
    hashes.push(commitment("contract-order", command));
  }
  check(order === commitment("contract-execution", { contract: id, epoch, index: position, attempt, action,
    submissions: hashes }));
  return true;
}
